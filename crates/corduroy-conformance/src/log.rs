//! The rules of a store for the log: [`Log`](corduroy_core::Log), and the stream it is
//! opened as.
//!
//! A store is checked from outside, through the stream it is opened as, since that is all
//! stores have in common: how one is made and opened is its own. So what is checked is what
//! a second process would see. What a crash in the middle of a write leaves cannot be
//! checked this way, and is the rule that matters most: see `docs/prototypes.md`.

use std::time::{SystemTime, UNIX_EPOCH};

use corduroy_core::{Draft, Event, EventId, EventStream, LogError, Query, SessionId, Source};

use crate::{Broken, hold, note};

/// What was committed is read back as it was, byte for byte, by a stream opened afterwards.
pub const READ_BACK: &str =
    "what was committed is read back as it was, by a stream opened afterwards";
/// Numbering carries on after the last event stored, whatever part the stream was handed.
pub const NUMBERING: &str = "numbering carries on after the last event stored";
/// Times never run backwards, across an opening too.
pub const TIME: &str = "a commit is stamped no earlier than the last one stored";
/// A read is complete, in order of id and paged, whatever the stream holds in memory.
pub const PAGES: &str = "a read is complete, in order and paged, for a session and for topics";
/// A commit of nothing stores nothing and uses no id.
pub const NOTHING: &str = "a commit of nothing stores nothing";
/// A log has one writer: a second opening is refused while the first is open.
pub const ONE_WRITER: &str = "a second opening is refused while the first is open";

/// Every rule [`check`] holds a store to.
pub const RULES: [&str; 6] = [READ_BACK, NUMBERING, TIME, PAGES, NOTHING, ONE_WRITER];

/// Check a store, and return the rules it broke: none, if it keeps them all.
///
/// `fresh` is called once for each rule and gives a way to open a store that holds
/// nothing, in a place of its own; what it gives is called each time that store is opened,
/// and opens the same place again.
pub fn check<O>(fresh: impl Fn() -> O) -> Vec<Broken>
where
    O: Fn() -> Result<EventStream, LogError>,
{
    let mut broken = Vec::new();
    note(&mut broken, READ_BACK, read_back(&fresh()));
    note(&mut broken, NUMBERING, numbering(&fresh()));
    note(&mut broken, TIME, time(&fresh()));
    note(&mut broken, PAGES, pages(&fresh()));
    note(&mut broken, NOTHING, nothing(&fresh()));
    note(&mut broken, ONE_WRITER, one_writer(&fresh()));
    broken
}

fn said(error: &LogError) -> String {
    error.to_string()
}

/// Every event the log behind `stream` holds, read three at a time.
fn all(stream: &EventStream) -> Result<Vec<Event>, String> {
    let mut events: Vec<Event> = Vec::new();
    loop {
        let after = events.last().map_or(EventId::new(0), |event| event.id);
        let page = stream
            .read(&Query::first(3).after(after))
            .map_err(|error| said(&error))?;
        let short = page.len() < 3;
        events.extend(page);
        if short {
            return Ok(events);
        }
    }
}

fn message(session: &str, payload: &str) -> Draft {
    Draft::new(Source::User, "message")
        .session(SessionId::new(session))
        .payload(payload)
}

/// Commits that try what a store may get wrong: payloads that are JSON, JSON written
/// another way and no JSON at all; every source; a cause; session ids no file is named.
fn awkward() -> Vec<Vec<Draft>> {
    let payloads = [
        r#"{"role":"user","parts":[{"type":"text","text":"hi"}]}"#,
        r#"{ "spaced" : 1 }"#,
        r#"{"b":1,"a":2}"#,
        "plain text, no JSON",
        "",
        r#""a JSON string""#,
        "12.50",
        "na\u{ef}ve \u{2603}\nsecond line\ttabbed",
        "null",
    ];
    let sources = [
        Source::User,
        Source::Agent,
        Source::Environment,
        Source::Harness,
        Source::Plugin("some-plugin".to_owned()),
    ];
    let sessions = ["main", "main/1", "Main", "a b:c%d", "con", "..", ""];
    vec![
        payloads
            .iter()
            .map(|payload| message("main", payload))
            .collect(),
        sources
            .into_iter()
            .map(|source| Draft::new(source, "plugin/log").payload("{}"))
            .collect(),
        sessions
            .iter()
            .map(|session| message(session, "{}"))
            .collect(),
        vec![
            message("main", "{}"),
            Draft::new(Source::Agent, "tool/call")
                .session(SessionId::new("main"))
                .payload("{}")
                .cause_in_batch(0),
        ],
    ]
}

fn read_back<O: Fn() -> Result<EventStream, LogError>>(open: &O) -> Result<(), String> {
    let stream = open().map_err(|error| said(&error))?;
    for commit in awkward() {
        stream.commit(commit).map_err(|error| said(&error))?;
    }
    // A stream holds whatever was committed through it.
    let written = stream.events();
    drop(stream);
    let read = all(&open().map_err(|error| said(&error))?)?;
    let differs = written
        .iter()
        .zip(&read)
        .find(|(written, read)| written != read);
    if let Some((written, read)) = differs {
        return Err(format!("`{written:?}` was read back as `{read:?}`"));
    }
    hold(read.len() == written.len(), || {
        format!(
            "{} events were committed and {} read back",
            written.len(),
            read.len()
        )
    })
}

