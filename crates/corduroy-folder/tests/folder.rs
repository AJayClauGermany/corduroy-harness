//! The folder store: what it keeps, what a crash leaves, and the loop running over it.
//! A prototype; see the crate's documentation. No network or LLM.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use corduroy_core::{
    Draft, Event, EventId, EventStream, GATES, Gates, LogError, Query, SessionId, Source, TOOLS,
    ToolCall, ToolSpec, Tools, Verdict, plugin_fn, tool_fn,
};
use corduroy_folder::{FolderLog, SESSION_REMOVED, SESSION_START, file_name};
use corduroy_harness::scripted::{ScriptedProvider, call, say};
use corduroy_harness::{Answer, Harness, HarnessError, MAIN, Status, removal};
use corduroy_jsonl::line;
use corduroy_test_support::scratch;
use serde_json::json;

fn said(session: &str, text: &str) -> Draft {
    Draft::new(Source::User, "message")
        .session(SessionId::new(session))
        .payload(text)
}

fn started(session: &str) -> Draft {
    Draft::new(Source::Harness, SESSION_START)
        .session(SessionId::new(session))
        .payload("{}")
}

fn of(stream: &EventStream, session: &str) -> Result<Vec<String>, LogError> {
    let events = stream.read(&Query::first(100).session(SessionId::new(session)))?;
    Ok(events.into_iter().map(|event| event.payload).collect())
}

fn session_file(folder: &Path, session: &str) -> Result<std::path::PathBuf, LogError> {
    Ok(folder
        .join("sessions")
        .join(file_name(&SessionId::new(session))?))
}

/// An event as a store is handed one.
fn event(id: u64, session: Option<&str>, source: Source, topic: &str, payload: &str) -> Event {
    Event {
        id: EventId::new(id),
        time: 7,
        session: session.map(SessionId::new),
        source,
        cause: None,
        topic: topic.to_owned(),
        payload: payload.to_owned(),
    }
}

