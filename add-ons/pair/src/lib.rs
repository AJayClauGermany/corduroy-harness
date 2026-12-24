//! Two agents doing test-driven development: one writes tests and never sees the code, the
//! other writes code and never sees the tests.
//!
//! For the tests only: it is the proof that what add-ons can reach is enough for agents that
//! differ (`docs/design.md`, "What it is for"), and is not shipped. It offers the model two
//! tools, and each starts a child session through the harness's `sessions` service:
//!
//! | Tool | Its session sees | Its loop | Done when |
//! | --- | --- | --- | --- |
//! | `write_tests` | the tests alone | `pair/red` | the tests fail |
//! | `write_code` | the code alone | `pair/green` | the tests pass |
//!
//! The loops are this add-on's as well. When the model says it is done, the loop runs the
//! tests itself, with the tool its configuration names, and tells the model what they said
//! until they say what they should. So neither agent's word is taken for it.
//!
//! Configuration, with whole paths:
//!
//! ```json
//! {"tests": ["/w/tests/**"], "code": ["/w/src/**"], "tools": ["read", "write"],
//!  "check": "run_tests", "turns": 20}
//! ```
//!
//! `check` names a tool that takes `{}` and says as `returned` whether the tests passed.
//!
//! Needs the `service` capability scoped to `sessions:start`, and nothing else.

use std::sync::OnceLock;

use corduroy_guest::host::service;
use corduroy_guest::{AddOn, AddOnInfo, CallError, ServiceCall, ToolError, ToolSpec, parse};
use serde::Deserialize;
use serde_json::{Value, json};

const RED: &str = "pair/red";
const GREEN: &str = "pair/green";

/// Set by `activate`, with the same configuration on every instance.
static CONFIG: OnceLock<Config> = OnceLock::new();

#[derive(Debug, Deserialize)]
struct Config {
    tests: Vec<String>,
    code: Vec<String>,
    tools: Vec<String>,
    check: String,
    turns: u32,
}

#[derive(Deserialize)]
struct Work {
    task: String,
}

/// What the tests are to say before the work is done.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Until {
    /// That they fail, since the code they ask for is not there.
    Fail,
    /// That they pass.
    Pass,
}

/// What a session of the pair is started with: `sees` is all of the files it reads and writes.
fn setup(config: &Config, looping: &str, sees: &[String], instructions: &str) -> Value {
    let tools: Vec<&String> = config.tools.iter().chain([&config.check]).collect();
    json!({
        "loop": looping,
        "instructions": instructions,
        "grants": {
            "fs-read": sees,
            "fs-write": sees,
            "tools": tools,
            // What the other one did is in its session, and a shell sees every file.
            "log-read": [],
            "kernel": [],
        },
        "limits": {"turns": config.turns},
    })
}

/// Start the session that does `task`. The tool call waits for its end.
fn start(task: &str, with: &Value) -> Result<String, ToolError> {
    let payload = json!({"task": task, "with": with}).to_string();
    service::call("sessions", "start", &payload).map_err(|error| match error {
        CallError::Denied(reason) => ToolError::Denied(reason),
        CallError::InvalidInput(reason) => ToolError::InvalidInput(reason),
        CallError::Unknown(reason) | CallError::Failed(reason) => ToolError::Failed(reason),
    })
}

/// The step of a loop that works `until` the tests, run with the tool `check`, say so:
/// `asked` is the session's turn so far.
fn step(asked: &Value, check: &str, until: Until) -> Value {
    let some = |name: &str| asked.get(name).and_then(Value::as_array);
    if some("pending").is_some_and(|calls| !calls.is_empty()) {
        return json!({"do": "calls"});
    }
    let run = json!({"do": "call", "tool": check, "input": {}});
    let Some(last) = some("turn").and_then(|turn| turn.last()) else {
        return json!({"do": "end"});
    };
    if last.get("call").is_some() {
        // Cut off with its process: the tests are run again.
        return last
            .get("result")
            .map_or(run, |result| judged(result, until));
    }
    if last.get("source") == Some(&json!("agent")) {
        run
    } else {
        json!({"do": "ask"})
    }
}

/// What to do about what the tests said.
fn judged(result: &Value, until: Until) -> Value {
    let output = result
        .get("output")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let ran = result.get("ok") == Some(&json!(true));
    let success = result.pointer("/returned/success").and_then(Value::as_bool);
    let code = result.pointer("/returned/code").and_then(Value::as_i64);
    match (ran, success.or_else(|| code.map(|code| code == 0))) {
        (true, Some(passed)) if passed == (until == Until::Pass) => json!({"do": "end"}),
        (true, Some(true)) => json!({"do": "say", "text":
            "The tests pass already, so they show nothing that is missing. Write one that \
             fails until the task is done."}),
        (true, Some(false)) => json!({"do": "say", "text":
            format!("The tests do not pass yet. They said:\n\n{output}")}),
        _ => json!({"do": "end", "failed": format!("the tests could not be run: {output}")}),
    }
}

