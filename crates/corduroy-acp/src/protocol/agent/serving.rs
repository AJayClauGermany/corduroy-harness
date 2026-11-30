//! One connection to a client: what it asks for, what it is told, and what it is asked.
//!
//! Three threads meet here. The one that reads the client's messages carries out what
//! they ask, and is the only one that records anything ([`Outside`]). The one that commits
//! an event hears it here ([`Serving::heard`]) and tells the client; it records nothing
//! and waits for nothing, as a listener must. And one follows what the model writes
//! ([`Serving::follow`]). What they share is behind one lock, which is never held while
//! something is recorded: recording is heard at once, on the same thread, by the listener
//! that would take it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use corduroy_harness::core::{Emitter, Event, EventStream, Part, Query, SessionId, Source, Tools};
use corduroy_harness::message::decode;
use corduroy_harness::{Answer, HarnessError, Outside, Piece, Seen, SessionInfo, Shown, Watch};
use serde_json::{Value, json};

use super::super::wire::{Failure, Incoming, Sender};
use super::content::{self, text};
use super::updates;

/// How many events one read of the log asks for.
const PAGE: usize = 1000;

/// How long the thread that follows what the model writes waits for more before it looks
/// whether the connection is still there.
const TICK: Duration = Duration::from_millis(100);

/// The mutex's value, whatever became of a thread that held it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An event's payload as JSON, or nothing where it is not.
fn parsed(payload: &str) -> Value {
    serde_json::from_str(payload).unwrap_or(Value::Null)
}

/// The id a client knows the tool call `call` of `session` by: its own, or, for a call of
/// a session that `root` started, one that names that session too.
fn shown_id(root: &SessionId, session: &SessionId, call: &str) -> String {
    if root == session {
        call.to_owned()
    } else {
        format!("{session}:{call}")
    }
}

/// The id of the `number`th answer of a session's model that this connection told.
fn message_id(number: u64) -> String {
    format!("m{number}")
}

/// How much of an answer's text was told while it was written.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Told {
    /// None of it: the whole is told when it is committed.
    #[default]
    Nothing,
    /// All there was.
    All,
    /// Some, with some missed on the way: the whole is told when it is committed.
    Some,
}

/// The answer a session's model is writing, as far as the client was told of it.
#[derive(Debug, Default, Clone, Copy)]
struct Answering {
    /// Which of the session's answers it is.
    message: u64,
    /// How much of its text was told.
    text: Told,
    /// Whether any of what the model thinks was told.
    thought: bool,
}

/// A `session/prompt` that has not been answered: its run has not ended.
#[derive(Debug)]
struct Prompt {
    /// The request's id, which its response names.
    id: Value,
    /// Whether what it says is in the log yet.
    said: bool,
}

/// A tool call of a session, by the session and the call's id.
type Call = (SessionId, String);

/// What the threads of a connection share.
#[derive(Debug, Default)]
struct State {
    /// The sessions this client started or took up: it is told of these and of no other.
    attached: BTreeSet<SessionId>,
    /// The prompts not yet answered, oldest first.
    prompts: BTreeMap<SessionId, VecDeque<Prompt>>,
    /// How many messages wait for a session's run to end (the queue, a prototype).
    waiting: BTreeMap<SessionId, usize>,
    /// The input of each tool call that has no result yet.
    calls: BTreeMap<Call, Value>,
    /// The questions put to the client and not answered, by the request's id.
    asks: BTreeMap<u64, Call>,
    /// The calls a question was put about, so that none is put twice.
    asked: BTreeSet<Call>,
    /// How many requests this side has made.
    requests: u64,
    /// The answer each session's model is writing.
    answers: BTreeMap<SessionId, Answering>,
    /// The sessions whose model declined to answer its last request.
    refused: BTreeSet<SessionId>,
}

impl State {
    /// The attached session `session` is, or was started under.
    fn root_of(&self, session: &SessionId) -> Option<SessionId> {
        if self.attached.contains(session) {
            return Some(session.clone());
        }
        self.attached
            .iter()
            .find(|root| {
                session
                    .as_str()
                    .strip_prefix(root.as_str())
                    .is_some_and(|below| below.starts_with('/'))
            })
            .cloned()
    }

