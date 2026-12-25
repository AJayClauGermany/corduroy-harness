//! The conversation as a projection of the event stream.
//!
//! The loop never changes a conversation in place. Each step returns [`Effect`]s, and the
//! [`Journal`] turns them into events: the conversation a model sees is whatever the
//! `message` events add up to. A run can therefore be resumed, read back or inspected from
//! the log alone, and every plugin sees the same history the model does.
//!
//! One stream holds many sessions. Each begins with a `session/start` event, and every event
//! below names the session it belongs to, so a session is rebuilt from its own events alone.
//!
//! | Topic | Source | Payload |
//! | --- | --- | --- |
//! | `session/start` | `harness` | `{"parent", "task"}`, each only if there is one |
//! | `message` | `user`, `agent` or `environment` | the message, in the shape [`crate::message`] reads and writes |
//! | `tool/call` | `agent` | `{"id", "tool", "input"}`, caused by its `message` |
//! | `gate/decision` | `harness` | `{"point", "id", "tool", "verdict", "reason", "gate", "caller"}`, caused by its `tool/call`: what the gates said |
//! | `gate/answer` | `user` | `{"id", "tool", "allow", "reason"}`, caused by its `tool/call`: a person's answer to a gate that asked |
//! | `tool/start` | `harness` | `{"id", "tool"}`, caused by its `tool/call`: the tool is about to run |
//! | `tool/result` | `environment` | `{"id", "tool", "ok", "output", "bytes", "tokens"}`, and `"content"` when the result is not one block of text, caused by its `tool/call`; with `"signal"` where the call waited and this is what the signal of that name brought; `bytes` and `tokens` are the size of its text, and where the call had a bound `"budget"` is the tokens the model is shown at most and `"cut": true` says the result is longer; a failed call has `"error"` (why it failed: `unknown-tool`, `invalid-input`, `failed`, `denied`, `refused`, `not-run`, `interrupted`, `timed-out` or `lost`) and `"returned"` (`{"code", "success"}`) where the tool said what its work came to |
//! | `model/request` | `harness` | `{"provider", "model", "messages", "tools", "estimated_tokens"}`: the model is about to be asked, with that many messages and tools, reckoned to take that many tokens; with `"system_hash"` and `"tools_hash"` naming what it carried (see `model/shown`), and `"max_tokens"`, `"temperature"`, `"thinking"` and `"timeout_ms"` where the provider says what it adds; what follows it in the session (the model's `message`, or a `run/end`) says when the answer came |
//! | `model/shown` | `harness` | `{"hash", "kind"}` with `"text"` (`kind` `system`) or `"tools"` (`kind` `tools`): a system prompt or a set of tool declarations a model was shown, recorded once for a log under the hash the requests that carried it name; of no session |
//! | `model/retry` | `harness` | `{"provider", "model", "attempt", "kind", "reason", "delay_ms", "by"}`: an attempt at the request failed for `reason` (of `kind`, as a failed `run/end` names them) and it is made again after `delay_ms`; `attempt` counts the retries from 1, and `by` says who retries (`provider`, or `client` for the HTTP client beneath it) |
//! | `model/progress` | `harness` | `{"provider", "model", "tokens", "elapsed_ms"}` with `"text"`, `"thinking"` and `"calls"` (each `{"id", "tool", "input"}`) where there is some: a checkpoint of an answer the model is still writing, holding what it wrote since the checkpoint before; `tokens` is what the attempt has written so far, with `"estimated": true` where that is reckoned from the length of the text; not part of the conversation |
//! | `tool/progress` | `harness` | `{"id", "text"}`: a checkpoint of what a running tool call reported of how far it has got, since the checkpoint before; a prototype (X33), written only where the host turned it on; not part of the conversation |
//! | `model/partial` | `harness` | the same fields, holding the whole of what the model had written when its request ended without an answer, and `"why"`: `stopped`, `time-limit` or `failed` (with the `"kind"` a failed `run/end` names); not part of the conversation, and nothing in it is run |
//! | `model/aside` | `agent` | the message, in the shape [`crate::message`] reads and writes, with `"why"`: an answer a loop looked at and did not keep; a prototype (G28; X34); not part of the conversation, and a tool call in it is never run |
//! | `usage` | `agent` | `{"model", "input_tokens", "output_tokens", "cache_read_tokens", "cache_write_tokens", "reasoning_tokens", "stop"}`, each count only if the provider gave it; the cache counts are part of `input_tokens` and the reasoning count of `output_tokens`; `stop` is why the model stopped (`finished`, `limit`, `tool_calls` or `refused`), if the provider said |
//! | `run/end` | `harness` | `{"status"}`: `finished`, `cut-off` (the answer stopped at the most the model may write), `turn-limit`, `time-limit`, `output-limit`, `failed` (with `"reason"`, and `"kind"` where the model gave no answer: `context-overflow`, `rate-limit`, `auth`, `timeout`, `unreachable` or `other`), `stopped` or `yielded` |
//! | `run/restart` | `harness` | `{"attempt"}`: an unfinished run was picked up again |
//! | `run/stop` | `user` | `{}`: a person asked the run to stop |
//! | `tool/wait` | `harness` | `{"id", "tool", "signal"}`, caused by its `tool/call`: the call's result comes with the signal; `"budget"` and `"keep"` where the call had a bound, which what the signal brings is held to |
//! | `signal` | `environment` | `{"name", "brought", "payload"}`: what a waiting call was waiting for, and whether it came (`ok`), came and failed (`failed`) or will not come (`lost`, which only the harness says), with `"returned"` where whoever brought it said what the work came to; the `tool/result` of each call that waited follows it in the same commit |
//! | `compaction` | `harness` | `{"summary", "keep_from", "by"}`: the messages before the `message` event `keep_from` are summarised |
//!
//! Two belong to no session: each process that opens the log records what it runs as, and a
//! session removed from the log leaves a marker.
//!
//! | Topic | Source | Payload |
//! | --- | --- | --- |
//! | `process/start` | `harness` | `{"program", "version", "world", "platform", "pid"}`, `world` only if the process hosts add-ons and `pid` only if the host says: see [`ProcessInfo`] |
//! | `session/removed` | `user` | `{"session"}`: a person removed that session's events from the log, with the sessions it started: see [`removal`] |
//!
//! While a program runs the log only grows. Between runs a store may remove whole sessions,
//! as maintenance a person asks for, and nothing smaller. Ids are never used again, so a
//! reader meets gaps in them, a `cause` naming an event no longer there, and a session whose
//! parent is gone (when its files were edited by hand); none of these is an error.
//!
//! A tool call leaves a trail of its own, one commit at a time: `tool/call` with the model's
//! message, `tool/start` just before the tool runs, `tool/result` as soon as it returns, and
//! only then the `message` that carries the results of every call of that step to the
//! model. After a crash the log therefore says of each call whether it never started, was
//! running, or finished with a result that only needs handing over.
//!
//! `output` is the result's text. A result that is anything but one block of text (an image,
//! several blocks, none) also has its blocks as `content`, so that a run picked up after a
//! crash hands the model exactly what the tool returned.
//!
//! Where a gate guards tool calls, its decision on each call is stored before the tool can
//! start. A call a gate asked about waits for a `gate/answer`.
//!
//! A run is *unfinished* from its first `message` until its `run/end`, which says how it
//! ended. A session whose events stop short of that was interrupted, and
//! [`Harness::continue_run`] picks it up, unless it is *waiting*: a gate asked about one of
//! its calls and nobody has answered yet. [`Harness::answer`] gives the answer and takes the
//! run on.
//!
//! A tool call may *wait*: whatever served it said, through
//! [`corduroy_core::call::wait_for`], that its result will come with a signal. The call
//! gets a placeholder result and a `tool/wait`, and the run stops before the model is asked
//! again; when a `signal` of that name is stored, its payload takes the placeholder's place
//! and the run can go on. The call's `tool/result` is stored with the signal, so every
//! call has one; a log from before that has the `signal` alone, and reads the same. A child session's end is such a signal (`session/<id>/end`), so a
//! parent run waits for a child in the log, as it waits for a person's answer.
//!
//! A `compaction` stands a summary in for the messages before `keep_from`. They stay in the
//! conversation, and in the log, but are hidden from the model: it sees the summary, a short
//! acknowledgement, and the messages from `keep_from` on. Which messages to summarise, and
//! how, is the business of the plugin that provides the [`COMPACTION`] service; see
//! [`Run::cut`](crate::Run::cut).
//!
//! [`Harness::continue_run`]: crate::Harness::continue_run
//! [`Harness::answer`]: crate::Harness::answer

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::collections::btree_map::Entry;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec::Vec;

use core::sync::atomic::{AtomicU32, Ordering};

use anyhow::{Context as _, Result};
use corduroy_core::call::Serve;
use corduroy_core::sync::Lock;
use corduroy_core::{
    BYTES_PER_TOKEN, Decision, Draft, Event, EventId, EventStream, Keep, LogError, Message, Part,
    Query, ResultBudget, Role, SessionId, Source, StopReason, TOOL_CALL, ToolCall, ToolOutput,
    ToolResult, Usage, Verdict,
};
use corduroy_core::{Content, Failure, Returned};
use corduroy_core::{ModelReply, ModelRequest};
use serde_json::{Value, json};

use crate::bound::{fit, text_bytes};
use crate::harness::HarnessError;
use crate::message::{decode, decode_content, encode, encode_content};
use crate::provider::{Asking, ProviderError, ProviderErrorKind, Retry};
use crate::service_loop;
use crate::setup::Setup;
use crate::shape::Shaped;

/// Topic of the events that make up the conversation.
pub const MESSAGE: &str = "message";

/// Topic of the event that keeps a message said to a session whose run is under way, until
/// the run that message begins. A prototype: see [`Journal::queue`].
pub const MESSAGE_WAITING: &str = "message/waiting";

/// Topic of the event that records a message delivered again, and not recorded twice.
///
/// Such a message was given with a message id the session already holds, under the same
/// `via`. Its payload names the id, `via` (where it was given through a plugin) and `recorded`, the
/// event the message was recorded as the first time, which is also its cause. Nothing acts
/// on it by default; it is there so that something can tell the person later.
pub const MESSAGE_REPEATED: &str = "message/repeated";

/// Topic of the event that ends a run.
pub const RUN_END: &str = "run/end";

/// What [`RUN_END`] was called in a log written before schema version 4. Such a log is still
/// read, so the name still ends a run. It is never written.
pub const TURN_END: &str = "turn/end";

/// Whether an event of `topic` ends a run: [`RUN_END`], or the name an older log has for it.
#[must_use]
pub fn ends_run(topic: &str) -> bool {
    topic == RUN_END || topic == TURN_END
}

/// Topic of the event that reports what a model request cost.
const USAGE: &str = "usage";

/// Topic of the event that records what a model a plugin asked answered, and what it cost.
const LLM_RESPONSE: &str = "llm/response";

/// Topic of the event that records a request going out to the model.
pub const MODEL_REQUEST: &str = "model/request";

/// Topic of the event that holds, once for a log, something a model was shown: a system
/// prompt or a set of tool declarations, under the hash the requests that carried it name.
pub const MODEL_SHOWN: &str = "model/shown";

/// Topic of the event that records a model request being made again after a failed attempt.
pub const MODEL_RETRY: &str = "model/retry";

/// Topic of the event that checkpoints what a model has written while it is still writing.
pub const MODEL_PROGRESS: &str = "model/progress";

/// Topic of the event that checkpoints what a running tool call reported of how far it has
/// got. A prototype (E14; X33): see [`crate::tool_progress`].
pub const TOOL_PROGRESS: &str = "tool/progress";

/// Topic of the event that keeps what a model had written when its request ended without
/// an answer.
pub const MODEL_PARTIAL: &str = "model/partial";

/// Topic of the event that keeps an answer a loop looked at and did not keep. A prototype
/// (G28; X34): see [`Effect::aside`].
pub const MODEL_ASIDE: &str = "model/aside";

/// Topic of the event that records an unfinished run being picked up again.
const RESTART: &str = "run/restart";

/// Topic of the event that records a person asking a run to stop.
pub const STOP: &str = "run/stop";

/// Topic of the event that records what the gates decided about a tool call.
const GATE_DECISION: &str = "gate/decision";

/// Topic of the event that records a person's answer to a gate that asked.
const GATE_ANSWER: &str = "gate/answer";

/// Topic of the event that begins a session.
pub const SESSION_START: &str = "session/start";

/// Topic of the event that records that a tool call waits for a signal.
const TOOL_WAIT: &str = "tool/wait";

/// Topic of the event that brings what waiting calls wait for.
pub const SIGNAL: &str = "signal";

/// What a signal brings the tool calls that wait for it, beside its text: whether what
/// they waited for came, came and failed, or will not come.
///
/// Whoever raises a signal says [`Ok`](Self::Ok) or [`Failed`](Self::Failed). Only the
/// harness says [`Lost`](Self::Lost), when it gives a wait up: the run was stopped while the
/// call waited, or what it waited for is gone. A failed or lost signal reaches the model as
/// an error tool result, like any tool that failed, and the log records the same: the
/// `signal` event says `"brought"`, and the call's `tool/result` has `"ok": false`. A
/// `signal` event without `"brought"`, written before there was one, brought `ok`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Brought {
    /// What the call waited for came: the text is its result.
    #[default]
    Ok,
    /// What the call waited for came and failed: the text says why.
    Failed,
    /// The harness gave the wait up, and nothing will answer it: the text says why.
    Lost,
}

impl Brought {
    /// How the `signal` event writes it: `ok`, `failed` or `lost`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Failed => "failed",
            Self::Lost => "lost",
        }
    }

    /// What a `signal` event's `"brought"` says, where it says one of the three; a
    /// missing or unknown value is `ok`, as in a log written before there was one.
    #[must_use]
    pub fn read(written: Option<&str>) -> Self {
        match written {
            Some("failed") => Self::Failed,
            Some("lost") => Self::Lost,
            _ => Self::Ok,
        }
    }

    /// Whether the call that waited succeeded: its result is not an error.
    #[must_use]
    pub const fn is_ok(self) -> bool {
        matches!(self, Self::Ok)
    }

    /// Why the call that waited failed, if it did: `failed` or `lost`.
    #[must_use]
    pub const fn failure(self) -> Option<Failure> {
        match self {
            Self::Ok => None,
            Self::Failed => Some(Failure::Failed),
            Self::Lost => Some(Failure::Lost),
        }
    }
}

/// The signal a child session's end raises, with its outcome as the payload.
#[must_use]
pub fn end_of(session: &SessionId) -> String {
    format!("session/{session}/end")
}

/// The session whose end `signal` is, if it is one.
#[must_use]
pub fn ended(signal: &str) -> Option<SessionId> {
    signal
        .strip_prefix("session/")
        .and_then(|rest| rest.strip_suffix("/end"))
        .map(SessionId::new)
}

/// How many events one read of the log asks for.
const PAGE: usize = 1000;

/// Every event `query` and `keep` select, read a page at a time, so that a store that keeps
/// part of the log out of memory is asked for it.
fn read_all(
    events: &EventStream,
    mut query: Query,
    keep: impl Fn(&Event) -> bool,
) -> Result<Vec<Event>, LogError> {
    let mut all = Vec::new();
    loop {
        let page = events.read_where(&query, &keep)?;
        let full = page.len() >= query.limit;
        let Some(last) = page.last().map(|event| event.id) else {
            return Ok(all);
        };
        all.extend(page);
        if !full {
            return Ok(all);
        }
        query = query.after(last);
    }
}

/// Topic of the event that stands a summary in for the messages before a point.
pub const COMPACTION: &str = "compaction";

/// How many sessions a branch may lead back through: a branch of a branch, and so on.
const MAX_BRANCHES: usize = 16;

