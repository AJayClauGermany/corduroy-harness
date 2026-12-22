//! What crosses between the harness and the web page as JSON: events, outcomes, a gate's
//! verdict and a tool's result.
//!
//! Pure functions, so that what the web page is handed is tested natively.

use std::str::FromStr as _;

use corduroy_core::{
    Event, EventId, Grants, Returned, Scope, SessionId, Source, ToolOutput, Verdict,
};
use corduroy_harness::{Answer, Outcome, Piece, Seen, Shown, Status};
use serde_json::{Value, json};

/// `event` as the web page is handed it: its payload parsed where it is JSON, as the log's own
/// lines hold it.
#[must_use]
pub fn event(event: &Event) -> Value {
    let payload = serde_json::from_str::<Value>(&event.payload)
        .unwrap_or_else(|_| Value::from(event.payload.as_str()));
    json!({
        "id": event.id.get(),
        "time": event.time,
        "session": event.session.as_ref().map(SessionId::as_str),
        "source": event.source.to_string(),
        "cause": event.cause.map(EventId::get),
        "topic": event.topic,
        "payload": payload,
    })
}

/// The event [`event`] wrote, read back: how a web page that kept its events (in
/// `sessionStorage`, say) opens the harness over them again.
///
/// # Errors
///
/// Returns why `value` is not an event.
pub fn parse_event(value: &Value) -> Result<Event, String> {
    let id = value
        .get("id")
        .and_then(Value::as_u64)
        .ok_or("an event has no `id`")?;
    let topic = value
        .get("topic")
        .and_then(Value::as_str)
        .ok_or("an event has no `topic`")?;
    let source = value
        .get("source")
        .and_then(Value::as_str)
        .ok_or("an event has no `source`")?;
    let payload = match value.get("payload") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    Ok(Event {
        id: EventId::new(id),
        time: value.get("time").and_then(Value::as_u64).unwrap_or(0),
        session: value
            .get("session")
            .and_then(Value::as_str)
            .map(SessionId::new),
        source: Source::from_str(source).map_err(|error| error.to_string())?,
        cause: value.get("cause").and_then(Value::as_u64).map(EventId::new),
        topic: topic.to_owned(),
        payload,
    })
}

/// Something the [live channel](corduroy_harness::live) showed, as a web page's watcher is
/// handed it.
///
/// It is `{session, type, ...}`, where `type` is `text` or `thinking` (with `text`),
/// `call` (`id`, `name`, `arguments`: more of a tool call being written), `usage`
/// (`input_tokens`, `output_tokens`), `progress` (`call`, `text`: a running tool call's),
/// `restarted` (what was shown of the answer is void) or `missed` (the watcher read too
/// slowly and pieces were let go). Never recorded: the reply is the `message` event.
#[must_use]
pub fn shown(shown: &Shown) -> Value {
    let mut out = match &shown.seen {
        Seen::Piece(Piece::Text(text)) => json!({ "type": "text", "text": text }),
        Seen::Piece(Piece::Thinking(text)) => json!({ "type": "thinking", "text": text }),
        Seen::Piece(Piece::Call(call)) => json!({
            "type": "call",
            "id": call.id,
            "name": call.name,
            "arguments": call.arguments,
        }),
        Seen::Piece(Piece::Usage(usage)) => json!({
            "type": "usage",
            "input_tokens": usage.input_tokens,
            "output_tokens": usage.output_tokens,
        }),
        Seen::Restarted => json!({ "type": "restarted" }),
        Seen::Missed => json!({ "type": "missed" }),
        Seen::Progress { call, text } => json!({ "type": "progress", "call": call, "text": text }),
        // What a later version shows that this one does not know: said, so it is not lost.
        other => json!({ "type": "other", "text": format!("{other:?}") }),
    };
    if let Some(fields) = out.as_object_mut() {
        fields.insert("session".to_owned(), Value::from(shown.session.as_str()));
    }
    out
}

