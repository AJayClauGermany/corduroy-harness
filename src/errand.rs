//! Errands: tool calls whose work the host does, outside the loop.
//!
//! The loop gives a host this, and each host does not write it again (decided 12 December
//! 2026: G29 in `docs/open-questions.md`, from a prototype two web pages drove their tools
//! through).
//!
//! A host whose tools answer later (a web page's promise, a worker on another thread, a
//! process at the other end of a pipe) cannot run them where the loop calls a tool, which is
//! synchronous. It can already make each call wait for a signal and bring the signal once the
//! work is done, and every host that did so wrote the same driver: note what each call asked
//! for, take the run on with each signal, and do it again until nothing waits. An errand is
//! that, once, in the loop.
//!
//! A tool made with [`tool`] does nothing when it is called but wait for the signal
//! `<owner>/<call id>`, named under the plugin that owns it. The run waits in the log, as for
//! any signal. [`Harness::errands`] lists the calls of an [`Outcome`] that wait so, each with
//! the input the model gave, read back from the session; [`Harness::carry_out`] does each
//! one's work with a function of the host's, brings what it came to (a failure as a failed
//! signal, which the model is told as an error), and goes on until the run waits for none.
//!
//! What a host gets for nothing:
//!
//! * the call's trail (`tool/start`, `tool/wait`, `signal`, `tool/result`) is the harness's,
//!   and its result is held to the tool's budget like any other;
//! * nothing is kept in memory: the errands are read from the log, so a host that opens the
//!   log again (a reloaded web page, a restarted process) finds the same ones still to do;
//! * the host's work needs no particular executor, and need not be `Send`.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use corduroy_core::{
    Content, Failure, Message, Part, Returned, SessionId, Tool, ToolError, ToolOutput, ToolSpec,
    call,
};

use crate::harness::{Harness, HarnessError, Outcome, Status};

/// A tool call whose work the host does: what the model asked of which tool, and the signal
/// that brings the call its result.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Errand {
    /// The session the call is in.
    pub session: SessionId,
    /// The tool call's id.
    pub call: String,
    /// The tool that was called.
    pub tool: String,
    /// The input the model gave, as JSON text.
    pub input: String,
    /// The signal the call waits for: `<owner>/<call id>`.
    pub signal: String,
    /// The plugin whose errand it is, as [`tool`] was given it: which of a host's several
    /// is to do the work.
    pub owner: String,
    /// Whether the tool says calling it twice is calling it once
    /// ([`ToolSpec::replay_safe`]), as it is plugged in now.
    ///
    /// An errand a host finds without the work it began (a web page loaded again, a process
    /// started again) may have been done already. The host makes it again only if this is
    /// true, and otherwise fails it with a reason the model is told, as `continue_run` does
    /// for a call that started and never finished (decided: G29).
    pub replay_safe: bool,
}

/// What an errand's work came to, as [`Harness::carry_out`] brings it.
///
/// The call's result as text, or as blocks where it is more than text (an image), as a
/// tool's result has them; and, where the tool says, what that result came to
/// ([`Returned`]: an exit status, say), which the `signal` and the call's `tool/result`
/// record as `"returned"`. Text is one as it is, and so is a [`ToolOutput`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Done {
    /// The call's result as text: the whole of it, or what stands for its blocks.
    pub output: String,
    /// What the tool says the result came to, if it says.
    pub returned: Option<Returned>,
    /// The result's blocks, where it is anything but one block of text; empty where it is
    /// `output` alone.
    pub content: Vec<Content>,
}

impl Done {
    /// Work that came to `output`.
    #[must_use]
    pub fn new(output: impl Into<String>) -> Self {
        Self {
            output: output.into(),
            returned: None,
            content: Vec::new(),
        }
    }

    /// The result as the call's `tool/result` holds it: its blocks, or its text as one, and
    /// what it came to.
    pub(crate) fn into_output(self) -> ToolOutput {
        let output = if self.content.is_empty() {
            ToolOutput::text(self.output)
        } else {
            ToolOutput::new(self.content)
        };
        output.with_returned(self.returned.unwrap_or_default())
    }

    /// The same, with what the tool says it came to; a report that says nothing is none.
    #[must_use]
    pub const fn with_returned(mut self, returned: Returned) -> Self {
        self.returned = if returned.is_empty() {
            None
        } else {
            Some(returned)
        };
        self
    }
}

impl From<ToolOutput> for Done {
    fn from(output: ToolOutput) -> Self {
        let returned = output.returned().copied();
        let text = output.to_text();
        let content = if matches!(output.content(), [Content::Text(_)]) {
            Vec::new()
        } else {
            output.into_content()
        };
        Self {
            output: text,
            returned,
            content,
        }
    }
}

/// Why an errand's work did not come to a result, as [`Harness::carry_out`] brings it: the
/// reason the model is told, and the word the call's `tool/result` says it failed with.
///
/// Work that failed is [`new`](Self::new) (`failed`). Work a host finds it no longer has,
/// begun by a process before it and not safe to begin again ([`Errand::replay_safe`]), is
/// [`interrupted`](Self::interrupted), as a call `continue_run` finds started and never
/// finished is (decided: G29).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undone {
    reason: String,
    failure: Failure,
}

