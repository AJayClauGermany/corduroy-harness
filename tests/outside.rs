//! What something outside a run may do to one, beyond answering and stopping: begin a
//! session, say more than text, raise a plugin's signal, and be taken on by the host.
//!
//! **Prototypes**, each the least a front end driven by a program and an extension that
//! connects another harness needed (X20 and X21 in `docs/prototypes.md`). Native plugins
//! and a scripted model; no network or LLM.

use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use corduroy_harness::core::call;
use corduroy_harness::core::{
    Context, EventStream, GATES, Gate, Gates, Message, Part, PluginError, Role, SessionId,
    TOOL_CALL, TOOLS, ToolSpec, Tools, Verdict, plugin_fn, tool_fn,
};
use corduroy_harness::scripted::{ScriptedProvider, call as calls, say};
use corduroy_harness::{Answer, Harness, HarnessError, MAIN, OUTSIDE, Outcome, Outside, Status};
use serde_json::{Value, json};

type Failure = Box<dyn std::error::Error>;

/// The plugin these tests act through, as a front end or an extension would.
const EXT: &str = "ext";

/// An extension named [`EXT`] with `ask`, a tool whose result comes with the signal
/// `ext/<call id>`, behind a gate that asks about it if `asking`; `handed` is given the
/// handle an extension has on what is outside a run.
fn extension(
    asking: bool,
    handed: Arc<Mutex<Option<Arc<Outside>>>>,
) -> impl Fn(&mut Context<'_>) -> Result<(), PluginError> {
    move |ctx| {
        *handed.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(ctx.service::<Outside>(OUTSIDE)?);
        let spec = ToolSpec::new("ask", "Ask elsewhere.", r#"{"type":"object"}"#);
        let tool = tool_fn(spec, |_| {
            let id = call::current()
                .and_then(|scope| scope.call)
                .unwrap_or_default();
            if call::wait_for(&format!("{EXT}/{id}")) {
                Ok(String::new())
            } else {
                Ok("it cannot wait".to_owned())
            }
        });
        ctx.service::<Tools>(TOOLS)?
            .register(ctx, "ask", Arc::new(tool))?;
        let gate: Arc<dyn Gate> = Arc::new(move |point: &str, _: &str| {
            (asking && point == TOOL_CALL).then(|| Verdict::Ask("it asks elsewhere".into()))
        });
        ctx.service::<Gates>(GATES)?
            .register(ctx, "careful", gate)?;
        Ok(())
    }
}

/// A harness whose model gives `replies`, with the extension loaded, and the handle it was
/// given.
fn agent(replies: Vec<Message>, asking: bool) -> Result<(Harness, Arc<Outside>), Failure> {
    let model = Arc::new(ScriptedProvider::new(replies));
    let harness = Harness::resume(model, Arc::new(EventStream::new()))?;
    let handed = Arc::default();
    harness.plugin(plugin_fn(
        EXT,
        &[TOOLS, GATES, OUTSIDE],
        extension(asking, Arc::clone(&handed)),
    ));
    let outside = handed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .ok_or("the extension was not handed `Outside`")?;
    Ok((harness, outside))
}

/// The payloads of the events of `session` on `topic`.
fn recorded(harness: &Harness, session: &str, topic: &str) -> Vec<Value> {
    harness
        .events()
        .session(&SessionId::new(session))
        .into_iter()
        .filter(|event| event.topic == topic)
        .filter_map(|event| serde_json::from_str(&event.payload).ok())
        .collect()
}

#[tokio::test]
async fn a_person_begins_a_session_at_a_front_end_and_says_more_than_text() {
    let (harness, outside) = agent(vec![say("a red square")], false).unwrap();
    harness.takes_messages(true);
    let arrivals = harness.arrivals();

    let side = outside.start(EXT, "side").unwrap();
    // The session is the harness's own, and its start says what it was started through.
    assert_eq!(
        recorded(&harness, "side", "session/start"),
        [json!({"via": EXT})]
    );
    assert!(matches!(
        outside.start(EXT, "side"),
        Err(HarnessError::DuplicateSession(_))
    ));
    let picture = Part::Image {
        mime_type: "image/png".to_owned(),
        data: vec![1, 2, 3],
    };
    let said = Message::user().text("what is this?").with(picture.clone());
    outside.say_message(EXT, &side, &said).unwrap();

    // What was said began a run, which the host takes on.
    assert_eq!(arrivals.next().await, side);
    let outcome = harness.take_on(&side).await.unwrap();
    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "a red square".to_owned()
        }
    );
    let first = &outcome.session.conversation()[0];
    assert_eq!(first.parts.len(), 2);
    assert!(first.parts.contains(&picture));
    assert_eq!(recorded(&harness, "side", "message")[0]["via"], EXT);
}

