//! What a client says in a `session/prompt`, as the message the harness records.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use corduroy_harness::core::{Message, Part};
use serde_json::Value;

use super::super::wire::Failure;

/// The string under `key` of `value`, or nothing.
pub(super) fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// What a person says with the content blocks `blocks` of a prompt: text as text, a
/// picture as a picture, and what the protocol calls a resource as text that names it.
///
/// # Errors
///
/// What to answer the prompt with, where a block is of a kind this agent does not take
/// (audio), is no block at all, or the prompt says nothing.
pub(super) fn said(blocks: &[Value]) -> Result<Message, Failure> {
    let mut message = Message::user();
    for block in blocks {
        message = match text(block, "type") {
            "text" => message.text(text(block, "text")),
            "image" => message.with(image(block)?),
            "resource_link" => message.text(link(block)),
            "resource" => message.text(embedded(block)),
            "audio" => {
                return Err(Failure::invalid(
                    "this agent takes no audio: its `promptCapabilities.audio` is false",
                ));
            }
            other => {
                return Err(Failure::invalid(format!(
                    "a prompt holds content of type `{other}`, which this agent does not know"
                )));
            }
        };
    }
    if message.text_content().trim().is_empty() && !message.parts.iter().any(is_image) {
        return Err(Failure::invalid("the prompt says nothing"));
    }
    Ok(message)
}

const fn is_image(part: &Part) -> bool {
    matches!(part, Part::Image { .. })
}

/// The picture an `image` block holds.
fn image(block: &Value) -> Result<Part, Failure> {
    let data = BASE64
        .decode(text(block, "data"))
        .map_err(|_| Failure::invalid("an image's `data` is not base64"))?;
    Ok(Part::Image {
        mime_type: text(block, "mimeType").to_owned(),
        data,
    })
}

/// A `resource_link` block as a line the model can act on: the name and where it is.
fn link(block: &Value) -> String {
    let (name, uri) = (text(block, "name"), text(block, "uri"));
    if name.is_empty() || name == uri {
        uri.to_owned()
    } else {
        format!("[{name}]({uri})")
    }
}

/// A `resource` block, which carries what it names: its text between marks that say where
/// it is from, or a line saying what it is where it is not text.
fn embedded(block: &Value) -> String {
    let resource = block.get("resource").unwrap_or(&Value::Null);
    let uri = text(resource, "uri");
    resource.get("text").and_then(Value::as_str).map_or_else(
        || {
            format!(
                "[a resource at {uri} of type {} that is not text]",
                text(resource, "mimeType")
            )
        },
        |held| format!("<resource uri=\"{uri}\">\n{held}\n</resource>"),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::super::wire::INVALID_PARAMS;
    use super::*;

    #[test]
    fn text_pictures_and_resources_become_one_message_of_the_persons() {
        let blocks = [
            json!({"type": "text", "text": "look at"}),
            json!({"type": "resource_link", "uri": "file:///w/a.rs", "name": "a.rs"}),
            json!({"type": "resource", "resource": {"uri": "file:///w/b.rs", "text": "fn b() {}"}}),
            json!({"type": "image", "mimeType": "image/png", "data": "AQID"}),
        ];
        let message = said(&blocks).unwrap();
        let texts: Vec<&str> = message
            .parts
            .iter()
            .filter_map(|part| match part {
                Part::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            [
                "look at",
                "[a.rs](file:///w/a.rs)",
                "<resource uri=\"file:///w/b.rs\">\nfn b() {}\n</resource>"
            ]
        );
        assert!(message.parts.contains(&Part::Image {
            mime_type: "image/png".to_owned(),
            data: vec![1, 2, 3],
        }));
    }

    #[test]
    fn what_cannot_be_said_is_refused_with_why() {
        let refused = |blocks: &[Value]| said(blocks).unwrap_err();
        let audio = refused(&[json!({"type": "audio", "data": "", "mimeType": "audio/wav"})]);
        assert_eq!(audio.code, INVALID_PARAMS);
        assert!(audio.message.contains("no audio"), "{audio}");
        let unknown = refused(&[json!({"type": "hologram"})]);
        assert!(unknown.message.contains("`hologram`"), "{unknown}");
        let picture = refused(&[json!({"type": "image", "data": "not base64!"})]);
        assert!(picture.message.contains("base64"), "{picture}");
        assert!(refused(&[]).message.contains("says nothing"));
        let blank = refused(&[json!({"type": "text", "text": "  \n"})]);
        assert!(blank.message.contains("says nothing"), "{blank}");
    }

    #[test]
    fn a_picture_alone_is_something_said() {
        let picture = [json!({"type": "image", "mimeType": "image/png", "data": "AQID"})];
        assert_eq!(said(&picture).unwrap().parts.len(), 1);
    }
}
