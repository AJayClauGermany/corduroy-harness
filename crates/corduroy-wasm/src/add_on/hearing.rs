//! What an add-on may hear, held to its `log-read` grant.
//!
//! **A prototype** of D13 in `docs/open-questions.md` (X37 in `docs/prototypes.md`), on only
//! where the runtime is made [`with_granted_hearing`](crate::WasmRuntime::with_granted_hearing).
//! What an add-on may hear is what it may read: an event reaches its `on-event` only where
//! `log-read.read` would return it. Without a grant it hears what is its own: the topics under
//! its name, and the `tool/*` events of its own tools' calls.

use std::collections::BTreeSet;

use corduroy_core::{Event, Grants, Pattern, SessionId};
use serde_json::Value;

use super::host::escaped;

/// The capability hearing is held to.
const LOG_READ: &str = "log-read";

/// What one add-on may hear.
#[derive(Debug)]
pub(super) struct Hearing {
    /// Topics under this, `<add-on>/`, are the add-on's own.
    own_prefix: String,
    /// The names its tools are registered under, as `tool/*` events name them.
    own_tools: BTreeSet<String>,
    grants: Grants,
}

impl Hearing {
    pub(super) fn new(name: &str, own_tools: BTreeSet<String>, grants: Grants) -> Self {
        Self {
            own_prefix: format!("{name}/"),
            own_tools,
            grants,
        }
    }

    /// Why the add-on may not subscribe to `topics`, if it may not: nothing it would hear
    /// through it is its own, and its `log-read` grant reaches no topic the pattern does.
    /// Which sessions it hears is left to delivery, as a read leaves out what it does not
    /// reach.
    pub(super) fn refused(&self, topics: &str) -> Option<String> {
        if topics.starts_with(&self.own_prefix) || topics.starts_with("tool/") {
            return None;
        }
        let reached = self.grants.scope(LOG_READ).is_some_and(|scope| {
            scope.allowed().any(|allowed| {
                // A pattern of `log-read` is `<session>:<topic>`; one with no `:` speaks for
                // the whole resource, a topic included.
                let topic = allowed.split_once(':').map_or(allowed, |(_, topic)| topic);
                Pattern::new(topic).matches(topics) || Pattern::new(topics).matches(topic)
            })
        });
        (!reached).then(|| {
            format!(
                "it subscribes to `{topics}`, which its `log-read` grant does not reach; grant \
                 it, as `log-read = \"*:{topics}\"`, for it to hear that"
            )
        })
    }

    /// Whether the add-on hears `event`.
    pub(super) fn hears(&self, event: &Event) -> bool {
        if event.topic.starts_with(&self.own_prefix) || self.of_own_tool(event) {
            return true;
        }
        let session = event.session.as_ref().map(SessionId::as_str);
        let resource = format!("{}:{}", escaped(session.unwrap_or_default()), event.topic);
        self.grants.check(LOG_READ, &resource).is_ok()
    }

    /// Whether `event` is a `tool/*` event of one of the add-on's own tools.
    fn of_own_tool(&self, event: &Event) -> bool {
        if !event.topic.starts_with("tool/") {
            return false;
        }
        serde_json::from_str::<Value>(&event.payload)
            .ok()
            .and_then(|payload| {
                payload
                    .get("tool")
                    .and_then(Value::as_str)
                    .map(|tool| self.own_tools.contains(tool))
            })
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use corduroy_core::{Draft, EventStream, Query, Scope, Source};

    use super::*;

    fn heard(hearing: &Hearing, session: &str, topic: &str, payload: &str) -> bool {
        let stream = EventStream::new();
        let draft = Draft::new(Source::Harness, topic)
            .session(SessionId::new(session))
            .payload(payload);
        let id = stream.emit(draft).unwrap();
        let event = stream
            .read(&Query::all().topics(topic))
            .unwrap()
            .into_iter()
            .find(|event| event.id == id)
            .unwrap();
        hearing.hears(&event)
    }

    fn own() -> BTreeSet<String> {
        BTreeSet::from(["logger__count".to_owned()])
    }

    #[test]
    fn without_a_grant_an_add_on_hears_only_its_own() {
        let hearing = Hearing::new("logger", own(), Grants::none());

        assert_eq!(hearing.refused("logger/*"), None);
        assert_eq!(hearing.refused("tool/result"), None);
        assert!(hearing.refused("message").is_some());
        assert!(hearing.refused("*").is_some());
        assert!(heard(&hearing, "s", "logger/counted", "{}"));
        assert!(heard(
            &hearing,
            "s",
            "tool/result",
            r#"{"tool":"logger__count"}"#
        ));
        assert!(!heard(&hearing, "s", "tool/result", r#"{"tool":"bash"}"#));
        assert!(!heard(&hearing, "s", "message", "{}"));
    }

    #[test]
    fn a_grant_reaches_its_topics_in_its_sessions() {
        let grants = Grants::none().grant(LOG_READ, Scope::none().allow("main:tool/*"));
        let hearing = Hearing::new("logger", own(), grants);

        assert_eq!(hearing.refused("tool/result"), None);
        assert_eq!(hearing.refused("*"), None);
        assert!(hearing.refused("message").is_some());
        assert!(heard(&hearing, "main", "tool/result", r#"{"tool":"bash"}"#));
        assert!(!heard(
            &hearing,
            "other",
            "tool/result",
            r#"{"tool":"bash"}"#
        ));
    }
}
