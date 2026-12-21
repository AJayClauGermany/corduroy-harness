//! What each session's model is writing now, kept for the page between its asks: the
//! [live channel](corduroy_harness::live), read from a connection's thread.
//!
//! A preview and nothing else. It is never recorded, and a page that asks seldom finds the
//! start of an answer gone (`missed`); the answer is the `message` event once it is whole.

use std::collections::{BTreeMap, BTreeSet};

use corduroy_harness::core::{Event, EventId, EventStream, Query, SessionId, Source};
use corduroy_harness::session::MESSAGE;
use corduroy_harness::{MODEL_REQUEST, Piece, Seen, Watch, ends_run};
use serde_json::{Value, json};

/// The most of one text kept, in bytes: the end of it, since that is what is being written.
const KEPT: usize = 64 * 1024;

/// One tool call being written.
#[derive(Default)]
struct Calling {
    tool: String,
    input: String,
}

/// What one session's model has written of the answer to its latest request.
#[derive(Default)]
struct Writing {
    /// The id of the `model/request` this answers, or 0 where none was found.
    request: u64,
    text: String,
    thinking: String,
    calls: BTreeMap<String, Calling>,
    /// Whether the start of it was let go before it was read.
    missed: bool,
    /// How many times the request was made again while this was written.
    restarts: u32,
}

/// Add `more` to `text`, keeping its last [`KEPT`] bytes.
fn grow(text: &mut String, more: &str) {
    text.push_str(more);
    if text.len() > KEPT {
        let mut from = text.len() - KEPT;
        while !text.is_char_boundary(from) {
            from += 1;
        }
        text.replace_range(..from, "");
    }
}

impl Writing {
    /// Take in `seen`.
    fn take(&mut self, seen: Seen) {
        match seen {
            Seen::Piece(Piece::Text(text)) => grow(&mut self.text, &text),
            Seen::Piece(Piece::Thinking(text)) => grow(&mut self.thinking, &text),
            Seen::Piece(Piece::Call(piece)) => {
                let call = self.calls.entry(piece.id).or_default();
                if !piece.name.is_empty() {
                    call.tool = piece.name;
                }
                grow(&mut call.input, &piece.arguments);
            }
            Seen::Restarted => {
                *self = Self {
                    request: self.request,
                    restarts: self.restarts + 1,
                    ..Self::default()
                };
            }
            Seen::Missed => self.missed = true,
            _ => {}
        }
    }

    /// It, as JSON.
    fn shown(&self) -> Value {
        let calls: Vec<Value> = self
            .calls
            .iter()
            .map(|(id, call)| json!({"id": id, "tool": call.tool, "input": call.input}))
            .collect();
        json!({
            "request": self.request,
            "text": self.text,
            "thinking": self.thinking,
            "calls": calls,
            "missed": self.missed,
            "restarts": self.restarts,
        })
    }
}

/// Whether the request `request` of `session` has its answer in the log: the model's
/// message, or the end of its run. Not while the log cannot be read.
fn answered(events: &EventStream, session: &str, request: u64) -> bool {
    let answer = |event: &Event| {
        (event.topic == MESSAGE && event.source == Source::Agent) || ends_run(&event.topic)
    };
    let query = Query::first(1)
        .after(EventId::new(request))
        .session(SessionId::new(session));
    events
        .read_where(&query, answer)
        .is_ok_and(|page| !page.is_empty())
}

/// The id of the latest `model/request` of `session` after `after`, if there is one, and
/// the log can be read.
fn newer_request(events: &EventStream, session: &SessionId, after: u64) -> Option<u64> {
    let query = Query::all()
        .after(EventId::new(after))
        .session(session.clone())
        .topics(MODEL_REQUEST);
    events.read(&query).ok()?.last().map(|event| event.id.get())
}

/// The watch the page reads, and what it has read of each session.
pub(super) struct Preview {
    watch: Watch,
    writing: BTreeMap<String, Writing>,
}

impl Preview {
    /// A preview read from `watch`.
    pub(super) const fn new(watch: Watch) -> Self {
        Self {
            watch,
            writing: BTreeMap::new(),
        }
    }

    /// Read what was shown since the last time, and say what each session's model has
    /// written of an answer that is not yet in the log, with the request it answers.
    pub(super) fn read(&mut self, events: &EventStream) -> Value {
        let mut checked = BTreeSet::<SessionId>::new();
        for shown in self.watch.take() {
            let writing = self
                .writing
                .entry(shown.session.as_str().to_owned())
                .or_default();
            // Pieces after a request newer than the one kept are of a new answer.
            let newer = checked
                .insert(shown.session.clone())
                .then(|| newer_request(events, &shown.session, writing.request))
                .flatten();
            if let Some(request) = newer {
                *writing = Writing {
                    request,
                    ..Writing::default()
                };
            }
            writing.take(shown.seen);
        }
        // What is in the log is not a preview any more.
        self.writing
            .retain(|session, writing| !answered(events, session, writing.request));
        let sessions: BTreeMap<&str, Value> = self
            .writing
            .iter()
            .map(|(session, writing)| (session.as_str(), writing.shown()))
            .collect();
        json!({ "sessions": sessions })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_keeps_its_end_on_a_character_boundary() {
        let mut text = String::new();
        grow(&mut text, &"é".repeat(KEPT));
        grow(&mut text, "end");
        assert!(text.len() <= KEPT);
        assert!(text.ends_with("end"));
        assert!(text.starts_with('é'));
    }
}