    /// Note that one more message waits for a run of `session` to end, or one fewer.
    fn waits(&mut self, session: &SessionId, more: bool) {
        let waiting = self.waiting.entry(session.clone()).or_default();
        *waiting = if more {
            waiting.saturating_add(1)
        } else {
            waiting.saturating_sub(1)
        };
    }

    /// Note whether the model of `session` declined to answer its last request.
    fn declined(&mut self, session: &SessionId, declined: bool) {
        if declined {
            self.refused.insert(session.clone());
        } else {
            self.refused.remove(session);
        }
    }

    /// Note that what the oldest prompt of `session` not yet in the log says now is.
    fn mark_said(&mut self, session: &SessionId) {
        let unsaid = self
            .prompts
            .get_mut(session)
            .and_then(|prompts| prompts.iter_mut().find(|prompt| !prompt.said));
        if let Some(prompt) = unsaid {
            prompt.said = true;
        }
    }

    /// Forget the prompt `id` of `session`, which was not recorded.
    fn forget(&mut self, session: &SessionId, id: &Value) {
        if let Some(prompts) = self.prompts.get_mut(session) {
            prompts.retain(|prompt| prompt.said || prompt.id != *id);
        }
    }

    /// The prompts a run of `session` that ended answers, and whether its model declined.
    ///
    /// A run answers the oldest prompt in the log. Where no message waits for a run of its
    /// own, it answers the others in the log too: they were said into this run.
    fn end(&mut self, session: &SessionId) -> (Vec<Value>, bool) {
        let refused = self.refused.remove(session);
        let all = self.waiting.get(session).copied().unwrap_or(0) == 0;
        let mut answered = Vec::new();
        let Some(prompts) = self.prompts.get_mut(session) else {
            return (answered, refused);
        };
        while let Some(prompt) = prompts
            .iter()
            .position(|prompt| prompt.said)
            .and_then(|position| prompts.remove(position))
        {
            answered.push(prompt.id);
            if !all {
                break;
            }
        }
        (answered, refused)
    }

    /// The sessions with a prompt not yet answered, but for those a question of `asked`
    /// (the sessions gates asked about, their own or ones they started) keeps waiting.
    fn prompted_and_not(&self, asked: &[SessionId]) -> Vec<SessionId> {
        let waiting: BTreeSet<SessionId> = asked
            .iter()
            .filter_map(|session| self.root_of(session))
            .collect();
        self.prompts
            .iter()
            .filter(|(session, prompts)| !prompts.is_empty() && !waiting.contains(*session))
            .map(|(session, _)| session.clone())
            .collect()
    }

    /// Begin the next answer of `session`, and say what was told of the one that is now
    /// whole, with the id to tell the rest of it under.
    fn finish_answer(&mut self, session: &SessionId) -> (String, Answering) {
        let was = self.answers.get(session).copied().unwrap_or_default();
        // An answer of which pieces were missed is told whole, as a message of its own.
        let whole = if was.text == Told::Some {
            was.message.saturating_add(1)
        } else {
            was.message
        };
        let next = Answering {
            message: whole.saturating_add(1),
            ..Answering::default()
        };
        self.answers.insert(session.clone(), next);
        (message_id(whole), was)
    }
}

/// A question a gate put about a tool call.
struct Question<'a> {
    /// The session the call is in.
    session: &'a SessionId,
    /// The call's id.
    call: &'a str,
    /// The tool called.
    tool: &'a str,
    /// What it was called with.
    input: &'a Value,
    /// Which gate asks, and why.
    why: String,
}

/// What a connection is made from, all of it the front end's.
pub(super) struct Parts {
    /// The front end's name, which what it records names.
    pub(super) name: String,
    /// The directory the agent works in.
    pub(super) workspace: PathBuf,
    /// The record.
    pub(super) events: Arc<EventStream>,
    /// Where what the client does is recorded.
    pub(super) outside: Arc<Outside>,
    /// The agent's tools, of which a call's kind is read.
    pub(super) tools: Arc<Tools>,
    /// What the front end notes in the record as itself.
    pub(super) emitter: Emitter,
}

/// One connection to a client. See the [module](self).
pub(super) struct Serving {
    parts: Parts,
    sender: Sender,
    /// What each session's model is writing.
    watch: Watch,
    /// Held while what the model wrote is read and told, so that it is told in order
    /// whichever thread looks.
    writing: Mutex<()>,
    state: Mutex<State>,
    closed: AtomicBool,
}

