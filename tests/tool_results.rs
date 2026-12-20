//! A tool call apart from what its work came to (decided: "What the record promises" in
//! `docs/design.md`): a call that failed says why as `error`, and a call that ran
//! may carry what its tool says the result came to as `returned` (an exit status, say),
//! which leaves the call a success. No network or LLM.

use std::sync::Arc;

use corduroy_harness::core::{
    EventStream, Failure, GATES, Gate, Gates, Message, Part, Query, Returned, TOOL_CALL, TOOLS,
    ToolCall, ToolOutput, ToolResult, ToolSpec, Tools, Verdict, plugin_fn, tool_fn,
};
use corduroy_harness::errand::{self, Done};
use corduroy_harness::message::decode;
use corduroy_harness::scripted::{ScriptedProvider, say};
use corduroy_harness::{Harness, Status};
use serde_json::{Value, json};

/// A reply in which the model asks for each of `calls` (id, tool) at once, with no input.
fn calls(calls: &[(&str, &str)]) -> Message {
    calls
        .iter()
        .fold(Message::assistant(), |message, (id, tool)| {
            message.call(ToolCall::new(*id, *tool, "{}"))
        })
}

/// The payloads of the events on `topic`, in order.
fn payloads(harness: &Harness, topic: &str) -> Vec<Value> {
    harness
        .events()
        .read(&Query::all().topics(topic))
        .unwrap()
        .iter()
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .collect()
}

/// A harness whose `grep` ran and found nothing (exit status 1), whose `launch` a gate
/// denies, and whose `ws__run` is an errand of the plugin `ws`.
fn harness(model: &Arc<ScriptedProvider>) -> Harness {
    let harness = Harness::resume(
        Arc::<ScriptedProvider>::clone(model),
        Arc::new(EventStream::new()),
    )
    .unwrap();
    harness.plugin(plugin_fn("tools", &[TOOLS, GATES], |ctx| {
        let tools = ctx.injected::<Tools>(TOOLS)?;
        let grep = ToolSpec::new("grep", "Search.", r#"{"type":"object"}"#);
        tools.register(
            ctx,
            "grep",
            Arc::new(tool_fn(grep, |_| {
                Ok(ToolOutput::text("[exit status 1]").with_returned(Returned::new().with_code(1)))
            })),
        )?;
        let launch = ToolSpec::new("launch", "Launch.", r#"{"type":"object"}"#);
        tools.register(ctx, "launch", Arc::new(tool_fn(launch, |_| Ok("launched"))))?;
        let run = ToolSpec::new("run", "Run a command.", r#"{"type":"object"}"#);
        tools.register(ctx, "ws__run", errand::tool(run, "ws"))?;
        let gate: Arc<dyn Gate> = Arc::new(|point: &str, request: &str| {
            let request: Value = serde_json::from_str(request).ok()?;
            (point == TOOL_CALL && request["tool"] == "launch")
                .then(|| Verdict::Deny("not today".into()))
        });
        ctx.injected::<Gates>(GATES)?
            .register(ctx, "policy", gate)?;
        Ok(())
    }));
    harness
}

#[tokio::test]
async fn a_call_that_ran_is_told_apart_from_one_that_failed_and_from_what_it_came_to() {
    let model = Arc::new(ScriptedProvider::new([
        calls(&[("c1", "grep"), ("c2", "launch"), ("c3", "nope")]),
        say("done"),
    ]));
    let harness = harness(&model);

    let outcome = harness.run("look, then launch").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "done".into()
        }
    );
    let results = payloads(&harness, "tool/result");
    // Results are recorded as they come: the gate's refusal before the calls that ran.
    let field = |call: &str, name: &str| {
        let result = results.iter().find(|result| result["id"] == call).unwrap();
        result.get(name).cloned()
    };
    // `grep` ran: the call succeeded, and its tool says the work came to 1.
    assert_eq!(field("c1", "ok"), Some(json!(true)));
    assert_eq!(field("c1", "error"), None);
    assert_eq!(field("c1", "returned"), Some(json!({"code": 1})));
    // `launch` did not run: a gate refused it. `nope` is no tool.
    assert_eq!(field("c2", "error"), Some(json!("refused")));
    assert_eq!(field("c3", "error"), Some(json!("unknown-tool")));
    assert_eq!(field("c2", "returned"), None);

    // The conversation the log holds says the same, read back.
    let messages = payloads(&harness, "message");
    let recorded: Vec<ToolResult> = messages
        .iter()
        .map(|message| decode(&message.to_string()).unwrap())
        .flat_map(|message| message.parts)
        .filter_map(|part| match part {
            Part::ToolResult(result) => Some(result),
            _ => None,
        })
        .collect();
    let kind = |call: &str| {
        let result = recorded.iter().find(|result| result.id == call).unwrap();
        (result.failure_kind(), result.output.returned().copied())
    };
    assert_eq!(kind("c1"), (None, Some(Returned::new().with_code(1))));
    assert_eq!(kind("c2"), (Some(Failure::Refused), None));
    assert_eq!(kind("c3"), (Some(Failure::UnknownTool), None));
    let held: Vec<ToolResult> = outcome
        .session
        .conversation()
        .iter()
        .flat_map(Message::tool_results)
        .cloned()
        .collect();
    assert_eq!(held, recorded);
}

#[tokio::test]
async fn an_errand_brings_what_its_work_came_to_with_its_result() {
    let model = Arc::new(ScriptedProvider::new([
        calls(&[("c1", "ws__run")]),
        say("it exited 2"),
    ]));
    let harness = harness(&model);
    let waiting = harness.run("run it").await.unwrap();

    let outcome = harness
        .carry_out("ws", waiting, |_| async {
            Ok::<_, String>(Done::new("no such file").with_returned(Returned::new().with_code(2)))
        })
        .await
        .unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "it exited 2".into()
        }
    );
    let signal = &payloads(&harness, "signal")[0];
    assert_eq!(signal["returned"], json!({"code": 2}));
    let result = &payloads(&harness, "tool/result")[0];
    assert_eq!(result["ok"], true);
    assert_eq!(result["returned"], json!({"code": 2}));
    assert_eq!(result.get("error"), None);
}