#[tokio::test]
async fn only_what_a_person_says_is_said_and_only_to_a_host_that_takes_it_on() {
    let (harness, outside) = agent(Vec::new(), false).unwrap();
    let main = SessionId::new(MAIN);
    let hello = Message::user().text("hello");

    // A host that runs one prompt and leaves takes nothing from outside.
    let nobody = outside.say_message(EXT, &main, &hello).unwrap_err();
    assert!(nobody.to_string().contains("nobody is here"), "{nobody}");
    harness.takes_messages(true);
    for not_said in [
        Message::new(Role::Assistant).text("I say"),
        Message::user(),
        Message::user().call(corduroy_harness::core::ToolCall::new("c1", "ask", "{}")),
    ] {
        let refused = outside.say_message(EXT, &main, &not_said).unwrap_err();
        assert!(
            refused.to_string().contains("what a person says"),
            "{refused}"
        );
    }
    assert_eq!(recorded(&harness, MAIN, "message"), Vec::<Value>::new());
}

/// Run `prompt` in the main session and, while the run waits, take on what arrives.
async fn run(harness: &Harness, prompt: &str) -> Result<Outcome, Failure> {
    let arrivals = harness.arrivals();
    let mut outcome = harness.run(prompt).await?;
    while matches!(outcome.status, Status::Waiting { .. }) {
        let session = arrivals.next().await;
        outcome = harness.take_on(&session).await?;
    }
    Ok(outcome)
}

#[tokio::test]
async fn a_plugin_raises_a_signal_under_its_own_name_and_the_host_takes_the_run_on() {
    let replies = vec![calls("c1", "ask", &json!({})), say("it said yes")];
    let (harness, outside) = agent(replies, false).unwrap();
    let main = SessionId::new(MAIN);
    let arrivals = harness.arrivals();

    let outcome = harness.run("ask them").await.unwrap();
    assert!(
        matches!(outcome.status, Status::Waiting { .. }),
        "{:?}",
        outcome.status
    );
    // The plugin finds the wait that is its to answer.
    let waits = outside.waits();
    assert_eq!(waits.len(), 1);
    assert_eq!(
        (waits[0].signal.as_str(), waits[0].call.as_str()),
        ("ext/c1", "c1")
    );

    // A signal is the plugin's whose name it carries, and no other's.
    let stolen = outside.signal("other", &main, "ext/c1", "no").unwrap_err();
    assert!(
        stolen
            .to_string()
            .contains("raises only signals named `other/"),
        "{stolen}"
    );
    assert!(outside.signal(EXT, &main, "ext", "no").is_err());
    // One nobody waits for is not recorded.
    assert!(!outside.signal(EXT, &main, "ext/else", "no").unwrap());
    assert_eq!(recorded(&harness, MAIN, "signal"), Vec::<Value>::new());

    assert!(outside.signal(EXT, &main, "ext/c1", "yes").unwrap());
    // It is recorded, and nothing more: the host hears of it and takes the run on.
    assert_eq!(arrivals.next().await, main);
    let outcome = harness.take_on(&main).await.unwrap();
    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "it said yes".to_owned()
        }
    );
    assert_eq!(recorded(&harness, MAIN, "tool/result")[0]["output"], "yes");
    assert_eq!(outside.waits(), Vec::new());
}

