//! Assembling the pieces into an agent, and the loop that runs it.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::error::Error;
use core::fmt;
use core::time::Duration;
#[cfg(feature = "std")]
use std::sync::{Mutex, MutexGuard, PoisonError};

use corduroy_core::call::Serve;
use corduroy_core::sync::Lock;
use corduroy_core::{
    App, Asks, ContextError, EventId, EventStream, Failure, FiberId, GATES, Gates, HTTP,
    HttpClients, LogError, MODELS, Message, ModelInfo, ModelReply, ModelRequest, Models, PROMPTS,
    Plugin, Prompts, Registry, Role, SECRETS, SERVICES, Secrets, Services, SessionId, TOOLS,
    ToolCall, ToolOutput, ToolResult, Tools,
};
#[cfg(feature = "std")]
use corduroy_core::{KERNELS, Kernels};

use crate::asks::{LogAsks, OpenAsk};
use crate::bound::Bounds;
use crate::children::{SESSION_START, SESSIONS, SessionsService};
use crate::compact::CompactOperation;
use crate::errand::{Done, Undone};
use crate::gates::GateOperation;
use crate::hearing::{Checkpoints, Heard, Unanswered};
use crate::live::Watch;
use crate::loops::{DEFAULT_LOOP, LOOPS, Loops, Run, StandardLoop, Step};
use crate::operation::{Next, Operation};
use crate::outside::{Arrivals, FRONTS, Fronts, OUTSIDE, Outside, Queueing, said_by_a_person};
use crate::prompt_order::{Arrangement, PromptOrder, SystemPrompt};
use crate::provider::{DEFAULT_PROVIDER, Provider};
use crate::reach::{REACH, Reach};
use crate::session::{
    Answer, Ask, Brought, Came, Effect, End, Journal, MAIN, Progress, Session, SessionInfo,
    Sessions, Wait, ended,
};
use crate::shape::{SHAPERS, Shaped, Shapers};
use crate::stop::Stop;
use crate::tools::{Called, NOT_RUN, NOT_RUN_ENDED, PluginTools};

/// Name under which the harness provides the [`Operations`] registry.
pub const OPERATIONS: &str = "operations";

/// Steps of the loop that extensions contribute.
///
/// A step is an [`Operation`]: it looks at the session at the start of a step of the loop
/// and either passes or returns [`Effect`]s for the journal to store. Registered steps are
/// tried in name order, after those the host added with [`Harness::with_operation`] and
/// ahead of the built-in ones, so one can act before tools run or the model is asked. A step
/// registered through a plugin's context leaves with the plugin.
///
/// Operations are native code and run with the host's authority; an add-on shapes the loop
/// through gates, tools and events instead.
pub type Operations = Registry<dyn Operation>;

/// Why the harness could not be set up or a run could not complete.
#[derive(Debug)]
pub enum HarnessError {
    /// The plugin tree rejected a provision or a plugin.
    Context(ContextError),
    /// The agent loop failed in a way no step recovered from.
    Run(String),
    /// The event log could not store a commit. Nothing after it was recorded or shown.
    Log(LogError),
    /// No session has this id.
    UnknownSession(SessionId),
    /// A session with this id already exists.
    DuplicateSession(SessionId),
    /// No session may be started under this id: one is lowercase letters, digits and `-`, in
    /// segments joined by `/`.
    SessionName(SessionId),
    /// The session has a run that never reached its end, so it cannot take a new prompt.
    /// [`Harness::continue_run`] finishes it, and [`Harness::stop`] ends it.
    Unfinished(SessionId),
    /// The session's run is waiting for answers to gates that asked about its tool calls, so
    /// it cannot take a new prompt. [`Harness::answer`] gives them.
    Waiting(SessionId),
    /// No gate of this session is waiting for an answer about this tool call.
    NotAsked {
        /// The session.
        session: SessionId,
        /// The tool call that was answered.
        call: String,
    },
}

impl fmt::Display for HarnessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Context(error) => write!(f, "plugin tree: {error}"),
            Self::Run(reason) => write!(f, "run failed: {reason}"),
            Self::Log(error) => write!(f, "{error}"),
            Self::UnknownSession(id) => write!(f, "there is no session `{id}`"),
            Self::DuplicateSession(id) => write!(f, "session `{id}` already exists"),
            Self::SessionName(id) => write!(
                f,
                "`{id}` cannot name a session: a name is lowercase letters, digits and `-`, \
                 in parts joined by `/`"
            ),
            Self::Unfinished(id) => {
                write!(
                    f,
                    "session `{id}` has an unfinished run: continue or stop it first"
                )
            }
            Self::Waiting(id) => {
                write!(
                    f,
                    "session `{id}` is waiting for an answer: answer it first"
                )
            }
            Self::NotAsked { session, call } => write!(
                f,
                "nothing in session `{session}` is waiting for an answer about `{call}`"
            ),
        }
    }
}

impl Error for HarnessError {}

impl From<ContextError> for HarnessError {
    fn from(error: ContextError) -> Self {
        Self::Context(error)
    }
}

impl From<LogError> for HarnessError {
    fn from(error: LogError) -> Self {
        Self::Log(error)
    }
}

impl From<anyhow::Error> for HarnessError {
    fn from(error: anyhow::Error) -> Self {
        // A refused commit keeps its type on the way up through the loop.
        match error.downcast::<LogError>() {
            Ok(error) => Self::Log(error),
            Err(error) => Self::Run(format!("{error:#}")),
        }
    }
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Status {
    /// The model answered without asking for anything further.
    Finished {
        /// The model's final answer.
        answer: String,
    },
    /// The model answered, and its answer was cut off at the most it may write in one
    /// answer, so it is not whole.
    CutOff {
        /// The answer, as far as it got.
        answer: String,
    },
    /// The model was still working when it ran out of turns.
    TurnLimitReached,
    /// The model was still working when the run ran out of time
    /// ([`Harness::with_time_limit`]).
    TimeLimitReached,
    /// The model was still working when the run had written all it may
    /// ([`Harness::with_output_limit`]).
    OutputLimitReached,
    /// The model could not be reached or failed. The reason is in the run's `run/end`.
    Failed {
        /// What went wrong.
        reason: String,
    },
    /// A person stopped the run with [`Harness::stop`].
    Stopped,
    /// The loop stopped with nothing left to do but no answer, for example because an
    /// operation stopped it.
    Yielded,
    /// The run waits, in the log, and survives a restart. Gates asked about tool calls,
    /// here or in a child session this run waits for, and a person's answer to each goes
    /// through [`Harness::answer`]; or a tool call waits for a signal that
    /// [`Harness::signal`] brings.
    Waiting {
        /// The calls waiting for a person's answer.
        asks: Vec<Ask>,
        /// The calls waiting for a signal.
        waits: Vec<Wait>,
    },
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Finished { answer } => write!(f, "finished: {answer}"),
            Self::CutOff { answer } => write!(f, "cut off: {answer}"),
            Self::TurnLimitReached => f.write_str("stopped: turn limit reached"),
            Self::TimeLimitReached => f.write_str("stopped: time limit reached"),
            Self::OutputLimitReached => f.write_str("stopped: output limit reached"),
            Self::Failed { reason } => write!(f, "failed: {reason}"),
            Self::Stopped => f.write_str("stopped"),
            Self::Yielded => f.write_str("yielded"),
            Self::Waiting { asks, waits } if asks.is_empty() => {
                let signals: Vec<&str> = waits.iter().map(|wait| wait.signal.as_str()).collect();
                write!(f, "waiting for {}", signals.join(", "))
            }
            Self::Waiting { asks, .. } => write!(f, "waiting for {} answer(s)", asks.len()),
        }
    }
}

/// The result of a completed run.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// How the run ended.
    pub status: Status,
    /// The session, including the whole conversation.
    pub session: Session,
}

/// What became of a message the host was given with a message id. See
/// [`Harness::run_message_with_id`].
///
/// **A prototype** of what is decided (G30 in `docs/open-questions.md`).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Once {
    /// It was recorded, and began this run.
    Ran(Outcome),
    /// The session held a message given with the same id, recorded as this event. Nothing
    /// was run, and nothing recorded but a `message/repeated`.
    Repeated(EventId),
}

/// What one step of the loop did. See [`Harness::step`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Stepped {
    /// The step of this name did something, and the run goes on.
    Applied(String),
    /// The run stopped: it ended, or it waits.
    Stopped,
}

