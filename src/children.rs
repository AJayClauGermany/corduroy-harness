//! Child sessions, and the waits and signals of plugins: the [`SESSIONS`] service, which is
//! the add-on binding of the one interface to sessions that [`Outside`] is the extension
//! binding of.
//!
//! Its method `start`, called while serving a tool call, starts a child session of the
//! call's session for a task and makes the call wait for the child's end (see
//! [`corduroy_core::call`]). The run of the parent stops before the model is asked again;
//! the harness then runs the child, a run of its own with the same model, tools and gates,
//! and when it ends stores the signal [`end_of`] the child with its answer, which becomes
//! the call's result. The parent goes on. Everything is in the log, so a crash anywhere in
//! this is picked up by [`Harness::continue_run`](crate::Harness::continue_run).
//!
//! The others are what [`Outside`] gives an extension, done by the same code: a tool
//! call waits for a signal under its plugin's own name (`wait`), the plugin raises it later,
//! from another call, for whichever session waits (`signal`), and it reads which waits are
//! its own to answer (`waits`). A signal says what it brings: `ok` or `failed` from the
//! plugin, and `lost` only from the harness ([`Brought`](crate::Brought)).
//!
//! | Method | Payload | Answer |
//! | --- | --- | --- |
//! | `start` | `{"task", "instructions", "with"}` (the last two optional) | `{"session"}`, the child's id |
//! | `wait` | `{"name"}`, a signal named `<plugin>/<what>` | `{"name"}`; the call waits once it returns |
//! | `signal` | `{"session", "name", "payload", "brought"}` (`brought` is `ok`, the default, or `failed`) | `{"waited"}`: whether any call waited |
//! | `waits` | `{}` | `{"waits": [{"session", "call", "tool", "name"}]}`, those under the plugin's name |
//! | `say` | `{"session", "text", "id"}` (`id` optional) | `{"repeated"}`: whether a message of that id was there already |
//!
//! A message said here is recorded as given through the plugin, so that a review tells it
//! from what a person typed, and is refused, as [`Outside::say`] refuses, unless the host
//! takes messages on. What only a person does (an answer to a gate, a stop) is not here: it
//! is [`Outside`]'s alone. Nor is a session started with no parent: a session an add-on
//! starts is to hold at most the add-on's own grants, which is not built.
//!
//! `instructions` of `start` is text put before the task, in the child's first message. What
//! the child is *started with* is `with`, a [`Setup`]: its own loop, the text its system
//! prompt starts with, what it is held to and its limits. A child is held to all its parent
//! is held to, whatever `with` says.
//!
//! An add-on reaches it through the `service` capability scoped to `sessions`, or to one
//! method (`sessions:start`); the `subagents` add-on offers `start` to the model as
//! `delegate`. An extension reaches it through [`Reach`](crate::Reach), or calls
//! [`Outside`] itself.
//!
//! **Starting a session is a decision point** ([`SESSION_START`]), which the harness
//! declares and asks the gates at before a child is started. That it is one is decided;
//! the names of what the request sends are not (D2 in `docs/open-questions.md`), and the one here
//! is a prototype: `docs/prototypes.md` says what it is for and what it found. A start a
//! gate denies fails the call with the gate's reason, and no session is started. One a
//! gate asks about is refused too, since nothing can wait for a person's answer there yet.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::string::ToString;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;

use corduroy_core::call::Serve;
use corduroy_core::{
    Asked, CallError, Decision, Gates, Message, Service, Services, SessionId, Verdict,
};
use serde_json::{Value, json};

use crate::HarnessError;
use crate::loops::{Loops, named};
use crate::outside::{Delivery, Outside};
use crate::session::{Sessions, end_of};
use crate::setup::Setup;

/// The decision point asked before a session is started.
///
/// A prototype of its request, which is JSON text: `{"session", "parent", "starter",
/// "task", "with"}`, where `session` is the id the new session would have, `parent` the session
/// whose tool call starts it, and `starter` who asks, as an event's source is written
/// (`plugin:subagents`). `with` is what the session would be started with, as its
/// `session/start` would hold it ([`Setup`]), and is there only where something is.
pub const SESSION_START: &str = "session/start";

