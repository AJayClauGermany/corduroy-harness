//! Errands: tool calls whose work the host does outside the loop, a prototype of one answer
//! to G29 (`docs/prototypes.md`, X41). The host lists them from an outcome, does each with a
//! function of its own and brings what it came to; the harness keeps the trail. No network
//! or LLM.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use corduroy_harness::core::{
    EventStream, Keep, Message, Part, TOOLS, ToolCall, ToolSpec, Tools, plugin_fn,
};
use corduroy_harness::errand;
use corduroy_harness::scripted::{ScriptedProvider, say};
use corduroy_harness::{Harness, MAIN, Status};
use serde_json::{Value, json};

/// A harness over `events` whose tools `read` and `write` are errands of the plugin `ws`;
/// `read` keeps at most 20 tokens of a result.
fn harness(model: &Arc<ScriptedProvider>, events: Arc<EventStream>) -> Harness {
    let harness = Harness::resume(Arc::<ScriptedProvider>::clone(model), events).unwrap();
    harness.plugin(plugin_fn("ws", &[TOOLS], |ctx| {
        let tools = ctx.injected::<Tools>(TOOLS)?;
        let read = ToolSpec::new("read", "Read a file.", r#"{"type":"object"}"#)
            .read_only(true)
            .result(20, Keep::Head);
        tools.register(ctx, "read", errand::tool(read, "ws"))?;
        let write = ToolSpec::new("write", "Write a file.", r#"{"type":"object"}"#);
        tools.register(ctx, "write", errand::tool(write, "ws"))?;
        Ok(())
    }));
    harness
}

/// A reply in which the model asks for each of `calls` (id, tool, input) at once.
fn calls(calls: &[(&str, &str, Value)]) -> Message {
    calls
        .iter()
        .fold(Message::assistant(), |message, (id, tool, input)| {
            message.call(ToolCall::new(*id, *tool, input.to_string()))
        })
}

/// Each tool result of the latest request the model was sent: id, whether it succeeded, and
/// its text.
fn shown(model: &ScriptedProvider) -> Vec<(String, bool, String)> {
    let requests = model.requests();
    let last = requests.last().unwrap();
    last.conversation
        .iter()
        .flat_map(|message| message.parts.clone())
        .filter_map(|part| match part {
            Part::ToolResult(result) => Some((result.id, result.ok, result.output.to_text())),
            _ => None,
        })
        .collect()
}

/// The host's work for the first test: `read` gives a heading, and anything else fails.
fn work(tool: &str) -> Result<String, String> {
    match tool {
        "read" => Ok("# Notes".to_owned()),
        _ => Err("the log is append-only".to_owned()),
    }
}

#[tokio::test]
async fn the_host_does_each_errand_and_the_run_goes_on_with_what_it_brought() {
    let model = Arc::new(ScriptedProvider::new([
        calls(&[
            ("1", "read", json!({"path": "notes.md"})),
            ("2", "write", json!({"path": "log.jsonl", "content": "x"})),
        ]),
        say("Read one, could not write the other."),
    ]));
    let harness = harness(&model, Arc::new(EventStream::new()));

    let waiting = harness
        .run("Read notes, then write the log.")
        .await
        .unwrap();
    let errands = harness.errands("ws", &waiting).unwrap();
    // In the order asked, each with the input the model gave, and none of another plugin.
    let asked: Vec<_> = errands
        .iter()
        .map(|errand| errand.signal.as_str())
        .collect();
    assert_eq!(asked, ["ws/1", "ws/2"]);
    assert_eq!(
        (errands[1].call.as_str(), errands[1].tool.as_str()),
        ("2", "write")
    );
    assert_eq!(errands[0].input, json!({"path": "notes.md"}).to_string());
    assert_eq!(harness.errands("other", &waiting).unwrap(), []);
    // The model was not asked again while the calls wait.
    assert_eq!(model.requests().len(), 1);

    // The host's work need not be `Send`: what it keeps is its own, on its own thread.
    let done = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&done);
    let outcome = harness
        .carry_out("ws", waiting, move |errand| {
            let seen = Rc::clone(&seen);
            async move {
                seen.borrow_mut().push(errand.tool.clone());
                work(&errand.tool)
            }
        })
        .await
        .unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "Read one, could not write the other.".into()
        }
    );
    assert_eq!(*done.borrow(), ["read", "write"]);
    // A failure reaches the model as an error, as any tool's that failed.
    assert_eq!(
        shown(&model),
        [
            ("1".to_owned(), true, "# Notes".to_owned()),
            ("2".to_owned(), false, "the log is append-only".to_owned()),
        ]
    );
    // And the log says so: the trail is the harness's.
    let results: Vec<Value> = harness
        .events()
        .events()
        .iter()
        .filter(|event| event.topic == "tool/result")
        .map(|event| serde_json::from_str(&event.payload).unwrap())
        .collect();
    assert_eq!(results[1]["ok"], json!(false));
    assert_eq!(results[1]["signal"], json!("ws/2"));
}

