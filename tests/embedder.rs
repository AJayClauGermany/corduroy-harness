//! An agent that is not the coding agent, built from the core and the loop alone.
//!
//! **A prototype** (G5 and G22 in `docs/open-questions.md`; `docs/prototypes.md`, X10, says
//! what it found). The question it is for cannot be argued, only tried: is what the core
//! and the loop give enough to build a harness on, for work that is not the work the
//! shipped agent does? So this file builds one, a help desk, and takes nothing from
//! `corduroy-std`, no add-on and no shipped extension: its model, its log, its kernel, its
//! gate, its tools, its prompt and its loop are written here, against the public surface
//! and nothing else. It builds without the add-on host
//! (`--no-default-features --features tokio`).
//!
//! Each test is one thing a harness is expected to give. The tests named `as_it_stands_*`
//! are the other half: each one holds down something the surface does not give yet, so
//! that the day it does, the test fails and the entry in `docs/prototypes.md` is changed.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use corduroy_backends::{Backends, Cell, KERNELS, Kernel, KernelError, Kernels};
use corduroy_harness::core::call;
use corduroy_harness::core::{
    Context, Event, EventStream, GATES, Gates, Log, LogError, Message, PROMPTS, Part, PluginError,
    Prompts, Query, Role, SERVICES, Services, SessionId, TOOL_CALL, TOOLS, ToolCall, ToolError,
    ToolSpec, Tools, Verdict, plugin_fn, tool_fn,
};
use corduroy_harness::{
    Answer, End, Harness, HarnessError, Loop, MAIN, ModelReply, ModelRequest, OUTSIDE, Outside,
    Piece, Provider, ProviderError, ProviderErrorKind, Reports, Retry, Run, SESSIONS, Seen,
    StandardLoop, Status, Step, Usage,
};
use serde_json::{Value, json};

type Failure = Box<dyn std::error::Error>;

// ---------------------------------------------------------------------------------------
// The parts, each written against one trait.
// ---------------------------------------------------------------------------------------

/// A store for the log that is not a file: the commits, kept where a second harness can
/// be opened over them, which is all a restart is.
#[derive(Clone, Default)]
struct Memory {
    commits: Arc<Mutex<Vec<Vec<Event>>>>,
}

impl Log for Memory {
    fn commit(&mut self, batch: &[Event]) -> Result<(), LogError> {
        self.commits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(batch.to_vec());
        Ok(())
    }
}

impl Memory {
    /// The stream over what is stored, as a process that has just started would open it.
    fn open(&self) -> EventStream {
        let stored: Vec<Event> = self
            .commits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .flatten()
            .cloned()
            .collect();
        EventStream::load(stored).with_log(self.clone())
    }
}

/// A model: what it will answer, in order, and what it was asked. Written against
/// [`Provider`] here and not taken from `corduroy_harness::scripted`, since a provider is
/// the first thing an embedder writes.
#[derive(Default)]
struct Desk {
    replies: Mutex<VecDeque<Result<Message, ProviderError>>>,
    asked: Mutex<Vec<ModelRequest>>,
}

impl Desk {
    fn answering(replies: impl IntoIterator<Item = Message>) -> Arc<Self> {
        Self::replying(replies.into_iter().map(Ok))
    }

    fn replying(replies: impl IntoIterator<Item = Result<Message, ProviderError>>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(replies.into_iter().collect()),
            asked: Mutex::default(),
        })
    }

    fn asked(&self) -> Vec<ModelRequest> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl Provider for Desk {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelReply, ProviderError> {
        self.complete_reporting(request, &()).await
    }

    async fn complete_reporting(
        &self,
        request: &ModelRequest,
        reports: &dyn Reports,
    ) -> Result<ModelReply, ProviderError> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request.clone());
        let next = self
            .replies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        let message = next.unwrap_or_else(|| Err(ProviderError::new("nothing left to say")))?;
        // A word at a time, as a model that streams tells them.
        for word in message.text_content().split_inclusive(' ') {
            reports.piece(&Piece::Text(word.to_owned()));
        }
        Ok(ModelReply::new(message, Usage::new(Some(100), Some(20))))
    }
}

fn say(text: &str) -> Message {
    Message::assistant().text(text)
}

fn ask_for(id: &str, tool: &str, input: &Value) -> Message {
    Message::assistant().call(ToolCall::new(id, tool, input.to_string()))
}

