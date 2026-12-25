//! A message for a session that is working: kept in the log until its time comes.
//!
//! **A prototype** (see X14 in `docs/prototypes.md`). That such a message waits in the log
//! and starts the next run is decided in `docs/design.md` ("What an extension can reach");
//! saying it before the model's next request is the other way, which the design names and
//! does not promise. Extensions only; no network or LLM.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use corduroy_harness::core::{
    Context, EventStream, Message, Part, PluginError, Query, Role, SessionId, TOOLS, ToolSpec,
    Tools, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::{Harness, HarnessError, MAIN, OUTSIDE, Outside, Queueing, Status};
use serde_json::json;

type Failure = Box<dyn std::error::Error>;

/// What a test holds of an agent: the harness, the handle a front end is given, and what
/// lets the tool `hold` return.
struct Desk {
    harness: Arc<Harness>,
    outside: Arc<Outside>,
    release: Arc<AtomicBool>,
    model: Arc<ScriptedProvider>,
}

/// An extension with `hold`, a tool that works until `release` is set, handed `Outside` as
/// a front end is.
fn front(
    release: Arc<AtomicBool>,
    handed: Arc<Mutex<Option<Arc<Outside>>>>,
) -> impl Fn(&mut Context<'_>) -> Result<(), PluginError> {
    move |ctx| {
        *handed.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(ctx.injected::<Outside>(OUTSIDE)?);
        let release = Arc::clone(&release);
        let spec = ToolSpec::new("hold", "Wait on the line.", r#"{"type":"object"}"#);
        let tool = tool_fn(spec, move |_| {
            while !release.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok("back")
        });
        ctx.injected::<Tools>(TOOLS)?
            .register(ctx, "hold", Arc::new(tool))?;
        Ok(())
    }
}

fn desk(events: Arc<EventStream>, model: ScriptedProvider) -> Result<Desk, Failure> {
    desk_turns(events, model, 50)
}

/// As [`desk`], with the run held to `max_turns`.
fn desk_turns(
    events: Arc<EventStream>,
    model: ScriptedProvider,
    max_turns: u32,
) -> Result<Desk, Failure> {
    let model = Arc::new(model);
    let harness =
        Harness::resume(Arc::<ScriptedProvider>::clone(&model), events)?.with_max_turns(max_turns);
    harness.takes_messages(true);
    let release = Arc::new(AtomicBool::new(false));
    let handed = Arc::default();
    harness.plugin(plugin_fn(
        "front",
        &[TOOLS, OUTSIDE],
        front(Arc::clone(&release), Arc::clone(&handed)),
    ));
    let outside = handed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .ok_or("the extension was not handed `Outside`")?;
    Ok(Desk {
        harness: Arc::new(harness),
        outside,
        release,
        model,
    })
}

fn main_session() -> SessionId {
    SessionId::new(MAIN)
}

fn topics(harness: &Harness) -> Vec<String> {
    harness
        .events()
        .read(&Query::all().session(main_session()))
        .unwrap()
        .into_iter()
        .map(|event| event.topic)
        .collect()
}

/// Wait until a tool call of the main session has begun.
async fn until_a_tool_runs(harness: &Harness) -> Result<(), Failure> {
    while !topics(harness).contains(&"tool/start".to_owned()) {
        tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_millis(2))).await?;
    }
    Ok(())
}

