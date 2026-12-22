//! A prototype (G25 in `docs/open-questions.md`; X31 in `docs/prototypes.md`): the loop
//! `x-together`, which makes the read-only calls of a step side by side, built from its
//! extension kind as the `[experimental]` table builds it, with a scripted model. No network
//! and no LLM.

use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use corduroy_experimental::CALLS_TOGETHER;
use corduroy_experimental::together::TOGETHER;
use corduroy_harness::core::{
    LogError, Message, Query, Scope, TOOLS, ToolCall, ToolSpec, Tools, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, say};
use corduroy_harness::wasm::WasmRuntime;
use corduroy_harness::{Harness, Status};
use corduroy_std::{Asked, Extensions, Places};
use corduroy_test_support::{add_on, scratch};
use serde_json::{Value, json};

type Failure = Box<dyn std::error::Error>;

/// A harness whose model says `replies`, with three tools that sleep for the milliseconds
/// they are given: `look` and `peek`, read-only, and `write`, which is not. `together`
/// says whether it takes its steps with the loop `x-together` registers.
fn agent(
    replies: impl IntoIterator<Item = Message>,
    together: bool,
) -> Result<(Harness, Arc<ScriptedProvider>), Failure> {
    let model = Arc::new(ScriptedProvider::new(replies));
    let mut harness = Harness::new(Arc::<ScriptedProvider>::clone(&model))?;
    harness.plugin(corduroy_backends::Backends::new());
    harness.plugin(plugin_fn("desk", &[TOOLS], |ctx| {
        let tools = ctx.injected::<Tools>(TOOLS)?;
        for (name, read_only) in [("look", true), ("peek", true), ("write", false)] {
            let spec =
                ToolSpec::new(name, "Wait a while.", r#"{"type":"object"}"#).read_only(read_only);
            let tool = tool_fn(spec, move |input| {
                let millis = serde_json::from_str::<Value>(input)
                    .ok()
                    .and_then(|input| input.get("ms")?.as_u64())
                    .unwrap_or(0);
                std::thread::sleep(Duration::from_millis(millis));
                Ok(format!("{name} after {millis}"))
            });
            tools.register(ctx, name, Arc::new(tool))?;
        }
        Ok(())
    }));
    if together {
        let places = Places::new(std::env::temp_dir(), None);
        let config = json!({});
        let asked = Asked {
            name: TOGETHER,
            config: &config,
            places: &places,
        };
        let plugin = corduroy_experimental::kinds(Extensions::builtin())
            .build(CALLS_TOGETHER, &asked)
            .ok_or("no kind")??;
        harness.plugin(plugin);
        harness = harness.with_loop(TOGETHER);
    }
    Ok((harness, model))
}

/// The model's one step of calls, as `(id, tool, milliseconds)`.
fn step(calls: &[(&str, &str, u64)]) -> Message {
    calls
        .iter()
        .fold(Message::assistant(), |message, (id, tool, ms)| {
            message.call(ToolCall::new(*id, *tool, json!({"ms": ms}).to_string()))
        })
}

/// The ids of the tool results the last request carried, in the order it carried them.
fn results_sent(model: &ScriptedProvider) -> Vec<String> {
    let requests = model.requests();
    let Some(last) = requests.last() else {
        return Vec::new();
    };
    last.conversation
        .iter()
        .flat_map(Message::tool_results)
        .map(|result| result.id.clone())
        .collect()
}

/// Each call's trail in the log, in the order it was committed, as `topic id`.
fn trail(harness: &Harness) -> Result<Vec<String>, LogError> {
    Ok(harness
        .events()
        .read(&Query::all().topics("tool/*"))?
        .iter()
        .filter_map(|event| {
            let payload: Value = serde_json::from_str(&event.payload).ok()?;
            let id = payload.get("id")?.as_str()?;
            Some(format!("{} {id}", event.topic))
        })
        .collect())
}

#[tokio::test]
async fn read_only_calls_are_made_side_by_side_and_their_results_kept_in_the_models_order() {
    let calls = [("1", "look", 300), ("2", "peek", 150), ("3", "look", 150)];
    let mut took = Vec::new();
    for together in [false, true] {
        let (harness, model) = agent([step(&calls), say("seen")], together).unwrap();
        let started = Instant::now();
        let outcome = harness.run("look around").await.unwrap();
        took.push(started.elapsed());

        assert_eq!(
            outcome.status,
            Status::Finished {
                answer: "seen".into()
            }
        );
        // One message, in the order the model asked, whichever finished first.
        assert_eq!(results_sent(&model), ["1", "2", "3"]);
        let messages = model.requests()[1].conversation.len();
        assert_eq!(messages, 3);
    }
    let [in_order, together] = took[..] else {
        panic!("two runs")
    };
    assert!(in_order >= Duration::from_millis(600), "{in_order:?}");
    assert!(together < Duration::from_millis(500), "{together:?}");
}

#[tokio::test]
async fn a_call_that_is_not_read_only_is_made_alone() {
    let calls = [
        ("1", "look", 100),
        ("2", "peek", 50),
        ("3", "write", 10),
        ("4", "look", 10),
    ];
    let (harness, model) = agent([step(&calls), say("done")], true).unwrap();

    harness.run("look, write, look").await.unwrap();

    let trail = trail(&harness).unwrap();
    let at = |entry: &str| trail.iter().position(|seen| seen == entry).unwrap();
    // The two reads overlap: the second starts before the first is done.
    assert!(at("tool/start 2") < at("tool/result 1"), "{trail:?}");
    // The write starts after both reads are done, and the read after it once it is.
    assert!(at("tool/result 1") < at("tool/start 3"), "{trail:?}");
    assert!(at("tool/result 2") < at("tool/start 3"), "{trail:?}");
    assert!(at("tool/result 3") < at("tool/start 4"), "{trail:?}");
    assert_eq!(results_sent(&model), ["1", "2", "3", "4"]);
}

#[tokio::test]
async fn one_add_on_asked_twice_at_once_answers_both() {
    let work = scratch("together-add-on");
    fs::write(work.join("a.txt"), "first\n").unwrap();
    fs::write(work.join("b.txt"), "second\n").unwrap();
    let read = |id: &str, path: &str| {
        ToolCall::new(id, "pi-tools__read", json!({"path": path}).to_string())
    };
    let both = Message::assistant()
        .call(read("1", "a.txt"))
        .call(read("2", "b.txt"));
    let (harness, model) = agent([both, say("read")], true).unwrap();
    let scope = Scope::subtree(&work.to_string_lossy());
    let mut loaded = WasmRuntime::new()
        .unwrap()
        .with_root(&work)
        .load(add_on("pi-tools"))
        .unwrap()
        .named("pi-tools");
    for capability in loaded.requires().to_vec() {
        loaded = loaded.grant(capability, Scope::none());
    }
    harness.plugin(loaded.grant("fs-read", scope));

    harness.run("read both").await.unwrap();

    let sent = model.requests()[1].conversation.clone();
    let outputs: Vec<String> = sent
        .iter()
        .flat_map(Message::tool_results)
        .map(|result| result.output.to_text())
        .collect();
    assert_eq!(outputs.len(), 2);
    assert!(outputs[0].contains("first"), "{outputs:?}");
    assert!(outputs[1].contains("second"), "{outputs:?}");
}
