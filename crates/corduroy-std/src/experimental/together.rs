//! `x-together`: a loop that makes the read-only calls of a step side by side.
//!
//! **A prototype** of one answer to G25 in `docs/open-questions.md` (may a loop run the
//! calls of one step side by side?); X31 in `docs/prototypes.md` says what it found. It is
//! the [`StandardLoop`] but where a step makes the calls the model asked for: those are
//! taken in the model's order, and each run of calls next to one another whose tools say
//! they are [read-only](corduroy_harness::core::ToolSpec::read_only) is made together. A
//! call to any other tool is made alone, after the calls before it and before those after
//! it, so a write is never beside anything. Each call leaves its own trail
//! ([`Run::call_tool`]), and the step's results are recorded as one message in the model's
//! order ([`Run::record_results`]).
//!
//! The calls go to the tools from the loop's own task. On a tokio runtime each call is on
//! tokio's blocking pool, so the calls made together do overlap; with no runtime they run
//! one after another, where the loop runs (G26).

use std::pin::Pin;
use std::sync::Arc;
use std::task::Poll;

use async_trait::async_trait;
use corduroy_harness::core::{Plugin, ToolCall, plugin_fn};
use corduroy_harness::{Called, HarnessError, LOOPS, Loop, Loops, Run, StandardLoop, Step};

/// The name the loop is registered under, unless the entry is named otherwise.
pub const TOGETHER: &str = "together";

/// The extension, as the plugin `name`: the loop, registered in
/// [`Loops`](corduroy_harness::Loops) under `name`.
#[must_use]
pub fn together(name: impl Into<String>) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[LOOPS], move |ctx| {
        ctx.injected::<Loops>(LOOPS)?
            .register(ctx, name.clone(), Arc::new(Together))?;
        Ok(())
    })
}

/// The loop.
#[derive(Debug, Clone, Copy, Default)]
pub struct Together;

#[async_trait]
impl Loop for Together {
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
        let session = run.session();
        // The operations first, as the standard loop takes them: the gates among them are
        // asked about every call of the message before any of them is made.
        if let Some(step) = run.operate(&session, run.operations()).await? {
            return Ok(step);
        }
        let pending = session.pending_calls();
        if pending.is_empty() {
            // Nothing of this loop's own: the standard step, whose operations pass again.
            return StandardLoop.step(run).await;
        }
        let mut called = Vec::with_capacity(pending.len());
        for group in groups(run, pending) {
            called.extend(made_together(run, group).await?);
        }
        run.record_results(called)
    }
}

/// `calls` in the model's order, as the groups that are made together: each run of calls
/// next to one another whose tools are read-only, and each other call alone.
fn groups(run: &Run<'_>, calls: Vec<ToolCall>) -> Vec<Vec<ToolCall>> {
    let tools = run.harness().tools();
    let read_only = |call: &ToolCall| {
        tools
            .get(&call.name)
            .is_some_and(|tool| tool.spec().read_only)
    };
    let mut groups: Vec<Vec<ToolCall>> = Vec::new();
    let mut reading = false;
    for call in calls {
        let looks = read_only(&call);
        match groups.last_mut() {
            Some(group) if looks && reading => group.push(call),
            _ => groups.push(vec![call]),
        }
        reading = looks;
    }
    groups
}

/// A call under way, as the loop's task polls it.
type Making<'a> = Pin<Box<dyn Future<Output = Result<Called, HarnessError>> + Send + 'a>>;

/// Make `calls` side by side, and return what each came to in their order.
async fn made_together(run: &Run<'_>, calls: Vec<ToolCall>) -> Result<Vec<Called>, HarnessError> {
    let mut making: Vec<Option<Making<'_>>> = calls
        .into_iter()
        .map(|call| {
            let call: Making<'_> = Box::pin(run.call_tool(call));
            Some(call)
        })
        .collect();
    let mut made: Vec<Option<Called>> = making.iter().map(|_| None).collect();
    std::future::poll_fn(|cx| {
        for (slot, done) in making.iter_mut().zip(made.iter_mut()) {
            let Some(call) = slot else { continue };
            if let Poll::Ready(outcome) = call.as_mut().poll(cx) {
                *slot = None;
                match outcome {
                    Ok(called) => *done = Some(called),
                    Err(error) => return Poll::Ready(Err(error)),
                }
            }
        }
        if making.iter().all(Option::is_none) {
            Poll::Ready(Ok(()))
        } else {
            Poll::Pending
        }
    })
    .await?;
    Ok(made.into_iter().flatten().collect())
}
