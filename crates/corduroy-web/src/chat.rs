//! A model request and its reply in the chat-completions shape, the one a model in the
//! browser speaks (`WebLLM`, transformers.js' chat templates, an OpenAI-compatible endpoint
//! the web page simulates).
//!
//! The conversion is here, at the provider boundary, as `corduroy-providers`' adapter is for
//! a model reached over HTTP: the loop and the log speak the core's [`Message`], and the web page
//! sees the shape its model takes.

use base64::Engine as _;
use corduroy_core::{Message, Part, Role, ToolCall};
use corduroy_harness::{ModelReply, ModelRequest, Piece, ProviderError, StopReason, Usage};
use serde_json::{Map, Value, json};

/// `request` in the chat-completions shape: `model`, `messages` (the system prompt first)
/// and, where any are offered, `tools`.
#[must_use]
pub fn request(request: &ModelRequest) -> Value {
    let mut messages = Vec::new();
    if !request.system.is_empty() {
        messages.push(json!({ "role": "system", "content": request.system }));
    }
    for message in &request.messages {
        match message.role {
            Role::Assistant => messages.push(assistant(message)),
            Role::User => user(message, &mut messages),
        }
    }
    let mut body = Map::new();
    body.insert("model".to_owned(), Value::from(request.model.as_str()));
    body.insert("messages".to_owned(), Value::Array(messages));
    if !request.tools.is_empty() {
        let tools = request
            .tools
            .iter()
            .map(|tool| {
                let parameters = serde_json::from_str::<Value>(&tool.input_schema)
                    .unwrap_or_else(|_| json!({ "type": "object" }));
                json!({
                    "type": "function",
                    "function": {
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": parameters,
                    },
                })
            })
            .collect();
        body.insert("tools".to_owned(), Value::Array(tools));
    }
    Value::Object(body)
}

/// An assistant's message: its text, what it thought and the calls it made.
///
/// What it thought goes back as it came: as `reasoning_details` where the model gave those
/// (see [`details`]), and as `reasoning_content`, the name the servers that show plain
/// reasoning use, where it did not.
fn assistant(message: &Message) -> Value {
    let mut text = String::new();
    let mut thinking = String::new();
    let mut signed = Vec::new();
    let mut calls = Vec::new();
    for part in &message.parts {
        match part {
            Part::Text(more) => text.push_str(more),
            Part::Thinking {
                text: more,
                signature,
            } => match signature.as_deref().and_then(details) {
                Some(blocks) => signed.extend(blocks),
                None => thinking.push_str(more),
            },
            Part::ToolCall(call) => calls.push(json!({
                "id": call.id,
                "type": "function",
                "function": { "name": call.name, "arguments": call.input },
            })),
            _ => {}
        }
    }
    let mut out = Map::new();
    out.insert("role".to_owned(), Value::from("assistant"));
    out.insert("content".to_owned(), Value::from(text));
    if !signed.is_empty() {
        out.insert("reasoning_details".to_owned(), Value::Array(signed));
    }
    if !thinking.is_empty() {
        out.insert("reasoning_content".to_owned(), Value::from(thinking));
    }
    if !calls.is_empty() {
        out.insert("tool_calls".to_owned(), Value::Array(calls));
    }
    Value::Object(out)
}

/// The blocks of a reply's `reasoning_details`, as a [`Part::Thinking`]'s signature holds them.
///
/// A gateway to many models (`OpenRouter`) gives the reasoning of one that signs or encrypts it as
/// a list of blocks, and wants the list back unchanged while the model works through its
/// tool calls. The list is what the provider vouches for, so it is the signature, written as
/// JSON; `None` for a signature that is not one of these.
fn details(signature: &str) -> Option<Vec<Value>> {
    match serde_json::from_str(signature) {
        Ok(Value::Array(blocks)) => Some(blocks),
        _ => None,
    }
}

