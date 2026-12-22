//! What something outside a run may do to one, and what a person reaches the agent through
//! besides the host.
//!
//! A run is driven by the host that holds the [`Harness`](crate::Harness). An extension
//! that stands between a person and the runs (a page in a browser, say) holds no harness
//! and runs no loop. It *records*, through [`Outside`], and returns; the host's driver then
//! takes the run on ([`Harness::take_on`](crate::Harness::take_on)). So there is one
//! driver however many such extensions there are, and nothing is lost if the process ends
//! between the two: what was recorded is in the log.
//!
//! Such an extension is a [`Front`]. It registers in [`Fronts`], and the host opens each
//! one when it is about to drive runs, not when the agent is merely put together to be
//! looked at.
//!
//! What is recorded is heard at once by whoever listens to the stream, the host among them,
//! while the call that records it has not yet returned. So neither side acts from inside a
//! listener: the host does not take a run on there (it would wait for the recording it is
//! being told of), and an extension does not record there. A listener wakes something, and
//! that acts.
//!
//! Both are for extensions only. They are provided by name ([`OUTSIDE`],
//! [`FRONTS`]) and are not in the [`Services`](corduroy_core::Services) registry, so no
//! add-on reaches them: a gate's question is the person's to answer, and an add-on that
//! could answer one would hold more than it was granted.
//!
//! Of what the design gives something outside a run to do, this is the part a front end
//! needs first: reading the questions that wait, answering one, saying something to a
//! session that is doing nothing, and stopping a run.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::future::poll_fn;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::{Poll, Waker};

use corduroy_core::sync::Lock;
use corduroy_core::{
    Event, EventId, EventStream, ListenerId, Message, Part, Pattern, Registry, Role, SessionId,
    Source,
};
use serde_json::Value;

use crate::harness::{HarnessError, settled};
use crate::live::{Live, Watch};
use crate::session::{Answer, Ask, Brought, End, Journal, MESSAGE, SIGNAL, Sessions, Wait, ended};
use crate::stop::Stop;
use crate::tools::NOT_RUN;

/// The runs under way, and how one is stopped: shared by the harness, which runs them, and
/// by [`Outside`], through which an extension asks for a stop.
pub(crate) struct Runs {
    sessions: Arc<Sessions>,
    /// The sessions being run now, each with what stops it.
    pub(crate) running: Lock<BTreeMap<SessionId, Stop>>,
}

impl Runs {
    const fn new(sessions: Arc<Sessions>) -> Self {
        Self {
            sessions,
            running: Lock::new(BTreeMap::new()),
        }
    }

    /// Ask the run of `session` to stop, as [`Harness::stop`](crate::Harness::stop) says,
    /// recording which plugin the stop was given through, if it was not the host itself.
    pub(crate) fn stop(
        &self,
        session: &SessionId,
        via: Option<&str>,
    ) -> Result<bool, HarnessError> {
        let journal = self.sessions.journal(session)?;
        let running = self.running.with(|running| running.get(session).cloned());
        if let Some(stop) = running {
            journal.stop_asked(via)?;
            stop.ask();
            return Ok(true);
        }
        let open =
            journal.unfinished() || !journal.waiting().is_empty() || !journal.awaiting().is_empty();
        if !open {
            return Ok(false);
        }
        journal.stop_asked(via)?;
        self.end_stopped(&journal)?;
        Ok(true)
    }

    /// End the run of `journal`'s session, and those of the children it waits for, as
    /// stopped.
    fn end_stopped(&self, journal: &Journal) -> Result<(), HarnessError> {
        for wait in journal.awaiting() {
            if let Some(child) = ended(&wait.signal)
                && let Ok(child) = self.sessions.journal(&child)
                && (child.unfinished() || !child.awaiting().is_empty())
            {
                self.end_stopped(&child)?;
            }
            let reason = "stopped: the run was stopped before this call finished";
            journal.bring(&wait.signal, Brought::Lost, reason)?;
        }
        // Nothing is run again here, so whether a tool could be is not asked.
        if let Some(results) = settled(journal, NOT_RUN, &|_| false) {
            journal.record(&results)?;
        }
        journal.end_turn(&End::Stopped)?;
        Ok(())
    }
}

