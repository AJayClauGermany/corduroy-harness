//! The connection's own thread: everything a connected harness does that takes time or is
//! recorded.
//!
//! It owns the process the kernel started and every task handed over, and is told what to
//! do through one channel ([`Work`]): by the tool call that hands a task in, by the
//! listeners that hear a wait recorded and a run stopped, and by the thread that reads
//! what the other side sends. So nothing here is shared and nothing is locked, and what
//! is recorded is recorded from a thread that is nobody's listener.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use corduroy_backends::{Kernels, Process};
use corduroy_harness::Outside;
use corduroy_harness::core::call::Serve;
use corduroy_harness::core::{Asked, Decision, Emitter, Gates, SessionId, Verdict};
use serde_json::{Value, json};

use super::super::wire::{self, Failure, Incoming, Sender};
use super::{Connect, END, PERMISSION, POINT, START, UPDATE};
use crate::PROTOCOL_VERSION;

/// How often the thread looks whether the other side is overdue, while it waits for it to
/// start or to start a session.
const TICK: Duration = Duration::from_millis(100);

/// The most of one update of the other side's that is recorded whole, in bytes.
const UPDATE_BYTES: usize = 4096;

/// The protocol's kinds of tool call that only read.
const READS: [&str; 4] = ["read", "search", "think", "fetch"];

/// The string under `key` of `value`, or nothing.
fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// How far a task has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Its tool call said it waits; the wait is not in the log yet.
    Handed,
    /// Its wait is in the log, and the other side is not ready for it yet.
    Waiting,
    /// The other side was asked for a session, as this request.
    Starting(u64),
    /// The other side was prompted, as this request, and is working.
    Working(u64),
}

/// A task handed to the other harness by one tool call.
#[derive(Debug)]
pub(super) struct Task {
    /// The session here the call is in.
    session: SessionId,
    /// The call's id.
    call: String,
    /// What the other side is asked to do.
    prompt: String,
    /// The other side's session: one named to go on in, or the one it started.
    remote: Option<String>,
    stage: Stage,
    /// What the other side has answered so far.
    said: String,
    /// The part of it not yet recorded as an event.
    unsent: String,
    /// What it asked permission for and was refused here, each with why.
    refused: Vec<String>,
    /// When it reached its stage.
    since: Instant,
}

impl Task {
    /// The task `prompt`, for the call `call` of `session`, in the other side's session
    /// `remote` if one is named.
    pub(super) fn new(
        session: SessionId,
        call: String,
        prompt: String,
        remote: Option<String>,
    ) -> Self {
        Self {
            session,
            call,
            prompt,
            remote,
            stage: Stage::Handed,
            said: String::new(),
            unsent: String::new(),
            refused: Vec::new(),
            since: Instant::now(),
        }
    }

    /// Move to `stage`, now.
    fn reach(&mut self, stage: Stage) {
        self.stage = stage;
        self.since = Instant::now();
    }

    /// Whether the response to the request `id` is this task's.
    const fn expects(&self, id: u64) -> bool {
        matches!(self.stage, Stage::Starting(asked) | Stage::Working(asked) if asked == id)
    }

    /// Whether the other side is working on this task in its session `remote`.
    fn works_in(&self, remote: &str) -> bool {
        matches!(self.stage, Stage::Working(_)) && self.remote.as_deref() == Some(remote)
    }
}

/// Something for the connection's thread to do.
pub(super) enum Work {
    /// A tool call hands in a task, whose result comes with this signal.
    Task(String, Task),
    /// The wait for this signal is in the log: the task may be handed over. With it comes
    /// a way to tell this thread things, for whatever reads the other side.
    Waits(String, mpsc::Sender<Self>),
    /// The run of this session was asked to stop.
    Stopped(SessionId),
    /// The other side, as this connection, sent a message.
    Arrived(u64, Result<Incoming, Failure>),
    /// The other side, as this connection, is gone.
    Gone(u64),
    /// The host is about to drive runs: answer the waits an earlier process left, and say
    /// how many there were.
    Opened(mpsc::Sender<usize>),
    /// The plugin is unloaded.
    Close,
}