/// A harness over the workspace in `folder` whose model gives `replies`, with `echo`, and
/// how many session files the store has read since it was opened.
fn harness(
    folder: &Path,
    replies: impl IntoIterator<Item = corduroy_core::Message>,
) -> Result<(Harness, Arc<std::sync::atomic::AtomicUsize>), HarnessError> {
    let (log, opened) = FolderLog::open(folder)?;
    let events = opened.stream().with_log(log);
    let model = Arc::new(ScriptedProvider::new(replies));
    let harness = Harness::resume(model, Arc::new(events))?;
    harness.plugin(plugin_fn("echo", &[TOOLS], |ctx| {
        let spec = ToolSpec::new("echo", "Return the input.", r#"{"type":"object"}"#)
            .replay_safe(true)
            .read_only(true);
        let echo = Arc::new(tool_fn(spec, |input| Ok(input.to_owned())));
        ctx.injected::<Tools>(TOOLS)?.register(ctx, "echo", echo)?;
        Ok(())
    }));
    Ok((harness, opened.reads))
}

#[test]
fn a_reopened_folder_hands_over_the_workspace_and_reads_the_rest() {
    let folder = scratch("folder-reopened");
    let stream = corduroy_folder::open(&folder).unwrap();
    stream
        .commit([started("main"), said("main", "one")])
        .unwrap();
    stream
        .emit(Draft::new(Source::Harness, "plugin/active"))
        .unwrap();
    stream
        .commit([started("main/1"), said("main/1", "two")])
        .unwrap();
    stream.emit(said("main", "three")).unwrap();
    let written = stream.events();
    drop(stream);

    let stream = corduroy_folder::open(&folder).unwrap();

    // The stream holds what belongs to no session, and each session's start.
    let held: Vec<u64> = stream.events().iter().map(|event| event.id.get()).collect();
    assert_eq!(held, [1, 3, 4]);
    // A read is complete all the same, in the one order of ids, a page at a time.
    assert_eq!(stream.read(&Query::first(100)).unwrap(), written);
    let page = stream
        .read(&Query::first(2).after(EventId::new(2)))
        .unwrap();
    assert_eq!(page, written[2..4]);
    assert_eq!(of(&stream, "main").unwrap(), ["{}", "one", "three"]);
    assert_eq!(of(&stream, "main/1").unwrap(), ["{}", "two"]);
    // Numbering carries on after the last event stored, which the stream was not handed.
    assert_eq!(stream.emit(said("main", "four")).unwrap().get(), 7);
}

#[test]
fn every_file_is_a_log_the_single_file_store_reads() {
    let folder = scratch("folder-files");
    let stream = corduroy_folder::open(&folder).unwrap();
    stream
        .commit([started("main"), said("main", "one")])
        .unwrap();
    stream.emit(said("main", "two")).unwrap();
    drop(stream);

    let copy = scratch("folder-files-copy").join("main.jsonl");
    fs::copy(session_file(&folder, "main").unwrap(), &copy).unwrap();
    let alone = corduroy_jsonl::open(&copy).unwrap();

    let ids: Vec<u64> = alone.events().iter().map(|event| event.id.get()).collect();
    assert_eq!(ids, [2, 3]);
}

#[test]
fn a_commit_a_crash_kept_from_its_files_is_put_into_them() {
    let folder = scratch("folder-crash");
    let stream = corduroy_folder::open(&folder).unwrap();
    stream
        .commit([started("main"), said("main", "one")])
        .unwrap();
    drop(stream);
    // The next commit got as far as being stored, and into one of its two files, where
    // the write was cut short.
    let commit = [
        event(3, Some("side"), Source::Harness, SESSION_START, "{}"),
        event(4, Some("side"), Source::User, "message", "two"),
        event(5, Some("main"), Source::User, "message", "three"),
    ];
    let stored = format!("{}\n{}\n", line::header(), line::write(&commit));
    fs::write(folder.join("last.jsonl"), stored).unwrap();
    let main = session_file(&folder, "main").unwrap();
    let mut torn = fs::read(&main).unwrap();
    torn.extend_from_slice(br#"[{"id":5,"time":7,"sess"#);
    fs::write(&main, torn).unwrap();

    let stream = corduroy_folder::open(&folder).unwrap();

    assert_eq!(of(&stream, "side").unwrap(), ["{}", "two"]);
    assert_eq!(of(&stream, "main").unwrap(), ["{}", "one", "three"]);
    assert_eq!(stream.emit(said("main", "four")).unwrap().get(), 6);
    drop(stream);
    // Opening it again changes nothing: nothing is put in twice.
    let stream = corduroy_folder::open(&folder).unwrap();
    assert_eq!(of(&stream, "main").unwrap(), ["{}", "one", "three", "four"]);
}

#[test]
fn a_stored_commit_that_cannot_reach_its_file_fails_the_next_one() {
    let folder = scratch("folder-unplaced");
    let stream = corduroy_folder::open(&folder).unwrap();
    // Something is in the way of the session's file.
    let blocked = session_file(&folder, "main").unwrap();
    fs::create_dir(&blocked).unwrap();

    // The commit is stored, in `last.jsonl`, and the stream holds it.
    stream.emit(said("main", "one")).unwrap();
    let main = SessionId::new("main");
    let held = stream
        .events()
        .into_iter()
        .filter(|event| event.session.as_ref() == Some(&main));
    assert_eq!(held.count(), 1);
    // The next cannot be stored while that one is not in its file, and the stream closes.
    assert!(stream.emit(said("main", "two")).is_err());
    assert!(stream.emit(Draft::new(Source::Harness, "other")).is_err());
    drop(stream);

    fs::remove_dir(&blocked).unwrap();
    let stream = corduroy_folder::open(&folder).unwrap();
    assert_eq!(of(&stream, "main").unwrap(), ["one"]);
    assert_eq!(stream.emit(said("main", "two")).unwrap().get(), 2);
}

#[test]
fn a_folder_has_one_writer() {
    let folder = scratch("folder-one-writer");
    let first = corduroy_folder::open(&folder).unwrap();

    let second = corduroy_folder::open(&folder).unwrap_err();

    assert!(second.to_string().contains("cannot lock"), "{second}");
    drop(first);
    corduroy_folder::open(&folder).unwrap();
}

#[test]
fn a_sessions_file_is_named_so_that_any_id_is_a_safe_name() {
    let name = |id: &str| file_name(&SessionId::new(id)).unwrap();
    assert_eq!(name("main"), "s-main.jsonl");
    assert_eq!(name("main/1"), "s-main%2F1.jsonl");
    // Two ids that differ in case, a name Windows reserves, and a way out of the folder.
    assert_ne!(name("Main").to_lowercase(), name("main").to_lowercase());
    assert_eq!(name("con"), "s-con.jsonl");
    assert_eq!(name("../x"), "s-%2E%2E%2Fx.jsonl");
    assert_eq!(name(""), "s-.jsonl");

    // As it stands: an id may be any text, and a store learns of one only in a commit. One
    // too long to name a file refuses the commit, which closes the stream (C13).
    let folder = scratch("folder-names");
    let stream = corduroy_folder::open(&folder).unwrap();
    let long = "é".repeat(60);
    let refused = stream.emit(said(&long, "one")).unwrap_err();
    assert!(refused.to_string().contains("too long"), "{refused}");
    assert!(stream.emit(said("main", "two")).is_err());
}

#[test]
fn removing_a_session_deletes_its_file_and_keeps_one_started_again() {
    let folder = scratch("folder-remove");
    let stream = corduroy_folder::open(&folder).unwrap();
    stream
        .commit([started("main"), said("main", "one")])
        .unwrap();
    stream
        .commit([started("other"), said("other", "two")])
        .unwrap();
    // An add-on's event on the marker's topic is not a marker.
    stream
        .emit(
            Draft::new(Source::Plugin("sly".into()), SESSION_REMOVED)
                .payload(r#"{"session":"other"}"#),
        )
        .unwrap();
    drop(stream);

    let removed = corduroy_folder::remove(&folder, |_| {
        let marker = Draft::new(Source::User, SESSION_REMOVED).payload(r#"{"session":"main"}"#);
        Ok((BTreeSet::from([SessionId::new("main")]), vec![marker]))
    })
    .unwrap();

    assert_eq!(removed, BTreeSet::from([SessionId::new("main")]));
    assert!(!session_file(&folder, "main").unwrap().exists());
    let stream = corduroy_folder::open(&folder).unwrap();
    assert_eq!(of(&stream, "main").unwrap(), Vec::<String>::new());
    assert_eq!(of(&stream, "other").unwrap(), ["{}", "two"]);
    // The marker is numbered after everything the log held, and no id comes back.
    assert_eq!(stream.events().last().unwrap().id.get(), 6);
    stream
        .commit([started("main"), said("main", "again")])
        .unwrap();
    drop(stream);
    // The session started again after its removal is left alone, however often it opens.
    let stream = corduroy_folder::open(&folder).unwrap();
    assert_eq!(of(&stream, "main").unwrap(), ["{}", "again"]);
}

#[test]
fn a_removal_a_crash_interrupted_is_finished_when_the_folder_opens() {
    let folder = scratch("folder-remove-crash");
    let stream = corduroy_folder::open(&folder).unwrap();
    stream
        .commit([started("main"), said("main", "one")])
        .unwrap();
    // The marker was stored and the process ended before the file was deleted.
    stream
        .emit(Draft::new(Source::User, SESSION_REMOVED).payload(r#"{"session":"main"}"#))
        .unwrap();
    drop(stream);
    assert!(session_file(&folder, "main").unwrap().exists());

    let stream = corduroy_folder::open(&folder).unwrap();

    assert!(!session_file(&folder, "main").unwrap().exists());
    let topics: Vec<String> = stream.events().into_iter().map(|e| e.topic).collect();
    assert_eq!(topics, [SESSION_REMOVED]);
}

#[tokio::test]
async fn a_run_stored_in_a_folder_carries_on_in_a_new_process() {
    let folder = scratch("folder-run");
    let (first, _) = harness(
        &folder,
        [
            call("c1", "echo", &json!({"text": "hi"})),
            say("it said hi"),
        ],
    )
    .unwrap();
    first.run("echo hi").await.unwrap();
    drop(first);

    let model = [say("hi, as before")];
    let (second, _) = harness(&folder, model).unwrap();
    let outcome = second.run("what did it say?").await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "hi, as before".into()
        }
    );
    // The first run's prompt, call, result and answer came back from the session's file.
    assert_eq!(outcome.session.conversation().len(), 6);
}

#[tokio::test]
async fn a_call_that_never_ran_is_run_by_the_process_that_finds_it() {
    let folder = scratch("folder-continue");
    let (first, _) = harness(&folder, [call("c1", "echo", &json!({"text": "hi"}))]).unwrap();
    let main = SessionId::new(MAIN);
    first
        .journal(&main)
        .unwrap()
        .record(&corduroy_core::Message::user().text("echo hi"))
        .unwrap();
    first.step(&main).await.unwrap();
    drop(first);

    let (second, _) = harness(&folder, [say("done")]).unwrap();
    let outcome = second.continue_run(&main).await.unwrap();

    assert_eq!(
        outcome.status,
        Status::Finished {
            answer: "done".into()
        }
    );
}

#[tokio::test]
async fn a_session_and_those_it_started_are_removed_as_the_loop_says() {
    let folder = scratch("folder-harness-remove");
    let (first, _) = harness(&folder, [say("one"), say("two")]).unwrap();
    let main = SessionId::new(MAIN);
    first.run("first").await.unwrap();
    first.start_session("main/1", Some(&main)).unwrap();
    first.start_session("keep", None).unwrap();
    first
        .run_in(&SessionId::new("keep"), "second")
        .await
        .unwrap();
    drop(first);

    let removed = corduroy_folder::remove(&folder, |events| {
        removal(events, &main)
            .map(|removal| (removal.sessions, removal.markers))
            .map_err(|error| LogError::new(error.to_string()))
    })
    .unwrap();

    assert_eq!(removed.len(), 2);
    let (second, _) = harness(&folder, []).unwrap();
    let left: Vec<String> = second
        .session_list()
        .into_iter()
        .map(|info| info.id.to_string())
        .collect();
    // The harness starts `main` again when it opens, as it does on an empty log.
    assert_eq!(left, ["keep", "main"]);
    let kept = second.journal(&SessionId::new("keep")).unwrap();
    assert_eq!(kept.session().conversation().len(), 2);
    let again = second.journal(&main).unwrap().session();
    assert_eq!(again.conversation(), []);
}

#[tokio::test]
async fn as_it_stands_opening_a_harness_reads_every_sessions_file() {
    let folder = scratch("folder-opening");
    let (first, _) = harness(&folder, [say("one"), say("two"), say("three")]).unwrap();
    for session in ["a", "b", "c"] {
        first.start_session(session, None).unwrap();
        first.run_in(&SessionId::new(session), "go").await.unwrap();
    }
    drop(first);

    let (second, reads) = harness(&folder, []).unwrap();

    // Opening a workspace is meant not to grow with its history. The store hands over the
    // workspace file alone, and the harness then asks for what it needs with a query that
    // names a topic and no session; the store cannot tell which files hold none of it, and
    // reads all four: `main` and the three started here (C21).
    assert_eq!(reads.load(Ordering::SeqCst), 4);
    drop(second);
}

/// What the model is told after a person refused one of two calls in their own words and
/// allowed the other, each answer given to a process of its own over the store `open`
/// opens.
async fn told_after_two_answers(
    open: impl Fn() -> Result<EventStream, LogError> + Send + Sync,
) -> Result<String, HarnessError> {
    let main = SessionId::new(MAIN);
    let over = |replies: Vec<corduroy_core::Message>| -> Result<_, HarnessError> {
        let model = Arc::new(ScriptedProvider::new(replies));
        let provider: Arc<ScriptedProvider> = Arc::clone(&model);
        let harness = Harness::resume(provider, Arc::new(open()?))?;
        harness.plugin(plugin_fn("asks", &[TOOLS, GATES], |ctx| {
            let spec = ToolSpec::new("echo", "Return the input.", r#"{"type":"object"}"#);
            let echo = Arc::new(tool_fn(spec, |input| Ok(input.to_owned())));
            ctx.injected::<Tools>(TOOLS)?.register(ctx, "echo", echo)?;
            let ask = |_: &str, _: &str| Some(Verdict::Ask("may it?".to_owned()));
            ctx.injected::<Gates>(GATES)?
                .register(ctx, "asks", Arc::new(ask))?;
            Ok(())
        }));
        Ok((harness, model))
    };
    let both = corduroy_core::Message::assistant()
        .call(ToolCall::new("c1", "echo", "{}"))
        .call(ToolCall::new("c2", "echo", "{}"));
    let (first, _) = over(vec![both])?;
    first.run("go").await?;
    drop(first);
    let (second, _) = over(Vec::new())?;
    let refusal = Answer::Deny("use the other one".to_owned());
    second.answer(&main, "c1", refusal).await?;
    drop(second);
    let (third, model) = over(vec![say("done")])?;
    third.answer(&main, "c2", Answer::Allow).await?;
    let requests = model.requests();
    let sent = requests.last().map(|request| request.conversation.clone());
    Ok(sent
        .unwrap_or_default()
        .iter()
        .map(corduroy_core::Message::text_content)
        .collect())
}

#[tokio::test]
async fn a_persons_words_reach_the_model_over_a_folder_as_over_one_file() {
    // A person's words in refusing a call are told to the model as a message of theirs
    // once the calls beside it are done. They are read for that from the log, store and all,
    // so a process that was not the one answered tells the model them over a folder too,
    // whose stream holds only the workspace file (C21). They were once read from what the
    // stream holds, and lost here.
    let file = scratch("folder-memory-file").join("log.jsonl");
    let folder = scratch("folder-memory");

    let over_file = told_after_two_answers(|| corduroy_jsonl::open(&file))
        .await
        .unwrap();
    let over_folder = told_after_two_answers(|| corduroy_folder::open(&folder))
        .await
        .unwrap();

    assert!(over_file.contains("use the other one"), "{over_file}");
    assert!(over_folder.contains("use the other one"), "{over_folder}");
}
