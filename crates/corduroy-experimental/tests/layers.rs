//! A prototype (G5 in `docs/open-questions.md`; X35 in `docs/prototypes.md`): loops that
//! each take one part of the standard step (`Loop::take`), layered by `x-layers` as the
//! `[experimental]` table layers them, with a scripted model. No network and no LLM.

use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use corduroy_experimental::ask_again::ASK_AGAIN as ASK_AGAIN_LOOP;
use corduroy_experimental::layers::LAYERS as LAYERS_LOOP;
use corduroy_experimental::together::TOGETHER;
use corduroy_experimental::{ASK_AGAIN, CALLS_TOGETHER, LAYERS};
use corduroy_harness::core::{
    Message, Plugin, Query, TOOLS, ToolCall, ToolSpec, Tools, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::{Due, End, Harness, HarnessError, Loop, Run, Status, Step, Taken};
use corduroy_std::{Asked, Extensions, Places};
use serde_json::{Value, json};

type Failure = Box<dyn std::error::Error>;

/// The plugin of extension `kind`, as the plugin `name`, configured as `config`.
fn built(kind: &str, name: &str, config: &Value) -> Result<Box<dyn Plugin>, Failure> {
    let places = Places::new(std::env::temp_dir(), None);
    let asked = Asked {
        name,
        config,
        places: &places,
    };
    Ok(corduroy_experimental::kinds(Extensions::builtin())
        .build(kind, &asked)
        .ok_or("no kind")??)
}

/// A harness whose model says `replies`, with two read-only tools that sleep for the
/// milliseconds they are given, `look` and `peek`, and the loop `layers` over `names`.
fn agent(
    replies: impl IntoIterator<Item = Message>,
    names: &[&str],
) -> Result<(Harness, Arc<ScriptedProvider>), Failure> {
    let model = Arc::new(ScriptedProvider::new(replies));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model))?;
    harness.plugin(plugin_fn("desk", &[TOOLS], |ctx| {
        let tools = ctx.injected::<Tools>(TOOLS)?;
        for name in ["look", "peek"] {
            let spec = ToolSpec::new(name, "Wait a while.", r#"{"type":"object"}"#).read_only(true);
            let tool = tool_fn(spec, |input| {
                let millis = serde_json::from_str::<Value>(input)
                    .ok()
                    .and_then(|input| input.get("ms")?.as_u64())
                    .unwrap_or(0);
                std::thread::sleep(Duration::from_millis(millis));
                Ok(format!("after {millis}"))
            });
            tools.register(ctx, name, Arc::new(tool))?;
        }
        Ok(())
    }));
    harness.plugin(built(CALLS_TOGETHER, TOGETHER, &json!({}))?);
    harness.plugin(built(ASK_AGAIN, ASK_AGAIN_LOOP, &json!({"times": 1}))?);
    harness.plugin(built(LAYERS, LAYERS_LOOP, &json!({"layers": names}))?);
    Ok((harness.with_loop(LAYERS_LOOP), model))
}

/// Two read-only calls of 300 ms, in one message.
fn two_looks() -> Message {
    [("c2", "look"), ("c3", "peek")]
        .into_iter()
        .fold(Message::assistant(), |message, (id, tool)| {
            message.call(ToolCall::new(id, tool, json!({"ms": 300}).to_string()))
        })
}

#[tokio::test(flavor = "multi_thread")]
async fn two_loops_that_each_take_a_part_are_on_together() {
    let (harness, _model) = agent(
        [call("c1", "poke", &json!({})), two_looks(), say("Seen.")],
        &[TOGETHER, ASK_AGAIN_LOOP],
    )
    .unwrap();

    let started = Instant::now();
    let outcome = harness.run("look around").await.unwrap();
    let took = started.elapsed();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "Seen.".to_owned()
        }
    );
    // `x-ask-again` took asking the model: the call to a tool not offered was set aside.
    assert_eq!(
        harness
            .events()
            .read(&Query::all().topics("model/aside"))
            .unwrap()
            .len(),
        1
    );
    // `x-together` took the calls: two of 300 ms each took less than both one after the
    // other.
    assert!(took < Duration::from_millis(550), "{took:?}");
    assert_eq!(outcome.session.conversation().len(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_no_layer_takes_is_the_standard_steps() {
    // Neither layer is named: the loop is the standard one, a call at a time and every
    // answer kept.
    let (harness, _model) = agent(
        [call("c1", "poke", &json!({})), two_looks(), say("Seen.")],
        &[],
    )
    .unwrap();

    let started = Instant::now();
    let outcome = harness.run("look around").await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    assert!(started.elapsed() >= Duration::from_millis(600));
    assert_eq!(
        harness
            .events()
            .read(&Query::all().topics("model/aside"))
            .unwrap()
            .len(),
        0
    );
    // The bad call was recorded, and failed: the standard step keeps every answer.
    assert_eq!(outcome.session.conversation().len(), 6);
}

#[tokio::test]
async fn a_layer_that_is_not_there_ends_the_run_and_says_which() {
    let (harness, _model) = agent([say("Seen.")], &[TOGETHER, "missing"]).unwrap();

    let outcome = harness.run("look around").await.unwrap();

    let Status::Failed { reason, .. } = outcome.status else {
        panic!("{:?}", outcome.status);
    };
    assert!(reason.contains("`missing`"), "{reason}");
}

/// A layer that changes what is due and leaves it: the request it asks is given one more
/// message, and the standard step, or the layer after, asks it.
struct Reminds;

#[async_trait]
impl Loop for Reminds {
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
        run.take_with(&[self]).await
    }

    async fn take(&self, _run: &Run<'_>, due: Due) -> Result<Taken, HarnessError> {
        Ok(Taken::Left(match due {
            Due::Ask(mut shaped) => {
                let reminder = Message::user().text("Remember to be brief.");
                shaped.request.messages.push(reminder);
                shaped.by.push("reminds".to_owned());
                Due::Ask(shaped)
            }
            other => other,
        }))
    }
}

/// A layer that takes the end of a run, and ends it as yielded.
struct Yields;

#[async_trait]
impl Loop for Yields {
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
        run.take_with(&[self]).await
    }

    async fn take(&self, _run: &Run<'_>, due: Due) -> Result<Taken, HarnessError> {
        Ok(match due {
            Due::End(End::Finished) => Taken::Step(Step::End(End::Yielded)),
            other => Taken::Left(other),
        })
    }
}

#[tokio::test]
async fn a_layer_can_change_what_is_due_and_leave_it_to_the_next() {
    let model = Arc::new(ScriptedProvider::new([say("Done.")]));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model)).unwrap();
    harness
        .loops()
        .insert("reminds", Arc::new(Reminds))
        .unwrap();
    harness.loops().insert("yields", Arc::new(Yields)).unwrap();
    harness.plugin(
        built(
            LAYERS,
            LAYERS_LOOP,
            &json!({"layers": ["reminds", "yields"]}),
        )
        .unwrap(),
    );
    let harness = harness.with_loop(LAYERS_LOOP);

    let outcome = harness.run("do it").await.unwrap();

    // The first layer changed the request and left it; nothing took it, so the standard
    // step asked it, as the record says.
    let requests = model.requests();
    assert_eq!(requests[0].messages, 2);
    let asked = harness
        .events()
        .read(&Query::all().topics("model/request"))
        .unwrap();
    let asked: Value = serde_json::from_str(&asked[0].payload).unwrap();
    assert_eq!(asked["shaped"], json!(["reminds"]));
    // The second took the end, which the first left as it was.
    assert_eq!(outcome.status, Status::Yielded);
}