/// Whether `message` is what a person says: theirs, with text and images and at least one
/// of them, and no tool call or result.
pub(crate) fn said_by_a_person(message: &Message) -> bool {
    message.role == Role::User
        && !message.is_empty()
        && message
            .parts
            .iter()
            .all(|part| matches!(part, Part::Text(_) | Part::Image { .. }))
}

/// Name under which the harness provides [`Outside`] to extensions.
pub const OUTSIDE: &str = "outside";

/// Name under which the harness provides the [`Fronts`] registry to extensions.
pub const FRONTS: &str = "fronts";

/// What becomes of a message said to a session that is working or waiting.
///
/// **A prototype.** That such a message is kept in the log and starts the next run is
/// decided (`docs/design.md`, "What an extension can reach"), and slipping one in before
/// the model's next request is named there as something that is not promised. Both are
/// here to be tried, and `docs/prototypes.md` says what each found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Queueing {
    /// It is refused: a session takes a message only while it is doing nothing.
    #[default]
    Refused,
    /// It waits in the log and begins a run when the one under way has ended.
    AfterRun,
    /// It waits in the log and is said before the model is next asked, in the run under
    /// way: the model reads it with the results of the calls it had asked for.
    NextRequest,
}

/// What became of a message given with a message id ([`Outside::say_once`],
/// [`Harness::run_message_with_id`](crate::Harness::run_message_with_id)).
///
/// **A prototype** of what is decided (G30 in `docs/open-questions.md`): a message given
/// again is a success, which names the message recorded before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Delivery {
    /// It was recorded, as this event: said, or waiting to be.
    Recorded(EventId),
    /// The session held a message given with the same id through the same plugin, recorded
    /// as this event. Nothing was recorded but a `message/repeated`.
    Repeated(EventId),
}

/// What an extension may do to runs from outside them. See the [module](self).
pub struct Outside {
    sessions: Arc<Sessions>,
    /// The runs under way, which the harness that made this notes here.
    pub(crate) runs: Runs,
    /// What each session's model is writing, for whoever watches.
    pub(crate) live: Live,
    /// Whether the host takes on a message recorded here.
    heard: AtomicBool,
    /// What becomes of a message for a session that is working or waiting.
    queueing: Lock<Queueing>,
    /// Held while something is being recorded here. An event is stored, and heard by
    /// whoever listens, before the session's own account of itself has caught up with it;
    /// a host woken by the event waits on this, and so finds the whole of it recorded.
    recording: Lock<()>,
}

impl core::fmt::Debug for Outside {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Outside").finish_non_exhaustive()
    }
}

impl Outside {
    pub(crate) fn new(sessions: Arc<Sessions>) -> Self {
        Self {
            runs: Runs::new(Arc::clone(&sessions)),
            live: Live::default(),
            sessions,
            heard: AtomicBool::new(false),
            queueing: Lock::new(Queueing::Refused),
            recording: Lock::new(()),
        }
    }

    /// Wait until nothing is midway through being recorded here. The host calls this
    /// before it reads a session to take its run on.
    pub(crate) fn recorded(&self) {
        self.recording.with(|()| ());
    }

    /// Note whether the host takes on a message recorded through [`say`](Self::say).
    pub(crate) fn hears(&self, takes: bool) {
        self.heard.store(takes, Ordering::SeqCst);
    }

    /// Say what becomes of a message for a session that is working or waiting.
    pub(crate) fn queue(&self, queueing: Queueing) {
        self.queueing.with(|how| *how = queueing);
    }

    /// What becomes of a message for a session that is working or waiting. A prototype:
    /// see [`Queueing`].
    #[must_use]
    pub fn queueing(&self) -> Queueing {
        self.queueing.with(|how| *how)
    }

    /// Whether a message said to a session now would be run: whether the host said it takes
    /// such messages on ([`Harness::takes_messages`](crate::Harness::takes_messages)).
    #[must_use]
    pub fn is_heard(&self) -> bool {
        self.heard.load(Ordering::SeqCst)
    }

