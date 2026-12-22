//! Compaction: a summary in place of the start of a long conversation.
//!
//! The harness decides *where* a conversation may be cut and records the cut; a plugin
//! decides *when* and writes the summary. A plugin that provides the service named
//! [`COMPACTION`] is asked, before the model is, whether the conversation is due:
//!
//! | Method | Payload | Answer |
//! | --- | --- | --- |
//! | `due` | `{"session", "input_tokens", "messages", "context_tokens", "overflowed"}` | `{"due": true}` or `{"due": false}` |
//! | `summarize` | `{"session", "transcript", "context_tokens"}` | `{"summary": "..."}` |
//!
//! `input_tokens` is what the next model request is expected to take: what the last one
//! took and was answered with, and an estimate, at three bytes of text to a token, of what
//! was added since (of everything, where no request was answered since the last summary).
//! `messages` is how many messages would give way to the summary. `context_tokens` is how
//! much the session's model holds at once, and is there only if the model's description
//! says: a service can then start from a share of it, and keep what it sends a summariser
//! within it. `overflowed` is there, and true, when the session's last run ended because
//! its request was more than the model holds: the conversation is then due whatever the
//! counts say, since nothing but a summary lets the session be used again.
//!
//! The cut falls where a step begins, so no tool call is parted from its result. While a
//! turn is under way and the calls of its last step are answered, the model keeps that
//! step and everything before it gives way, the start of the turn included; what the
//! person asked for is then added to the summary in their own words, since the model no
//! longer sees their message. Otherwise the cut is where the turn began. The summary is
//! stored as a `compaction` event in the step's commit, and
//! the projection hides the summarised messages from the model and puts the summary in their
//! place (see [`session`](crate::session)). With no such service, nothing happens.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::harness::HarnessError;
use crate::layer::{Due, Layer, Taken};
use crate::loops::Run;
use crate::session::{COMPACTION, Effect};

/// What comes between a summary and the request of the turn it was made in.
const REQUEST_NOTE: &str = "\n\nWhat the person asked for, which is still being worked on, in \
their words:\n";
/// Most characters of the person's request kept with a summary.
const REQUEST: usize = 4000;

/// The layer that has the start of a long conversation summarised.
///
/// Before the model is asked, it asks the [`COMPACTION`] service whether that is due, and
/// records the summary if so. The harness registers it as [`Compact::NAME`]; it uses nothing
/// another layer could not.
#[derive(Debug, Clone, Copy, Default)]
pub struct Compact;

impl Compact {
    /// The name the harness registers it under.
    pub const NAME: &str = "compact";
}

#[async_trait]
impl Layer for Compact {
    async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        let harness = run.harness();
        if !matches!(due, Due::Shape(_)) || harness.services().get(COMPACTION).is_none() {
            return Ok(Taken::Left);
        }
        let Some(cut) = run.cut() else {
            return Ok(Taken::Left);
        };
        let session = run.session();
        let context = harness.model_info().context_tokens;
        // What the model holds is said only where it is known.
        let asked = |mut payload: Value| {
            if let (Some(context), Some(fields)) = (context, payload.as_object_mut()) {
                fields.insert("context_tokens".to_owned(), json!(context));
            }
            payload
        };
        let mut question = asked(json!({
            "session": session.id().as_str(),
            "input_tokens": cut.input_tokens,
            "messages": cut.messages,
        }));
        if let (true, Some(fields)) = (cut.overflowed, question.as_object_mut()) {
            fields.insert("overflowed".to_owned(), json!(true));
        }
        // A service that fails, or answers what it should not, leaves the conversation be.
        let answer = run
            .call_service("harness", COMPACTION, "due", &question)
            .await;
        if !answer.is_ok_and(|answer| answer.get("due").and_then(Value::as_bool) == Some(true)) {
            return Ok(Taken::Left);
        }
        let question = asked(json!({
            "session": session.id().as_str(),
            "transcript": run.transcript(&cut),
        }));
        let answer = run
            .call_service("harness", COMPACTION, "summarize", &question)
            .await
            .unwrap_or_default();
        let summary = answer.get("summary").and_then(Value::as_str);
        let Some(summary) = summary.filter(|summary| !summary.trim().is_empty()) else {
            return Ok(Taken::Left);
        };
        let mut summary = summary.to_owned();
        if let Some(asked) = cut.request.filter(|asked| !asked.trim().is_empty()) {
            let asked: String = asked.chars().take(REQUEST).collect();
            summary.push_str(REQUEST_NOTE);
            summary.push_str(&asked);
        }
        Ok(Taken::Record(vec![Effect::Compacted {
            summary,
            keep_from: cut.keep_from,
            by: COMPACTION.to_owned(),
        }]))
    }
}
