//! Which session a command is for, where the command line may not say: a new one for a
//! conversation or a `run`, and the one last spoken in for what looks back at a run.

use std::error::Error;
use std::time::{SystemTime, UNIX_EPOCH};

use corduroy_harness::core::{Event, LogError, Query, SessionId};
use corduroy_harness::{Harness, MAIN, MESSAGE_WAITING, SessionInfo};
use serde_json::Value;

use super::Options;
use crate::report::stamp;

/// The topic of what is said in a session.
const MESSAGE: &str = "message";

/// The most of what was first said in a session that a list shows, in characters.
const SHOWN: usize = 60;

/// A name for a new session nobody named: when it was made, in UTC, and three random bytes,
/// as `20261227-035512-7f3a9c`. Names sort in the order they were made in, and two made in
/// the same second differ.
///
/// # Errors
///
/// If the system gives no random bytes.
pub(super) fn new_name() -> Result<SessionId, Box<dyn Error>> {
    let since = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let mut random = [0; 3];
    getrandom::fill(&mut random).map_err(|error| format!("no random bytes: {error}"))?;
    Ok(name_at(u64::try_from(since.as_millis())?, random))
}

/// The name of a session made at `time`, in milliseconds since the Unix epoch.
fn name_at(time: u64, random: [u8; 3]) -> SessionId {
    let digits: String = stamp(time).chars().filter(char::is_ascii_digit).collect();
    // The date, then the time of day to the second; what is left is the milliseconds.
    let (date, rest) = digits.split_at_checked(8).unwrap_or((&digits, ""));
    let time: String = rest.chars().take(6).collect();
    let [a, b, c] = random;
    SessionId::new(format!("{date}-{time}-{a:02x}{b:02x}{c:02x}"))
}

/// Whether nobody chose the name `id`: it is as [`new_name`] makes one, or the session every
/// harness starts with.
fn unnamed(id: &SessionId) -> bool {
    let is = |part: &str, length: usize, digit: fn(&u8) -> bool| {
        part.len() == length && part.bytes().all(|byte| digit(&byte))
    };
    let parts: Vec<&str> = id.as_str().split('-').collect();
    id.as_str() == MAIN
        || matches!(parts.as_slice(), [date, time, random]
            if is(date, 8, u8::is_ascii_digit)
                && is(time, 6, u8::is_ascii_digit)
                && is(random, 6, u8::is_ascii_hexdigit))
}

/// The session a person speaks in that `id` works for: itself, or the one that started it
/// for a task, however far up.
fn spoken_in(sessions: &[SessionInfo], id: &SessionId) -> SessionId {
    let mut at = id;
    while let Some(parent) = sessions
        .iter()
        .find(|info| info.id == *at && info.task.is_some())
        .and_then(|info| info.parent.as_ref())
    {
        at = parent;
    }
    at.clone()
}

/// Every session of `harness` something was said in, by the person or for them, the one
/// last spoken in first.
fn latest_first(harness: &Harness) -> Result<Vec<SessionId>, Box<dyn Error>> {
    let sessions = harness.session_list();
    let mut found: Vec<SessionId> = Vec::new();
    for event in said(harness)?.iter().rev() {
        if let Some(session) = &event.session {
            let session = spoken_in(&sessions, session);
            // A session taken out of the log may have left a child's events behind.
            if !found.contains(&session) && sessions.iter().any(|info| info.id == session) {
                found.push(session);
            }
        }
    }
    Ok(found)
}

/// Every message in the log, those kept for a later run included.
fn said(harness: &Harness) -> Result<Vec<Event>, LogError> {
    let messages = |event: &Event| [MESSAGE, MESSAGE_WAITING].contains(&event.topic.as_str());
    harness.events().read_where(&Query::all(), messages)
}

/// The session last spoken in; [`MAIN`] in a log nothing was said in.
fn latest(harness: &Harness) -> Result<SessionId, Box<dyn Error>> {
    let latest = latest_first(harness)?.into_iter().next();
    Ok(latest.unwrap_or_else(|| SessionId::new(MAIN)))
}

/// The session last spoken in of those with a run that has not ended, if there is one.
fn unfinished(harness: &Harness) -> Result<Option<SessionId>, Box<dyn Error>> {
    for session in latest_first(harness)? {
        if harness.journal(&session)?.unfinished() {
            return Ok(Some(session));
        }
    }
    Ok(None)
}

/// The session the prompt with the message id `id` was given to at the command, if it was.
fn given(harness: &Harness, id: &str) -> Result<Option<SessionId>, Box<dyn Error>> {
    let given = said(harness)?.into_iter().rev().find(|event| {
        serde_json::from_str::<Value>(&event.payload).is_ok_and(|said| {
            said.get("message_id").is_some_and(|given| given == id) && said.get("via").is_none()
        })
    });
    Ok(given.and_then(|event| event.session))
}