/// What `initialize` is answered with: the version spoken, and what this agent can do.
fn initialized() -> Value {
    json!({
        "protocolVersion": crate::PROTOCOL_VERSION,
        "agentCapabilities": {
            "loadSession": true,
            "promptCapabilities": {"image": true, "audio": false, "embeddedContext": true},
            "mcpCapabilities": {"http": false, "sse": false},
            "sessionCapabilities": {"list": {}, "resume": {}},
        },
        "agentInfo": {
            "name": "corduroy",
            "title": "corduroy",
            "version": env!("CARGO_PKG_VERSION"),
        },
        "authMethods": [],
    })
}

/// Why a prompt for `session` was not recorded.
fn refusal(session: &SessionId, error: &HarnessError) -> Failure {
    let run = match error {
        HarnessError::Waiting(_) => "waiting",
        HarnessError::Unfinished(_) => "unfinished",
        _ => return Failure::internal(error.to_string()),
    };
    Failure::internal(format!(
        "{error}. `session/cancel` ends the run `{session}` has, and it takes a prompt then"
    ))
    .with(json!({"corduroy": {"session": session.as_str(), "run": run}}))
}

/// What a prompt whose run failed is answered with.
fn failed(end: &Value) -> Failure {
    Failure::internal(format!("the run failed: {}", text(end, "reason")))
        .with(json!({"corduroy": {"status": "failed", "kind": text(end, "kind")}}))
}

/// Whether `info` is a session another started for a task, which a client is not offered.
fn started_for_a_task(info: &SessionInfo) -> bool {
    info.parent.as_ref().is_some_and(|parent| {
        info.id
            .as_str()
            .strip_prefix(parent.as_str())
            .is_some_and(|below| below.starts_with('/'))
    })
}

impl Serving {
    /// A connection that sends through `sender`.
    pub(super) fn new(parts: Parts, sender: Sender) -> Self {
        Self {
            watch: parts.outside.watch(None),
            parts,
            sender,
            writing: Mutex::new(()),
            state: Mutex::new(State::default()),
            closed: AtomicBool::new(false),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Whether the connection has ended.
    pub(super) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// Tell the client nothing more.
    pub(super) fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }

    /// Tell the client `update` of `session`.
    fn update(&self, session: &SessionId, update: &Value) {
        let params = json!({"sessionId": session.as_str(), "update": update});
        self.sender.notify("session/update", &params);
    }
}

// What the client sends, carried out on the thread that reads it.
impl Serving {
    /// Carry out `incoming`, a message of the client's, or answer what was no message.
    pub(super) fn take(&self, incoming: Result<Incoming, Failure>) {
        match incoming {
            Err(failure) => self.sender.fail(&Value::Null, &failure),
            Ok(Incoming::Request { id, method, params }) => {
                match self.request(&id, &method, &params) {
                    Ok(Some(result)) => self.sender.respond(&id, &result),
                    // A prompt, which is answered when its run ends.
                    Ok(None) => {}
                    Err(failure) => self.sender.fail(&id, &failure),
                }
            }
            Ok(Incoming::Notification { method, params }) => self.told(&method, &params),
            Ok(Incoming::Response { id, outcome }) => self.answered(&id, outcome),
        }
    }

    /// What the request `method` is answered with now, or `None` if it is answered later.
    fn request(&self, id: &Value, method: &str, params: &Value) -> Result<Option<Value>, Failure> {
        Ok(Some(match method {
            "initialize" => initialized(),
            "authenticate" => json!({}),
            "session/new" => self.begin(params)?,
            "session/load" => self.attach(params, true)?,
            "session/resume" => self.attach(params, false)?,
            "session/list" => self.list()?,
            "session/prompt" => {
                self.prompt(id, params)?;
                return Ok(None);
            }
            other => return Err(Failure::no_method(other)),
        }))
    }

