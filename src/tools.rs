//! Running the tool calls the model asked for.

#[cfg(feature = "std")]
use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::AtomicBool;
use core::time::Duration;

use anyhow::Result;
use corduroy_core::call;
use corduroy_core::{
    Failure, Message, ResultBudget, ToolCall, ToolError, ToolOutput, ToolResult, Tools,
};

use crate::bound::Bounds;
use crate::hearing::Checkpoints;
use crate::outside::Outside;
use crate::reach::not_given;
use crate::session::Journal;
use crate::stop::Stop;
use crate::tool_progress::Reporter;

/// What a call that was never run because the run was stopped is answered with.
pub(crate) const NOT_RUN: &str = "not run: the run was stopped before this call";

/// What a call that was never run because the run ended first is answered with: an
/// layer or a loop ended it, or it was given up.
pub(crate) const NOT_RUN_ENDED: &str = "not run: the run ended before this call was made";

/// Runs tool calls from the [`Tools`] registry, each with a trail of its own in the log.
///
/// The registry is read when each call is made, so loading or unloading a plugin changes
/// what the model can do from the next step on. Each call is stored as starting
/// (`tool/start`) before the tool runs, and its result (`tool/result`) as soon as it returns,
/// so that after a crash the log tells a call that never began from one that was running
/// and from one that finished.
#[derive(Debug)]
pub struct PluginTools {
    tools: Arc<Tools>,
    bounds: Option<Bounds>,
    /// How long the harness waits for one call. See
    /// [`Harness::with_tool_limit`](crate::Harness::with_tool_limit).
    limit: Option<Duration>,
    /// Where a call's progress goes, if anywhere. A prototype: see
    /// [`Harness::with_tool_progress`](crate::Harness::with_tool_progress).
    progress: Option<(Arc<Outside>, Checkpoints)>,
}

impl PluginTools {
    /// Run tools from `tools`.
    #[must_use]
    pub const fn new(tools: Arc<Tools>) -> Self {
        Self {
            tools,
            bounds: None,
            limit: None,
            progress: None,
        }
    }

    /// Wait for each call for `limit` at most, where there is one.
    pub(crate) const fn within(mut self, limit: Option<Duration>) -> Self {
        self.limit = limit;
        self
    }

    /// Show each call's progress on `outside`'s live channel, and checkpoint it as
    /// `checkpoints` says.
    pub(crate) fn reporting(mut self, outside: Arc<Outside>, checkpoints: Checkpoints) -> Self {
        self.progress = Some((outside, checkpoints));
        self
    }

    /// Hold each call's result to `bounds`: its tool's own budget and the model's share.
    pub(crate) const fn bounded(mut self, bounds: Bounds) -> Self {
        self.bounds = Some(bounds);
        self
    }

    /// Run `calls` of `journal`'s session one after another and return the message that
    /// carries their results to the model. Once `stop` is asked, the calls not yet begun are
    /// answered as not run.
    ///
    /// A call whose tool says it waits for a signal (see [`corduroy_core::call`]) is
    /// recorded as waiting and answered with a placeholder until the signal comes.
    ///
    /// Each `tool/result` holds what its tool returned. The message is what the model is
    /// shown: a result longer than its call's bound, or a step's results longer together
    /// than the step's, is cut there and says so (see [`bound`](crate::bound)).
    pub(crate) async fn run(
        &self,
        journal: &Arc<Journal>,
        calls: Vec<ToolCall>,
        stop: &Stop,
    ) -> Result<Message> {
        let mut called = Vec::with_capacity(calls.len());
        for call in calls {
            called.push(self.call(journal, call, stop).await?);
        }
        Ok(self.results(called))
    }