/// An agent: a plugin tree, an event stream and a programmable loop around a model.
///
/// A harness holds any number of sessions, each a conversation of its own on the one stream.
/// It starts with the session [`MAIN`], which [`run`](Self::run) uses.
///
/// The harness itself does very little. It provides the registries plugins contribute to
/// ([`Tools`], [`Prompts`], the kernels (with `std`), [`Gates`],
/// [`Services`], [`Models`], [`Secrets`], [`HttpClients`], [`Operations`],
/// [`Loops`]), journals the conversation to the event stream, and drives a run step by step
/// until it ends or waits. What each step does is the [`Loop`](crate::Loop)'s, looked up in
/// [`Loops`] on every step: the [`StandardLoop`] unless [`with_loop`](Self::with_loop) names
/// another. It tries the operations, compaction, the gates, the tools, the turn limit and the
/// model, in that order.
pub struct Harness {
    /// Shared with the step that applies changes plugins asked for while the loop runs.
    #[cfg(feature = "std")]
    app: Arc<Mutex<App>>,
    #[cfg(not(feature = "std"))]
    app: Arc<Lock<App>>,
    events: Arc<EventStream>,
    tools: Arc<Tools>,
    prompts: Arc<Prompts>,
    #[cfg(feature = "std")]
    kernels: Arc<Kernels>,
    gates: Arc<Gates>,
    services: Arc<Services>,
    models: Arc<Models>,
    secrets: Arc<Secrets>,
    http: Arc<HttpClients>,
    sessions: Arc<Sessions>,
    /// The name of the entry of `models` the loop asks, looked up on every request.
    provider: String,
    model: String,
    /// The host's text, and the order the prompt parts follow it in.
    system: SystemPrompt,
    /// What a run is held to.
    budget: Budget,
    /// The host's timer, which wakes a model request at the run's time limit. A prototype:
    /// see [`Harness::with_timer`].
    timer: Option<Arc<dyn crate::timer::Timer>>,
    /// How often what the model is writing is checkpointed in the log.
    /// What is kept in the log, and shown, of work while it runs.
    reporting: Reporting,
    restart_limit: u32,
    /// The name of the loop that takes each step, looked up in `loops` on every step.
    looping: String,
    /// The loops a harness can run, by name.
    loops: Arc<Loops>,
    /// Steps the host added, tried first and in the order given.
    operations: Vec<Arc<dyn Operation>>,
    /// Steps plugins registered, tried next and in name order.
    contributed: Arc<Operations>,
    /// What changes a request before it is sent, by name. A prototype: see [`crate::shape`].
    shapers: Arc<Shapers>,
    /// The asks put to a person anywhere but a tool call. A prototype: see [`crate::asks`].
    asks: Arc<LogAsks>,
    /// What a person reaches the agent through besides the host, by plugin.
    fronts: Arc<Fronts>,
    /// What an extension is handed to act on runs from outside them. It holds the sessions
    /// being run now, each with what stops it, so that a stop can be asked for from there.
    outside: Arc<Outside>,
}

impl fmt::Debug for Harness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Harness")
            .field("tools", &self.tools)
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("budget", &self.budget)
            .finish_non_exhaustive()
    }
}

/// The registries of what a run's steps are made of.
/// What extensions use from outside a run, as `Harness::open` provides it.
type FromOutside = (Arc<Fronts>, Arc<Outside>);

type Steps = (Arc<Operations>, Arc<Loops>, Arc<Shapers>);

/// While alive, the session it names is being run, and [`Harness::stop`] reaches it.
struct Running<'harness> {
    running: &'harness Lock<BTreeMap<SessionId, Stop>>,
    session: SessionId,
}

/// What is kept in the log, and shown, of work while it runs.
#[derive(Debug, Clone, Copy, Default)]
struct Reporting {
    /// How often what a model is writing is checkpointed.
    checkpoints: Checkpoints,
    /// Whether a tool call's progress is shown and checkpointed. A prototype: see
    /// [`Harness::with_tool_progress`].
    tools: bool,
}

/// What a run is held to: its turns, and its time and what the model may write in it where
/// the host set them.
#[derive(Debug, Clone, Copy)]
struct Budget {
    /// How many model turns it may take.
    turns: u32,
    /// For how long it may be driven.
    time: Option<Duration>,
    /// How many tokens the model may write in it.
    output: Option<u64>,
    /// How long the harness waits for one tool call. See [`Harness::with_tool_limit`].
    tool: Option<Duration>,
    /// How many steps in a row may ask the model nothing. A prototype: see
    /// [`Harness::with_step_limit`].
    steps: Option<u32>,
}

impl Budget {
    const fn new() -> Self {
        Self {
            turns: 25,
            time: None,
            output: None,
            tool: None,
            steps: None,
        }
    }
}

/// The steps in a row of one run that asked the model nothing, held to a bound
/// ([`Harness::with_step_limit`], a prototype: G33). Counted only where the host set one.
struct Idle {
    /// The bound, if there is one.
    limit: Option<u32>,
    /// The session's model turns when the count last began again.
    turns: usize,
    /// Steps since then.
    steps: u32,
}

impl Idle {
    fn new(limit: Option<u32>, journal: &Journal) -> Self {
        let turns = limit.map_or(0, |_| journal.session().model_turns());
        Self {
            limit,
            turns,
            steps: 0,
        }
    }

    /// `step`, or the run's end as failed where it is one step past the bound.
    fn bounded(&mut self, step: Step, journal: &Journal) -> Step {
        let (Some(limit), Step::Applied(name)) = (self.limit, &step) else {
            return step;
        };
        let turns = journal.session().model_turns();
        if turns != self.turns || name == "queue" {
            self.turns = turns;
            self.steps = 0;
            return step;
        }
        self.steps = self.steps.saturating_add(1);
        if self.steps <= limit {
            return step;
        }
        Step::End(End::Failed(format!(
            "{limit} steps in a row asked the model nothing; the last was taken by `{name}`, \
             and the run was ended so that it cannot go on for ever"
        )))
    }
}

/// How many times in a row a run is stepped again because what it waited for came while
/// the step that found it waiting was returning.
const OVERTAKEN: u8 = 3;

/// Results for the unanswered tool calls of `journal`'s session that must not simply be
/// run: those the log already has a result for, and those that were started and are not
/// safe to make again, as `replay_safe` says of a tool by name. A call that never started
/// is left for the tools step to run, unless `not_run` says what to answer it with instead.
pub(crate) fn settled(
    journal: &Journal,
    not_run: &str,
    replay_safe: &dyn Fn(&str) -> bool,
) -> Option<Message> {
    let mut results = Message::user();
    for call in journal.session().pending_calls() {
        let result = match journal.progress(&call.id) {
            Progress::NotStarted if not_run.is_empty() => continue,
            Progress::NotStarted => ToolResult::failed_as(call.id, Failure::NotRun, not_run),
            Progress::Started if not_run.is_empty() && replay_safe(&call.name) => {
                continue;
            }
            Progress::Started => ToolResult::failed_as(
                call.id,
                Failure::Interrupted,
                format!(
                    "interrupted: the harness stopped while `{}` was running, and it is \
                     not safe to run twice. Check what it did before calling it again.",
                    call.name
                ),
            ),
            Progress::Finished(result) => result,
        };
        results = results.result(result);
    }
    (!results.is_empty()).then_some(results)
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let stop = self.running.with(|running| running.remove(&self.session));
        drop(stop);
    }
}

