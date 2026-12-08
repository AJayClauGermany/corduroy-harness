//! The agent as the web page sees it: [`Agent`], exported to JavaScript.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use corduroy_core::secret::{host_of, to_hosts};
use std::str::FromStr as _;

use corduroy_core::{
    Draft, EventStream, GATES, Gates, ListenerId, PROMPTS, Prompts, Scope, Secret, SessionId,
    Source, TOOLS, ToolSpec, Tools, plugin_fn,
};
use corduroy_harness::{Harness, Outcome};
use js_sys::{Array, Function, Promise, Reflect};
use serde_json::Value;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, future_to_promise};

use crate::bridge::{self, PageModel, PageStore, PageTool, js_of, json_of, said};
use crate::record;

/// The session a run is in when the web page names none.
const MAIN: &str = corduroy_harness::MAIN;

/// Numbers the agents of a web page, so that what each holds is let go with it.
static AGENTS: AtomicU32 = AtomicU32::new(0);

/// An agent in the web page: the core and the loop, with the web page's model, extensions and log.
///
/// ```js
/// const agent = new Agent({
///   provider: { complete: async (request, onPiece) => reply }, // chat-completions shape
///   model: "qwen3-0.6b",
///   system: "You are a careful assistant.",
///   events: saved,                     // events to open over, as `events()` gave them
///   store: { commit: (events) => {} }, // where each commit is kept, before it is shown
/// });
/// agent.extension("workspace", { tools: [{ name, description, inputSchema, run }] });
/// const outcome = await agent.run("list the files");
/// ```
#[wasm_bindgen]
#[derive(Debug)]
pub struct Agent {
    number: u32,
    harness: Rc<Harness>,
    events: Arc<EventStream>,
    /// The web page's listeners, by the number it was given for each.
    listeners: RefCell<BTreeMap<u32, ListenerId>>,
}

/// The field `name` of `object`, if it is there.
fn field(object: &JsValue, name: &str) -> Option<JsValue> {
    Reflect::get(object, &JsValue::from_str(name))
        .ok()
        .filter(|value| !value.is_undefined() && !value.is_null())
}

fn text_field(object: &JsValue, name: &str) -> Option<String> {
    field(object, name).and_then(|value| value.as_string())
}

fn refused(why: impl std::fmt::Display) -> JsError {
    JsError::new(&why.to_string())
}

/// Milliseconds since the Unix epoch, from the web page's clock: the harness without the
/// standard library has none of its own.
fn now() -> u64 {
    let millis = js_sys::Date::now();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the web page's clock is milliseconds since the epoch: positive, whole and below 2^53"
    )]
    let whole = millis.max(0.0) as u64;
    whole
}

/// The event stream the options describe: over the events given, kept in the store given.
fn stream(options: &JsValue) -> Result<EventStream, JsError> {
    let mut stored = Vec::new();
    if let Some(events) = field(options, "events") {
        let events = json_of(&events);
        for event in events.as_array().into_iter().flatten() {
            stored.push(record::parse_event(event).map_err(refused)?);
        }
    }
    let stream = EventStream::load(stored).with_clock(now);
    Ok(stream)
}

/// A tool's spec as the web page writes it: `name`, `description`, `inputSchema`, and
/// optionally `readOnly` and `replaySafe`.
fn spec(tool: &JsValue) -> Result<ToolSpec, JsError> {
    let name = text_field(tool, "name").ok_or_else(|| refused("a tool has no `name`"))?;
    let description = text_field(tool, "description").unwrap_or_default();
    let schema = field(tool, "inputSchema").map_or_else(
        || r#"{"type":"object"}"#.to_owned(),
        |schema| json_of(&schema).to_string(),
    );
    let flag = |key: &str| field(tool, key).and_then(|value| value.as_bool()) == Some(true);
    Ok(ToolSpec::new(name, description, schema)
        .read_only(flag("readOnly"))
        .replay_safe(flag("replaySafe")))
}

