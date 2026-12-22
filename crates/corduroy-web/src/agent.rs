//! The agent as the web page sees it: [`Agent`], exported to JavaScript.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::future::poll_fn;
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::task::{Poll, Waker};
use std::time::Duration;

use corduroy_backends::secret::to_hosts;
use std::str::FromStr as _;

use corduroy_backends::{Backends, Secret};
use corduroy_core::{
    Draft, EventStream, GATES, Gates, Keep, ListenerId, PROMPTS, Prompts, Query, Scope, SessionId,
    Source, TOOLS, ToolSpec, Tools, plugin_fn,
};
use corduroy_harness::{Done, Errand, Harness, HarnessError, Outcome, Watch};
use js_sys::{Array, Function, Promise, Reflect};
use serde_json::Value;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, future_to_promise, spawn_local};

use crate::bridge::{self, Handle, PageModel, PageStore, PageTool, Waiting, js_of, json_of, said};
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
///   maxTurns: 12, maxSeconds: 120, maxOutputTokens: 4096, // the run's budgets
/// });
/// agent.extension("workspace", { tools: [{ name, description, inputSchema, run }] });
/// agent.watch(null, (shown) => {});    // what the model is writing, never recorded
/// const outcome = await agent.run("list the files");
/// ```
#[wasm_bindgen]
#[derive(Debug)]
pub struct Agent {
    number: u32,
    harness: Rc<Harness>,
    /// What holds the secrets the web page registers.
    backends: Backends,
    events: Arc<EventStream>,
    /// The web page's listeners, by the number it was given for each.
    listeners: RefCell<BTreeMap<u32, ListenerId>>,
    /// The web page's watchers of the live channel, by the number it was given for each.
    watchers: RefCell<BTreeMap<u32, Rc<Unwatched>>>,
    /// The tools the web page wrote, by name: what carrying out a call needs.
    tools: Written,
}

/// A tool the web page wrote, as an errand of its extension needs it.
#[derive(Debug, Clone)]
struct Writ {
    /// The extension it is of: its calls wait for `<extension>/<call id>`.
    extension: String,
    /// Its `run`.
    run: Handle,
    /// Whether calling it twice is the same as once, so that a call the web page was loaded
    /// again in the middle of may be made again.
    replay_safe: bool,
}

type Written = Rc<RefCell<BTreeMap<String, Writ>>>;

/// Ends one watcher: its task stops at the next thing shown, or at once if it waits.
#[derive(Debug, Default)]
struct Unwatched {
    done: Cell<bool>,
    waker: RefCell<Option<Waker>>,
}

impl Unwatched {
    fn end(&self) {
        self.done.set(true);
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }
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
/// optionally `readOnly`, `replaySafe`, and `resultTokens` with `keep` (`head`, `tail` or
/// `ends`): its result's budget, which the harness holds it to however it arrives.
fn spec(tool: &JsValue) -> Result<ToolSpec, JsError> {
    let name = text_field(tool, "name").ok_or_else(|| refused("a tool has no `name`"))?;
    let description = text_field(tool, "description").unwrap_or_default();
    let schema = field(tool, "inputSchema").map_or_else(
        || r#"{"type":"object"}"#.to_owned(),
        |schema| json_of(&schema).to_string(),
    );
    let flag = |key: &str| field(tool, key).and_then(|value| value.as_bool()) == Some(true);
    let mut spec = ToolSpec::new(name, description, schema)
        .read_only(flag("readOnly"))
        .replay_safe(flag("replaySafe"));
    if let Some(tokens) = field(tool, "resultTokens").and_then(|tokens| tokens.as_f64()) {
        let keep = match text_field(tool, "keep") {
            Some(word) => Keep::parse(&word)
                .ok_or_else(|| refused(format!("`keep` is `{word}`, not head, tail or ends")))?,
            None => Keep::default(),
        };
        spec = spec.result(whole(tokens, 1), keep);
    }
    Ok(spec)
}

/// A count the web page gave, as a whole number from `least` to what a `u32` holds.
fn whole(count: f64, least: u32) -> u32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a count the web page gave, clamped to what a u32 holds"
    )]
    let count = count.clamp(f64::from(least), f64::from(u32::MAX)) as u32;
    count
}