/// A connection to the other side: the process, and what is known of it.
struct Link {
    sender: Sender,
    process: Box<dyn Process>,
    /// Which connection of this plugin's it is, so that what an earlier one sends late is
    /// told apart.
    generation: u64,
    /// The request that asked what it speaks.
    initialize: u64,
    /// Whether it has answered that.
    ready: bool,
    /// Whether it takes up a session it did not start in this connection.
    load: bool,
    /// The sessions of its own that this connection started or took up.
    sessions: BTreeSet<String>,
    since: Instant,
}

impl Link {
    /// End the connection, and the process with it.
    fn end(mut self) {
        self.process.kill();
    }
}

/// What the connection's thread reaches of the agent: the kernels that start the other
/// side, the gates its requests are put to, and where what it brings is recorded.
pub(super) struct Reach {
    pub(super) kernels: Arc<Kernels>,
    pub(super) gates: Arc<Gates>,
    pub(super) outside: Arc<Outside>,
    pub(super) emitter: Emitter,
}

/// The connection's thread. See the [module](self).
pub(super) struct Worker {
    /// The name the harness is connected under.
    name: String,
    /// The plugin's name, which its signals and its events carry.
    plugin: String,
    connect: Connect,
    kernels: Arc<Kernels>,
    gates: Arc<Gates>,
    outside: Arc<Outside>,
    emitter: Emitter,
    link: Option<Link>,
    /// How many connections there have been.
    generations: u64,
    /// How many requests this side has made.
    requests: u64,
    /// The tasks under way, by the signal each one's result comes with.
    tasks: BTreeMap<String, Task>,
}

/// How many refusals a call's result names; the rest are counted.
const NAMED: usize = 3;

/// What the other side was `refused` here while it worked, for the last line of a call's
/// result. The model here is told, since the other side may end its turn without a word
/// when it is refused: the first harness that was not this one did, when it was connected.
fn refusals(refused: &[String]) -> String {
    if refused.is_empty() {
        return String::new();
    }
    let named: Vec<&str> = refused.iter().take(NAMED).map(String::as_str).collect();
    let more = match refused.len().saturating_sub(NAMED) {
        0 => String::new(),
        more => format!(", and {more} more"),
    };
    format!(
        "; it was refused permission here for {}{more}",
        named.join(", ")
    )
}

/// What a tool call is answered with when the other side answered: what it said, and the
/// session it said it in, with how it stopped and what it was refused here.
fn answer(name: &str, task: &Task, stop: &str) -> String {
    let how = match stop {
        "end_turn" => "it finished",
        "max_tokens" => "its answer was cut off at the most its model may write",
        "max_turn_requests" => "it ran out of turns before it finished",
        "refusal" => "its model declined to answer",
        "cancelled" => "it was stopped",
        _ => "it stopped",
    };
    let session = task.remote.as_deref().unwrap_or_default();
    format!(
        "{}\n\n[{name}, session `{session}`: {how}{}]",
        task.said.trim_end(),
        refusals(&task.refused)
    )
}

/// What a tool call is answered with when the other side did not do the task, for `why`.
fn failure(name: &str, task: &Task, why: &str) -> String {
    let said = if task.said.trim().is_empty() {
        String::new()
    } else {
        format!(" Before that it had said:\n{}", task.said.trim_end())
    };
    format!("the harness `{name}` did not finish this: {why}.{said}")
}

/// What a tool call is answered with when the other side is gone, for `why`.
fn lost(name: &str, why: &str) -> String {
    format!(
        "the harness `{name}` was lost before it answered: {why}. Nothing more is known of \
         what it did: check before handing it the task again."
    )
}

/// `update` of the other side's as it is recorded: whole, or with only what names it where
/// it is long.
fn recorded(update: &Value) -> Value {
    if update.to_string().len() <= UPDATE_BYTES {
        return update.clone();
    }
    let kept: serde_json::Map<String, Value> =
        ["sessionUpdate", "toolCallId", "title", "kind", "status"]
            .iter()
            .filter_map(|key| Some(((*key).to_owned(), update.get(*key)?.clone())))
            .chain([("cut".to_owned(), json!(true))])
            .collect();
    Value::Object(kept)
}