/// Where the session whose events are `own` branched from another, if it did: the session
/// and the event of it that the branch begins after, as its `session/start` says (`parent`
/// and `from`).
///
/// A prototype (C14 in `docs/open-questions.md`; see `docs/prototypes.md`).
fn branch_of(own: &[Event]) -> Option<(SessionId, EventId)> {
    let start = own
        .iter()
        .find(|event| event.topic == SESSION_START && event.source == Source::Harness)?;
    let payload: Value = serde_json::from_str(&start.payload).ok()?;
    let parent = payload.get("parent")?.as_str()?;
    let from = payload.get("from")?.as_u64()?;
    Some((SessionId::new(parent), EventId::new(from)))
}

/// Bring `state` to what `session` holds in `events`, up to and including the event `upto`
/// if one is given. A session that branched from another begins as that one stood at the
/// event it branched after, with nothing under way.
fn project_session(
    events: &EventStream,
    session: &SessionId,
    upto: Option<EventId>,
    state: &mut State,
    depth: usize,
) -> Result<()> {
    let within = |event: &Event| upto.is_none_or(|upto| event.id <= upto);
    let own = read_all(events, Query::first(PAGE).session(session.clone()), within)?;
    if let Some((from, at)) = branch_of(&own) {
        anyhow::ensure!(
            depth < MAX_BRANCHES,
            "session `{session}` is a branch more than {MAX_BRANCHES} sessions deep"
        );
        project_session(events, &from, Some(at), state, depth.saturating_add(1))?;
        state.begin_branch();
    }
    for event in &own {
        state.project(event)?;
    }
    Ok(())
}

/// What the model is told about a summary that replaced the start of the conversation.
const SUMMARY_INTRO: &str = "The start of this conversation was condensed to save space. This \
                             summary takes its place:";

/// The model's side of the summary, so the conversation still alternates.
const SUMMARY_ACK: &str = "Understood. I will continue from that summary.";

/// What the model is told before the first thing a person says after they stopped a run. The
/// log says that it was stopped, and the conversation alone does not: a model that reads the
/// new message as more of the old request goes on with what it was stopped from doing.
const AFTER_STOP: &str = "[I stopped you there. Do not go on with what I asked before unless I \
                          say so now.]";

/// What the model is told before a message said while it was at work
/// ([`Queueing::NextRequest`](crate::Queueing::NextRequest)).
const MEANWHILE: &str = "[Said by the person while you were working. Do as it says, and answer \
                         it: in your next reply, or at the latest with your final answer.]";

/// Topic of the marker a session leaves when it is removed from the log.
pub const SESSION_REMOVED: &str = "session/removed";

/// What removing a session from the log takes. See [`removal`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Removal {
    /// The sessions whose events go: the one asked for and every session started from it,
    /// directly or through others.
    pub sessions: BTreeSet<SessionId>,
    /// The markers recording it, one for each session, to be stored as one commit after
    /// what is kept.
    pub markers: Vec<Draft>,
}

/// What removing `session` from the log behind `events` takes.
///
/// A store that removes sessions asks this of the events it holds, so that which sessions go
/// and what the record says of it are the same whatever the store.
///
/// # Errors
///
/// Returns [`HarnessError::UnknownSession`] if the log holds no such session, or
/// [`HarnessError::Log`] if it could not be read.
pub fn removal(events: &EventStream, session: &SessionId) -> Result<Removal, HarnessError> {
    let sessions = SessionInfo::read(events)?;
    if !sessions.iter().any(|info| info.id == *session) {
        return Err(HarnessError::UnknownSession(session.clone()));
    }
    let mut removed = BTreeSet::from([session.clone()]);
    // Started in order, so a session's parent is always met before it.
    for info in &sessions {
        if info
            .parent
            .as_ref()
            .is_some_and(|parent| removed.contains(parent))
        {
            removed.insert(info.id.clone());
        }
    }
    let markers = removed
        .iter()
        .map(|id| {
            Draft::new(Source::User, SESSION_REMOVED)
                .payload(json!({"session": id.as_str()}).to_string())
        })
        .collect();
    Ok(Removal {
        sessions: removed,
        markers,
    })
}

/// Topic of the event a process records when it opens the log: what it runs as.
pub const PROCESS_START: &str = "process/start";

/// What a process that opens a log runs as, recorded once by each as `process/start`.
///
/// Whoever reads the log, or resumes a run from it, can then tell whether it was written by
/// the same build on the same platform: resuming is expected to work there, and is best
/// effort anywhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ProcessInfo {
    /// The program's name, such as `corduroy`.
    pub program: String,
    /// The program's version.
    pub version: String,
    /// The add-on world it hosts add-ons against, such as `corduroy:add-on@0.1.0`; none for
    /// a process without add-ons.
    pub world: Option<String>,
    /// What it runs on, as `<architecture>-<operating system>`, such as `x86_64-linux`.
    pub platform: String,
    /// Its id, as the operating system names it, where the host says: what a signal that
    /// stops a run it is working on is sent to. A prototype (H17 in
    /// `docs/open-questions.md`).
    pub pid: Option<u32>,
}

impl ProcessInfo {
    /// The program `program` at `version`, on `platform`, with no add-ons.
    #[must_use]
    pub fn new(
        program: impl Into<String>,
        version: impl Into<String>,
        platform: impl Into<String>,
    ) -> Self {
        Self {
            program: program.into(),
            version: version.into(),
            world: None,
            platform: platform.into(),
            pid: None,
        }
    }

    /// Record that the process is `pid` to its operating system.
    #[must_use]
    pub const fn pid(mut self, pid: u32) -> Self {
        self.pid = Some(pid);
        self
    }

    /// Record that the process hosts add-ons built against the add-on world `world`.
    #[must_use]
    pub fn world(mut self, world: impl Into<String>) -> Self {
        self.world = Some(world.into());
        self
    }

    /// The `process/start` event recording this.
    #[must_use]
    pub fn start(&self) -> Draft {
        let mut payload = json!({
            "program": self.program,
            "version": self.version,
            "platform": self.platform,
        });
        if let (Some(world), Some(fields)) = (&self.world, payload.as_object_mut()) {
            fields.insert("world".to_owned(), json!(world));
        }
        if let (Some(pid), Some(fields)) = (self.pid, payload.as_object_mut()) {
            fields.insert("pid".to_owned(), json!(pid));
        }
        Draft::new(Source::Harness, PROCESS_START).payload(payload.to_string())
    }
}

/// Name of the session a harness starts with, and the one [`Harness::run`] uses.
///
/// [`Harness::run`]: crate::Harness::run
pub const MAIN: &str = "main";

/// A session and where it came from, as its `session/start` event recorded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    /// The session.
    pub id: SessionId,
    /// The session that started it, if one did.
    pub parent: Option<SessionId>,
    /// What it was started to do, for a session started by another for a task.
    pub task: Option<String>,
    /// What it was started with, which holds for its life.
    pub setup: Setup,
}

impl SessionInfo {
    /// The event that begins this session.
    pub(crate) fn start(&self) -> Draft {
        self.start_saying(None)
    }

    /// As [`start`](Self::start), with one field more.
    fn start_saying(&self, more: Option<(&str, Value)>) -> Draft {
        let mut payload = serde_json::Map::new();
        if let Some(parent) = &self.parent {
            payload.insert("parent".to_owned(), json!(parent.as_str()));
        }
        if let Some(task) = &self.task {
            payload.insert("task".to_owned(), json!(task));
        }
        if !self.setup.is_empty() {
            payload.insert("with".to_owned(), self.setup.to_value());
        }
        payload.extend(more.map(|(name, value)| (name.to_owned(), value)));
        let payload = Value::Object(payload);
        Draft::new(Source::Harness, SESSION_START)
            .session(self.id.clone())
            .payload(payload.to_string())
    }

    /// Every session the log behind `events` holds, in the order they were started.
    ///
    /// # Errors
    ///
    /// Returns a [`LogError`] if the log could not be read, or says that a session was
    /// started with something this version cannot read: it would run held to less than it was.
    pub fn read(events: &EventStream) -> Result<Vec<Self>, LogError> {
        // Only the harness starts sessions; a plugin's `session/start` is not one.
        let starts = read_all(events, Query::first(PAGE).topics(SESSION_START), |event| {
            event.source == Source::Harness
        })?;
        starts
            .into_iter()
            .filter_map(|event| {
                let payload: Value = serde_json::from_str(&event.payload).ok()?;
                let parent = payload.get("parent").and_then(Value::as_str);
                let task = payload.get("task").and_then(Value::as_str);
                let id = event.session?;
                let setup = match payload.get("with").map(Setup::read) {
                    Some(Ok(setup)) => setup,
                    Some(Err(why)) => {
                        return Some(Err(LogError::new(format!(
                            "session `{id}` was started with something this version cannot \
                             read (event {}): {why}",
                            event.id
                        ))));
                    }
                    None => Setup::new(),
                };
                Some(Ok(Self {
                    id,
                    parent: parent.map(SessionId::new),
                    task: task.map(str::to_owned),
                    setup,
                }))
            })
            .collect()
    }
}

/// A session the table knows of. Its journal is built from the stream when first needed.
struct Known {
    info: SessionInfo,
    journal: Option<Arc<Journal>>,
}

/// The sessions of one event stream and the journal of each.
///
/// The table is a projection of the stream's `session/start` events, kept so that a step
/// of the loop can find the journal of the session it is working in.
pub struct Sessions {
    events: Arc<EventStream>,
    known: Lock<BTreeMap<SessionId, Known>>,
    shown: Shown,
}

impl core::fmt::Debug for Sessions {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("Sessions").field(&self.list()).finish()
    }
}

/// What models have been shown, so far as the log holds it: the hash of each system prompt
/// and each set of tool declarations a `model/shown` event records.
///
/// A request names what it carried by hash, and the text is recorded the first time a hash
/// is used in a log, whichever session used it. The hashes already recorded are read from
/// the stream the first time one is needed, so a log that is picked up again does not
/// record them twice.
pub(crate) struct Shown {
    recorded: Lock<Option<BTreeSet<String>>>,
}

impl Shown {
    const fn new() -> Self {
        Self {
            recorded: Lock::new(None),
        }
    }

    /// The hash of `text`, something of `kind` a model is about to be shown, and the event
    /// that records it as `shown` (the payload's other fields), if the log `events` holds
    /// does not have it yet. It is taken as recorded from now on.
    fn name(
        &self,
        events: &EventStream,
        kind: &str,
        text: &str,
        shown: Value,
    ) -> (String, Option<Draft>) {
        let hashed = hash(text);
        let fresh = self.recorded.with(|recorded| {
            recorded
                .get_or_insert_with(|| recorded_in(events))
                .insert(hashed.clone())
        });
        let draft = fresh.then(|| {
            let mut payload = json!({"hash": hashed, "kind": kind});
            if let (Some(fields), Value::Object(shown)) = (payload.as_object_mut(), shown) {
                fields.extend(shown);
            }
            Draft::new(Source::Harness, MODEL_SHOWN).payload(payload.to_string())
        });
        (hashed, draft)
    }
}

/// The hashes the `model/shown` events of `events` record.
///
/// From the store too, where the stream holds only part of the log. A log that cannot be
/// read counts as recording none: each text is then recorded again, which loses nothing.
fn recorded_in(events: &EventStream) -> BTreeSet<String> {
    events
        .read(&Query::all().topics(MODEL_SHOWN))
        .unwrap_or_default()
        .iter()
        .filter_map(|event| {
            let payload: Value = serde_json::from_str(&event.payload).ok()?;
            Some(payload.get("hash")?.as_str()?.to_owned())
        })
        .collect()
}

/// A name for `text` that the same text always gets: its 64-bit FNV-1a hash, as sixteen
/// hexadecimal digits. It tells one prompt from another in a log. It is no protection:
/// two texts with one hash can be made on purpose.
fn hash(text: &str) -> String {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let hashed = text.bytes().fold(OFFSET, |hashed, byte| {
        (hashed ^ u64::from(byte)).wrapping_mul(PRIME)
    });
    format!("{hashed:016x}")
}

/// What `asking` says a provider adds to a request, as the fields of `model/request` that
/// record it: each only where the provider said.
fn asked(asking: &Asking) -> serde_json::Map<String, Value> {
    let mut fields = serde_json::Map::new();
    if let Some(tokens) = asking.max_tokens {
        fields.insert("max_tokens".to_owned(), json!(tokens));
    }
    // As it was written, not as the nearest binary fraction reads.
    if let Some(temperature) = asking
        .temperature
        .and_then(|temperature| temperature.to_string().parse::<f64>().ok())
    {
        fields.insert("temperature".to_owned(), json!(temperature));
    }
    if let Some(thinking) = &asking.thinking {
        fields.insert("thinking".to_owned(), json!(thinking));
    }
    if let Some(timeout) = asking.timeout {
        let millis = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX);
        fields.insert("timeout_ms".to_owned(), json!(millis));
    }
    fields
}

/// The tool declarations a request carries, as the log keeps them: each tool's name, what
/// it says of itself, and the schema of its input (as JSON where it is JSON).
fn declarations(request: &ModelRequest) -> Value {
    request
        .tools
        .iter()
        .map(|tool| {
            let schema = serde_json::from_str::<Value>(&tool.input_schema)
                .unwrap_or_else(|_| json!(tool.input_schema));
            json!({
                "name": tool.name,
                "description": tool.description,
                "input_schema": schema,
            })
        })
        .collect()
}

/// Whether `id` is lowercase letters, digits and `-`, in segments joined by `/`.
fn is_grammatical(id: &str) -> bool {
    id.split('/').all(|segment| {
        !segment.is_empty()
            && segment
                .bytes()
                .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
    })
}

/// Hold the id of a session about to be started to the grammar.
///
/// It is held to here, where a session is named, and not where a log is read: a session from
/// before the grammar keeps its id and goes on. What is started under one (`<its id>/1`) is
/// held to the grammar for the part that is new, so that it can still start children.
fn named(id: &SessionId, known: &BTreeMap<SessionId, Known>) -> Result<(), HarnessError> {
    let text = id.as_str();
    let under_a_known_one = || {
        text.match_indices('/').any(|(at, _)| {
            text.split_at_checked(at).is_some_and(|(starter, rest)| {
                known.contains_key(&SessionId::new(starter))
                    && rest.strip_prefix('/').is_some_and(is_grammatical)
            })
        })
    };
    if is_grammatical(text) || under_a_known_one() {
        Ok(())
    } else {
        Err(HarnessError::SessionName(id.clone()))
    }
}

impl Sessions {
    /// What models have been shown, as this log records it.
    pub(crate) const fn shown(&self) -> &Shown {
        &self.shown
    }

    /// The sessions `events` holds, with the session [`MAIN`] started if it is not among
    /// them.
    ///
    /// # Errors
    ///
    /// Returns a [`LogError`] if the start of the main session cannot be stored.
    pub fn load(events: Arc<EventStream>) -> Result<Self, LogError> {
        let unloaded = |info| Known {
            info,
            journal: None,
        };
        let mut known: BTreeMap<SessionId, Known> = SessionInfo::read(&events)?
            .into_iter()
            .map(|info| (info.id.clone(), unloaded(info)))
            .collect();
        if let Entry::Vacant(vacant) = known.entry(SessionId::new(MAIN)) {
            let info = SessionInfo {
                id: vacant.key().clone(),
                parent: None,
                task: None,
                setup: Setup::new(),
            };
            events.emit(info.start())?;
            vacant.insert(unloaded(info));
        }
        for known in known.values() {
            events.hold(&known.info.id, &known.info.setup.grants);
        }
        Ok(Self {
            events,
            known: Lock::new(known),
            shown: Shown::new(),
        })
    }