/// How a run ended, as the web page is handed it: `status`, and what goes with it.
#[must_use]
pub fn outcome(outcome: &Outcome) -> Value {
    let session = outcome.session.id().as_str();
    let mut out = match &outcome.status {
        Status::Finished { answer } => json!({ "status": "finished", "answer": answer }),
        Status::CutOff { answer } => json!({ "status": "cut-off", "answer": answer }),
        Status::TurnLimitReached => json!({ "status": "turn-limit" }),
        Status::TimeLimitReached => json!({ "status": "time-limit" }),
        Status::OutputLimitReached => json!({ "status": "output-limit" }),
        Status::Failed { reason } => json!({ "status": "failed", "reason": reason }),
        Status::Stopped => json!({ "status": "stopped" }),
        Status::Yielded => json!({ "status": "yielded" }),
        Status::Waiting { asks, waits } => json!({
            "status": "waiting",
            "asks": asks.iter().map(|ask| json!({
                "session": ask.session.as_str(),
                "call": ask.call,
                "tool": ask.tool,
                "input": ask.input,
                "reason": ask.reason,
                "gate": ask.gate,
            })).collect::<Vec<_>>(),
            "waits": waits.iter().map(|wait| json!({
                "session": wait.session.as_str(),
                "call": wait.call,
                "tool": wait.tool,
                "signal": wait.signal,
            })).collect::<Vec<_>>(),
        }),
        other => json!({ "status": "other", "text": other.to_string() }),
    };
    if let Some(fields) = out.as_object_mut() {
        fields.insert("session".to_owned(), Value::from(session));
    }
    out
}

/// A gate's verdict as the web page writes it: `"allow"`, `{"ask": reason}`, `{"deny":
/// reason}`, or nothing (`null`, `undefined`) for no opinion. Anything else denies: a gate
/// fails closed.
#[must_use]
pub fn verdict(value: &Value) -> Option<Verdict> {
    let reason = |key: &str| {
        value.get(key).map(|reason| {
            reason
                .as_str()
                .map_or_else(|| reason.to_string(), ToOwned::to_owned)
        })
    };
    match value {
        Value::Null => None,
        Value::String(text) if text == "allow" => Some(Verdict::Allow),
        _ => Some(reason("ask").map_or_else(
            || {
                Verdict::Deny(reason("deny").unwrap_or_else(|| {
                    format!("the gate answered `{value}`, which is not a verdict")
                }))
            },
            Verdict::Ask,
        )),
    }
}

/// A person's answer as the web page writes it: `{"allow": true}`, or `{"deny": reason}`.
#[must_use]
pub fn answer(value: &Value) -> Answer {
    if value.get("allow").and_then(Value::as_bool) == Some(true) || value == "allow" {
        return Answer::Allow;
    }
    match value.get("deny").and_then(Value::as_str) {
        Some(reason) if !reason.trim().is_empty() => Answer::Deny(reason.to_owned()),
        _ => Answer::declined(),
    }
}

/// What a tool written in JavaScript returned, as its result.
///
/// Text is as it is, `{"content": [...]}` the log's content blocks, and anything else its
/// JSON. With the blocks, `"returned": {"code", "success"}` says what the work came to (an
/// exit status, say), which leaves the call a success (decided: "What the record promises"
/// in `docs/design.md`).
///
/// # Errors
///
/// Returns why content blocks could not be read.
pub fn output(value: &Value) -> Result<ToolOutput, String> {
    match value {
        Value::String(text) => Ok(text.as_str().into()),
        Value::Null => Ok("".into()),
        other => other.get("content").and_then(Value::as_array).map_or_else(
            || Ok(other.to_string().into()),
            |blocks| {
                let output = corduroy_harness::message::decode_content(blocks)
                    .map_err(|error| error.to_string())?;
                Ok(output.with_returned(returned(other.get("returned"))))
            },
        ),
    }
}

/// What `{"code", "success"}` says a tool's work came to; anything else in it is left out.
fn returned(value: Option<&Value>) -> Returned {
    let mut returned = Returned::new();
    if let Some(code) = value
        .and_then(|value| value.get("code"))
        .and_then(Value::as_i64)
    {
        returned = returned.with_code(code);
    }
    if let Some(success) = value
        .and_then(|value| value.get("success"))
        .and_then(Value::as_bool)
    {
        returned = returned.with_success(success);
    }
    returned
}

/// Grants as the web page writes them: each capability's scope as a list of patterns it
/// allows, as `{"allow": [...], "deny": [...]}`, or as `true` for anything.
///
/// # Errors
///
/// Returns why `value` is not grants.
pub fn grants(value: &Value) -> Result<Grants, String> {
    let fields = value
        .as_object()
        .ok_or("grants are an object, by capability")?;
    let patterns = |list: Option<&Value>| -> Result<Vec<String>, String> {
        list.map_or(Ok(&Vec::new()), |list| {
            list.as_array()
                .ok_or_else(|| format!("`{list}` is not a list of patterns"))
        })?
        .iter()
        .map(|pattern| {
            pattern
                .as_str()
                .map(ToOwned::to_owned)
                .ok_or_else(|| format!("`{pattern}` is not a pattern"))
        })
        .collect()
    };
    let mut grants = Grants::none();
    for (capability, scope) in fields {
        let scope = match scope {
            Value::Bool(true) => Scope::any(),
            Value::Array(_) => patterns(Some(scope))?
                .into_iter()
                .fold(Scope::none(), Scope::allow),
            Value::Object(_) => {
                let allowed = patterns(scope.get("allow"))?
                    .into_iter()
                    .fold(Scope::none(), Scope::allow);
                patterns(scope.get("deny"))?
                    .into_iter()
                    .fold(allowed, Scope::deny)
            }
            _ => return Err(format!("the scope of `{capability}` is not one")),
        };
        grants = grants.grant(capability.clone(), scope);
    }
    if let Some(why) = grants.flaw() {
        return Err(why);
    }
    Ok(grants)
}

