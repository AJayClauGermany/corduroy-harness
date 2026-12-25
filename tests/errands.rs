//! Errands: tool calls whose work the host does outside the loop (decided: G29, from X41 in
//! `docs/prototypes.md`). The host lists them from an outcome, does each with a function of
//! its own and brings what it came to; the harness keeps the trail. No network or LLM.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use corduroy_harness::core::{
    Content, EventStream, Keep, Message, Part, Query, Returned, SessionId, TOOLS, ToolCall,
    ToolOutput, ToolSpec, Tools, plugin_fn,
};
use corduroy_harness::errand::{self, Undone};
use corduroy_harness::{Harness, MAIN, Status};
use corduroy_scripted::{ScriptedProvider, say};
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
    let errands = harness.errands(&["ws"], &waiting).unwrap();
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
    assert_eq!(harness.errands(&["other"], &waiting).unwrap(), []);
    // The model was not asked again while the calls wait.
    assert_eq!(model.requests().len(), 1);

    // The host's work need not be `Send`: what it keeps is its own, on its own thread.
    let done = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&done);
    let outcome = harness
        .carry_out(&["ws"], waiting, move |errand| {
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
        .read(&Query::all().topics("tool/result"))
        .unwrap()
        .iter()
        .map(|event| serde_json::from_str(&event.payload).unwrap())
        .collect();
    assert_eq!(results[1]["ok"], json!(false));
    assert_eq!(results[1]["signal"], json!("ws/2"));
}

#[tokio::test]
async fn one_call_does_the_errands_of_several_owners_in_the_order_the_model_asked() {
    // A host with a plugin for each of what it does: the model's calls go from one to the
    // other and back, and what comes second may rest on what came first.
    let model = Arc::new(ScriptedProvider::new([
        calls(&[
            ("1", "read", json!({"path": "notes.md"})),
            ("2", "ask", json!({"about": "notes.md"})),
            ("3", "read", json!({"path": "log.md"})),
        ]),
        calls(&[("4", "ask", json!({"about": "log.md"}))]),
        say("Done."),
    ]));
    let harness = harness(&model, Arc::new(EventStream::new()));
    harness.plugin(plugin_fn("desk", &[TOOLS], |ctx| {
        let tools = ctx.injected::<Tools>(TOOLS)?;
        let ask = ToolSpec::new("ask", "Ask the desk.", r#"{"type":"object"}"#);
        tools.register(ctx, "ask", errand::tool(ask, "desk"))?;
        Ok(())
    }));

    let waiting = harness.run("Read both and ask about each.").await.unwrap();
    let whose: Vec<_> = harness
        .errands(&["desk", "ws"], &waiting)
        .unwrap()
        .into_iter()
        .map(|errand| (errand.owner, errand.call))
        .collect();
    let of = |owner: &str, call: &str| (owner.to_owned(), call.to_owned());
    assert_eq!(whose, [of("ws", "1"), of("desk", "2"), of("ws", "3")]);

    let done = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&done);
    let outcome = harness
        .carry_out(&["desk", "ws"], waiting, move |errand| {
            seen.borrow_mut().push(errand.signal.clone());
            async move { Ok::<_, String>(format!("{} did it", errand.owner)) }
        })
        .await
        .unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "Done.".into()
        }
    );
    assert_eq!(*done.borrow(), ["ws/1", "desk/2", "ws/3", "desk/4"]);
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
        .carry_out(&["ws"], waiting, move |_| {
            let body = body.clone();
            async move { Ok::<_, String>(body) }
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
    let stored = harness.events().read(&Query::all()).unwrap();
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
        .journal(&SessionId::new(MAIN))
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
    assert_eq!(first.errands(&["ws"], &waiting).unwrap().len(), 1);
    // The page is reloaded before the work is done: nothing was kept but the log.
    drop((first, waiting));

    let again = harness_over(&events, &model);
    let main = SessionId::new(MAIN);
    let waiting = again.continue_run(&main).await.unwrap();
    let errands = again.errands(&["ws"], &waiting).unwrap();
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
        .carry_out(&["ws"], waiting, |_| async {
            Ok::<_, String>("wrote 2 bytes".to_owned())
        })
        .await
        .unwrap();
    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "Written.".into()
        }
    );
}