    /// Start a session called `id`, recording `parent` as the session it came from.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::DuplicateSession`] if `id` is taken,
    /// [`HarnessError::SessionName`] if it is not one a session may have,
    /// [`HarnessError::UnknownSession`] if `parent` does not exist, or [`HarnessError::Log`]
    /// if the start could not be stored.
    pub fn start(
        &self,
        id: SessionId,
        parent: Option<&SessionId>,
    ) -> Result<SessionId, HarnessError> {
        self.start_with(id, parent, None, Setup::new())
    }

    /// Start a session as [`start`](Self::start) does, recording what it is for and what it
    /// is started with, narrowed to what `parent` is held to.
    ///
    /// # Errors
    ///
    /// As [`start`](Self::start).
    pub(crate) fn start_with(
        &self,
        id: SessionId,
        parent: Option<&SessionId>,
        task: Option<String>,
        setup: Setup,
    ) -> Result<SessionId, HarnessError> {
        let setup = match parent {
            Some(parent) => setup.within(&self.setup(parent).grants),
            None => setup,
        };
        let info = SessionInfo {
            id,
            parent: parent.cloned(),
            task,
            setup,
        };
        self.begin(info, None)
    }

    /// What `session` was started with: nothing, for one that does not exist.
    pub(crate) fn setup(&self, session: &SessionId) -> Setup {
        self.known.with(|known| {
            known
                .get(session)
                .map(|known| known.info.setup.clone())
                .unwrap_or_default()
        })
    }

    /// Store that the session of `info` begins, with one field `more` in its event, and
    /// know it from here on.
    fn begin(
        &self,
        info: SessionInfo,
        more: Option<(&str, Value)>,
    ) -> Result<SessionId, HarnessError> {
        self.known.with(|known| {
            if known.contains_key(&info.id) {
                return Err(HarnessError::DuplicateSession(info.id));
            }
            named(&info.id, known)?;
            if let Some(parent) = info.parent.as_ref().filter(|id| !known.contains_key(id)) {
                return Err(HarnessError::UnknownSession(parent.clone()));
            }
            // Stored while the table is locked, so two callers cannot both start the same id.
            // A listener for `session/start` must therefore not come back to this table.
            // Held before it is heard of, so that whoever hears of it is.
            self.events.hold(&info.id, &info.setup.grants);
            self.events.emit(info.start_saying(more))?;
            let id = info.id.clone();
            known.insert(
                id.clone(),
                Known {
                    info,
                    journal: None,
                },
            );
            Ok(id)
        })
    }

    /// Start a session called `id` for a person at a front end: it has no parent, and its
    /// `session/start` names the plugin `via` it was started through. A prototype: see
    /// [`Outside::start`](crate::Outside::start).
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::DuplicateSession`] if `id` is taken,
    /// [`HarnessError::SessionName`] if it is not one a session may have, or
    /// [`HarnessError::Log`] if the start could not be stored.
    pub(crate) fn start_outside(
        &self,
        id: SessionId,
        via: &str,
    ) -> Result<SessionId, HarnessError> {
        let info = SessionInfo {
            id,
            parent: None,
            task: None,
            setup: Setup::new(),
        };
        self.begin(info, Some(("via", json!(via))))
    }

    /// Start a session called `id` as a branch of `from`: it begins with the conversation
    /// `from` held once its event `at` was stored, and goes its own way from there. `from`
    /// is recorded as its parent, and is not changed.
    ///
    /// A prototype (C14 in `docs/open-questions.md`; see `docs/prototypes.md`). A branch
    /// begins only where the conversation is whole: after the model's answer, with no tool
    /// call unanswered, or before anything was said.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::DuplicateSession`] if `id` is taken,
    /// [`HarnessError::SessionName`] if it is not one a session may have,
    /// [`HarnessError::UnknownSession`] if `from` does not exist, [`HarnessError::Run`] if
    /// `at` is no event of `from` or the conversation is not whole there, or
    /// [`HarnessError::Log`] if the start could not be stored.
    pub fn branch(
        &self,
        id: SessionId,
        from: &SessionId,
        at: EventId,
    ) -> Result<SessionId, HarnessError> {
        // From the store too: the event may be older than what the stream holds.
        let before = EventId::new(at.get().saturating_sub(1));
        let of_session = self
            .events
            .read_where(&Query::first(1).after(before), |event| event.id == at)?
            .first()
            .is_some_and(|event| event.session.as_ref() == Some(from));
        if !of_session && self.known.with(|known| known.contains_key(from)) {
            return Err(HarnessError::Run(format!(
                "event {at} is not an event of session `{from}`"
            )));
        }
        let mut state = State::new();
        if of_session {
            project_session(&self.events, from, Some(at), &mut state, 0)
                .map_err(|error| HarnessError::Run(error.to_string()))?;
        }
        if let Some(open) = state.open_at_a_branch() {
            return Err(HarnessError::Run(format!(
                "session `{from}` cannot be branched after event {at}: {open}"
            )));
        }
        let info = SessionInfo {
            id,
            parent: Some(from.clone()),
            task: None,
            // The same conversation, so the same session in all it was started with.
            setup: self.setup(from),
        };
        self.begin(info, Some(("from", json!(at.get()))))
    }

    /// Every session, in order of id.
    #[must_use]
    pub fn list(&self) -> Vec<SessionInfo> {
        self.known
            .with(|known| known.values().map(|known| known.info.clone()).collect())
    }

    /// The journal of `session`, rebuilt from the stream the first time it is asked for.
    ///
    /// # Errors
    ///
    /// Returns [`HarnessError::UnknownSession`] if there is no such session, or
    /// [`HarnessError::Run`] if its events cannot be decoded.
    pub fn journal(&self, session: &SessionId) -> Result<Arc<Journal>, HarnessError> {
        self.known.with(|known| {
            let entry = known
                .get_mut(session)
                .ok_or_else(|| HarnessError::UnknownSession(session.clone()))?;
            if let Some(journal) = &entry.journal {
                return Ok(Arc::clone(journal));
            }
            let journal = Arc::new(Journal::new(session.clone(), Arc::clone(&self.events))?);
            entry.journal = Some(Arc::clone(&journal));
            Ok(journal)
        })
    }
}

/// One conversation, as a step of the loop sees it.
#[derive(Debug, Clone)]
pub struct Session {
    id: SessionId,
    /// Shared with the journal until it adds to the conversation, so that a look at the
    /// session, which a step takes several of, copies none of it.
    #[expect(
        clippy::rc_buffer,
        reason = "the journal adds to it in place while no session holds it; a slice would be copied at every message"
    )]
    messages: Arc<Vec<Message>>,
    /// The summary that stands in for the messages before index `.1`, for the model.
    summary: Option<(String, usize)>,
    /// Why the model stopped the last time it answered, if its provider said.
    stopped: Option<StopReason>,
    /// The output tokens of the current turn's model requests.
    written: u64,
    /// The index of the message the current turn began with, where the projection knows
    /// it: the last person's message that began a run.
    turn_from: Option<usize>,
    /// The answers set aside since the last message.
    asides: Vec<Aside>,
    /// What the model is told before a message, by the message's index: see [`State::notes`].
    notes: BTreeMap<usize, &'static str>,
}

impl Session {
    /// The session's id.
    #[must_use]
    pub const fn id(&self) -> &SessionId {
        &self.id
    }

    /// Every message, oldest first, as a person sees the conversation: what a summary
    /// stands in for included.
    #[must_use]
    pub fn conversation(&self) -> &[Message] {
        &self.messages
    }

    /// The conversation as the model is sent it: a summary in place of what it stands for,
    /// and messages of the same role one after another joined into one, so roles alternate.
    /// A message said while the model was at work, or first after a stop, begins with a line
    /// saying so, which [`conversation`](Self::conversation) does not hold: nobody said it.
    #[must_use]
    pub fn for_model(&self) -> Vec<Message> {
        let mut view: Vec<Message> = Vec::new();
        let from = self.summary.as_ref().map_or(0, |(summary, from)| {
            view.push(summary_message(summary));
            view.push(Message::assistant().text(SUMMARY_ACK));
            *from
        });
        let kept = self.messages.iter().enumerate().skip(from);
        for (index, message) in kept.filter(|(_, message)| !message.is_empty()) {
            let note = self.notes.get(&index);
            let parts = note
                .map(|note| Part::Text((*note).to_owned()))
                .into_iter()
                .chain(message.parts.iter().cloned());
            match view.last_mut() {
                Some(last) if last.role == message.role => last.parts.extend(parts),
                _ => {
                    let mut joined = message.clone();
                    joined.parts = parts.collect();
                    view.push(joined);
                }
            }
        }
        view
    }

    /// The messages of the current turn: from the last one a person wrote that began a
    /// run, on.
    ///
    /// A message said while the run was under way (one that waited and was steered in
    /// before the model's next request, or one a step records as the person's) is the same
    /// run going on, so it does not begin the turn again, and what the model has done in the
    /// run is still counted against its limits (decided 6 December 2026, G24 in
    /// `docs/open-questions.md`).
    #[must_use]
    pub fn turn(&self) -> &[Message] {
        let start = self.turn_from.unwrap_or_else(|| {
            self.messages
                .iter()
                .rposition(|message| message.role == Role::User && !message.is_tool_results())
                .unwrap_or(0)
        });
        self.messages.get(start..).unwrap_or_default()
    }

    /// The tool calls of the current turn that have no result yet, in the order the model
    /// asked for them.
    #[must_use]
    pub fn pending_calls(&self) -> Vec<ToolCall> {
        let turn = self.turn();
        let answered: Vec<&str> = turn
            .iter()
            .flat_map(Message::tool_results)
            .map(|result| result.id.as_str())
            .collect();
        let mut seen: Vec<&str> = Vec::new();
        turn.iter()
            .flat_map(Message::tool_calls)
            .filter(|call| !answered.contains(&call.id.as_str()))
            .filter(|call| {
                let first = !seen.contains(&call.id.as_str());
                seen.push(&call.id);
                first
            })
            .cloned()
            .collect()
    }

    /// How many times the model has answered in the current turn.
    #[must_use]
    pub fn model_turns(&self) -> usize {
        self.turn()
            .iter()
            .filter(|message| message.role == Role::Assistant)
            .count()
    }

    /// Why the model stopped the last time it answered, if its provider said: whether it
    /// finished, asked for tools, was cut off at the most it may write, or declined. A step
    /// of the loop can act on it, say by asking the model to go on after a cut-off answer.
    #[must_use]
    pub const fn stopped(&self) -> Option<StopReason> {
        self.stopped
    }

    /// The answers the model gave since the last message that were
    /// [set aside](Effect::aside), oldest first. A prototype (G28; X34): how a layer
    /// that asks again knows at the next step what was wrong, and how often it has asked.
    #[must_use]
    pub fn asides(&self) -> &[Aside] {
        &self.asides
    }

    /// How many tokens the model has written in the current turn, thinking included, as
    /// its provider counted them: what a run's
    /// [output limit](crate::Harness::with_output_limit) is held against.
    #[must_use]
    pub const fn turn_output_tokens(&self) -> u64 {
        self.written
    }

    /// The model's last answer, if the conversation ends with one that asks for nothing.
    #[must_use]
    pub fn answer(&self) -> Option<String> {
        let last = self.messages.last()?;
        (last.role == Role::Assistant && last.tool_calls().next().is_none())
            .then(|| last.text_content())
    }
}

/// The payload of a `model/aside` event: `message` as a `message` event holds it, and
/// who set it aside and why. A prototype (G28; X34).
fn aside_payload(message: &Message, aside: &Aside) -> Value {
    let mut payload = encode(message);
    if let Some(fields) = payload.as_object_mut() {
        fields.insert("by".to_owned(), json!(aside.by));
        fields.insert("why".to_owned(), json!(aside.why));
    }
    payload
}

/// The counts a `usage` event may give.
const COUNTS: [&str; 5] = [
    "input_tokens",
    "output_tokens",
    "cache_read_tokens",
    "cache_write_tokens",
    "reasoning_tokens",
];

/// What the model requests of a run used in all: how many answered, and each count added up
/// over the requests whose provider gave it.
///
/// A prototype of a total the harness keeps (G17 in `docs/open-questions.md`; see
/// `docs/prototypes.md`). It counts what was spent in the session, the requests plugins made
/// for it included, and not what a session it started spent.
#[derive(Debug, Clone, Copy)]
struct Used {
    requests: u64,
    counts: [Option<u64>; 5],
}

impl Used {
    /// Nothing used: no request has answered.
    const NONE: Self = Self {
        requests: 0,
        counts: [None; 5],
    };

    /// Add what the `usage` event with this payload says one request used.
    fn add(&mut self, usage: &Value) {
        self.requests = self.requests.saturating_add(1);
        for (sum, name) in self.counts.iter_mut().zip(COUNTS) {
            let given = usage
                .get(name)
                .or_else(|| usage.pointer(&format!("/usage/{name}")))
                .and_then(Value::as_u64);
            if let Some(given) = given {
                *sum = Some(sum.unwrap_or(0).saturating_add(given));
            }
        }
    }

    /// The total as `run/end` records it under `used`: `{"requests"}` and each count that
    /// some request gave. `None` if no request answered.
    fn total(&self) -> Option<Value> {
        if self.requests == 0 {
            return None;
        }
        let mut total = serde_json::Map::new();
        total.insert("requests".to_owned(), json!(self.requests));
        for (sum, name) in self.counts.iter().zip(COUNTS) {
            if let Some(sum) = sum {
                total.insert(name.to_owned(), json!(sum));
            }
        }
        Some(Value::Object(total))
    }
}

/// The message that stands in for what `summary` summarises.
fn summary_message(summary: &str) -> Message {
    Message::user().text(format!("{SUMMARY_INTRO}\n<summary>\n{summary}\n</summary>"))
}

/// Something a step of the loop wants recorded.
#[derive(Debug)]
#[non_exhaustive]
pub enum Effect {
    /// Append a message to the conversation.
    Message(Box<Message>),
    /// Note what a model request cost.
    Usage {
        /// The model asked.
        model: String,
        /// What it cost.
        usage: Usage,
        /// Why the model stopped, if its provider said.
        stop: Option<StopReason>,
    },
    /// Note what the gates decided about a tool call the model asked for.
    Gated {
        /// The tool call's id.
        call: String,
        /// The strictest verdict and the gate that gave it.
        decision: Decision,
    },
    /// Keep `message`, an answer the model gave, outside the conversation: a layer looked at
    /// it and did not keep it. A prototype (G28; X34): see [`Effect::aside`].
    SetAside {
        /// The answer.
        message: Box<Message>,
        /// Who set it aside, and why.
        aside: Aside,
    },
    /// Stand `summary` in for the messages before the `message` event `keep_from`.
    Compacted {
        /// What the hidden messages said.
        summary: String,
        /// The first message the model still sees.
        keep_from: EventId,
        /// Who wrote the summary.
        by: String,
    },
}

/// Who set an answer of the model aside, and why. A prototype (G28; X34).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Aside {
    /// The name of the layer that did. Empty in a log from before it was recorded.
    pub by: String,
    /// What was wrong with the answer.
    pub why: String,
}

impl Aside {
    /// Who set an answer aside and why, from the payload of its `model/aside` event.
    fn read(payload: &str) -> Self {
        let payload: Value = serde_json::from_str(payload).unwrap_or(Value::Null);
        let text = |name: &str| {
            let text = payload.get(name).and_then(Value::as_str);
            text.unwrap_or_default().to_owned()
        };
        Self {
            by: text("by"),
            why: text("why"),
        }
    }
}