#[tokio::test]
async fn a_result_an_errand_brings_is_held_to_its_tools_budget_and_the_log_rebuilds_it_so() {
    let model = Arc::new(ScriptedProvider::new([
        calls(&[("1", "read", json!({"path": "big.log"}))]),
        say("It is long."),
    ]));
    let events = Arc::new(EventStream::new());
    let harness = harness(&model, Arc::clone(&events));
    let long = "line of the log\n".repeat(400);

    let waiting = harness.run("Read the big log.").await.unwrap();
    let body = long.clone();
    harness
        .carry_out("ws", waiting, move |_| {
            let body = body.clone();
            async move { Ok(body) }
        })
        .await
        .unwrap();

    // The model was shown the head of it, cut to what one result of `read` may take, with a
    // line saying so.
    let (_, ok, text) = shown(&model).remove(0);
    assert!(ok);
    assert!(text.len() < 200, "{} bytes reached the model", text.len());
    assert!(text.starts_with("line of the log"));
    assert!(text.contains("[cut: the first"), "{text}");
    // The log keeps the whole of it, and says it was cut and to what.
    let stored = harness.events().events();
    let result = stored
        .iter()
        .find(|event| event.topic == "tool/result")
        .unwrap();
    let payload: Value = serde_json::from_str(&result.payload).unwrap();
    assert_eq!(payload["output"], json!(long));
    assert_eq!(
        (payload["budget"].clone(), payload["cut"].clone()),
        (json!(20), json!(true))
    );
    // The wait recorded the budget, so the conversation read back from the log is the same.
    let again = harness_over(&events, &model);
    let conversation = again
        .journal(&corduroy_harness::core::SessionId::new(MAIN))
        .unwrap()
        .session()
        .conversation()
        .to_vec();
    let rebuilt = conversation
        .iter()
        .flat_map(|message| message.tool_results().cloned().collect::<Vec<_>>())
        .map(|result| result.output.to_text())
        .collect::<Vec<_>>();
    assert_eq!(rebuilt, [text]);
}

#[tokio::test]
async fn errands_are_read_from_the_log_so_a_host_that_opens_it_again_finds_them_still_to_do() {
    let model = Arc::new(ScriptedProvider::new([
        calls(&[("7", "write", json!({"path": "a.txt", "content": "hi"}))]),
        say("Written."),
    ]));
    let events = Arc::new(EventStream::new());
    let first = harness(&model, Arc::clone(&events));
    let waiting = first.run("Write a.txt.").await.unwrap();
    assert_eq!(first.errands("ws", &waiting).unwrap().len(), 1);
    // The page is reloaded before the work is done: nothing was kept but the log.
    drop((first, waiting));

    let again = harness_over(&events, &model);
    let main = corduroy_harness::core::SessionId::new(MAIN);
    let waiting = again.continue_run(&main).await.unwrap();
    let errands = again.errands("ws", &waiting).unwrap();
    assert_eq!(errands.len(), 1);
    assert_eq!(
        (errands[0].call.as_str(), errands[0].input.as_str()),
        (
            "7",
            json!({"path": "a.txt", "content": "hi"})
                .to_string()
                .as_str()
        )
    );
    let outcome = again
        .carry_out("ws", waiting, |_| async { Ok("wrote 2 bytes".to_owned()) })
        .await
        .unwrap();
    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "Written.".into()
        }
    );
}

fn harness_over(events: &EventStream, model: &Arc<ScriptedProvider>) -> Harness {
    harness(model, Arc::new(EventStream::load(events.events())))
}