/// A kernel that is not a shell: a ledger, whose cells are `credit <order> <amount>` and
/// `balance <order>`, and which keeps what was credited from one cell to the next.
#[derive(Default)]
struct Ledger {
    credited: Vec<(String, u64)>,
}

impl Kernel for Ledger {
    fn exec(&mut self, code: &str, _timeout: Duration) -> Result<Cell, KernelError> {
        let words: Vec<&str> = code.split_whitespace().collect();
        let (output, status) = match words.as_slice() {
            ["credit", order, amount] => match amount.parse() {
                Ok(amount) => {
                    self.credited.push(((*order).to_owned(), amount));
                    (format!("credited {amount} to {order}"), 0)
                }
                Err(_) => (format!("`{amount}` is not an amount"), 2),
            },
            ["balance", order] => {
                let total: u64 = self
                    .credited
                    .iter()
                    .filter(|(credited, _)| credited == order)
                    .map(|(_, amount)| amount)
                    .sum();
                (total.to_string(), 0)
            }
            _ => (format!("unknown cell `{code}`"), 2),
        };
        Ok(Cell {
            output,
            status,
            truncated: false,
        })
    }

    fn reset(&mut self) {
        self.credited.clear();
    }
}

fn field<'input>(input: &'input Value, name: &str) -> Result<&'input Value, ToolError> {
    input
        .get(name)
        .ok_or_else(|| ToolError::InvalidInput(format!("`{name}` is required")))
}

fn parsed(input: &str) -> Result<Value, ToolError> {
    serde_json::from_str(input).map_err(|error| ToolError::InvalidInput(error.to_string()))
}

/// One cell of the ledger, as a tool's result: what it wrote, or why it failed.
fn ledger(kernels: &Kernels, cell: &str) -> Result<String, ToolError> {
    let cell = kernels
        .exec("ledger", cell, Duration::from_secs(1))
        .map_err(|error| ToolError::Failed(error.to_string()))?;
    if cell.status == 0 {
        Ok(cell.output)
    } else {
        Err(ToolError::Failed(cell.output))
    }
}

/// `refund`: pay an amount back on an order.
fn refund(kernels: &Kernels, input: &str) -> Result<String, ToolError> {
    let input = parsed(input)?;
    let order = field(&input, "order")?.as_str().unwrap_or_default();
    let amount = field(&input, "amount")?;
    ledger(kernels, &format!("credit {order} {amount}"))
}

/// `refunded`: what was paid back on an order so far.
fn refunded(kernels: &Kernels, input: &str) -> Result<String, ToolError> {
    let input = parsed(input)?;
    let order = field(&input, "order")?.as_str().unwrap_or_default();
    ledger(kernels, &format!("balance {order}"))
}

/// `escalate`: hand a case to a session of its own, which the harness runs and waits for.
fn escalate(services: &Services, input: &str) -> Result<String, ToolError> {
    let task = json!({"task": field(&parsed(input)?, "case")?}).to_string();
    services
        .call("desk", SESSIONS, "start", &task)
        .map_err(|error| ToolError::Failed(error.to_string()))
}

/// The gate: a person is asked before more than fifty is paid back.
fn refunds_gate(point: &str, request: &str) -> Option<Verdict> {
    let request: Value = serde_json::from_str(request).ok()?;
    let large = request.get("tool")?.as_str()? == "refund"
        && request.get("input")?.get("amount")?.as_u64()? > 50;
    (point == TOOL_CALL && large)
        .then(|| Verdict::Ask("more than 50 is to be paid back".to_owned()))
}

const REFUND: &str = r#"{"type":"object","properties":{"order":{"type":"string"},"amount":{"type":"integer"}},"required":["order","amount"]}"#;
const ORDER: &str =
    r#"{"type":"object","properties":{"order":{"type":"string"}},"required":["order"]}"#;