/// The answer to a request for permission: the first of `options` of the kind `kind`, or
/// that the question was dismissed where there is none.
fn chosen(options: &Value, kind: &str) -> Value {
    options
        .as_array()
        .into_iter()
        .flatten()
        .find(|option| text(option, "kind") == kind)
        .map_or_else(
            || json!({"outcome": "cancelled"}),
            |option| json!({"outcome": "selected", "optionId": text(option, "optionId")}),
        )
}

/// What `initialize` is asked with: the version spoken, and that this side offers the
/// other neither its files nor a terminal.
fn greeting() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "clientCapabilities": {
            "fs": {"readTextFile": false, "writeTextFile": false},
            "terminal": false,
        },
        "clientInfo": {
            "name": "corduroy",
            "title": "corduroy",
            "version": env!("CARGO_PKG_VERSION"),
        },
    })
}

impl Worker {
    /// The thread of the harness connected as `name` by the plugin `plugin`.
    pub(super) fn new(name: String, plugin: String, connect: Connect, reach: Reach) -> Self {
        Self {
            name,
            plugin,
            connect,
            kernels: reach.kernels,
            gates: reach.gates,
            outside: reach.outside,
            emitter: reach.emitter,
            link: None,
            generations: 0,
            requests: 0,
            tasks: BTreeMap::new(),
        }
    }

    /// Do what `todo` brings, until the plugin is unloaded or nothing can bring more.
    pub(super) fn run(mut self, todo: &mpsc::Receiver<Work>) {
        loop {
            // Only something overdue is worth waking for.
            let work = if self.timing() {
                todo.recv_timeout(TICK)
            } else {
                todo.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match work {
                Ok(Work::Close) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(work) => self.carry_out(work),
                Err(RecvTimeoutError::Timeout) => self.overdue(),
            }
        }
        if let Some(link) = self.link.take() {
            link.end();
        }
    }

    fn carry_out(&mut self, work: Work) {
        match work {
            Work::Task(signal, task) => {
                self.tasks.insert(signal, task);
            }
            Work::Waits(signal, own) => self.waits(&signal, own),
            Work::Stopped(session) => self.stopped(&session),
            Work::Arrived(generation, incoming) if self.current(generation) => {
                self.arrived(incoming);
            }
            Work::Gone(generation) if self.current(generation) => {
                self.lose("its process ended, or closed its output");
            }
            Work::Opened(answered) => drop(answered.send(self.answer_lost())),
            // From a connection that is over, or the end of this thread, which `run` sees.
            Work::Arrived(..) | Work::Gone(_) | Work::Close => {}
        }
    }

    /// Whether `generation` is the connection there is now.
    fn current(&self, generation: u64) -> bool {
        self.link
            .as_ref()
            .is_some_and(|link| link.generation == generation)
    }

    /// The id of the next request this side makes.
    const fn next_request(&mut self) -> u64 {
        self.requests = self.requests.saturating_add(1);
        self.requests
    }

    /// Record something about `task` under `topic`, as an event of the session it is for.
    fn record(&self, task: &Task, topic: &str, mut said: Value) {
        if let Some(fields) = said.as_object_mut() {
            fields.insert("harness".to_owned(), json!(self.name));
            fields.insert("call".to_owned(), json!(task.call));
            fields.insert("remote_session".to_owned(), json!(task.remote));
        }
        // An event that cannot be stored closes the stream, which whoever commits next
        // is told: there is nobody here to tell.
        drop(
            self.emitter
                .emit_for(&task.session, topic, said.to_string()),
        );
    }

    /// Record what the other side wrote for `task` since the last time, as one piece.
    fn flush(&self, task: &mut Task) {
        if task.unsent.is_empty() {
            return;
        }
        let wrote = std::mem::take(&mut task.unsent);
        let update = json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": wrote},
        });
        self.record(task, UPDATE, json!({"update": update}));
    }

    /// End the task whose result comes with `signal`: record that the other side's work
    /// on it stopped as `stop`, and raise the signal with `result`.
    fn end(&mut self, signal: &str, stop: &str, result: &str) {
        let Some(mut task) = self.tasks.remove(signal) else {
            return;
        };
        self.flush(&mut task);
        self.record(&task, END, json!({"stop": stop}));
        // Nothing waits where the run here was stopped meanwhile: its call has an answer.
        // A task the other side did not do comes back as a failure, which the model is told
        // as it is of any tool that failed.
        let raised = if matches!(stop, "failed" | "lost") {
            self.outside
                .signal_failed(&self.plugin, &task.session, signal, result)
        } else {
            self.outside
                .signal(&self.plugin, &task.session, signal, result)
        };
        drop(raised);
    }

    /// End the task `signal` as one the other side did not do, for `why`.
    fn fail(&mut self, signal: &str, why: &str) {
        let Some(result) = self
            .tasks
            .get(signal)
            .map(|task| failure(&self.name, task, why))
        else {
            return;
        };
        self.end(signal, "failed", &result);
    }
}