#[cfg(test)]
mod tests {
    use super::*;
    use corduroy_core::Draft;

    #[test]
    fn a_result_with_its_blocks_may_say_what_the_work_came_to() {
        let said =
            json!({"content": [{"type": "text", "text": "exit 1"}], "returned": {"code": 1}});
        let output = output(&said).unwrap();
        assert_eq!(output.to_text(), "exit 1");
        assert_eq!(output.returned(), Some(&Returned::new().with_code(1)));
        // Without blocks it is only JSON, as before.
        let plain = output_of(&json!({"returned": {"code": 1}}));
        assert_eq!(plain.returned(), None);
    }

    fn output_of(value: &Value) -> ToolOutput {
        output(value).unwrap()
    }

    #[test]
    fn an_event_reads_back_as_it_was_written() {
        let stream = corduroy_core::EventStream::new().with_clock(|| 1_700);
        let draft = Draft::new(Source::Plugin("web".into()), "web/said")
            .session(SessionId::new("main"))
            .payload(r#"{"text":"hi"}"#);
        stream.emit(draft).unwrap();
        let written = stream
            .read(&corduroy_core::Query::all())
            .unwrap()
            .pop()
            .unwrap();

        let value = event(&written);
        let read = parse_event(&value).unwrap();

        assert_eq!(value["payload"]["text"], "hi");
        assert_eq!(value["source"], "plugin:web");
        assert_eq!(read, written);
    }

    #[test]
    fn a_verdict_is_allow_ask_deny_or_nothing_and_anything_else_denies() {
        assert_eq!(verdict(&json!("allow")), Some(Verdict::Allow));
        assert_eq!(
            verdict(&json!({"ask": "sure?"})),
            Some(Verdict::Ask("sure?".into()))
        );
        assert_eq!(
            verdict(&json!({"deny": "no"})),
            Some(Verdict::Deny("no".into()))
        );
        assert_eq!(verdict(&Value::Null), None);
        assert!(matches!(verdict(&json!(7)), Some(Verdict::Deny(_))));
    }

    #[test]
    fn an_answer_allows_only_when_it_says_so() {
        assert_eq!(answer(&json!({"allow": true})), Answer::Allow);
        assert_eq!(
            answer(&json!({"deny": "not that file"})),
            Answer::Deny("not that file".into())
        );
        assert_eq!(answer(&json!({})), Answer::declined());
    }

    #[test]
    fn grants_are_lists_allow_and_deny_or_anything() {
        let read = json!({"fs-read": ["notes/**"], "state": true,
                          "fs-write": {"allow": ["**"], "deny": ["secret.md"]}});
        let grants = grants(&read).unwrap();

        assert!(grants.check("fs-read", "notes/a.md").is_ok());
        assert!(grants.check("fs-read", "src/a.rs").is_err());
        assert!(grants.check("state", "anything").is_ok());
        assert!(grants.check("fs-write", "a.md").is_ok());
        assert!(grants.check("fs-write", "secret.md").is_err());
        assert!(grants.check("http", "example.com").is_err());
        assert!(super::grants(&json!({"fs-read": 3})).is_err());
    }

    #[test]
    fn what_the_live_channel_shows_is_handed_over_with_its_session() {
        let text = Shown::new(
            SessionId::new("main"),
            Seen::Piece(Piece::Text("Hel".into())),
        );
        let restarted = Shown::new(SessionId::new("child"), Seen::Restarted);

        assert_eq!(
            shown(&text),
            json!({"session": "main", "type": "text", "text": "Hel"})
        );
        assert_eq!(
            shown(&restarted),
            json!({"session": "child", "type": "restarted"})
        );
    }

    #[test]
    fn a_tool_result_is_text_blocks_or_json() {
        assert_eq!(output(&json!("done")).unwrap().to_text(), "done");
        let blocks = json!({"content": [{"type": "text", "text": "a"}]});
        assert_eq!(output(&blocks).unwrap().to_text(), "a");
        assert_eq!(
            output(&json!({"exit": 0})).unwrap().to_text(),
            r#"{"exit":0}"#
        );
    }
}