/// The desk as one extension: a part of the prompt, a kernel, two tools over it, a tool
/// that hands a case to a session of its own, and a gate.
fn desk(ctx: &mut Context<'_>) -> Result<(), PluginError> {
    let prompt = || Some("Refunds above 50 need a person's yes.".to_owned());
    ctx.injected::<Prompts>(PROMPTS)?
        .register(ctx, "desk", Arc::new(prompt))?;

    let kernels = ctx.injected::<Kernels>(KERNELS)?;
    kernels.register(ctx, "ledger", Arc::new(Mutex::new(Ledger::default())))?;

    let tools = ctx.injected::<Tools>(TOOLS)?;
    let spec = ToolSpec::new("refund", "Pay an amount back on an order.", REFUND);
    let on = Arc::clone(&kernels);
    let tool = tool_fn(spec, move |input| refund(&on, input));
    tools.register(ctx, "refund", Arc::new(tool))?;

    let spec = ToolSpec::new("refunded", "What was paid back on an order.", ORDER)
        .read_only(true)
        .replay_safe(true);
    let tool = tool_fn(spec, move |input| refunded(&kernels, input));
    tools.register(ctx, "refunded", Arc::new(tool))?;

    let services = ctx.injected::<Services>(SERVICES)?;
    let spec = ToolSpec::new(
        "escalate",
        "Hand a case to a specialist.",
        r#"{"type":"object"}"#,
    );
    let tool = tool_fn(spec, move |input| escalate(&services, input));
    tools.register(ctx, "escalate", Arc::new(tool))?;

    ctx.injected::<Gates>(GATES)?
        .register(ctx, "desk-refunds", Arc::new(refunds_gate))?;
    Ok(())
}

/// A help desk over `events`, asking `model`.
fn help_desk(events: EventStream, model: Arc<Desk>) -> Result<Harness, HarnessError> {
    let harness = Harness::resume(model, Arc::new(events))?
        .with_model("desk-1")
        .with_system_prompt("You answer customers of a shop.");
    harness.plugin(Backends::new());
    harness.plugin(plugin_fn(
        "desk",
        &[PROMPTS, KERNELS, TOOLS, SERVICES, GATES],
        desk,
    ));
    Ok(harness)
}

/// Work until the run is asked to stop, looking now and then.
fn wait_on_the_line() -> &'static str {
    while !call::stopping() {
        std::thread::sleep(Duration::from_millis(5));
    }
    "hung up"
}

/// An extension with `hold`, a tool that works until its run is asked to stop.
fn hold(ctx: &mut Context<'_>) -> Result<(), PluginError> {
    let spec = ToolSpec::new("hold", "Wait on the line.", r#"{"type":"object"}"#);
    let tool = Arc::new(tool_fn(spec, |_| Ok(wait_on_the_line())));
    ctx.injected::<Tools>(TOOLS)?.register(ctx, "hold", tool)?;
    Ok(())
}

/// Wait until a tool call of `session` has begun.
async fn until_a_tool_runs(harness: &Harness, session: &SessionId) -> Result<(), Failure> {
    while !topics(harness.events(), session).contains(&"tool/start".to_owned()) {
        tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_millis(5))).await?;
    }
    Ok(())
}

fn main_session() -> SessionId {
    SessionId::new(MAIN)
}

fn topics(events: &EventStream, session: &SessionId) -> Vec<String> {
    events
        .read(&Query::all().session(session.clone()))
        .unwrap()
        .into_iter()
        .map(|event| event.topic)
        .collect()
}

// ---------------------------------------------------------------------------------------
// What a harness is expected to give, each built from the parts above.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_model_of_ones_own_works_through_tools_a_kernel_and_the_prompt() {
    let model = Desk::answering([
        ask_for("c1", "refund", &json!({"order": "A7", "amount": 20})),
        ask_for("c2", "refunded", &json!({"order": "A7"})),
        say("20 was paid back on A7."),
    ]);
    let harness = help_desk(EventStream::new(), Arc::clone(&model)).unwrap();

    let outcome = harness.run("please refund 20 on order A7").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "20 was paid back on A7.".into()
        }
    );
    let asked = model.asked();
    let first = asked.first().expect("the model was not asked");
    // The host's prompt and the extension's part, and the extension's tools.
    assert!(first.system.contains("You answer customers"));
    assert!(first.system.contains("need a person's yes"));
    assert_eq!(first.model, "desk-1");
    let offered: Vec<&str> = first.tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(offered, ["escalate", "refund", "refunded"]);
    // The kernel kept what the first call did for the second.
    let last = asked.last().expect("the model was not asked");
    let results: Vec<String> = last
        .messages
        .iter()
        .flat_map(Message::tool_results)
        .map(|result| result.output.to_text())
        .collect();
    assert_eq!(results, ["credited 20 to A7", "20"]);
}