/// Name of the service through which plugins start child sessions.
pub const SESSIONS: &str = "sessions";

/// How deep child sessions may nest below the session a person started.
pub const MAX_DEPTH: usize = 3;

/// What the model is told of something a person has been asked about and has not answered.
fn waiting(decision: &Decision, ask: &str) -> String {
    format!(
        "gate `{}` asked a person whether this may be done (ask {ask}): {}. It has not been \
         answered, so nothing was done. Go on with something else, and ask for it again once \
         a person has answered",
        decision.gate,
        decision.verdict.reason()
    )
}

/// The [`SESSIONS`] service.
#[derive(Debug)]
pub(crate) struct SessionsService {
    pub(crate) sessions: Arc<Sessions>,
    pub(crate) loops: Arc<Loops>,
    /// Which holds this service in turn, so it is not kept alive by it.
    pub(crate) services: Weak<Services>,
    pub(crate) gates: Arc<Gates>,
    /// What raises a signal and reads the waits for both bindings, so that an add-on and an
    /// extension do it through the same code and leave the same record.
    pub(crate) outside: Arc<Outside>,
}

impl Service for SessionsService {
    fn call(&self, caller: &str, method: &str, payload: &str) -> Result<String, CallError> {
        let payload: Value = serde_json::from_str(payload)
            .map_err(|error| CallError::InvalidInput(error.to_string()))?;
        match method {
            "start" => self.start(caller, &payload),
            "wait" => wait(caller, &payload),
            "signal" => self.signal(caller, &payload),
            "waits" => Ok(self.waits(caller)),
            "say" => self.say(caller, &payload),
            _ => Err(CallError::Unknown(format!("method `{method}`"))),
        }
    }
}

/// The text of `payload`'s field `name`, which must be there and not blank.
fn required<'a>(payload: &'a Value, name: &str) -> Result<&'a str, CallError> {
    payload
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| CallError::InvalidInput(format!("`{name}` is required")))
}

/// Whether `name` is a signal under the plugin `caller`'s own name: `<caller>/<what>`.
fn own_signal(caller: &str, name: &str) -> Result<(), CallError> {
    let own = name
        .strip_prefix(caller)
        .is_some_and(|what| what.starts_with('/') && what.len() > 1);
    if own {
        Ok(())
    } else {
        Err(CallError::Denied(format!(
            "`{caller}` waits for and raises only signals named `{caller}/…`, not `{name}`"
        )))
    }
}

/// Why a session cannot be started with `setup`, if it cannot: it names a loop that is
/// neither in `loops` nor one of `services`, or something it cannot be held to.
pub(crate) fn unfit(setup: &Setup, loops: &Loops, services: &Services) -> Option<String> {
    let unknown = setup
        .looping
        .as_ref()
        .filter(|name| named(loops, services, name).is_none())
        .map(|name| format!("no loop is registered as `{name}`"));
    unknown.or_else(|| setup.flaw())
}

/// What the caller is told of `error`, from [`Outside`]: a session that does not exist is
/// the caller's mistake, anything else is a failure.
fn refused(error: HarnessError) -> CallError {
    match error {
        HarnessError::UnknownSession(_) => CallError::InvalidInput(error.to_string()),
        other => CallError::Failed(other.to_string()),
    }
}

/// `wait`: make the tool call being served wait for the signal `name`, which is under the
/// caller's own name.
fn wait(caller: &str, payload: &Value) -> Result<String, CallError> {
    let name = required(payload, "name")?;
    own_signal(caller, name)?;
    let serving = corduroy_core::call::current().is_some_and(|scope| scope.call.is_some());
    if !serving || !corduroy_core::call::wait_for(name) {
        return Err(CallError::Denied(format!(
            "`{caller}` may wait only while serving a tool call"
        )));
    }
    Ok(json!({ "name": name }).to_string())
}

