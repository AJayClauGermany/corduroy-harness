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
use corduroy_core::call::Serve;
use corduroy_core::{Message, ToolCall, ToolError, ToolOutput, ToolResult, Tools};

use crate::bound::Bounds;
use crate::session::Journal;
use crate::stop::Stop;

/// What a call that was never run because the run was stopped is answered with.
pub(crate) const NOT_RUN: &str = "not run: the run was stopped before this call";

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
    /// For how long one call is waited for. A prototype: see
    /// [`Harness::with_tool_limit`](crate::Harness::with_tool_limit).
    limit: Option<Duration>,
}

impl PluginTools {
    /// Run tools from `tools`.
    #[must_use]
    pub const fn new(tools: Arc<Tools>) -> Self {
        Self {
            tools,
            bounds: None,
            limit: None,
        }
    }

    /// Wait for each call for `limit` at most, where there is one.
    pub(crate) const fn within(mut self, limit: Option<Duration>) -> Self {
        self.limit = limit;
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
        let mut results = Message::user();
        let mut budgets = BTreeMap::new();
        for call in calls {
            if stop.asked() {
                results = results.result(ToolResult::failed(call.id, NOT_RUN));
                continue;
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
            let mut serve = Serve::session(journal.id().clone())
                .call(call.id.clone())
                .stopped_by(Arc::clone(&ended));
            // What the call may return: its tool's own budget, held to the model's share.
            let declared = tools.get(&call.name).and_then(|tool| tool.spec().result);
            if let Some(budget) = self.bounds.and_then(|bounds| bounds.call(declared)) {
                serve = serve.budget(budget.tokens);
                budgets.insert(call.id.clone(), budget);
            }
            let (name, input) = (call.name.clone(), call.input.clone());
            // Tools are synchronous and may run for a while (a shell command, say). The call
            // is the thread's current call, so what it calls knows its session, can make it wait,
            // and can tell when the run is asked to stop.
            let tool = call.name.clone();
            let work = blocking(move || serve.run(|| tools.call(&name, &input)));
            let done = match self.limit {
                Some(limit) => stop.call_within(limit, &ended, work).await,
                None => Some(work.await),
            };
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
                let placeholder = journal.wait_call(&call.id, signal)?;
                results = results.result(ToolResult::new(call.id, true, placeholder));
                continue;
            }
            // A failed tool is data for the model, not an error for the run.
            let (ok, output) = match outcome {
                Ok(output) => (true, output),
                Err(error) => (false, ToolOutput::text(error.to_string())),
            };
            journal.finish_call(&call.id, ok, &output, budgets.get(&call.id).copied())?;
            results = results.result(ToolResult::new(call.id, ok, output));
        }
        Ok(match self.bounds {
            Some(bounds) => bounds.hold(results, &budgets),
            None => results,
        })
    }
}

/// What a call the harness stopped waiting for is answered with.
fn late(tool: &str, limit: Duration) -> ToolError {
    ToolError::Failed(format!(
        "timed out: `{tool}` ran for {} seconds without returning, so it was told to stop \
         and the call was given up on. It did not finish. Whatever it had already done \
         stays done: check before calling it again.",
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
