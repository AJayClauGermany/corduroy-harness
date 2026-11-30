//! What the record says, as the protocol's `session/update`s and stop reasons.
//!
//! Each function here makes one piece of what a client is told from what an event holds.
//! Nothing here reads or writes anything, so what the mapping is can be read off the tests.

use serde_json::{Value, json};

use super::content::text;

/// The most of a tool's result a client is sent, in bytes. The log has it whole.
const RESULT_BYTES: usize = 64 * 1024;

/// The most of a tool call's input its title shows, in characters.
const TITLE_CHARS: usize = 80;

/// A piece of text of the kind `kind` (`agent_message_chunk`, `agent_thought_chunk`,
/// `user_message_chunk`), as part of the message `message`.
pub(super) fn chunk(kind: &str, said: &str, message: &str) -> Value {
    json!({
        "sessionUpdate": kind,
        "content": {"type": "text", "text": said},
        "messageId": message,
    })
}

/// What a client shows a tool call as: its tool and the start of its input, on one line.
pub(super) fn title(tool: &str, input: &Value, within: Option<&str>) -> String {
    let written = input.to_string();
    let mut shown: String = written.chars().take(TITLE_CHARS).collect();
    if shown.len() < written.len() {
        shown.push('…');
    }
    let within = within.map(|session| format!("[{session}] "));
    format!("{}{tool} {shown}", within.unwrap_or_default())
}

/// The protocol's kind for a tool, of which the harness knows one thing: whether it only
/// reads.
pub(super) const fn kind(read_only: bool) -> &'static str {
    if read_only { "read" } else { "other" }
}

/// A tool call as the client first hears of it: asked for, and not yet run.
pub(super) fn tool_call(
    id: &str,
    called: &str,
    tool: &str,
    input: &Value,
    read_only: bool,
) -> Value {
    json!({
        "sessionUpdate": "tool_call",
        "toolCallId": id,
        "title": called,
        "kind": kind(read_only),
        "status": "pending",
        "rawInput": input,
        "_meta": {"corduroy": {"tool": tool}},
    })
}

/// That the tool call `id` is running.
pub(super) fn tool_started(id: &str) -> Value {
    json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "in_progress"})
}

/// `said`, cut to what a client is sent of a result, with a note where it was cut.
fn bounded(said: &str) -> String {
    if said.len() <= RESULT_BYTES {
        return said.to_owned();
    }
    let kept = said.floor_char_boundary(RESULT_BYTES);
    let (shown, rest) = said.split_at(kept);
    format!(
        "{shown}\n… ({} more bytes, which the agent's log has)",
        rest.len()
    )
}

/// One block of a tool's result as the protocol's content: text, or a picture.
fn result_block(block: &Value) -> Value {
    let content = if text(block, "type") == "image" {
        json!({"type": "image", "mimeType": text(block, "mime_type"), "data": text(block, "data")})
    } else {
        json!({"type": "text", "text": bounded(text(block, "text"))})
    };
    json!({"type": "content", "content": content})
}

/// What the tool call `id` returned, as the payload of its `tool/result` says: done or
/// failed, with its text and its pictures.
pub(super) fn tool_result(id: &str, result: &Value) -> Value {
    let ok = result.get("ok") == Some(&Value::Bool(true));
    let content: Vec<Value> = result.get("content").and_then(Value::as_array).map_or_else(
        || {
            vec![result_block(
                &json!({"type": "text", "text": text(result, "output")}),
            )]
        },
        |blocks| blocks.iter().map(result_block).collect(),
    );
    json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": id,
        "status": if ok { "completed" } else { "failed" },
        "content": content,
    })
}

/// The question a gate put about a tool call, as the protocol's request for permission:
/// the call, why the gate asks, and the two answers there are.
pub(super) fn permission(session: &str, id: &str, called: &str, input: &Value, why: &str) -> Value {
    json!({
        "sessionId": session,
        "toolCall": {
            "toolCallId": id,
            "title": called,
            "status": "pending",
            "rawInput": input,
            "content": [{"type": "content", "content": {"type": "text", "text": why}}],
        },
        "options": [
            {"optionId": ALLOW, "name": "Allow", "kind": "allow_once"},
            {"optionId": REJECT, "name": "Reject", "kind": "reject_once"},
        ],
    })
}

/// The option of a [`permission`] that lets the call run.
pub(super) const ALLOW: &str = "allow";

/// The option of a [`permission`] that refuses it.
pub(super) const REJECT: &str = "reject";

/// Whether the answer `outcome` to a [`permission`] lets the call run: only the option
/// that says so does. A question dismissed, an answer of a shape this agent does not know
/// and an option it did not offer are all a no.
pub(super) fn allows(outcome: &Value) -> bool {
    let chosen = outcome.get("outcome").unwrap_or(&Value::Null);
    text(chosen, "outcome") == "selected" && text(chosen, "optionId") == ALLOW
}

