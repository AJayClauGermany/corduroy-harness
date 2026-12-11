//! The web page's JavaScript values, as the harness's traits.
//!
//! A JavaScript value cannot leave the web page's thread, and the harness's traits are `Send +
//! Sync`. So the values are held here, on the one thread a web page has, and what the harness
//! holds is a [`Handle`]: a number that finds one. Each is held for one [`Agent`] and let go
//! with it.
//!
//! A tool written in JavaScript may answer later, with a `Promise`. The harness's tool calls
//! are synchronous, so such a call is an [errand]: it waits for the
//! signal `<extension>/<call id>`, the run waits in the log, and the agent
//! [carries it out](corduroy_harness::Harness::carry_out) by awaiting the promise, held here
//! under that signal, and bringing what it settled to. A promise is never awaited inside a
//! call.
//!
//! [`Agent`]: crate::Agent

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::poll_fn;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Poll, Waker};
use std::time::Duration;

use async_trait::async_trait;
use corduroy_core::call;
use corduroy_core::{Event, Log, LogError, Tool, ToolError, ToolOutput, ToolSpec, Verdict};
use corduroy_harness::{ModelReply, ModelRequest, Provider, ProviderError, Reports, Retry, errand};
use js_sys::{Function, JSON, Promise, Reflect};
use serde_json::Value;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};

use crate::{chat, record};

/// A JavaScript value held on the web page's thread, found by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handle {
    agent: u32,
    number: u32,
}

#[derive(Default)]
struct Held {
    next: u32,
    values: BTreeMap<(u32, u32), JsValue>,
    /// What tool calls wait on, by agent and the signal each call waits for.
    waiting: BTreeMap<(u32, String), Waiting>,
}

thread_local! {
    static HELD: RefCell<Held> = RefCell::default();
}

/// Hold `value` for `agent`.
#[must_use]
pub fn hold(agent: u32, value: JsValue) -> Handle {
    HELD.with_borrow_mut(|held| {
        held.next = held.next.wrapping_add(1);
        let number = held.next;
        held.values.insert((agent, number), value);
        Handle { agent, number }
    })
}

/// Let go of everything held for `agent`, and the calls of its that wait.
pub fn release(agent: u32) {
    HELD.with_borrow_mut(|held| {
        held.values.retain(|&(owner, _), _| owner != agent);
        held.waiting.retain(|(owner, _), _| *owner != agent);
    });
}

/// What a tool call of the web page's waits on.
#[derive(Debug)]
pub enum Waiting {
    /// The promise its `run` returned.
    On(Promise),
    /// Nothing yet: its tool is an errand, whose `run` is called when the agent carries the
    /// call out, one call at a time in the order the model asked.
    Later,
}

/// What the call of `agent` waiting for `signal` waits on, taken: nothing if the call was
/// made before the web page was loaded again.
#[must_use]
pub fn take_waiting(agent: u32, signal: &str) -> Option<Waiting> {
    HELD.with_borrow_mut(|held| held.waiting.remove(&(agent, signal.to_owned())))
}

fn pend(agent: u32, signal: String, waiting: Waiting) {
    HELD.with_borrow_mut(|held| held.waiting.insert((agent, signal), waiting));
}

/// Call the tool function `run` finds with `input`, parsed where it is JSON: what it returned,
/// a promise or a value, or what it threw.
///
/// # Errors
///
/// What the function threw, or that `run` finds no function.
pub fn invoke(run: Handle, input: &str) -> Result<JsValue, String> {
    let parsed = serde_json::from_str::<Value>(input)
        .map_or_else(|_| JsValue::from_str(input), |input| js_of(&input));
    call_with(run, &[parsed])
}

/// The value `handle` finds: `undefined` once it has been let go.
fn value(handle: Handle) -> JsValue {
    HELD.with_borrow(|held| {
        held.values
            .get(&(handle.agent, handle.number))
            .cloned()
            .unwrap_or(JsValue::UNDEFINED)
    })
}

/// What a JavaScript error, or anything thrown, says.
#[must_use]
pub fn said(thrown: &JsValue) -> String {
    if let Some(error) = thrown.dyn_ref::<js_sys::Error>() {
        return String::from(error.message());
    }
    thrown
        .as_string()
        .unwrap_or_else(|| json_of(thrown).to_string())
}

/// `value` as JSON: through `JSON.stringify`, so `undefined` and functions are nothing.
#[must_use]
pub fn json_of(value: &JsValue) -> Value {
    if value.is_undefined() {
        return Value::Null;
    }
    JSON::stringify(value)
        .ok()
        .and_then(|text| text.as_string())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null)
}

/// `value` as a JavaScript value, through `JSON.parse`.
#[must_use]
pub fn js_of(value: &Value) -> JsValue {
    JSON::parse(&value.to_string()).unwrap_or(JsValue::NULL)
}

