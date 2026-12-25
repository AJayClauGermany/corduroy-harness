//! Layers, the one way to take part in a step. What each point holds, what a layer can and
//! cannot do there, and how a layer lets other plugins take part in what it does without
//! knowing them.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use corduroy_harness::core::{
    CallError, EventStream, GATES, Gates, Message, ModelReply, ModelRequest, PROMPTS, Plugin,
    Prompts, Query, SERVICES, Service, Services, SessionId, TOOLS, ToolResult, ToolSpec, Tools,
    Usage, Verdict, plugin_fn, tool_fn,
};
use corduroy_harness::{
    Due, Effect, Harness, HarnessError, LAYERS, Layer, Layers, Loop, MAIN, Provider, ProviderError,
    Run, StandardLoop, Status, Step, Taken,
};
use corduroy_scripted::{ScriptedProvider, call, say};
use serde_json::{Value, json};

type Trace = Arc<Mutex<Vec<String>>>;

fn note(trace: &Trace, what: impl Into<String>) {
    trace
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(what.into());
}

fn noted(trace: &Trace) -> Vec<String> {
    trace.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// A layer made of a function that needs only what is due.
struct At<F>(F);

#[async_trait]
impl<F> Layer for At<F>
where
    F: Fn(&Run<'_>, &Due) -> Taken + Send + Sync,
{
    async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        Ok((self.0)(run, due))
    }
}

/// A harness whose model says `replies`, with a tool `look` and a gate that notes each call
/// it is asked about in `trace` and has nothing against it.
fn harness(replies: Vec<Message>, trace: &Trace) -> Result<Harness, HarnessError> {
    let harness = Harness::new(Arc::new(ScriptedProvider::new(replies)))?;
    let trace = Arc::clone(trace);
    harness.plugin(plugin_fn("desk", &[TOOLS, GATES], move |ctx| {
        let spec = ToolSpec::new("look", "Look.", r#"{"type":"object"}"#);
        ctx.injected::<Tools>(TOOLS)?.register(
            ctx,
            "look",
            Arc::new(tool_fn(spec, |_| Ok("seen"))),
        )?;
        let asked = Arc::clone(&trace);
        ctx.injected::<Gates>(GATES)?.register(
            ctx,
            "desk/gate",
            Arc::new(move |point: &str, _: &str| {
                note(&asked, format!("gate {point}"));
                None
            }),
        )?;
        Ok(())
    }));
    Ok(harness)
}

/// The payload of each event of `topic`.
fn recorded(harness: &Harness, topic: &str) -> Vec<Value> {
    harness
        .events()
        .read(&Query::all().topics(topic))
        .unwrap_or_default()
        .iter()
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .collect()
}

fn finished(answer: &str) -> Status {
    Status::Finished {
        answer: answer.to_owned(),
    }
}

/// The name of a point.
const fn point(due: &Due) -> &'static str {
    match due {
        Due::Gate(_) => "Gate",
        Due::Calls(_) => "Calls",
        Due::Wait => "Wait",
        Due::End(_) => "End",
        Due::Shape(_) => "Shape",
        Due::Ask(_) => "Ask",
        Due::Keep { .. } => "Keep",
        _ => "a point there was not",
    }
}

#[tokio::test]
async fn every_layer_is_asked_at_every_point_in_name_order_with_the_gates_between() {
    let trace: Trace = Arc::default();
    let harness = harness(vec![call("c1", "look", &json!({})), say("Seen.")], &trace).unwrap();
    for name in ["b", "a"] {
        let trace = Arc::clone(&trace);
        let layer = At(move |_: &Run<'_>, due: &Due| {
            note(&trace, format!("{name} {}", point(due)));
            Taken::Left
        });
        harness.layers().insert(name, Arc::new(layer)).unwrap();
    }

    let outcome = harness.run("look").await.unwrap();

    assert_eq!(outcome.status, finished("Seen."));
    let asks = ["a Shape", "b Shape", "a Ask", "b Ask", "a Keep", "b Keep"];
    let calls = ["a Gate", "b Gate", "gate tool/call", "a Calls", "b Calls"];
    let expected: Vec<&str> = asks
        .iter()
        .chain(&calls)
        .chain(&asks)
        .chain(&["a End", "b End"])
        .copied()
        .collect();
    assert_eq!(noted(&trace), expected);
}

