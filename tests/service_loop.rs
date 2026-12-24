//! A loop a service answers for, one step at a time: what the harness does with each answer,
//! and what it keeps whatever the answer is. The service here is an extension's; `tests/pair.rs`
//! has an add-on's. No network or LLM.

use std::sync::{Arc, Mutex, PoisonError};

use corduroy_harness::core::{
    CallError, Event, GATES, Gate, Gates, Message, Query, SERVICES, Services, Source, TOOL_CALL,
    TOOLS, ToolSpec, Tools, Verdict, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::{Harness, HarnessError, Status};
use serde_json::{Value, json};

const ANY: &str = r#"{"type":"object"}"#;

type Answers = Arc<Mutex<Vec<Result<Value, CallError>>>>;

/// A run of a loop that answers `answers`, in order, and what it was asked.
struct Looped {
    harness: Harness,
    model: Arc<ScriptedProvider>,
    asked: Arc<Mutex<Vec<Value>>>,
}

/// A harness whose loop is the service `loop/steps`, with a tool `ping`.
fn looped(
    replies: impl IntoIterator<Item = Message>,
    answers: impl IntoIterator<Item = Result<Value, CallError>>,
) -> Result<Looped, HarnessError> {
    let model = Arc::new(ScriptedProvider::new(replies));
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model))?.with_loop("steps");
    let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
    let answers: Answers = Arc::new(Mutex::new(answers.into_iter().collect()));
    let heard = Arc::clone(&asked);
    harness.plugin(plugin_fn("steps", &[SERVICES, TOOLS], move |ctx| {
        let (heard, answers) = (Arc::clone(&heard), Arc::clone(&answers));
        let steps = move |caller: &str, method: &str, payload: &str| {
            if (caller, method) != ("harness", "step") {
                return Err(CallError::Unknown(format!("{caller} asked for {method}")));
            }
            let payload = serde_json::from_str(payload).unwrap_or(Value::Null);
            let kept = heard.lock();
            kept.unwrap_or_else(PoisonError::into_inner).push(payload);
            let mut answers = answers.lock().unwrap_or_else(PoisonError::into_inner);
            if answers.is_empty() {
                return Ok(json!({"do": "end"}).to_string());
            }
            answers.remove(0).map(|answer| answer.to_string())
        };
        ctx.injected::<Services>(SERVICES)?
            .register(ctx, "loop/steps", Arc::new(steps))?;
        let ping = tool_fn(ToolSpec::new("ping", "", ANY), |_| Ok("pong"));
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "ping", Arc::new(ping))?;
        Ok(())
    }));
    Ok(Looped {
        harness,
        model,
        asked,
    })
}

impl Looped {
    fn topics(&self, topic: &str) -> Vec<Event> {
        let query = Query::all().topics(topic);
        self.harness.events().read(&query).unwrap_or_default()
    }