// Handing a task over.
impl Worker {
    /// The wait for `signal` is in the log: connect, if not connected, and hand over what
    /// can be.
    fn waits(&mut self, signal: &str, own: mpsc::Sender<Work>) {
        let Some(task) = self.tasks.get_mut(signal) else {
            return;
        };
        task.reach(Stage::Waiting);
        if self.link.is_none()
            && let Err(why) = self.connect(own)
        {
            self.lose(&format!("it could not be started: {why}"));
            return;
        }
        self.advance();
    }

    /// Start the other side through the kernel, and ask what it speaks.
    fn connect(&mut self, own: mpsc::Sender<Work>) -> Result<(), String> {
        let mut process = self
            .kernels
            .spawn(&self.connect.kernel, &self.connect.spawn)
            .map_err(|error| error.to_string())?;
        let (Some(stdin), Some(stdout)) = (process.stdin(), process.stdout()) else {
            return Err("the process has no pipes".to_owned());
        };
        let sender = Sender::over(stdin, &format!("corduroy-{}-writer", self.plugin))?;
        self.generations = self.generations.saturating_add(1);
        let generation = self.generations;
        thread::Builder::new()
            .name(format!("corduroy-{}-reader", self.plugin))
            .spawn(move || {
                wire::read(stdout, |incoming| {
                    drop(own.send(Work::Arrived(generation, incoming)));
                });
                drop(own.send(Work::Gone(generation)));
            })
            .map_err(|error| error.to_string())?;
        let initialize = self.next_request();
        sender.request(initialize, "initialize", &greeting());
        self.link = Some(Link {
            sender,
            process,
            generation,
            initialize,
            ready: false,
            load: false,
            sessions: BTreeSet::new(),
            since: Instant::now(),
        });
        Ok(())
    }

    /// Hand over every task whose wait is in the log, if the other side is ready.
    fn advance(&mut self) {
        let waiting: Vec<String> = self
            .tasks
            .iter()
            .filter(|(_, task)| task.stage == Stage::Waiting)
            .map(|(signal, _)| signal.clone())
            .collect();
        for signal in waiting {
            if let Err(why) = self.begin(&signal) {
                self.fail(&signal, &why);
            }
        }
    }

    /// Ask the other side for the session the task `signal` is to be done in: a new one,
    /// or the one it names, taken up again if this connection does not have it.
    fn begin(&mut self, signal: &str) -> Result<(), String> {
        let request = self.next_request();
        let cwd = self.connect.cwd.display().to_string();
        let (Some(link), Some(task)) = (
            self.link.as_ref().filter(|link| link.ready),
            self.tasks.get_mut(signal),
        ) else {
            return Ok(());
        };
        let known = task
            .remote
            .as_ref()
            .map(|remote| (remote, link.sessions.contains(remote)));
        match known {
            Some((remote, true)) => {
                link.sender
                    .request(request, "session/prompt", &prompt(remote, &task.prompt));
                task.reach(Stage::Working(request));
            }
            Some((remote, false)) if link.load => {
                let load = json!({"sessionId": remote, "cwd": cwd, "mcpServers": []});
                link.sender.request(request, "session/load", &load);
                task.reach(Stage::Starting(request));
            }
            Some((remote, false)) => {
                return Err(format!(
                    "it does not take a session up again, and `{remote}` is not one this \
                     connection started"
                ));
            }
            None => {
                let new = json!({"cwd": cwd, "mcpServers": []});
                link.sender.request(request, "session/new", &new);
                task.reach(Stage::Starting(request));
            }
        }
        Ok(())
    }