#[wasm_bindgen]
impl Agent {
    /// An agent over `options`: `provider` (required), `model`, `system`, `maxTurns`,
    /// `events` and `store`. See the type's own documentation.
    ///
    /// # Errors
    ///
    /// Why the agent could not be made: no provider, events that do not read, or a harness
    /// that would not open over them.
    #[wasm_bindgen(constructor)]
    pub fn new(options: &JsValue) -> Result<Self, JsError> {
        let number = AGENTS.fetch_add(1, Ordering::Relaxed);
        let provider = field(options, "provider")
            .ok_or_else(|| refused("an agent needs a `provider`: an object with `complete`"))?;
        let provider = PageModel::new(bridge::hold(number, provider));
        let mut stream = stream(options)?;
        if let Some(store) = field(options, "store") {
            stream = stream.with_log(PageStore::new(bridge::hold(number, store)));
        }
        let events = Arc::new(stream);
        let mut harness = Harness::resume(Arc::new(provider), Arc::clone(&events))
            .map_err(refused)?
            .with_model(&text_field(options, "model").unwrap_or_else(|| "local".to_owned()));
        if let Some(system) = text_field(options, "system") {
            harness = harness.with_system_prompt(system);
        }
        if let Some(turns) = field(options, "maxTurns").and_then(|turns| turns.as_f64()) {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a count of turns the web page gave, clamped to what a u32 holds"
            )]
            let turns = turns.clamp(1.0, f64::from(u32::MAX)) as u32;
            harness = harness.with_max_turns(turns);
        }
        Ok(Self {
            number,
            harness: Rc::new(harness),
            events,
            listeners: RefCell::default(),
        })
    }

    /// Plug in an extension named `name`, made of what `parts` holds: `tools` (each a spec
    /// with `run`, a function of the parsed input that returns the result or a promise of
    /// it), `prompt` (a function that returns a part of the system prompt) and `gate` (a
    /// function of the decision point and the request that returns a verdict).
    ///
    /// # Errors
    ///
    /// Why a part could not be read: a tool with no name or no `run`.
    pub fn extension(&self, name: &str, parts: &JsValue) -> Result<(), JsError> {
        let mut tools = Vec::new();
        if let Some(listed) = field(parts, "tools") {
            for tool in Array::from(&listed).iter() {
                let run = field(&tool, "run")
                    .filter(JsValue::is_function)
                    .ok_or_else(|| refused("a tool has no `run` function"))?;
                tools.push((spec(&tool)?, bridge::hold(self.number, run)));
            }
        }
        let held = |key: &str| {
            field(parts, key)
                .filter(JsValue::is_function)
                .map(|part| bridge::hold(self.number, part))
        };
        let prompt = held("prompt");
        let gate = held("gate");
        let extension = name.to_owned();
        self.harness
            .plugin(plugin_fn(name, &[TOOLS, PROMPTS, GATES], move |ctx| {
                let registry = ctx.injected::<Tools>(TOOLS)?;
                for (spec, run) in &tools {
                    let tool = PageTool::new(spec.clone(), *run, extension.clone());
                    registry.register(ctx, spec.name.clone(), Arc::new(tool))?;
                }
                if let Some(part) = prompt {
                    ctx.injected::<Prompts>(PROMPTS)?.register(
                        ctx,
                        extension.clone(),
                        Arc::new(bridge::prompt(part)),
                    )?;
                }
                if let Some(decide) = gate {
                    ctx.injected::<Gates>(GATES)?.register(
                        ctx,
                        extension.clone(),
                        Arc::new(bridge::gate(decide)),
                    )?;
                }
                Ok(())
            }));
        Ok(())
    }

    /// Register the secret `name`, whose value `reveal` returns when asked, going only to
    /// the host names `hosts` if they are given.
    ///
    /// # Errors
    ///
    /// Why it could not be registered: a secret of that name is there already.
    pub fn secret(
        &self,
        name: &str,
        reveal: &Function,
        hosts: Option<Vec<String>>,
    ) -> Result<(), JsError> {
        let handle = bridge::hold(self.number, reveal.clone().into());
        let mut secret: Arc<dyn Secret> = Arc::new(bridge::secret(handle));
        if let Some(hosts) = hosts {
            let scope = hosts.iter().fold(Scope::none(), |scope, host| {
                scope.allow(host.to_ascii_lowercase())
            });
            secret = to_hosts(secret, scope);
        }
        self.harness.secrets().insert(name, secret).map_err(refused)
    }

    /// The value of the secret `name`, to be written into a request to `url`: only if the
    /// secret may go to that URL's host name.
    ///
    /// # Errors
    ///
    /// Why not: no such secret, a URL with no host name, a host name the secret does not
    /// list, or no value.
    #[wasm_bindgen(js_name = secretFor)]
    pub fn secret_for(&self, name: &str, url: &str) -> Result<String, JsError> {
        let host = host_of(url).ok_or_else(|| refused(format!("`{url}` names no host")))?;
        let secrets = self.harness.secrets();
        let value = secrets.reveal(name).map_err(refused)?;
        secrets.may_go(name, &host).map_err(refused)?;
        Ok(value)
    }

    /// Start the session `name`, beneath `parent` if one is given.
    ///
    /// # Errors
    ///
    /// Why it could not be started: a session of that name is there already.
    #[wasm_bindgen(js_name = startSession)]
    pub fn start_session(&self, name: &str, parent: Option<String>) -> Result<String, JsError> {
        let parent = parent.map(SessionId::new);
        self.harness
            .start_session(name, parent.as_ref())
            .map(|session| session.as_str().to_owned())
            .map_err(refused)
    }

    /// Run `prompt` in `session` (the main one if none is named) until the run ends, or
    /// waits for a person. Tools that answer with a promise are waited for along the way.
    /// Resolves to the outcome: `{status, session, answer?, reason?, asks?, waits?}`.
    pub fn run(&self, prompt: String, session: Option<String>) -> Promise {
        let harness = Rc::clone(&self.harness);
        let agent = self.number;
        future_to_promise(async move {
            let session = SessionId::new(session.as_deref().unwrap_or(MAIN));
            let outcome = harness.run_in(&session, &prompt).await;
            settled(&harness, agent, outcome).await
        })
    }

    /// Answer the gate that asked about the call `call` of `session`: `{allow: true}` or
    /// `{deny: reason}`. Resolves to the outcome, as [`run`](Self::run) does.
    pub fn answer(&self, session: String, call: String, answer: &JsValue) -> Promise {
        let harness = Rc::clone(&self.harness);
        let agent = self.number;
        let answer = record::answer(&json_of(answer));
        future_to_promise(async move {
            let session = SessionId::new(session);
            let outcome = harness.answer(&session, &call, answer).await;
            settled(&harness, agent, outcome).await
        })
    }

    /// Ask the run under way in `session` to stop. `true` if one was under way.
    ///
    /// # Errors
    ///
    /// If there is no such session.
    pub fn stop(&self, session: Option<String>) -> Result<bool, JsError> {
        let session = SessionId::new(session.unwrap_or_else(|| MAIN.to_owned()));
        self.harness.stop(&session).map_err(refused)
    }

    /// Every event of the stream, or of `session` if one is named, oldest first, as the
    /// store is handed them: what a web page keeps to open the agent again.
    pub fn events(&self, session: Option<String>) -> JsValue {
        let events = session.map_or_else(
            || self.events.events(),
            |session| self.events.session(&SessionId::new(session)),
        );
        js_of(&Value::Array(events.iter().map(record::event).collect()))
    }

    /// Call `listener` with each event whose topic matches `topics` (`*` for all), as it is
    /// committed. A listener only tells (a queue, a redraw): it must not drive the agent.
    /// Returns the number that [`unsubscribe`](Self::unsubscribe) takes.
    pub fn subscribe(&self, topics: &str, listener: &Function) -> u32 {
        let handle = bridge::hold(self.number, listener.clone().into());
        let id = self.events.subscribe(topics, bridge::listener(handle));
        let mut listeners = self.listeners.borrow_mut();
        let number = listeners
            .last_key_value()
            .map_or(1, |(last, _)| last.saturating_add(1));
        listeners.insert(number, id);
        number
    }

    /// Stop calling the listener `number`.
    pub fn unsubscribe(&self, number: u32) {
        if let Some(id) = self.listeners.borrow_mut().remove(&number) {
            self.events.unsubscribe(id);
        }
    }

    /// Record `drafts` as one commit, from `source` (`plugin:<name>` or `harness`): each is
    /// `{topic, payload, session?}`. This is how an add-on host the web page runs records what
    /// its add-ons did (`state/set`, `plugin/log`, `capability/denied`), as the reference one
    /// does: an extension's own events, after the call that raised them returned.
    ///
    /// # Errors
    ///
    /// Why not: a source that is not a plugin or the harness, a draft with no topic, or a
    /// log that refused the commit.
    pub fn record(&self, source: &str, drafts: &JsValue) -> Result<(), JsError> {
        let parsed = Source::from_str(source).map_err(refused)?;
        let (Source::Plugin(_) | Source::Harness) = parsed else {
            return Err(refused(format!(
                "the web page records as a plugin, not as `{source}`"
            )));
        };
        let source = parsed;
        let mut batch = Vec::new();
        for draft in json_of(drafts).as_array().into_iter().flatten() {
            let topic = draft
                .get("topic")
                .and_then(Value::as_str)
                .ok_or_else(|| refused("a draft has no `topic`"))?;
            let payload = match draft.get("payload") {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Null) | None => String::new(),
                Some(other) => other.to_string(),
            };
            let mut event = Draft::new(source.clone(), topic).payload(payload);
            if let Some(session) = draft.get("session").and_then(Value::as_str) {
                event = event.session(SessionId::new(session));
            }
            batch.push(event);
        }
        self.events.commit(batch).map(drop).map_err(refused)
    }

    /// What the agent holds: its tools, gates and secrets, by name.
    pub fn describe(&self) -> JsValue {
        let names = |mut names: Vec<String>| {
            names.sort();
            Value::from(names)
        };
        let described = serde_json::json!({
            "tools": names(self.harness.tools().names()),
            "gates": names(self.harness.gates().names()),
            "secrets": names(self.harness.secrets().names()),
        });
        js_of(&described)
    }
}