/// The protocol's stop reason for a run that ended with the `status` its `turn/end`
/// records, or `None` for one that failed, which is answered as an error. `refused` says
/// that the model declined to answer.
///
/// The protocol has five reasons and the harness eight endings, so two of them share a
/// word that is not quite theirs: a run out of time is told as one out of requests, and
/// one that had written all it may as one out of tokens. The response says which it was
/// beside the reason ([`ended`]).
pub(super) fn stop_reason(status: &str, refused: bool) -> Option<&'static str> {
    Some(match status {
        "failed" => return None,
        "finished" if refused => "refusal",
        "cut-off" | "output-limit" => "max_tokens",
        "turn-limit" | "time-limit" => "max_turn_requests",
        "stopped" => "cancelled",
        _ => "end_turn",
    })
}

/// What a `session/prompt` is answered with when its run ended with `reason`: the reason,
/// and beside it the ending as the harness records it.
pub(super) fn ended(reason: &str, status: &str) -> Value {
    json!({"stopReason": reason, "_meta": {"corduroy": {"status": status}}})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_call_is_told_pending_then_running_then_done_or_failed() {
        let input = json!({"path": "a.txt"});
        let called = title("read", &input, None);
        assert_eq!(called, r#"read {"path":"a.txt"}"#);
        let call = tool_call("c1", &called, "read", &input, true);
        assert_eq!(
            (&call["sessionUpdate"], &call["status"], &call["kind"]),
            (&json!("tool_call"), &json!("pending"), &json!("read"))
        );
        assert_eq!(call["rawInput"], input);
        assert_eq!(tool_started("c1")["status"], "in_progress");
        let done = tool_result("c1", &json!({"id": "c1", "ok": true, "output": "hello"}));
        assert_eq!(done["status"], "completed");
        assert_eq!(done["content"][0]["content"]["text"], "hello");
        let failed = tool_result("c1", &json!({"ok": false, "output": "no such file"}));
        assert_eq!(failed["status"], "failed");
    }

    #[test]
    fn a_title_is_one_short_line_and_says_which_session_a_childs_call_is_in() {
        let long = json!({"command": "x".repeat(200)});
        let called = title("bash", &long, Some("acp-1/1"));
        assert!(
            called.starts_with("[acp-1/1] bash {\"command\":\"xxx"),
            "{called}"
        );
        assert!(called.ends_with('…'));
        assert!(called.chars().count() < 110, "{called}");
        assert_eq!(kind(false), "other");
    }

    #[test]
    fn a_results_pictures_are_pictures_and_a_long_text_is_cut_with_a_note() {
        let result = json!({"ok": true, "output": "", "content": [
            {"type": "text", "text": "a".repeat(RESULT_BYTES + 10)},
            {"type": "image", "mime_type": "image/png", "data": "AQID"},
        ]});
        let told = tool_result("c1", &result);
        let shown = told["content"][0]["content"]["text"].as_str().unwrap();
        assert!(shown.ends_with("(10 more bytes, which the agent's log has)"));
        assert_eq!(
            told["content"][1]["content"],
            json!({"type": "image", "mimeType": "image/png", "data": "AQID"})
        );
    }

    #[test]
    fn only_the_option_that_allows_is_a_yes() {
        let selected =
            |option: &str| json!({"outcome": {"outcome": "selected", "optionId": option}});
        assert!(allows(&selected(ALLOW)));
        assert!(!allows(&selected(REJECT)));
        assert!(!allows(&selected("allow_always")));
        assert!(!allows(&json!({"outcome": {"outcome": "cancelled"}})));
        assert!(!allows(&json!({})));
        let asked = permission(
            "acp-1",
            "c1",
            "write a.txt",
            &json!({}),
            "approval asks: it writes",
        );
        let kinds: Vec<&str> = asked["options"]
            .as_array()
            .unwrap()
            .iter()
            .map(|option| option["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["allow_once", "reject_once"]);
    }

    #[test]
    fn each_ending_has_a_stop_reason_but_a_failure() {
        let reason = |status: &str| stop_reason(status, false);
        assert_eq!(reason("finished"), Some("end_turn"));
        assert_eq!(stop_reason("finished", true), Some("refusal"));
        assert_eq!(reason("cut-off"), Some("max_tokens"));
        assert_eq!(reason("output-limit"), Some("max_tokens"));
        assert_eq!(reason("turn-limit"), Some("max_turn_requests"));
        assert_eq!(reason("time-limit"), Some("max_turn_requests"));
        assert_eq!(reason("stopped"), Some("cancelled"));
        assert_eq!(reason("yielded"), Some("end_turn"));
        assert_eq!(reason("failed"), None);
        assert_eq!(
            ended("max_turn_requests", "time-limit")["_meta"]["corduroy"]["status"],
            "time-limit"
        );
    }
}