fn numbering<O: Fn() -> Result<EventStream, LogError>>(open: &O) -> Result<(), String> {
    let stream = open().map_err(|error| said(&error))?;
    stream
        .commit([
            Draft::new(Source::Harness, "session/start").session(SessionId::new("main")),
            message("main", "one"),
        ])
        .map_err(|error| said(&error))?;
    // The last event stored is a session's, which a store may keep back from the stream.
    stream
        .emit(message("main", "two"))
        .map_err(|error| said(&error))?;
    drop(stream);
    let stream = open().map_err(|error| said(&error))?;
    let next = stream
        .emit(message("main", "three"))
        .map_err(|error| said(&error))?;
    hold(next.get() == 4, || {
        format!("the fourth event was numbered {next}")
    })
}

fn time<O: Fn() -> Result<EventStream, LogError>>(open: &O) -> Result<(), String> {
    // A clock an hour ahead of the one the second opening reads.
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        });
    let ahead = now.saturating_add(3_600_000);
    let stream = open()
        .map_err(|error| said(&error))?
        .with_clock(move || ahead);
    stream
        .emit(message("main", "one"))
        .map_err(|error| said(&error))?;
    drop(stream);
    let stream = open().map_err(|error| said(&error))?;
    let id = stream
        .emit(message("main", "two"))
        .map_err(|error| said(&error))?;
    let stamped = all(&stream)?
        .into_iter()
        .find(|event| event.id == id)
        .map(|event| event.time);
    hold(stamped.is_some_and(|time| time >= ahead), || {
        format!("an event stored at {ahead} was followed by one stamped {stamped:?}")
    })
}

/// Nine events on two topics, three of no session and three of each of two sessions.
fn varied() -> impl Iterator<Item = Draft> {
    (0..9).map(|number| {
        let topic = if number % 2 == 0 {
            "tool/call"
        } else {
            "tool/result"
        };
        let draft = Draft::new(Source::Agent, topic).payload(number.to_string());
        match number % 3 {
            0 => draft,
            1 => draft.session(SessionId::new("main")),
            _ => draft.session(SessionId::new("main/1")),
        }
    })
}

/// That `read` is the first `limit` events of `written` for which `keep` holds.
fn expect(
    name: &str,
    written: &[Event],
    read: &[Event],
    keep: &dyn Fn(&Event) -> bool,
    limit: usize,
) -> Result<(), String> {
    let wanted: Vec<&Event> = written
        .iter()
        .filter(|event| keep(event))
        .take(limit)
        .collect();
    let ids =
        |events: &[&Event]| -> Vec<u64> { events.iter().map(|event| event.id.get()).collect() };
    let read: Vec<&Event> = read.iter().collect();
    hold(read == wanted, || {
        format!(
            "{name} gave events {:?}, not {:?}",
            ids(&read),
            ids(&wanted)
        )
    })
}

fn pages<O: Fn() -> Result<EventStream, LogError>>(open: &O) -> Result<(), String> {
    let stream = open().map_err(|error| said(&error))?;
    for draft in varied() {
        stream.emit(draft).map_err(|error| said(&error))?;
    }
    let written = stream.events();
    drop(stream);
    let stream = open().map_err(|error| said(&error))?;
    let read = |query: Query| stream.read(&query).map_err(|error| said(&error));
    let child = SessionId::new("main/1");
    expect(
        "the first page",
        &written,
        &read(Query::first(4))?,
        &|_| true,
        4,
    )?;
    let second = read(Query::first(4).after(EventId::new(4)))?;
    expect(
        "the second page",
        &written,
        &second,
        &|event| event.id.get() > 4,
        4,
    )?;
    let of_session = |event: &Event| event.session.as_ref() == Some(&child);
    let session = read(Query::first(9).session(child.clone()))?;
    expect("a session", &written, &session, &of_session, 9)?;
    let results = |event: &Event| event.topic == "tool/result";
    expect(
        "a topic",
        &written,
        &read(Query::first(2).topics("*/result"))?,
        &results,
        2,
    )?;
    // A filter of the caller's own is applied before the limit.
    let fourth = |event: &Event| {
        event
            .payload
            .parse::<u64>()
            .is_ok_and(|number| number % 4 == 0)
    };
    let kept = stream
        .read_where(&Query::first(2), fourth)
        .map_err(|error| said(&error))?;
    expect("a filter", &written, &kept, &fourth, 2)
}

fn nothing<O: Fn() -> Result<EventStream, LogError>>(open: &O) -> Result<(), String> {
    let stream = open().map_err(|error| said(&error))?;
    stream
        .emit(message("main", "one"))
        .map_err(|error| said(&error))?;
    let ids = stream.commit(Vec::new()).map_err(|error| said(&error))?;
    hold(ids.is_empty(), || {
        format!("a commit of nothing gave ids {ids:?}")
    })?;
    drop(stream);
    let stream = open().map_err(|error| said(&error))?;
    let held = all(&stream)?.len();
    hold(held == 1, || {
        format!("one event was committed and {held} read back")
    })?;
    let next = stream
        .emit(message("main", "two"))
        .map_err(|error| said(&error))?;
    hold(next.get() == 2, || {
        format!("the second event was numbered {next}")
    })
}

fn one_writer<O: Fn() -> Result<EventStream, LogError>>(open: &O) -> Result<(), String> {
    let first = open().map_err(|error| said(&error))?;
    let second = open();
    hold(second.is_err(), || "it was opened a second time".to_owned())?;
    drop(second);
    drop(first);
    open()
        .map(drop)
        .map_err(|error| format!("it could not be opened once the first was closed: {error}"))
}