    /// Refuse a session that would work anywhere but where this agent does: an agent is
    /// one workspace, with its log and its grants.
    fn here(&self, params: &Value) -> Result<(), Failure> {
        let cwd = text(params, "cwd");
        if cwd.is_empty() {
            return Err(Failure::invalid(
                "`cwd` is required: the directory the session works in",
            ));
        }
        let asked = Path::new(cwd)
            .canonicalize()
            .map_err(|error| Failure::invalid(format!("`cwd` {cwd}: {error}")))?;
        if asked == self.parts.workspace {
            return Ok(());
        }
        let workspace = self.parts.workspace.display().to_string();
        Err(Failure::invalid(format!(
            "this agent works in {workspace}, and a session of it cannot work in {cwd}: start \
             the agent there (`corduroy --workspace {cwd} acp`)"
        ))
        .with(json!({"corduroy": {"workspace": workspace}})))
    }

    /// Start a session for the client: `session/new`.
    fn begin(&self, params: &Value) -> Result<Value, Failure> {
        self.here(params)?;
        let session = self.start()?;
        self.attach_to(&session);
        let mut result = json!({"sessionId": session.as_str()});
        if let (Some(left_out), Some(fields)) =
            (self.servers_left_out(params), result.as_object_mut())
        {
            fields.insert(
                "_meta".to_owned(),
                json!({"corduroy": {"mcpServers": left_out}}),
            );
        }
        Ok(result)
    }

    /// Start a session under the first free name `acp-<n>`: those of earlier connections
    /// are in the log.
    fn start(&self) -> Result<SessionId, Failure> {
        for number in 1..=u32::MAX {
            match self
                .parts
                .outside
                .start(&self.parts.name, SessionId::new(format!("acp-{number}")))
            {
                Ok(session) => return Ok(session),
                Err(HarnessError::DuplicateSession(_)) => {}
                Err(error) => return Err(Failure::internal(error.to_string())),
            }
        }
        Err(Failure::internal("no session name is free"))
    }

    /// Say, where the client hands the session MCP servers, that none was connected: an
    /// agent's servers are those its agent file names, for every session alike.
    fn servers_left_out(&self, params: &Value) -> Option<String> {
        let servers = params.get("mcpServers").and_then(Value::as_array)?;
        let names: Vec<&str> = servers.iter().map(|server| text(server, "name")).collect();
        if names.is_empty() {
            return None;
        }
        let note = format!(
            "not connected: {}. This agent's MCP servers are the [mcp.*] entries of its agent \
             file, and a session cannot bring its own",
            names.join(", ")
        );
        let line = json!({"level": "warn", "message": note, "truncated": false});
        drop(self.parts.emitter.emit("plugin/log", line.to_string()));
        Some(note)
    }

    /// Take up a session the log holds: `session/load`, which tells the client what was
    /// said in it so far, and `session/resume`, which does not.
    fn attach(&self, params: &Value, replay: bool) -> Result<Value, Failure> {
        self.here(params)?;
        let session = SessionId::new(text(params, "sessionId"));
        if !self.known()?.iter().any(|info| info.id == session) {
            return Err(Failure::not_found(format!(
                "there is no session `{session}`"
            )));
        }
        self.attach_to(&session);
        if replay {
            self.replay(&session)?;
        }
        self.put_waiting();
        Ok(json!({}))
    }

    /// Tell the client of `session` from now on. What its model wrote before, which the
    /// client was not told, is let go first: it is in the log, whole.
    fn attach_to(&self, session: &SessionId) {
        self.catch_up();
        self.state().attached.insert(session.clone());
    }

    /// The sessions the log holds.
    fn known(&self) -> Result<Vec<SessionInfo>, Failure> {
        SessionInfo::read(&self.parts.events).map_err(|error| Failure::internal(error.to_string()))
    }

    /// The sessions a client can take up: `session/list`.
    fn list(&self) -> Result<Value, Failure> {
        let cwd = self.parts.workspace.display().to_string();
        let sessions: Vec<Value> = self
            .known()?
            .iter()
            .filter(|info| !started_for_a_task(info))
            .map(|info| json!({"sessionId": info.id.as_str(), "cwd": cwd}))
            .collect();
        Ok(json!({"sessions": sessions, "nextCursor": null}))
    }

    /// Tell the client everything `session` holds so far, in order.
    fn replay(&self, session: &SessionId) -> Result<(), Failure> {
        let mut query = Query::first(PAGE).session(session.clone());
        loop {
            let page = self
                .parts
                .events
                .read(&query)
                .map_err(|error| Failure::internal(error.to_string()))?;
            for event in &page {
                self.replayed(session, event);
            }
            match page.last() {
                Some(last) if page.len() >= PAGE => query = query.after(last.id),
                _ => return Ok(()),
            }
        }
    }

