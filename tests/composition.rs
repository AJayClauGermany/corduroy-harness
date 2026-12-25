//! The primitives, put together: what happens where two of them meet.
//!
//! Each primitive has tests of its own beside its code. This file is about the seams: a
//! tool made of another tool, a gate over a point a plugin declared, a wait and an ask in
//! one step, a stop that finds a wait, a part taken out while a run leans on it, two
//! sessions at once. Every plugin here is written for the test and goes nowhere else:
//! extensions only, no add-on, no network, no model.
//!
//! A test whose name begins `as_it_stands_` holds down a seam that does not compose today,
//! so that the day it does, the test fails and `docs/prototypes.md` ("What is missing") is
//! changed with it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use corduroy_harness::core::call;
use corduroy_harness::core::{
    CallError, Context, FiberId, FiberState, GATES, Gates, MODELS, Message, Models, PROMPTS,
    PluginError, Prompts, Query, SERVICE_CALL, Service, Services, SessionId, TOOL_CALL, TOOLS,
    ToolError, ToolSpec, Tools, UNDECLARED, Verdict, plugin_fn, tool_fn,
};
use corduroy_harness::{
    Answer, DEFAULT_PROVIDER, Due, Effect, End, Harness, HarnessError, LAYERS, LOOPS, Layer,
    Layers, Loops, MAIN, OUTSIDE, Outside, Provider, Queueing, REACH, Reach, Reached, Run,
    STEP_LIMIT, Status, Step, Taken, as_model, shape_fn,
};
use corduroy_scripted::{ScriptedProvider, call as ask_call, say};
use serde_json::{Value, json};

const ANY: &str = r#"{"type":"object"}"#;

fn spec(name: &str) -> ToolSpec {
    ToolSpec::new(name, "", ANY)
}

fn main_session() -> SessionId {
    SessionId::new(MAIN)
}

/// The topics of `session`, in order.
fn topics(harness: &Harness, session: &SessionId) -> Vec<String> {
    harness
        .events()
        .read(&Query::all().session(session.clone()))
        .unwrap()
        .into_iter()
        .map(|event| event.topic)
        .collect()
}

/// The payloads of `session`'s events on `topic`, parsed.
fn payloads(harness: &Harness, session: &SessionId, topic: &str) -> Vec<Value> {
    harness
        .events()
        .read(&Query::all().session(session.clone()))
        .unwrap()
        .into_iter()
        .filter(|event| event.topic == topic)
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .collect()
}