impl Harness {
    /// A harness around `provider` with an empty event stream. See [`resume`](Self::resume).
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::Context`] if the registries cannot be provided.
    pub fn new(provider: Arc<dyn Provider>) -> Result<Self, HarnessError> {
        Self::resume(provider, Arc::new(EventStream::new()))
    }

    /// A harness that continues from an existing event stream, such as one rebuilt with
    /// [`EventStream::load`] or opened from a log on disk. Its sessions are the ones the
    /// stream holds, and each conversation is whatever that session's `message` events add
    /// up to.
    ///
    /// `provider` is registered in [`Models`] as [`DEFAULT_PROVIDER`], which the loop asks
    /// unless [`with_provider`](Self::with_provider) names another. It belongs to the host
    /// rather than to a plugin; to have plugins supply the model, start with
    /// [`open`](Self::open) and load a [`provider`](crate::provider()) plugin.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::Log`] if the stream cannot store the start of the main
    /// session, or [`HarnessError::Context`] if the registries cannot be provided.
    pub fn resume(
        provider: Arc<dyn Provider>,
        events: Arc<EventStream>,
    ) -> Result<Self, HarnessError> {
        let harness = Self::open(events)?;
        harness
            .models
            .insert(DEFAULT_PROVIDER, crate::provider::as_model(provider))
            .map_err(|duplicate| HarnessError::Run(duplicate.to_string()))?;
        Ok(harness)
    }

    /// Open a harness over `events` without a provider. A loop can complete deterministic
    /// work without asking a model. To make model requests, register a plugin in
    /// [`Models`], such as [`provider`](crate::provider()). Asking for a missing provider
    /// ends the run as [`Status::Failed`].
    ///
    /// # Errors
    ///
    /// As [`resume`](Self::resume).
    pub fn open(events: Arc<EventStream>) -> Result<Self, HarnessError> {
        let sessions = Arc::new(Sessions::load(Arc::clone(&events))?);
        let tools = Arc::new(Tools::new());
        let prompts = Arc::new(Prompts::new());
        #[cfg(feature = "std")]
        let kernels = Arc::new(Kernels::new());
        let gates = Arc::new(Gates::new());
        let services = Arc::new(Services::new());
        let models = Arc::new(Models::new());
        let secrets = Arc::new(Secrets::new());
        let http = Arc::new(HttpClients::new());
        let mut app = App::with_events(Arc::clone(&events));
        app.provide(TOOLS, Arc::clone(&tools))?;
        app.provide(PROMPTS, Arc::clone(&prompts))?;
        #[cfg(feature = "std")]
        app.provide(KERNELS, Arc::clone(&kernels))?;
        app.provide(GATES, Arc::clone(&gates))?;
        app.provide(SERVICES, Arc::clone(&services))?;
        app.provide(MODELS, Arc::clone(&models))?;
        app.provide(SECRETS, Arc::clone(&secrets))?;
        app.provide(HTTP, Arc::clone(&http))?;
        let (contributed, loops, shapers) = Self::provide_steps(&mut app)?;
        let (fronts, outside) = Self::provide_outside(&mut app, &sessions)?;
        Self::register_own(&loops, &services, &sessions, &gates, &outside)?;
        app.provide(
            REACH,
            Arc::new(Reach::new(&events, &tools, &gates, &services, &models)),
        )?;
        Ok(Self {
            #[cfg(feature = "std")]
            app: Arc::new(Mutex::new(app)),
            #[cfg(not(feature = "std"))]
            app: Arc::new(Lock::new(app)),
            // Before the stream is handed over: the asks are kept in it.
            asks: Arc::new(LogAsks::new(Arc::clone(&events))),
            events,
            tools,
            prompts,
            #[cfg(feature = "std")]
            kernels,
            gates,
            services,
            models,
            secrets,
            http,
            sessions,
            provider: DEFAULT_PROVIDER.to_owned(),
            model: "default".to_owned(),
            system: SystemPrompt::default(),
            budget: Budget::new(),
            timer: None,
            reporting: Reporting::default(),
            looping: DEFAULT_LOOP.to_owned(),
            loops,
            restart_limit: 5,
            operations: Vec::new(),
            contributed,
            shapers,
            fronts,
            outside,
        })
    }

    /// Provide what extensions use from outside a run: the [`Fronts`] registry and
    /// [`Outside`].
    fn provide_outside(
        app: &mut App,
        sessions: &Arc<Sessions>,
    ) -> Result<FromOutside, HarnessError> {
        let fronts = Arc::new(Fronts::new());
        app.provide(FRONTS, Arc::clone(&fronts))?;
        let outside = Arc::new(Outside::new(Arc::clone(sessions)));
        app.provide(OUTSIDE, Arc::clone(&outside))?;
        Ok((fronts, outside))
    }

    /// Provide the registries of what a run's steps are made of: the operations plugins
    /// contribute, the loops, and what shapes a request.
    fn provide_steps(app: &mut App) -> Result<Steps, HarnessError> {
        let contributed = Arc::new(Operations::new());
        let loops = Arc::new(Loops::new());
        let shapers = Arc::new(Shapers::new());
        app.provide(OPERATIONS, Arc::clone(&contributed))?;
        app.provide(LOOPS, Arc::clone(&loops))?;
        app.provide(SHAPERS, Arc::clone(&shapers))?;
        Ok((contributed, loops, shapers))
    }

    /// What the harness registers itself, as the host rather than as a plugin: the
    /// [`StandardLoop`] as [`DEFAULT_LOOP`], and the [`SESSIONS`] service.
    fn register_own(
        loops: &Loops,
        services: &Services,
        sessions: &Arc<Sessions>,
        gates: &Arc<Gates>,
        outside: &Arc<Outside>,
    ) -> Result<(), HarnessError> {
        let duplicate =
            |duplicate: corduroy_core::Duplicate| HarnessError::Run(duplicate.to_string());
        loops
            .insert(DEFAULT_LOOP, Arc::new(StandardLoop))
            .map_err(duplicate)?;
        // The loop's own decision point, beside the core's two.
        gates
            .declare_point(SESSION_START, "before a session is started")
            .map_err(duplicate)?;
        let children: Arc<dyn corduroy_core::Service> = Arc::new(SessionsService {
            sessions: Arc::clone(sessions),
            gates: Arc::clone(gates),
            outside: Arc::clone(outside),
        });
        services.insert(SESSIONS, children).map_err(duplicate)
    }

    /// Ask the model registered as `name` in [`Models`], rather than
    /// [`DEFAULT_PROVIDER`].
    #[must_use]
    pub fn with_provider(mut self, name: impl Into<String>) -> Self {
        self.provider = name.into();
        self
    }

    /// Ask the provider for `model`.
    #[must_use]
    pub fn with_model(mut self, model: &str) -> Self {
        model.clone_into(&mut self.model);
        self
    }

    /// Start every system prompt with `text`. Plugins' prompt parts follow it.
    #[must_use]
    pub fn with_system_prompt(mut self, text: impl Into<String>) -> Self {
        self.system.text = text.into();
        self
    }

    /// Send the prompt parts in `order`. A prototype (B10 in `docs/open-questions.md`; X30
    /// in `docs/prototypes.md`): without it they are sent by name.
    #[must_use]
    pub fn with_prompt_order(mut self, order: PromptOrder) -> Self {
        self.system.arrangement = Arrangement::new(order);
        self
    }

    /// Take each step with the loop registered as `name` in [`Loops`], rather than
    /// [`DEFAULT_LOOP`] (the [`StandardLoop`]). The loop is looked up on every step, so one a
    /// plugin registers takes over from the next step on, and unloading it ends the run as
    /// failed at its next step.
    #[must_use]
    pub fn with_loop(mut self, name: impl Into<String>) -> Self {
        self.looping = name.into();
        self
    }

    /// Stop a run after this many model turns without an answer. A loop reads it through
    /// [`max_turns`](Self::max_turns); the [`StandardLoop`] ends the run there.
    #[must_use]
    pub const fn with_max_turns(mut self, max_turns: u32) -> Self {
        self.budget.turns = max_turns;
        self
    }

    /// End a run once it has been driven for this long without an answer: the model is not
    /// asked again, and a request that is still being answered then is dropped. The run
    /// ends as [`Status::TimeLimitReached`], whichever loop takes its steps.
    ///
    /// The time is counted from when the run is taken on ([`run_in`](Self::run_in),
    /// [`continue_run`](Self::continue_run), [`answer`](Self::answer),
    /// [`signal`](Self::signal), [`take_on`](Self::take_on)), with the child sessions it
    /// runs on the way: time spent waiting for a person, or between a crash and being
    /// picked up, is not counted, and a run picked up again has the whole of it. A host
    /// that takes steps itself ([`step`](Self::step)) keeps its own time. A tool call
    /// under way is not cut short. Without the `std` feature the time is read from the
    /// event stream's clock ([`EventStream::with_clock`], the clock a host hands in) and
    /// looked at before each step: the limit is kept between steps, a request under way is
    /// not dropped, and with no clock handed in it is not kept at all.
    #[must_use]
    pub const fn with_time_limit(mut self, limit: Duration) -> Self {
        self.budget.time = Some(limit);
        self
    }

    /// Say how often what the model is writing is checkpointed in the log while it writes
    /// (`model/progress`): every five seconds unless said otherwise. What a request that
    /// never answered had written is kept whatever this says (`model/partial`).
    #[must_use]
    pub const fn with_checkpoints(mut self, checkpoints: Checkpoints) -> Self {
        self.reporting.checkpoints = checkpoints;
        self
    }

    /// Watch what the model of `session` writes while it writes it, or of every session
    /// where none is named: the [live channel](crate::live). A preview only; the whole
    /// answer is the `message` event that follows.
    #[must_use]
    pub fn watch(&self, session: Option<&SessionId>) -> Watch {
        self.outside.live.watch(session)
    }

    /// End a run once the model has written this many tokens in it without an answer,
    /// thinking included, as its provider counts them ([`Usage`](corduroy_core::Usage)):
    /// the model is not asked again, and the run ends as [`Status::OutputLimitReached`],
    /// whichever loop takes its steps. The request that passes the limit is answered
    /// whole, and the tools it asked for are called. Counted from the last message a
    /// person wrote ([`Session::turn_output_tokens`]), so a run picked up again goes on
    /// from what it had written.
    #[must_use]
    pub const fn with_output_limit(mut self, tokens: u64) -> Self {
        self.budget.output = Some(tokens);
        self
    }

    /// Stop waiting for a tool call once it has run for this long: the call is answered as
    /// failed, saying it timed out, and the run goes on with the model told so. The tool
    /// is told to stop through its current call ([`corduroy_core::call::stopping`]), as it is
    /// when a person stops the run; one that does not look goes on where it runs, and
    /// what it returns then is dropped. A call that waits for a signal has returned, and
    /// is not held to this.
    ///
    /// The record says `"error": "timed-out"` when the harness stops waiting. The tool
    /// may still be running and its effects remain. By default there is no call limit.
    /// Enforcing this limit requires a timer and a separate thread for blocking work.
    /// Today that requires the `tokio` feature and a Tokio runtime. A tool running
    /// synchronously on the loop's thread can hold the loop until it returns.
    #[must_use]
    pub const fn with_tool_limit(mut self, limit: Duration) -> Self {
        self.budget.tool = Some(limit);
        self
    }

    /// Show what a running tool call reports of how far it has got
    /// ([`corduroy_core::call::progress`]) to whoever watches its session
    /// ([`Seen::Progress`](crate::Seen::Progress)), and checkpoint it in the log as
    /// `tool/progress` at the grain of the [checkpoints](Self::with_checkpoints). Without it
    /// a report goes nowhere.
    ///
    /// **A prototype** of one answer to E14 in `docs/open-questions.md` (can a running tool
    /// report progress?): nothing here is promised, and `docs/prototypes.md` (X33) says what
    /// it found.
    #[must_use]
    pub const fn with_tool_progress(mut self, on: bool) -> Self {
        self.reporting.tools = on;
        self
    }

    /// How long the harness waits for a tool call, if limited. See
    /// [`with_tool_limit`](Self::with_tool_limit).
    #[must_use]
    pub const fn tool_limit(&self) -> Option<Duration> {
        self.budget.tool
    }

    /// End a run as failed once this many steps in a row have asked the model nothing: an
    /// operation, the gates, the tools or a loop that never asks did something, and did it
    /// again, with no model turn between. The reason names what took the last step. 0 is
    /// no bound, as when it is not set.
    ///
    /// `max_turns` counts the model's answers and `max_output_tokens` what it wrote, so a
    /// step that never asks the model is bounded by neither, and without a time limit a
    /// run of such steps goes on for ever. This is kept by the harness, outside any loop,
    /// since it must hold whichever loop takes the steps. A step that says a queued message
    /// begins the run's next part starts the count again, as a model turn does.
    ///
    /// **A prototype** of one answer to G33 in `docs/open-questions.md` (what bounds a
    /// run's steps?): nothing here is promised, and `docs/prototypes.md` (X43) says what it
    /// found. Without it a run's steps are bounded only by its time.
    #[must_use]
    pub const fn with_step_limit(mut self, steps: u32) -> Self {
        self.budget.steps = if steps == 0 { None } else { Some(steps) };
        self
    }

    /// Hand the harness the host's timer ([`Timer`](crate::Timer)): what wakes a model
    /// request still being answered when the run's time limit
    /// ([`with_time_limit`](Self::with_time_limit)) comes, so that it is dropped there. It
    /// takes the place of the thread the harness would start for that with `std`, and
    /// without `std`, where there is no such thread, it is what keeps the limit during a
    /// request and not only between steps. The time is still read from the harness's clock:
    /// the system's, or without `std` the event stream's
    /// ([`EventStream::with_clock`](corduroy_core::EventStream::with_clock)).
    ///
    /// **A prototype** of one part of one answer to G26 in `docs/open-questions.md` (where
    /// the loop gets what a runtime gives): nothing here is promised, and
    /// `docs/prototypes.md` (X44) says what it found. A tool call's bound
    /// ([`with_tool_limit`](Self::with_tool_limit)) does not use it yet.
    #[must_use]
    pub fn with_timer(mut self, timer: Arc<dyn crate::timer::Timer>) -> Self {
        self.timer = Some(timer);
        self
    }

    /// How many steps in a row may ask the model nothing, if that is bounded. A prototype:
    /// see [`with_step_limit`](Self::with_step_limit).
    #[must_use]
    pub const fn step_limit(&self) -> Option<u32> {
        self.budget.steps
    }

    /// Give up on an unfinished run once it has been picked up this many times without
    /// reaching its end, so a step that crashes the process every time does not do so
    /// forever. See [`continue_run`](Self::continue_run).
    #[must_use]
    pub const fn with_restart_limit(mut self, restart_limit: u32) -> Self {
        self.restart_limit = restart_limit;
        self
    }

    /// Add a step to the loop, ahead of the built-in ones. Steps are tried in order and the
    /// first that does something wins, so an operation added here can act before tools run
    /// or the model is called: approve calls, compact history, answer a command.
    ///
    /// This is for the host. An extension registers its steps in [`Operations`] instead
    /// ([`operations`](Self::operations)), so that they leave with it.
    #[must_use]
    pub fn with_operation(mut self, operation: Arc<dyn Operation>) -> Self {
        self.operations.push(operation);
        self
    }

    /// Load a plugin.
    pub fn plugin(&self, plugin: impl Plugin + 'static) -> FiberId {
        self.with_app(|app| app.plugin(plugin))
    }

    /// The plugin tree, for unloading and reloading plugins. Changes plugins ask for through
    /// [`Requests`](corduroy_core::Requests) are applied before each step of the loop, and by
    /// any change made here.
    #[cfg(feature = "std")]
    pub fn app(&self) -> MutexGuard<'_, App> {
        self.app.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `work` with the plugin tree, as [`app`](Self::app) does, in a build with or
    /// without the standard library. Without it the tree is held in a critical section, so
    /// keep `work` short.
    pub fn with_app<R>(&self, work: impl FnOnce(&mut App) -> R) -> R {
        #[cfg(feature = "std")]
        {
            work(&mut self.app())
        }
        #[cfg(not(feature = "std"))]
        {
            self.app.with(work)
        }
    }

    /// The stream every event of this harness is recorded on.
    #[must_use]
    pub const fn events(&self) -> &Arc<EventStream> {
        &self.events
    }

    /// The tools plugins have registered.
    #[must_use]
    pub const fn tools(&self) -> &Arc<Tools> {
        &self.tools
    }

    /// The kernels plugins have registered. Kernels need the `std` feature.
    #[cfg(feature = "std")]
    #[must_use]
    pub const fn kernels(&self) -> &Arc<Kernels> {
        &self.kernels
    }

    /// The gates plugins have registered.
    #[must_use]
    pub const fn gates(&self) -> &Arc<Gates> {
        &self.gates
    }

    /// The services plugins provide to each other.
    #[must_use]
    pub const fn services(&self) -> &Arc<Services> {
        &self.services
    }

    /// The models: the one the loop asks, and those plugins may ask for a completion of
    /// their own, which may be the same.
    #[must_use]
    pub const fn models(&self) -> &Arc<Models> {
        &self.models
    }

    /// The secrets plugins may use without seeing.
    #[must_use]
    pub const fn secrets(&self) -> &Arc<Secrets> {
        &self.secrets
    }

    /// The HTTP clients the `http` capability sends through, by URL scheme.
    #[must_use]
    pub const fn http(&self) -> &Arc<HttpClients> {
        &self.http
    }

    /// Say whether this host takes on messages recorded from outside a run
    /// ([`Outside::say`]): whether it will call [`take_on`](Self::take_on) for the session
    /// when one is. A host that talks with a person does; one that runs a single prompt and
    /// leaves does not. Until a host says so, such a message is refused, since it would be
    /// recorded and run by nobody.
    pub fn takes_messages(&self, takes: bool) {
        self.outside.hears(takes);
    }

    /// What is recorded for sessions from outside their runs from now on, for this host to
    /// take on ([`take_on`](Self::take_on)). A prototype: see [`Arrivals`].
    #[must_use]
    pub fn arrivals(&self) -> Arrivals {
        Arrivals::listen(&self.events)
    }

    /// Say what becomes of a message recorded from outside a run ([`Outside::say`]) for a
    /// session that is working or waiting: it is refused, unless this says it is kept.
    /// Kept, it waits in the log (`message/waiting`), and the driver that has the run lets
    /// it be said: when the run has ended, as the first message of the next
    /// ([`Queueing::AfterRun`]), or between two steps of the run under way, before the
    /// model is next asked ([`Queueing::NextRequest`]). A run that was stopped begins
    /// nothing by itself: a message that waited then is said when the session is next taken
    /// on ([`take_on`](Self::take_on)).
    ///
    /// **A prototype**: see [`Queueing`].
    pub fn queues_messages(&self, queueing: Queueing) {
        self.outside.queue(queueing);
    }

    /// Say that this host shows a person what a gate asks at `add-on/load` and
    /// `session/start`, and takes their answers ([`open_asks`](Self::open_asks),
    /// [`answer_ask`](Self::answer_ask)). Until a host says so, an ask there reaches nobody
    /// and is a denial. A prototype: see [`crate::asks`].
    pub fn answers_asks(&self) {
        let asks: Arc<dyn Asks> = Arc::<LogAsks>::clone(&self.asks);
        self.gates.answered_through(asks);
    }

    /// The asks that wait for a person's answer, oldest first. A prototype: see
    /// [`crate::asks`].
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::Log`] if the log could not be read.
    pub fn open_asks(&self) -> Result<Vec<OpenAsk>, HarnessError> {
        Ok(self.asks.open()?)
    }

    /// Record a person's `answer` to the ask `id`. Whatever was asked about is not done by
    /// this: it goes through, or is refused with the person's reason, the next time it is
    /// asked for. Returns whether an ask of that id was waiting.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::Log`] if the answer could not be stored.
    pub fn answer_ask(&self, id: &str, answer: &Answer) -> Result<bool, HarnessError> {
        Ok(self.asks.answer(id, answer, None)?)
    }

    /// What a person reaches the agent through besides the host: the front ends plugins
    /// registered, by plugin. A host opens each when it is about to drive runs.
    #[must_use]
    pub const fn fronts(&self) -> &Arc<Fronts> {
        &self.fronts
    }

    /// The loops a run can take its steps with, by name. See [`with_loop`](Self::with_loop).
    #[must_use]
    pub const fn loops(&self) -> &Arc<Loops> {
        &self.loops
    }

    /// How many model turns a run may take without an answer.
    #[must_use]
    pub const fn max_turns(&self) -> u32 {
        self.budget.turns
    }

    /// For how long a run may be driven, if that is limited.
    #[must_use]
    pub const fn time_limit(&self) -> Option<Duration> {
        self.budget.time
    }

    /// How many tokens the model may write in a run, if that is limited.
    #[must_use]
    pub const fn output_limit(&self) -> Option<u64> {
        self.budget.output
    }

    /// The steps of the loop plugins have registered.
    #[must_use]
    pub const fn operations(&self) -> &Arc<Operations> {
        &self.contributed
    }

    /// Start a session called `id`, recording `parent` as the session it came from. The new
    /// session has an empty conversation of its own.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::DuplicateSession`] if `id` is taken,
    /// [`HarnessError::SessionName`] if it is not one a session may have,
    /// [`HarnessError::UnknownSession`] if `parent` does not exist, or [`HarnessError::Log`]
    /// if the start could not be stored.
    pub fn start_session(
        &self,
        id: impl Into<SessionId>,
        parent: Option<&SessionId>,
    ) -> Result<SessionId, HarnessError> {
        self.sessions.start(id.into(), parent)
    }

    /// Start a session called `id` as a branch of `from`, beginning with the conversation
    /// `from` held once its event `at` was stored. A prototype: see [`Sessions::branch`].
    ///
    /// # Errors
    ///
    /// As [`Sessions::branch`].
    pub fn branch_session(
        &self,
        id: impl Into<SessionId>,
        from: &SessionId,
        at: EventId,
    ) -> Result<SessionId, HarnessError> {
        self.sessions.branch(id.into(), from, at)
    }

    /// Every session, in order of id.
    #[must_use]
    pub fn session_list(&self) -> Vec<SessionInfo> {
        self.sessions.list()
    }

    /// The journal that records `session` on the event stream.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::UnknownSession`] if there is no such session, or
    /// [`HarnessError::Run`] if its events cannot be decoded.
    pub fn journal(&self, session: &SessionId) -> Result<Arc<Journal>, HarnessError> {
        self.sessions.journal(session)
    }

    /// Add `prompt` to the main session's conversation as the user and run the loop until
    /// the model answers, runs out of turns or fails. See [`run_in`](Self::run_in).
    ///
    /// # Errors
    ///
    /// As [`run_in`](Self::run_in).
    pub async fn run(&self, prompt: &str) -> Result<Outcome, HarnessError> {
        self.run_in(&SessionId::new(MAIN), prompt).await
    }

    /// Add `prompt` to the conversation of `session` as the user and run the loop until the
    /// model answers, runs out of turns, fails or is stopped.
    ///
    /// Tool failures and model failures are recorded in the log, not returned from here:
    /// see [`Status`].
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::UnknownSession`] if there is no such session,
    /// [`HarnessError::Waiting`] if its last run waits for an answer,
    /// [`HarnessError::Unfinished`] if its last run never reached its end otherwise,
    /// [`HarnessError::Run`] if a step fails outright, or [`HarnessError::Log`] if the event
    /// log could not store a step.
    pub async fn run_in(&self, session: &SessionId, prompt: &str) -> Result<Outcome, HarnessError> {
        self.run_message_in(session, Message::user().text(prompt))
            .await
    }

    /// As [`run_in`](Self::run_in), for what a person says that is more than text: a
    /// message with a picture in it, say. `message` is the person's, so it holds text and
    /// images and no tool call or result.
    ///
    /// **A prototype** of the direction of G13 in `docs/open-questions.md` ("a way to run a
    /// `Message`"): its name and what it refuses are not promised.
    ///
    /// # Errors
    ///
    /// As [`run_in`](Self::run_in), and [`HarnessError::Run`] if `message` is not a
    /// person's: it is the model's, or holds a tool call or a tool's result.
    pub async fn run_message_in(
        &self,
        session: &SessionId,
        message: Message,
    ) -> Result<Outcome, HarnessError> {
        if !said_by_a_person(&message) {
            return Err(HarnessError::Run(
                "a run begins with what a person says: text and images, and at least one"
                    .to_owned(),
            ));
        }
        let journal = self.journal(session)?;
        if !journal.waiting().is_empty() || !journal.awaiting().is_empty() {
            return Err(HarnessError::Waiting(session.clone()));
        }
        if journal.unfinished() {
            return Err(HarnessError::Unfinished(session.clone()));
        }
        journal.record(&message)?;
        self.drive(&journal, &self.stop_now()).await
    }

    /// As [`run_message_in`](Self::run_message_in), for a message the host was given with
    /// the message id `id`: if the session already holds a message the host was given with
    /// that id, nothing is run and nothing recorded but a `message/repeated`, and what is
    /// returned names the message recorded before. `corduroy run --id` is this.
    ///
    /// **A prototype** of what is decided (G30 in `docs/open-questions.md`). An id given
    /// here is the host's own, apart from any a front end gives ([`Outside::say_once`]).
    ///
    /// # Errors
    ///
    /// As [`run_message_in`](Self::run_message_in). A repeat is not an error.
    pub async fn run_message_with_id(
        &self,
        session: &SessionId,
        message: Message,
        id: &str,
    ) -> Result<Once, HarnessError> {
        if let Some(recorded) = self.repeated(session, id)? {
            return Ok(Once::Repeated(recorded));
        }
        if !said_by_a_person(&message) {
            return Err(HarnessError::Run(
                "a run begins with what a person says: text and images, and at least one"
                    .to_owned(),
            ));
        }
        let journal = self.journal(session)?;
        if !journal.waiting().is_empty() || !journal.awaiting().is_empty() {
            return Err(HarnessError::Waiting(session.clone()));
        }
        if journal.unfinished() {
            return Err(HarnessError::Unfinished(session.clone()));
        }
        journal.record_given(&message, None, Some(id))?;
        Ok(Once::Ran(self.drive(&journal, &self.stop_now()).await?))
    }

    /// Whether `session` already holds a message the host was given with the message id
    /// `id`. If it does, the repeat is recorded (`message/repeated`) and the event the message
    /// was first recorded as is returned. See
    /// [`run_message_with_id`](Self::run_message_with_id).
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::UnknownSession`] if there is no such session, or
    /// [`HarnessError::Log`] if the repeat could not be recorded.
    pub fn repeated(&self, session: &SessionId, id: &str) -> Result<Option<EventId>, HarnessError> {
        let journal = self.journal(session)?;
        let Some(recorded) = journal.said_as(None, id) else {
            return Ok(None);
        };
        journal.repeated(None, id, recorded)?;
        Ok(Some(recorded))
    }

    /// Ask the run of `session` to stop, and return whether there was one to stop.
    ///
    /// A run that is going (on another task or thread) stops at the next step: a tool that
    /// is running is told through its current call ([`corduroy_core::call::stopping`]) and
    /// finishes early if it can, the calls of the step not yet begun are answered as not
    /// run, a model request in flight is abandoned, and the child sessions the run is
    /// running stop too. The run then ends as [`Status::Stopped`], and the session takes a
    /// new prompt; the model hears, through the results, which calls never ran.
    ///
    /// A run that is not going but has not ended (it waits for an answer or a signal, or a
    /// crash cut it short) is ended here, the same way, along with the child sessions it
    /// waits for. Calls the log shows finished keep their results.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::UnknownSession`] if there is no such session, or
    /// [`HarnessError::Log`] if the stop could not be recorded.
    pub fn stop(&self, session: &SessionId) -> Result<bool, HarnessError> {
        self.outside.runs.stop(session, None)
    }

    /// Run one step of the loop for `session`: the step that applies first does its work,
    /// and its effects are stored. Returns what it did. A step that ends the run records
    /// the end.
    ///
    /// This is the loop [`run_in`](Self::run_in) runs, one step at a time, for a caller who
    /// wants to watch or interleave it. Record the person's message first with the session's
    /// [`journal`](Self::journal).
    ///
    /// # Errors
    ///
    /// As [`run_in`](Self::run_in).
    pub async fn step(&self, session: &SessionId) -> Result<Stepped, HarnessError> {
        let journal = self.journal(session)?;
        let stop = self
            .outside
            .runs
            .running
            .with(|running| running.get(session).cloned())
            .unwrap_or_default();
        Ok(match self.step_once(&journal, &stop).await? {
            Step::Applied(name) => Stepped::Applied(name),
            Step::Wait => Stepped::Stopped,
            Step::End(end) => {
                self.end(&journal, &end)?;
                Stepped::Stopped
            }
        })
    }

    /// Pick up the run of `session` that never reached its end, because the process died or
    /// [`run_in`](Self::run_in) returned an error, and take it to its end without a new
    /// prompt. If the session has no such run, nothing happens and the outcome is that of
    /// its last one.
    ///
    /// The log says how far each tool call the model is still waiting on got:
    ///
    /// - It returned, and only handing the result to the model was cut short: the result is
    ///   taken from the log and the tool is not run again.
    /// - It never started: it runs now, like any other call.
    /// - It was started and nothing more is known: it is made again if its tool is
    ///   [`replay_safe`](corduroy_core::ToolSpec::replay_safe). Otherwise it is answered
    ///   with an error saying it was interrupted, and the model decides what to do, as with
    ///   any other tool failure.
    ///
    /// Each call counts as a restart of the run. Past the
    /// [restart limit](Self::with_restart_limit) the run ends as [`Status::Failed`].
    ///
    /// A run that is waiting for an answer is not picked up, nor counted: the outcome is
    /// [`Status::Waiting`] until [`answer`](Self::answer) is called. A run waiting for a
    /// child session takes the child on from where it stopped, and then itself.
    ///
    /// # Errors
    ///
    /// As [`run_in`](Self::run_in), except that an unfinished run is what this is for.
    pub async fn continue_run(&self, session: &SessionId) -> Result<Outcome, HarnessError> {
        self.continue_with(session, &self.stop_now()).await
    }

    async fn continue_with(
        &self,
        session: &SessionId,
        stop: &Stop,
    ) -> Result<Outcome, HarnessError> {
        let journal = self.journal(session)?;
        if !journal.awaiting().is_empty() && journal.waiting().is_empty() {
            // A crash after a call began waiting but before its placeholder reached the
            // conversation leaves the call unanswered: answer it from the log, or the tools
            // step would make it again (and start a second child session).
            if let Some(settled) = self.settled(&journal, "") {
                journal.record(&settled)?;
            }
            return self.drive(&journal, stop).await;
        }
        if !journal.unfinished() || !journal.waiting().is_empty() {
            return Ok(self.outcome_of(&journal));
        }
        let attempt = journal.restart()?;
        if attempt > self.restart_limit {
            let reason = format!(
                "the run was restarted {} times without finishing and was given up",
                self.restart_limit
            );
            self.end(&journal, &End::Failed(reason))?;
            return Ok(self.outcome_of(&journal));
        }
        if let Some(settled) = self.settled(&journal, "") {
            journal.record(&settled)?;
        }
        self.drive(&journal, stop).await
    }

    /// As [`settled`], with what this harness's tools say of themselves.
    ///
    /// A result handed over from the log is held to the same bounds as one just returned.
    fn settled(&self, journal: &Journal, not_run: &str) -> Option<Message> {
        let results = settled(journal, not_run, &|tool| self.replay_safe(tool))?;
        let bounds = Bounds::for_model(&self.model_info());
        let budgets = journal
            .session()
            .pending_calls()
            .into_iter()
            .filter_map(|call| {
                let declared = self
                    .tools
                    .get(&call.name)
                    .and_then(|tool| tool.spec().result);
                Some((call.id, bounds.call(declared)?))
            })
            .collect();
        Some(bounds.hold(results, &budgets))
    }

    /// Answer the gate that asked about the tool call `call` in `session`. Once every call
    /// the run waits for is answered, the run goes on: allowed calls run, declined ones go
    /// back to the model as errors carrying the reason, and the loop continues until the run
    /// ends or waits again. If `session` is a child session another run waits for, that run
    /// goes on too once the child ends, and the outcome is the outermost one's.
    ///
    /// The answer is stored before anything else happens, so a crash after it loses
    /// nothing: [`continue_run`](Self::continue_run) takes the run on from there.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::NotAsked`] if no gate of the session waits for an answer about
    /// `call`, and otherwise as [`run_in`](Self::run_in).
    pub async fn answer(
        &self,
        session: &SessionId,
        call: &str,
        answer: Answer,
    ) -> Result<Outcome, HarnessError> {
        let journal = self.journal(session)?;
        if !journal.answer(call, &answer, None)? {
            return Err(HarnessError::NotAsked {
                session: session.clone(),
                call: call.to_owned(),
            });
        }
        self.take_on(session).await
    }

    /// Take on the run of `session` after something was recorded for it from outside
    /// ([`Outside`]): an answer to one of its questions, a message that began a run, a
    /// stop. A front end records, and the host that drives calls this.
    ///
    /// If questions of the run still wait, or the session has no run to take on (it ended,
    /// perhaps stopped), the outcome says how it stands and nothing is run. Otherwise the
    /// loop goes on as after [`answer`](Self::answer), and with it each session up the
    /// chain that waited. Nothing is counted as a restart.
    ///
    /// A host learns that something was recorded from an event, which it hears while the
    /// recording is still under way. This waits for the recording to be whole, so call it
    /// from whatever the listener woke and never from the listener itself, where it would
    /// wait for the very call that is telling it.
    ///
    /// # Errors
    ///
    /// As [`run_in`](Self::run_in).
    pub async fn take_on(&self, session: &SessionId) -> Result<Outcome, HarnessError> {
        // What woke the caller may still be midway through being recorded.
        self.outside.recorded();
        let journal = self.journal(session)?;
        if !journal.waiting().is_empty() {
            return Ok(self.outcome_of(&journal));
        }
        // A session with no run under way takes on a message that waited for one to end,
        // unless its last run was stopped: a stop begins nothing, and what waits stays
        // waiting until the person speaks to the session again.
        let idle = !journal.unfinished();
        if idle && (matches!(journal.ended(), Some(End::Stopped)) || !journal.begin_queued()?) {
            return Ok(self.outcome_of(&journal));
        }
        let stop = self.stop_now();
        let outcome = self.drive(&journal, &stop).await?;
        self.resume_parents(session, outcome, &stop).await
    }

    /// Bring `payload` to the calls of `session` waiting for the signal `name`, and take the
    /// run on. Signals nobody in the session waits for are not stored.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::Run`] if nothing in `session` waits for `name`, and otherwise
    /// as [`run_in`](Self::run_in).
    pub async fn signal(
        &self,
        session: &SessionId,
        name: &str,
        payload: &str,
    ) -> Result<Outcome, HarnessError> {
        self.signal_done(session, name, Done::new(payload)).await
    }

    /// [`signal`](Self::signal), with a whole result: its text or blocks, and what its work
    /// came to, as a tool would say it. The `signal` and each call's `tool/result` record
    /// them (`"content"`, `"returned"`), and the model is shown the blocks.
    ///
    /// # Errors
    ///
    /// As [`signal`](Self::signal).
    pub async fn signal_done(
        &self,
        session: &SessionId,
        name: &str,
        done: Done,
    ) -> Result<Outcome, HarnessError> {
        let came = Came::new(Brought::Ok, None, done.into_output());
        self.bring(session, name, &came).await
    }

    /// [`signal`](Self::signal), with what the work the signal brings came to, as its tool
    /// would say it ([`Returned`](corduroy_core::Returned)): the `signal` and each call's
    /// `tool/result` record it as `"returned"`.
    ///
    /// # Errors
    ///
    /// As [`signal`](Self::signal).
    pub async fn signal_returned(
        &self,
        session: &SessionId,
        name: &str,
        payload: &str,
        returned: Option<corduroy_core::Returned>,
    ) -> Result<Outcome, HarnessError> {
        let mut done = Done::new(payload);
        done.returned = returned;
        self.signal_done(session, name, done).await
    }

    /// Say to the calls of `session` waiting for the signal `name` that what they waited for
    /// failed, for the reason `reason`, and take the run on. Each call's result is an error,
    /// which the model is told as it is of any tool that failed.
    ///
    /// # Errors
    ///
    /// As [`signal`](Self::signal).
    pub async fn signal_failed(
        &self,
        session: &SessionId,
        name: &str,
        reason: &str,
    ) -> Result<Outcome, HarnessError> {
        self.signal_undone(session, name, Undone::new(reason)).await
    }

    /// [`signal_failed`](Self::signal_failed), saying why as the call's result is to say it
    /// failed: `failed`, or `interrupted` for work begun and not begun again. The `signal`
    /// records the word as `"error"` where it is not `failed`.
    ///
    /// # Errors
    ///
    /// As [`signal`](Self::signal).
    pub async fn signal_undone(
        &self,
        session: &SessionId,
        name: &str,
        undone: Undone,
    ) -> Result<Outcome, HarnessError> {
        let output = ToolOutput::text(undone.reason());
        let came = Came::new(Brought::Failed, Some(undone.failure()), output);
        self.bring(session, name, &came).await
    }

    /// Bring what `came` to the calls of `session` waiting for `name`, and take the run on.
    async fn bring(
        &self,
        session: &SessionId,
        name: &str,
        came: &Came,
    ) -> Result<Outcome, HarnessError> {
        let journal = self.journal(session)?;
        if !journal.bring_came(name, came)? {
            return Err(HarnessError::Run(format!(
                "nothing in session `{session}` waits for the signal `{name}`"
            )));
        }
        let stop = self.stop_now();
        let outcome = self.drive(&journal, &stop).await?;
        self.resume_parents(session, outcome, &stop).await
    }

    /// Once `session` has ended, take on each session up the chain that waits for it.
    async fn resume_parents(
        &self,
        session: &SessionId,
        mut outcome: Outcome,
        stop: &Stop,
    ) -> Result<Outcome, HarnessError> {
        let mut current = session.clone();
        loop {
            let parent = self
                .session_list()
                .into_iter()
                .find(|info| info.id == current)
                .and_then(|info| info.parent);
            let Some(parent) = parent else {
                return Ok(outcome);
            };
            let journal = self.journal(&parent)?;
            let waits_for_us = journal
                .awaiting()
                .iter()
                .any(|wait| ended(&wait.signal).as_ref() == Some(&current));
            if !waits_for_us {
                return Ok(outcome);
            }
            outcome = Box::pin(self.drive(&journal, stop)).await?;
            current = parent;
        }
    }

    /// A stop for a run taken on now: its time limit is counted from here, by the event
    /// stream's clock where there is no system clock.
    fn stop_now(&self) -> Stop {
        Stop::begun(|| self.events.now())
    }

    /// Whether the tool plugged in as `tool` says calling it twice is calling it once.
    pub(crate) fn replay_safe(&self, tool: &str) -> bool {
        self.tools
            .get(tool)
            .is_some_and(|tool| tool.spec().replay_safe)
    }

    /// Note that `session` is being run, stopped by `stop`, until the guard is dropped.
    fn running_as(&self, session: &SessionId, stop: &Stop) -> Running<'_> {
        let earlier = self
            .outside
            .runs
            .running
            .with(|running| running.insert(session.clone(), stop.clone()));
        drop(earlier);
        Running {
            running: &self.outside.runs.running,
            session: session.clone(),
        }
    }

    /// Run the loop over `journal`'s session until it ends or waits, run the child sessions
    /// it then waits for, and go on once they end.
    ///
    /// A message kept for the session while its run ended, after the last step looked for one
    /// and before this driver let the session go, begins the next run here: whoever kept it
    /// saw a driver, and so woke nobody else.
    async fn drive(&self, journal: &Arc<Journal>, stop: &Stop) -> Result<Outcome, HarnessError> {
        loop {
            let outcome = self.drive_once(journal, stop).await?;
            // Whoever records a message decides, and stores it, under one lock: once nothing
            // is midway through that, a message is either kept and found here, or was
            // recorded after this driver let go and begins a run for whoever is woken.
            self.outside.recorded();
            if stop.asked() || journal.unfinished() || !journal.begin_queued()? {
                return Ok(outcome);
            }
        }
    }

    /// One pass of [`drive`](Self::drive), as the session's driver.
    async fn drive_once(
        &self,
        journal: &Arc<Journal>,
        stop: &Stop,
    ) -> Result<Outcome, HarnessError> {
        let running = self.running_as(journal.id(), stop);
        // How many times in a row a step found the run waiting and, here, nothing waited.
        let mut overtaken = 0_u8;
        // Steps in a row that asked the model nothing, where that is bounded.
        let mut idle = Idle::new(self.budget.steps, journal);
        loop {
            let taken = idle.bounded(self.step_once(journal, stop).await?, journal);
            let waits = match taken {
                Step::Applied(_) => {
                    overtaken = 0;
                    continue;
                }
                // A message that waited for this run to end begins the next.
                Step::End(end) if self.ended(journal, &end, stop)? => continue,
                Step::Wait => true,
                Step::End(_) => false,
            };
            let awaiting = journal.awaiting();
            if !awaiting.is_empty() && self.run_children(journal, &awaiting, stop).await? {
                continue;
            }
            let outcome = self.outcome_of(journal);
            // What a run waits for comes from outside it, on another thread, and may come
            // between the step that found the run waiting and here. Then nothing waits any
            // more and the run has not ended: it goes on, as if what it waited for had come
            // a step later. A loop that says it waits and records nothing to wait for is
            // not asked again for ever.
            let came = waits
                && journal.unfinished()
                && !matches!(outcome.status, Status::Waiting { .. })
                && overtaken < OVERTAKEN;
            if came {
                overtaken = overtaken.saturating_add(1);
                continue;
            }
            drop(running);
            return Ok(outcome);
        }
    }

    /// Record that the run of `journal`'s session is over, as `end` says, and let the oldest
    /// message that waited for that be said. Returns whether one was, and so a run has
    /// begun. A run that was stopped begins nothing: whoever stopped it takes the session
    /// on again.
    fn ended(&self, journal: &Journal, end: &End, stop: &Stop) -> Result<bool, HarnessError> {
        self.end(journal, end)?;
        Ok(!stop.asked() && journal.begin_queued()?)
    }

    /// Record that the run of `journal`'s session ended as `end`. A call the model asked for
    /// and nothing answered is answered first, as not run (or as interrupted, if it had
    /// begun): whatever ended the run, an operation, a loop or the restart limit, the
    /// conversation the next run sends holds a result for every call.
    fn end(&self, journal: &Journal, end: &End) -> Result<(), HarnessError> {
        if let Some(results) = self.settled(journal, NOT_RUN_ENDED) {
            journal.record(&results)?;
        }
        journal.end_turn(end)?;
        Ok(())
    }

    /// One step of the loop over `journal`'s session.
    ///
    /// What every loop gets, whichever it is: the changes plugins asked for are applied, and
    /// a run asked to stop ends as stopped. Then the loop registered under the harness's
    /// loop name in [`Loops`] takes the step.
    async fn step_once(&self, journal: &Arc<Journal>, stop: &Stop) -> Result<Step, HarnessError> {
        // Plugins loaded or unloaded while the loop ran take effect before the next step.
        self.with_app(App::apply_requests);
        if stop.asked() {
            return self.stopped(journal);
        }
        // The time limit holds whichever loop takes the step, one that never asks the model
        // included: looked at here, before every step, and not only before a request.
        if self
            .budget
            .time
            .is_some_and(|limit| stop.driven_for(limit, || self.events.now()))
        {
            return Ok(Step::End(End::TimeLimit));
        }
        if self.steered(journal)? {
            return Ok(Step::Applied("queue".to_owned()));
        }
        let Some(chosen) = self.loops.get(&self.looping) else {
            let reason = format!("no loop is registered as `{}`", self.looping);
            return Ok(Step::End(End::Failed(reason)));
        };
        chosen.step(&Run::new(self, journal, stop)).await
    }

    /// Where messages for a working session are said before the model's next request
    /// ([`Queueing::NextRequest`]): say the oldest that waits, if the model is about to be
    /// asked. Returns whether one was said.
    fn steered(&self, journal: &Journal) -> Result<bool, HarnessError> {
        if self.outside.queueing() != Queueing::NextRequest || journal.queued() == 0 {
            return Ok(false);
        }
        let session = journal.session();
        let about_to_ask = session.pending_calls().is_empty()
            && journal.awaiting().is_empty()
            && session
                .conversation()
                .last()
                .is_some_and(|last| last.role == Role::User);
        Ok(about_to_ask && journal.begin_queued()?)
    }

    /// The operations of the standard order: the host's, then those plugins registered, then
    /// compaction and the gates.
    pub(crate) fn standard_operations(&self) -> Vec<Arc<dyn Operation>> {
        let builtin: [Arc<dyn Operation>; 2] = [
            Arc::new(
                CompactOperation::new(Arc::clone(&self.services), Arc::clone(&self.sessions))
                    .for_model(self.model_info()),
            ),
            Arc::new(GateOperation::new(
                Arc::clone(&self.gates),
                Arc::clone(&self.tools),
                Arc::clone(&self.sessions),
            )),
        ];
        self.operations
            .iter()
            .cloned()
            .chain(self.contributed.entries())
            .chain(builtin)
            .collect()
    }

    /// Try `operations` in order on `session`; the first that does something is the step,
    /// and its effects are stored. `None` if every one passed.
    pub(crate) async fn operate(
        journal: &Journal,
        session: &Session,
        operations: Vec<Arc<dyn Operation>>,
    ) -> Result<Option<Step>, HarnessError> {
        for operation in operations {
            match operation.run(session).await? {
                Next::Pass => {}
                Next::Continue(effects) => {
                    journal.apply(effects)?;
                    return Ok(Some(Step::Applied(operation.name().to_owned())));
                }
                Next::Stop(effects) => {
                    journal.apply(effects)?;
                    return Ok(Some(Self::halted(journal)));
                }
                Next::Wait(effects) => {
                    journal.apply(effects)?;
                    return Ok(Some(Self::waited(journal, operation.name())));
                }
            }
        }
        Ok(None)
    }

    /// Run `calls` from the [`Tools`] registry, each with its trail in the log, and store
    /// their results as one commit.
    pub(crate) async fn call_tools(
        &self,
        journal: &Arc<Journal>,
        calls: Vec<ToolCall>,
        stop: &Stop,
    ) -> Result<Step, HarnessError> {
        let results = self.plugin_tools().run(journal, calls, stop).await?;
        journal.apply(vec![Effect::from(results)])?;
        Ok(Step::Applied("tools".to_owned()))
    }

    /// Run one `call` from the [`Tools`] registry, with its trail in the log, and return
    /// what it came to without recording it as a message. A prototype (G25; X31).
    pub(crate) async fn call_tool(
        &self,
        journal: &Arc<Journal>,
        call: ToolCall,
        stop: &Stop,
    ) -> Result<Called, HarnessError> {
        Ok(self.plugin_tools().call(journal, call, stop).await?)
    }

    /// Store `called` as the one message that carries a step's results to the model, in
    /// the order given. A prototype (G25; X31).
    pub(crate) fn record_called(
        &self,
        journal: &Journal,
        called: Vec<Called>,
    ) -> Result<Step, HarnessError> {
        journal.apply(vec![Effect::from(self.plugin_tools().results(called))])?;
        Ok(Step::Applied("tools".to_owned()))
    }

    /// The tools of the registry as a step runs them: each result held to the model's
    /// bounds, and each call to the time a tool call is given, where the host set one.
    fn plugin_tools(&self) -> PluginTools {
        let tools = PluginTools::new(Arc::clone(&self.tools))
            .bounded(Bounds::for_model(&self.model_info()))
            .within(self.budget.tool);
        if self.reporting.tools {
            tools.reporting(Arc::clone(&self.outside), self.reporting.checkpoints)
        } else {
            tools
        }
    }

    /// How a run stands once the step `name` has stopped it to wait: waiting, unless what
    /// it waits for came while that was recorded, in which case the step did something and
    /// the run goes on.
    fn waited(journal: &Journal, name: &str) -> Step {
        if journal.waiting().is_empty() && journal.awaiting().is_empty() {
            Step::Applied(name.to_owned())
        } else {
            Step::Wait
        }
    }

    /// How a run whose last step stopped it stands: waiting, if a call waits for a person
    /// or a signal, and otherwise at its end.
    fn halted(journal: &Journal) -> Step {
        if journal.waiting().is_empty() && journal.awaiting().is_empty() {
            Step::End(End::settled(&journal.session()))
        } else {
            Step::Wait
        }
    }

    /// End a run that was asked to stop: the calls of its turn that have no result are
    /// answered (from the log if they finished, as not run if they did not begin).
    fn stopped(&self, journal: &Journal) -> Result<Step, HarnessError> {
        if let Some(results) = self.settled(journal, NOT_RUN) {
            journal.record(&results)?;
        }
        Ok(Step::End(End::Stopped))
    }

    /// The registry of what changes a request before it is sent. A prototype: see
    /// [`crate::shape`].
    #[must_use]
    pub const fn shapers(&self) -> &Arc<Shapers> {
        &self.shapers
    }

    /// The request the harness makes of the model for `session`: its model, the system
    /// prompt, the conversation as the model sees it, and every tool.
    pub(crate) fn request_for(&self, session: &Session) -> ModelRequest {
        ModelRequest::new(
            &self.model,
            self.system_prompt(session.id()),
            session.for_model(),
        )
        .with_tools(self.tools.specs())
    }

    /// Ask the model `request`, and record its answer and what it cost. A person stopping
    /// the run does not wait for the model to finish.
    pub(crate) async fn ask_model(
        &self,
        journal: &Arc<Journal>,
        shaped: &Shaped,
        stop: &Stop,
    ) -> Result<Step, HarnessError> {
        match self.hear_model(journal, shaped, stop).await? {
            Ok(reply) => Self::keep_reply(journal, reply),
            Err(ended) => Ok(ended),
        }
    }

    /// Ask the model `request` as [`ask_model`](Self::ask_model) does, under the run's
    /// limits and its stop, and return the reply without recording it: `Err` is the step
    /// that ends the run instead. The reply names the model that answered. A prototype
    /// (G28; X34).
    pub(crate) async fn hear_model(
        &self,
        journal: &Arc<Journal>,
        shaped: &Shaped,
        stop: &Stop,
    ) -> Result<Result<ModelReply, Step>, HarnessError> {
        let request = &shaped.request;
        let Some(provider) = crate::provider::asked(&self.models, &self.provider) else {
            let reason = format!("no model provider is registered as `{}`", self.provider);
            return Ok(Err(Step::End(End::Failed(reason))));
        };
        if let Some(end) = self.spent(journal, stop) {
            return Ok(Err(Step::End(end)));
        }
        journal.ask_started(
            &self.provider,
            shaped,
            &provider.asking(&request.model),
            self.sessions.shown(),
        )?;
        let heard = Heard::new(
            journal,
            &self.outside.live,
            &self.provider,
            &request.model,
            self.reporting.checkpoints,
        );
        let answering = stop.unless_asked(provider.complete_reporting(request, &heard));
        let reply = match &self.timer {
            Some(timer) => {
                let now = || self.events.now();
                stop.within_timed(self.budget.time, timer.as_ref(), &now, answering)
                    .await
            }
            None => stop.within(self.budget.time, answering).await,
        };
        // A report that could not be recorded closed the stream: that reaches the caller.
        if let Some(error) = heard.failed() {
            return Err(error.into());
        }
        // A request that ends without an answer leaves what it had written.
        let reply = match reply {
            Some(Some(reply)) => reply,
            Some(None) => {
                heard.unanswered(Unanswered::Stopped)?;
                return self.stopped(journal).map(Err);
            }
            None => {
                heard.unanswered(Unanswered::TimeLimit)?;
                return Ok(Err(Step::End(End::TimeLimit)));
            }
        };
        match reply {
            Ok(mut reply) => {
                reply.message.role = Role::Assistant;
                // The model that answered is the one asked, unless the reply names another.
                reply.model.get_or_insert_with(|| request.model.clone());
                Ok(Ok(reply))
            }
            Err(error) => {
                heard.unanswered(Unanswered::Failed(error.kind()))?;
                Ok(Err(Step::End(End::ModelFailed(error))))
            }
        }
    }

    /// Record `reply` as the model's answer, with what it cost, as one commit.
    pub(crate) fn keep_reply(journal: &Journal, reply: ModelReply) -> Result<Step, HarnessError> {
        let usage = Effect::Usage {
            model: reply.model.unwrap_or_default(),
            usage: reply.usage,
            stop: reply.stop,
        };
        journal.apply(vec![Effect::from(reply.message), usage])?;
        Ok(Step::Applied("model".to_owned()))
    }

    /// Record `reply` as an answer not kept, for `why`, with what it cost, as one commit:
    /// outside the conversation, where the model is never shown it. A prototype (G28; X34).
    pub(crate) fn set_aside(
        journal: &Journal,
        reply: ModelReply,
        why: &str,
    ) -> Result<(), HarnessError> {
        let usage = Effect::Usage {
            model: reply.model.unwrap_or_default(),
            usage: reply.usage,
            stop: reply.stop,
        };
        let aside = Effect::SetAside {
            message: Box::new(reply.message),
            why: why.to_owned(),
        };
        journal.apply(vec![aside, usage])?;
        Ok(())
    }

    /// The limit a run has used up, if it has: its time, as `stop` has counted it, or what
    /// the model may write.
    fn spent(&self, journal: &Journal, stop: &Stop) -> Option<End> {
        if self
            .budget
            .time
            .is_some_and(|limit| stop.driven_for(limit, || self.events.now()))
        {
            return Some(End::TimeLimit);
        }
        let written = journal.session().turn_output_tokens();
        self.budget
            .output
            .is_some_and(|limit| written >= limit)
            .then_some(End::OutputLimit)
    }

    /// What the provider the loop asks says about the loop's model, with whatever the host
    /// stated or corrected. Nothing is known if no such provider is registered, or if it
    /// does not say.
    #[must_use]
    pub fn model_info(&self) -> ModelInfo {
        self.models
            .get(&self.provider)
            .map_or_else(ModelInfo::unknown, |model| model.describe(&self.model))
    }

    /// The system prompt for a request of `session`: the host's text, then each plugin's
    /// part, rendered for that session.
    fn system_prompt(&self, session: &SessionId) -> String {
        let ((parts, says), _) =
            Serve::session(session.clone()).run(|| (self.prompts.render(), self.prompts.varying()));
        self.system.compose(session, parts, &says)
    }

    /// Run each child session `awaiting` waits for, and bring the end of those that ended
    /// to `journal`. Returns whether any did.
    async fn run_children(
        &self,
        journal: &Journal,
        awaiting: &[Wait],
        stop: &Stop,
    ) -> Result<bool, HarnessError> {
        let mut resolved = false;
        for wait in awaiting {
            let Some(child) = ended(&wait.signal) else {
                continue;
            };
            if let Some((brought, payload)) = Box::pin(self.run_child(&child, stop)).await? {
                resolved |= journal.bring(&wait.signal, brought, &payload)?;
            }
        }
        Ok(resolved)
    }

    /// Take the child session `child` as far as it goes. Returns what its end brings to the
    /// call waiting for it, or `None` if it waits itself. A child that is gone (taken out
    /// of the log) will never end, and the wait for it is lost.
    async fn run_child(
        &self,
        child: &SessionId,
        stop: &Stop,
    ) -> Result<Option<(Brought, String)>, HarnessError> {
        let journal = match self.journal(child) {
            Ok(journal) => journal,
            Err(HarnessError::UnknownSession(_)) => {
                let gone =
                    format!("The sub-agent's session `{child}` is gone, so it will not answer.");
                return Ok(Some((Brought::Lost, gone)));
            }
            Err(error) => return Err(error),
        };
        let started = !journal.session().conversation().is_empty();
        let outcome = if !started {
            let task = self
                .session_list()
                .into_iter()
                .find(|info| info.id == *child)
                .and_then(|info| info.task)
                .unwrap_or_default();
            journal.record(&Message::user().text(task))?;
            Box::pin(self.drive(&journal, stop)).await?
        } else if journal.unfinished() || !journal.awaiting().is_empty() {
            Box::pin(self.continue_with(child, stop)).await?
        } else {
            self.outcome_of(&journal)
        };
        Ok(brought(&outcome))
    }

    /// How `journal`'s session stands, with the asks of the child sessions it waits for.
    fn outcome_of(&self, journal: &Journal) -> Outcome {
        let session = journal.session();
        let mut asks = journal.waiting();
        let waits = journal.awaiting();
        let children = waits
            .iter()
            .filter_map(|wait| ended(&wait.signal))
            .filter_map(|child| self.journal(&child).ok());
        for child in children {
            if let Status::Waiting { asks: theirs, .. } = self.outcome_of(&child).status {
                asks.extend(theirs);
            }
        }
        let status = if asks.is_empty() && waits.is_empty() {
            status_of(journal, &session)
        } else {
            Status::Waiting { asks, waits }
        };
        Outcome { status, session }
    }
}

