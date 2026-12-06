//! Steps of the loop that are not the harness's own.
//!
//! The loop tries, at every step, the operations the host added
//! ([`Harness::with_operation`](crate::Harness::with_operation)) and then those plugins
//! registered ([`Operations`](crate::Operations)), before any built-in step: compaction, the
//! gates, the tools and the model. The first operation that does something wins the step.
//! An operation looks at the session as it stands and says what to record; it never changes
//! the conversation itself, so everything it does is in the log.

use alloc::boxed::Box;
use alloc::vec::Vec;
use anyhow::Result;
use async_trait::async_trait;

use crate::session::{Effect, Session};

/// What an operation does at a step of the loop.
#[derive(Debug)]
#[non_exhaustive]
pub enum Next {
    /// Nothing: the next operation, or built-in step, is tried.
    Pass,
    /// Record these effects as one commit, and go on with the next step.
    Continue(Vec<Effect>),
    /// Record these effects as one commit, and stop the run. It ends as finished if the
    /// conversation then ends with the model's answer, and otherwise as yielded, unless a
    /// call waits for a person or a signal, in which case it waits.
    Stop(Vec<Effect>),
    /// Record these effects as one commit, and wait: a call of the run waits for a person's
    /// answer or a signal, and the run goes no further until that has come. Where it has
    /// come by the time the effects are recorded, as it may from another thread, the run
    /// goes on with the next step. It differs from [`Stop`](Self::Stop) in never ending
    /// the run: a step that stops to wait says so, so that an answer which overtakes it is
    /// not taken for a run with nothing left to do.
    ///
    /// No [`Effect`] records a wait: an operation says `Wait` only where a call of the run
    /// already waits. With nothing to wait for, the run goes on as after
    /// [`Continue`](Self::Continue). Whether a step can make a run wait by itself is open
    /// (G32 in `docs/open-questions.md`).
    Wait(Vec<Effect>),
}

/// A step of the loop.
///
/// # Example
///
/// An operation that refuses every call to one tool before it can run:
///
/// ```
/// use corduroy_harness::{Effect, Next, Operation, Session};
/// use corduroy_harness::core::{Message, ToolResult};
///
/// struct Forbid(&'static str);
///
/// #[async_trait::async_trait]
/// impl Operation for Forbid {
///     fn name(&self) -> &str {
///         "forbid"
///     }
///
///     async fn run(&self, session: &Session) -> anyhow::Result<Next> {
///         let refused = session
///             .pending_calls()
///             .into_iter()
///             .filter(|call| call.name == self.0)
///             .fold(Message::user(), |message, call| {
///                 message.result(ToolResult::failed(call.id, "not allowed here"))
///             });
///         Ok(if refused.is_empty() {
///             Next::Pass
///         } else {
///             Next::Continue(vec![Effect::from(refused)])
///         })
///     }
/// }
/// ```
#[async_trait]
pub trait Operation: Send + Sync {
    /// The operation's name, for diagnostics and for [`Harness::step`](crate::Harness::step).
    fn name(&self) -> &str;

    /// Look at `session` and say what to do.
    ///
    /// # Errors
    ///
    /// An error is a broken pipeline: the run stops and the caller of
    /// [`Harness::run`](crate::Harness::run) gets it. A failure the model should hear of is
    /// a message, not an error.
    async fn run(&self, session: &Session) -> Result<Next>;
}
