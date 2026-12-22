//! Two prototypes that each take one point of the standard step (G5 in
//! `docs/open-questions.md`; X35 and X45 in `docs/prototypes.md`), on together with nothing
//! that puts them together, built from their extension kinds as the `[experimental]` table
//! builds them, with a scripted model. No network and no LLM.

use std::sync::Arc;
use std::time::{Duration, Instant};

use corduroy_experimental::ask_again::ASK_AGAIN as ASK_AGAIN_LAYER;
use corduroy_experimental::together::TOGETHER;
use corduroy_experimental::{ASK_AGAIN, CALLS_TOGETHER};
use corduroy_harness::core::{
    Message, Plugin, Query, TOOLS, ToolCall, ToolSpec, Tools, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::{Harness, Status};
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
/// milliseconds they are given, `look` and `peek`, and both prototypes if `both`.
fn agent(
    replies: impl IntoIterator<Item = Message>,
    both: bool,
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
    if both {
        harness.plugin(built(CALLS_TOGETHER, TOGETHER, &json!({}))?);
        harness.plugin(built(ASK_AGAIN, ASK_AGAIN_LAYER, &json!({"times": 1}))?);
    }
    Ok((harness, model))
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
async fn two_layers_that_each_take_a_point_are_on_together() {
    let (harness, _model) = agent(
        [call("c1", "poke", &json!({})), two_looks(), say("Seen.")],
        true,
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
    // `x-ask-again` looked at the answer: the call to a tool not offered was set aside.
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
async fn without_them_a_step_is_the_standard_one() {
    // A call at a time, and every answer kept.
    let (harness, _model) = agent(
        [call("c1", "poke", &json!({})), two_looks(), say("Seen.")],
        false,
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