/// What the person said in each request the model was sent, joined.
fn heard(model: &ScriptedProvider) -> Vec<String> {
    model
        .requests()
        .iter()
        .map(|request| {
            request
                .conversation
                .iter()
                .filter(|message| message.role == Role::User)
                .map(Message::text_content)
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_for_a_working_session_waits_and_begins_the_next_run() {
    let script = [
        call("c1", "hold", &json!({})),
        say("Back."),
        say("Cancelled."),
    ];
    let desk = desk(Arc::new(EventStream::new()), ScriptedProvider::new(script)).unwrap();
    desk.harness.queues_messages(Queueing::AfterRun);

    let running = Arc::clone(&desk.harness);
    let run = tokio::spawn(async move { running.run("hold the line").await });
    until_a_tool_runs(&desk.harness).await.unwrap();
    // The session is working. What is said to it now is kept, not refused.
    desk.outside
        .say("front", &main_session(), "never mind, cancel that")
        .unwrap();
    assert_eq!(desk.harness.journal(&main_session()).unwrap().queued(), 1);
    desk.release.store(true, Ordering::SeqCst);
    let outcome = run.await.unwrap().unwrap();

    // The run under way ended as it would have, and the message then began one of its own,
    // which the same driver took to its end.
    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "Cancelled.".to_owned()
        }
    );
    let topics = topics(&desk.harness);
    let ends = topics.iter().filter(|topic| *topic == "run/end").count();
    assert_eq!(ends, 2, "{topics:?}");
    assert_eq!(desk.harness.journal(&main_session()).unwrap().queued(), 0);
    // The model read it only in the second run's request.
    let heard = heard(&desk.model);
    assert!(!heard[1].contains("never mind"), "{heard:?}");
    assert!(heard[2].ends_with("never mind, cancel that"), "{heard:?}");
    // The record says it waited: a `message/waiting`, and the `message` it became, caused
    // by it and naming the plugin it was given through.
    let events = desk
        .harness
        .events()
        .read(&Query::all().session(main_session()))
        .unwrap();
    let waited = events
        .iter()
        .find(|event| event.topic == "message/waiting")
        .expect("no message waited");
    let became = events
        .iter()
        .find(|event| event.topic == "message" && event.cause == Some(waited.id))
        .expect("the message that waited was never said");
    assert!(
        became.payload.contains(r#""via":"front""#),
        "{}",
        became.payload
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_can_be_said_before_the_models_next_request() {
    let script = [call("c1", "hold", &json!({})), say("Cancelled, then.")];
    let desk = desk(Arc::new(EventStream::new()), ScriptedProvider::new(script)).unwrap();
    desk.harness.queues_messages(Queueing::NextRequest);

    let running = Arc::clone(&desk.harness);
    let run = tokio::spawn(async move { running.run("hold the line").await });
    until_a_tool_runs(&desk.harness).await.unwrap();
    desk.outside
        .say("front", &main_session(), "never mind, cancel that")
        .unwrap();
    desk.release.store(true, Ordering::SeqCst);
    let outcome = run.await.unwrap().unwrap();

    // One run: the model read the message with the result of the call it had asked for.
    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "Cancelled, then.".to_owned()
        }
    );
    let topics = topics(&desk.harness);
    let ends = topics.iter().filter(|topic| *topic == "run/end").count();
    assert_eq!(ends, 1, "{topics:?}");
    let heard = heard(&desk.model);
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert!(heard[1].ends_with("never mind, cancel that"), "{heard:?}");
}

/// A message steered in is the same run going on: what the model did before it still
/// counts against the run's limits (decided 6 December 2026, G24).
#[tokio::test(flavor = "multi_thread")]
async fn a_steered_message_carries_the_runs_turn_on() {
    let script = [
        call("c1", "hold", &json!({})),
        call("c2", "hold", &json!({})),
        say("never asked"),
    ];
    let desk = desk_turns(
        Arc::new(EventStream::new()),
        ScriptedProvider::new(script),
        2,
    )
    .unwrap();
    desk.harness.queues_messages(Queueing::NextRequest);

    let running = Arc::clone(&desk.harness);
    let run = tokio::spawn(async move { running.run("hold the line").await });
    until_a_tool_runs(&desk.harness).await.unwrap();
    desk.outside
        .say("front", &main_session(), "and once more")
        .unwrap();
    desk.release.store(true, Ordering::SeqCst);
    let outcome = run.await.unwrap().unwrap();

    // Two model turns in the run, the steered message between them: the limit is reached,
    // where a turn begun again would have asked the model a third time.
    assert_eq!(outcome.status, Status::TurnLimitReached);
    assert_eq!(desk.model.requests().len(), 2);
    assert!(heard(&desk.model)[1].ends_with("and once more"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_waits_outlives_the_process_and_a_stop() {
    let script = [call("c1", "hold", &json!({}))];
    let desk = desk(Arc::new(EventStream::new()), ScriptedProvider::new(script)).unwrap();
    desk.harness.queues_messages(Queueing::AfterRun);

    let running = Arc::clone(&desk.harness);
    let run = tokio::spawn(async move { running.run("hold the line").await });
    until_a_tool_runs(&desk.harness).await.unwrap();
    desk.outside
        .say("front", &main_session(), "do this next")
        .unwrap();
    // A stop ends the run and begins nothing: whoever stopped it takes the session on.
    desk.harness.stop(&main_session()).unwrap();
    desk.release.store(true, Ordering::SeqCst);
    let outcome = run.await.unwrap().unwrap();
    assert_eq!(outcome.status, Status::Stopped);
    assert_eq!(desk.harness.journal(&main_session()).unwrap().queued(), 1);

    // Another process finds the message in the log. Taking the session on begins nothing
    // after a stop (decided 1 December 2026): it waits until the person speaks again, and
    // then follows what they said.
    let events = Arc::new(EventStream::load(
        desk.harness.events().read(&Query::all()).unwrap(),
    ));
    let script = [say("Going on."), say("Done next.")];
    let later = self::desk(events, ScriptedProvider::new(script)).unwrap();
    assert_eq!(later.harness.journal(&main_session()).unwrap().queued(), 1);
    let outcome = later.harness.take_on(&main_session()).await.unwrap();
    assert_eq!(outcome.status, Status::Stopped);
    assert_eq!(later.model.requests().len(), 0);

    let outcome = later
        .harness
        .run_in(&main_session(), "go on")
        .await
        .unwrap();
    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "Done next.".to_owned()
        }
    );
    let heard = heard(&later.model);
    assert!(heard[0].ends_with("go on"), "{heard:?}");
    assert!(heard[1].ends_with("do this next"), "{heard:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn unless_the_host_says_so_such_a_message_is_refused_as_before() {
    let script = [call("c1", "hold", &json!({})), say("Back.")];
    let desk = desk(Arc::new(EventStream::new()), ScriptedProvider::new(script)).unwrap();

    let running = Arc::clone(&desk.harness);
    let run = tokio::spawn(async move { running.run("hold the line").await });
    until_a_tool_runs(&desk.harness).await.unwrap();
    let told = desk.outside.say("front", &main_session(), "never mind");
    assert!(matches!(told, Err(HarnessError::Unfinished(_))), "{told:?}");
    desk.release.store(true, Ordering::SeqCst);
    run.await.unwrap().unwrap();

    assert!(!topics(&desk.harness).contains(&"message/waiting".to_owned()));
}

/// What the last message of request `index` says, a part to an entry.
fn last_said(model: &ScriptedProvider, index: usize) -> Vec<String> {
    let requests = model.requests();
    let last = requests
        .get(index)
        .and_then(|request| request.conversation.last());
    last.map(|last| {
        let texts = last.parts.iter().filter_map(|part| match part {
            Part::Text(text) => Some(text.clone()),
            _ => None,
        });
        texts.collect()
    })
    .unwrap_or_default()
}

/// A model that is told nothing of a stop reads what the person says next as more of the old
/// request, and goes on with what it was stopped from doing.
#[tokio::test(flavor = "multi_thread")]
async fn the_model_is_told_that_it_was_stopped_before_what_is_said_next() {
    let script = [call("c1", "hold", &json!({})), say("Paris."), say("Hello.")];
    let desk = desk(Arc::new(EventStream::new()), ScriptedProvider::new(script)).unwrap();
    let running = Arc::clone(&desk.harness);
    let run = tokio::spawn(async move { running.run("hold the line").await });
    until_a_tool_runs(&desk.harness).await.unwrap();
    desk.harness.stop(&main_session()).unwrap();
    desk.release.store(true, Ordering::SeqCst);
    assert_eq!(run.await.unwrap().unwrap().status, Status::Stopped);

    desk.harness.run("the capital of France?").await.unwrap();
    desk.harness.run("hello").await.unwrap();

    let told = last_said(&desk.model, 1);
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told[0].starts_with("[I stopped you there."), "{told:?}");
    assert_eq!(told[1], "the capital of France?");
    // Only the first thing said after the stop, and nowhere but in what the model is sent.
    assert_eq!(last_said(&desk.model, 2), ["hello"]);
    let session = desk.harness.journal(&main_session()).unwrap().session();
    let texts: Vec<String> = session
        .conversation()
        .iter()
        .map(Message::text_content)
        .collect();
    assert!(
        !texts.iter().any(|text| text.contains("I stopped you")),
        "{texts:?}"
    );
    // Another process reads the same from the log.
    let events = desk.harness.events().read(&Query::all()).unwrap();
    let nothing: [Message; 0] = [];
    let events = Arc::new(EventStream::load(events));
    let later = self::desk(events, ScriptedProvider::new(nothing)).unwrap();
    let reread = later.harness.journal(&main_session()).unwrap().session();
    assert_eq!(reread.for_model(), session.for_model());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_steered_message_is_the_last_thing_read_and_said_to_be_new() {
    let script = [call("c1", "hold", &json!({})), say("Both.")];
    let desk = desk(Arc::new(EventStream::new()), ScriptedProvider::new(script)).unwrap();
    desk.harness.queues_messages(Queueing::NextRequest);
    let running = Arc::clone(&desk.harness);
    let run = tokio::spawn(async move { running.run("hold the line").await });
    until_a_tool_runs(&desk.harness).await.unwrap();
    desk.outside
        .say("front", &main_session(), "and this")
        .unwrap();
    desk.release.store(true, Ordering::SeqCst);
    run.await.unwrap().unwrap();

    let told = last_said(&desk.model, 1);
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(
        told[0].starts_with("[Said by the person while you were working."),
        "{told:?}"
    );
    assert_eq!(told[1], "and this");
}
