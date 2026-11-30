//! `x-tool-input`: a tool call whose input does not fit the tool's schema is refused before
//! the gates are asked, and the model is told what is wrong.
//!
//! **A prototype** of one answer to B25 in `docs/open-questions.md` (whose job a tool's
//! input is). Today it is each tool's: the schema is sent to the model and to nobody else,
//! so text where a whole number was declared reaches the tool, and a person may be asked
//! about a call that could never have run. This is the other answer, as a step of the
//! loop: an [`Operation`] registered ahead of the gates, which answers a call that does not
//! fit with why, in words that name the parameter. Nothing is promised of it;
//! `docs/prototypes.md` says what it found.
//!
//! The check reads the part of JSON Schema the shipped tools use and no more: `type`,
//! `required`, `properties`, `additionalProperties: false`, `items`, `enum`, and `anyOf`,
//! `oneOf` and `allOf`. A keyword it does not know is not held against an input, so a
//! schema that says more is checked for less, never refused for it.

use std::sync::Arc;

use async_trait::async_trait;
use corduroy_harness::core::{Message, Plugin, TOOLS, ToolResult, Tools, plugin_fn};
use corduroy_harness::{Effect, Next, OPERATIONS, Operation, Operations, Session};
use serde_json::Value;

/// How the result of a call that was refused for its input begins.
pub const INVALID: &str = "invalid input:";

/// The extension, as the plugin `name`. Its step is `<name>/check`, and leaves the loop
/// with it.
#[must_use]
pub fn tool_input(name: impl Into<String>) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[OPERATIONS, TOOLS], move |ctx| {
        let tools = ctx.injected::<Tools>(TOOLS)?;
        let step = format!("{name}/check");
        let check = Check {
            name: step.clone(),
            tools,
        };
        ctx.injected::<Operations>(OPERATIONS)?
            .register(ctx, step, Arc::new(check))?;
        Ok(())
    })
}

/// Answers the calls whose input does not fit their tool's schema.
struct Check {
    name: String,
    tools: Arc<Tools>,
}

#[async_trait]
impl Operation for Check {
    fn name(&self) -> &str {
        &self.name
    }

    async fn run(&self, session: &Session) -> anyhow::Result<Next> {
        let refused = session
            .pending_calls()
            .into_iter()
            .filter_map(|call| {
                // A tool nobody registered is the tools step's to say.
                let spec = self.tools.get(&call.name)?.spec();
                let wrong = misfit(&spec.input_schema, &call.input)?;
                Some(ToolResult::failed(call.id, refusal(&call.name, &wrong)))
            })
            .fold(Message::user(), Message::result);
        Ok(if refused.is_empty() {
            Next::Pass
        } else {
            Next::Continue(vec![Effect::from(refused)])
        })
    }
}

/// What a call that was not run for its input is answered with.
fn refusal(tool: &str, wrong: &str) -> String {
    format!(
        "{INVALID} {wrong}. `{tool}` was not run. Call it again with input that fits its \
         schema."
    )
}

/// What is wrong with `input` as an input of a tool whose schema is `schema`, both as JSON
/// text. `None` if it fits, or if the schema cannot be read (then nothing is checked).
#[must_use]
pub fn misfit(schema: &str, input: &str) -> Option<String> {
    let schema: Value = serde_json::from_str(schema).ok()?;
    // A call with nothing to say sends nothing, which stands for an empty object.
    let input = if input.trim().is_empty() { "{}" } else { input };
    match serde_json::from_str::<Value>(input) {
        Ok(input) => wrong(&schema, &input, ""),
        Err(error) => Some(format!("the input is not JSON ({error})")),
    }
}

/// The name of what `value` is, as a schema's `type` would say it, with the value itself
/// where that is short enough to help.
fn found(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => format!("the boolean {flag}"),
        Value::Number(number) => format!("the number {number}"),
        Value::String(text) if text.chars().count() <= 40 => format!("the text {text:?}"),
        Value::String(_) => "a text".to_owned(),
        Value::Array(_) => "a list".to_owned(),
        Value::Object(_) => "an object".to_owned(),
    }
}

/// Whether `value` is of the schema type `kind`. A kind this does not know fits anything.
fn is(kind: &str, value: &Value) -> bool {
    match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "number" => value.is_number(),
        "integer" => {
            value.is_i64()
                || value.is_u64()
                || value.as_f64().is_some_and(|number| number.fract() == 0.0)
        }
        _ => true,
    }
}

/// How a parameter is named in what the model is told: by its path, or as the input.
fn named(path: &str) -> String {
    if path.is_empty() {
        "the input".to_owned()
    } else {
        format!("`{path}`")
    }
}