#[tokio::test]
async fn an_errand_a_host_no_longer_has_is_answered_as_interrupted_and_the_log_says_so() {
    let model = Arc::new(ScriptedProvider::new([
        calls(&[("8", "write", json!({"path": "b.txt"}))]),
        say("I will check b.txt."),
    ]));
    let events = Arc::new(EventStream::new());
    let first = harness(&model, Arc::clone(&events));
    let waiting = first.run("Write b.txt.").await.unwrap();
    drop((first, waiting));

    // Another process finds the errand, has none of its work, and its tool is not safe to
    // make twice: it says the work was interrupted, as `continue_run` does of a call it
    // finds started.
    let again = harness_over(&events, &model);
    let main = SessionId::new(MAIN);
    let waiting = again.continue_run(&main).await.unwrap();
    let outcome = again
        .carry_out(&["ws"], waiting, |errand| async move {
            assert!(!errand.replay_safe);
            Err::<String, _>(Undone::interrupted("the page was loaded again first"))
        })
        .await
        .unwrap();
    assert!(matches!(outcome.status, Status::Finished { .. }));
    assert_eq!(
        shown(&model),
        [(
            "8".to_owned(),
            false,
            "the page was loaded again first".to_owned()
        )]
    );

    let stored = again.events().read(&Query::all()).unwrap();
    let payload = |topic: &str| -> Value {
        let event = stored.iter().find(|event| event.topic == topic).unwrap();
        serde_json::from_str(&event.payload).unwrap()
    };
    let (signal, result) = (payload("signal"), payload("tool/result"));
    assert_eq!(
        (signal["brought"].clone(), signal["error"].clone()),
        (json!("failed"), json!("interrupted"))
    );
    assert_eq!(
        (result["ok"].clone(), result["error"].clone()),
        (json!(false), json!("interrupted"))
    );
    // Read back from the log, the call's result says the same.
    let read = harness_over(&EventStream::load(stored), &model);
    let failures: Vec<_> = read
        .journal(&main)
        .unwrap()
        .session()
        .conversation()
        .iter()
        .flat_map(|message| message.tool_results().cloned().collect::<Vec<_>>())
        .map(|result| result.failure_kind())
        .collect();
    assert_eq!(
        failures,
        [Some(corduroy_harness::core::Failure::Interrupted)]
    );
}

#[tokio::test]
async fn an_errand_brings_blocks_and_what_its_work_came_to() {
    const PNG: [u8; 4] = [0x89, b'P', b'N', b'G'];
    let model = Arc::new(ScriptedProvider::new([
        calls(&[("3", "write", json!({"path": "plot.png"}))]),
        say("Drawn."),
    ]));
    let events = Arc::new(EventStream::new());
    let harness = harness(&model, Arc::clone(&events));
    let waiting = harness.run("Draw the plot.").await.unwrap();
    harness
        .carry_out(&["ws"], waiting, |_| async {
            let blocks = ToolOutput::new(vec![
                Content::text("drew it"),
                Content::image("image/png", PNG),
            ]);
            Ok::<_, String>(blocks.with_returned(Returned::new().with_code(0)))
        })
        .await
        .unwrap();

    // The model is shown the blocks, the image among them.
    let shown_blocks = |model: &ScriptedProvider| -> Vec<Content> {
        let requests = model.requests();
        requests
            .last()
            .unwrap()
            .conversation
            .iter()
            .flat_map(|message| message.tool_results().cloned().collect::<Vec<_>>())
            .flat_map(|result| result.output.into_content())
            .collect()
    };
    let expected = vec![Content::text("drew it"), Content::image("image/png", PNG)];
    assert_eq!(shown_blocks(&model), expected);

    // The signal and the call's result record them, with what the work came to.
    let stored = harness.events().read(&Query::all()).unwrap();
    let payload = |topic: &str| -> Value {
        let event = stored.iter().find(|event| event.topic == topic).unwrap();
        serde_json::from_str(&event.payload).unwrap()
    };
    for topic in ["signal", "tool/result"] {
        let written = payload(topic);
        assert_eq!(written["content"][1]["type"], json!("image"), "{topic}");
        assert_eq!(written["returned"], json!({"code": 0}), "{topic}");
    }
    assert!(payload("signal").get("error").is_none());

    // And a conversation read back from the log holds the same blocks and report.
    let read = harness_over(&events, &model);
    let rebuilt: Vec<ToolOutput> = read
        .journal(&SessionId::new(MAIN))
        .unwrap()
        .session()
        .conversation()
        .iter()
        .flat_map(|message| message.tool_results().cloned().collect::<Vec<_>>())
        .map(|result| result.output)
        .collect();
    assert_eq!(
        rebuilt,
        [ToolOutput::new(expected).with_returned(Returned::new().with_code(0))]
    );
}

fn harness_over(events: &EventStream, model: &Arc<ScriptedProvider>) -> Harness {
    harness(
        model,
        Arc::new(EventStream::load(events.read(&Query::all()).unwrap())),
    )
}