impl Effect {
    /// What to record so that `reply` is not kept: the answer as a `model/aside` event,
    /// which says that the layer `by` set it aside and `why`, and what it cost. The model is
    /// never shown it and a tool call in it is never run, but what it wrote counts toward
    /// what the model [may write](crate::Harness::with_output_limit). A prototype (G28; X34).
    #[must_use]
    pub fn aside(reply: ModelReply, by: &str, why: &str) -> Vec<Self> {
        let aside = Self::SetAside {
            message: Box::new(reply.message),
            aside: Aside {
                by: by.to_owned(),
                why: why.to_owned(),
            },
        };
        let usage = Self::Usage {
            model: reply.model.unwrap_or_default(),
            usage: reply.usage,
            stop: reply.stop,
        };
        alloc::vec![aside, usage]
    }
}

impl From<Message> for Effect {
    fn from(message: Message) -> Self {
        Self::Message(Box::new(message))
    }
}

/// The reason of a refusal the person gave no reason for: what a front end records when
/// they say no and nothing more.
pub const DECLINED: &str = "the user declined";

/// A person's answer to a gate that asked about a tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Let the call run.
    Allow,
    /// Do not run it. The reason goes to the model: as the result of the call, and, where
    /// it is the person's own words (anything but [`DECLINED`]), as a message of theirs
    /// once the calls beside it are done.
    Deny(String),
}

impl Answer {
    /// A refusal with no reason given.
    #[must_use]
    pub fn declined() -> Self {
        Self::Deny(DECLINED.into())
    }

    /// What the person said in refusing, if they said anything.
    pub(crate) fn said(&self) -> Option<&str> {
        match self {
            Self::Deny(reason) if reason != DECLINED && !reason.trim().is_empty() => Some(reason),
            Self::Allow | Self::Deny(_) => None,
        }
    }
}

/// A tool call that waits for a person's answer because a gate asked about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    /// The session the call is in: the one asked about, or a child session it waits for.
    pub session: SessionId,
    /// The tool call's id, by which it is answered.
    pub call: String,
    /// The tool the model asked for.
    pub tool: String,
    /// The input the model gave it, as JSON text.
    pub input: String,
    /// Why the gate asked.
    pub reason: String,
    /// The gate that asked.
    pub gate: String,
}

/// A tool call whose result will come with a signal. See [`corduroy_core::call`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wait {
    /// The session the call is in.
    pub session: SessionId,
    /// The tool call's id.
    pub call: String,
    /// The tool that was called.
    pub tool: String,
    /// The signal it waits for.
    pub signal: String,
}

/// How a run ended, as its `run/end` records it. A [`Loop`](crate::Loop) ends a run with
/// one.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum End {
    /// The model answered.
    Finished,
    /// The model answered, and its answer was cut off at the most it may write.
    CutOff,
    /// The model was still working when it ran out of turns.
    TurnLimit,
    /// The model was still working when the run ran out of time
    /// ([`Harness::with_time_limit`](crate::Harness::with_time_limit)).
    TimeLimit,
    /// The model was still working when the run had written all it may
    /// ([`Harness::with_output_limit`](crate::Harness::with_output_limit)).
    OutputLimit,
    /// The model, or the run, failed, for this reason.
    Failed(String),
    /// The model gave no answer, for this reason. Recorded as a failed run, with the
    /// error's [kind](crate::ProviderError::kind) beside its reason.
    ModelFailed(ProviderError),
    /// A person stopped it.
    Stopped,
    /// It stopped with nothing left to do and no answer.
    Yielded,
}

impl End {
    /// Whether the run ended because its request was more than the model holds.
    pub(crate) fn overflowed(&self) -> bool {
        matches!(
            self,
            Self::ModelFailed(error) if error.kind() == ProviderErrorKind::ContextOverflow
        )
    }

    /// How a run with nothing left to do ends: finished if the model has answered `session`,
    /// cut off if that answer stopped at the most the model may write, yielded if there is
    /// none.
    #[must_use]
    pub fn settled(session: &Session) -> Self {
        match (session.answer(), session.stopped()) {
            (Some(_), Some(StopReason::Limit)) => Self::CutOff,
            (Some(_), _) => Self::Finished,
            (None, _) => Self::Yielded,
        }
    }

    fn payload(&self) -> Value {
        match self {
            Self::Finished => json!({"status": "finished"}),
            Self::CutOff => json!({"status": "cut-off"}),
            Self::TurnLimit => json!({"status": "turn-limit"}),
            Self::TimeLimit => json!({"status": "time-limit"}),
            Self::OutputLimit => json!({"status": "output-limit"}),
            Self::Failed(reason) => json!({"status": "failed", "reason": reason}),
            Self::ModelFailed(error) => json!({
                "status": "failed",
                "reason": error.to_string(),
                "kind": error.kind().name(),
            }),
            Self::Stopped => json!({"status": "stopped"}),
            Self::Yielded => json!({"status": "yielded"}),
        }
    }

    /// What a `run/end` payload says, or `None` for one that says nothing (as those
    /// written before runs recorded how they ended).
    fn read(payload: &str) -> Option<Self> {
        let payload: Value = serde_json::from_str(payload).ok()?;
        Some(match payload.get("status")?.as_str()? {
            "finished" => Self::Finished,
            "cut-off" => Self::CutOff,
            "turn-limit" => Self::TurnLimit,
            "time-limit" => Self::TimeLimit,
            "output-limit" => Self::OutputLimit,
            "failed" => {
                let reason = payload
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                payload.get("kind").and_then(Value::as_str).map_or_else(
                    || Self::Failed(reason.to_owned()),
                    |kind| {
                        let kind = ProviderErrorKind::named(kind);
                        Self::ModelFailed(ProviderError::new(reason).of(kind))
                    },
                )
            }
            "stopped" => Self::Stopped,
            _ => Self::Yielded,
        })
    }
}

/// What a waiting call's result is until its signal comes. The model never sees it: a run
/// with a waiting call stops before the model is asked again.
/// The budget a `tool/wait` recorded for its call, if it did: `budget` in tokens, and `keep`.
fn waited_budget(payload: &Value) -> Option<ResultBudget> {
    let tokens = u32::try_from(payload.get("budget")?.as_u64()?).ok()?;
    let keep = payload.get("keep").and_then(Value::as_str);
    Some(ResultBudget::new(
        tokens,
        keep.and_then(Keep::parse).unwrap_or_default(),
    ))
}

fn placeholder(signal: &str) -> String {
    format!("[waiting for {signal}]")
}

/// What the log holds about the gates' view of one tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gated {
    /// The strictest verdict the gates gave.
    pub(crate) verdict: Verdict,
    /// The gate that gave it.
    pub(crate) gate: String,
    /// A person's answer, if the gate asked and someone has answered.
    pub(crate) answer: Option<Answer>,
}

/// A tool call the model asked for whose response is not in the conversation yet.
#[derive(Clone)]
struct OpenCall {
    /// Its `tool/call` event.
    event: EventId,
    tool: String,
    /// The input the model gave, as JSON text.
    input: String,
    /// What the gates decided, once a `gate/decision` was stored for it.
    gated: Option<Gated>,
    /// Whether a `tool/start` was stored for it.
    started: bool,
    /// Whether it succeeded, why not, and what it returned, once a `tool/result` was stored
    /// for it.
    result: Option<ToolResult>,
}

/// How far the log says a tool call got, for one whose response is not in the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Progress {
    /// The tool was never started.
    NotStarted,
    /// The tool was started and no result was stored: it may or may not have run.
    Started,
    /// The tool returned and its result is in the log, every block of it.
    Finished(ToolResult),
}

struct State {
    /// Shared with every [`Session`] handed out: copied, once, by a change made while one is
    /// still held.
    #[expect(
        clippy::rc_buffer,
        reason = "the journal adds to it in place while no session holds it; a slice would be copied at every message"
    )]
    messages: Arc<Vec<Message>>,
    /// The `message` event each of `messages` came from, in the same order.
    message_ids: Vec<EventId>,
    /// The latest summary, and the first `message` event it does not stand for.
    compaction: Option<(String, EventId)>,
    /// The input tokens of the last model request, unless a compaction came after it.
    input_tokens: u64,
    /// The tokens the model wrote in answer to that request, which the next one sends back.
    replied: u64,
    /// The bytes of the messages added since that request was answered.
    added: usize,
    /// Whether the last run ended because its request was more than the model holds, and
    /// nothing has been answered or summarised since.
    overflowed: bool,
    /// Why the model stopped the last time it answered, if its provider said.
    stopped: Option<StopReason>,
    /// The output tokens of the model requests since a person last wrote.
    written: u64,
    /// What the model requests since a person last wrote used in all.
    used: Used,
    /// The message the run began with, from which what plugins asked a model is counted.
    run_from: Option<EventId>,
    /// The index of the message the current turn began with: the last person's message
    /// that began a run. See [`Session::turn`].
    turn_from: Option<usize>,
    /// The answers set aside since the last message.
    asides: Vec<Aside>,
    /// What the model is told before a message, by the message's index. Read from the log
    /// like the rest: a message that waited and was said in a run under way, and the first
    /// one after a run that was stopped.
    notes: BTreeMap<usize, &'static str>,
    /// Tool calls that waited for a signal, by tool-call id, with the payload once it came.
    waits: BTreeMap<String, Waited>,
    /// The tool calls waiting for a response, by tool-call id.
    calls: BTreeMap<String, OpenCall>,
    /// Whether a run has begun and not reached its `run/end`.
    unfinished: bool,
    /// How many times the unfinished run has been picked up again.
    restarts: u32,
    /// How the last run ended, if it recorded that.
    ended: Option<End>,
    /// The messages said while a run was under way that have begun no run yet, oldest
    /// first. A prototype: see [`Journal::queue`].
    queued: Vec<Queued>,
    /// The message ids the session holds, each under the plugin it was given through (empty
    /// where it was given to the host itself), with the event the message was first
    /// recorded as. A prototype: see [`Journal::said_as`].
    said: BTreeMap<(String, String), EventId>,
}

/// A message that waits for the run under way to end. See [`Journal::queue`].
#[derive(Clone)]
struct Queued {
    /// Its `message/waiting` event.
    event: EventId,
    message: Message,
    /// The plugin it was given through, if it was not given to the host itself.
    via: Option<String>,
    /// The id it was given with, if any. See [`Journal::said_as`].
    id: Option<String>,
}

/// A tool call that waited for a signal.
struct Waited {
    tool: String,
    /// The call's `tool/call` event, if the call was open when it began to wait.
    event: Option<EventId>,
    signal: String,
    /// What the call's result is held to, recorded with its wait: a result a signal brings
    /// is held to it as one the tool returned would have been.
    budget: Option<ResultBudget>,
    /// What the signal brought, once it came.
    payload: Option<Came>,
}

/// What a signal brought the calls that waited for it: whether the work came, why it did
/// not where that is said, and the result (its text or blocks, and what it came to).
#[derive(Debug, Clone)]
pub(crate) struct Came {
    brought: Brought,
    failure: Option<Failure>,
    output: ToolOutput,
}

impl Came {
    /// `output`, brought as `brought`; where that is not `ok`, `failure` says why, and
    /// what `brought` says otherwise.
    pub(crate) fn new(brought: Brought, failure: Option<Failure>, output: ToolOutput) -> Self {
        let failure = if brought.is_ok() {
            None
        } else {
            failure.or_else(|| brought.failure())
        };
        Self {
            brought,
            failure,
            output,
        }
    }

    /// Whether the word why it failed is one `brought` does not already say, so that the
    /// `signal` writes it as `"error"`.
    fn says_more(&self) -> bool {
        self.failure.is_some() && self.failure != self.brought.failure()
    }
}

impl Waited {
    /// The `tool/result` of the call `call`, which waited for this: what its signal
    /// brought as `payload`, caused by the call where that is known.
    fn brought(&self, call: &str, came: &Came) -> Draft {
        let output = &came.output;
        let mut result =
            result_payload(call, &self.tool, came.brought.is_ok(), came.failure, output);
        if let Some(fields) = result.as_object_mut() {
            fields.insert("signal".to_owned(), json!(self.signal));
            if let Some(budget) = self.budget {
                fields.insert("budget".to_owned(), json!(budget.tokens));
            }
            if self
                .budget
                .is_some_and(|budget| text_bytes(output) > budget.bytes())
            {
                fields.insert("cut".to_owned(), json!(true));
            }
        }
        let draft = Draft::new(Source::Environment, "tool/result").payload(result.to_string());
        match self.event {
            Some(event) => draft.cause(event),
            None => draft,
        }
    }
}

/// One step's worth of events, and what they change in the projection once stored.
#[derive(Default)]
struct Batch {
    drafts: Vec<Draft>,
    /// Messages, each with the position of its `message` draft.
    messages: Vec<(usize, Message)>,
    /// Compactions, each with the position of its draft, the summary and `keep_from`.
    compactions: Vec<(usize, String, EventId)>,
    /// Tool-call id to the position of its `tool/call` draft, the tool's name and its input.
    opened: BTreeMap<String, (usize, String, String)>,
    /// Ids of the tool calls answered in this batch.
    closed: Vec<String>,
    /// What the gates decided about tool calls, by tool-call id.
    gated: Vec<(String, Gated)>,
    /// A model request recorded in this batch.
    asked: Option<Asked>,
    /// Answers set aside in this batch.
    asides: Vec<Aside>,
    /// Whether its message is one that was kept for the session until now.
    waited: bool,
}

/// What a model request came to.
struct Asked {
    /// The tokens it read.
    input: u64,
    /// The tokens the model wrote.
    output: u64,
    /// Why the model stopped, if its provider said.
    stopped: Option<StopReason>,
    /// What the `usage` event says of it, for the run's total.
    usage: Value,
}

impl Batch {
    /// Note what a model request cost.
    fn usage(&mut self, model: &str, usage: Usage, stop: Option<StopReason>) {
        let payload = usage_payload(model, usage, stop);
        self.drafts
            .push(Draft::new(Source::Agent, USAGE).payload(payload.to_string()));
        self.asked = Some(Asked {
            input: usage.input_tokens.unwrap_or(0),
            output: usage.output_tokens.unwrap_or(0),
            stopped: stop,
            usage: payload,
        });
    }

    /// Add the `tool/call` event for `call`, caused by the message at `message`.
    fn call(&mut self, call: &ToolCall, message: usize) {
        let input: Value = serde_json::from_str(&call.input).unwrap_or_else(|_| json!({}));
        let payload = json!({"id": call.id, "tool": call.name, "input": input});
        self.opened.insert(
            call.id.clone(),
            (self.drafts.len(), call.name.clone(), input.to_string()),
        );
        self.drafts.push(
            Draft::new(Source::Agent, "tool/call")
                .payload(payload.to_string())
                .cause_in_batch(message),
        );
    }

    /// Add the `tool/result` event for `result`, unless the `open` call it answers already
    /// has one from when the tool returned. The event is caused by its call, which is in
    /// this batch, or is the `open` one from an earlier commit, or else is unknown, in which
    /// case the message at `message` stands in.
    fn result(&mut self, result: &ToolResult, open: Option<OpenCall>, message: usize) {
        self.closed.push(result.id.clone());
        let draft = Draft::new(Source::Environment, "tool/result");
        let (draft, tool) = match (self.opened.get(&result.id), open) {
            (Some((call, tool, _)), _) => (draft.cause_in_batch(*call), tool.clone()),
            (None, Some(open)) if open.result.is_some() => return,
            (None, Some(open)) => (draft.cause(open.event), open.tool),
            (None, None) => (draft.cause_in_batch(message), String::new()),
        };
        let payload = result_payload(&result.id, &tool, result.ok, result.failure, &result.output);
        self.drafts.push(draft.payload(payload.to_string()));
    }
}