impl Undone {
    /// Work that failed, for `reason`.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            failure: Failure::Failed,
        }
    }

    /// Work that was begun and never finished, and is not begun again, for `reason`.
    #[must_use]
    pub fn interrupted(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            failure: Failure::Interrupted,
        }
    }

    /// Why, as the model is told it.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// The word the call's `tool/result` says it failed with.
    #[must_use]
    pub const fn failure(&self) -> Failure {
        self.failure
    }
}

impl From<String> for Undone {
    fn from(reason: String) -> Self {
        Self::new(reason)
    }
}

impl From<&str> for Undone {
    fn from(reason: &str) -> Self {
        Self::new(reason)
    }
}

impl From<String> for Done {
    fn from(output: String) -> Self {
        Self::new(output)
    }
}

impl From<&str> for Done {
    fn from(output: &str) -> Self {
        Self::new(output)
    }
}

/// A tool that does nothing but wait for the host to do its work.
///
/// When called, it waits for the signal `<owner>/<call id>`, which
/// [`Harness::carry_out`] brings. `owner` is the name of the plugin that registers it.
#[must_use]
pub fn tool(spec: ToolSpec, owner: impl Into<String>) -> Arc<dyn Tool> {
    Arc::new(ErrandTool {
        spec,
        owner: owner.into(),
    })
}

/// The signal an errand of `owner` for the tool call `call` waits for.
#[must_use]
pub fn signal(owner: &str, call: &str) -> String {
    format!("{owner}/{call}")
}

struct ErrandTool {
    spec: ToolSpec,
    owner: String,
}

impl Tool for ErrandTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn call(&self, _input: &str) -> Result<ToolOutput, ToolError> {
        let id = call::current()
            .and_then(|current| current.call)
            .ok_or_else(|| ToolError::Failed("an errand runs only as a tool call".to_owned()))?;
        if call::wait_for(&signal(&self.owner, &id)) {
            // What a call returns once it waits is not its result: the signal brings that.
            Ok(ToolOutput::text(""))
        } else {
            Err(ToolError::Failed(
                "an errand runs only as a tool call".to_owned(),
            ))
        }
    }
}

impl Harness {
    /// The errands of the plugins `owners` that `outcome` waits for, in the order the model
    /// asked for them, whosever each is: none unless it is [waiting](Status::Waiting).
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::Run`] if a waiting call's session cannot be read.
    pub fn errands(&self, owners: &[&str], outcome: &Outcome) -> Result<Vec<Errand>, HarnessError> {
        let Status::Waiting { waits, .. } = &outcome.status else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        for wait in waits {
            let Some(owner) = owners
                .iter()
                .find(|owner| wait.signal == signal(owner, &wait.call))
            else {
                continue;
            };
            let session = self.journal(&wait.session)?.session();
            let Some((place, input)) = asked(session.conversation(), &wait.call) else {
                continue;
            };
            found.push((
                (wait.session.clone(), place),
                Errand {
                    session: wait.session.clone(),
                    call: wait.call.clone(),
                    tool: wait.tool.clone(),
                    input,
                    signal: wait.signal.clone(),
                    owner: (*owner).to_owned(),
                    replay_safe: self.replay_safe(&wait.tool),
                },
            ));
        }
        found.sort_by(|(one, _), (other, _)| one.cmp(other));
        Ok(found.into_iter().map(|(_, errand)| errand).collect())
    }

    /// Do each errand of the plugins `owners` that `outcome` waits for with `work` (which
    /// reads whose it is from [`Errand::owner`]), bring what it came to as the call's signal, and take the run on, until it waits for none of
    /// them. `work` gives the call's result as text (or as a [`Done`], which may hold blocks
    /// and say what the result came to), or why it did not come to one (as text, or as an
    /// [`Undone`], which may say the work was interrupted), which the model is told as an
    /// error. Returns the outcome then: the run's end, or what else it waits for (a
    /// person's answer, another plugin's signal).
    ///
    /// Errands are done one at a time, in the order the model asked for them. The work is
    /// awaited where this is, on whatever executor runs it, and need not be `Send`.
    ///
    /// # Errors
    ///
    /// As [`signal`](Self::signal): a run that could not be taken on, or a session that
    /// no longer waits for an errand's signal (it was stopped meanwhile).
    pub async fn carry_out<F, W, D, U>(
        &self,
        owners: &[&str],
        mut outcome: Outcome,
        mut work: F,
    ) -> Result<Outcome, HarnessError>
    where
        F: FnMut(Errand) -> W,
        W: Future<Output = Result<D, U>>,
        D: Into<Done>,
        U: Into<Undone>,
    {
        loop {
            let Some(errand) = self.errands(owners, &outcome)?.into_iter().next() else {
                return Ok(outcome);
            };
            let (session, name) = (errand.session.clone(), errand.signal.clone());
            outcome = match work(errand).await {
                Ok(done) => self.signal_done(&session, &name, done.into()).await?,
                Err(undone) => self.signal_undone(&session, &name, undone.into()).await?,
            };
        }
    }
}

/// Where a tool call was asked for: the message's place in the conversation, and the call's
/// in the message.
type Place = (usize, usize);

/// Where in `conversation` the tool call `id` was asked for, latest first, and its input.
fn asked(conversation: &[Message], id: &str) -> Option<(Place, String)> {
    conversation
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, message)| {
            message
                .parts
                .iter()
                .enumerate()
                .find_map(|(part, piece)| match piece {
                    Part::ToolCall(called) if called.id == id => {
                        Some(((index, part), called.input.clone()))
                    }
                    _ => None,
                })
        })
}