/// What the tool calls of `session` returned, in order.
fn outputs(harness: &Harness, session: &SessionId) -> Vec<String> {
    payloads(harness, session, "tool/result")
        .into_iter()
        .map(|result| result["output"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn scripted(replies: impl IntoIterator<Item = Message>) -> Arc<ScriptedProvider> {
    Arc::new(ScriptedProvider::new(replies))
}

fn recorded<T: Clone>(cell: &Mutex<T>) -> T {
    cell.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn keep<T>(cell: &Mutex<T>, value: T) {
    *cell.lock().unwrap_or_else(PoisonError::into_inner) = value;
}

// ---------------------------------------------------------------------------------------
// A tool made of another tool.
// ---------------------------------------------------------------------------------------

/// `inner`, which waits for `inner/done`, and `outer`, which calls `inner` through the
/// registry and answers with what it returned.
fn nested_waiting(ctx: &mut Context<'_>) -> Result<(), PluginError> {
    let tools = ctx.injected::<Tools>(TOOLS)?;
    let inner = tool_fn(spec("inner"), |_| {
        if call::wait_for("inner/done") {
            Ok("waiting for inner/done".to_owned())
        } else {
            Ok("could not wait".to_owned())
        }
    });
    tools.register(ctx, "inner", Arc::new(inner))?;
    let registry = Arc::clone(&tools);
    let outer = tool_fn(spec("outer"), move |_| {
        let inner = registry.call("inner", "{}")?;
        Ok(format!("outer saw: {}", inner.to_text()))
    });
    tools.register(ctx, "outer", Arc::new(outer))?;
    Ok(())
}

/// A tool that calls another through the `Tools` registry makes a call inside its own: the
/// inner tool serves the same session and stops with the outer call, but cannot make the
/// outer call wait. Its `wait_for` returns `false`, so it answers now, and the outer tool's
/// answer is the call's result. (Before, the wait landed on the outer call, its answer was
/// dropped, and the run waited for a signal it never asked for: gap 29; B30.)
#[tokio::test]
async fn a_nested_call_cannot_make_the_outer_call_wait() {
    let model = scripted([ask_call("c1", "outer", &json!({})), say("Done.")]);
    let harness = Harness::new(model).unwrap();
    harness.plugin(plugin_fn("nested", &[TOOLS], nested_waiting));

    let outcome = harness.run("go").await.unwrap();

    assert!(
        matches!(outcome.status, Status::Finished { .. }),
        "{:?}",
        outcome.status
    );
    assert_eq!(
        outputs(&harness, &main_session()),
        ["outer saw: could not wait"]
    );
    assert!(!topics(&harness, &main_session()).contains(&"tool/wait".to_owned()));
}

/// `outer`, which hands a task to a child session through a tool it calls, `delegate`.
fn nested_delegating(ctx: &mut Context<'_>) -> Result<(), PluginError> {
    let tools = ctx.injected::<Tools>(TOOLS)?;
    let services = ctx.injected::<Services>(corduroy_harness::core::SERVICES)?;
    let delegate = tool_fn(spec("delegate"), move |input| {
        services
            .call("nested", corduroy_harness::SESSIONS, "start", input)
            .map_err(|error| ToolError::Failed(error.to_string()))
    });
    tools.register(ctx, "delegate", Arc::new(delegate))?;
    let registry = Arc::clone(&tools);
    let outer = tool_fn(spec("outer"), move |_| {
        let handed = registry.call("delegate", r#"{"task":"look"}"#);
        Ok(format!("outer: {handed:?}"))
    });
    tools.register(ctx, "outer", Arc::new(outer))?;
    Ok(())
}

/// A tool called by another cannot start a child session, since nothing would wait for
/// it: it is refused before anything is started, and no child is left behind.
#[tokio::test]
async fn a_nested_call_starts_no_child_session_it_cannot_wait_for() {
    let model = scripted([ask_call("c1", "outer", &json!({})), say("Done.")]);
    let harness = Harness::new(model).unwrap();
    harness.plugin(plugin_fn(
        "nested",
        &[TOOLS, corduroy_harness::core::SERVICES],
        nested_delegating,
    ));

    let outcome = harness.run("go").await.unwrap();

    assert!(
        matches!(outcome.status, Status::Finished { .. }),
        "{:?}",
        outcome.status
    );
    let results = outputs(&harness, &main_session());
    assert!(
        results[0].contains("only while serving a tool call"),
        "{results:?}"
    );
    let sessions: Vec<String> = harness
        .session_list()
        .into_iter()
        .map(|info| info.id.as_str().to_owned())
        .collect();
    assert_eq!(sessions, [MAIN]);
}

/// `rm`, which a gate denies, and `tidy`, which calls `rm` through the registry.
fn nested_gated(ctx: &mut Context<'_>, ran: Arc<AtomicUsize>) -> Result<(), PluginError> {
    let tools = ctx.injected::<Tools>(TOOLS)?;
    let rm = tool_fn(spec("rm"), move |_| {
        ran.fetch_add(1, Ordering::SeqCst);
        Ok("removed")
    });
    tools.register(ctx, "rm", Arc::new(rm))?;
    let registry = Arc::clone(&tools);
    let tidy = tool_fn(spec("tidy"), move |_| {
        Ok(format!("tidied: {}", registry.call("rm", "{}")?.to_text()))
    });
    tools.register(ctx, "tidy", Arc::new(tidy))?;
    let no_rm = |point: &str, request: &str| {
        let request: Value = serde_json::from_str(request).ok()?;
        (point == TOOL_CALL && request["tool"] == "rm")
            .then(|| Verdict::Deny("rm is not allowed".to_owned()))
    };
    ctx.injected::<Gates>(GATES)?
        .register(ctx, "no-rm", Arc::new(no_rm))?;
    Ok(())
}

/// A gate is asked about the calls the loop makes. A tool an extension calls through the
/// `Tools` registry is a function call: no gate is asked and no trail is left, so a gate
/// is not a choke point for what tools are composed of. (The add-on host's `tools.call`
/// does ask the gates, and records a trail with no session.) Gap 30; G31.
#[tokio::test]
async fn as_it_stands_a_nested_call_is_asked_of_no_gate_and_leaves_no_trail() {
    let ran = Arc::new(AtomicUsize::new(0));
    let model = scripted([
        ask_call("c1", "rm", &json!({})),
        ask_call("c2", "tidy", &json!({})),
        say("Done."),
    ]);
    let harness = Harness::new(model).unwrap();
    let counted = Arc::clone(&ran);
    harness.plugin(plugin_fn("nested", &[TOOLS, GATES], move |ctx| {
        nested_gated(ctx, Arc::clone(&counted))
    }));

    let outcome = harness.run("tidy up").await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    let results = outputs(&harness, &main_session());
    assert!(results[0].contains("rm is not allowed"), "{results:?}");
    // The model's own call was denied; the same tool, reached through another, ran.
    assert_eq!(results[1], "tidied: removed");
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    let calls: Vec<Value> = payloads(&harness, &main_session(), "tool/call");
    let tools: Vec<&str> = calls.iter().filter_map(|c| c["tool"].as_str()).collect();
    assert_eq!(tools, ["rm", "tidy"]);
}

/// The same composition through [`Reach`]: the tool reached through another is asked of the
/// gates and leaves its trail, as an add-on's `tools.call` does, so the gate that denied the
/// model's call denies this one too.
#[tokio::test]
async fn a_call_through_reach_is_gated_and_leaves_a_trail() {
    let ran = Arc::new(AtomicUsize::new(0));
    let model = scripted([ask_call("c1", "tidy", &json!({})), say("Done.")]);
    let harness = Harness::new(model).unwrap();
    let counted = Arc::clone(&ran);
    harness.plugin(plugin_fn("reached", &[TOOLS, GATES, REACH], move |ctx| {
        reached_gated(ctx, Arc::clone(&counted))
    }));

    let outcome = harness.run("tidy up").await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    assert_eq!(ran.load(Ordering::SeqCst), 0);
    let calls: Vec<Value> = payloads(&harness, &main_session(), "tool/call");
    let tools: Vec<&str> = calls.iter().filter_map(|c| c["tool"].as_str()).collect();
    assert_eq!(tools, ["tidy", "rm"]);
    let decisions = payloads(&harness, &main_session(), "gate/decision");
    assert!(
        decisions.iter().any(|d| d["tool"] == "rm"
            && d["verdict"] == "deny"
            && d["caller"] == "plugin:reached"),
        "{decisions:?}"
    );
    let results = outputs(&harness, &main_session());
    assert!(
        results.iter().any(|r| r.contains("rm is not allowed")),
        "{results:?}"
    );
}

/// `rm`, which a gate denies, and `tidy`, which calls `rm` through [`Reach`].
fn reached_gated(ctx: &mut Context<'_>, ran: Arc<AtomicUsize>) -> Result<(), PluginError> {
    let tools = ctx.injected::<Tools>(TOOLS)?;
    let rm = tool_fn(spec("rm"), move |_| {
        ran.fetch_add(1, Ordering::SeqCst);
        Ok("removed")
    });
    tools.register(ctx, "rm", Arc::new(rm))?;
    let reached = ctx.injected::<Reach>(REACH)?.for_plugin(ctx.name());
    let tidy = tool_fn(spec("tidy"), move |_| {
        Ok(format!(
            "tidied: {}",
            reached.call_tool("rm", "{}")?.to_text()
        ))
    });
    tools.register(ctx, "tidy", Arc::new(tidy))?;
    let no_rm = |point: &str, request: &str| {
        let request: Value = serde_json::from_str(request).ok()?;
        (point == TOOL_CALL && request["tool"] == "rm")
            .then(|| Verdict::Deny("rm is not allowed".to_owned()))
    };
    ctx.injected::<Gates>(GATES)?
        .register(ctx, "no-rm", Arc::new(no_rm))?;
    Ok(())
}

/// A service an extension calls through [`Reach`] is recorded under the caller, without
/// what it carried; one called on the registry is not.
#[tokio::test]
async fn a_service_call_through_reach_is_recorded_without_its_payload() {
    let harness = Harness::new(scripted([])).unwrap();
    let echo = |_caller: &str, _method: &str, payload: &str| Ok(format!("echo {payload}"));
    harness.services().insert("echo", Arc::new(echo)).unwrap();
    let reach: Arc<Mutex<Option<Reached>>> = Arc::default();
    let kept = Arc::clone(&reach);
    harness.plugin(plugin_fn("caller", &[REACH], move |ctx| {
        let reached = ctx.injected::<Reach>(REACH)?.for_plugin(ctx.name());
        *kept.lock().unwrap_or_else(PoisonError::into_inner) = Some(reached);
        Ok(())
    }));
    let reached = reach
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .unwrap();

    let session = main_session();
    let (answer, _) = call::Serve::session(session.clone())
        .run(|| reached.call_service("echo", "say", "secret words"));
    assert_eq!(answer.unwrap(), "echo secret words");
    let unknown = call::Serve::session(session.clone())
        .run(|| reached.call_service("nothing", "say", "{}"))
        .0;
    assert!(unknown.is_err());

    let recorded = payloads(&harness, &session, SERVICE_CALL);
    assert_eq!(recorded.len(), 2, "{recorded:?}");
    assert_eq!(
        recorded[0],
        json!({"service": "echo", "method": "say", "ok": true})
    );
    assert_eq!(recorded[1]["ok"], false);
    assert!(recorded[1]["error"].is_string());
    assert!(
        !harness
            .events()
            .read(&Query::all().session(session))
            .unwrap()
            .iter()
            .any(|event| event.payload.contains("secret words"))
    );
}

// ---------------------------------------------------------------------------------------
// A decision point a plugin declares, a gate another plugin registers, a tool that asks.
// ---------------------------------------------------------------------------------------

const DEPLOY: &str = "deploys/approve";

/// `deploy`, a tool that asks the gates at `deploys/approve` and, if a gate asks for a
/// person, waits for the signal `deploys/<call>` that brings their answer.
fn deployer(ctx: &mut Context<'_>) -> Result<(), PluginError> {
    let gates = ctx.injected::<Gates>(GATES)?;
    let tools = ctx.injected::<Tools>(TOOLS)?;
    let asking = Arc::clone(&gates);
    let deploy = tool_fn(spec("deploy"), move |input| {
        let decision = asking.decide(DEPLOY, input);
        match decision.map(|decision| (decision.verdict, decision.gate)) {
            None | Some((Verdict::Allow, _)) => Ok("deployed".to_owned()),
            Some((Verdict::Deny(why), gate)) => Err(ToolError::Denied(format!("{gate}: {why}"))),
            Some((Verdict::Ask(why), _)) => {
                let id = call::current()
                    .and_then(|current| current.call)
                    .unwrap_or_default();
                if call::wait_for(&format!("deploys/{id}")) {
                    Ok(format!("waiting for a person: {why}"))
                } else {
                    Err(ToolError::Failed("cannot wait".into()))
                }
            }
        }
    });
    tools.register(ctx, "deploy", Arc::new(deploy))?;
    Ok(())
}

/// The point's owner: declares it and nothing else.
fn declares(ctx: &mut Context<'_>) -> Result<(), PluginError> {
    ctx.injected::<Gates>(GATES)?
        .declare(ctx, DEPLOY, "May this be deployed?")?;
    Ok(())
}

/// A gate at the point: asks a person about production.
fn guards(ctx: &mut Context<'_>) -> Result<(), PluginError> {
    let prod = |point: &str, request: &str| {
        (point == DEPLOY && request.contains("prod"))
            .then(|| Verdict::Ask("production needs a person".to_owned()))
    };
    ctx.injected::<Gates>(GATES)?
        .register(ctx, "prod-guard", Arc::new(prod))?;
    Ok(())
}

/// Three plugins, each knowing only its own part, make a tool that asks a person at a
/// point of its own: the declaration, the gate and the wait compose. Taking the point's
/// owner out leaves the point undeclared, and an undeclared point is denied: the tool
/// fails closed rather than going ahead unguarded.
#[tokio::test]
async fn a_point_one_plugin_declares_is_guarded_by_another_and_asked_by_a_third() {
    let model = scripted([
        ask_call("c1", "deploy", &json!({"to": "prod"})),
        say("Deployed."),
        ask_call("c2", "deploy", &json!({"to": "prod"})),
        say("Could not."),
    ]);
    let harness = Harness::new(model).unwrap();
    let owner = harness.plugin(plugin_fn("deploys", &[GATES], declares));
    harness.plugin(plugin_fn("guard", &[GATES], guards));
    harness.plugin(plugin_fn("deployer", &[GATES, TOOLS], deployer));

    let waiting = harness.run("ship it").await.unwrap();
    let Status::Waiting { waits, .. } = waiting.status else {
        panic!("expected to wait for a person, got {:?}", waiting.status);
    };
    assert_eq!(waits[0].signal, "deploys/c1");
    let done = harness
        .signal(&main_session(), "deploys/c1", "a person said yes")
        .await
        .unwrap();
    assert!(matches!(done.status, Status::Finished { .. }));

    harness.with_app(|app| app.dispose(owner)).unwrap();
    let again = harness.run_in(&main_session(), "again").await.unwrap();
    assert!(matches!(again.status, Status::Finished { .. }));
    let results = outputs(&harness, &main_session());
    assert_eq!(results[0], "a person said yes");
    assert!(results[1].contains(UNDECLARED), "{results:?}");
}

// ---------------------------------------------------------------------------------------
// A wait, an ask and a stop, met in one run.
// ---------------------------------------------------------------------------------------

/// `ci`, which waits for `ci/done`, and `push`, which a gate asks a person about.
fn ci_and_push(ctx: &mut Context<'_>) -> Result<(), PluginError> {
    let tools = ctx.injected::<Tools>(TOOLS)?;
    let ci = tool_fn(spec("ci"), |_| {
        if call::wait_for("ci/done") {
            Ok("started")
        } else {
            Err(ToolError::Failed("cannot wait".into()))
        }
    });
    tools.register(ctx, "ci", Arc::new(ci))?;
    tools.register(
        ctx,
        "push",
        Arc::new(tool_fn(spec("push"), |_| Ok("pushed"))),
    )?;
    let ask_push = |point: &str, request: &str| {
        (point == TOOL_CALL && request.contains(r#""tool":"push""#))
            .then(|| Verdict::Ask("pushing needs a person".to_owned()))
    };
    ctx.injected::<Gates>(GATES)?
        .register(ctx, "ask-push", Arc::new(ask_push))?;
    Ok(())
}

fn both_at_once() -> Message {
    Message::assistant()
        .call(corduroy_harness::core::ToolCall::new("c1", "ci", "{}"))
        .call(corduroy_harness::core::ToolCall::new("c2", "push", "{}"))
}

fn ci_harness() -> Result<Harness, HarnessError> {
    let harness = Harness::new(scripted([both_at_once(), say("All done.")]))?;
    harness.plugin(plugin_fn("ci", &[TOOLS, GATES], ci_and_push));
    harness.answers_asks();
    Ok(harness)
}

/// One step asks for a call that waits for a signal and a call a gate asks a person about.
/// An ask holds every call of its step, so nothing runs, and nothing waits for a signal,
/// until the person has answered; a signal that comes before then is refused. Once
/// answered, the calls run, the one that waits waits, and the run goes on with the signal.
#[tokio::test]
async fn a_wait_and_an_ask_in_one_step_are_settled_one_after_the_other() {
    let harness = ci_harness().unwrap();
    let waiting = harness.run("ship").await.unwrap();
    let Status::Waiting { asks, waits } = waiting.status else {
        panic!("expected to wait, got {:?}", waiting.status);
    };
    assert_eq!((asks.len(), waits.len()), (1, 0), "{asks:?} {waits:?}");
    let early = harness.signal(&main_session(), "ci/done", "green").await;
    assert!(early.is_err(), "{early:?}");

    let answered = harness
        .answer(&main_session(), "c2", Answer::Allow)
        .await
        .unwrap();
    assert!(
        matches!(&answered.status, Status::Waiting { asks, waits } if asks.is_empty() && waits.len() == 1),
        "{:?}",
        answered.status
    );
    let done = harness
        .signal(&main_session(), "ci/done", "green")
        .await
        .unwrap();
    assert!(
        matches!(done.status, Status::Finished { .. }),
        "{:?}",
        done.status
    );
    // The results stand in the order the calls were asked for, not the order they came.
    assert_eq!(payloads(&harness, &main_session(), "tool/result").len(), 2);
    let conversation = harness.journal(&main_session()).unwrap().session();
    let answered: Vec<String> = conversation
        .conversation()
        .iter()
        .flat_map(|message| message.tool_results().map(|r| r.id.clone()))
        .collect();
    assert_eq!(answered, ["c1", "c2"]);
}

/// A stop finds a run whose call waits for a signal, after a person allowed the call
/// beside it: the run ends, and a signal that comes late is refused.
#[tokio::test]
async fn a_stop_ends_a_run_that_waits_for_a_signal_after_an_answer() {
    let harness = ci_harness().unwrap();
    harness.run("ship").await.unwrap();
    harness
        .answer(&main_session(), "c2", Answer::Allow)
        .await
        .unwrap();

    assert!(harness.stop(&main_session()).unwrap());

    let journal = harness.journal(&main_session()).unwrap();
    assert!(!journal.unfinished());
    assert_eq!(journal.awaiting().len(), 0);
    let late = harness.signal(&main_session(), "ci/done", "green").await;
    assert!(late.is_err(), "{late:?}");
    assert_eq!(payloads(&harness, &main_session(), "tool/result").len(), 2);
}

/// A stop finds a run waiting for both a signal and a person: it ends the run, the call a
/// person was asked about never runs, and a signal that comes late is refused.
#[tokio::test]
async fn a_stop_ends_a_run_that_waits_for_a_signal_and_a_person() {
    let harness = ci_harness().unwrap();
    harness.run("ship").await.unwrap();

    assert!(harness.stop(&main_session()).unwrap());

    let journal = harness.journal(&main_session()).unwrap();
    assert!(!journal.unfinished());
    assert_eq!(journal.waiting().len(), 0);
    assert_eq!(journal.awaiting().len(), 0);
    let late = harness.signal(&main_session(), "ci/done", "green").await;
    assert!(late.is_err(), "{late:?}");
    let answer = harness.answer(&main_session(), "c2", Answer::Allow).await;
    assert!(answer.is_err(), "{answer:?}");
    assert!(!outputs(&harness, &main_session()).contains(&"pushed".to_owned()));
    // Each call of the step has a result, so the conversation is whole for the next run.
    assert_eq!(payloads(&harness, &main_session(), "tool/result").len(), 2);
}

/// A message for a session whose run waits for a person is kept, when the host queues
/// messages, and begins the next run once the waiting one is over.
#[tokio::test]
async fn a_message_kept_while_a_run_waits_for_a_person_begins_the_next_run() {
    let model = scripted([both_at_once(), say("All done."), say("And the docs too.")]);
    let harness = Harness::new(model).unwrap();
    harness.plugin(plugin_fn("ci", &[TOOLS, GATES], ci_and_push));
    let outside: Arc<Mutex<Option<Arc<Outside>>>> = Arc::default();
    let kept = Arc::clone(&outside);
    harness.plugin(plugin_fn("front", &[OUTSIDE], move |ctx| {
        keep(&kept, Some(ctx.injected::<Outside>(OUTSIDE)?));
        Ok(())
    }));
    harness.answers_asks();
    harness.takes_messages(true);
    harness.queues_messages(Queueing::AfterRun);

    harness.run("ship").await.unwrap();
    let front = recorded(&outside).unwrap();
    front
        .say("front", &main_session(), "update the docs as well")
        .unwrap();

    harness
        .answer(&main_session(), "c2", Answer::Allow)
        .await
        .unwrap();
    let done = harness
        .signal(&main_session(), "ci/done", "green")
        .await
        .unwrap();
    // The signal finished the waiting run; the kept message begins the next.
    let next = harness.take_on(&main_session()).await.unwrap();
    let answers = [&done.status, &next.status];
    assert!(
        answers.iter().any(|status| matches!(
            status,
            Status::Finished { answer } if answer == "And the docs too."
        )),
        "{answers:?}"
    );
    let ends = topics(&harness, &main_session())
        .into_iter()
        .filter(|topic| topic == "run/end")
        .count();
    assert_eq!(ends, 2);
}

// ---------------------------------------------------------------------------------------
// Layers, each in its turn in a step.
// ---------------------------------------------------------------------------------------

type Trace = Arc<Mutex<Vec<String>>>;

fn note(trace: &Trace, what: impl Into<String>) {
    trace
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(what.into());
}

/// A layer that looks at every point and leaves it.
struct Noting(Trace);

#[async_trait::async_trait]
impl Layer for Noting {
    async fn take(&self, _run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        if matches!(due, Due::Shape(_)) {
            note(&self.0, "looked");
        }
        Ok(Taken::Left)
    }
}

/// A layer that adds a word to the system prompt, and looks at the request as it is sent.
struct Stamping(Trace);

#[async_trait::async_trait]
impl Layer for Stamping {
    async fn take(&self, _run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        Ok(match due {
            Due::Shape(shaped) => {
                note(&self.0, "layer");
                let mut request = shaped.request.clone();
                request.system.push_str(" [stamped]");
                Taken::Changed(request)
            }
            Due::Ask(shaped) => {
                note(&self.0, format!("sent as shaped by {:?}", shaped.by));
                Taken::Left
            }
            _ => Taken::Left,
        })
    }
}

/// Ends the run once there is nothing left to do but ask the model. Of two of them, only the
/// first should ever be asked.
struct Finish(Trace, &'static str);

#[async_trait::async_trait]
impl Layer for Finish {
    async fn take(&self, _run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        assert!(matches!(due, Due::Shape(_)), "already completed: {due:?}");
        note(&self.0, self.1);
        Ok(Taken::Step(Step::End(End::Yielded)))
    }
}

#[tokio::test]
async fn a_layer_that_records_makes_the_step_and_the_first_taker_can_finish_without_a_model() {
    let trace: Trace = Arc::default();
    let harness = Harness::open(Arc::default()).unwrap();
    let layers = harness.layers();
    layers
        .insert("a-look", Arc::new(Noting(Arc::clone(&trace))))
        .unwrap();
    layers
        .insert("check", repeating(1, || Taken::Record(Vec::new())))
        .unwrap();
    for name in ["first", "second"] {
        layers
            .insert(name, Arc::new(Finish(Arc::clone(&trace), name)))
            .unwrap();
    }

    let outcome = harness.run("check").await.unwrap();

    assert_eq!(outcome.status, Status::Yielded);
    assert_eq!(recorded(&trace), ["looked", "looked", "first"]);
    assert_eq!(
        payloads(&harness, &main_session(), "model/request"),
        Vec::<Value>::new()
    );
    assert_eq!(payloads(&harness, &main_session(), "run/end").len(), 1);
}

/// Two layers, each from a plugin of its own, see one step in name order; and what the model
/// is sent carries both changes, as the first sees when it is asked again just before.
#[tokio::test]
async fn two_plugins_layers_each_see_the_step_in_turn() {
    let model = scripted([say("Hello.")]);
    let provider: Arc<dyn Provider> = Arc::<ScriptedProvider>::clone(&model);
    let harness = Harness::new(provider).unwrap();
    let trace: Trace = Arc::default();
    let (shaper, layer) = (Arc::clone(&trace), Arc::clone(&trace));
    harness.plugin(plugin_fn("wording", &[LAYERS], move |ctx| {
        let shaper = Arc::clone(&shaper);
        let shape = shape_fn(move |_run, mut request| {
            note(&shaper, "shaper");
            request.system.push_str(" [shaped]");
            request
        });
        ctx.injected::<Layers>(LAYERS)?
            .register(ctx, "wording/mark", Arc::new(shape))?;
        Ok(())
    }));
    harness.plugin(plugin_fn("layer", &[LAYERS], move |ctx| {
        ctx.injected::<Layers>(LAYERS)?.register(
            ctx,
            "stamping",
            Arc::new(Stamping(Arc::clone(&layer))),
        )?;
        Ok(())
    }));

    let outcome = harness.run("hi").await.unwrap();

    assert!(
        matches!(outcome.status, Status::Finished { .. }),
        "{:?}",
        outcome.status
    );
    assert_eq!(
        recorded(&trace),
        [
            "layer",
            "shaper",
            r#"sent as shaped by ["stamping", "wording/mark"]"#,
        ]
    );
    let sent = model.requests();
    assert!(
        sent[0].system.ends_with(" [stamped] [shaped]"),
        "{:?}",
        sent[0].system
    );
}

// ---------------------------------------------------------------------------------------
// A part taken out while a run leans on it.
// ---------------------------------------------------------------------------------------

/// A tool that asks the plugin tree to take out the plugin whose id is in `target`.
fn remover(
    target: Arc<Mutex<Option<FiberId>>>,
) -> impl Fn(&mut Context<'_>) -> Result<(), PluginError> + Send + Sync {
    move |ctx| {
        let requests = ctx.requests();
        let target = Arc::clone(&target);
        let unplug = tool_fn(spec("unplug"), move |_| {
            recorded(&target).map_or_else(
                || Err(ToolError::Failed("nothing to unplug".into())),
                |id| {
                    requests.dispose(id);
                    Ok("unplugged".to_owned())
                },
            )
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "unplug", Arc::new(unplug))?;
        Ok(())
    }
}

/// The loop a run is driven by is looked up on every step. When the plugin that gave it
/// is taken out partway through, the run ends on record, saying why, and is not left
/// unfinished; the host gets no error.
#[tokio::test]
async fn a_loop_taken_out_mid_run_ends_the_run_on_record() {
    let model = scripted([ask_call("c1", "unplug", &json!({})), say("Never said.")]);
    let harness = Harness::new(model).unwrap().with_loop("plugged");
    let target: Arc<Mutex<Option<FiberId>>> = Arc::default();
    harness.plugin(plugin_fn("remover", &[TOOLS], remover(Arc::clone(&target))));
    let id = harness.plugin(plugin_fn("plugged", &[LOOPS], |ctx| {
        ctx.injected::<Loops>(LOOPS)?.register(
            ctx,
            "plugged",
            Arc::new(corduroy_harness::StandardLoop),
        )?;
        Ok(())
    }));
    keep(&target, Some(id));

    let outcome = harness.run("go").await.unwrap();

    let Status::Failed { reason } = outcome.status else {
        panic!("expected a failed run, got {:?}", outcome.status);
    };
    assert!(reason.contains("plugged"), "{reason}");
    assert!(!harness.journal(&main_session()).unwrap().unfinished());
    assert_eq!(outputs(&harness, &main_session()), ["unplugged"]);
}

/// The provider is looked up on every request too: taken out partway through a run, the
/// next request fails the run on record.
#[tokio::test]
async fn a_provider_taken_out_mid_run_fails_the_run_on_record() {
    let model = scripted([ask_call("c1", "unplug", &json!({})), say("Never said.")]);
    let harness = Harness::open(Arc::default()).unwrap();
    let target: Arc<Mutex<Option<FiberId>>> = Arc::default();
    harness.plugin(plugin_fn("remover", &[TOOLS], remover(Arc::clone(&target))));
    let id = harness.plugin(plugin_fn("model", &[MODELS], move |ctx| {
        let provider: Arc<dyn Provider> = Arc::<ScriptedProvider>::clone(&model);
        ctx.injected::<Models>(MODELS)?
            .register(ctx, DEFAULT_PROVIDER, as_model(provider))?;
        Ok(())
    }));
    keep(&target, Some(id));

    let outcome = harness.run("go").await.unwrap();

    assert!(
        matches!(outcome.status, Status::Failed { .. }),
        "{:?}",
        outcome.status
    );
    assert!(!harness.journal(&main_session()).unwrap().unfinished());
}

/// A plugin that fails partway through `apply` leaves nothing of what it had set up: its
/// prompt part and its first tool go with it, and the tool it collided with stays the
/// other plugin's.
#[tokio::test]
async fn a_plugin_that_fails_halfway_leaves_nothing_behind() {
    let model = scripted([say("Hello.")]);
    let provider: Arc<dyn Provider> = Arc::<ScriptedProvider>::clone(&model);
    let harness = Harness::new(provider).unwrap();
    harness.plugin(plugin_fn("first", &[TOOLS], |ctx| {
        ctx.injected::<Tools>(TOOLS)?.register(
            ctx,
            "shared",
            Arc::new(tool_fn(spec("shared"), |_| Ok("first's"))),
        )?;
        Ok(())
    }));
    let second = harness.plugin(plugin_fn("second", &[TOOLS, PROMPTS], |ctx| {
        let prompt = || Some("from second".to_owned());
        ctx.injected::<Prompts>(PROMPTS)?
            .register(ctx, "second", Arc::new(prompt))?;
        let tools = ctx.injected::<Tools>(TOOLS)?;
        tools.register(ctx, "own", Arc::new(tool_fn(spec("own"), |_| Ok("own"))))?;
        tools.register(
            ctx,
            "shared",
            Arc::new(tool_fn(spec("shared"), |_| Ok("second's"))),
        )?;
        Ok(())
    }));

    harness.run("hi").await.unwrap();

    assert!(matches!(
        harness.with_app(|app| app.state(second).cloned()),
        Some(FiberState::Failed(_))
    ));
    let sent = model.requests();
    assert_eq!(sent[0].tools, ["shared"]);
    assert!(
        !sent[0].system.contains("from second"),
        "{}",
        sent[0].system
    );
}

/// A provision taken away suspends the plugins that inject it, and their tools leave the
/// next request; given again, they come back. Provision, effect and registry compose.
#[tokio::test]
async fn a_provision_withdrawn_takes_its_dependents_tools_and_brings_them_back() {
    struct Counter(AtomicUsize);
    let model = scripted([say("one"), say("two"), say("three")]);
    let provider: Arc<dyn Provider> = Arc::<ScriptedProvider>::clone(&model);
    let harness = Harness::new(provider).unwrap();
    let giver = harness.plugin(plugin_fn("giver", &[], |ctx| {
        ctx.provide("counter", Arc::new(Counter(AtomicUsize::new(0))))?;
        Ok(())
    }));
    harness.plugin(plugin_fn("user-of", &["counter", TOOLS], |ctx| {
        let counter = ctx.injected::<Counter>("counter")?;
        let count = tool_fn(spec("count"), move |_| {
            Ok(counter.0.fetch_add(1, Ordering::SeqCst).to_string())
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "count", Arc::new(count))?;
        Ok(())
    }));

    harness.run("one").await.unwrap();
    harness.with_app(|app| app.dispose(giver)).unwrap();
    harness.run_in(&main_session(), "two").await.unwrap();
    harness.plugin(plugin_fn("giver-again", &[], |ctx| {
        ctx.provide("counter", Arc::new(Counter(AtomicUsize::new(0))))?;
        Ok(())
    }));
    harness.run_in(&main_session(), "three").await.unwrap();

    let offered: Vec<Vec<String>> = model.requests().into_iter().map(|r| r.tools).collect();
    assert_eq!(offered, [vec!["count"], vec![], vec!["count"]]);
}

// ---------------------------------------------------------------------------------------
// Listeners, services and sessions side by side.
// ---------------------------------------------------------------------------------------

/// A listener may emit in answer to what it hears: the event it raises lands on the
/// stream after the one it heard, and nothing waits for itself.
#[tokio::test]
async fn a_listener_raises_an_event_in_answer_to_one_it_hears() {
    let model = scripted([ask_call("c1", "echo", &json!({})), say("Done.")]);
    let harness = Harness::new(model).unwrap();
    harness.plugin(plugin_fn("echo", &[TOOLS], |ctx| {
        ctx.injected::<Tools>(TOOLS)?.register(
            ctx,
            "echo",
            Arc::new(tool_fn(spec("echo"), |_| Ok("echoed"))),
        )?;
        Ok(())
    }));
    harness.plugin(plugin_fn("audit", &[], |ctx| {
        let emitter = ctx.emitter();
        ctx.on("tool/result", move |event| {
            let payload = json!({"heard": event.id.get()}).to_string();
            let session = event.session.clone().unwrap_or_else(main_session);
            emitter.emit_for(&session, "audit/heard", &payload).unwrap();
        });
        Ok(())
    }));

    // A listener that waited for itself would hang here, and nextest would end the test.
    let outcome = harness.run("go").await.unwrap();

    assert!(matches!(outcome.status, Status::Finished { .. }));
    let order = topics(&harness, &main_session());
    let result = order.iter().position(|topic| topic == "tool/result");
    let heard = order.iter().position(|topic| topic == "audit/heard");
    assert!(result < heard && heard.is_some(), "{order:?}");
}

/// Two services that call each other back, each through the registry, do not wait for
/// themselves: the registry is not held while a service runs.
#[test]
fn services_that_call_each_other_back_do_not_wait_for_themselves() {
    let services = Arc::new(Services::new());
    let back = Arc::clone(&services);
    let ping = move |caller: &str, method: &str, payload: &str| -> Result<String, CallError> {
        if method == "again" {
            back.call("ping", "pong", "back", payload)
        } else {
            Ok(format!("ping answered {caller}"))
        }
    };
    let forth = Arc::clone(&services);
    let answer_back = move |_: &str, _: &str, payload: &str| -> Result<String, CallError> {
        forth.call("pong", "ping", "done", payload)
    };
    let ping: Arc<dyn Service> = Arc::new(ping);
    services.insert("ping", ping).unwrap();
    let answer_back: Arc<dyn Service> = Arc::new(answer_back);
    services.insert("pong", answer_back).unwrap();

    assert_eq!(
        services.call("test", "ping", "again", "{}").unwrap(),
        "ping answered pong"
    );
}

/// `park`, which waits for a signal named after the session it was called in.
fn parking(ctx: &mut Context<'_>) -> Result<(), PluginError> {
    let park = tool_fn(spec("park"), |_| {
        let session = call::current().map(|current| current.session);
        let Some(session) = session else {
            return Err(ToolError::Failed("no session".into()));
        };
        if call::wait_for(&format!("park/{session}")) {
            Ok("parked")
        } else {
            Err(ToolError::Failed("cannot wait".into()))
        }
    });
    ctx.injected::<Tools>(TOOLS)?
        .register(ctx, "park", Arc::new(park))?;
    Ok(())
}

/// Two sessions run side by side over one tool: each call knows its own session, waits
/// for its own signal, and is brought its own result.
#[tokio::test]
async fn two_sessions_side_by_side_keep_their_calls_and_signals_apart() {
    let model = scripted([
        ask_call("c1", "park", &json!({})),
        ask_call("c1", "park", &json!({})),
        say("first back"),
        say("second back"),
    ]);
    let harness = Arc::new(Harness::new(model).unwrap());
    harness.plugin(plugin_fn("park", &[TOOLS], parking));
    let (a, b) = (SessionId::new("a"), SessionId::new("b"));
    harness.start_session(a.clone(), None).unwrap();
    harness.start_session(b.clone(), None).unwrap();

    let (first, second) = tokio::join!(harness.run_in(&a, "one"), harness.run_in(&b, "two"));
    assert!(matches!(first.unwrap().status, Status::Waiting { .. }));
    assert!(matches!(second.unwrap().status, Status::Waiting { .. }));

    // Each session waits for its own signal and not the other's.
    assert!(harness.signal(&a, "park/b", "wrong").await.is_err());
    let (first, second) = tokio::join!(
        harness.signal(&a, "park/a", "for a"),
        harness.signal(&b, "park/b", "for b")
    );
    assert!(matches!(first.unwrap().status, Status::Finished { .. }));
    assert!(matches!(second.unwrap().status, Status::Finished { .. }));
    assert_eq!(outputs(&harness, &a), ["for a"]);
    assert_eq!(outputs(&harness, &b), ["for b"]);
}

/// A compaction one layer records hides the earlier turns from what the next reads, as from
/// the model: both read one projection of the session.
#[tokio::test]
async fn what_shapes_a_request_reads_the_session_as_compaction_left_it() {
    struct CompactOnce(AtomicUsize, Arc<corduroy_harness::core::EventStream>);

    #[async_trait::async_trait]
    impl Layer for CompactOnce {
        async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
            // On the second run's first step, hide the first run behind a summary.
            if !matches!(due, Due::Shape(_)) || self.0.fetch_add(1, Ordering::SeqCst) != 1 {
                return Ok(Taken::Left);
            }
            let session = run.session();
            // `Session` says nothing of event ids: the layer reads the stream for the
            // message the turn began with.
            let keep_from = self
                .1
                .read(&Query::all().session(session.id().clone()))?
                .into_iter()
                .filter(|event| event.topic == "message")
                .map(|event| event.id)
                .next_back();
            let Some(keep_from) = keep_from else {
                return Ok(Taken::Left);
            };
            Ok(Taken::Record(vec![Effect::Compacted {
                summary: "they said hello".into(),
                keep_from,
                by: "compact-once".into(),
            }]))
        }
    }

    let model = scripted([say("Hello."), say("Again.")]);
    let provider: Arc<dyn Provider> = Arc::<ScriptedProvider>::clone(&model);
    let harness = Harness::new(provider).unwrap();
    let seen: Arc<Mutex<Vec<usize>>> = Arc::default();
    let shaper_saw = Arc::clone(&seen);
    let stream = Arc::clone(harness.events());
    harness.plugin(plugin_fn("parts", &[LAYERS], move |ctx| {
        let layers = ctx.injected::<Layers>(LAYERS)?;
        layers.register(
            ctx,
            "parts/compact",
            Arc::new(CompactOnce(AtomicUsize::new(0), Arc::clone(&stream))),
        )?;
        let saw = Arc::clone(&shaper_saw);
        let count = shape_fn(move |run, request| {
            saw.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(run.session().for_model().len());
            request
        });
        layers.register(ctx, "parts/count", Arc::new(count))?;
        Ok(())
    }));

    harness.run("hi").await.unwrap();
    harness.run_in(&main_session(), "hi again").await.unwrap();

    let sent: Vec<usize> = model.requests().into_iter().map(|r| r.messages).collect();
    assert_eq!(
        recorded(&seen),
        sent,
        "the shaper and the model read one projection"
    );
}

// ---------------------------------------------------------------------------------------
// What a layer can and cannot make a run do.
// ---------------------------------------------------------------------------------------

/// A layer that says `taken` where the model is about to be asked, until it has done so
/// `times` times.
struct Repeating {
    times: usize,
    done: AtomicUsize,
    taken: fn() -> Taken,
}

#[async_trait::async_trait]
impl Layer for Repeating {
    async fn take(&self, _run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        let shaping = matches!(due, Due::Shape(_));
        if shaping && self.done.fetch_add(1, Ordering::SeqCst) < self.times {
            Ok((self.taken)())
        } else {
            Ok(Taken::Left)
        }
    }
}

fn repeating(times: usize, taken: fn() -> Taken) -> Arc<dyn Layer> {
    Arc::new(Repeating {
        times,
        done: AtomicUsize::new(0),
        taken,
    })
}

/// `Step::Wait` makes a run wait only where a call already waits: no [`Effect`] records a
/// wait, so a layer cannot hold a run between steps (for a person's look at a plan, a rate
/// limit, a time) by itself. The run goes on as if it had recorded nothing. Gap 31; G32.
#[tokio::test]
async fn as_it_stands_a_layer_cannot_make_a_run_wait() {
    let model = scripted([say("Went on.")]);
    let harness = Harness::new(model).unwrap();
    harness
        .layers()
        .insert("hold", repeating(1, || Taken::Step(Step::Wait)))
        .unwrap();

    let outcome = harness.run("go").await.unwrap();

    assert!(
        matches!(outcome.status, Status::Finished { .. }),
        "{:?}",
        outcome.status
    );
    assert_eq!(harness.journal(&main_session()).unwrap().waiting().len(), 0);
}

/// A layer that does something on every step keeps a run going without asking the model, and
/// `max_turns` counts the model's turns, so it does not end such a run. The harness's own
/// bound on steps does, with nothing said by the host, and names the layer.
#[tokio::test]
async fn a_run_whose_steps_never_ask_the_model_is_ended_with_nothing_said_by_the_host() {
    let model = scripted([say("Never asked.")]);
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model)).unwrap();
    harness
        .layers()
        .insert("busy", repeating(usize::MAX, || Taken::Record(Vec::new())))
        .unwrap();

    let outcome = harness.run("go").await.unwrap();

    let Status::Failed { reason } = &outcome.status else {
        panic!("{:?}", outcome.status);
    };
    assert!(
        reason.contains(&format!("{STEP_LIMIT} steps")) && reason.contains("`busy`"),
        "{reason}"
    );
    assert_eq!(model.requests().len(), 0);
}

/// Work done with no model at all is not cut short by the bound: hundreds of steps, each of
/// which records something, on a harness with no provider. A host whose loop takes more than
/// the bound in one run says 0.
#[tokio::test]
async fn long_work_without_a_model_runs_to_its_end() {
    for (steps, limit) in [(500, None), (3000, Some(0))] {
        let harness = Harness::open(Arc::default()).unwrap();
        let harness = match limit {
            Some(limit) => harness.with_step_limit(limit),
            None => harness,
        };
        let layers = harness.layers();
        layers
            .insert("a-work", repeating(steps, || Taken::Record(Vec::new())))
            .unwrap();
        layers
            .insert("b-end", Arc::new(Finish(Arc::default(), "done")))
            .unwrap();

        let outcome = harness.run("work through the list").await.unwrap();

        assert_eq!(outcome.status, Status::Yielded, "after {steps} steps");
    }
}

/// A host says another bound: the run is ended at it, the model never asked, and the session
/// is left with no run under way.
#[tokio::test]
async fn a_step_limit_ends_a_run_whose_steps_never_ask_the_model() {
    let model = scripted([say("Never asked.")]);
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model))
        .unwrap()
        .with_max_turns(2)
        .with_step_limit(50);
    harness
        .layers()
        .insert("busy", repeating(500, || Taken::Record(Vec::new())))
        .unwrap();

    let outcome = harness.run("go").await.unwrap();

    let Status::Failed { reason } = &outcome.status else {
        panic!("{:?}", outcome.status);
    };
    assert!(
        reason.contains("50 steps") && reason.contains("`busy`"),
        "{reason}"
    );
    assert_eq!(model.requests().len(), 0);
    assert!(!harness.journal(&main_session()).unwrap().unfinished());
}

/// The bound counts steps in a row: a model turn starts the count again, so an agent whose
/// every answer calls tools runs to its end under a bound of one step between turns.
#[tokio::test]
async fn a_step_limit_counts_again_from_each_model_turn() {
    let model = scripted([
        ask_call("c1", "push", &json!({})),
        ask_call("c2", "push", &json!({})),
        ask_call("c3", "push", &json!({})),
        say("Pushed three times."),
    ]);
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model))
        .unwrap()
        .with_step_limit(1);
    harness.plugin(plugin_fn("pusher", &[TOOLS], |ctx| {
        let pushed = tool_fn(spec("push"), |_| Ok("pushed"));
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "push", Arc::new(pushed))?;
        Ok(())
    }));

    let outcome = harness.run("push thrice").await.unwrap();

    assert!(
        matches!(outcome.status, Status::Finished { .. }),
        "{:?}",
        outcome.status
    );
    assert_eq!(model.requests().len(), 4);
}

/// The time limit holds before every step, not only before the model is asked: a run
/// whose layer keeps it going without ever asking the model ends at its time.
#[tokio::test]
async fn the_time_limit_ends_a_run_whose_steps_never_ask_the_model() {
    struct Slow;

    #[async_trait::async_trait]
    impl Layer for Slow {
        async fn take(&self, _run: &Run<'_>, _due: &Due) -> Result<Taken, HarnessError> {
            std::thread::sleep(Duration::from_millis(5));
            Ok(Taken::Record(Vec::new()))
        }
    }

    let model = scripted([say("Never asked.")]);
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model))
        .unwrap()
        .with_time_limit(Duration::from_millis(50));
    harness.layers().insert("slow", Arc::new(Slow)).unwrap();

    let outcome = harness.run("go").await.unwrap();

    assert_eq!(outcome.status, Status::TimeLimitReached);
    assert_eq!(model.requests().len(), 0);
    assert!(!harness.journal(&main_session()).unwrap().unfinished());
}