impl SessionsService {
    /// `signal`: raise the signal `name`, under the caller's own name, for the calls of
    /// `session` that wait for it, as [`Outside::signal`] does.
    fn signal(&self, caller: &str, payload: &Value) -> Result<String, CallError> {
        let session = SessionId::new(required(payload, "session")?);
        let name = required(payload, "name")?;
        own_signal(caller, name)?;
        let text = payload
            .get("payload")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let raised = match payload.get("brought").and_then(Value::as_str) {
            None | Some("ok") => self.outside.signal(caller, &session, name, text),
            Some("failed") => self.outside.signal_failed(caller, &session, name, text),
            Some(other) => {
                return Err(CallError::InvalidInput(format!(
                    "`brought` is `ok` or `failed`, not `{other}`: only the harness gives a \
                     wait up as lost"
                )));
            }
        };
        let waited = raised.map_err(refused)?;
        Ok(json!({ "waited": waited }).to_string())
    }

    /// `say`: say `text` to `session`, as [`Outside::say_once`] does with an `id` and
    /// [`Outside::say`] without: recorded as given through the caller, so that it is told
    /// from what a person typed.
    fn say(&self, caller: &str, payload: &Value) -> Result<String, CallError> {
        let session = SessionId::new(required(payload, "session")?);
        let text = required(payload, "text")?;
        let message = Message::user().text(text);
        let repeated = payload
            .get("id")
            .and_then(Value::as_str)
            .map_or_else(
                || {
                    self.outside
                        .say_message(caller, &session, &message)
                        .map(|()| false)
                },
                |id| {
                    self.outside
                        .say_once(caller, &session, id, &message)
                        .map(|delivery| matches!(delivery, Delivery::Repeated(_)))
                },
            )
            .map_err(refused)?;
        Ok(json!({ "repeated": repeated }).to_string())
    }

    /// `waits`: the tool calls, in every session, that wait for a signal under the caller's
    /// own name, which are the waits it may answer.
    fn waits(&self, caller: &str) -> String {
        let waits: Vec<Value> = self
            .outside
            .waits()
            .into_iter()
            .filter(|wait| own_signal(caller, &wait.signal).is_ok())
            .map(|wait| {
                json!({
                    "session": wait.session.as_str(),
                    "call": wait.call,
                    "tool": wait.tool,
                    "name": wait.signal,
                })
            })
            .collect();
        json!({ "waits": waits }).to_string()
    }

    /// `start`: start a child session of the session whose tool call is being served, for
    /// a task, and make the call wait for the child's end.
    fn start(&self, caller: &str, payload: &Value) -> Result<String, CallError> {
        let task = payload
            .get("task")
            .and_then(Value::as_str)
            .filter(|task| !task.trim().is_empty())
            .ok_or_else(|| CallError::InvalidInput("`task` is required".to_owned()))?;
        let task = match payload.get("instructions").and_then(Value::as_str) {
            Some(instructions) if !instructions.trim().is_empty() => {
                format!("{instructions}\n\n{task}")
            }
            _ => task.to_owned(),
        };
        let services = self.services.upgrade().unwrap_or_default();
        let setup = payload
            .get("with")
            .map_or_else(|| Ok(Setup::new()), Setup::read)
            .and_then(|setup| unfit(&setup, &self.loops, &services).map_or(Ok(setup), Err))
            .map_err(|why| CallError::InvalidInput(format!("`with`: {why}")))?;
        // Only a tool call can wait for the child, so nothing is started for anything else
        // (a gate, a prompt part, a tool called by another tool): a child nobody waits for
        // would be left behind.
        let scope = corduroy_core::call::current()
            .filter(|scope| scope.call.is_some())
            .ok_or_else(|| {
                CallError::Denied(format!(
                    "`{caller}` may start a session only while serving a tool call"
                ))
            })?;
        let parent = scope.session;
        let depth = self.depth(&parent);
        if depth >= MAX_DEPTH {
            return Err(CallError::Denied(format!(
                "sessions nest at most {MAX_DEPTH} deep; `{parent}` is {depth} deep"
            )));
        }
        // The first free `<parent>/<n>`: a person may have started one by that name.
        let taken: Vec<SessionId> = self
            .sessions
            .list()
            .into_iter()
            .map(|info| info.id)
            .collect();
        // One more name than there are sessions is always enough to find a free one.
        let child = (1..=taken.len() + 1)
            .map(|n| SessionId::new(format!("{parent}/{n}")))
            .find(|id| !taken.contains(id))
            .ok_or_else(|| CallError::Failed("no session name is free".to_owned()))?;
        let setup = setup.within(&self.sessions.setup(&parent).grants);
        let mut request = json!({
            "session": child.as_str(),
            "parent": parent.as_str(),
            "starter": format!("plugin:{caller}"),
            "task": task,
        });
        if let (false, Some(fields)) = (setup.is_empty(), request.as_object_mut()) {
            fields.insert("with".to_owned(), setup.to_value());
        }
        self.gate(&parent, request)?;
        let child = self
            .sessions
            .start_with(child, Some(&parent), Some(task), setup)
            .map_err(|error| CallError::Failed(error.to_string()))?;
        if !corduroy_core::call::wait_for(&end_of(&child)) {
            return Err(CallError::Failed("the call cannot wait".to_owned()));
        }
        Ok(json!({ "session": child.as_str() }).to_string())
    }