impl State {
    fn new() -> Self {
        Self {
            messages: Arc::default(),
            message_ids: Vec::new(),
            compaction: None,
            input_tokens: 0,
            replied: 0,
            added: 0,
            overflowed: false,
            stopped: None,
            written: 0,
            used: Used::NONE,
            run_from: None,
            turn_from: None,
            asides: Vec::new(),
            notes: BTreeMap::new(),
            waits: BTreeMap::new(),
            calls: BTreeMap::new(),
            unfinished: false,
            restarts: 0,
            ended: None,
            queued: Vec::new(),
            said: BTreeMap::new(),
        }
    }

    /// Note that the open call `call` to `tool` waits for `signal`. It counts as having a
    /// result, the placeholder, so a run picked up after a crash hands that to the model's
    /// turn and waits rather than calling the tool again.
    fn wait(&mut self, call: &str, tool: &str, signal: &str, budget: Option<ResultBudget>) {
        self.waits.insert(
            call.to_owned(),
            Waited {
                tool: tool.to_owned(),
                event: self.calls.get(call).map(|open| open.event),
                signal: signal.to_owned(),
                budget,
                payload: None,
            },
        );
        if let Some(open) = self.calls.get_mut(call) {
            open.started = true;
            open.result = Some(ToolResult::new(call, true, placeholder(signal)));
        }
    }

    /// Give every call waiting for `name` what the signal brought, in place of its
    /// placeholder.
    fn resolve(&mut self, name: &str, came: &Came) {
        let mut resolved = false;
        for waited in self.waits.values_mut() {
            if waited.signal == name && waited.payload.is_none() {
                waited.payload = Some(came.clone());
                resolved = true;
            }
        }
        if !resolved {
            return;
        }
        let messages = Arc::unwrap_or_clone(core::mem::take(&mut self.messages));
        self.messages = Arc::new(
            messages
                .into_iter()
                .map(|message| self.resolved(message))
                .collect(),
        );
    }

    /// `message` with the result of each call whose signal came in place of its placeholder.
    fn resolved(&self, mut message: Message) -> Message {
        for part in &mut message.parts {
            if let Part::ToolResult(result) = part
                && let Some(waited) = self.waits.get(&result.id)
                && let Some(came) = &waited.payload
            {
                let held = waited
                    .budget
                    .and_then(|budget| fit(&came.output, budget.bytes(), budget.keep))
                    .unwrap_or_else(|| came.output.clone());
                *result = ToolResult::new(result.id.clone(), came.brought.is_ok(), held)
                    .with_failure(came.failure.unwrap_or(Failure::Failed));
            }
        }
        message
    }

    /// Add `message`, from the `message` event `id`, to the conversation. `waited` says that
    /// it was kept for the session before it was said.
    fn push(&mut self, id: EventId, message: Message, waited: bool) {
        // A call is open until its response is in the conversation.
        for result in message.tool_results() {
            self.calls.remove(&result.id);
        }
        // A person's message that begins a run begins a turn, and what the model writes is
        // counted from there. One said while the run is under way is the run going on.
        if message.role == Role::User && !message.is_tool_results() && !self.unfinished {
            self.written = 0;
            self.used = Used::NONE;
            self.run_from = Some(id);
            self.turn_from = Some(self.messages.len());
        }
        if message.role == Role::User && !message.is_tool_results() {
            let note = match (self.unfinished, &self.ended) {
                (true, _) => waited.then_some(MEANWHILE),
                (false, Some(End::Stopped)) => Some(AFTER_STOP),
                (false, _) => None,
            };
            if let Some(note) = note {
                self.notes.insert(self.messages.len(), note);
                self.added = self.added.saturating_add(note.len());
            }
        }
        let message = self.resolved(message);
        self.added = self.added.saturating_add(size(&message));
        Arc::make_mut(&mut self.messages).push(message);
        self.message_ids.push(id);
        self.asides.clear();
        self.unfinished = true;
    }

    /// What the person asked for in the current turn before the message `keep_from`: what
    /// the turn began with, and what they said while it went on. `None` if that is nothing.
    fn asked_before(&self, keep_from: EventId) -> Option<String> {
        let start = self.turn_from?;
        let turn = self.messages.iter().enumerate().skip(start);
        let asked: Vec<String> = turn
            .take(self.kept_from(keep_from).saturating_sub(start))
            .filter(|(index, _)| *index == start || self.notes.contains_key(index))
            .map(|(_, message)| message.text_content())
            .collect();
        (!asked.is_empty()).then(|| asked.join("\n\n"))
    }

    /// The index of the first message the latest summary does not stand for.
    fn kept_from(&self, keep_from: EventId) -> usize {
        self.message_ids
            .iter()
            .position(|message| *message >= keep_from)
            .unwrap_or(self.message_ids.len())
    }