/// A user's message: each tool result as a `tool` message of its own, then what the person
/// said, as text or, where there is an image, as a list of parts.
fn user(message: &Message, messages: &mut Vec<Value>) {
    let mut parts = Vec::new();
    let mut images = false;
    for part in &message.parts {
        match part {
            Part::ToolResult(result) => messages.push(json!({
                "role": "tool",
                "tool_call_id": result.id,
                "content": result.output.to_text(),
            })),
            Part::Text(text) => parts.push(json!({ "type": "text", "text": text })),
            Part::Image { mime_type, data } => {
                images = true;
                let encoded = base64::engine::general_purpose::STANDARD.encode(data);
                let url = format!("data:{mime_type};base64,{encoded}");
                parts.push(json!({ "type": "image_url", "image_url": { "url": url } }));
            }
            _ => {}
        }
    }
    if parts.is_empty() {
        return;
    }
    let content = if images {
        Value::Array(parts)
    } else {
        let text: String = parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect();
        Value::from(text)
    };
    messages.push(json!({ "role": "user", "content": content }));
}

/// The reply `value` holds.
///
/// That is a whole chat-completions response (`choices`, `usage`) or one choice with
/// `usage` beside it. `asked` is how many messages the request held, which gives a call
/// the model did not name an id unique in its session.
///
/// # Errors
///
/// Returns a [`ProviderError`] if `value` holds no message.
pub fn reply(value: &Value, asked: usize) -> Result<ModelReply, ProviderError> {
    let choice = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .unwrap_or(value);
    let said = choice
        .get("message")
        .ok_or_else(|| ProviderError::new("the model's reply holds no `message`"))?;
    let message = said_message(said, asked)?;
    let usage = value.get("usage").or_else(|| choice.get("usage"));
    let count = |name: &str| {
        usage
            .and_then(|usage| usage.get(name))
            .and_then(Value::as_u64)
    };
    let mut reply = ModelReply::new(
        message,
        Usage::new(count("prompt_tokens"), count("completion_tokens")),
    );
    let stop = match choice.get("finish_reason").and_then(Value::as_str) {
        Some("stop") => Some(StopReason::Finished),
        Some("length") => Some(StopReason::Limit),
        Some("tool_calls") => Some(StopReason::ToolCalls),
        Some("content_filter") => Some(StopReason::Refused),
        _ => None,
    };
    if let Some(stop) = stop {
        reply = reply.stopped(stop);
    }
    Ok(reply)
}

/// The assistant's message a reply's `message` holds: what it thought, its text, its calls.
fn said_message(said: &Value, asked: usize) -> Result<Message, ProviderError> {
    let mut message = Message::assistant();
    let thinking = said
        .get("reasoning_content")
        .or_else(|| said.get("reasoning"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let signature = said
        .get("reasoning_details")
        .filter(|blocks| blocks.as_array().is_some_and(|blocks| !blocks.is_empty()))
        .map(ToString::to_string);
    if !thinking.is_empty() || signature.is_some() {
        message = message.with(Part::Thinking {
            text: thinking.to_owned(),
            signature,
        });
    }
    if let Some(text) = said
        .get("content")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
    {
        message = message.text(text);
    }
    let calls = said.get("tool_calls").and_then(Value::as_array);
    for (index, call) in calls.into_iter().flatten().enumerate() {
        let function = call.get("function").unwrap_or(call);
        let name = function
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| ProviderError::new("a tool call in the model's reply has no name"))?;
        let input = match function.get("arguments") {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Null) | None => "{}".to_owned(),
            Some(other) => other.to_string(),
        };
        let id = call
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map_or_else(|| format!("call-{asked}-{index}"), ToOwned::to_owned);
        message = message.call(ToolCall::new(id, name, input));
    }
    Ok(message)
}