#[tokio::test]
async fn a_signal_raised_the_moment_its_wait_is_heard_is_not_lost() {
    // Whoever raises a signal hears of the wait on the thread that recorded it, before the
    // session's own account holds it, and may answer from another thread at once: before
    // the step that recorded the wait is over, or just as the run is found waiting.
    for round in 0..40 {
        let replies = vec![calls("c1", "ask", &json!({})), say("done")];
        let (harness, outside) = agent(replies, false).unwrap();
        let (heard, waits) = mpsc::channel::<SessionId>();
        let heard = Mutex::new(heard);
        let listener = harness.events().subscribe("tool/wait", move |event| {
            let heard = heard.lock().unwrap_or_else(PoisonError::into_inner);
            drop(heard.send(event.session.clone().unwrap_or_else(|| MAIN.into())));
        });
        let raiser = thread::spawn(move || {
            let session = waits.recv().ok()?;
            outside.signal(EXT, &session, "ext/c1", "at once").ok()
        });

        let outcome = run(&harness, "ask them").await.unwrap();

        assert_eq!(raiser.join().unwrap(), Some(true), "round {round}");
        assert_eq!(
            outcome.status,
            Status::Finished {
                answer: "done".to_owned()
            },
            "round {round}"
        );
        assert_eq!(
            recorded(&harness, MAIN, "tool/result")[0]["output"],
            "at once"
        );
        assert_eq!(
            recorded(&harness, MAIN, "turn/end")[0]["status"],
            "finished"
        );
        harness.events().unsubscribe(listener);
    }
}

#[tokio::test]
async fn an_answer_given_the_moment_the_question_is_heard_is_not_lost() {
    for round in 0..40 {
        let replies = vec![calls("c1", "ask", &json!({})), say("refused, then")];
        let (harness, outside) = agent(replies, true).unwrap();
        let (heard, asked) = mpsc::channel::<SessionId>();
        let heard = Mutex::new(heard);
        let listener = harness.events().subscribe("gate/decision", move |event| {
            let heard = heard.lock().unwrap_or_else(PoisonError::into_inner);
            drop(heard.send(event.session.clone().unwrap_or_else(|| MAIN.into())));
        });
        let answerer = thread::spawn(move || {
            let session = asked.recv().ok()?;
            let no = Answer::Deny("not now".to_owned());
            outside.answer(EXT, &session, "c1", &no).ok()
        });

        let outcome = run(&harness, "ask them").await.unwrap();

        assert_eq!(answerer.join().unwrap(), Some(()), "round {round}");
        assert_eq!(
            outcome.status,
            Status::Finished {
                answer: "refused, then".to_owned()
            },
            "round {round}"
        );
        harness.events().unsubscribe(listener);
    }
}

#[tokio::test]
async fn what_the_host_itself_is_given_is_no_arrival() {
    let (harness, outside) = agent(vec![say("hello")], false).unwrap();
    harness.takes_messages(true);
    let arrivals = harness.arrivals();

    // A prompt given to the host is the host's own run already.
    harness.run("hi").await.unwrap();
    // What arrives next is what came from outside, and that alone.
    let side = outside.start(EXT, "side").unwrap();
    outside.say(EXT, &side, "and me").unwrap();
    assert_eq!(arrivals.next().await, side);
    // Once nobody listens, nothing is kept for anyone.
    drop(arrivals);
    let other = outside.start(EXT, "other").unwrap();
    outside.say(EXT, &other, "too late").unwrap();
    let later = harness.arrivals();
    outside.say(EXT, &SessionId::new(MAIN), "now").unwrap();
    assert_eq!(later.next().await, SessionId::new(MAIN));
}