    /// The session as a step sees it.
    /// Note what the `usage` event `payload` says about a model request: the tokens it read,
    /// and why the model stopped.
    fn used(&mut self, payload: &str) {
        let usage: Value = serde_json::from_str(payload).unwrap_or(Value::Null);
        // Written by this version at the top, by those before it under `usage`.
        self.input_tokens = usage
            .get("input_tokens")
            .or_else(|| usage.pointer("/usage/input_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let written = usage
            .get("output_tokens")
            .or_else(|| usage.pointer("/usage/output_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        self.written = self.written.saturating_add(written);
        self.used.add(&usage);
        (self.replied, self.added, self.overflowed) = (written, 0, false);
        self.stopped = usage
            .get("stop")
            .and_then(Value::as_str)
            .and_then(StopReason::parse);
    }

    fn session(&self, id: &SessionId) -> Session {
        let summary = self
            .compaction
            .as_ref()
            .map(|(summary, keep_from)| (summary.clone(), self.kept_from(*keep_from)));
        Session {
            id: id.clone(),
            messages: Arc::clone(&self.messages),
            summary,
            stopped: self.stopped,
            written: self.written,
            turn_from: self.turn_from,
            asides: self.asides.clone(),
            notes: self.notes.clone(),
        }
    }

    /// What the next model request is expected to take, in tokens, given the conversation
    /// the model sees: what the last request took and was answered with, and an estimate
    /// of what was added since; or an estimate of all of it, where no request was answered
    /// since the last summary.
    fn expected(&self, view: &[(Option<EventId>, Message)]) -> u64 {
        if self.input_tokens == 0 {
            return estimate(view.iter().map(|(_, message)| size(message)).sum());
        }
        self.input_tokens
            .saturating_add(self.replied)
            .saturating_add(estimate(self.added))
    }

    /// The conversation the model sees, before joining, each message with the event it
    /// came from: `None` for the summary and its acknowledgement.
    fn model_view(&self) -> Vec<(Option<EventId>, Message)> {
        let mut view = Vec::new();
        let from = match &self.compaction {
            Some((summary, keep_from)) => {
                view.push((None, summary_message(summary)));
                view.push((None, Message::assistant().text(SUMMARY_ACK)));
                self.kept_from(*keep_from)
            }
            None => 0,
        };
        for (id, message) in self.message_ids.iter().zip(self.messages.iter()).skip(from) {
            view.push((Some(*id), message.clone()));
        }
        view
    }

    /// Bring the projection up to date with one stored event of the session.
    fn project(&mut self, event: &Event) -> Result<()> {
        // Plugins share a session's stream while they serve its tool calls, but they do not
        // write its history: a plugin's `message`, `gate/answer`, `signal` or `compaction`
        // is its own event, not the conversation's, whatever its topic.
        if matches!(event.source, Source::Plugin(_)) {
            return Ok(());
        }
        match event.topic.as_str() {
            MESSAGE | MESSAGE_WAITING => self.project_message(event)?,
            USAGE => self.used(&event.payload),
            MODEL_ASIDE => self.asides.push(Aside::read(&event.payload)),
            COMPACTION => {
                let payload: Value = serde_json::from_str(&event.payload)
                    .with_context(|| format!("event {} is not a compaction", event.id))?;
                let summary = payload
                    .get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let keep_from = payload
                    .get("keep_from")
                    .and_then(Value::as_u64)
                    .map_or(event.id, EventId::new);
                self.compaction = Some((summary.to_owned(), keep_from));
                (self.input_tokens, self.overflowed) = (0, false);
            }
            RUN_END | TURN_END => {
                (self.unfinished, self.restarts) = (false, 0);
                self.ended = End::read(&event.payload);
                self.overflowed = self.ended.as_ref().is_some_and(End::overflowed);
            }
            RESTART => self.restarts = self.restarts.saturating_add(1),
            TOOL_WAIT | SIGNAL => {
                let payload: Value = serde_json::from_str(&event.payload)
                    .with_context(|| format!("event {} is not a {}", event.id, event.topic))?;
                let text = |name: &str| {
                    payload
                        .get(name)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                };
                if event.topic == SIGNAL {
                    let came = signal_read(&payload)
                        .with_context(|| format!("event {} is not a signal", event.id))?;
                    self.resolve(text("name"), &came);
                } else {
                    let budget = waited_budget(&payload);
                    self.wait(text("id"), text("tool"), text("signal"), budget);
                }
            }
            "tool/call" | "tool/start" | "tool/result" | GATE_DECISION | GATE_ANSWER => {
                self.project_call(event)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Note a `message` event, which joins the conversation, or a `message/waiting`, which
    /// is kept until the `message` it becomes names it as its cause.
    fn project_message(&mut self, event: &Event) -> Result<()> {
        let message = decode(&event.payload)
            .with_context(|| format!("event {} is not a message", event.id))?;
        let (via, id) = given(&event.payload);
        if event.source == Source::User
            && let Some(id) = &id
        {
            self.note_said(via.as_deref(), id, event.id);
        }
        if event.topic == MESSAGE {
            // A message that waited is in the conversation from here on.
            if let Some(waited) = event.cause {
                self.queued.retain(|queued| queued.event != waited);
            }
            self.push(event.id, message, event.cause.is_some());
        } else if event.source == Source::User {
            // Only a person's waits: nothing else is said to a session from outside yet.
            self.queued.push(Queued {
                event: event.id,
                message,
                via,
                id,
            });
        }
        Ok(())
    }

    /// Note that the message given through `via` with the id `id` was recorded as `event`,
    /// unless it was recorded before: the first event is the one that counts.
    fn note_said(&mut self, via: Option<&str>, id: &str, event: EventId) {
        self.said
            .entry((via.unwrap_or_default().to_owned(), id.to_owned()))
            .or_insert(event);
    }

    /// Note what a `tool/call`, `tool/start` or `tool/result` event says about its call.
    fn project_call(&mut self, event: &Event) -> Result<()> {
        let payload: Value = serde_json::from_str(&event.payload)
            .with_context(|| format!("event {} is not about a tool call", event.id))?;
        let text = |name: &str| payload.get(name).and_then(Value::as_str).map(str::to_owned);
        let Some(id) = text("id") else {
            return Ok(());
        };
        if event.topic == "tool/call" {
            let call = OpenCall {
                event: event.id,
                tool: text("tool").unwrap_or_default(),
                input: payload
                    .get("input")
                    .map_or_else(String::new, Value::to_string),
                gated: None,
                started: false,
                result: None,
            };
            self.calls.insert(id, call);
            return Ok(());
        }
        // Read before the call is borrowed: an image that is not base64 is an error.
        let output = if event.topic == "tool/result" {
            Some(recorded_output(event.id, &payload)?)
        } else {
            None
        };
        if let Some(call) = self.calls.get_mut(&id) {
            note(call, &event.topic, &payload, output);
        }
        Ok(())
    }
}

/// Note on the open `call` what the event on `topic` with `payload` says about it:
/// `output` is what a `tool/result` says the tool returned.
fn note(call: &mut OpenCall, topic: &str, payload: &Value, output: Option<ToolOutput>) {
    let text = |name: &str| payload.get(name).and_then(Value::as_str).map(str::to_owned);
    let reason = text("reason").unwrap_or_default();
    {
        match topic {
            GATE_DECISION => {
                let verdict = match text("verdict").as_deref() {
                    Some("allow") => Verdict::Allow,
                    Some("ask") => Verdict::Ask(reason),
                    _ => Verdict::Deny(reason),
                };
                call.gated = Some(Gated {
                    verdict,
                    gate: text("gate").unwrap_or_default(),
                    answer: None,
                });
            }
            GATE_ANSWER => {
                let allow = payload.get("allow").and_then(Value::as_bool) == Some(true);
                let answer = if allow {
                    Answer::Allow
                } else {
                    Answer::Deny(reason)
                };
                if let Some(gated) = &mut call.gated {
                    gated.answer = Some(answer);
                }
            }
            _ => {
                call.started = true;
                if let Some(output) = output {
                    let ok = payload.get("ok").and_then(Value::as_bool) == Some(true);
                    let failure = text("error").map(|error| Failure::parse(&error));
                    let mut result = ToolResult::new(text("id").unwrap_or_default(), ok, output);
                    result.failure = failure.filter(|_| !ok);
                    call.result = Some(result);
                }
            }
        }
    }
}

/// Where the answer to the question a gate asked about `call` is kept, if one asked.
fn answer_slot<'a>(state: &'a mut State, call: &str) -> Option<&'a mut Option<Answer>> {
    let gated = state.calls.get_mut(call)?.gated.as_mut()?;
    matches!(gated.verdict, Verdict::Ask(_)).then_some(&mut gated.answer)
}

/// Records a session's effects on the event stream and rebuilds the session from it.
///
/// The effects of one step of the loop become one commit: they are stored together or not
/// at all, and the conversation the next step sees changes only once they are.
pub struct Journal {
    id: SessionId,
    events: Arc<EventStream>,
    state: Lock<State>,
    /// How many times something stored here is still to be taken into `state`. An event is
    /// heard by whoever listens before that; what comes from outside the run on another
    /// thread, woken by the event, waits for this to be none ([`caught_up`](Self::caught_up)).
    settling: AtomicU32,
}

/// Let another thread run, and say whether there may be one.
#[cfg(feature = "std")]
fn give_way() -> bool {
    std::thread::yield_now();
    true
}

/// Without the standard library there is one thread, and nobody to give way to.
#[cfg(not(feature = "std"))]
const fn give_way() -> bool {
    false
}

/// While alive, the journal it is of has stored something its own account does not hold
/// yet.
struct Settling<'journal>(&'journal AtomicU32);

impl Drop for Settling<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl core::fmt::Debug for Journal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Journal")
            .field("id", &self.id)
            .field("messages", &self.state(|state| state.messages.len()))
            .finish_non_exhaustive()
    }
}

impl Journal {
    /// A journal for the session `id`, picking up whatever conversation `events` already
    /// holds for it. Pass a stream loaded with [`EventStream::load`] to resume an earlier
    /// run.
    ///
    /// # Errors
    ///
    /// Fails if a `message` or tool-call event of the session cannot be decoded.
    pub fn new(id: SessionId, events: Arc<EventStream>) -> Result<Self> {
        let mut state = State::new();
        project_session(&events, &id, None, &mut state, 0)?;
        Ok(Self {
            id,
            events,
            state: Lock::new(state),
            settling: AtomicU32::new(0),
        })
    }

    /// Note, for as long as what is returned lives, that something is being stored whose
    /// event is heard before this journal's own account of the session holds it.
    fn settling(&self) -> Settling<'_> {
        self.settling.fetch_add(1, Ordering::SeqCst);
        Settling(&self.settling)
    }

    /// Wait until this journal's account of the session holds everything it has stored.
    ///
    /// An event is delivered to whoever listens as soon as it is stored, and the journal
    /// takes it into its own account only then. So something woken by the event on another
    /// thread (an extension told that a call waits, or that a gate asked) may come back
    /// with an answer before the journal knows there is anything to answer, and the answer
    /// would find nothing waiting. Whatever records from outside a run calls this first.
    /// It must not be called from a listener, which runs before the account is brought up
    /// to date and would wait for itself. Without the standard library there is one thread
    /// and nothing to wait for.
    pub(crate) fn caught_up(&self) {
        while self.settling.load(Ordering::SeqCst) > 0 {
            if !give_way() {
                return;
            }
        }
    }

    /// The session as it stands.
    #[must_use]
    pub fn session(&self) -> Session {
        self.state(|state| state.session(&self.id))
    }

    /// The session this journal records.
    #[must_use]
    pub const fn id(&self) -> &SessionId {
        &self.id
    }

    /// Serve this session on a thread: the session, and what it is held to. Whoever calls a
    /// plugin for the session does so within this.
    #[must_use]
    pub fn serve(&self) -> Serve {
        Serve::session(self.id.clone()).held_to(self.events.held(&self.id))
    }

    /// Append `message` to the conversation and publish it, along with an event for each
    /// tool call and tool result it carries, as one commit.
    ///
    /// # Errors
    ///
    /// Fails if the commit cannot be stored.
    pub fn record(&self, message: &Message) -> Result<EventId> {
        self.record_from(message, None)
    }

    /// As [`record`](Self::record), saying which plugin the message was given through, if
    /// it was not given to the host itself: the event's payload names it under `via`.
    pub(crate) fn record_from(&self, message: &Message, via: Option<&str>) -> Result<EventId> {
        self.record_given(message, via, None)
    }

    /// As [`record_from`](Self::record_from), with the message id the message was given
    /// with, if any: the event's payload holds it under `message_id`. See
    /// [`said_as`](Self::said_as).
    pub(crate) fn record_given(
        &self,
        message: &Message,
        via: Option<&str>,
        id: Option<&str>,
    ) -> Result<EventId> {
        let mut batch = Batch::default();
        let position = self.draft_message(&mut batch, message);
        if let (true, Some(draft)) = (
            via.is_some() || id.is_some(),
            batch.drafts.get_mut(position),
        ) {
            *draft = Draft::new(Source::User, MESSAGE).payload(said(message, via, id).to_string());
        }
        let ids = self.commit(batch)?;
        let event = ids
            .get(position)
            .copied()
            .context("the commit returned no id for the message")?;
        if let Some(id) = id {
            self.state(|state| state.note_said(via, id, event));
        }
        Ok(event)
    }

    /// The event a message given through `via` (`None` for the host itself) with the message
    /// id `id` was recorded as, if the session holds one: as said, or as waiting to be said.
    ///
    /// An id is the
    /// front end's, optional, and held within the plugin that gave it, so two front ends
    /// that both count from 1 do not refuse each other's messages. The whole session is
    /// searched, through an index gathered as the session is read from the stream, so ids
    /// need no order.
    #[must_use]
    pub fn said_as(&self, via: Option<&str>, id: &str) -> Option<EventId> {
        self.state(|state| {
            state
                .said
                .get(&(via.unwrap_or_default().to_owned(), id.to_owned()))
                .copied()
        })
    }

    /// Record that a message given through `via` with the id `id` came again and was not
    /// recorded a second time: a [`MESSAGE_REPEATED`] event, caused by `recorded`, the event
    /// the message was first recorded as.
    ///
    /// # Errors
    ///
    /// Fails if the event cannot be stored.
    pub(crate) fn repeated(
        &self,
        via: Option<&str>,
        id: &str,
        recorded: EventId,
    ) -> Result<EventId> {
        let mut payload = json!({"message_id": id, "recorded": recorded.get()});
        if let (Some(via), Some(fields)) = (via, payload.as_object_mut()) {
            fields.insert("via".to_owned(), json!(via));
        }
        let draft = Draft::new(Source::Harness, MESSAGE_REPEATED)
            .session(self.id.clone())
            .payload(payload.to_string())
            .cause(recorded);
        Ok(self.events.emit(draft)?)
    }

    /// Keep `message` for the run after the one under way: it is recorded at once, as a
    /// `message/waiting` event, and joins the conversation when
    /// [`begin_queued`](Self::begin_queued) says its run begins. `via` names the plugin it
    /// was given through, if it was not given to the host itself.
    ///
    /// **A prototype** of the queue `docs/design.md` decides ("What an extension can
    /// reach"): nothing of its form is promised, and `docs/prototypes.md` says what it
    /// found.
    ///
    /// # Errors
    ///
    /// Fails if the event cannot be stored.
    pub fn queue(&self, message: &Message, via: Option<&str>) -> Result<EventId> {
        self.queue_given(message, via, None)
    }

    /// As [`queue`](Self::queue), with the message id the message was given with, if any. A
    /// prototype: see [`said_as`](Self::said_as).
    ///
    /// # Errors
    ///
    /// Fails if the event cannot be stored.
    pub fn queue_given(
        &self,
        message: &Message,
        via: Option<&str>,
        id: Option<&str>,
    ) -> Result<EventId> {
        let _settling = self.settling();
        let draft = Draft::new(Source::User, MESSAGE_WAITING)
            .session(self.id.clone())
            .payload(said(message, via, id).to_string());
        let event = self.events.emit(draft)?;
        self.state(|state| {
            state.queued.push(Queued {
                event,
                message: message.clone(),
                via: via.map(str::to_owned),
                id: id.map(str::to_owned),
            });
            if let Some(id) = id {
                state.note_said(via, id, event);
            }
        });
        Ok(event)
    }

    /// How many messages wait for the run under way to end. See [`queue`](Self::queue).
    #[must_use]
    pub fn queued(&self) -> usize {
        self.state(|state| state.queued.len())
    }

    /// Let the oldest message that waits be said now: it is recorded as a `message` caused
    /// by the event that kept it, and begins a run (or, said between two steps of the run
    /// under way, joins it). Returns whether one waited. See [`queue`](Self::queue).
    ///
    /// # Errors
    ///
    /// Fails if the commit cannot be stored.
    pub fn begin_queued(&self) -> Result<bool> {
        let Some(next) = self.state(|state| state.queued.first().cloned()) else {
            return Ok(false);
        };
        let mut batch = Batch::default();
        let position = self.draft_message(&mut batch, &next.message);
        if let Some(draft) = batch.drafts.get_mut(position) {
            *draft = Draft::new(Source::User, MESSAGE)
                .payload(said(&next.message, next.via.as_deref(), next.id.as_deref()).to_string())
                .cause(next.event);
        }
        batch.waited = true;
        self.commit(batch)?;
        self.state(|state| state.queued.retain(|queued| queued.event != next.event));
        Ok(true)
    }

    /// Store the effects of one step as one commit, then bring the projection up to date.
    ///
    /// # Errors
    ///
    /// Fails if the commit cannot be stored.
    pub fn apply(&self, effects: Vec<Effect>) -> Result<()> {
        let mut batch = Batch::default();
        for effect in effects {
            match effect {
                Effect::Message(message) => {
                    self.draft_message(&mut batch, &message);
                }
                Effect::Usage { model, usage, stop } => batch.usage(&model, usage, stop),
                Effect::SetAside { message, aside } => {
                    let payload = aside_payload(&message, &aside);
                    batch.asides.push(aside);
                    batch
                        .drafts
                        .push(Draft::new(Source::Agent, MODEL_ASIDE).payload(payload.to_string()));
                }
                Effect::Compacted {
                    summary,
                    keep_from,
                    by,
                } => {
                    let payload =
                        json!({"summary": summary, "keep_from": keep_from.get(), "by": by});
                    batch
                        .compactions
                        .push((batch.drafts.len(), summary, keep_from));
                    batch.drafts.push(
                        Draft::new(Source::Harness, COMPACTION)
                            .payload(payload.to_string())
                            .cause(keep_from),
                    );
                }
                Effect::Gated { call, decision } => {
                    let (draft, tool) = self.about_call(&call, Source::Harness, GATE_DECISION);
                    let payload = json!({
                        "point": TOOL_CALL,
                        "id": call,
                        "tool": tool,
                        "verdict": decision.verdict.kind(),
                        "reason": decision.verdict.reason(),
                        "gate": decision.gate,
                        "caller": "agent",
                    });
                    batch.drafts.push(draft.payload(payload.to_string()));
                    let gated = Gated {
                        verdict: decision.verdict,
                        gate: decision.gate,
                        answer: None,
                    };
                    batch.gated.push((call, gated));
                }
            }
        }
        if !batch.drafts.is_empty() {
            self.commit(batch)?;
        }
        Ok(())
    }

    /// Add `message` to `batch`, with an event for each tool call and tool result it carries.
    /// Returns the position of the `message` event in the batch.
    fn draft_message(&self, batch: &mut Batch, message: &Message) -> usize {
        let source = match message.role {
            Role::Assistant => Source::Agent,
            Role::User if message.is_tool_results() => Source::Environment,
            Role::User => Source::User,
        };
        let recorded = batch.drafts.len();
        batch
            .drafts
            .push(Draft::new(source, MESSAGE).payload(encode(message).to_string()));
        batch.messages.push((recorded, message.clone()));
        for part in &message.parts {
            match part {
                Part::ToolCall(call) => batch.call(call, recorded),
                Part::ToolResult(result) => {
                    let open = self.state(|state| state.calls.get(&result.id).cloned());
                    batch.result(result, open, recorded);
                }
                _ => {}
            }
        }
        recorded
    }

    /// Say `text` in the conversation as the plugin `plugin`: what a loop tells the model is
    /// recorded as the words of the plugin the loop is of, never as the person's.
    pub(crate) fn say_as(&self, plugin: &str, text: &str) -> Result<EventId> {
        let message = Message::user().text(text);
        let mut batch = Batch::default();
        let payload = encode(&message).to_string();
        let source = Source::Plugin(plugin.to_owned());
        batch
            .drafts
            .push(Draft::new(source, MESSAGE).payload(payload));
        batch.messages.push((0, message));
        let ids = self.commit(batch)?;
        ids.first()
            .copied()
            .context("the commit returned no id for the message")
    }

    /// What was said in the current turn, and the calls whose ids begin with `own`, in
    /// order, as [`ServiceLoop`](crate::ServiceLoop) hands them to the service it asks, with
    /// the id of the last event among them.
    pub(crate) fn turn_trail(&self, own: &str) -> Result<(Vec<Value>, u64)> {
        let from = self.state(|state| {
            let turn = state
                .messages
                .len()
                .checked_sub(state.session(&self.id).turn().len())?;
            state.message_ids.get(turn).copied()
        });
        let mut trail = Vec::new();
        let mut last = 0;
        if let Some(from) = from {
            let before = EventId::new(from.get().saturating_sub(1));
            let query = Query::first(PAGE).session(self.id.clone()).after(before);
            let kept = |event: &Event| {
                matches!(event.topic.as_str(), MESSAGE | "tool/call" | "tool/result")
            };
            for event in read_all(&self.events, query, kept)? {
                last = event.id.get();
                service_loop::note(&mut trail, &event, own)?;
            }
        }
        Ok((trail, last))
    }

    /// What a compaction could summarise now. `None` if there is nothing but an earlier
    /// summary, or no turn yet.
    ///
    /// The cut falls where a step begins, so that no tool call is parted from its result.
    /// While a turn is under way and every call of its last step is answered, that is the
    /// last step: the model keeps the calls it just made and their results, and everything
    /// before them, the start of the turn included, gives way to the summary. Otherwise it
    /// is where the turn began, and the turn is kept whole.
    pub(crate) fn cut(&self) -> Option<Cut> {
        let (view, expected, overflowed, open) = self.state(|state| {
            let view = state.model_view();
            let open =
                !state.calls.is_empty() || state.waits.values().any(|wait| wait.payload.is_none());
            let expected = state.expected(&view);
            (view, expected, state.overflowed, open)
        });
        // The turn began with the last message a person wrote that the model still sees: none,
        // where a summary made earlier in the turn took its place.
        let kickoff = view.iter().rposition(|(id, message)| {
            id.is_some() && message.role == Role::User && !message.is_tool_results()
        });
        let answered = view
            .last()
            .is_some_and(|(_, message)| message.is_tool_results());
        let step = view
            .iter()
            .rposition(|(id, message)| id.is_some() && message.role == Role::Assistant)
            .filter(|step| !open && answered && kickoff.is_none_or(|kickoff| *step > kickoff));
        let cut = step.or(kickoff)?;
        let earlier = view.get(..cut)?;
        // With nothing but an earlier summary before the cut, there is nothing new.
        let messages = earlier.iter().filter(|(id, _)| id.is_some()).count();
        if messages == 0 {
            return None;
        }
        let keep_from = view.get(cut)?.0?;
        // A cut inside the turn hides what the person asked for, so it is kept in words.
        let request = self.state(|state| state.asked_before(keep_from));
        Some(Cut {
            keep_from,
            input_tokens: expected,
            messages,
            overflowed,
            request,
        })
    }

    /// The messages the model sees from before `keep_from`, as text for a summariser: who
    /// said what, and which tools were called. Built only once a compaction is due.
    pub(crate) fn transcript_before(&self, keep_from: EventId) -> String {
        let view = self.state(|state| state.model_view());
        let earlier: Vec<&Message> = view
            .iter()
            .take_while(|(id, _)| *id != Some(keep_from))
            .map(|(_, message)| message)
            .collect();
        transcript(&earlier)
    }

    /// Whether a run of this session began and has not reached its `run/end`: it is still
    /// going, or it was interrupted.
    #[must_use]
    pub fn unfinished(&self) -> bool {
        self.state(|state| state.unfinished)
    }

    /// How the last run ended, if it recorded that.
    pub(crate) fn ended(&self) -> Option<End> {
        self.state(|state| state.ended.clone())
    }

    /// How far the log says the unanswered tool call `call` got.
    pub(crate) fn progress(&self, call: &str) -> Progress {
        self.state(|state| match state.calls.get(call) {
            Some(OpenCall {
                result: Some(result),
                ..
            }) => Progress::Finished(result.clone()),
            Some(OpenCall { started: true, .. }) => Progress::Started,
            _ => Progress::NotStarted,
        })
    }

    /// What the gates decided about the unanswered tool call `call`, if they were asked.
    pub(crate) fn gated(&self, call: &str) -> Option<Gated> {
        self.state(|state| state.calls.get(call).and_then(|open| open.gated.clone()))
    }

    /// What a person said in refusing the tool call `call` at a gate, if they refused it and
    /// said anything: read from the log, which keeps the answer after the call has its
    /// result.
    pub(crate) fn refused_saying(&self, call: &str) -> Result<Option<String>, LogError> {
        // From the store too: the answer may be older than what the stream holds.
        let answers = self
            .events
            .read(&Query::all().session(self.id.clone()).topics(GATE_ANSWER))?;
        Ok(answers
            .into_iter()
            .filter_map(|event| serde_json::from_str::<Value>(&event.payload).ok())
            .filter(|answer| answer.get("id").and_then(Value::as_str) == Some(call))
            .find_map(|answer| {
                let allowed = answer.get("allow").and_then(Value::as_bool)?;
                let reason = answer.get("reason").and_then(Value::as_str)?;
                (!allowed).then(|| Answer::Deny(reason.into()))
            })
            .and_then(|answer| answer.said().map(String::from)))
    }

    /// The tool calls a gate asked about that nobody has answered yet, in order of id. While
    /// there are any, the run is waiting and goes no further.
    #[must_use]
    pub fn waiting(&self) -> Vec<Ask> {
        self.state(|state| {
            state
                .calls
                .iter()
                .filter_map(|(call, open)| match &open.gated {
                    Some(Gated {
                        verdict: Verdict::Ask(reason),
                        gate,
                        answer: None,
                    }) => Some(Ask {
                        session: self.id.clone(),
                        call: call.clone(),
                        tool: open.tool.clone(),
                        input: open.input.clone(),
                        reason: reason.clone(),
                        gate: gate.clone(),
                    }),
                    _ => None,
                })
                .collect()
        })
    }

    /// Record a person's answer to the gate that asked about `call`, given through the
    /// plugin `via` if it was not given to the host itself. Returns `false`, and records
    /// nothing, if no gate is waiting for an answer about `call`.
    ///
    /// Two answers to one question may come at once, from a terminal and from a page. The
    /// first takes it: the question is marked answered before the answer is stored, so the
    /// second finds nothing waiting.
    pub(crate) fn answer(&self, call: &str, answer: &Answer, via: Option<&str>) -> Result<bool> {
        let taken = self.state(|state| match answer_slot(state, call) {
            Some(slot @ None) => {
                *slot = Some(answer.clone());
                true
            }
            _ => false,
        });
        if !taken {
            return Ok(false);
        }
        let (draft, tool) = self.about_call(call, Source::User, GATE_ANSWER);
        let (allow, reason) = match answer {
            Answer::Allow => (true, ""),
            Answer::Deny(reason) => (false, reason.as_str()),
        };
        let mut payload = json!({"id": call, "tool": tool, "allow": allow, "reason": reason});
        if let (Some(via), Some(fields)) = (via, payload.as_object_mut()) {
            fields.insert("via".to_owned(), json!(via));
        }
        if let Err(error) = self.events.emit(draft.payload(payload.to_string())) {
            // Not stored, so not answered.
            self.state(|state| answer_slot(state, call).map(Option::take));
            return Err(error.into());
        }
        Ok(true)
    }

    /// Record that the tool behind `call` is about to run. This is its own commit, so that
    /// after a crash the log tells a call that was running from one that never began.
    pub(crate) fn start_call(&self, call: &str) -> Result<()> {
        let _settling = self.settling();
        let (draft, tool) = self.about_call(call, Source::Harness, "tool/start");
        self.events
            .emit(draft.payload(json!({"id": call, "tool": tool}).to_string()))?;
        self.state(|state| {
            if let Some(open) = state.calls.get_mut(call) {
                open.started = true;
            }
        });
        Ok(())
    }

    /// Record what the tool behind `call` returned, as soon as it has. This is its own
    /// commit, so a result is not lost with whatever else the step was still doing.
    ///
    /// `result` is what the tool returned, or the text of its error, and why it failed
    /// where it did. It is stored whole, images included, so a run picked up later hands
    /// the model the same result.
    ///
    /// `budget` is what the model is to be shown of it at most, where the call has a bound:
    /// the event says so (`budget`, in tokens), and that the result is `cut` for the model
    /// where it is longer.
    pub(crate) fn finish_call(
        &self,
        result: &ToolResult,
        budget: Option<ResultBudget>,
    ) -> Result<()> {
        let _settling = self.settling();
        let (call, output) = (result.id.as_str(), &result.output);
        let (draft, tool) = self.about_call(call, Source::Environment, "tool/result");
        let mut payload = result_payload(call, &tool, result.ok, result.failure, output);
        if let (Some(budget), Some(fields)) = (budget, payload.as_object_mut()) {
            fields.insert("budget".to_owned(), json!(budget.tokens));
            if text_bytes(output) > budget.bytes() {
                fields.insert("cut".to_owned(), json!(true));
            }
        }
        self.events.emit(draft.payload(payload.to_string()))?;
        self.state(|state| {
            if let Some(open) = state.calls.get_mut(call) {
                open.result = Some(result.clone());
            }
        });
        Ok(())
    }

    /// Record that the call `call` waits for `signal`, its result held to `budget` once the
    /// signal brings it. Returns the placeholder that stands for its result until then.
    pub(crate) fn wait_call(
        &self,
        call: &str,
        signal: &str,
        budget: Option<ResultBudget>,
    ) -> Result<String> {
        let _settling = self.settling();
        let (draft, tool) = self.about_call(call, Source::Harness, TOOL_WAIT);
        let mut payload = json!({"id": call, "tool": tool, "signal": signal});
        if let (Some(budget), Some(fields)) = (budget, payload.as_object_mut()) {
            fields.insert("budget".to_owned(), json!(budget.tokens));
            fields.insert("keep".to_owned(), json!(budget.keep.as_str()));
        }
        self.events.emit(draft.payload(payload.to_string()))?;
        self.state(|state| state.wait(call, &tool, signal, budget));
        Ok(placeholder(signal))
    }

    /// Store the signal `name`, bringing `payload` to whichever calls of this session wait
    /// for it as their result. Returns whether any did; if none did, nothing is stored.
    ///
    /// # Errors
    ///
    /// Fails if the signal cannot be stored.
    pub fn signal(&self, name: &str, payload: &str) -> Result<bool> {
        self.bring(name, Brought::Ok, payload)
    }

    /// Store the signal `name`, bringing `brought` and `payload` to whichever calls of this
    /// session wait for it. Returns whether any did; if none did, nothing is stored.
    ///
    /// Each call that waited gets its `tool/result` in the same commit, caused by its
    /// `tool/call`, so that every call has one whether or not it waited. The conversation
    /// is still rebuilt from the `signal` alone, as a log written before this holds no
    /// such result.
    ///
    /// # Errors
    ///
    /// Fails if the signal cannot be stored.
    pub fn bring(&self, name: &str, brought: Brought, payload: &str) -> Result<bool> {
        self.bring_output(name, brought, None, &ToolOutput::text(payload))
    }

    /// [`bring`](Self::bring), with a whole result: its blocks (text and images, as a
    /// tool's result has them) and what it came to ([`ToolOutput::returned`]), and, where
    /// `brought` is not `ok`, why, as a word of the closed list ([`Failure`]; what
    /// `brought` says where `failure` is none). The `signal` records the result's text as
    /// `"payload"`, its blocks as `"content"` where it is anything but one block of text,
    /// what it came to as `"returned"`, and a word `brought` does not already say as
    /// `"error"`; each call's `tool/result` records them as any call's.
    ///
    /// # Errors
    ///
    /// Fails if the signal cannot be stored.
    pub fn bring_output(
        &self,
        name: &str,
        brought: Brought,
        failure: Option<Failure>,
        output: &ToolOutput,
    ) -> Result<bool> {
        self.bring_came(name, &Came::new(brought, failure, output.clone()))
    }

    /// Store the signal `name`, bringing what `came` to whichever calls of this session wait
    /// for it. Returns whether any did.
    pub(crate) fn bring_came(&self, name: &str, came: &Came) -> Result<bool> {
        let _settling = self.settling();
        let results: Vec<Draft> = self.state(|state| {
            state
                .waits
                .iter()
                .filter(|(_, waited)| waited.signal == name && waited.payload.is_none())
                .map(|(call, waited)| waited.brought(call, came).session(self.id.clone()))
                .collect()
        });
        if results.is_empty() {
            return Ok(false);
        }
        let draft = Draft::new(Source::Environment, SIGNAL)
            .session(self.id.clone())
            .payload(signal_payload(name, came).to_string());
        self.events.commit(core::iter::once(draft).chain(results))?;
        self.state(|state| state.resolve(name, came));
        Ok(true)
    }

    /// The tool calls of this session still waiting for their signal, in order of id.
    #[must_use]
    pub fn awaiting(&self) -> Vec<Wait> {
        self.state(|state| {
            state
                .waits
                .iter()
                .filter(|(_, waited)| waited.payload.is_none())
                .map(|(call, waited)| Wait {
                    session: self.id.clone(),
                    call: call.clone(),
                    tool: waited.tool.clone(),
                    signal: waited.signal.clone(),
                })
                .collect()
        })
    }

    /// An event of this session on `topic` caused by the open tool call `call`, and the name
    /// of the call's tool.
    fn about_call(&self, call: &str, source: Source, topic: &str) -> (Draft, String) {
        let draft = Draft::new(source, topic).session(self.id.clone());
        let open = self.state(|state| {
            state
                .calls
                .get(call)
                .map(|open| (open.event, open.tool.clone()))
        });
        match open {
            Some((event, tool)) => (draft.cause(event), tool),
            None => (draft, String::new()),
        }
    }

    /// Record that `request` is about to go to the model `provider` serves, with what the
    /// provider adds to it (`asking`). This is its own commit, so the log says when the
    /// model was asked, and that it was, even if no answer ever comes.
    ///
    /// The request names its system prompt and its tool declarations by hash; whichever
    /// of the two `shown` does not have yet is recorded in the same commit, before the
    /// request, as a `model/shown` event of no session, since any session may name it.
    pub(crate) fn ask_started(
        &self,
        provider: &str,
        shaped: &Shaped,
        asking: &Asking,
        shown: &Shown,
    ) -> Result<()> {
        let request = &shaped.request;
        let mut payload = json!({
            "provider": provider,
            "model": request.model,
            "messages": request.messages.len(),
            "tools": request.tools.len(),
        });
        let mut drafts = Vec::new();
        let tools = declarations(request);
        let declared = if request.tools.is_empty() {
            String::new()
        } else {
            tools.to_string()
        };
        let bytes = request
            .messages
            .iter()
            .map(size)
            .sum::<usize>()
            .saturating_add(request.system.len())
            .saturating_add(declared.len());
        let mut said = asked(asking);
        said.insert("estimated_tokens".to_owned(), json!(estimate(bytes)));
        if !request.system.is_empty() {
            let text = json!({"text": request.system});
            let (hashed, draft) = shown.name(&self.events, "system", &request.system, text);
            drafts.extend(draft);
            said.insert("system_hash".to_owned(), json!(hashed));
        }
        if !request.tools.is_empty() {
            let (hashed, draft) =
                shown.name(&self.events, "tools", &declared, json!({"tools": tools}));
            drafts.extend(draft);
            said.insert("tools_hash".to_owned(), json!(hashed));
        }
        // A request something shaped is not the session's projection: it says what changed
        // it, and what the messages it carried came to, so a review does not take the
        // projection for what the model was shown.
        if !shaped.by.is_empty() {
            let messages: Vec<Value> = request.messages.iter().map(encode).collect();
            said.insert("shaped".to_owned(), json!(shaped.by));
            said.insert(
                "messages_hash".to_owned(),
                json!(hash(&Value::Array(messages).to_string())),
            );
        }
        if let Some(fields) = payload.as_object_mut() {
            fields.extend(said);
        }
        drafts.push(
            Draft::new(Source::Harness, MODEL_REQUEST)
                .session(self.id.clone())
                .payload(payload.to_string()),
        );
        self.events.commit(drafts)?;
        Ok(())
    }

    /// Record that the request to `model` of `provider` failed and is being made again:
    /// which retry it is, why the attempt failed, how long is waited first, and who retries.
    pub(crate) fn retried(&self, provider: &str, model: &str, retry: &Retry) -> Result<()> {
        let payload = json!({
            "provider": provider,
            "model": model,
            "attempt": retry.attempt,
            "kind": retry.error.kind().name(),
            "reason": retry.error.to_string(),
            "delay_ms": u64::try_from(retry.delay.as_millis()).unwrap_or(u64::MAX),
            "by": retry.by,
        });
        let draft = Draft::new(Source::Harness, MODEL_RETRY)
            .session(self.id.clone())
            .payload(payload.to_string());
        self.events.emit(draft)?;
        Ok(())
    }

    /// Record `payload` under `topic` as something the host notes about a request to the
    /// model: a checkpoint of what it is writing, or what it had written when it ended
    /// without an answer. Neither is part of the conversation.
    pub(crate) fn noted(&self, topic: &str, payload: &Value) -> Result<()> {
        let draft = Draft::new(Source::Harness, topic)
            .session(self.id.clone())
            .payload(payload.to_string());
        self.events.emit(draft)?;
        Ok(())
    }

    /// Record that a person asked the run to stop.
    pub(crate) fn stop_asked(&self, via: Option<&str>) -> Result<()> {
        let payload = via.map_or_else(|| json!({}), |via| json!({"via": via}));
        let draft = Draft::new(Source::User, STOP)
            .session(self.id.clone())
            .payload(payload.to_string());
        self.events.emit(draft)?;
        Ok(())
    }

    /// Record that the run is over, and how it ended.
    pub(crate) fn end_turn(&self, end: &End) -> Result<()> {
        let _settling = self.settling();
        let mut payload = end.payload();
        // A prototype (G17): what the run's model requests used, added up here.
        if let (Some(used), Some(fields)) = (self.spent()?.total(), payload.as_object_mut()) {
            fields.insert("used".to_owned(), used);
        }
        let draft = Draft::new(Source::Harness, RUN_END)
            .session(self.id.clone())
            .payload(payload.to_string());
        self.events.emit(draft)?;
        self.state(|state| {
            (state.unfinished, state.restarts) = (false, 0);
            state.overflowed = end.overflowed();
            state.ended = Some(end.clone());
        });
        Ok(())
    }

    /// What the run used so far: the session's own model requests, and those plugins made
    /// for it, which are the plugins' events and so not in the session's account of itself.
    fn spent(&self) -> Result<Used> {
        let (mut used, from) = self.state(|state| (state.used, state.run_from));
        let Some(from) = from else {
            return Ok(used);
        };
        let made = Query::all()
            .session(self.id.clone())
            .topics(LLM_RESPONSE)
            .after(from);
        for event in self.events.read(&made)? {
            let answer: Value = serde_json::from_str(&event.payload).unwrap_or(Value::Null);
            if answer.get("ok") == Some(&Value::Bool(true)) {
                used.add(&answer);
            }
        }
        Ok(used)
    }

    /// Record that the unfinished run is being picked up again. Returns how many times that
    /// has now happened.
    pub(crate) fn restart(&self) -> Result<u32> {
        let _settling = self.settling();
        let attempt = self.state(|state| state.restarts.saturating_add(1));
        let draft = Draft::new(Source::Harness, RESTART)
            .session(self.id.clone())
            .payload(json!({"attempt": attempt}).to_string());
        self.events.emit(draft)?;
        self.state(|state| state.restarts = attempt);
        Ok(attempt)
    }

    /// Store `batch` as one commit of this session, then bring the projection up to date.
    fn commit(&self, mut batch: Batch) -> Result<Vec<EventId>> {
        let _settling = self.settling();
        let drafts = core::mem::take(&mut batch.drafts)
            .into_iter()
            .map(|draft| draft.session(self.id.clone()));
        let ids = self.events.commit(drafts)?;
        self.state(|state| state.catch_up(&ids, batch));
        Ok(ids)
    }

    /// Run `work` with the projection, holding its lock until it returns.
    fn state<R>(&self, work: impl FnOnce(&mut State) -> R) -> R {
        self.state.with(work)
    }
}

impl State {
    /// Begin a branch from the session projected so far: its conversation is kept, and
    /// nothing of a run of it is under way or counted.
    fn begin_branch(&mut self) {
        (self.unfinished, self.restarts, self.ended) = (false, 0, None);
        (self.written, self.used, self.overflowed) = (0, Used::NONE, false);
        self.run_from = None;
        // What waited to be said to the other session was not said to this one.
        self.queued.clear();
        self.asides.clear();
    }