    /// Tell the client of `event`, which `session` holds from before.
    fn replayed(&self, session: &SessionId, event: &Event) {
        if event.topic == "message" {
            self.said_before(session, event);
        } else {
            self.tool_event(session, session, &event.topic, &parsed(&event.payload));
        }
    }

    /// Put to the client the questions that waited before it took their session up.
    fn put_waiting(&self) {
        for ask in self.parts.outside.asks() {
            let Some(root) = self.state().root_of(&ask.session) else {
                continue;
            };
            let question = Question {
                session: &ask.session,
                call: &ask.call,
                tool: &ask.tool,
                input: &parsed(&ask.input),
                why: format!("{} asks: {}", ask.gate, ask.reason),
            };
            self.put(&root, &question);
        }
    }

    /// Record what a `session/prompt` says. Its response waits for the run's end.
    fn prompt(&self, id: &Value, params: &Value) -> Result<(), Failure> {
        let session = SessionId::new(text(params, "sessionId"));
        if !self.state().attached.contains(&session) {
            return Err(Failure::not_found(format!(
                "`{session}` is not a session of this connection: `session/new` starts one and \
                 `session/load` takes one up"
            )));
        }
        let blocks = params
            .get("prompt")
            .and_then(Value::as_array)
            .ok_or_else(|| Failure::invalid("`prompt` is a list of content blocks"))?;
        let message = content::said(blocks)?;
        // Kept before it is recorded: what records it is heard at once, and marks it said.
        let prompt = Prompt {
            id: id.clone(),
            said: false,
        };
        self.state()
            .prompts
            .entry(session.clone())
            .or_default()
            .push_back(prompt);
        self.parts
            .outside
            .say_message(&self.parts.name, &session, &message)
            .map_err(|error| {
                self.state().forget(&session, id);
                refusal(&session, &error)
            })
    }

    /// Carry out a notification: `session/cancel` asks a session's run to stop.
    fn told(&self, method: &str, params: &Value) {
        let session = SessionId::new(text(params, "sessionId"));
        if method == "session/cancel" && self.state().attached.contains(&session) {
            // A session with no run has nothing to stop, which is no error to a notification.
            drop(self.parts.outside.stop(&self.parts.name, &session));
        }
    }

    /// Record the client's answer to a question this side put to it.
    fn answered(&self, id: &Value, outcome: Result<Value, Failure>) {
        let asked = id.as_u64().and_then(|id| self.state().asks.remove(&id));
        let Some((session, call)) = asked else {
            return;
        };
        let answer = match outcome {
            Ok(result) if updates::allows(&result) => Answer::Allow,
            Ok(_) => Answer::declined(),
            Err(failure) => Answer::Deny(format!(
                "the client could not put the question to a person: {failure}"
            )),
        };
        // Answered somewhere else first, or its run is over: then there is nothing to record.
        drop(
            self.parts
                .outside
                .answer(&self.parts.name, &session, &call, &answer),
        );
    }

    /// The client is gone: stop the runs it had prompted that are still working, and say
    /// so in the record, which is how the host hears of it. A run that waits for a
    /// person's answer is left waiting, in the log: whoever takes its session up next is
    /// put the question.
    pub(super) fn gone(&self) {
        let asked: Vec<SessionId> = self
            .parts
            .outside
            .asks()
            .into_iter()
            .map(|ask| ask.session)
            .collect();
        let working = self.state().prompted_and_not(&asked);
        self.close();
        for session in working {
            drop(self.parts.outside.stop(&self.parts.name, &session));
        }
        let line = json!({
            "level": "info",
            "message": "the client closed the connection: what it had prompted and was still \
                        working was asked to stop",
            "truncated": false,
        });
        drop(self.parts.emitter.emit("plugin/log", line.to_string()));
    }
}

// What the record says, told to the client from the thread that commits it.
impl Serving {
    /// Tell the client of `event`, if it is of a session the client has.
    pub(super) fn heard(&self, event: &Event) {
        if self.is_closed() {
            return;
        }
        let Some(session) = &event.session else {
            return;
        };
        let Some(root) = self.state().root_of(session) else {
            return;
        };
        // What the model wrote before this was committed is told before it.
        self.catch_up();
        let payload = parsed(&event.payload);
        if root == *session {
            self.own(&root, event, &payload);
        }
        if event.topic == "gate/decision" {
            self.asked(&root, session, &payload);
        } else {
            self.tool_event(&root, session, &event.topic, &payload);
        }
    }