/// A layer that ends a run whose last answer asked for calls leaves those calls
/// answered, so the conversation is whole for the model on the next run.
#[tokio::test]
async fn a_layer_that_ends_a_run_with_calls_asked_for_leaves_the_conversation_whole() {
    struct StopOnCalls;

    #[async_trait::async_trait]
    impl Layer for StopOnCalls {
        async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
            Ok(match due {
                Due::Gate(_) => Taken::Step(Step::End(End::settled(&run.session()))),
                _ => Taken::Left,
            })
        }
    }

    let model = scripted([ask_call("c1", "echo", &json!({})), say("Next run.")]);
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model)).unwrap();
    harness
        .layers()
        .insert("stop-on-calls", Arc::new(StopOnCalls))
        .unwrap();
    harness.plugin(plugin_fn("echo", &[TOOLS], |ctx| {
        ctx.injected::<Tools>(TOOLS)?.register(
            ctx,
            "echo",
            Arc::new(tool_fn(spec("echo"), |_| Ok("echoed"))),
        )?;
        Ok(())
    }));

    let first = harness.run("go").await.unwrap();
    let second = harness.run_in(&main_session(), "again").await.unwrap();

    assert!(
        !matches!(first.status, Status::Waiting { .. }),
        "{:?}",
        first.status
    );
    assert!(
        matches!(second.status, Status::Finished { .. }),
        "{:?}",
        second.status
    );
    // What the model was sent the second time answers every call it had asked for.
    let sent = &model.requests()[1].conversation;
    let asked: Vec<&str> = sent
        .iter()
        .flat_map(|message| message.tool_calls().map(|call| call.id.as_str()))
        .collect();
    let answered: Vec<&str> = sent
        .iter()
        .flat_map(|message| message.tool_results().map(|result| result.id.as_str()))
        .collect();
    assert_eq!(asked, answered, "{sent:?}");
}