/// A piece of an answer the web page told while the model wrote it: `{"type": "text", "text":
/// …}` or `{"type": "thinking", "text": …}`. `None` for anything else.
#[must_use]
pub fn piece(value: &Value) -> Option<Piece> {
    let text = value.get("text")?.as_str()?.to_owned();
    match value.get("type").and_then(Value::as_str) {
        Some("thinking") => Some(Piece::Thinking(text)),
        Some("text") | None => Some(Piece::Text(text)),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use corduroy_core::{ToolResult, ToolSpec};

    #[test]
    fn a_conversation_with_a_call_and_its_result_reads_as_chat_messages() {
        let messages = vec![
            Message::user().text("list the files"),
            Message::assistant()
                .with(Part::Thinking {
                    text: "use ls".into(),
                    signature: None,
                })
                .call(ToolCall::new("c1", "bash", r#"{"command":"ls"}"#)),
            Message::user().result(ToolResult::new("c1", true, "notes.md\n")),
        ];
        let asked =
            ModelRequest::new("qwen", "Be brief.", messages).with_tools(vec![ToolSpec::new(
                "bash",
                "Run a command.",
                r#"{"type":"object"}"#,
            )]);

        let body = request(&asked);

        assert_eq!(
            body["messages"][0],
            json!({"role": "system", "content": "Be brief."})
        );
        assert_eq!(body["messages"][1]["content"], "list the files");
        let call = &body["messages"][2];
        assert_eq!(call["reasoning_content"], "use ls");
        assert_eq!(
            call["tool_calls"][0]["function"]["arguments"],
            r#"{"command":"ls"}"#
        );
        assert_eq!(
            body["messages"][3],
            json!({"role": "tool", "tool_call_id": "c1", "content": "notes.md\n"})
        );
        assert_eq!(body["tools"][0]["function"]["name"], "bash");
    }

    #[test]
    fn a_whole_response_and_one_choice_read_the_same() {
        let choice = json!({
            "message": {
                "content": "",
                "reasoning_content": "look first",
                "tool_calls": [{"function": {"name": "read", "arguments": {"path": "a"}}}],
            },
            "finish_reason": "tool_calls",
        });
        let whole = json!({
            "choices": [&choice],
            "usage": {"prompt_tokens": 12, "completion_tokens": 3},
        });

        let from_whole = reply(&whole, 4).unwrap();
        let from_choice = reply(&choice, 4).unwrap();

        assert_eq!(from_whole.message, from_choice.message);
        assert_eq!(from_whole.stop, Some(StopReason::ToolCalls));
        assert_eq!(from_whole.usage, Usage::new(Some(12), Some(3)));
        let call = from_whole.message.tool_calls().next().unwrap();
        assert_eq!(
            (call.id.as_str(), call.input.as_str()),
            ("call-4-0", r#"{"path":"a"}"#)
        );
        assert!(matches!(
            from_whole.message.parts.first(),
            Some(Part::Thinking { text, .. }) if text == "look first"
        ));
    }

    #[test]
    fn reasoning_a_provider_vouches_for_goes_back_as_it_came() {
        let blocks = json!([
            {"type": "reasoning.text", "text": "look first", "signature": "s1", "index": 0},
            {"type": "reasoning.encrypted", "data": "b64==", "id": "r1", "index": 1},
        ]);
        let said = |reasoning: Value| {
            let choice = json!({"message": {
                "reasoning": reasoning,
                "reasoning_details": &blocks,
                "tool_calls": [{"id": "c1", "function": {"name": "ls", "arguments": "{}"}}],
            }});
            reply(&choice, 1).unwrap().message
        };

        // One the model shows, and one it keeps to itself: both are needed back.
        for reasoning in [json!("look first"), Value::Null] {
            let sent = request(&ModelRequest::new("m", "", vec![said(reasoning)]));
            assert_eq!(sent["messages"][0]["reasoning_details"], blocks);
            assert_eq!(sent["messages"][0].get("reasoning_content"), None);
        }

        // A signature of another provider's is not one of these: the text goes, as before.
        let other = Message::assistant().with(Part::Thinking {
            text: "hm".into(),
            signature: Some("c2ln".into()),
        });
        let sent = request(&ModelRequest::new("m", "", vec![other]));
        assert_eq!(sent["messages"][0]["reasoning_content"], "hm");
        assert_eq!(sent["messages"][0].get("reasoning_details"), None);
    }

    #[test]
    fn a_reply_without_a_message_is_a_failure() {
        assert!(reply(&json!({"choices": []}), 0).is_err());
    }

    #[test]
    fn pieces_are_text_unless_they_say_thinking() {
        assert_eq!(
            piece(&json!({"text": "hi"})),
            Some(Piece::Text("hi".into()))
        );
        assert_eq!(
            piece(&json!({"type": "thinking", "text": "hm"})),
            Some(Piece::Thinking("hm".into()))
        );
        assert_eq!(piece(&json!({"type": "call", "text": "x"})), None);
    }
}