    /// What `event` of the attached session `session` itself changes or tells.
    fn own(&self, session: &SessionId, event: &Event, payload: &Value) {
        match (event.topic.as_str(), &event.source) {
            ("message", Source::Agent) => self.wrote_whole(session, event),
            ("message", Source::User) => self.said(session, event, payload),
            ("message/waiting", _) => self.kept(session, payload),
            ("usage", _) => {
                let declined = text(payload, "stop") == "refused";
                self.state().declined(session, declined);
            }
            ("turn/end", _) => self.ended(session, payload),
            _ => {}
        }
    }

    /// Note that a message waits for the run of `session` to end, and that the prompt it
    /// is of is in the log, if it is one of this client's.
    fn kept(&self, session: &SessionId, payload: &Value) {
        let ours = text(payload, "via") == self.parts.name;
        let mut state = self.state();
        state.waits(session, true);
        if ours {
            state.mark_said(session);
        }
    }

    /// Note what a message of the person's in the log means for the prompts that wait.
    fn said(&self, session: &SessionId, event: &Event, payload: &Value) {
        if event.cause.is_some() {
            // A message that waited for a run to end is said now.
            self.state().waits(session, false);
        } else if text(payload, "via") == self.parts.name {
            self.state().mark_said(session);
        } else {
            // Said somewhere else (on the agent's page, say): the client is shown what
            // began the run it is about to hear of.
            self.said_before(session, event);
        }
    }

    /// Tell the client what the message `event` of `session` says, whole: what a person
    /// said as theirs, and what the model answered and thought as its own.
    fn said_before(&self, session: &SessionId, event: &Event) {
        let Ok(message) = decode(&event.payload) else {
            return;
        };
        let (said, thought) = match event.source {
            Source::User => ("user_message_chunk", ""),
            Source::Agent => ("agent_message_chunk", "agent_thought_chunk"),
            _ => return,
        };
        let id = format!("e{}", event.id);
        for part in &message.parts {
            match part {
                Part::Text(text) if !text.is_empty() => {
                    self.update(session, &updates::chunk(said, text, &id));
                }
                Part::Thinking { text, .. } if !text.is_empty() && !thought.is_empty() => {
                    self.update(session, &updates::chunk(thought, text, &id));
                }
                _ => {}
            }
        }
    }

    /// Tell the client what of the model's answer `event` it was not told as it was
    /// written.
    fn wrote_whole(&self, session: &SessionId, event: &Event) {
        let Ok(message) = decode(&event.payload) else {
            return;
        };
        let (id, told) = self.state().finish_answer(session);
        for part in &message.parts {
            match part {
                Part::Thinking { text, .. } if !told.thought && !text.is_empty() => {
                    self.update(session, &updates::chunk("agent_thought_chunk", text, &id));
                }
                Part::Text(text) if told.text != Told::All && !text.is_empty() => {
                    self.update(session, &updates::chunk("agent_message_chunk", text, &id));
                }
                _ => {}
            }
        }
    }

    /// Tell the client of a tool call of `session`, which `root` is or started: that it
    /// was asked for, that it runs, and what it returned.
    fn tool_event(&self, root: &SessionId, session: &SessionId, topic: &str, payload: &Value) {
        let call = text(payload, "id");
        let id = shown_id(root, session, call);
        match topic {
            "tool/call" => self.called(root, session, payload),
            "tool/start" => self.update(root, &updates::tool_started(&id)),
            "tool/result" => {
                self.state()
                    .calls
                    .remove(&(session.clone(), call.to_owned()));
                self.update(root, &updates::tool_result(&id, payload));
            }
            _ => {}
        }
    }