/// Call the function `handle` finds with `arguments`.
fn call_with(handle: Handle, arguments: &[JsValue]) -> Result<JsValue, String> {
    let function = value(handle)
        .dyn_into::<Function>()
        .map_err(|_| "what the web page gave is not a function".to_owned())?;
    let arguments: js_sys::Array = arguments.iter().collect();
    function
        .apply(&JsValue::NULL, &arguments)
        .map_err(|thrown| said(&thrown))
}

/// Call the method `name` of the object `handle` finds with `arguments`.
fn call_method(handle: Handle, name: &str, arguments: &[JsValue]) -> Result<JsValue, String> {
    let object = value(handle);
    let method = Reflect::get(&object, &JsValue::from_str(name))
        .ok()
        .and_then(|method| method.dyn_into::<Function>().ok())
        .ok_or_else(|| format!("what the web page gave has no method `{name}`"))?;
    let arguments: js_sys::Array = arguments.iter().collect();
    method
        .apply(&object, &arguments)
        .map_err(|thrown| said(&thrown))
}

// ---------------------------------------------------------------------------------------
// The model.
// ---------------------------------------------------------------------------------------

/// A model the web page holds.
///
/// It is an object with `complete(request, onPiece, onRetry)`, which takes a request in the
/// chat-completions shape ([`chat::request`]) and returns a promise of its reply
/// ([`chat::reply`]), calling `onPiece({type, text})` as the answer is written and
/// `onRetry(why)` when an attempt failed and it makes the request again (on another device,
/// say): what it wrote before is void, and the retry is recorded.
#[derive(Debug)]
pub struct PageModel {
    model: Handle,
}

impl PageModel {
    /// The model `model` finds.
    #[must_use]
    pub const fn new(model: Handle) -> Self {
        Self { model }
    }
}

/// Where a reply arrives: what was told so far, and the reply once it is whole.
#[derive(Default)]
struct Slot {
    pieces: Vec<Told>,
    reply: Option<Result<Value, String>>,
    waker: Option<Waker>,
}

/// What the web page's model told while it answered.
enum Told {
    Piece(Value),
    Retry(String),
}

type Shared = Arc<Mutex<Slot>>;

