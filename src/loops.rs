//! The loop as a part that can be swapped: what one step of a run does.
//!
//! A run is a series of steps over one session. The harness decides *when* there is a step and
//! keeps what every run must keep, whichever loop takes it: before each step it applies the
//! changes plugins asked for, a run asked to stop ends as stopped, a run that waits for a
//! person or a signal waits in the log, child sessions run when their parent waits for them,
//! and how the run ended is recorded. A [`Loop`] decides *what* each step does: when
//! to ask the gates, when to run tools, when to ask the model and with what, and when the run
//! is over.
//!
//! Loops are registered by name in the [`Loops`] registry, which the harness provides under the
//! name [`LOOPS`], and the harness asks the one named by
//! [`Harness::with_loop`](crate::Harness::with_loop) ([`DEFAULT_LOOP`] unless told otherwise)
//! on every step, as it asks a provider for every model request. So a plugin can contribute a
//! loop, and unloading the plugin takes it away. The harness registers [`StandardLoop`] as
//! [`DEFAULT_LOOP`].
//!
//! A loop is built from what [`Run`] offers: the session, asking the gates, running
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

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use core::ops::ControlFlow::{self, Break, Continue};

use async_trait::async_trait;
use corduroy_core::{CallError, ModelRequest, Registry, Role, Services, ToolCall};
use serde_json::Value;