    /// The other side has the session for the task `signal`: record it, and prompt.
    fn started(&mut self, signal: &str, result: &Value) {
        let request = self.next_request();
        let (Some(link), Some(task)) = (self.link.as_mut(), self.tasks.get_mut(signal)) else {
            return;
        };
        let session = text(result, "sessionId");
        if task.remote.is_none() && !session.is_empty() {
            task.remote = Some(session.to_owned());
        }
        let Some(remote) = task.remote.clone() else {
            self.fail(signal, "it started a session and did not say which");
            return;
        };
        link.sessions.insert(remote.clone());
        link.sender
            .request(request, "session/prompt", &prompt(&remote, &task.prompt));
        task.reach(Stage::Working(request));
        if let Some(task) = self.tasks.get(signal) {
            self.record(task, START, json!({}));
        }
    }
}

/// What `session/prompt` is asked with, to have `task` done in the session `remote`.
fn prompt(remote: &str, task: &str) -> Value {
    json!({"sessionId": remote, "prompt": [{"type": "text", "text": task}]})
}

// What the other side sends.
impl Worker {
    fn arrived(&mut self, incoming: Result<Incoming, Failure>) {
        match incoming {
            Ok(Incoming::Response { id, outcome }) => {
                self.answered(id.as_u64().unwrap_or(0), outcome);
            }
            Ok(Incoming::Notification { method, params }) if method == "session/update" => {
                self.updated(&params);
            }
            Ok(Incoming::Request { id, method, params }) => self.asked(&id, &method, &params),
            // A line that was no message, or something told that this side does not act on.
            Ok(Incoming::Notification { .. }) | Err(_) => {}
        }
    }

    /// The other side answered the request `id`.
    fn answered(&mut self, id: u64, outcome: Result<Value, Failure>) {
        let greets = self
            .link
            .as_ref()
            .is_some_and(|link| link.initialize == id && !link.ready);
        if greets {
            return self.greeted(outcome);
        }
        let asked = self
            .tasks
            .iter()
            .find(|(_, task)| task.expects(id))
            .map(|(signal, task)| (signal.clone(), task.stage));
        let Some((signal, stage)) = asked else {
            return;
        };
        match (stage, outcome) {
            (Stage::Starting(_), Ok(result)) => self.started(&signal, &result),
            (_, Ok(result)) => {
                let stop = Some(text(&result, "stopReason")).filter(|stop| !stop.is_empty());
                let stop = stop.unwrap_or("end_turn").to_owned();
                let said = self
                    .tasks
                    .get(&signal)
                    .map(|task| answer(&self.name, task, &stop));
                self.end(&signal, &stop, &said.unwrap_or_default());
            }
            (_, Err(refused)) => self.fail(&signal, &format!("it refused: {refused}")),
        }
    }

    /// The other side said what it speaks.
    fn greeted(&mut self, outcome: Result<Value, Failure>) {
        let spoken = outcome
            .as_ref()
            .ok()
            .and_then(|result| result.get("protocolVersion"));
        if spoken.and_then(Value::as_u64) == Some(PROTOCOL_VERSION) {
            let load = outcome.ok().and_then(|result| {
                result
                    .pointer("/agentCapabilities/loadSession")
                    .and_then(Value::as_bool)
            });
            if let Some(link) = self.link.as_mut() {
                (link.ready, link.load) = (true, load == Some(true));
            }
            return self.advance();
        }
        let why = match outcome {
            Ok(result) => format!(
                "it speaks version {} of the Agent Client Protocol, and this side version \
                 {PROTOCOL_VERSION}",
                result.get("protocolVersion").unwrap_or(&Value::Null)
            ),
            Err(refused) => format!("it refused to say what it speaks: {refused}"),
        };
        self.lose(&why);
    }