    fn asked(&self) -> Vec<Value> {
        let asked = self.asked.lock();
        asked.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Why the run of a loop that answers `answers` failed.
async fn failure(
    replies: Vec<Message>,
    answers: impl IntoIterator<Item = Result<Value, CallError>>,
) -> String {
    let run = match looped(replies, answers) {
        Ok(run) => run,
        Err(error) => return format!("not a failure of the loop's: {error}"),
    };
    match run.harness.run("hello").await.map(|outcome| outcome.status) {
        Ok(Status::Failed { reason, .. }) => reason,
        other => format!("not a failure: {other:?}"),
    }
}

#[tokio::test]
async fn each_answer_is_done_and_shown_to_the_next_step() {
    let run = looped(
        [call("c1", "ping", &json!({})), say("done")],
        [
            Ok(json!({"do": "call", "tool": "ping", "input": {"n": 1}})),
            Ok(json!({"do": "say", "text": "It answers."})),
            Ok(json!({"do": "ask", "tools": []})),
            Ok(json!({"do": "calls"})),
            Ok(json!({"do": "ask"})),
        ],
    )
    .unwrap();

    let outcome = run.harness.run("hello").await.unwrap();

    let answer = "done".to_owned();
    assert_eq!(outcome.status, Status::Finished { answer });
    let asked = run.asked();
    assert_eq!(asked.len(), 6);
    assert_eq!(asked[0]["turn"][0]["source"], "user");
    let own = &asked[1]["turn"][1];
    assert_eq!(own["call"]["input"], json!({"n": 1}));
    assert_eq!(own["result"]["output"], "pong");
    // The loop's words are its plugin's, and its call is not one the model made.
    assert_eq!(asked[2]["turn"][2]["source"], "plugin:steps");
    let own_call = &run.topics("tool/call")[0];
    assert_eq!(own_call.source, Source::Plugin("steps".into()));
    assert_eq!(asked[3]["pending"][0]["tool"], "ping");
    assert_eq!(
        (&asked[5]["turns"], &asked[5]["pending"]),
        (&json!(2), &json!([]))
    );
    // It offered the model no tool the first time, and what there is the second.
    let offered: Vec<_> = run
        .model
        .requests()
        .iter()
        .map(|r| r.tools.clone())
        .collect();
    assert_eq!(offered, [vec![], vec!["ping".to_owned()]]);
}

/// A gate that denies every call.
struct Never;

impl Gate for Never {
    fn check(&self, _point: &str, _request: &str) -> Option<Verdict> {
        Some(Verdict::Deny("never".into()))
    }
}

#[tokio::test]
async fn the_gates_are_asked_about_the_models_calls_and_the_loops() {
    let run = looped(
        [call("c1", "ping", &json!({})), say("done")],
        [
            Ok(json!({"do": "call", "tool": "ping"})),
            Ok(json!({"do": "ask"})),
            // The model's call was refused before the loop was asked again.
            Ok(json!({"do": "ask"})),
        ],
    )
    .unwrap();
    run.harness.plugin(plugin_fn("never", &[GATES], |ctx| {
        ctx.injected::<Gates>(GATES)?
            .register(ctx, TOOL_CALL, Arc::new(Never))?;
        Ok(())
    }));

    run.harness.run("hello").await.unwrap();

    assert_eq!(run.topics("tool/start").len(), 0);
    let refused: Vec<Value> = run
        .topics("tool/result")
        .iter()
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .map(|result: Value| result["error"].clone())
        .collect();
    assert_eq!(refused, ["refused", "refused"]);
    assert_eq!(run.asked()[2]["pending"], json!([]));
}

#[tokio::test]
async fn a_step_that_faulted_is_asked_again_once_and_loses_nothing() {
    let fault = || Err(CallError::Failed("trapped".into()));
    let run = looped([say("done")], [fault(), Ok(json!({"do": "ask"}))]).unwrap();
    let outcome = run.harness.run("hello").await.unwrap();
    assert!(matches!(outcome.status, Status::Finished { .. }));
    let asked = run.asked();
    assert_eq!(asked[0], asked[1]);

    let twice = failure(vec![], [fault(), fault()]).await;
    assert!(twice.contains("the loop `steps` failed: "), "{twice}");
    assert!(twice.contains("trapped"), "{twice}");
}

#[tokio::test]
async fn what_cannot_be_done_ends_the_run_and_says_why() {
    let calls = || vec![call("c1", "ping", &json!({}))];
    let ask = || Ok(json!({"do": "ask"}));
    for (replies, answers, why) in [
        (vec![], vec![Ok(json!({"do": "dance"}))], "no step"),
        (
            vec![],
            vec![Ok(json!({"do": "ask", "model": "m"}))],
            "no step",
        ),
        (vec![], vec![Ok(json!({"do": "calls"}))], "there are none"),
        (
            vec![],
            vec![Ok(json!({"do": "say", "text": " "}))],
            "nothing",
        ),
        (
            vec![],
            vec![Ok(json!({"do": "call", "tool": "pong"}))],
            "there is no tool `pong`",
        ),
        (calls(), vec![ask(), ask()], "calls of the model's not made"),
        (vec![say("hi")], vec![ask(), ask()], "nothing new said"),
        (
            vec![],
            vec![Ok(json!({"do": "end", "failed": "I give up"}))],
            "I give up",
        ),
    ] {
        let said = failure(replies, answers).await;
        assert!(said.contains(why), "{why}: {said}");
    }
}

#[tokio::test]
async fn a_loop_that_never_asks_the_model_is_ended() {
    let say = || Ok(json!({"do": "say", "text": "still here"}));
    let said = failure(vec![], (0..200).map(|_| say())).await;
    assert!(
        said.contains("did not ask the model for too long"),
        "{said}"
    );
}

#[tokio::test]
async fn a_loop_is_held_to_the_turns_the_session_has() {
    let ask = Ok(json!({"do": "ask"}));
    let again = Ok(json!({"do": "say", "text": "again"}));
    let run = looped([say("one")], [ask.clone(), again, ask]).unwrap();
    let harness = run.harness.with_max_turns(1);
    let outcome = harness.run("hello").await.unwrap();
    assert_eq!(outcome.status, Status::TurnLimitReached);
}