#[tokio::test]
async fn a_layer_answers_a_call_itself_before_a_gate_is_asked() {
    let trace: Trace = Arc::default();
    let harness = harness(
        vec![call("c1", "look", &json!({})), say("I will not.")],
        &trace,
    )
    .unwrap();
    let refuses = At(|_: &Run<'_>, due: &Due| match due {
        Due::Gate(calls) => Taken::Record(
            calls
                .iter()
                .map(|call| ToolResult::new(call.id.clone(), false, "not today"))
                .map(|result| Effect::from(Message::user().result(result)))
                .collect(),
        ),
        _ => Taken::Left,
    });
    harness
        .layers()
        .insert("refuses", Arc::new(refuses))
        .unwrap();

    let outcome = harness.run("look").await.unwrap();

    assert_eq!(outcome.status, finished("I will not."));
    assert_eq!(noted(&trace), Vec::<String>::new());
    assert_eq!(recorded(&harness, "tool/start"), Vec::<Value>::new());
}

/// A layer that sets aside an answer holding `word`, and tells the model why.
fn never_says(name: &'static str, word: &'static str) -> impl Layer {
    At(move |run: &Run<'_>, due: &Due| match due {
        Due::Keep { reply, .. } if reply.message.text_content().contains(word) => {
            Taken::Record(Effect::aside(reply.clone(), name, &format!("no `{word}`")))
        }
        Due::Shape(shaped) => {
            let session = run.session();
            let mut request = shaped.request.clone();
            for aside in session.asides().iter().filter(|aside| aside.by == name) {
                request.messages.push(Message::user().text(&aside.why));
            }
            Taken::Changed(request)
        }
        _ => Taken::Left,
    })
}

#[tokio::test]
async fn two_checks_that_do_not_know_each_other_both_see_every_answer() {
    let model = Arc::new(ScriptedProvider::new([
        say("a cat"),
        say("a dog"),
        say("a cat and a dog"),
        say("a bird"),
    ]));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model)).unwrap();
    for (name, word) in [("no-cats", "cat"), ("no-dogs", "dog")] {
        harness
            .layers()
            .insert(name, Arc::new(never_says(name, word)))
            .unwrap();
    }

    let outcome = harness.run("name an animal").await.unwrap();

    assert_eq!(outcome.status, finished("a bird"));
    let by: Vec<Value> = recorded(&harness, "model/aside")
        .iter_mut()
        .map(|aside| aside["by"].take())
        .collect();
    assert_eq!(by, ["no-cats", "no-dogs", "no-cats"]);
    // Each says what it found wrong at the request after, and both do once both have.
    let sent: Vec<usize> = model
        .requests()
        .iter()
        .map(|request| request.messages)
        .collect();
    assert_eq!(sent, [1, 2, 3, 4]);
    // What was set aside is not the conversation, and is over once an answer is kept.
    assert_eq!(outcome.session.conversation().len(), 2);
    assert_eq!(outcome.session.asides(), []);
}

#[tokio::test]
async fn a_run_cut_short_after_an_answer_was_set_aside_goes_on_knowing_why() {
    let events = Arc::new(EventStream::new());
    let model = Arc::new(ScriptedProvider::new([say("a cat")]));
    let first = Harness::resume(model, Arc::clone(&events)).unwrap();
    first
        .layers()
        .insert("no-cats", Arc::new(never_says("no-cats", "cat")))
        .unwrap();
    first.layers().insert("z-crash", Arc::new(Crashes)).unwrap();
    assert!(first.run("name an animal").await.is_err());
    drop(first);

    let stored = events.read(&Query::all()).unwrap();
    let model = Arc::new(ScriptedProvider::new([say("a bird")]));
    let again = Harness::resume(
        Arc::<ScriptedProvider>::clone(&model),
        Arc::new(EventStream::load(stored)),
    )
    .unwrap();
    again
        .layers()
        .insert("no-cats", Arc::new(never_says("no-cats", "cat")))
        .unwrap();
    let outcome = again.continue_run(&SessionId::new(MAIN)).await.unwrap();

    assert_eq!(outcome.status, finished("a bird"));
    // The note is there, though the layer that sends it is another one.
    assert_eq!(model.requests()[0].messages, 2);
}