#[tokio::test]
async fn a_tool_that_fails_is_told_to_the_model_and_the_run_goes_on() {
    let model = Desk::answering([
        ask_for("c1", "refund", &json!({"order": "A7"})),
        say("I need the amount."),
    ]);
    let harness = help_desk(EventStream::new(), Arc::clone(&model)).unwrap();

    let outcome = harness.run("refund A7").await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    let asked = model.asked();
    let told = asked
        .last()
        .and_then(|request| request.messages.last())
        .and_then(|message| message.tool_results().next().cloned())
        .expect("the model was not told of the failure");
    assert!(!told.ok);
    assert!(told.output.to_text().contains("`amount` is required"));
}

#[tokio::test]
async fn a_person_is_asked_before_money_moves_and_the_wait_outlives_the_process() {
    let store = Memory::default();
    let model = Desk::answering([ask_for(
        "c1",
        "refund",
        &json!({"order": "B2", "amount": 400}),
    )]);
    let first = help_desk(store.open(), model).unwrap();

    let outcome = first.run("refund 400 on B2").await.unwrap();
    let Status::Waiting { asks, .. } = outcome.status else {
        panic!("the run did not wait: {}", outcome.status);
    };
    let ask = asks.first().expect("nothing was asked");
    assert_eq!(
        (ask.tool.as_str(), ask.gate.as_str()),
        ("refund", "desk-refunds")
    );
    // All a crash leaves is the store.
    drop(first);

    let model = Desk::answering([say("400 was paid back on B2.")]);
    let second = help_desk(store.open(), Arc::clone(&model)).unwrap();
    let outcome = second
        .answer(&main_session(), &ask.call, Answer::Allow)
        .await
        .unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    let told = model.asked();
    let result = told
        .first()
        .and_then(|request| request.messages.last())
        .and_then(|message| message.tool_results().next().cloned())
        .expect("the call was not run");
    assert_eq!(result.output.to_text(), "credited 400 to B2");
}

#[tokio::test]
async fn a_refusal_reaches_the_model_in_the_persons_words() {
    let model = Desk::answering([
        ask_for("c1", "refund", &json!({"order": "B2", "amount": 400})),
        say("I have offered a voucher."),
    ]);
    let harness = help_desk(EventStream::new(), Arc::clone(&model)).unwrap();
    harness.run("refund 400 on B2").await.unwrap();

    let outcome = harness
        .answer(
            &main_session(),
            "c1",
            Answer::Deny("offer a voucher instead".to_owned()),
        )
        .await
        .unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    let asked = model.asked();
    let last = asked.last().expect("the model was not asked again");
    let mut heard = String::new();
    for message in &last.messages {
        heard.push_str(&message.text_content());
        for result in message.tool_results() {
            heard.push_str(&result.output.to_text());
        }
    }
    assert!(heard.contains("offer a voucher instead"), "{heard}");
}

#[tokio::test]
async fn a_run_cut_short_is_picked_up_from_the_store() {
    let store = Memory::default();
    let model = Desk::answering([ask_for("c1", "refunded", &json!({"order": "A7"}))]);
    let first = help_desk(store.open(), model).unwrap();
    // The process ends when the model fails to answer the second request: the run is
    // recorded as failed, and a later run goes on from what it left.
    let outcome = first.run("what was refunded on A7?").await.unwrap();
    assert!(matches!(outcome.status, Status::Failed { .. }));
    drop(first);

    let model = Desk::answering([say("Nothing yet.")]);
    let second = help_desk(store.open(), Arc::clone(&model)).unwrap();
    let outcome = second.run("and now?").await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    // The second process's model was sent the first's question, call and result.
    let asked = model.asked();
    let sent = asked.first().expect("the model was not asked");
    // (The result and the new question are both the user's, and are sent as one message.)
    assert_eq!(sent.messages.len(), 3);
    assert!(
        sent.messages
            .iter()
            .any(|message| message.tool_results().next().is_some())
    );
}