/// The session the command line names, if it does: by `--session`, or as the last by
/// `--last`.
///
/// # Errors
///
/// If the log cannot be read.
pub(super) fn named(
    options: &Options,
    harness: &Harness,
) -> Result<Option<SessionId>, Box<dyn Error>> {
    match &options.session {
        Some(name) => Ok(Some(SessionId::new(name.as_str()))),
        None if options.last => latest(harness).map(Some),
        None => Ok(None),
    }
}

/// The session `command` is for, which is to be started if the log does not have it.
///
/// Unless the command line names one, a conversation and a `run` get a session of their own,
/// but a prompt given again with its id goes to the session it was given to, which knows it
/// was. `continue` and `stop` are for the last session with a run to finish or end, and
/// every other command for the last one spoken in.
///
/// # Errors
///
/// If the log cannot be read, or the system gives no random bytes for a name.
pub(super) fn meant(
    command: &[&str],
    options: &Options,
    harness: &Harness,
) -> Result<SessionId, Box<dyn Error>> {
    if let Some(named) = named(options, harness)? {
        return Ok(named);
    }
    match command {
        [] | ["run", ..] => {
            if let Some(id) = &options.id
                && let Some(session) = given(harness, id)?
            {
                return Ok(session);
            }
            new_name()
        }
        ["continue" | "stop"] => unfinished(harness)?.map_or_else(|| latest(harness), Ok),
        _ => latest(harness),
    }
}

/// What to say, as a session is started that nobody named, of a run another was left in: a
/// new conversation does not take it up.
///
/// # Errors
///
/// If the log cannot be read.
pub(super) fn left(harness: &Harness) -> Result<Option<String>, Box<dyn Error>> {
    Ok(unfinished(harness)?.map(|left| {
        format!(
            "! session `{left}` has a run that has not ended: `corduroy continue` takes it up, \
             `corduroy stop` ends it"
        )
    }))
}

/// The sessions of `harness`, a line each: its id, the session it was started from, and
/// what was first said in it. One that nobody named and nobody spoke in is left out, but
/// for `current`.
///
/// # Errors
///
/// If the log cannot be read.
pub(super) fn listed(
    harness: &Harness,
    current: Option<&SessionId>,
) -> Result<Vec<String>, Box<dyn Error>> {
    let said = said(harness)?;
    let line = |info: SessionInfo| {
        let first = said
            .iter()
            .find(|event| event.session.as_ref() == Some(&info.id));
        let is_current = current == Some(&info.id);
        if first.is_none() && !is_current && unnamed(&info.id) {
            return None;
        }
        let marker = match current {
            Some(_) if is_current => "* ",
            Some(_) => "  ",
            None => "",
        };
        let parent = info.parent.map(|parent| format!(" (from {parent})"));
        let words = first.map(|event| words(&event.payload)).unwrap_or_default();
        let gap = if words.is_empty() { "" } else { "  " };
        let parent = parent.unwrap_or_default();
        Some(format!("{marker}{}{parent}{gap}{words}", info.id))
    };
    Ok(harness
        .session_list()
        .into_iter()
        .filter_map(line)
        .collect())
}

/// The start of the text of a message's payload, on one line.
fn words(payload: &str) -> String {
    let message: Value = serde_json::from_str(payload).unwrap_or_default();
    let text = message
        .get("parts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|part| part.get("text")?.as_str())
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ");
    let mut start: String = text.chars().take(SHOWN).collect();
    if start.len() < text.len() {
        start.push('…');
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_name_says_when_it_was_made_and_is_one_a_session_may_have() {
        // 2026-12-27T03:55:12.345Z
        let name = name_at(1_798_343_712_345, [0x7f, 0x3a, 0x09]);
        assert_eq!(name.as_str(), "20261227-035512-7f3a09");
        assert!(unnamed(&name));
        assert_ne!(new_name().unwrap(), new_name().unwrap());

        let events = std::sync::Arc::new(corduroy_harness::core::EventStream::new());
        let harness = Harness::open(events).unwrap();
        harness.start_session(name, None).unwrap();
    }

    #[test]
    fn a_name_a_person_gave_is_not_taken_for_one_that_was_made() {
        for name in [
            "side",
            "2026-12-27",
            "20261227-035512",
            "20261227-035512-7f3a09/1",
        ] {
            assert!(!unnamed(&SessionId::new(name)), "{name}");
        }
    }

    #[test]
    fn a_list_shows_the_start_of_what_was_said_on_one_line() {
        let payload = r#"{"role":"user","parts":[{"type":"text","text":"fix\n the  parser"}]}"#;
        assert_eq!(words(payload), "fix the parser");
        let long = format!(r#"{{"parts":[{{"text":"{}"}}]}}"#, "é".repeat(61));
        assert_eq!(words(&long), format!("{}…", "é".repeat(60)));
        assert_eq!(words("not json"), "");
    }
}