    /// The other side told of progress in one of its sessions.
    fn updated(&mut self, params: &Value) {
        let remote = text(params, "sessionId");
        let Some(signal) = self
            .tasks
            .iter()
            .find(|(_, task)| task.works_in(remote))
            .map(|(signal, _)| signal.clone())
        else {
            return;
        };
        let update = params.get("update").unwrap_or(&Value::Null);
        let Some(mut task) = self.tasks.remove(&signal) else {
            return;
        };
        match text(update, "sessionUpdate") {
            "agent_message_chunk" => {
                let wrote = update.pointer("/content/text").and_then(Value::as_str);
                task.said.push_str(wrote.unwrap_or_default());
                task.unsent.push_str(wrote.unwrap_or_default());
            }
            "tool_call" | "tool_call_update" | "plan" => {
                self.flush(&mut task);
                self.record(&task, UPDATE, json!({"update": recorded(update)}));
            }
            // What it thinks, and what this side has no word for, is its own.
            _ => {}
        }
        self.tasks.insert(signal, task);
    }

    /// The other side asked this side for `method`: for permission, which is put to the
    /// gates, or for something this side does not offer.
    fn asked(&mut self, id: &Value, method: &str, params: &Value) {
        let outcome = (method == "session/request_permission").then(|| self.permit(params));
        let Some(link) = &self.link else {
            return;
        };
        match outcome {
            Some(outcome) => link.sender.respond(id, &json!({"outcome": outcome})),
            None => link.sender.fail(id, &Failure::no_method(method)),
        }
    }

    /// Put the permission the other side asks for to the gates here, record what they
    /// said, keep a refusal for the call's result, and choose the answer: once, and never
    /// for good.
    fn permit(&mut self, params: &Value) -> Value {
        let remote = text(params, "sessionId");
        let Some((signal, task)) = self.tasks.iter().find(|(_, task)| task.works_in(remote)) else {
            return json!({"outcome": "cancelled"});
        };
        let signal = signal.clone();
        let call = params.get("toolCall").unwrap_or(&Value::Null);
        let kind = text(call, "kind");
        let request = json!({
            "harness": self.name,
            "session": task.session.as_str(),
            "id": text(call, "toolCallId"),
            "tool": text(call, "title"),
            "kind": kind,
            "input": call.get("rawInput").unwrap_or(&Value::Null),
            "read-only": READS.contains(&kind),
            "remote_session": remote,
        });
        let (verdict, gate, reason) = self.decide(&task.session, &request.to_string());
        let decided = json!({
            "tool": text(call, "title"), "kind": kind, "verdict": verdict, "gate": gate,
            "reason": reason,
        });
        self.record(task, PERMISSION, decided);
        let options = params.get("options").unwrap_or(&Value::Null);
        if verdict == "allow" {
            return chosen(options, "allow_once");
        }
        let refused = format!("`{}` ({reason})", text(call, "title"));
        if let Some(task) = self.tasks.get_mut(&signal) {
            task.refused.push(refused);
        }
        chosen(options, "reject_once")
    }

    /// What the gates here say of `request` at [`POINT`], asked for `session`: `allow` or
    /// `deny`, the gate that said it, and why. No gate with an opinion is a refusal, and
    /// so is a gate that asks where no person's answer is to be had.
    fn decide(&self, session: &SessionId, request: &str) -> (&'static str, String, String) {
        let (settled, _) = Serve::session(session.clone()).run(|| {
            let decision = self.gates.decide(POINT, request)?;
            let asked = matches!(decision.verdict, Verdict::Ask(_))
                .then(|| self.gates.settle(POINT, request, &decision))
                .flatten();
            Some((decision, asked))
        });
        let Some((Decision { verdict, gate }, asked)) = settled else {
            let why = "no gate here answers for what a connected harness asks permission for";
            return ("deny", String::new(), why.to_owned());
        };
        match (verdict, asked) {
            (Verdict::Allow, _) | (_, Some(Asked::Allowed)) => ("allow", gate, String::new()),
            (Verdict::Deny(reason), _) | (_, Some(Asked::Refused(reason))) => {
                ("deny", gate, reason)
            }
            (Verdict::Ask(reason), Some(Asked::Waiting(ask))) => {
                let why = format!("a person was asked (ask {ask}) and has not answered: {reason}");
                ("deny", gate, why)
            }
            (Verdict::Ask(reason), _) => {
                let why =
                    format!("it asks for a person's word, and nobody is here to give it: {reason}");
                ("deny", gate, why)
            }
        }
    }
}