/// A model that always says the word no layer lets it say, at a cost of ten tokens written.
#[derive(Default)]
struct Costly {
    asked: AtomicUsize,
}

#[async_trait]
impl Provider for Costly {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelReply, ProviderError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Ok(ModelReply::new(
            say("a cat"),
            Usage::new(Some(10), Some(10)),
        ))
    }
}

#[tokio::test]
async fn what_an_answer_set_aside_wrote_counts_toward_what_the_model_may_write() {
    let model = Arc::new(Costly::default());
    let harness = Harness::new(Arc::<Costly>::clone(&model))
        .unwrap()
        .with_output_limit(15);
    harness
        .layers()
        .insert("no-cats", Arc::new(never_says("no-cats", "cat")))
        .unwrap();

    let outcome = harness.run("name an animal").await.unwrap();

    // Two answers set aside wrote twenty tokens, past the fifteen the run may write: the
    // run ends there, and the model is not asked a third time.
    assert_eq!(outcome.status, Status::OutputLimitReached);
    assert_eq!(recorded(&harness, "model/aside").len(), 2);
    assert_eq!(model.asked.load(Ordering::SeqCst), 2);
    assert_eq!(outcome.session.conversation().len(), 1);
}

/// Breaks the run at the first request after an answer was set aside.
struct Crashes;

#[async_trait]
impl Layer for Crashes {
    async fn take(&self, run: &Run<'_>, _due: &Due) -> Result<Taken, HarnessError> {
        if run.session().asides().is_empty() {
            return Ok(Taken::Left);
        }
        Err(HarnessError::Run("the power went out".to_owned()))
    }
}

#[tokio::test]
async fn only_the_request_being_settled_can_be_changed() {
    let harness = harness(vec![say("Hello.")], &Arc::default()).unwrap();
    let late = At(|_: &Run<'_>, due: &Due| match due {
        Due::Ask(shaped) => Taken::Changed(shaped.request.clone()),
        _ => Taken::Left,
    });
    harness.layers().insert("late", Arc::new(late)).unwrap();

    let outcome = harness.run("hi").await.unwrap();

    let Status::Failed { reason, .. } = outcome.status else {
        panic!("{:?}", outcome.status);
    };
    assert!(reason.contains("the layer `late`"), "{reason}");
    assert_eq!(recorded(&harness, "model/request"), Vec::<Value>::new());
}

#[tokio::test]
async fn a_request_put_in_another_order_says_its_parts_no_longer() {
    let harness = harness(vec![say("Hello.")], &Arc::default()).unwrap();
    let trace: Trace = Arc::default();
    harness.plugin(plugin_fn("parts", &[PROMPTS], |ctx| {
        let prompts = ctx.injected::<Prompts>(PROMPTS)?;
        for (name, text) in [("one", "First."), ("two", "Second.")] {
            prompts.register(ctx, name, Arc::new(move || Some(text.to_owned())))?;
        }
        Ok(())
    }));
    let turned = At(|_: &Run<'_>, due: &Due| match due {
        Due::Shape(shaped) => {
            let mut parts = shaped.prompt.clone();
            parts.reverse();
            Taken::Changed(shaped.arranged(&parts))
        }
        _ => Taken::Left,
    });
    let seen = Arc::clone(&trace);
    let watches = At(move |_: &Run<'_>, due: &Due| {
        if let Due::Ask(shaped) = due {
            note(&seen, shaped.request.system.clone());
            note(&seen, format!("{} parts", shaped.prompt.len()));
        }
        Taken::Left
    });
    harness.layers().insert("turned", Arc::new(turned)).unwrap();
    harness
        .layers()
        .insert("watches", Arc::new(watches))
        .unwrap();
    let harness = harness.with_system_prompt("You are careful.");

    harness.run("hi").await.unwrap();

    assert_eq!(
        noted(&trace),
        ["You are careful.\n\nSecond.\n\nFirst.", "0 parts"]
    );
}