fn with_slot<R>(slot: &Shared, work: impl FnOnce(&mut Slot) -> R) -> R {
    work(&mut slot.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Tell the slot something and wake whoever waits on it.
fn tell(slot: &Shared, work: impl FnOnce(&mut Slot)) {
    let waker = with_slot(slot, |slot| {
        work(slot);
        slot.waker.take()
    });
    if let Some(waker) = waker {
        waker.wake();
    }
}

/// Ask the web page's model, and have its answer arrive in `slot`.
fn ask(model: Handle, request: &Value, slot: &Shared) -> Result<(), String> {
    let pieces = Arc::clone(slot);
    let on_piece = Closure::<dyn FnMut(JsValue)>::new(move |piece: JsValue| {
        let piece = Told::Piece(json_of(&piece));
        tell(&pieces, |slot| slot.pieces.push(piece));
    });
    let retries = Arc::clone(slot);
    let on_retry = Closure::<dyn FnMut(JsValue)>::new(move |why: JsValue| {
        let retry = Told::Retry(said(&why));
        tell(&retries, |slot| slot.pieces.push(retry));
    });
    let returned = call_method(
        model,
        "complete",
        &[
            js_of(request),
            on_piece.as_ref().clone(),
            on_retry.as_ref().clone(),
        ],
    )?;
    let slot = Arc::clone(slot);
    spawn_local(async move {
        let settled = JsFuture::from(Promise::resolve(&returned)).await;
        // Pieces and retries may be told until the promise settles, and not after.
        drop((on_piece, on_retry));
        let reply = settled
            .map(|reply| json_of(&reply))
            .map_err(|thrown| said(&thrown));
        tell(&slot, |slot| slot.reply = Some(reply));
    });
    Ok(())
}

#[async_trait]
impl Provider for PageModel {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelReply, ProviderError> {
        self.complete_reporting(request, &()).await
    }

    async fn complete_reporting(
        &self,
        request: &ModelRequest,
        reports: &dyn Reports,
    ) -> Result<ModelReply, ProviderError> {
        let slot = Shared::default();
        ask(self.model, &chat::request(request), &slot).map_err(ProviderError::new)?;
        let mut attempt = 0_u32;
        let reply = poll_fn(|context| {
            let (pieces, reply) = with_slot(&slot, |slot| {
                let reply = slot.reply.take();
                if reply.is_none() {
                    slot.waker = Some(context.waker().clone());
                }
                (std::mem::take(&mut slot.pieces), reply)
            });
            for told in pieces {
                match told {
                    Told::Piece(piece) => {
                        if let Some(piece) = chat::piece(&piece) {
                            reports.piece(&piece);
                        }
                    }
                    Told::Retry(why) => {
                        attempt = attempt.saturating_add(1);
                        let error = ProviderError::new(why);
                        reports.retry(&Retry::new(attempt, error, Duration::ZERO));
                    }
                }
            }
            reply.map_or(Poll::Pending, Poll::Ready)
        })
        .await
        .map_err(ProviderError::new)?;
        chat::reply(&reply, request.messages.len())
    }
}

// ---------------------------------------------------------------------------------------
// Tools, gates, prompt parts, secrets and the store.
// ---------------------------------------------------------------------------------------

/// A tool the web page wrote: a function of the parsed input that returns its result (text,
/// `{content: [...]}`, or any JSON) or a promise of it.
///
/// Its `run` is called when the model's call is made, and a step's calls are made one after
/// another without waiting for a promise, so their work overlaps. An [errand](Self::errand)'s
/// is not: its call only waits, and `run` is called when the agent carries it out.
#[derive(Debug)]
pub struct PageTool {
    spec: ToolSpec,
    run: Handle,
    extension: String,
    errand: bool,
}

impl PageTool {
    /// The tool `spec`, run by the function `run` finds, of the extension `extension`.
    #[must_use]
    pub const fn new(spec: ToolSpec, run: Handle, extension: String) -> Self {
        Self {
            spec,
            run,
            extension,
            errand: false,
        }
    }

    /// The same tool, done as an errand if `errand`: each call waits, and the agent calls
    /// `run` when it carries the call out, one at a time in the order the model asked, so
    /// that work which must not overlap (writing a file, then running a command on it) does
    /// not.
    #[must_use]
    pub const fn errand(mut self, errand: bool) -> Self {
        self.errand = errand;
        self
    }
}

impl Tool for PageTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn call(&self, input: &str) -> Result<ToolOutput, ToolError> {
        let waiting = if self.errand {
            Waiting::Later
        } else {
            let returned = invoke(self.run, input).map_err(ToolError::Failed)?;
            if !returned.is_instance_of::<Promise>() {
                return record::output(&json_of(&returned)).map_err(ToolError::Failed);
            }
            Waiting::On(returned.unchecked_into())
        };
        let Some(id) = call::current().and_then(|current| current.call) else {
            return Err(ToolError::Failed(
                "a tool that answers later can only be called as a tool call".to_owned(),
            ));
        };
        let signal = errand::signal(&self.extension, &id);
        if !call::wait_for(&signal) {
            return Err(ToolError::Failed(
                "this call cannot wait for its answer".to_owned(),
            ));
        }
        pend(self.run.agent, signal, waiting);
        // Not the result: the signal brings that, once the agent has awaited the promise.
        Ok(ToolOutput::text(""))
    }
}

/// A gate the web page wrote: a function of the point and the parsed request that returns a
/// verdict ([`record::verdict`]). One that throws denies.
pub fn gate(decide: Handle) -> impl Fn(&str, &str) -> Option<Verdict> + Send + Sync {
    move |point, request| {
        let request = serde_json::from_str::<Value>(request).unwrap_or(Value::Null);
        match call_with(decide, &[JsValue::from_str(point), js_of(&request)]) {
            Ok(verdict) => record::verdict(&json_of(&verdict)),
            Err(thrown) => Some(Verdict::Deny(format!("the gate failed: {thrown}"))),
        }
    }
}

/// A prompt part the web page wrote: a function that returns text, or nothing.
pub fn prompt(part: Handle) -> impl Fn() -> Option<String> + Send + Sync {
    move || {
        call_with(part, &[])
            .ok()
            .and_then(|text| text.as_string())
            .filter(|text| !text.is_empty())
    }
}

/// A secret the web page holds: a function that returns its value. Where it is kept (the
/// page's `sessionStorage`, say) is the web page's business; the value is asked for each time.
pub fn secret(reveal: Handle) -> impl Fn() -> Result<String, String> + Send + Sync {
    move || {
        let value = call_with(reveal, &[])?;
        value
            .as_string()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "the secret has no value".to_owned())
    }
}

/// Where the web page keeps the log: an object with `commit(events)`, which stores a commit's
/// events (as [`record::event`] writes them) before anyone sees them, and throws if it
/// cannot.
#[derive(Debug)]
pub struct PageStore {
    store: Handle,
}

impl PageStore {
    /// The store `store` finds.
    #[must_use]
    pub const fn new(store: Handle) -> Self {
        Self { store }
    }
}

impl Log for PageStore {
    fn commit(&mut self, batch: &[Event]) -> Result<(), LogError> {
        let events = Value::Array(batch.iter().map(record::event).collect());
        call_method(self.store, "commit", &[js_of(&events)])
            .map(drop)
            .map_err(LogError::new)
    }
}

/// Hand `value` to the function `hear` finds. What it throws is dropped: whoever is handed
/// something only tells.
pub fn hand(hear: Handle, value: &Value) {
    if let Err(thrown) = call_with(hear, &[js_of(value)]) {
        drop(thrown);
    }
}

/// A listener the web page wrote: a function of each event it hears. What it throws is dropped:
/// a listener only tells.
pub fn listener(hear: Handle) -> impl Fn(&Event) + Send + Sync {
    move |event| hand(hear, &record::event(event))
}