#[tokio::test]
async fn a_step_at_a_time_is_stored_and_a_new_process_finishes_the_run() {
    let store = Memory::default();
    let model = Desk::answering([ask_for(
        "c1",
        "refund",
        &json!({"order": "A7", "amount": 5}),
    )]);
    let first = help_desk(store.open(), model).unwrap();
    let session = main_session();
    first
        .journal(&session)
        .unwrap()
        .record(&Message::user().text("refund 5 on A7"))
        .unwrap();
    // The model asks for the call, and the process ends before it is made.
    first.step(&session).await.unwrap();
    drop(first);

    let model = Desk::answering([say("Done.")]);
    let second = help_desk(store.open(), Arc::clone(&model)).unwrap();
    let outcome = second.continue_run(&session).await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    let ran: Vec<String> = topics(second.events(), &session)
        .into_iter()
        .filter(|topic| topic.starts_with("tool/"))
        .collect();
    assert_eq!(ran, ["tool/call", "tool/start", "tool/result"]);
}

#[tokio::test]
async fn a_case_is_handed_to_a_session_of_its_own() {
    let model = Desk::answering([
        ask_for(
            "c1",
            "escalate",
            &json!({"case": "order C3 arrived broken"}),
        ),
        // The child session's answer, then the parent's.
        say("Send a replacement."),
        say("A replacement is on its way."),
    ]);
    let harness = help_desk(EventStream::new(), Arc::clone(&model)).unwrap();

    let outcome = harness.run("my order C3 arrived broken").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "A replacement is on its way.".into()
        }
    );
    let sessions: Vec<String> = harness
        .session_list()
        .into_iter()
        .map(|info| info.id.to_string())
        .collect();
    assert_eq!(sessions, ["main", "main/1"]);
    let asked = model.asked();
    let child = asked
        .get(1)
        .expect("the child session's model was not asked");
    assert_eq!(child.messages.len(), 1);
    // As it stands: the child is asked with the parent's prompt, model and tools. A session
    // started with its own is decided and not built.
    assert_eq!(
        child.system,
        asked
            .first()
            .map(|first| first.system.clone())
            .unwrap_or_default()
    );
    assert_eq!(child.tools.len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_is_stopped_from_outside_and_kept_to_its_turns() {
    let model = Desk::answering([
        ask_for("c1", "hold", &json!({})),
        ask_for("c2", "refunded", &json!({"order": "A7"})),
        ask_for("c3", "refunded", &json!({"order": "A7"})),
    ]);
    let harness = Arc::new(
        help_desk(EventStream::new(), model)
            .unwrap()
            .with_max_turns(2),
    );
    harness.plugin(plugin_fn("hold", &[TOOLS], hold));
    let session = main_session();

    let running = Arc::clone(&harness);
    let run = tokio::spawn(async move { running.run("hold the line").await });
    until_a_tool_runs(&harness, &session).await.unwrap();
    assert!(harness.stop(&session).unwrap());
    assert_eq!(run.await.unwrap().unwrap().status, Status::Stopped);

    // The next run asks the model twice, and that is all it may.
    let outcome = harness.run("what was refunded?").await.unwrap();
    assert_eq!(outcome.status, Status::TurnLimitReached);
}

#[tokio::test]
async fn what_the_model_writes_is_watched_while_it_writes() {
    let model = Desk::answering([say("One moment please.")]);
    let harness = help_desk(EventStream::new(), model).unwrap();
    let watch = harness.watch(None);

    harness.run("hello").await.unwrap();

    let written: String = watch
        .take()
        .into_iter()
        .filter_map(|shown| match shown.seen {
            Seen::Piece(Piece::Text(text)) => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(written, "One moment please.");
}

#[tokio::test]
async fn an_extension_taken_out_takes_what_it_gave() {
    let model = Desk::answering([say("Hello."), say("Hello again.")]);
    let provider: Arc<dyn Provider> = Arc::<Desk>::clone(&model);
    let harness = Harness::resume(provider, Arc::new(EventStream::new())).unwrap();
    let backends = Backends::new();
    harness.plugin(backends.clone());
    let id = harness.plugin(plugin_fn(
        "desk",
        &[PROMPTS, KERNELS, TOOLS, SERVICES, GATES],
        desk,
    ));
    harness.run("hello").await.unwrap();

    harness.with_app(|app| app.dispose(id)).unwrap();
    harness.run("hello").await.unwrap();

    let asked = model.asked();
    let tools: Vec<usize> = asked.iter().map(|request| request.tools.len()).collect();
    assert_eq!(tools, [3, 0]);
    assert_eq!(harness.gates().names(), Vec::<String>::new());
    assert_eq!(backends.kernels().names(), Vec::<String>::new());
}

/// A loop of the desk's own: the standard one, but an answer that names no order is sent
/// back to the model once before the run may end.
struct NamesTheOrder;

#[async_trait]
impl Loop for NamesTheOrder {
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
        let step = StandardLoop.step(run).await?;
        let session = run.session();
        let sent_back = session
            .turn()
            .iter()
            .any(|message| message.text_content().starts_with("Name the order"));
        let vague = session
            .answer()
            .is_some_and(|answer| !answer.contains("order"));
        if step == Step::End(End::Finished) && vague && !sent_back {
            run.journal()
                .record(&Message::user().text("Name the order your answer is about."))?;
            return Ok(Step::Applied("names-the-order".to_owned()));
        }
        Ok(step)
    }
}

#[tokio::test]
async fn a_loop_of_ones_own_sends_an_answer_back_before_the_run_ends() {
    let model = Desk::answering([say("It was refunded."), say("order A7 was refunded.")]);
    let harness = help_desk(EventStream::new(), Arc::clone(&model))
        .unwrap()
        .with_loop("desk");
    harness
        .loops()
        .insert("desk", Arc::new(NamesTheOrder))
        .unwrap();

    let outcome = harness.run("was it refunded?").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "order A7 was refunded.".into()
        }
    );
    // As it stands: what the loop said is recorded as the person's. Nothing in the record
    // tells the two messages of the user apart. Decided since, and not built: a message's
    // source is to say who spoke.
    let said: Vec<(String, String)> = harness
        .events()
        .read(&Query::all().session(main_session()))
        .unwrap()
        .into_iter()
        .filter(|event| event.topic == "message")
        .filter_map(|event| {
            let payload: Value = serde_json::from_str(&event.payload).ok().unwrap();
            (payload.get("role").unwrap().as_str()? == "user").then(|| event.source.to_string())
        })
        .zip(["the person", "the loop"].map(str::to_owned))
        .collect();
    assert_eq!(
        said,
        [
            ("user".to_owned(), "the person".to_owned()),
            ("user".to_owned(), "the loop".to_owned())
        ]
    );
}