    /// Watch what the model of `session` writes while it writes it, or of every session
    /// where none is named: the [live channel](crate::live). What is shown is a preview for
    /// a person to read, never recorded and never to be acted on; the whole answer is the
    /// `message` event that follows.
    #[must_use]
    pub fn watch(&self, session: Option<&SessionId>) -> Watch {
        self.live.watch(session)
    }

    /// The tool calls a gate asked about that nobody has answered yet, in every session.
    ///
    /// Each session is read once its journal holds everything it has stored, so a question
    /// heard a moment ago is among them. Like everything here that reads or records, it is
    /// not to be called from a listener, which runs before that and would wait for itself.
    #[must_use]
    pub fn asks(&self) -> Vec<Ask> {
        self.journals()
            .into_iter()
            .flat_map(|journal| journal.waiting())
            .collect()
    }

    /// The journal of every session, each caught up with what it has stored.
    fn journals(&self) -> Vec<Arc<Journal>> {
        self.sessions
            .list()
            .into_iter()
            .filter_map(|info| self.sessions.journal(&info.id).ok())
            .inspect(|journal| journal.caught_up())
            .collect()
    }

    /// Record a person's answer to the gate that asked about `call` in `session`, given
    /// through the plugin `via` (the answer's event names it).
    ///
    /// The answer is recorded and nothing more: the run goes on when the host's driver takes
    /// it on ([`Harness::take_on`](crate::Harness::take_on)), in this process or a later
    /// one.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::UnknownSession`] if there is no such session,
    /// [`HarnessError::NotAsked`] if no gate of it waits for an answer about `call` (someone
    /// else may have answered first), or [`HarnessError::Log`] if the answer could not be
    /// recorded.
    pub fn answer(
        &self,
        via: &str,
        session: &SessionId,
        call: &str,
        answer: &Answer,
    ) -> Result<(), HarnessError> {
        let journal = self.sessions.journal(session)?;
        // The question may have been heard before the journal held it.
        journal.caught_up();
        let answered = self
            .recording
            .with(|()| journal.answer(call, answer, Some(via)))?;
        if answered {
            Ok(())
        } else {
            Err(HarnessError::NotAsked {
                session: session.clone(),
                call: call.into(),
            })
        }
    }
}