// ---------------------------------------------------------------------------------------
// Offered is not allowed; global is not per session.
// ---------------------------------------------------------------------------------------

/// A layer that takes a tool off what the model is offered does not take it out of
/// reach: a call to it, asked for anyway, runs. Only a gate keeps a tool from running.
/// Shaping and gates are orthogonal on purpose, and this is the line between them.
#[tokio::test]
async fn a_tool_a_layer_hides_still_runs_if_asked_for_and_only_a_gate_refuses_it() {
    let model = scripted([ask_call("c1", "hidden", &json!({})), say("Done.")]);
    let harness = Harness::new(Arc::<ScriptedProvider>::clone(&model)).unwrap();
    harness.plugin(plugin_fn("hider", &[TOOLS, LAYERS], |ctx| {
        ctx.injected::<Tools>(TOOLS)?.register(
            ctx,
            "hidden",
            Arc::new(tool_fn(spec("hidden"), |_| Ok("ran"))),
        )?;
        let hide = shape_fn(|_run, mut request| {
            request.tools.retain(|tool| tool.name != "hidden");
            request
        });
        ctx.injected::<Layers>(LAYERS)?
            .register(ctx, "hider/hide", Arc::new(hide))?;
        Ok(())
    }));

    harness.run("go").await.unwrap();

    assert_eq!(model.requests()[0].tools.len(), 0);
    assert_eq!(outputs(&harness, &main_session()), ["ran"]);
}

