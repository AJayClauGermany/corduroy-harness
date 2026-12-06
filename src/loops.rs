//! The loop as a part that can be swapped: what one step of a run does.
//!
//! A run is a series of steps over one session. The harness decides *when* there is a step and
//! keeps what every run must keep, whichever loop takes it: before each step it applies the
//! changes plugins asked for, a run asked to stop ends as stopped, a run that waits for a
//! person or a signal waits in the log, child sessions run when their parent waits for them,
//! and how the run ended is recorded. A [`Loop`] decides *what* each step does: which
//! operations to try, when to run tools, when to ask the model and with what, and when the run
//! is over.
//!
//! Loops are registered by name in the [`Loops`] registry, which the harness provides under the
//! name [`LOOPS`], and the harness asks the one named by
//! [`Harness::with_loop`](crate::Harness::with_loop) ([`DEFAULT_LOOP`] unless told otherwise)
//! on every step, as it asks a provider for every model request. So a plugin can contribute a
//! loop, and unloading the plugin takes it away. The harness registers [`StandardLoop`] as
//! [`DEFAULT_LOOP`].
//!
//! A loop is built from what [`Run`] offers: the session, the standard operations, running
//! tool calls with their trail in the log, and asking the model. Each of those records what it
//! did in the log, so a run any loop took can be read back, picked up after a crash and
//! stopped the same way.
//!
//! ```
//! use std::sync::Arc;
//! use corduroy_harness::scripted::{ScriptedProvider, say};
//! use corduroy_harness::{End, Harness, HarnessError, Loop, Run, Status, Step};
//!
//! /// Ask the model once, without tools, and take what it says.
//! struct Once;
//!
//! #[async_trait::async_trait]
//! impl Loop for Once {
//!     async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
//!         let session = run.session();
//!         if session.model_turns() > 0 {
//!             return Ok(Step::End(End::settled(&session)));
//!         }
//!         run.ask_model(&run.request(&session).with_tools(Vec::new())).await
//!     }
//! }
//!
//! # tokio::runtime::Runtime::new()?.block_on(async {
//! let harness = Harness::new(Arc::new(ScriptedProvider::new([say("hello")])))?.with_loop("once");
//! harness.loops().insert("once", Arc::new(Once))?;
//!
//! let outcome = harness.run("greet me").await?;
//! assert_eq!(outcome.status, Status::Finished { answer: "hello".into() });
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! # })?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use async_trait::async_trait;
use corduroy_core::{ModelReply, Registry, Role, ToolCall};

use crate::harness::{Harness, HarnessError};
use crate::operation::Operation;
use crate::session::{End, Journal, Session};
use crate::shape::{self, Shaped};
use crate::stop::Stop;
use crate::tools::Called;
use corduroy_core::ModelRequest;

/// Name under which the harness provides the [`Loops`] registry.
pub const LOOPS: &str = "loops";

/// The loop a harness takes its steps with unless told otherwise, and the name the harness
/// registers [`StandardLoop`] under.
pub const DEFAULT_LOOP: &str = "default";

/// The registry of every loop, by name.
pub type Loops = Registry<dyn Loop>;

/// What one step of a run came to.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Step {
    /// The part of this name did something (an operation, `tools`, `model`), and the run
    /// goes on.
    Applied(String),
    /// The run waits, in the log, for a person or a signal. Nothing a step records makes a
    /// run wait but a call that waits, so a loop says this only where one of the run's calls
    /// already waits: with nothing to wait for, the harness takes the step as overtaken and
    /// asks the loop again, a few times at most. Whether a step can make a run wait by
    /// itself is open (G32 in `docs/open-questions.md`).
    Wait,
    /// The run is over, and this is how it ended.
    End(End),
}

/// What a step of a run does. See [the module](self).
///
/// A step records what it does in the log, through what [`Run`] offers or the session's
/// [`Journal`], and says what it came to. It never keeps the conversation anywhere else:
/// the next step, or the same run picked up after a crash, reads it from the log again.
#[async_trait]
pub trait Loop: Send + Sync {
    /// Take one step of the run `run` is for.
    ///
    /// # Errors
    ///
    /// An error is a broken pipeline, as an [`Operation`]'s is: the run stops and its
    /// caller gets it. A failure the model or a person should hear of ends the run with
    /// [`End::Failed`], or goes to the model as a message.
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError>;