    /// Ask the gates whether a session may be started under `parent` as `request` says, and
    /// record what they said in the parent's session. Nothing is recorded if no gate has an
    /// opinion.
    fn gate(&self, parent: &SessionId, request: Value) -> Result<(), CallError> {
        let asking = request.to_string();
        // The gates are asked for the session that starts the other, without its tool
        // call: a gate that waited there would hold the call it is asked about. An ask is
        // put to a person where the host takes their answers: it is recorded there, and
        // found answered when the same session is asked for again.
        // Nor are they held to what the session is: they guard it.
        let serve = Serve::session(parent.clone()).held_to(Arc::default());
        let (settled, _) = serve.run(|| {
            let decision = self.gates.decide(SESSION_START, &asking)?;
            let asked = matches!(decision.verdict, Verdict::Ask(_))
                .then(|| self.gates.settle(SESSION_START, &asking, &decision))
                .flatten();
            Some((decision, asked))
        });
        let Some((decision, asked)) = settled else {
            return Ok(());
        };
        let denied = |why: String| Err(CallError::Denied(why));
        match asked {
            Some(Asked::Allowed) => return Ok(()),
            Some(Asked::Refused(reason)) => {
                return denied(format!("a person declined this: {reason}"));
            }
            Some(Asked::Waiting(id)) => return denied(waiting(&decision, &id)),
            Some(_) | None => {}
        }
        self.record(parent, request, &decision)?;
        match decision.verdict {
            Verdict::Allow => Ok(()),
            Verdict::Deny(reason) => {
                denied(format!("denied by gate `{}`: {reason}", decision.gate))
            }
            Verdict::Ask(reason) => denied(format!(
                "gate `{}` asked for a person's approval, which starting a session cannot \
                 wait for yet: {reason}",
                decision.gate
            )),
        }
    }

    /// Record what the gates decided about `request` in the session `parent`.
    fn record(
        &self,
        parent: &SessionId,
        mut request: Value,
        decision: &Decision,
    ) -> Result<(), CallError> {
        if let Some(fields) = request.as_object_mut() {
            fields.insert("point".to_owned(), json!(SESSION_START));
            fields.insert("verdict".to_owned(), json!(decision.verdict.kind()));
            fields.insert("reason".to_owned(), json!(decision.verdict.reason()));
            fields.insert("gate".to_owned(), json!(decision.gate));
        }
        self.sessions
            .journal(parent)
            .and_then(|journal| Ok(journal.noted("gate/decision", &request)?))
            .map_err(|error| CallError::Failed(error.to_string()))
    }

    /// How many parents `session` has.
    fn depth(&self, session: &SessionId) -> usize {
        let all = self.sessions.list();
        let mut depth = 0;
        let mut current = session.clone();
        while let Some(parent) = all
            .iter()
            .find(|info| info.id == current)
            .and_then(|info| info.parent.clone())
        {
            depth += 1;
            current = parent;
            if depth > MAX_DEPTH {
                break;
            }
        }
        depth
    }
}