impl Outside {
    /// Record `text` as what the person says to `session`, given through the plugin `via`
    /// (the message's event names it), which begins a run of it.
    ///
    /// The message is recorded and nothing more: the host's driver takes the run on
    /// ([`Harness::take_on`](crate::Harness::take_on)). So it is taken only from a host that
    /// said it does that, and for a session that is doing nothing. For one that is working
    /// or waiting it is refused, unless the host said such a message is kept
    /// ([`Harness::queues_messages`](crate::Harness::queues_messages), a prototype): then
    /// it waits in the log, and the driver that has the run lets it be said when its time
    /// comes ([`Queueing`]).
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::Run`] if the host takes no messages from outside or `text`
    /// is empty, [`HarnessError::UnknownSession`] if there is no such session,
    /// [`HarnessError::Waiting`] or [`HarnessError::Unfinished`] if a run of it is under
    /// way and such a message is not kept, or [`HarnessError::Log`] if the message could
    /// not be recorded.
    pub fn say(&self, via: &str, session: &SessionId, text: &str) -> Result<(), HarnessError> {
        if text.trim().is_empty() && self.is_heard() {
            return Err(HarnessError::Run("there is nothing to say".into()));
        }
        self.say_message(via, session, &Message::user().text(text))
    }

    /// As [`say`](Self::say), for what a person says that is more than text: `message` is
    /// theirs, so it holds text and images and no tool call or result.
    ///
    /// **A prototype**, as [`Harness::run_message_in`](crate::Harness::run_message_in) is
    /// (G13 in `docs/open-questions.md`): a front end that is handed a picture had nowhere
    /// to record it.
    ///
    /// # Errors
    ///
    /// As [`say`](Self::say), and [`HarnessError::Run`] if `message` is not a person's.
    pub fn say_message(
        &self,
        via: &str,
        session: &SessionId,
        message: &Message,
    ) -> Result<(), HarnessError> {
        self.deliver(via, session, None, message).map(|_| ())
    }

    /// As [`say_message`](Self::say_message), for a message the front end gave the id `id`:
    /// if the session already holds a message given through `via` with that id, nothing is
    /// recorded but a `message/repeated`, and what is returned names the message recorded
    /// before. So a message that reaches a front end twice (a client that sends again after
    /// a timeout, a webhook that delivers at least once) is said once.
    ///
    /// **A prototype** of what is decided (G30 in `docs/open-questions.md`). The id is the
    /// front end's, and held within it: another front end's message with the same id is
    /// another message.
    ///
    /// # Errors
    ///
    /// As [`say_message`](Self::say_message). A repeat is not an error.
    pub fn say_once(
        &self,
        via: &str,
        session: &SessionId,
        id: &str,
        message: &Message,
    ) -> Result<Delivery, HarnessError> {
        self.deliver(via, session, Some(id), message)
    }

    /// Record `message`, given through `via` with the message id `id` if any, as
    /// [`say_once`](Self::say_once) says.
    fn deliver(
        &self,
        via: &str,
        session: &SessionId,
        id: Option<&str>,
        message: &Message,
    ) -> Result<Delivery, HarnessError> {
        if corduroy_core::listening() {
            return Err(HarnessError::Run(
                "a message cannot be said from inside a listener, which would wait for the \
                 commit it is hearing: say it from a thread of its own"
                    .into(),
            ));
        }
        if !self.is_heard() {
            return Err(HarnessError::Run(
                "nobody is here to run it: the host runs one prompt and leaves".into(),
            ));
        }
        if !said_by_a_person(message) {
            return Err(HarnessError::Run(
                "a run begins with what a person says: text and images, and at least one".into(),
            ));
        }
        let journal = self.sessions.journal(session)?;
        // A run's end may have been heard before the journal held it.
        journal.caught_up();
        self.recording.with(|()| {
            if let Some(id) = id
                && let Some(recorded) = journal.said_as(Some(via), id)
            {
                journal.repeated(Some(via), id, recorded)?;
                return Ok(Delivery::Repeated(recorded));
            }
            self.begin(&journal, message, via, id)
                .map(Delivery::Recorded)
        })
    }

    /// Record `message` as said to the session of `journal` through `via`, with the message
    /// id `id` if any: as what begins a run, if it is doing nothing, and as a message that
    /// waits, if it is not and such messages are kept.
    fn begin(
        &self,
        journal: &Journal,
        message: &Message,
        via: &str,
        id: Option<&str>,
    ) -> Result<EventId, HarnessError> {
        let session = journal.id();
        let waiting = !journal.waiting().is_empty() || !journal.awaiting().is_empty();
        let running = self
            .runs
            .running
            .with(|running| running.contains_key(session));
        if !(waiting || running || journal.unfinished()) {
            return Ok(journal.record_given(message, Some(via), id)?);
        }
        if self.queueing() == Queueing::Refused {
            return Err(if waiting {
                HarnessError::Waiting(session.clone())
            } else {
                HarnessError::Unfinished(session.clone())
            });
        }
        Ok(journal.queue_given(message, Some(via), id)?)
    }

    /// Start a session called `id` for the person, at the front end `via`: its
    /// `session/start` names the plugin it was started through. It has no parent and an
    /// empty conversation, as one the host starts has.
    ///
    /// **A prototype.** That something outside a run may start a session is decided
    /// (`docs/design.md`, "What an extension can reach"); this is the least a front end
    /// needs of it, for a person who begins a conversation there, and it is given nothing
    /// to be started with. A session an extension starts on its own account, which passes
    /// the gate at `session/start`, is not this.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::DuplicateSession`] if `id` is taken,
    /// [`HarnessError::SessionName`] if it is not one a session may have, or
    /// [`HarnessError::Log`] if the start could not be stored.
    pub fn start(&self, via: &str, id: impl Into<SessionId>) -> Result<SessionId, HarnessError> {
        self.recording
            .with(|()| self.sessions.start_outside(id.into(), via))
    }

    /// The tool calls that wait for a signal, in every session: what a plugin reads to
    /// find the waits that are its own to answer.
    #[must_use]
    pub fn waits(&self) -> Vec<Wait> {
        self.journals()
            .into_iter()
            .flat_map(|journal| journal.awaiting())
            .collect()
    }

    /// Raise the signal `name` for the calls of `session` that wait for it, bringing each
    /// `payload` as its result, on behalf of the plugin `via`. Returns whether any call
    /// waited; if none did, nothing is recorded.
    ///
    /// A signal is named `<plugin>/<what>`, and a plugin raises only those under its own
    /// name. The signal is recorded and nothing more: the host's driver takes the run on
    /// ([`Harness::take_on`](crate::Harness::take_on)).
    ///
    /// **A prototype** of what is decided (`docs/design.md`, "What an extension can
    /// reach"). One part of the decision is not here: a signal that arrives before its
    /// wait was recorded is not kept, so whoever raises one waits to hear the `tool/wait`.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::Run`] if `name` is not under the plugin's own name,
    /// [`HarnessError::UnknownSession`] if there is no such session, or
    /// [`HarnessError::Log`] if the signal could not be recorded.
    pub fn signal(
        &self,
        via: &str,
        session: &SessionId,
        name: &str,
        payload: &str,
    ) -> Result<bool, HarnessError> {
        self.raise(via, session, name, (Brought::Ok, payload))
    }

    /// Raise the signal `name` as [`signal`](Self::signal) does, saying that what the calls
    /// waited for failed, for the reason `reason`: each call's result is an error, and the
    /// model is told so as it is of any tool that failed.
    ///
    /// # Errors
    ///
    /// As [`signal`](Self::signal).
    pub fn signal_failed(
        &self,
        via: &str,
        session: &SessionId,
        name: &str,
        reason: &str,
    ) -> Result<bool, HarnessError> {
        self.raise(via, session, name, (Brought::Failed, reason))
    }

    /// Raise the signal `name` for `session` on behalf of `via`, bringing what it brought
    /// and its text.
    fn raise(
        &self,
        via: &str,
        session: &SessionId,
        name: &str,
        (brought, payload): (Brought, &str),
    ) -> Result<bool, HarnessError> {
        let own = name
            .strip_prefix(via)
            .is_some_and(|what| what.starts_with('/') && what.len() > 1);
        if !own {
            return Err(HarnessError::Run(alloc::format!(
                "the plugin `{via}` raises only signals named `{via}/…`, not `{name}`"
            )));
        }
        if corduroy_core::listening() {
            return Err(HarnessError::Run(alloc::format!(
                "the signal `{name}` cannot be raised from inside a listener, which would \
                 wait for the commit it is hearing: raise it from a thread of its own"
            )));
        }
        let journal = self.sessions.journal(session)?;
        // The wait may have been heard before the journal held it.
        journal.caught_up();
        Ok(self
            .recording
            .with(|()| journal.bring(name, brought, payload))?)
    }

    /// Ask the run of `session` to stop, through the plugin `via` (the stop's event names
    /// it), and return whether there was one to stop. As
    /// [`Harness::stop`](crate::Harness::stop): a run that is going stops at its next step,
    /// and one that waits is ended here, which is recording and no more.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::UnknownSession`] if there is no such session, or
    /// [`HarnessError::Log`] if the stop could not be recorded.
    pub fn stop(&self, via: &str, session: &SessionId) -> Result<bool, HarnessError> {
        self.recording.with(|()| self.runs.stop(session, Some(via)))
    }
}