    /// Do `due`, what the standard step would do now ([`Run::due`]), this loop's own way,
    /// or leave it to whatever comes after. A loop that changes one part of the standard
    /// step takes only that part and leaves the rest, so that loops made this way can be
    /// layered ([`Run::take_with`]). Leaves everything unless a loop says otherwise.
    ///
    /// **A prototype** (G5 in `docs/open-questions.md`; X35 in `docs/prototypes.md`).
    ///
    /// # Errors
    ///
    /// As [`step`](Self::step).
    async fn take(&self, _run: &Run<'_>, due: Due) -> Result<Taken, HarnessError> {
        Ok(Taken::Left(due))
    }
}

/// What the standard step would do now, worked out and not yet done
/// ([`Run::due`]). An operation that did something has done it already: its step is
/// [`Done`](Self::Done), and nothing is left to take.
///
/// **A prototype** (G5 in `docs/open-questions.md`; X35 in `docs/prototypes.md`).
#[derive(Debug)]
#[non_exhaustive]
pub enum Due {
    /// An operation did something, recorded already, and this is the step.
    Done(Step),
    /// Make the calls the model asked for.
    Calls(Vec<ToolCall>),
    /// Wait, in the log, for a person or a signal.
    Wait,
    /// End the run, as this.
    End(End),
    /// Ask the model, with the request as the shapers left it.
    Ask(Shaped),
}

/// What a loop did with what was [due](Due) ([`Loop::take`]). A prototype (G5; X35).
#[derive(Debug)]
#[non_exhaustive]
pub enum Taken {
    /// It did it, and this is the step.
    Step(Step),
    /// It left it, as it was or changed, to whatever comes after.
    Left(Due),
}

/// One step of a run, as a [`Loop`] sees it: the session, and the parts of the harness a loop
/// is built from.
#[derive(Debug)]
pub struct Run<'run> {
    harness: &'run Harness,
    journal: &'run Arc<Journal>,
    stop: &'run Stop,
}

impl<'run> Run<'run> {
    pub(crate) const fn new(
        harness: &'run Harness,
        journal: &'run Arc<Journal>,
        stop: &'run Stop,
    ) -> Self {
        Self {
            harness,
            journal,
            stop,
        }
    }