/// The path of `key` under `path`.
fn under(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

/// The first thing wrong with `value`, found at `path`, against `schema`.
fn wrong(schema: &Value, value: &Value, path: &str) -> Option<String> {
    let schema = schema.as_object()?;
    let kinds: Vec<&str> = match schema.get("type") {
        Some(Value::String(kind)) => vec![kind.as_str()],
        Some(Value::Array(kinds)) => kinds.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if !kinds.is_empty() && !kinds.iter().any(|kind| is(kind, value)) {
        return Some(format!(
            "{} must be {}, and is {}",
            named(path),
            kinds.join(" or "),
            found(value)
        ));
    }
    if let Some(allowed) = schema.get("enum").and_then(Value::as_array)
        && !allowed.contains(value)
    {
        let allowed: Vec<String> = allowed.iter().map(Value::to_string).collect();
        return Some(format!(
            "{} must be one of {}, and is {}",
            named(path),
            allowed.join(", "),
            found(value)
        ));
    }
    if let Some(all) = schema.get("allOf").and_then(Value::as_array)
        && let Some(wrong) = all.iter().find_map(|each| wrong(each, value, path))
    {
        return Some(wrong);
    }
    for any in ["anyOf", "oneOf"] {
        if let Some(some) = schema.get(any).and_then(Value::as_array)
            && !some.is_empty()
            && some.iter().all(|each| wrong(each, value, path).is_some())
        {
            return Some(format!(
                "{} fits none of the forms its schema allows",
                named(path)
            ));
        }
    }
    match value {
        Value::Object(fields) => wrong_fields(schema, fields, path),
        Value::Array(items) => {
            let each = schema.get("items")?;
            items
                .iter()
                .enumerate()
                .find_map(|(index, item)| wrong(each, item, &format!("{path}[{index}]")))
        }
        _ => None,
    }
}

/// The first thing wrong with the object `fields`, found at `path`, against `schema`.
fn wrong_fields(
    schema: &serde_json::Map<String, Value>,
    fields: &serde_json::Map<String, Value>,
    path: &str,
) -> Option<String> {
    let missing = schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .find(|key| !fields.contains_key(*key));
    if let Some(key) = missing {
        return Some(format!(
            "`{}` is required, and is missing",
            under(path, key)
        ));
    }
    let properties = schema.get("properties").and_then(Value::as_object);
    let closed = schema.get("additionalProperties") == Some(&Value::Bool(false));
    for (key, value) in fields {
        match properties.and_then(|properties| properties.get(key)) {
            Some(property) => {
                if let Some(wrong) = wrong(property, value, &under(path, key)) {
                    return Some(wrong);
                }
            }
            None if closed => {
                let known: Vec<&str> = properties
                    .map(|properties| properties.keys().map(String::as_str).collect())
                    .unwrap_or_default();
                return Some(format!(
                    "`{}` is not a parameter (there are: {})",
                    under(path, key),
                    known.join(", ")
                ));
            }
            None => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFUND: &str = r#"{"type":"object","properties":{"order":{"type":"string"},
        "amount":{"type":"integer"},"mode":{"enum":["card","credit"]},
        "lines":{"type":"array","items":{"type":"object","properties":{"sku":{"type":"string"}},
        "required":["sku"]}}},"required":["order","amount"]}"#;

    #[test]
    fn an_input_that_fits_is_let_through() {
        assert_eq!(misfit(REFUND, r#"{"order":"A7","amount":5}"#), None);
        // A number with no fraction is a whole number, and a key the schema does not name
        // is allowed unless it says otherwise.
        assert_eq!(
            misfit(REFUND, r#"{"order":"A7","amount":5.0,"note":"x"}"#),
            None
        );
        assert_eq!(
            misfit(REFUND, r#"{"order":"A7","amount":5,"lines":[{"sku":"s"}]}"#),
            None
        );
        // A tool that takes nothing may be sent nothing at all.
        assert_eq!(misfit(r#"{"type":"object"}"#, ""), None);
    }

    #[test]
    fn what_is_wrong_names_the_parameter_and_what_it_was() {
        let wrong = |input: &str| misfit(REFUND, input).unwrap();

        assert_eq!(
            wrong(r#"{"order":"A7","amount":"a lot"}"#),
            r#"`amount` must be integer, and is the text "a lot""#
        );
        assert_eq!(
            wrong(r#"{"order":"A7"}"#),
            "`amount` is required, and is missing"
        );
        assert_eq!(
            wrong(r#"{"order":"A7","amount":1,"mode":"cash"}"#),
            r#"`mode` must be one of "card", "credit", and is the text "cash""#
        );
        assert_eq!(
            wrong(r#"{"order":"A7","amount":1,"lines":[{"sku":"s"},{}]}"#),
            "`lines[1].sku` is required, and is missing"
        );
        assert_eq!(wrong("[1]"), "the input must be object, and is a list");
        assert!(wrong("{order: A7").starts_with("the input is not JSON"));
    }

    #[test]
    fn a_closed_object_refuses_a_parameter_it_does_not_have() {
        let schema = r#"{"type":"object","properties":{"path":{"type":"string"}},
            "additionalProperties":false}"#;

        assert_eq!(
            misfit(schema, r#"{"path":"a","file":"b"}"#).unwrap(),
            "`file` is not a parameter (there are: path)"
        );
    }

    #[test]
    fn alternatives_and_what_is_not_known_are_not_held_against_an_input() {
        let either = r#"{"anyOf":[{"type":"string"},{"type":"integer"}]}"#;
        assert_eq!(misfit(either, "5"), None);
        assert_eq!(
            misfit(either, "true").unwrap(),
            "the input fits none of the forms its schema allows"
        );
        // A keyword this does not read, and a schema that is not JSON, check nothing.
        assert_eq!(
            misfit(r#"{"type":"string","pattern":"^a"}"#, r#""b""#),
            None
        );
        assert_eq!(misfit("not a schema", "5"), None);
    }
}