    /// Why a branch cannot begin from the session as it stands, if it cannot: a call is
    /// unanswered or waits, or the conversation ends with something the model has not
    /// answered.
    fn open_at_a_branch(&self) -> Option<&'static str> {
        if !self.calls.is_empty() {
            return Some("a tool call has no result there yet");
        }
        let answered = self
            .messages
            .last()
            .is_none_or(|last| last.role == Role::Assistant);
        (!answered).then_some("the model has not answered what was said there yet")
    }

    /// Bring the projection up to date with a batch committed as `ids`.
    fn catch_up(&mut self, ids: &[EventId], batch: Batch) {
        for (position, message) in batch.messages {
            if let Some(id) = ids.get(position).copied() {
                self.push(id, message, batch.waited);
            }
        }
        self.asides.extend(batch.asides);
        for (position, summary, keep_from) in batch.compactions {
            if ids.get(position).is_some() {
                self.compaction = Some((summary, keep_from));
                (self.input_tokens, self.overflowed) = (0, false);
            }
        }
        for (call, (position, tool, input)) in batch.opened {
            let Some(event) = ids.get(position).copied() else {
                continue;
            };
            let open = OpenCall {
                event,
                tool,
                input,
                gated: None,
                started: false,
                result: None,
            };
            self.calls.insert(call, open);
        }
        for (call, gated) in batch.gated {
            if let Some(open) = self.calls.get_mut(&call) {
                open.gated = Some(gated);
            }
        }
        for call in batch.closed {
            self.calls.remove(&call);
        }
        if let Some(asked) = batch.asked {
            (self.input_tokens, self.stopped) = (asked.input, asked.stopped);
            self.written = self.written.saturating_add(asked.output);
            self.used.add(&asked.usage);
            (self.replied, self.added, self.overflowed) = (asked.output, 0, false);
        }
    }
}