/// A provider made of two: when the first cannot be reached or is over its rate, the
/// second is asked, and the harness is told.
struct Fallback {
    first: Arc<dyn Provider>,
    second: Arc<dyn Provider>,
    second_model: String,
}

#[async_trait]
impl Provider for Fallback {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelReply, ProviderError> {
        self.complete_reporting(request, &()).await
    }

    async fn complete_reporting(
        &self,
        request: &ModelRequest,
        reports: &dyn Reports,
    ) -> Result<ModelReply, ProviderError> {
        let error = match self.first.complete_reporting(request, reports).await {
            Ok(reply) => return Ok(reply),
            Err(error) => error,
        };
        if !matches!(
            error.kind(),
            ProviderErrorKind::RateLimit | ProviderErrorKind::Unreachable
        ) {
            return Err(error);
        }
        reports.retry(&Retry::new(1, error, Duration::ZERO).by("fallback"));
        let mut request = request.clone();
        request.model.clone_from(&self.second_model);
        // The reply says which model wrote it, so the record does not name the one asked.
        let reply = self.second.complete_reporting(&request, reports).await?;
        Ok(reply.answered_by(self.second_model.clone()))
    }
}

#[tokio::test]
async fn a_second_model_answers_when_the_first_cannot() {
    let first = Desk::replying([Err(
        ProviderError::new("too many requests").of(ProviderErrorKind::RateLimit)
    )]);
    let second = Desk::answering([say("Hello from the second.")]);
    let both = Fallback {
        first,
        second: Arc::<Desk>::clone(&second),
        second_model: "desk-small".to_owned(),
    };
    let harness = Harness::resume(Arc::new(both), Arc::new(EventStream::new()))
        .unwrap()
        .with_model("desk-1");

    let outcome = harness.run("hello").await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    assert_eq!(
        second.asked().first().map(|request| request.model.clone()),
        Some("desk-small".to_owned())
    );
    let events = harness
        .events()
        .read(&Query::all().session(main_session()))
        .unwrap();
    let retry = events
        .iter()
        .find(|event| event.topic == "model/retry")
        .expect("the retry was not recorded");
    assert!(
        retry.payload.contains(r#""by":"fallback""#),
        "{}",
        retry.payload
    );
    // The record names the model that answered, because the reply said which it was
    // (`ModelReply::answered_by`): the request went out for `desk-1`.
    let usage = events
        .iter()
        .find(|event| event.topic == "usage")
        .expect("no usage was recorded");
    assert!(
        usage.payload.contains(r#""model":"desk-small""#),
        "{}",
        usage.payload
    );
}

/// One span of a trace: something that began and ended, in a session.
#[derive(Debug, PartialEq, Eq)]
struct Span {
    session: String,
    what: String,
    millis: u64,
}

/// The spans `events` hold: a model request from its `model/request` to its `usage`, a tool
/// call from its `tool/start` to its `tool/result`, and a run from its first message to
/// its `run/end`. Written as a trace exporter would be: from events and nothing else.
fn spans(events: &[Event]) -> Vec<Span> {
    let mut open: Vec<(String, String, u64)> = Vec::new();
    let mut spans = Vec::new();
    let mut close = |open: &mut Vec<(String, String, u64)>, session: &str, kind: &str, time| {
        let found = open
            .iter()
            .rposition(|(of, what, _)| of == session && what.starts_with(kind));
        if let Some(position) = found {
            let (session, what, began) = open.remove(position);
            spans.push(Span {
                session,
                what,
                millis: time - began,
            });
        }
    };
    for event in events {
        let Some(session) = event.session.as_ref().map(ToString::to_string) else {
            continue;
        };
        let payload: Value = serde_json::from_str(&event.payload).unwrap_or_default();
        let named = |key: &str| payload.get(key).and_then(Value::as_str).unwrap_or("?");
        let running = open
            .iter()
            .any(|(of, what, _)| of == &session && what == "run");
        match event.topic.as_str() {
            "message" if !running => open.push((session, "run".to_owned(), event.time)),
            "model/request" => {
                open.push((session, format!("model {}", named("model")), event.time));
            }
            "tool/start" => open.push((session, format!("tool {}", named("id")), event.time)),
            "usage" => close(&mut open, &session, "model", event.time),
            "tool/result" => close(&mut open, &session, "tool", event.time),
            "run/end" => close(&mut open, &session, "run", event.time),
            _ => {}
        }
    }
    spans
}

#[tokio::test]
async fn a_trace_is_built_from_the_events_alone() {
    let model = Desk::answering([
        ask_for("c1", "refund", &json!({"order": "A7", "amount": 20})),
        say("Done."),
    ]);
    // A clock that moves ten milliseconds at each commit, so the spans can be checked.
    let now = Arc::new(AtomicU64::new(1_000));
    let ticking = Arc::clone(&now);
    let events = EventStream::new().with_clock(move || ticking.fetch_add(10, Ordering::SeqCst));
    let harness = help_desk(events, model).unwrap();
    // Heard as they are committed, as an exporter would hear them.
    let heard = Arc::new(Mutex::new(Vec::new()));
    let hearing = Arc::clone(&heard);
    harness.events().subscribe("*", move |event| {
        hearing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event.clone());
    });

    harness.run("refund 20 on A7").await.unwrap();

    let trace = spans(&heard.lock().unwrap_or_else(PoisonError::into_inner));
    let whats: Vec<&str> = trace.iter().map(|span| span.what.as_str()).collect();
    assert_eq!(whats, ["model desk-1", "tool c1", "model desk-1", "run"]);
    // As it stands: a span is as long as from one commit to another. An event holds the
    // time it was stored and no duration, so what a tool took and what storing took are
    // one figure (G22).
    assert!(
        trace
            .iter()
            .all(|span| span.millis >= 10 && span.millis % 10 == 0)
    );
}

// ---------------------------------------------------------------------------------------
// What the surface does not give yet. Each test holds one down as it stands.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn as_it_stands_a_tools_input_is_not_held_to_its_schema() {
    // The schema says `amount` is an integer. The model sends text, and the tool is run
    // with it: checking is each tool's own (B25).
    let model = Desk::answering([
        ask_for("c1", "refund", &json!({"order": "A7", "amount": "a lot"})),
        say("Sorry."),
    ]);
    let harness = help_desk(EventStream::new(), Arc::clone(&model)).unwrap();

    harness.run("refund a lot").await.unwrap();

    let started = topics(harness.events(), &main_session()).contains(&"tool/start".to_owned());
    assert!(
        started,
        "the harness refused the call before the tool saw it"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn as_it_stands_nothing_ends_a_tool_that_does_not_look() {
    let model = Desk::answering([ask_for("c1", "deaf", &json!({})), say("Back.")]);
    let harness = help_desk(EventStream::new(), model)
        .unwrap()
        .with_time_limit(Duration::from_millis(20));
    harness.plugin(plugin_fn("deaf", &[TOOLS], |ctx| {
        let deaf = tool_fn(
            ToolSpec::new("deaf", "Work without looking up.", r#"{"type":"object"}"#),
            |_| {
                std::thread::sleep(Duration::from_millis(200));
                Ok("finished anyway")
            },
        );
        ctx.injected::<Tools>(TOOLS)
            .unwrap()
            .register(ctx, "deaf", Arc::new(deaf))
            .unwrap();
        Ok(())
    }));

    let began = Instant::now();
    let outcome = harness.run("work").await.unwrap();

    // The run's time was up after 20 ms. It ended when the tool chose to return, ten
    // times later. The run's limit is checked between steps and no separate tool
    // deadline was configured (G15).
    assert_eq!(outcome.status, Status::TimeLimitReached);
    assert!(began.elapsed() >= Duration::from_millis(200));
}

#[tokio::test]
async fn as_it_stands_a_picture_reaches_the_model_only_by_the_journal() {
    // `run_in` takes text. A message with a picture can be recorded on the session's
    // journal and the run taken on, which is the route a front end's message takes and not
    // one made for this (G13).
    let model = Desk::answering([say("That is a torn box.")]);
    let harness = help_desk(EventStream::new(), Arc::clone(&model)).unwrap();
    let session = main_session();
    let picture = Part::Image {
        mime_type: "image/png".to_owned(),
        data: vec![0x89, 0x50, 0x4e, 0x47],
    };

    harness
        .journal(&session)
        .unwrap()
        .record(&Message::user().text("what is this?").with(picture.clone()))
        .unwrap();
    let outcome = harness.take_on(&session).await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    let asked = model.asked();
    let sent = asked
        .first()
        .and_then(|request| request.messages.first())
        .expect("the model was not asked");
    assert_eq!(sent.role, Role::User);
    assert!(sent.parts.contains(&picture));
}

#[tokio::test(flavor = "multi_thread")]
async fn as_it_stands_a_working_session_cannot_be_told_anything() {
    let model = Desk::answering([ask_for("c1", "hold", &json!({})), say("Back.")]);
    let harness = Arc::new(help_desk(EventStream::new(), model).unwrap());
    harness.takes_messages(true);
    // An extension is handed `Outside` by name, as a front end is.
    let outside: Arc<Mutex<Option<Arc<Outside>>>> = Arc::default();
    let handed = Arc::clone(&outside);
    harness.plugin(plugin_fn("front", &[TOOLS, OUTSIDE], move |ctx| {
        *handed.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(ctx.injected::<Outside>(OUTSIDE).unwrap());
        hold(ctx)
    }));
    let outside = outside
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .expect("the extension was not handed `Outside`");
    let session = main_session();

    let running = Arc::clone(&harness);
    let run = tokio::spawn(async move { running.run("hold the line").await });
    until_a_tool_runs(&harness, &session).await.unwrap();
    // A person who sees the agent going the wrong way can stop it, and cannot tell it so:
    // a message for a session that is working is refused, not kept for its next step.
    let told = outside.say("front", &session, "never mind, cancel that");
    assert!(matches!(told, Err(HarnessError::Unfinished(_))), "{told:?}");

    harness.stop(&session).unwrap();
    run.await.unwrap().unwrap();
}

#[tokio::test]
async fn the_loops_model_is_one_an_extension_can_ask() {
    // There is one registry of models: a provider the host hands the harness is there, as
    // `default`, and an extension asks it as `default/<model>`, as it asks any other.
    let harness = help_desk(EventStream::new(), Desk::answering([say("Open at nine.")])).unwrap();
    assert_eq!(harness.models().names(), ["default"]);

    let models = Arc::clone(harness.models());
    let reply = tokio::task::spawn_blocking(move || {
        let request = ModelRequest::new(
            "default/desk-1",
            "",
            vec![Message::new(Role::User).text("When?")],
        );
        models.complete(request, Duration::from_secs(5))
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(reply.message.text_content(), "Open at nine.");
}