/// The run budgets of `options`, `maxTurns`, `maxSeconds` and `maxOutputTokens`, on `harness`.
fn budgets(mut harness: Harness, options: &JsValue) -> Result<Harness, JsError> {
    let number = |key: &str| field(options, key).and_then(|value| value.as_f64());
    // None is a budget too: a run of no turns ends at once, as one of no tokens does.
    if let Some(turns) = number("maxTurns") {
        harness = harness.with_max_turns(whole(turns, 0));
    }
    // Kept between steps by the web page's clock, handed to the stream: the harness has no
    // timer of its own here, so a model that is slow to answer is the web page's to cut.
    if let Some(seconds) = number("maxSeconds") {
        let limit = Duration::try_from_secs_f64(seconds)
            .map_err(|_| refused(format!("`maxSeconds` is {seconds}, not a time")))?;
        harness = harness.with_time_limit(limit);
    }
    if let Some(tokens) = number("maxOutputTokens") {
        harness = harness.with_output_limit(u64::from(whole(tokens, 0)));
    }
    Ok(harness)
}

#[wasm_bindgen]
impl Agent {
    /// An agent over `options`: `provider` (required), `model`, `system`, `events`, `store`
    /// and the run's budgets, `maxTurns`, `maxSeconds` and `maxOutputTokens` (which needs
    /// the model to say what each reply cost). See the type's own documentation.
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
        let harness = budgets(harness, options)?;
        let backends = Backends::new();
        harness.plugin(backends.clone());
        Ok(Self {
            number,
            backends,
            harness: Rc::new(harness),
            events,
            listeners: RefCell::default(),
            watchers: RefCell::default(),
            tools: Written::default(),
        })
    }

    /// Plug in an extension named `name`, made of what `parts` holds: `tools` (each a spec
    /// with `run`, a function of the parsed input that returns the result or a promise of
    /// it), `prompt` (a function that returns a part of the system prompt) and `gate` (a
    /// function of the decision point and the request that returns a verdict).
    ///
    /// A call whose `run` returns a promise is an errand: it waits in the log for the signal
    /// `<name>/<call id>`, and the agent brings it once the promise settles. A tool marked
    /// `errand: true` is one from the start: `run` is called only when the agent carries its
    /// call out, one call at a time in the order the model asked, so a step's calls do not
    /// overlap. A call that still waits when the web page is loaded again is made again by
    /// [`continueRun`](Self::continue_run) if its tool is `replaySafe`, and fails if not.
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
                let spec = spec(&tool)?;
                let errand = field(&tool, "errand").and_then(|flag| flag.as_bool()) == Some(true);
                let run = bridge::hold(self.number, run);
                self.tools.borrow_mut().insert(
                    spec.name.clone(),
                    Writ {
                        extension: name.to_owned(),
                        run,
                        replay_safe: spec.replay_safe,
                    },
                );
                tools.push((spec, run, errand));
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
                for (spec, run, errand) in &tools {
                    let tool = PageTool::new(spec.clone(), *run, extension.clone()).errand(*errand);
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
        self.backends
            .secrets()
            .insert(name, secret)
            .map_err(refused)
    }

    /// The value of the secret `name`, to be written into a request to `url`: only if the
    /// secret may go to that URL: over HTTPS or to this machine, and to a host name it lists.
    ///
    /// # Errors
    ///
    /// Why not: no such secret, a URL with no host name or over plain HTTP, a host name or port
    /// the secret does not list, or no value.
    #[wasm_bindgen(js_name = secretFor)]
    pub fn secret_for(&self, name: &str, url: &str) -> Result<String, JsError> {
        let secrets = self.backends.secrets();
        let value = secrets.reveal(name).map_err(refused)?;
        secrets.may_go(name, url).map_err(refused)?;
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
        let (harness, agent, tools) = self.driving();
        future_to_promise(async move {
            let session = SessionId::new(session.as_deref().unwrap_or(MAIN));
            let outcome = harness.run_in(&session, &prompt).await;
            settled(&harness, agent, &tools, outcome).await
        })
    }

    /// Take on the run of `session` (the main one if none is named) where the log left it,
    /// as an agent opened over saved events does once its extensions are plugged in: a run
    /// cut short goes on, and each call still waiting on a promise that was lost with the
    /// web page is made again if its tool is `replaySafe`, or fails, which the model is
    /// told. Resolves to the outcome, as [`run`](Self::run) does; a run that ended is
    /// handed back as it ended.
    #[wasm_bindgen(js_name = continueRun)]
    pub fn continue_run(&self, session: Option<String>) -> Promise {
        let (harness, agent, tools) = self.driving();
        future_to_promise(async move {
            let session = SessionId::new(session.as_deref().unwrap_or(MAIN));
            let outcome = harness.continue_run(&session).await;
            settled(&harness, agent, &tools, outcome).await
        })
    }

    /// Answer the gate that asked about the call `call` of `session`: `{allow: true}` or
    /// `{deny: reason}`. Resolves to the outcome, as [`run`](Self::run) does.
    pub fn answer(&self, session: String, call: String, answer: &JsValue) -> Promise {
        let (harness, agent, tools) = self.driving();
        let answer = record::answer(&json_of(answer));
        future_to_promise(async move {
            let session = SessionId::new(session);
            let outcome = harness.answer(&session, &call, answer).await;
            settled(&harness, agent, &tools, outcome).await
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
    ///
    /// # Errors
    ///
    /// If the store cannot be read.
    pub fn events(&self, session: Option<String>) -> Result<JsValue, JsError> {
        let query = session.map_or_else(Query::all, |session| {
            Query::all().session(SessionId::new(session))
        });
        let events = self
            .events
            .read(&query)
            .map_err(|error| JsError::new(&error.to_string()))?;
        Ok(js_of(&Value::Array(
            events.iter().map(record::event).collect(),
        )))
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

    /// Call `watcher` with what the model of `session` (of every session, if none is
    /// named) is writing, as it writes it: the live channel, a preview that is never
    /// recorded (see [`record::shown`] for what it is handed). It is called from a task of
    /// its own, after the run has gone on, and may be slower than the model: older pieces
    /// are then let go and it is told so. Returns the number that
    /// [`unwatch`](Self::unwatch) takes.
    pub fn watch(&self, session: Option<String>, watcher: &Function) -> u32 {
        let watch = self.harness.watch(session.map(SessionId::new).as_ref());
        let hear = bridge::hold(self.number, watcher.clone().into());
        let unwatched = Rc::new(Unwatched::default());
        let mut watchers = self.watchers.borrow_mut();
        let number = watchers
            .last_key_value()
            .map_or(1, |(last, _)| last.saturating_add(1));
        watchers.insert(number, Rc::clone(&unwatched));
        spawn_local(watching(watch, hear, unwatched));
        number
    }

    /// Stop calling the watcher `number`.
    pub fn unwatch(&self, number: u32) {
        if let Some(unwatched) = self.watchers.borrow_mut().remove(&number) {
            unwatched.end();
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
            "secrets": names(self.backends.secrets().names()),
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

impl Agent {
    /// What a promise that drives a run holds: the harness, the agent's number and its
    /// tools.
    fn driving(&self) -> (Rc<Harness>, u32, Written) {
        (
            Rc::clone(&self.harness),
            self.number,
            Rc::clone(&self.tools),
        )
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        for unwatched in self.watchers.borrow().values() {
            unwatched.end();
        }
        bridge::release(self.number);
    }
}

#[expect(
    clippy::future_not_send,
    reason = "spawned on the web page's one thread, where the watcher it calls lives"
)]
/// Hand `hear` what `watch` is shown, until it is unwatched.
async fn watching(watch: Watch, hear: Handle, unwatched: Rc<Unwatched>) {
    loop {
        let mut next = pin!(watch.next());
        let shown = poll_fn(|context| {
            if unwatched.done.get() {
                return Poll::Ready(None);
            }
            unwatched.waker.replace(Some(context.waker().clone()));
            next.as_mut().poll(context).map(Some)
        })
        .await;
        let Some(shown) = shown else {
            return;
        };
        for one in &shown {
            bridge::hand(hear, &record::shown(one));
        }
    }
}

#[expect(
    clippy::future_not_send,
    reason = "a promise is awaited on the web page's one thread, where every JavaScript value lives"
)]
/// `outcome`, once no call waits on a tool of the web page's: each is
/// [carried out](Harness::carry_out) as an errand of its extension, its promise awaited and
/// what it settled to brought as its signal, which takes the run on, until none waits. A
/// run that waits for a person is handed back as it is.
async fn settled(
    harness: &Harness,
    agent: u32,
    tools: &Written,
    outcome: Result<Outcome, HarnessError>,
) -> Result<JsValue, JsValue> {
    let failed = |error: HarnessError| JsValue::from(js_sys::Error::new(&error.to_string()));
    let mut outcome = outcome.map_err(failed)?;
    loop {
        let extensions: BTreeSet<String> = tools
            .borrow()
            .values()
            .map(|writ| writ.extension.clone())
            .collect();
        let mut carried = false;
        for extension in &extensions {
            if harness
                .errands(extension, &outcome)
                .map_err(failed)?
                .is_empty()
            {
                continue;
            }
            carried = true;
            outcome = harness
                .carry_out(extension, outcome, |errand| {
                    errand_done(agent, Rc::clone(tools), errand)
                })
                .await
                .map_err(failed)?;
        }
        if !carried {
            return Ok(js_of(&record::outcome(&outcome)));
        }
    }
}

#[expect(
    clippy::future_not_send,
    reason = "a promise is awaited on the web page's one thread, where every JavaScript value lives"
)]
/// What `errand` came to: its call's promise, awaited; for a tool that is an errand from the
/// start, its `run` called now; or where the call was made before the web page was loaded
/// again, the call made again if its tool may be.
async fn errand_done(agent: u32, tools: Written, errand: Errand) -> Result<Done, String> {
    let promise = match bridge::take_waiting(agent, &errand.signal) {
        Some(Waiting::On(promise)) => promise,
        Some(Waiting::Later) => made(&tools, &errand)?,
        None => again(&tools, &errand)?,
    };
    let settled = JsFuture::from(promise)
        .await
        .map_err(|thrown| said(&thrown))?;
    record::output(&json_of(&settled)).map(|output| {
        let done = Done::new(output.to_text());
        match output.returned() {
            Some(returned) => done.with_returned(*returned),
            None => done,
        }
    })
}

/// `errand`'s work begun: its tool's `run` called with the input the model gave.
fn made(tools: &Written, errand: &Errand) -> Result<Promise, String> {
    let run = tools
        .borrow()
        .get(&errand.tool)
        .map(|writ| writ.run)
        .ok_or_else(|| format!("no tool `{}` is plugged in now", errand.tool))?;
    Ok(Promise::resolve(&bridge::invoke(run, &errand.input)?))
}

/// `errand` made again, for a call whose promise is not here: it was made before the web page
/// was loaded again. Only a tool that says calling twice is calling once is.
fn again(tools: &Written, errand: &Errand) -> Result<Promise, String> {
    let writ = tools.borrow().get(&errand.tool).cloned();
    match writ {
        Some(writ) if writ.replay_safe => made(tools, errand),
        Some(_) => Err(format!(
            "the web page was loaded again before `{}` answered, and it was not made again: \
             it does not say that making it twice is the same as making it once",
            errand.tool
        )),
        None => Err(format!(
            "the web page was loaded again before `{}` answered, and no tool of that name is \
             plugged in now",
            errand.tool
        )),
    }
}