/// The payload of a person's `message`, naming under `via` the plugin it was given
/// through, if it was not given to the host itself.
fn said(message: &Message, via: Option<&str>, id: Option<&str>) -> Value {
    let mut payload = encode(message);
    if let Some(fields) = payload.as_object_mut() {
        if let Some(via) = via {
            fields.insert("via".to_owned(), json!(via));
        }
        if let Some(id) = id {
            fields.insert("message_id".to_owned(), json!(id));
        }
    }
    payload
}

/// The plugin a person's message was given through and the message id it was given with,
/// where its payload names them.
fn given(payload: &str) -> (Option<String>, Option<String>) {
    let payload = serde_json::from_str::<Value>(payload).unwrap_or(Value::Null);
    let text = |name: &str| payload.get(name)?.as_str().map(str::to_owned);
    (text("via"), text("message_id"))
}

/// Where the start of a conversation could give way to a summary, and what that would hide.
///
/// It is what [`Run::cut`](crate::Run::cut) finds. The harness chooses the place, so that no
/// tool call is parted from its result.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Cut {
    /// The first message to keep: where the current turn began, or its last step.
    pub keep_from: EventId,
    /// What the next model request is expected to take, in tokens: the last request's
    /// count and answer, and an estimate of what was added since.
    pub input_tokens: u64,
    /// How many messages would be summarised, an earlier summary not counted.
    pub messages: usize,
    /// Whether the last run ended because its request was more than the model holds.
    pub overflowed: bool,
    /// What the person asked for in the turn under way, if the cut would hide it.
    pub request: Option<String>,
}

/// The bytes of `message` that a model reads: its text, its tool calls and their results.
fn size(message: &Message) -> usize {
    message
        .parts
        .iter()
        .map(|part| match part {
            Part::Text(text) => text.len(),
            Part::ToolCall(call) => call.name.len().saturating_add(call.input.len()),
            Part::ToolResult(result) => text_bytes(&result.output),
            _ => 0,
        })
        .sum()
}

/// `bytes` of text as tokens, counted as the core counts them.
fn estimate(bytes: usize) -> u64 {
    u64::try_from(bytes)
        .unwrap_or(u64::MAX)
        .div_ceil(u64::from(BYTES_PER_TOKEN))
}

/// Longest part of a message a transcript keeps, in characters.
const TRANSCRIPT_PART: usize = 2000;

/// `messages` as text for a summariser: who said what, and which tools were called.
fn transcript(messages: &[&Message]) -> String {
    let mut lines = Vec::new();
    for message in messages {
        let role = match message.role {
            Role::User if message.is_tool_results() => "tool",
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        for part in &message.parts {
            let text = match part {
                Part::Text(text) => text.clone(),
                Part::ToolCall(call) => format!("called {} with {}", call.name, call.input),
                Part::ToolResult(result) => result.output.to_text(),
                Part::Image { mime_type, data } => {
                    format!("[image: {mime_type}, {} bytes]", data.len())
                }
                _ => continue,
            };
            if text.trim().is_empty() {
                continue;
            }
            let mut shown: String = text.chars().take(TRANSCRIPT_PART).collect();
            if shown.len() < text.len() {
                shown.push_str(" [cut]");
            }
            lines.push(format!("{role}: {shown}"));
        }
    }
    lines.join("\n")
}

/// The payload of a `usage` event: the model, each count the provider gave, and why the
/// model stopped if the provider said.
fn usage_payload(model: &str, usage: Usage, stop: Option<StopReason>) -> Value {
    let mut payload = serde_json::Map::new();
    payload.insert("model".to_owned(), json!(model));
    payload.extend(
        usage
            .counts()
            .map(|(name, count)| (name.to_owned(), json!(count))),
    );
    if let Some(stop) = stop {
        payload.insert("stop".to_owned(), json!(stop.as_str()));
    }
    Value::Object(payload)
}

/// The payload of the `tool/result` event for the call `id`, as the core writes it for every
/// call ([`corduroy_core::tool::result_payload`]): the result's text as `output`, its size,
/// its blocks as `content` unless it is one block of text, why a failed call failed as
/// `error` (`failure`, or else `failed`) and what its tool said it came to as `returned`.
/// [`recorded_output`] reads it back.
fn result_payload(
    id: &str,
    tool: &str,
    ok: bool,
    failure: Option<Failure>,
    output: &ToolOutput,
) -> Value {
    let failure = (!ok).then(|| failure.unwrap_or(Failure::Failed));
    let written = corduroy_core::tool::result_payload(id, tool, failure, output);
    serde_json::from_str(&written).unwrap_or(Value::Null)
}

/// The payload of the `signal` named `name`, bringing what `came`: `{"name", "brought",
/// "payload"}`, and `"error"`, `"returned"` and `"content"` where they say something.
fn signal_payload(name: &str, came: &Came) -> Value {
    let mut signal = json!({
        "name": name,
        "brought": came.brought.as_str(),
        "payload": came.output.to_text(),
    });
    if let Some(fields) = signal.as_object_mut() {
        if let Some(failure) = came.failure.filter(|_| came.says_more()) {
            fields.insert("error".to_owned(), json!(failure.as_str()));
        }
        if let Some(returned) = came.output.returned() {
            fields.insert("returned".to_owned(), returned_json(*returned));
        }
        if !matches!(came.output.content(), [Content::Text(_)]) {
            fields.insert("content".to_owned(), encode_content(&came.output));
        }
    }
    signal
}

/// What a `signal` event's `payload` says it brought, read back. One written before a
/// signal could say more holds its text and what it brought alone.
///
/// # Errors
///
/// Fails if its blocks hold an image that is not base64.
fn signal_read(payload: &Value) -> Result<Came> {
    let brought = Brought::read(payload.get("brought").and_then(Value::as_str));
    let output = match payload.get("content").and_then(Value::as_array) {
        Some(blocks) => decode_content(blocks)?,
        None => ToolOutput::text(
            payload
                .get("payload")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ),
    };
    let returned = returned_read(payload.get("returned")).unwrap_or_default();
    let failure = payload
        .get("error")
        .and_then(Value::as_str)
        .map(Failure::parse);
    Ok(Came::new(brought, failure, output.with_returned(returned)))
}

/// What a tool says its result came to, as `"returned"` holds it: `{"code", "success"}`,
/// each where it was said ([`Returned::to_json`]).
pub(crate) fn returned_json(returned: Returned) -> Value {
    serde_json::from_str(&returned.to_json()).unwrap_or(Value::Null)
}

/// What `"returned"` says, read back; anything else in it is left out.
pub(crate) fn returned_read(value: Option<&Value>) -> Option<Returned> {
    let value = value?;
    let mut returned = Returned::new();
    if let Some(code) = value.get("code").and_then(Value::as_i64) {
        returned = returned.with_code(code);
    }
    if let Some(success) = value.get("success").and_then(Value::as_bool) {
        returned = returned.with_success(success);
    }
    (!returned.is_empty()).then_some(returned)
}

/// What the `tool/result` event `id`, with `payload`, says the tool returned: its `content`
/// blocks if it has them, or else its `output` as one block of text.
fn recorded_output(id: EventId, payload: &Value) -> Result<ToolOutput> {
    let returned = returned_read(payload.get("returned")).unwrap_or_default();
    let Some(blocks) = payload.get("content").and_then(Value::as_array) else {
        let output = payload.get("output").and_then(Value::as_str);
        return Ok(ToolOutput::text(output.unwrap_or_default()).with_returned(returned));
    };
    decode_content(blocks)
        .map(|output| output.with_returned(returned))
        .with_context(|| format!("event {id} has an image that is not base64"))
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

    /// `output` written as a `tool/result` and read back.
    fn round_trip(output: &ToolOutput) -> ToolOutput {
        let payload = result_payload("c1", "snap", true, None, output);
        recorded_output(EventId::new(1), &payload).unwrap()
    }

    #[test]
    fn usage_records_only_the_counts_the_provider_gave() {
        let plain = usage_payload("m", Usage::new(Some(10), None), None);
        assert_eq!(plain, json!({"model": "m", "input_tokens": 10}));
        let cached = Usage::new(Some(10), Some(2))
            .with_cache(Some(8), None)
            .with_reasoning(Some(1));
        assert_eq!(
            usage_payload("m", cached, Some(StopReason::Limit)),
            json!({
                "model": "m", "input_tokens": 10, "output_tokens": 2, "cache_read_tokens": 8,
                "reasoning_tokens": 1, "stop": "limit"
            })
        );
    }

    #[test]
    fn a_recorded_result_reads_back_as_the_tool_returned_it() {
        let outputs = [
            ToolOutput::text("plain"),
            ToolOutput::text(""),
            ToolOutput::default(),
            ToolOutput::new(vec![Content::text("one"), Content::text("two")]),
            ToolOutput::from(Content::image("image/png", PNG)),
            ToolOutput::new(vec![
                Content::text("before"),
                Content::image("image/png", PNG),
                Content::image("image/jpeg", Vec::new()),
                Content::text("after"),
            ]),
        ];
        for output in outputs {
            assert_eq!(round_trip(&output), output);
        }
    }

    #[test]
    fn one_block_of_text_is_recorded_as_output_alone() {
        assert_eq!(
            result_payload("c1", "label", true, None, &ToolOutput::text("a view")).to_string(),
            r#"{"id":"c1","tool":"label","ok":true,"output":"a view","bytes":6,"tokens":2}"#
        );
        assert_eq!(
            result_payload(
                "c1",
                "snap",
                false,
                None,
                &Content::image("image/png", PNG).into()
            ),
            json!({
                "id": "c1",
                "tool": "snap",
                "ok": false,
                "error": "failed",
                "output": "[image: image/png, 8 bytes]",
                // What a model reads of it as text: an image is not counted.
                "bytes": 0,
                "tokens": 0,
                "content": [{"type": "image", "mime_type": "image/png", "data": "iVBORw0KGgo="}],
            })
        );
    }

    #[test]
    fn a_call_that_failed_says_why_apart_from_what_a_result_came_to() {
        let denied = result_payload(
            "c1",
            "write",
            false,
            Some(Failure::Denied),
            &ToolOutput::text("permission denied: no"),
        );
        assert_eq!(denied["error"], "denied");
        assert_eq!(denied.get("returned"), None);
        // A command that ran and exited 1: the call succeeded, and its tool says the code.
        let exited =
            ToolOutput::text("[exit status 1]").with_returned(Returned::new().with_code(1));
        let ran = result_payload("c2", "bash", true, None, &exited);
        assert_eq!(ran.get("error"), None);
        assert_eq!(ran["returned"], json!({"code": 1}));
        assert_eq!(recorded_output(EventId::new(1), &ran).unwrap(), exited);
    }

    #[test]
    fn a_record_this_version_did_not_write_is_read_as_far_as_it_can_be() {
        let read = |payload: Value| recorded_output(EventId::new(7), &payload);
        // A log from before results had blocks: the output is the result.
        assert_eq!(
            read(json!({"id": "c1", "ok": true, "output": "old"})).unwrap(),
            ToolOutput::text("old")
        );
        // A kind of block from a later version is noted, not dropped; the rest is kept.
        let later =
            json!({"content": [{"type": "audio", "data": "AAAA"}, {"type": "text", "text": "x"}]});
        assert_eq!(
            read(later).unwrap().content(),
            [Content::text("[audio content]"), Content::text("x")]
        );
        // An image that cannot be decoded is not passed off as one.
        let broken = json!({"content": [{"type": "image", "mime_type": "image/png", "data": "!"}]});
        assert_eq!(
            read(broken).unwrap_err().to_string(),
            "event #7 has an image that is not base64"
        );
    }

    #[test]
    fn a_run_says_how_it_ended() {
        for end in [
            End::Finished,
            End::TurnLimit,
            End::Failed("the model is down".into()),
            End::ModelFailed(
                ProviderError::new("too much to read").of(ProviderErrorKind::ContextOverflow),
            ),
            End::ModelFailed(ProviderError::new("who knows")),
            End::Stopped,
            End::Yielded,
        ] {
            assert_eq!(End::read(&end.payload().to_string()), Some(end));
        }
        // A model's failure is a failed run to whoever reads the status alone, and a kind
        // a later harness wrote is read as no particular one.
        let overflow =
            End::ModelFailed(ProviderError::new("too much").of(ProviderErrorKind::ContextOverflow));
        assert_eq!(
            overflow.payload(),
            json!({"status": "failed", "reason": "too much", "kind": "context-overflow"})
        );
        let later = json!({"status": "failed", "reason": "new", "kind": "not-yet-known"});
        assert_eq!(
            End::read(&later.to_string()),
            Some(End::ModelFailed(ProviderError::new("new")))
        );
        // An end written before runs said how they ended.
        assert_eq!(End::read(""), None);
    }

    #[test]
    fn a_look_at_a_session_copies_no_message_and_does_not_change_under_its_holder() {
        let journal = Journal::new(SessionId::new("main"), Arc::default()).unwrap();
        journal.record(&Message::user().text("one")).unwrap();
        let (first, second) = (journal.session(), journal.session());
        assert!(Arc::ptr_eq(&first.messages, &second.messages));

        journal.record(&Message::assistant().text("two")).unwrap();

        assert_eq!(first.conversation().len(), 1);
        assert_eq!(journal.session().conversation().len(), 2);
    }

    #[test]
    fn the_model_sees_a_summary_and_alternating_roles() {
        let session = Session {
            id: SessionId::new("main"),
            messages: Arc::new(vec![
                Message::user().text("old question"),
                Message::assistant().text("old answer"),
                Message::user().text("new question"),
                Message::user().text("and another thing"),
                Message::assistant().call(ToolCall::new("1", "read", "{}")),
                Message::user().result(ToolResult::new("1", true, "text")),
            ]),
            summary: Some(("they talked".into(), 2)),
            stopped: None,
            written: 0,
            turn_from: None,
            asides: Vec::new(),
            notes: BTreeMap::from([(3, MEANWHILE)]),
        };

        let view = session.for_model();
        let roles: Vec<Role> = view.iter().map(|message| message.role).collect();
        assert_eq!(
            roles,
            [
                Role::User,
                Role::Assistant,
                Role::User,
                Role::Assistant,
                Role::User
            ]
        );
        assert!(view[0].text_content().contains("they talked"));
        // What was said while the model worked comes with a line saying so.
        let said = format!("new question\n{MEANWHILE}\nand another thing");
        assert_eq!(view[2].text_content(), said);
        assert_eq!(session.turn().len(), 3);
        assert_eq!(session.model_turns(), 1);
        assert_eq!(session.pending_calls(), Vec::<ToolCall>::new());
        assert_eq!(session.answer(), None);
    }
}