/// What was recorded for sessions from outside their runs and waits for the host to take
/// the run on: the sessions, in the order something arrived for each.
///
/// Three things arrive: a message a person said at a front end, which began a run; a
/// person's answer to a gate's question, given at one; and a plugin's signal, which
/// brought a waiting call its result. Each is in the log already. A host that stays up
/// reads these and calls [`Harness::take_on`](crate::Harness::take_on) for each, which is
/// the whole of a driver: it runs nothing for a session whose run still waits or has
/// ended.
///
/// **A prototype** of the one driver `docs/design.md` decides the host runs ("What an
/// extension can reach"): it takes on what arrives while it listens, one session at a
/// time, and not what a log holds ready from an earlier process. On any executor: whoever
/// waits leaves its waker. It stops listening when dropped.
pub struct Arrivals {
    events: Arc<EventStream>,
    listener: ListenerId,
    arrived: Arc<Lock<Arrived>>,
}

/// The sessions something arrived for and nobody took yet, and whoever waits for one.
#[derive(Default)]
struct Arrived {
    sessions: VecDeque<SessionId>,
    waiting: Option<Waker>,
}

impl Arrived {
    /// Keep `session` for whoever takes it, and hand back whoever waits, to be woken.
    fn take_in(&mut self, session: SessionId) -> Option<Waker> {
        // Two things for one session, one after the other, are one run to take on.
        if self.sessions.back() != Some(&session) {
            self.sessions.push_back(session);
        }
        self.waiting.take()
    }