/// Whether `grants` (as [`record::grants`] reads them) let `capability` reach `resource`:
/// nothing if they do, and why not if they do not. The core's own rule, for an add-on host
/// the web page runs.
///
/// # Errors
///
/// If `grants` do not read.
#[wasm_bindgen]
pub fn denied(
    grants: &JsValue,
    capability: &str,
    resource: &str,
) -> Result<Option<String>, JsError> {
    let grants = record::grants(&json_of(grants)).map_err(refused)?;
    Ok(grants
        .check(capability, resource)
        .err()
        .map(|denied| denied.to_string()))
}

/// The call this thread serves, `{session, call, stopping}`, or `null` when it serves none:
/// what an add-on host the web page runs tells an add-on of the session it serves.
#[wasm_bindgen]
#[must_use]
pub fn served() -> JsValue {
    corduroy_core::call::current().map_or(JsValue::NULL, |current| {
        js_of(&serde_json::json!({
            "session": current.session.as_str(),
            "call": current.call,
            "stopping": corduroy_core::call::stopping(),
        }))
    })
}

impl Drop for Agent {
    fn drop(&mut self) {
        bridge::release(self.number);
    }
}

#[expect(
    clippy::future_not_send,
    reason = "a promise is awaited on the web page's one thread, where every JavaScript value lives"
)]
/// `outcome`, once every call of `agent` that waits on a promise has its answer: each
/// promise is awaited and brought as its call's signal, which takes the run on, until no
/// call waits on one. A run that waits for a person is handed back as it is.
async fn settled(
    harness: &Harness,
    agent: u32,
    outcome: Result<Outcome, corduroy_harness::HarnessError>,
) -> Result<JsValue, JsValue> {
    let failed =
        |error: &dyn std::fmt::Display| JsValue::from(js_sys::Error::new(&error.to_string()));
    let mut outcome = outcome.map_err(|error| failed(&error))?;
    loop {
        let due = bridge::take_pending(agent);
        if due.is_empty() {
            return Ok(js_of(&record::outcome(&outcome)));
        }
        for pending in due {
            let answered = JsFuture::from(pending.promise).await;
            let brought = match answered
                .map_err(|thrown| said(&thrown))
                .and_then(|value| record::output(&json_of(&value)))
            {
                Ok(output) => {
                    harness
                        .signal(&pending.session, &pending.signal, &output.to_text())
                        .await
                }
                Err(why) => {
                    harness
                        .signal_failed(&pending.session, &pending.signal, &why)
                        .await
                }
            };
            outcome = brought.map_err(|error| failed(&error))?;
        }
    }
}