/// Takes its steps as the standard loop does, and counts them.
struct Counting(Trace);

#[async_trait]
impl Loop for Counting {
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
        note(&self.0, "step");
        StandardLoop.step(run).await
    }
}

#[tokio::test]
async fn a_loop_that_wraps_the_standard_one_has_its_layers_and_a_layer_leaves_with_its_plugin() {
    let trace: Trace = Arc::default();
    let harness = harness(vec![say("One."), say("Two.")], &Arc::default())
        .unwrap()
        .with_loop("counting");
    harness
        .loops()
        .insert("counting", Arc::new(Counting(Arc::clone(&trace))))
        .unwrap();
    let seen = Arc::clone(&trace);
    let plugged = harness.plugin(plugin_fn("watcher", &[LAYERS], move |ctx| {
        let seen = Arc::clone(&seen);
        let layer = At(move |_: &Run<'_>, due: &Due| {
            note(&seen, point(due));
            Taken::Left
        });
        ctx.injected::<Layers>(LAYERS)?
            .register(ctx, "watcher", Arc::new(layer))?;
        Ok(())
    }));

    harness.run("hi").await.unwrap();
    let with = noted(&trace);
    harness.app().dispose(plugged).unwrap();
    harness.run("hi again").await.unwrap();

    assert_eq!(with, ["step", "Shape", "Ask", "Keep", "step", "End"]);
    assert_eq!(noted(&trace)[with.len()..], ["step", "step"]);
}

// ---------------------------------------------------------------------------------------
// Being hooked into: a layer that others take part in, and that knows none of them.
// ---------------------------------------------------------------------------------------

/// Before a run ends, has the answer checked. Another plugin may say that it is not to be
/// (the decision point `checked/start`), another does the checking (the service `checks`),
/// and whoever wants to know hears of it (the event `checked/done`).
fn checked() -> impl Plugin {
    plugin_fn("checked", &[LAYERS, GATES], |ctx| {
        let gates = ctx.injected::<Gates>(GATES)?;
        gates.declare(ctx, "checked/start", "An answer is about to be checked.")?;
        let layer = Checked {
            gates,
            emitter: ctx.emitter(),
        };
        ctx.injected::<Layers>(LAYERS)?
            .register(ctx, "checked", Arc::new(layer))?;
        Ok(())
    })
}

struct Checked {
    gates: Arc<Gates>,
    emitter: corduroy_harness::core::Emitter,
}

#[async_trait]
impl Layer for Checked {
    async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        let session = run.session();
        let (Due::End(_), Some(answer)) = (due, session.answer()) else {
            return Ok(Taken::Left);
        };
        let question = json!({ "answer": answer });
        let decided = self.gates.decide("checked/start", &question.to_string());
        if decided.is_some_and(|decision| matches!(decision.verdict, Verdict::Deny(_))) {
            return Ok(Taken::Left);
        }
        let found = run
            .call_service("checked", "checks", "check", &question)
            .await
            .unwrap_or_default();
        self.emitter
            .emit_for(session.id(), "checked/done", found.to_string())
            .map_err(HarnessError::Log)?;
        let wrong = found.get("wrong").and_then(Value::as_str);
        Ok(wrong.map_or(Taken::Left, |wrong| {
            Taken::Record(vec![Effect::from(Message::user().text(wrong))])
        }))
    }
}

/// Wants every answer to end in a full stop.
struct Stops;