/// A kernel that keeps one word: `set <word>` and `get`.
#[derive(Default)]
struct Slot(String);

impl corduroy_backends::Kernel for Slot {
    fn exec(
        &mut self,
        code: &str,
        _timeout: Duration,
    ) -> Result<corduroy_backends::Cell, corduroy_backends::KernelError> {
        let output = if let Some(word) = code.strip_prefix("set ") {
            word.clone_into(&mut self.0);
            String::new()
        } else {
            self.0.clone()
        };
        Ok(corduroy_backends::Cell {
            output,
            status: 0,
            truncated: false,
        })
    }

    fn reset(&mut self) {
        self.0.clear();
    }
}

/// A kernel is registered once, by name, for the whole agent: two sessions that use it
/// share its state, as two sessions sharing one shell share its working directory. The
/// session is the unit of concurrency, and nothing gives a session a kernel of its own.
/// Gap 33.
#[tokio::test]
async fn as_it_stands_sessions_share_one_kernel_and_its_state() {
    use corduroy_backends::{Backends, KERNELS, Kernels};
    let model = scripted([
        ask_call("c1", "slot", &json!({"code": "set from-a"})),
        say("a done"),
        ask_call("c1", "slot", &json!({"code": "get"})),
        say("b done"),
    ]);
    let harness = Harness::new(model).unwrap();
    harness.plugin(Backends::new());
    harness.plugin(plugin_fn("slots", &[TOOLS, KERNELS], |ctx| {
        let kernels = ctx.injected::<Kernels>(KERNELS)?;
        kernels.register(ctx, "slot", Arc::new(Mutex::new(Slot::default())))?;
        let slot = tool_fn(spec("slot"), move |input| {
            let input: Value = serde_json::from_str(input)
                .map_err(|error| ToolError::InvalidInput(error.to_string()))?;
            let code = input["code"].as_str().unwrap_or_default();
            kernels
                .exec("slot", code, Duration::from_secs(1))
                .map(|cell| cell.output)
                .map_err(|error| ToolError::Failed(error.to_string()))
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "slot", Arc::new(slot))?;
        Ok(())
    }));
    let (a, b) = (SessionId::new("a"), SessionId::new("b"));
    harness.start_session(a.clone(), None).unwrap();
    harness.start_session(b.clone(), None).unwrap();

    harness.run_in(&a, "remember").await.unwrap();
    harness.run_in(&b, "recall").await.unwrap();

    assert_eq!(outputs(&harness, &b), ["from-a"]);
}

/// A branch taken from a session whose call waits for a signal, at a point before the
/// call, holds no wait: the signal reaches only the session that asked for it.
#[tokio::test]
async fn a_branch_from_before_a_wait_does_not_take_the_wait_with_it() {
    let model = scripted([say("hi"), ask_call("c1", "park", &json!({})), say("back")]);
    let harness = Harness::new(model).unwrap();
    harness.plugin(plugin_fn("park", &[TOOLS], parking));
    harness.run("hello").await.unwrap();
    harness.run_in(&main_session(), "park it").await.unwrap();
    // The model's first answer, where the conversation was whole.
    let first = harness
        .events()
        .read(&Query::all().session(main_session()))
        .unwrap()
        .into_iter()
        .filter(|event| event.topic == "message")
        .nth(1)
        .map(|event| event.id)
        .unwrap();
    let wait = harness
        .events()
        .read(&Query::all().session(main_session()))
        .unwrap()
        .into_iter()
        .find(|event| event.topic == "tool/wait")
        .map(|event| event.id)
        .unwrap();

    // At the wait itself the conversation is not whole, so no branch is taken there.
    let at_wait = harness.branch_session(SessionId::new("late"), &main_session(), wait);
    assert!(at_wait.is_err(), "{at_wait:?}");
    let branch = harness
        .branch_session(SessionId::new("early"), &main_session(), first)
        .unwrap();

    assert_eq!(harness.journal(&branch).unwrap().awaiting().len(), 0);
    assert!(harness.signal(&branch, "park/main", "x").await.is_err());
    let done = harness
        .signal(&main_session(), "park/main", "for main")
        .await
        .unwrap();
    assert!(matches!(done.status, Status::Finished { .. }));
}