    /// Run one `call` of `journal`'s session, leaving its whole trail in the log, and
    /// return what it came to, which no message carries yet. A call asked once `stop` is
    /// asked is answered as not run, and leaves no trail.
    pub(crate) async fn call(
        &self,
        journal: &Arc<Journal>,
        call: ToolCall,
        stop: &Stop,
    ) -> Result<Called> {
        if stop.asked() {
            let not_run = ToolResult::failed_as(call.id, Failure::NotRun, NOT_RUN);
            return Ok(Called::new(not_run, None));
        }
        // Intent first: if this cannot be stored, the tool must not run.
        journal.start_call(&call.id)?;
        let tools = Arc::clone(&self.tools);
        // What tells the tool to stop: the run's own flag, or, for a call that is held
        // to a time, one of its own, set by a stop of the run and by the time being up.
        let ended = match self.limit {
            Some(_) => Arc::new(AtomicBool::new(false)),
            None => stop.flag(),
        };
        let mut serve = journal
            .serve()
            .call(call.id.clone())
            .stopped_by(Arc::clone(&ended));
        // What the call may return: its tool's own budget, held to the model's share.
        let declared = tools.get(&call.name).and_then(|tool| tool.spec().result);
        let budget = self.bounds.and_then(|bounds| bounds.call(declared));
        if let Some(budget) = budget {
            serve = serve.budget(budget.tokens);
        }
        if let Some((outside, checkpoints)) = &self.progress {
            let reporter = Reporter::new(
                Arc::clone(journal),
                Arc::clone(outside),
                &call.id,
                *checkpoints,
            );
            serve = serve.progress(Arc::new(reporter));
        }
        let (name, input) = (call.name.clone(), call.input.clone());
        // Tools are synchronous and may run for a while (a shell command, say). The call
        // is the thread's current call, so what it calls knows its session, can make it wait,
        // and can tell when the run is asked to stop.
        let tool = call.name.clone();
        let work = blocking(move || serve.run(|| given(&tools, &name, &input)));
        let done = match self.limit {
            Some(limit) => stop.call_within(limit, &ended, work).await,
            None => Some(work.await),
        };
        let timed_out = done.is_none();
        let (outcome, waits) = match done {
            Some(Ok(done)) => done,
            Some(Err(panic)) => {
                let panicked = ToolError::Failed(format!("the tool panicked: {panic}"));
                (Err(panicked), Vec::new())
            }
            // The tool goes on where it runs until it looks; what it returns then is
            // nobody's, and the model is told the call was given up on.
            None => (Err(late(&tool, self.limit.unwrap_or_default())), Vec::new()),
        };
        // A call that waits gets its result from a signal; until then a placeholder stands
        // in, which the model never sees, since the run stops before asking it again.
        if let Some(signal) = waits.first() {
            let placeholder = journal.wait_call(&call.id, signal, budget)?;
            return Ok(Called::new(
                ToolResult::new(call.id, true, placeholder),
                budget,
            ));
        }
        let result = answered(call.id, outcome, timed_out);
        journal.finish_call(&result, budget)?;
        Ok(Called::new(result, budget))
    }

    /// The message that carries `called` to the model, in the order given: each result
    /// held to its call's bound, and all of them together to the step's.
    pub(crate) fn results(&self, called: Vec<Called>) -> Message {
        let mut results = Message::user();
        let mut budgets = BTreeMap::new();
        for Called { result, budget } in called {
            if let Some(budget) = budget {
                budgets.insert(result.id.clone(), budget);
            }
            results = results.result(result);
        }
        match self.bounds {
            Some(bounds) => bounds.hold(results, &budgets),
            None => results,
        }
    }
}

/// What one tool call came to, before a message carries it to the model: its result, and
/// what the result is held to.
///
/// **A prototype** (G25 in `docs/open-questions.md`; X31 in `docs/prototypes.md`): what
/// [`Run::call_tool`](crate::Run::call_tool) returns, so that a loop can make the calls of
/// one step as it chooses and record their results together.
#[derive(Debug, Clone)]
pub struct Called {
    result: ToolResult,
    budget: Option<ResultBudget>,
}

impl Called {
    const fn new(result: ToolResult, budget: Option<ResultBudget>) -> Self {
        Self { result, budget }
    }

    /// The call's result, as its trail in the log holds it, before it is held to the
    /// step's bound.
    #[must_use]
    pub const fn result(&self) -> &ToolResult {
        &self.result
    }
}

/// Call the tool `name` if the session this thread serves was given it: offered or not, one
/// it was not given is not run for it.
fn given(tools: &Tools, name: &str, input: &str) -> Result<ToolOutput, ToolError> {
    call::permits("tools", name).map_err(|_| ToolError::Denied(not_given(name)))?;
    tools.call(name, input)
}

/// The result of the call `id` that came to `outcome`. A failed tool is data for the model,
/// not an error for the run; why it failed is kept apart from its text (`Failure`), and a
/// call the harness stopped waiting for, which `timed_out` says, failed so.
fn answered(id: String, outcome: Result<ToolOutput, ToolError>, timed_out: bool) -> ToolResult {
    match outcome {
        Ok(output) => ToolResult::new(id, true, output),
        Err(error) if timed_out => ToolResult::failed_as(id, Failure::TimedOut, error.to_string()),
        Err(error) => ToolResult::failed_as(id, error.failure(), error.to_string()),
    }
}

/// What a call the harness stopped waiting for is answered with.
fn late(tool: &str, limit: Duration) -> ToolError {
    ToolError::Failed(format!(
        "timed out: `{tool}` did not finish within {} seconds. It was told to stop \
         but may still be running. Check its effects before calling it again.",
        limit.as_secs_f32()
    ))
}

/// Run `work`, which may block for a while (a tool, a service that asks a model), without
/// holding up the executor the loop runs on. Returns why, if it panicked and the panic could
/// be caught.
///
/// On a tokio runtime, with the `tokio` feature, the work goes to tokio's blocking pool.
/// Anywhere else it runs here, where the loop runs, as it must on a device with one thread.
pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    #[cfg(feature = "tokio")]
    if tokio::runtime::Handle::try_current().is_ok() {
        return tokio::task::spawn_blocking(work)
            .await
            .map_err(|error| error.to_string());
    }
    #[cfg(feature = "std")]
    {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).map_err(|panic| {
            panic
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "it gave no reason".to_owned())
        })
    }
    #[cfg(not(feature = "std"))]
    {
        Ok(work())
    }
}
