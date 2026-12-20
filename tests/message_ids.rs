//! A message given with an id is recorded once: what reaches a front end twice, or the host
//! twice, is said once, and the repeat is recorded as an event of its own.
//!
//! **A prototype** of what is decided (G30 in `docs/open-questions.md`). Extensions and a
//! scripted model; no network or LLM.

use std::sync::{Arc, Mutex, PoisonError};

use corduroy_harness::core::{EventStream, Message, Query, SessionId, plugin_fn};
use corduroy_harness::scripted::{ScriptedProvider, say};
use corduroy_harness::{
    Delivery, Harness, MAIN, MESSAGE_REPEATED, OUTSIDE, Once, Outside, Queueing, Status,
};
use serde_json::Value;

type Failure = Box<dyn std::error::Error>;

/// The plugins these tests act through, as two front ends would.
const PAGE: &str = "page";
const CHAT: &str = "chat";

/// A harness on `events` whose model gives `replies`, with two front ends loaded, and the
/// handle they were given.
fn agent(
    replies: Vec<Message>,
    events: Arc<EventStream>,
) -> Result<(Harness, Arc<Outside>), Failure> {
    let model = Arc::new(ScriptedProvider::new(replies));
    let harness = Harness::resume(model, events)?;
    let handed: Arc<Mutex<Option<Arc<Outside>>>> = Arc::default();
    for name in [PAGE, CHAT] {
        let handed = Arc::clone(&handed);
        harness.plugin(plugin_fn(name, &[OUTSIDE], move |ctx| {
            *handed.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(ctx.injected::<Outside>(OUTSIDE)?);
            Ok(())
        }));
    }
    let outside = handed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .ok_or("the front ends were not handed `Outside`")?;
    harness.takes_messages(true);
    Ok((harness, outside))
}

/// The payloads of the events of `session` on `topic`.
fn recorded(harness: &Harness, session: &SessionId, topic: &str) -> Vec<Value> {
    harness
        .events()
        .read(&Query::all().session(session.clone()))
        .unwrap()
        .into_iter()
        .filter(|event| event.topic == topic)
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .collect()
}

#[tokio::test]
async fn a_message_delivered_twice_is_said_once_and_the_repeat_is_recorded() {
    let events = Arc::new(EventStream::new());
    let (harness, outside) = agent(vec![say("hi")], Arc::clone(&events)).unwrap();
    let main = SessionId::new(MAIN);
    let hello = Message::user().text("hello");

    let Delivery::Recorded(first) = outside.say_once(PAGE, &main, "1", &hello).unwrap() else {
        panic!("the first delivery was not recorded");
    };
    let outcome = harness.take_on(&main).await.unwrap();
    assert!(matches!(outcome.status, Status::Finished { .. }));

    // Delivered again: a success that names the first, and nothing said or run.
    let again = outside.say_once(PAGE, &main, "1", &hello).unwrap();
    assert_eq!(again, Delivery::Repeated(first));
    let messages = recorded(&harness, &main, "message");
    assert_eq!(messages.len(), 2, "the person's message and the answer");
    assert_eq!(messages[0]["message_id"], "1");
    assert_eq!(messages[0]["via"], PAGE);
    let repeats = recorded(&harness, &main, MESSAGE_REPEATED);
    assert_eq!(repeats.len(), 1);
    assert_eq!(repeats[0]["message_id"], "1");
    assert_eq!(repeats[0]["via"], PAGE);
    assert_eq!(repeats[0]["recorded"], first.get());

    // Another front end that counts from 1 too is not refused: an id is held within its
    // front end.
    assert!(matches!(
        outside.say_once(CHAT, &main, "1", &hello).unwrap(),
        Delivery::Recorded(_)
    ));
}

#[tokio::test]
async fn the_ids_a_session_holds_are_read_back_from_the_log() {
    let events = Arc::new(EventStream::new());
    let main = SessionId::new(MAIN);
    let first = {
        let (harness, outside) = agent(vec![say("hi")], Arc::clone(&events)).unwrap();
        let said = outside
            .say_once(PAGE, &main, "a", &Message::user().text("hello"))
            .unwrap();
        harness.take_on(&main).await.unwrap();
        said
    };
    let Delivery::Recorded(first) = first else {
        panic!("the first delivery was not recorded");
    };

    // A later process, reading the same log, knows the id.
    let (_harness, outside) = agent(Vec::new(), events).unwrap();
    let again = outside
        .say_once(PAGE, &main, "a", &Message::user().text("hello"))
        .unwrap();
    assert_eq!(again, Delivery::Repeated(first));
}

#[tokio::test]
async fn a_message_kept_for_a_busy_session_is_kept_once() {
    let (harness, outside) = agent(vec![say("hi")], Arc::new(EventStream::new())).unwrap();
    let main = SessionId::new(MAIN);
    harness.queues_messages(Queueing::AfterRun);
    // A run that never reached its end makes the session busy.
    harness
        .journal(&main)
        .unwrap()
        .record(&Message::user().text("first"))
        .unwrap();

    let note = Message::user().text("and this");
    let Delivery::Recorded(kept) = outside.say_once(PAGE, &main, "n", &note).unwrap() else {
        panic!("the message was not kept");
    };
    assert_eq!(
        outside.say_once(PAGE, &main, "n", &note).unwrap(),
        Delivery::Repeated(kept)
    );
    assert_eq!(harness.journal(&main).unwrap().queued(), 1);
}

#[tokio::test]
async fn the_host_runs_a_prompt_given_with_an_id_once() {
    let (harness, _outside) = agent(vec![say("done")], Arc::new(EventStream::new())).unwrap();
    let main = SessionId::new(MAIN);
    let prompt = Message::user().text("do it");

    let Once::Ran(outcome) = harness
        .run_message_with_id(&main, prompt.clone(), "job-7")
        .await
        .unwrap()
    else {
        panic!("the prompt was not run");
    };
    assert!(matches!(outcome.status, Status::Finished { .. }));
    let first = harness
        .journal(&main)
        .unwrap()
        .said_as(None, "job-7")
        .unwrap();

    // Given again, it is not run: the model has nothing more to say, and is not asked.
    let again = harness
        .run_message_with_id(&main, prompt, "job-7")
        .await
        .unwrap();
    assert!(matches!(again, Once::Repeated(event) if event == first));
    // A front end's id of the same name is another message.
    assert_eq!(
        harness.journal(&main).unwrap().said_as(Some(PAGE), "job-7"),
        None
    );
    let repeats = recorded(&harness, &main, MESSAGE_REPEATED);
    assert_eq!(repeats.len(), 1);
    assert_eq!(repeats[0].get("via"), None);
}