    /// Tell the client that the model asked for a tool call.
    fn called(&self, root: &SessionId, session: &SessionId, payload: &Value) {
        let (call, tool) = (text(payload, "id"), text(payload, "tool"));
        let input = payload.get("input").cloned().unwrap_or(Value::Null);
        let read_only = self
            .parts
            .tools
            .get(tool)
            .is_some_and(|tool| tool.spec().read_only);
        let within = (root != session).then(|| session.as_str());
        let called = updates::title(tool, &input, within);
        let id = shown_id(root, session, call);
        let told = updates::tool_call(&id, &called, tool, &input, read_only);
        self.state()
            .calls
            .insert((session.clone(), call.to_owned()), input);
        self.update(root, &told);
    }

    /// Put a gate's question about a tool call of the model's to the client, where
    /// `decision` is one.
    fn asked(&self, root: &SessionId, session: &SessionId, decision: &Value) {
        let asks = text(decision, "verdict") == "ask"
            && text(decision, "point") == "tool/call"
            && text(decision, "caller") == "agent";
        if !asks {
            return;
        }
        let call = text(decision, "id");
        let held = self
            .state()
            .calls
            .get(&(session.clone(), call.to_owned()))
            .cloned();
        let question = Question {
            session,
            call,
            tool: text(decision, "tool"),
            input: &held.unwrap_or(Value::Null),
            why: format!(
                "{} asks: {}",
                text(decision, "gate"),
                text(decision, "reason")
            ),
        };
        self.put(root, &question);
    }

    /// Put `question` to the client as a request for permission, once.
    fn put(&self, root: &SessionId, question: &Question<'_>) {
        let call = (question.session.clone(), question.call.to_owned());
        let request = {
            let mut state = self.state();
            if !state.asked.insert(call.clone()) {
                return;
            }
            state.requests = state.requests.saturating_add(1);
            let request = state.requests;
            state.asks.insert(request, call);
            request
        };
        let within = (root != question.session).then(|| question.session.as_str());
        let called = updates::title(question.tool, question.input, within);
        let id = shown_id(root, question.session, question.call);
        let asked = updates::permission(root.as_str(), &id, &called, question.input, &question.why);
        self.sender
            .request(request, "session/request_permission", &asked);
    }

    /// Answer the prompts the run of `session` that ended as `end` says was for.
    fn ended(&self, session: &SessionId, end: &Value) {
        let status = text(end, "status");
        let (prompts, refused) = self.state().end(session);
        let outcome = updates::stop_reason(status, refused)
            .map(|reason| updates::ended(reason, status))
            .ok_or_else(|| failed(end));
        for id in prompts {
            match &outcome {
                Ok(result) => self.sender.respond(&id, result),
                Err(failure) => self.sender.fail(&id, failure),
            }
        }
    }
}

// What the model is writing, told as it writes.
impl Serving {
    /// Tell the client whatever the models of its sessions wrote since the last look.
    fn catch_up(&self) {
        let _writing = lock(&self.writing);
        for shown in self.watch.take() {
            self.wrote(&shown);
        }
    }

    /// Tell the client one thing a model wrote, if it is of a session the client has.
    fn wrote(&self, shown: &Shown) {
        let mut state = self.state();
        if !state.attached.contains(&shown.session) {
            return;
        }
        let answering = state.answers.entry(shown.session.clone()).or_default();
        let (kind, said) = match &shown.seen {
            Seen::Piece(Piece::Text(said)) => {
                answering.text = match answering.text {
                    Told::Nothing | Told::All => Told::All,
                    Told::Some => Told::Some,
                };
                ("agent_message_chunk", said)
            }
            Seen::Piece(Piece::Thinking(said)) => {
                answering.thought = true;
                ("agent_thought_chunk", said)
            }
            // The request is made again: what follows is another message, and the client
            // keeps what it was told of this one, which the protocol cannot take back.
            Seen::Restarted => {
                answering.message = answering.message.saturating_add(1);
                (answering.text, answering.thought) = (Told::Nothing, false);
                return;
            }
            Seen::Missed => {
                answering.text = Told::Some;
                return;
            }
            _ => return,
        };
        let id = message_id(answering.message);
        drop(state);
        if !said.is_empty() {
            self.update(&shown.session, &updates::chunk(kind, said, &id));
        }
    }

    /// Keep telling the client what the models write, until the connection ends.
    pub(super) fn follow(&self) {
        while !self.is_closed() {
            if self.watch.pending(TICK) {
                self.catch_up();
            }
        }
    }
}