// What ends a task other than its answer.
impl Worker {
    /// The run of `session` was asked to stop: tell the other side to stop what it does
    /// for it, and forget what was not handed over yet.
    fn stopped(&mut self, session: &SessionId) {
        let of_session: Vec<String> = self
            .tasks
            .iter()
            .filter(|(_, task)| task.session == *session)
            .map(|(signal, _)| signal.clone())
            .collect();
        for signal in of_session {
            let working = self.tasks.get(&signal).and_then(|task| {
                matches!(task.stage, Stage::Working(_)).then(|| task.remote.clone())?
            });
            match (working, &self.link) {
                // It stays until the other side says it has stopped.
                (Some(remote), Some(link)) => {
                    link.sender
                        .notify("session/cancel", &json!({"sessionId": remote}));
                }
                _ => drop(self.tasks.remove(&signal)),
            }
        }
    }

    /// The other side is gone, for `why`: end the connection, and every task that was
    /// handed over or about to be.
    fn lose(&mut self, why: &str) {
        if let Some(link) = self.link.take() {
            link.end();
        }
        let handed: Vec<String> = self
            .tasks
            .iter()
            .filter(|(_, task)| task.stage != Stage::Handed)
            .map(|(signal, _)| signal.clone())
            .collect();
        let result = lost(&self.name, why);
        for signal in handed {
            self.end(&signal, "lost", &result);
        }
    }

    /// Whether anything is waited for that may be overdue.
    fn timing(&self) -> bool {
        self.link.as_ref().is_some_and(|link| !link.ready)
            || self
                .tasks
                .values()
                .any(|task| matches!(task.stage, Stage::Starting(_)))
    }

    /// Give up on what is overdue: a side that has not said what it speaks, and a session
    /// it has not started.
    fn overdue(&mut self) {
        let timeout = self.connect.timeout;
        let silent = self
            .link
            .as_ref()
            .is_some_and(|link| !link.ready && link.since.elapsed() > timeout);
        if silent {
            let why = format!(
                "it did not say what it speaks within {}s",
                timeout.as_secs()
            );
            return self.lose(&why);
        }
        let late: Vec<String> = self
            .tasks
            .iter()
            .filter(|(_, task)| {
                matches!(task.stage, Stage::Starting(_)) && task.since.elapsed() > timeout
            })
            .map(|(signal, _)| signal.clone())
            .collect();
        let why = format!("it did not start a session within {}s", timeout.as_secs());
        for signal in late {
            self.fail(&signal, &why);
        }
    }

    /// Answer the waits the log holds for this plugin that no task here is behind: they
    /// are an earlier process's, and the other side went with it. Returns how many.
    fn answer_lost(&self) -> usize {
        let own = format!("{}/", self.plugin);
        let left: Vec<_> = self
            .outside
            .waits()
            .into_iter()
            .filter(|wait| wait.signal.starts_with(&own) && !self.tasks.contains_key(&wait.signal))
            .collect();
        let result = lost(&self.name, "the process that handed it the task ended");
        for wait in &left {
            let ended = json!({"harness": self.name, "call": wait.call, "stop": "lost"});
            drop(self.emitter.emit_for(&wait.session, END, ended.to_string()));
            drop(
                self.outside
                    .signal_failed(&self.plugin, &wait.session, &wait.signal, &result),
            );
        }
        left.len()
    }
}