/// What a child session's end brings to the call that waits for it: its answer, or why it
/// has none, as a failure where it has none and as lost where it was stopped. `None` while
/// it is still waiting.
fn brought(outcome: &Outcome) -> Option<(Brought, String)> {
    let brought = match &outcome.status {
        Status::Finished { .. } | Status::CutOff { .. } | Status::Yielded => Brought::Ok,
        Status::Stopped => Brought::Lost,
        _ => Brought::Failed,
    };
    told(outcome).map(|text| (brought, text))
}

/// What the call that waits for a child session is told of the child's end.
fn told(outcome: &Outcome) -> Option<String> {
    let last = || {
        outcome
            .session
            .conversation()
            .iter()
            .rev()
            .map(Message::text_content)
            .find(|text| !text.trim().is_empty())
            .unwrap_or_default()
    };
    match &outcome.status {
        Status::Finished { answer } => Some(answer.clone()),
        Status::Failed { reason } => Some(format!("The sub-agent failed: {reason}")),
        Status::CutOff { answer } => Some(format!(
            "{answer}\n\n[The sub-agent's answer was cut off at the most its model may write.]"
        )),
        Status::TurnLimitReached => Some(format!(
            "The sub-agent ran out of turns before it answered. The last it said: {}",
            last()
        )),
        Status::TimeLimitReached => Some(format!(
            "The sub-agent ran out of time before it answered. The last it said: {}",
            last()
        )),
        Status::OutputLimitReached => Some(format!(
            "The sub-agent had written all it may before it answered. The last it said: {}",
            last()
        )),
        Status::Stopped => Some("The sub-agent was stopped before it finished.".to_owned()),
        Status::Yielded => Some(last()),
        Status::Waiting { .. } => None,
    }
}

/// How the last run of `session` ended, as `journal` recorded it.
fn status_of(journal: &Journal, session: &Session) -> Status {
    let answered = || {
        session
            .answer()
            .map_or(Status::Yielded, |answer| Status::Finished { answer })
    };
    match journal.ended() {
        Some(End::CutOff) => session
            .answer()
            .map_or(Status::Yielded, |answer| Status::CutOff { answer }),
        Some(End::TurnLimit) => Status::TurnLimitReached,
        Some(End::TimeLimit) => Status::TimeLimitReached,
        Some(End::OutputLimit) => Status::OutputLimitReached,
        Some(End::Failed(reason)) => Status::Failed { reason },
        Some(End::ModelFailed(error)) => Status::Failed {
            reason: error.to_string(),
        },
        Some(End::Stopped) => Status::Stopped,
        Some(End::Yielded) => Status::Yielded,
        // A run that ended before runs recorded how is read from its conversation.
        Some(End::Finished) | None => answered(),
    }
}