    /// The oldest session kept, or `waker` left to be woken when there is one.
    fn poll_take(&mut self, waker: &Waker) -> Poll<SessionId> {
        let Some(session) = self.sessions.pop_front() else {
            self.waiting = Some(waker.clone());
            return Poll::Pending;
        };
        Poll::Ready(session)
    }
}

impl core::fmt::Debug for Arrivals {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Arrivals").finish_non_exhaustive()
    }
}

/// The session `event` records something for from outside its run, if it does.
fn arrived_for(event: &Event) -> Option<SessionId> {
    let payload: Value = serde_json::from_str(&event.payload).ok()?;
    let given_through = |payload: &Value| {
        payload
            .get("via")
            .and_then(Value::as_str)
            .is_some_and(|via| !via.is_empty())
    };
    let arrived = match event.topic.as_str() {
        // A message that waited for a run to end is said by the driver that has the run.
        MESSAGE => event.source == Source::User && event.cause.is_none() && given_through(&payload),
        "gate/answer" => given_through(&payload),
        // A child's end is the harness's own signal, which whoever drives the child brings.
        SIGNAL => payload
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| ended(name).is_none()),
        _ => false,
    };
    arrived.then(|| event.session.clone()).flatten()
}

impl Arrivals {
    /// Listen on `events` for what arrives.
    pub(crate) fn listen(events: &Arc<EventStream>) -> Self {
        let arrived = Arc::new(Lock::new(Arrived::default()));
        let kept = Arc::clone(&arrived);
        let listener = events.subscribe(Pattern::any(), move |event| {
            let Some(session) = arrived_for(event) else {
                return;
            };
            let waiting = kept.with(|arrived| arrived.take_in(session));
            // Woken outside the lock: a waker may run code that reads this.
            if let Some(waker) = waiting {
                waker.wake();
            }
        });
        Self {
            events: Arc::clone(events),
            listener,
            arrived,
        }
    }

    /// The next session something arrived for, waiting until there is one.
    pub async fn next(&self) -> SessionId {
        poll_fn(|cx| self.arrived.with(|arrived| arrived.poll_take(cx.waker()))).await
    }
}

impl Drop for Arrivals {
    fn drop(&mut self) {
        self.events.unsubscribe(self.listener);
    }
}

/// Something other than the host's own terminal that a person reaches the agent through.
pub trait Front: Send + Sync {
    /// Begin, now that the host is about to drive runs, and say where the person finds it:
    /// one line, which the host shows them. The line is not recorded, so it may hold what
    /// lets them in.
    ///
    /// Opening one that is open says the same again.
    ///
    /// # Errors
    ///
    /// Why it could not begin, for the host to show in the line's place. The agent runs
    /// without it.
    fn open(&self) -> Result<String, String>;

    /// Whether the person can no longer reach the agent through it: a front end that is one
    /// connection (a pipe to a program that drives the agent) says so once that has ended.
    /// One that is always there to come back to, as a page is, never does, which is the
    /// default.
    ///
    /// **A prototype.** A host that stays up only for one front end has to learn that it
    /// is gone, and nothing else tells it: it looks here whenever an event is committed,
    /// so a front end that closes records something as it does.
    fn closed(&self) -> bool {
        false
    }
}

/// The front ends of an agent, by the name of the plugin that registered each.
pub type Fronts = Registry<dyn Front>;