use crate::harness::{Harness, HarnessError};
use crate::layer::{Due, Taken};
use crate::reach::not_given;
use crate::service_loop::ServiceLoop;
use crate::session::{Cut, End, Journal, Session};
use crate::shape::Shaped;
use crate::stop::Stop;
use crate::tools::{Called, blocking};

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
    /// The part of this name did something (a layer, `gates`, `tools`, `model`), and the
    /// run goes on.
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
    /// An error is a broken pipeline: the run stops and its caller gets it. A failure the model
    /// or a person should hear of ends the run with
    /// [`End::Failed`], or goes to the model as a message.
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError>;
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

    /// Wait for `work`, unless a person asks the run to stop first: then `None`, and `work`
    /// is dropped where it stood. What a layer or a loop waits for longer than a person
    /// would is waited for so.
    pub async fn unless_stopped<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        self.stop.unless_asked(work).await
    }

    /// How many times the model may answer in a run of this session: what the session was
    /// started with, and never more than the harness allows.
    #[must_use]
    pub fn max_turns(&self) -> u32 {
        let most = self.harness.max_turns();
        self.harness
            .setup(self.journal.id())
            .turns
            .map_or(most, |turns| turns.min(most))
    }

    /// The first point of the standard step for `session`. It only reads.
    fn due(&self, session: &Session) -> Due {
        let pending = session.pending_calls();
        if !pending.is_empty() {
            return Due::Gate(pending);
        }
        if !self.journal.awaiting().is_empty() {
            return Due::Wait;
        }
        let answered = session
            .conversation()
            .last()
            .is_none_or(|last| last.role == Role::Assistant);
        if answered {
            return Due::End(End::settled(session));
        }
        let limit = usize::try_from(self.max_turns()).unwrap_or(usize::MAX);
        if session.model_turns() >= limit {
            return Due::End(End::TurnLimit);
        }
        Due::Shape(self.harness.draft_for(session))
    }

    /// Ask each [`Layer`](crate::Layer) about `due`, in name order: the step the first to
    /// take it made, or what is due once they all left it.
    async fn offer(&self, mut due: Due) -> Result<ControlFlow<Step, Due>, HarnessError> {
        let layers = self.harness.layers();
        for name in layers.names() {
            let Some(layer) = layers.get(&name) else {
                continue;
            };
            let step = match layer.take(self, &due).await? {
                Taken::Left => continue,
                Taken::Changed(request) => match due.change(&name, request) {
                    Ok(()) => continue,
                    Err(refused) => Step::End(End::Failed(refused)),
                },
                Taken::Record(effects) => {
                    self.journal.apply(effects)?;
                    Step::Applied(name)
                }
                Taken::Step(step) => step,
            };
            return Ok(Break(step));
        }
        Ok(Continue(due))
    }

    /// Make `calls`, which the gates let through, unless a layer makes them.
    async fn make(&self, calls: Vec<ToolCall>) -> Result<Step, HarnessError> {
        match self.offer(Due::Calls(calls)).await? {
            Break(step) => Ok(step),
            Continue(Due::Calls(calls)) => self.call_tools(calls).await,
            Continue(other) => Ok(misplaced(&other)),
        }
    }

    /// Ask the model `shaped` and keep its answer, unless a layer does either its own way.
    async fn ask(&self, shaped: Shaped) -> Result<Step, HarnessError> {
        let asked = match self.offer(Due::Ask(shaped)).await? {
            Break(step) => return Ok(step),
            Continue(Due::Ask(asked)) => asked,
            Continue(other) => return Ok(misplaced(&other)),
        };
        let heard = self
            .harness
            .hear_model(self.journal, &asked, self.stop)
            .await?;
        let reply = match heard {
            Ok(reply) => reply,
            Err(ended) => return Ok(ended),
        };
        match self.offer(Due::Keep { asked, reply }).await? {
            Break(step) => Ok(step),
            Continue(Due::Keep { reply, .. }) => Harness::keep_reply(self.journal, reply),
            Continue(other) => Ok(misplaced(&other)),
        }
    }

    /// The standard step: each [point](crate::layer) in turn with the layers asked first, the
    /// gates between the calls the model asked for and making them.
    async fn standard(&self) -> Result<Step, HarnessError> {
        let session = self.session();
        let due = match self.offer(self.due(&session)).await? {
            Break(step) => return Ok(step),
            Continue(due) => due,
        };
        // Whatever is due: the gates also have a refusal's reason to pass on, once every
        // call has its result.
        if let Some(step) = self.ask_gates(&session)? {
            return Ok(step);
        }
        match due {
            Due::Gate(calls) => self.make(calls).await,
            Due::Wait => Ok(Step::Wait),
            Due::End(end) => Ok(Step::End(end)),
            Due::Shape(shaped) => self.ask(shaped).await,
            other => Ok(misplaced(&other)),
        }
    }

    /// Ask the gates about the calls the model asked for in `session`, once each, and store
    /// what they said: a call refused is answered, and one a gate asks a person about waits.
    /// `None` if there was nothing to do, and every call that is pending may be made. A loop
    /// of one's own comes here before it makes any call.
    ///
    /// # Errors
    ///
    /// [`HarnessError::Log`] if the log refused a commit.
    pub fn ask_gates(&self, session: &Session) -> Result<Option<Step>, HarnessError> {
        self.harness.ask_gates(self.journal, session)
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

    /// Make `call` as the plugin `plugin`, for the session: the loop's own call and not the
    /// model's, asked of the gates and recorded whole under the plugin. `Err` says why it
    /// could not be made at all, in which case nothing was recorded.
    pub(crate) async fn call_as(
        &self,
        plugin: &str,
        call: ToolCall,
    ) -> Result<Result<(), String>, HarnessError> {
        let harness = self.harness;
        if harness.tools().get(&call.name).is_none() {
            return Ok(Err(format!("there is no tool `{}`", call.name)));
        }
        let held = harness.events().held(self.journal.id());
        if held.check("tools", &call.name).is_err() {
            return Ok(Err(not_given(&call.name)));
        }
        let reached = harness.reach().for_plugin(plugin);
        let serve = self.journal.serve().stopped_by(self.stop.flag());
        // Whether the tool failed is in its `tool/result`, for whoever asked to read there.
        let made = blocking(move || {
            serve.run(|| drop(reached.call_tool_as(&call.id, &call.name, &call.input)))
        });
        made.await
            .map(|_| Ok(()))
            .map_err(|panic| HarnessError::Run(format!("a tool panicked: {panic}")))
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
    /// tool the session was given. Change it before [`ask_model`](Self::ask_model) to ask something else.
    #[must_use]
    pub fn request(&self, session: &Session) -> ModelRequest {
        self.harness.request_for(session)
    }

    /// Ask the model `shaped` and store its answer, with no layer asked about it: how a
    /// layer that takes [`Due::Ask`] asks. The record of the request names what changed it.
    /// The limits of [`ask_model`](Self::ask_model) hold here as well.
    ///
    /// # Errors
    ///
    /// As [`ask_model`](Self::ask_model).
    pub async fn ask_shaped(&self, shaped: &Shaped) -> Result<Step, HarnessError> {
        self.harness
            .ask_model(self.journal, shaped, self.stop)
            .await
    }

    /// Where the start of the conversation could give way to a summary now, if anywhere: a
    /// [cut](Cut) that parts no tool call from its result.
    #[must_use]
    pub fn cut(&self) -> Option<Cut> {
        self.journal.cut()
    }

    /// What `cut` would hide from the model, as text for a summariser: who said what, and
    /// which tools were called.
    #[must_use]
    pub fn transcript(&self, cut: &Cut) -> String {
        self.journal.transcript_before(cut.keep_from)
    }

    /// Call `method` of the service `name` with `payload`, as `caller`, for the session, off the loop's own
    /// thread where the host's runtime has one for work that blocks, since a service may
    /// ask a model. This is how a layer lets other plugins do part of its work.
    ///
    /// # Errors
    ///
    /// As [`Services`]' `call`; a service that panics, or answers
    /// what is not JSON, has [failed](CallError::Failed).
    pub async fn call_service(
        &self,
        caller: &str,
        name: &str,
        method: &str,
        payload: &Value,
    ) -> Result<Value, CallError> {
        let services = Arc::clone(self.harness.services());
        let (caller, name, method) = (caller.to_owned(), name.to_owned(), method.to_owned());
        let payload = payload.to_string();
        let serve = self.journal.serve();
        let answer = blocking(move || {
            serve
                .run(|| services.call(&caller, &name, &method, &payload))
                .0
        })
        .await
        .map_err(CallError::Failed)??;
        serde_json::from_str(&answer).map_err(|error| CallError::Failed(error.to_string()))
    }

    /// Ask the model `request`, of the provider the harness asks, and store its answer and
    /// what it cost as one commit, the layers asked first at [`Due::Shape`], [`Due::Ask`]
    /// and [`Due::Keep`]: what shapes a request does so whichever loop asks. A model that fails
    /// ends the run as [failed](End::Failed); a person stopping the run does not wait for the
    /// answer.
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
        match self
            .offer(Due::Shape(Shaped::plain(request.clone())))
            .await?
        {
            Break(step) => Ok(step),
            Continue(Due::Shape(shaped)) => self.ask(shaped).await,
            Continue(other) => Ok(misplaced(&other)),
        }
    }
}

/// The loop called `name`: the one registered so, or else the one a service answers for
/// ([`ServiceLoop`]).
pub(crate) fn named(loops: &Loops, services: &Services, name: &str) -> Option<Arc<dyn Loop>> {
    loops
        .get(name)
        .or_else(|| ServiceLoop::find(services, name))
}

/// The end of a run whose step came to a point it cannot be at.
fn misplaced(due: &Due) -> Step {
    Step::End(End::Failed(format!(
        "the step came to `{}` out of its order",
        due.name()
    )))
}

/// The loop a harness takes its steps with unless told otherwise.
///
/// At every step it tries, in order, and the first that does something is the step: asking
/// the gates about the tool calls the model asked for; making those calls; waiting, if a
/// call waits for a signal; ending the run, if the model has answered; ending it at the
/// [turn limit](Harness::max_turns); and asking the model. At each of these points the
/// [layers](crate::layer) are asked first.
///
/// To take part in a step, register a [`Layer`](crate::Layer). A loop of one's own is for
/// another order altogether, or wraps this one to watch its steps.
#[derive(Debug, Clone, Copy, Default)]
pub struct StandardLoop;

#[async_trait]
impl Loop for StandardLoop {
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
        run.standard().await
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