    /// The harness: its registries and its settings.
    #[must_use]
    pub const fn harness(&self) -> &'run Harness {
        self.harness
    }

    /// The journal that records the session on the event stream.
    #[must_use]
    pub const fn journal(&self) -> &'run Arc<Journal> {
        self.journal
    }

    /// The session as it stands now.
    #[must_use]
    pub fn session(&self) -> Session {
        self.journal.session()
    }

    /// Whether a person asked the run to stop. The harness ends a run asked to stop before
    /// its next step; a loop that works long within one step can look sooner.
    #[must_use]
    pub fn stopping(&self) -> bool {
        self.stop.asked()
    }

    /// The operations in the standard order: those the host added
    /// ([`Harness::with_operation`]), those plugins registered in
    /// [`Operations`](crate::Operations), then compaction and the gates.
    #[must_use]
    pub fn operations(&self) -> Vec<Arc<dyn Operation>> {
        self.harness.standard_operations()
    }

    /// What the standard step would do now: the [operations](Self::operations) are tried,
    /// and if one did something that is the step, [done](Due::Done) already; otherwise the
    /// calls the model asked for, waiting, ending the run (an answer, or the turn limit),
    /// or asking the model with the [shaped](Self::shape) request. Nothing but an
    /// operation's step is done: [`perform`](Self::perform) does the rest, or a loop does
    /// it its own way.
    ///
    /// **A prototype** (G5 in `docs/open-questions.md`; X35 in `docs/prototypes.md`): the
    /// standard step split in two, so that a loop can change one part of it.
    ///
    /// # Errors
    ///
    /// As [`operate`](Self::operate).
    pub async fn due(&self) -> Result<Due, HarnessError> {
        let session = self.session();
        if let Some(step) = self.operate(&session, self.operations()).await? {
            return Ok(Due::Done(step));
        }
        let pending = session.pending_calls();
        if !pending.is_empty() {
            return Ok(Due::Calls(pending));
        }
        if !self.journal.awaiting().is_empty() {
            return Ok(Due::Wait);
        }
        let answered = session
            .conversation()
            .last()
            .is_none_or(|last| last.role == Role::Assistant);
        if answered {
            return Ok(Due::End(End::settled(&session)));
        }
        let limit = usize::try_from(self.harness.max_turns()).unwrap_or(usize::MAX);
        if session.model_turns() >= limit {
            return Ok(Due::End(End::TurnLimit));
        }
        Ok(Due::Ask(self.shape(&session, self.request(&session))))
    }

    /// Do `due` as the standard step does: make the calls one after another
    /// ([`call_tools`](Self::call_tools)), wait, end, or ask the model
    /// ([`ask_shaped`](Self::ask_shaped)). A prototype (G5; X35).
    ///
    /// # Errors
    ///
    /// As the part it does.
    pub async fn perform(&self, due: Due) -> Result<Step, HarnessError> {
        match due {
            Due::Done(step) => Ok(step),
            Due::Calls(calls) => self.call_tools(calls).await,
            Due::Wait => Ok(Step::Wait),
            Due::End(end) => Ok(Step::End(end)),
            Due::Ask(shaped) => self.ask_shaped(&shaped).await,
        }
    }

    /// One step taken by `layers`: what is [due](Self::due) is offered to each in turn
    /// ([`Loop::take`]), the first that takes it makes the step, and what none takes is
    /// [performed](Self::perform) as the standard step would. With no layers, this is the
    /// standard step. A prototype (G5; X35).
    ///
    /// # Errors
    ///
    /// As [`due`](Self::due), a layer's [`take`](Loop::take), or [`perform`](Self::perform).
    pub async fn take_with(&self, layers: &[&dyn Loop]) -> Result<Step, HarnessError> {
        let mut due = self.due().await?;
        for layer in layers {
            match layer.take(self, due).await? {
                Taken::Step(step) => return Ok(step),
                Taken::Left(left) => due = left,
            }
        }
        self.perform(due).await
    }

    /// Try `operations` in order on `session`. The first that does something is the step:
    /// its effects are stored as one commit, and the step is
    /// [`Applied`](Step::Applied) under its name, or the run waits or ends if it said
    /// [`Stop`](crate::Next::Stop). `None` if every operation passed.
    ///
    /// # Errors
    ///
    /// Whatever an operation returns, or [`HarnessError::Log`] if its effects could not be
    /// stored.
    pub async fn operate(
        &self,
        session: &Session,
        operations: Vec<Arc<dyn Operation>>,
    ) -> Result<Option<Step>, HarnessError> {
        Harness::operate(self.journal, session, operations).await
    }

    /// Run `calls` from the [`Tools`](corduroy_core::Tools) registry, one after another, and
    /// store their results as one commit. Each call has its own trail in the log
    /// (`tool/start`, `tool/result`); a call whose tool waits for a signal makes the run wait;
    /// once the run is asked to stop, the calls not yet begun are answered as not run.
    ///
    /// # Errors
    ///
    /// [`HarnessError::Log`] if the log refused a commit. A tool that fails is a result for
    /// the model, not an error.
    pub async fn call_tools(&self, calls: Vec<ToolCall>) -> Result<Step, HarnessError> {
        self.harness
            .call_tools(self.journal, calls, self.stop)
            .await
    }

    /// Run one `call` from the [`Tools`](corduroy_core::Tools) registry, leaving its whole
    /// trail in the log (`tool/start`, `tool/result`, or `tool/wait` for a call that waits
    /// for a signal), and return what it came to. No message carries it to the model until
    /// [`record_results`](Self::record_results) does. A call asked once the run is asked
    /// to stop is answered as not run, and leaves no trail.
    ///
    /// Calls of one step may be made one after another or side by side: the trails of
    /// different calls may interleave in the log.
    ///
    /// **A prototype** (G25 in `docs/open-questions.md`; X31 in `docs/prototypes.md`): the
    /// single call that leaves its whole trail, which `Run` is to gain.
    ///
    /// # Errors
    ///
    /// [`HarnessError::Log`] if the log refused a commit. A tool that fails is a result for
    /// the model, not an error.
    pub async fn call_tool(&self, call: ToolCall) -> Result<Called, HarnessError> {
        self.harness.call_tool(self.journal, call, self.stop).await
    }

    /// Store `called` as the one message that carries a step's results to the model, in
    /// the order given, which should be the order the model asked for them: each result
    /// held to its call's bound and all of them together to the step's, as
    /// [`call_tools`](Self::call_tools) does.
    ///
    /// **A prototype** (G25; X31).
    ///
    /// # Errors
    ///
    /// [`HarnessError::Log`] if the log refused the commit.
    pub fn record_results(&self, called: Vec<Called>) -> Result<Step, HarnessError> {
        self.harness.record_called(self.journal, called)
    }

    /// The request the harness would make of the model for `session`: its model, the system
    /// prompt with every plugin's part, the conversation as the model sees it, and every
    /// tool. Change it before [`ask_model`](Self::ask_model) to ask something else.
    #[must_use]
    pub fn request(&self, session: &Session) -> ModelRequest {
        self.harness.request_for(session)
    }

    /// `request` after every shaper in the [`Shapers`](crate::Shapers) registry has had
    /// it, in name order: what to send, and which of them changed it. A prototype: see
    /// [`crate::shape`].
    #[must_use]
    pub fn shape(&self, session: &Session, request: ModelRequest) -> Shaped {
        shape::shape(self.harness.shapers(), session, request)
    }

    /// As [`ask_model`](Self::ask_model), for a request the shapers have had
    /// ([`shape`](Self::shape)): the record of the request names those that changed it.
    ///
    /// # Errors
    ///
    /// As [`ask_model`](Self::ask_model).
    pub async fn ask_shaped(&self, shaped: &Shaped) -> Result<Step, HarnessError> {
        self.harness
            .ask_model(self.journal, shaped, self.stop)
            .await
    }

    /// Ask the model as [`ask_shaped`](Self::ask_shaped) does, held to the run's time, what
    /// the model may write and its stop, and with the request recorded as any is, but
    /// return the answer without recording it. `Err` is the step that ends the run instead
    /// (a stop, a limit, a model that failed), already recorded. The reply names the model
    /// that answered.
    ///
    /// An answer asked for this way joins the conversation only when the loop
    /// [keeps](Self::keep) it; one it does not keep is [set aside](Self::set_aside), so
    /// that what it cost is counted and the log shows it. **A prototype** of one answer to
    /// G28 in `docs/open-questions.md`; `docs/prototypes.md` (X34) says what it found.
    ///
    /// # Errors
    ///
    /// As [`ask_model`](Self::ask_model).
    pub async fn ask_aside(
        &self,
        shaped: &Shaped,
    ) -> Result<Result<ModelReply, Step>, HarnessError> {
        self.harness
            .hear_model(self.journal, shaped, self.stop)
            .await
    }

    /// Record `reply`, an answer [asked for aside](Self::ask_aside), as the model's answer,
    /// with what it cost, as [`ask_model`](Self::ask_model) records one. A prototype (G28;
    /// X34).
    ///
    /// # Errors
    ///
    /// Fails if the commit cannot be stored.
    pub fn keep(&self, reply: ModelReply) -> Result<Step, HarnessError> {
        Harness::keep_reply(self.journal, reply)
    }

    /// Record `reply`, an answer [asked for aside](Self::ask_aside), as one not kept, for
    /// `why`, with what it cost: a `model/aside` event, outside the conversation. The model
    /// is never shown it and a tool call in it is never run, but what it wrote counts
    /// toward what the model [may write](Harness::with_output_limit). A prototype (G28;
    /// X34).
    ///
    /// # Errors
    ///
    /// Fails if the commit cannot be stored.
    pub fn set_aside(&self, reply: ModelReply, why: &str) -> Result<(), HarnessError> {
        Harness::set_aside(self.journal, reply, why)
    }

    /// Ask the model `request`, of the provider the harness asks, and store its answer and
    /// what it cost as one commit. A model that fails ends the run as
    /// [failed](End::Failed); a person stopping the run does not wait for the answer.
    ///
    /// This is where a run is held to its time and to what the model may write
    /// ([`Harness::with_time_limit`], [`Harness::with_output_limit`]), whichever loop asks:
    /// a run that has used either up ends here without the model being asked, and a
    /// request still being answered when the time is up is dropped.
    ///
    /// # Errors
    ///
    /// [`HarnessError::Log`] if the answer could not be stored.
    pub async fn ask_model(&self, request: &ModelRequest) -> Result<Step, HarnessError> {
        self.ask_shaped(&Shaped::plain(request.clone())).await
    }
}

/// The loop a harness takes its steps with unless told otherwise.
///
/// At every step it tries, in order, and the first that does something is the step: the
/// [operations](Run::operations) (the host's, the plugins', compaction, the gates); the tool
/// calls the model asked for; waiting, if a call waits for a signal; ending the run, if the
/// model has answered; ending it at the [turn limit](Harness::max_turns); and asking the
/// model, with the request as the [shapers](Run::shape) left it.
///
/// A loop of one's own can wrap this one, to watch or adjust its steps, or take its parts
/// from [`Run`] and order them differently. It is [`Run::due`] then [`Run::perform`], so a
/// loop that changes one part takes only that part ([`Loop::take`], a prototype).
#[derive(Debug, Clone, Copy, Default)]
pub struct StandardLoop;

#[async_trait]
impl Loop for StandardLoop {
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
        run.take_with(&[]).await
    }
}

impl Step {
    /// The name of what did something, if the run goes on.
    #[must_use]
    pub fn applied(&self) -> Option<&str> {
        match self {
            Self::Applied(name) => Some(name),
            Self::Wait | Self::End(_) => None,
        }
    }
}