impl Service for Stops {
    fn call(&self, _caller: &str, _method: &str, payload: &str) -> Result<String, CallError> {
        let asked: Value = serde_json::from_str(payload).unwrap_or_default();
        let stops = asked["answer"]
            .as_str()
            .is_some_and(|answer| answer.ends_with('.'));
        let found = if stops {
            json!({})
        } else {
            json!({"wrong": "End with a full stop."})
        };
        Ok(found.to_string())
    }
}

#[tokio::test]
async fn others_take_part_in_what_a_layer_does_without_it_knowing_them() {
    let replies = || vec![say("Done"), say("Done.")];
    let heard: Trace = Arc::default();
    let harness = harness(replies(), &Arc::default()).unwrap();
    harness.plugin(checked());
    // Nobody checks: the layer says so and lets the run end.
    let outcome = harness.run("do it").await.unwrap();
    assert_eq!(outcome.status, finished("Done"));

    // A plugin that checks, one that listens, each by the name and no more.
    harness.plugin(plugin_fn("stops", &[SERVICES], |ctx| {
        ctx.injected::<Services>(SERVICES)?
            .register(ctx, "checks", Arc::new(Stops))?;
        Ok(())
    }));
    let trace = Arc::clone(&heard);
    harness.plugin(plugin_fn("listener", &[], move |ctx| {
        let trace = Arc::clone(&trace);
        ctx.on(
            "checked/done",
            move |event: &corduroy_harness::core::Event| {
                note(&trace, event.payload.clone());
            },
        );
        Ok(())
    }));
    let model = Arc::new(ScriptedProvider::new(replies()));
    let provider: Arc<dyn corduroy_harness::Provider> = model;
    harness
        .models()
        .insert("again", corduroy_harness::as_model(provider))
        .unwrap();
    let harness = harness.with_provider("again");
    let outcome = harness.run("do it again").await.unwrap();
    assert_eq!(outcome.status, finished("Done."));
    assert_eq!(
        noted(&heard),
        [r#"{"wrong":"End with a full stop."}"#, "{}"]
    );

    // And one that says this is not the time.
    harness.plugin(plugin_fn("not-now", &[GATES], |ctx| {
        ctx.injected::<Gates>(GATES)?.register(
            ctx,
            "not-now",
            Arc::new(|point: &str, _: &str| match point {
                "checked/start" => Some(Verdict::Deny("not now".to_owned())),
                _ => None,
            }),
        )?;
        Ok(())
    }));
    let model: Arc<dyn corduroy_harness::Provider> = Arc::new(ScriptedProvider::new(replies()));
    harness
        .models()
        .insert("third", corduroy_harness::as_model(model))
        .unwrap();
    let harness = harness.with_provider("third");
    let outcome = harness.run("once more").await.unwrap();
    assert_eq!(outcome.status, finished("Done"));
    assert_eq!(noted(&heard).len(), 2);
}

/// Sends the request itself, where the step would.
struct Asks;

#[async_trait]
impl Layer for Asks {
    async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        match due {
            Due::Ask(shaped) => Ok(Taken::Step(run.ask_shaped(shaped).await?)),
            _ => Ok(Taken::Left),
        }
    }
}

#[tokio::test]
async fn a_layer_that_asks_the_model_itself_is_not_asked_about_its_own_request() {
    let trace: Trace = Arc::default();
    let model = Arc::new(ScriptedProvider::new([say("Done.")]));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model)).unwrap();
    // Asked before the other, by name, so it hears of every point the step comes to.
    let seen = Arc::clone(&trace);
    let watches = At(move |_: &Run<'_>, due: &Due| {
        note(&seen, point(due));
        Taken::Left
    });
    harness
        .layers()
        .insert("a-watches", Arc::new(watches))
        .unwrap();
    harness.layers().insert("b-asks", Arc::new(Asks)).unwrap();

    let outcome = harness.run("do it").await.unwrap();

    assert_eq!(outcome.status, finished("Done."));
    // The model is asked once, the answer is kept, and no layer is offered it a second time.
    assert_eq!(model.requests().len(), 1);
    assert_eq!(noted(&trace), ["Shape", "Ask", "End"]);
    assert_eq!(recorded(&harness, "model/request").len(), 1);
}