struct Pair;

impl AddOn for Pair {
    fn activate(config: String) -> Result<AddOnInfo, String> {
        let config: Config = serde_json::from_str(&config).map_err(|error| error.to_string())?;
        let _ = CONFIG.set(config);
        let schema = r#"{"type":"object","properties":{"task":{"type":"string","description":"What the code is to do, whole: they see none of this conversation"}},"required":["task"]}"#;
        let tests = "Have tests written for a task by someone who cannot see the code. Comes \
                     back once the tests fail for want of it.";
        let code = "Have code written for a task by someone who cannot see the tests. Comes \
                    back once the tests pass.";
        let mut info = AddOnInfo::new("pair", env!("CARGO_PKG_VERSION"))
            .tool(ToolSpec::new("write_tests", tests, schema))
            .tool(ToolSpec::new("write_code", code, schema));
        info.provides = [RED, GREEN].map(|name| format!("loop/{name}")).to_vec();
        Ok(info)
    }

    fn call_tool(name: String, input: String) -> Result<String, ToolError> {
        let config = CONFIG
            .get()
            .ok_or_else(|| ToolError::Failed("it was not activated".to_owned()))?;
        let work = |input: &str| parse::<Work>(input);
        match name.as_str() {
            "write_tests" => {
                let instructions = format!(
                    "You write tests, and only tests, for code you cannot see. Your files are \
                     {}. Say in a sentence what they check when you are done.",
                    config.tests.join(", ")
                );
                start(
                    &work(&input)?.task,
                    &setup(config, RED, &config.tests, &instructions),
                )
            }
            "write_code" => {
                let instructions = format!(
                    "You write code for tests you cannot see: they are run when you say you \
                     are done, and you are told what they said. Your files are {}.",
                    config.code.join(", ")
                );
                start(
                    &work(&input)?.task,
                    &setup(config, GREEN, &config.code, &instructions),
                )
            }
            _ => Err(ToolError::UnknownTool(name)),
        }
    }

    fn handle_call(call: ServiceCall) -> Result<String, CallError> {
        let until = match (call.service.strip_prefix("loop/"), call.method.as_str()) {
            (Some(RED), "step") => Until::Fail,
            (Some(GREEN), "step") => Until::Pass,
            _ => {
                return Err(CallError::Unknown(format!(
                    "{}:{}",
                    call.service, call.method
                )));
            }
        };
        let asked: Value = serde_json::from_str(&call.payload)
            .map_err(|error| CallError::InvalidInput(error.to_string()))?;
        let config = CONFIG
            .get()
            .ok_or_else(|| CallError::Failed("it was not activated".to_owned()))?;
        Ok(step(&asked, &config.check, until).to_string())
    }
}

corduroy_guest::export!(Pair);

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(turn: &Value) -> Value {
        json!({"pending": [], "turn": turn})
    }

    fn done(turn: &Value, until: Until) -> String {
        step(&asked(turn), "run", until)["do"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    #[test]
    fn the_tests_are_run_when_the_model_stops_and_decide_whether_it_is_done() {
        let said = |source: &str| json!({"source": source, "message": {}});
        for source in ["user", "environment", "plugin:pair"] {
            assert_eq!(done(&json!([said(source)]), Until::Pass), "ask");
        }
        assert_eq!(
            done(&json!([said("user"), said("agent")]), Until::Pass),
            "call"
        );
        let ran = |result: Value| json!([said("agent"), {"call": {}, "result": result}]);
        let passed = ran(json!({"ok": true, "returned": {"code": 0}}));
        let failed = ran(json!({"ok": true, "returned": {"success": false}}));
        assert_eq!(done(&passed, Until::Pass), "end");
        assert_eq!(done(&passed, Until::Fail), "say");
        assert_eq!(done(&failed, Until::Pass), "say");
        assert_eq!(done(&failed, Until::Fail), "end");
        // Cut off before it had a result: run again.
        assert_eq!(done(&json!([{"call": {}}]), Until::Pass), "call");
        let broken = step(&asked(&ran(json!({"ok": false}))), "run", Until::Fail);
        assert!(broken["failed"].is_string());
    }

    #[test]
    fn the_models_calls_come_first() {
        let asked = json!({"pending": [{"id": "1"}], "turn": []});
        assert_eq!(step(&asked, "run", Until::Pass)["do"], "calls");
    }
}
