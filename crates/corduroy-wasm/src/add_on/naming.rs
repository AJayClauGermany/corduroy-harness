//! Where a bare name changes hands (B26, decided on 6 December).
//!
//! A bare name is the agent file's to give, and it may give one to another tool than had it
//! before: `bash` to `lean-shell`'s in `pi-tools`' place. The log says which tool a name last
//! went to (`tool/named`), and when it goes to another, the move is recorded there, so the
//! person sees it and can move it back. A tool that takes a name is to take what the model was
//! told under it: where its input schema is not the same in shape as the one the model was
//! last shown under the name, the name moves only if a gate at [`TOOL_NAME`] allows it, and
//! with no gate's answer it does not.

use std::collections::BTreeMap;

use corduroy_add_on::TOOL_NAME;
use corduroy_core::{
    Asked, Draft, Event, EventStream, Gates, LogError, Query, Source, Tools, Verdict,
};
use serde_json::{Value, json};

/// The event recording which tool a bare name goes to.
pub(super) const TOOL_NAMED: &str = "tool/named";

/// The keywords of a JSON Schema that say something of a value without changing which values
/// it takes, and are left out when two schemas are compared.
const ANNOTATIONS: [&str; 3] = ["description", "title", "$comment"];

/// The keywords whose list is a set: its order says nothing.
const SETS: [&str; 3] = ["required", "enum", "type"];

/// A bare name going to a tool, as the agent file gives it.
pub(super) struct Naming<'a> {
    /// The bare name.
    pub(super) name: &'a str,
    /// The tool it goes to, by its full name (`<add-on>__<tool>`).
    pub(super) tool: &'a str,
    /// That tool's input schema, as JSON text.
    pub(super) input_schema: &'a str,
}

/// What [`hand_over`] found: the event to record, if the name moved (or was never recorded),
/// or why the name may not go to the tool.
pub(super) enum Handed {
    /// The name goes to the tool, and this records it, if anything needs to be.
    To(Option<Draft>),
    /// The name may not go to the tool, and why.
    Refused(String),
}

/// Whether `naming`'s name may go to its tool, as the log `events` has it and the gates
/// answer; `tools` holds the tools registered so far, the one that held the name among them,
/// if it is.
///
/// # Errors
///
/// Returns the [`LogError`] of a read of the log.
pub(super) fn hand_over(
    events: &EventStream,
    gates: &Gates,
    tools: &Tools,
    naming: &Naming<'_>,
) -> Result<Handed, LogError> {
    let was = held(events, naming.name)?;
    let record = |was: Option<&str>| {
        let mut payload = json!({"name": naming.name, "tool": naming.tool});
        if let (Some(fields), Some(was)) = (payload.as_object_mut(), was) {
            fields.insert("was".to_owned(), json!(was));
        }
        Draft::new(Source::Harness, TOOL_NAMED).payload(payload.to_string())
    };
    let Some(was) = was else {
        return Ok(Handed::To(Some(record(None))));
    };
    if was == naming.tool {
        return Ok(Handed::To(None));
    }
    let schema = parsed(naming.input_schema);
    // What the model was told under the name, or else what the tool that held it takes.
    let shown = shown(events, naming.name)?.or_else(|| {
        tools
            .get(&was)
            .map(|held| parsed(&held.spec().input_schema))
    });
    let same = shown
        .as_ref()
        .is_none_or(|shown| same_shape(shown, &schema));
    if same {
        return Ok(Handed::To(Some(record(Some(&was)))));
    }
    let asking = json!({
        "name": naming.name,
        "tool": naming.tool,
        "was": was,
        "input_schema": schema,
        "shown_schema": shown,
    })
    .to_string();
    let differs = format!(
        "`{}` would go to `{}` in the place of `{was}`, and the input it takes is not the \
         input the model was told it takes",
        naming.name, naming.tool
    );
    Ok(match decide(gates, &asking) {
        Ok(()) => Handed::To(Some(record(Some(&was)))),
        Err(why) => Handed::Refused(format!("{differs}; {why}")),
    })
}

/// What the gates answer at [`TOOL_NAME`] about `asking`: an ask is put to a person where
/// the host takes their answers, and no answer at all is a refusal.
fn decide(gates: &Gates, asking: &str) -> Result<(), String> {
    let Some(decision) = gates.decide(TOOL_NAME, asking) else {
        return Err(format!(
            "a gate at `{TOOL_NAME}` may allow it, and none did"
        ));
    };
    let verdict = match &decision.verdict {
        Verdict::Ask(_) => match gates.settle(TOOL_NAME, asking, &decision) {
            Some(Asked::Allowed) => Verdict::Allow,
            Some(Asked::Refused(reason)) => Verdict::Deny(format!("a person declined: {reason}")),
            Some(Asked::Waiting(id)) => Verdict::Deny(format!(
                "a person was asked (ask {id}) and has not answered; it is asked again when \
                 the agent file is next read"
            )),
            Some(_) | None => decision.verdict.clone(),
        },
        verdict => verdict.clone(),
    };
    match verdict {
        Verdict::Allow => Ok(()),
        Verdict::Deny(reason) | Verdict::Ask(reason) => {
            Err(format!("gate `{}`: {reason}", decision.gate))
        }
    }
}

/// `text` as JSON, or as a JSON string where it is not JSON.
fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| json!(text))
}

/// The tool the last `tool/named` of the log `events` gives `name` to.
fn held(events: &EventStream, name: &str) -> Result<Option<String>, LogError> {
    Ok(every(events, TOOL_NAMED)?
        .iter()
        .rev()
        .filter_map(|event| serde_json::from_str::<Value>(&event.payload).ok())
        .find(|payload| payload.get("name").and_then(Value::as_str) == Some(name))
        .and_then(|payload| Some(payload.get("tool")?.as_str()?.to_owned())))
}

/// The input schema the model was last shown under `name`: the one in the tool declarations
/// of the latest request that carried a tool of that name.
fn shown(events: &EventStream, name: &str) -> Result<Option<Value>, LogError> {
    let mut declared = BTreeMap::new();
    for event in every(events, "model/shown")? {
        let Ok(payload) = serde_json::from_str::<Value>(&event.payload) else {
            continue;
        };
        let (Some(hash), Some(tools)) = (
            payload.get("hash").and_then(Value::as_str),
            payload.get("tools").and_then(Value::as_array),
        ) else {
            continue;
        };
        let schema = tools
            .iter()
            .find(|tool| tool.get("name").and_then(Value::as_str) == Some(name))
            .and_then(|tool| tool.get("input_schema"))
            .cloned();
        declared.insert(hash.to_owned(), schema);
    }
    if declared.is_empty() {
        return Ok(None);
    }
    Ok(every(events, "model/request")?
        .iter()
        .rev()
        .filter_map(|event| serde_json::from_str::<Value>(&event.payload).ok())
        .filter_map(|payload| Some(payload.get("tools_hash")?.as_str()?.to_owned()))
        .find_map(|hash| declared.get(&hash).cloned().flatten()))
}

/// Every event of the log `events` under `topic`, oldest first, in pages.
fn every(events: &EventStream, topic: &str) -> Result<Vec<Event>, LogError> {
    /// How many events one read of the log asks for.
    const PAGE: usize = 1000;
    let mut found = Vec::new();
    let mut query = Query::first(PAGE).topics(topic);
    loop {
        let page = events.read_where(&query, |_| true)?;
        let full = page.len() >= PAGE;
        if let Some(last) = page.last() {
            query = query.after(last.id);
        }
        found.extend(page);
        if !full {
            return Ok(found);
        }
    }
}

/// Whether two JSON Schemas take the same input: equal once what only describes a value
/// (`description`, `title`, `$comment`) is left out, and the lists whose order says nothing
/// (`required`, `enum`, `type`) are sorted. An object's keys are compared by name, whatever
/// their order.
pub(super) fn same_shape(one: &Value, other: &Value) -> bool {
    shape(one) == shape(other)
}

/// `schema` as [`same_shape`] compares it.
fn shape(schema: &Value) -> Value {
    match schema {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                // A property may be named `title`: only a keyword's text is left out.
                .filter(|(key, value)| !(ANNOTATIONS.contains(&key.as_str()) && value.is_string()))
                .map(|(key, value)| {
                    let shaped = match value {
                        Value::Array(items) if SETS.contains(&key.as_str()) => {
                            let mut items: Vec<Value> = items.iter().map(shape).collect();
                            items.sort_by_key(Value::to_string);
                            Value::Array(items)
                        }
                        value => shape(value),
                    };
                    (key.clone(), shaped)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(shape).collect()),
        value => value.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_only_describes_and_the_order_of_a_set_do_not_change_the_shape() {
        let one = json!({
            "type": "object",
            "description": "Run a command",
            "properties": {
                "command": {"type": "string", "description": "the command"},
                "timeout": {"type": ["integer", "null"]},
            },
            "required": ["command", "timeout"],
        });
        let other = json!({
            "required": ["timeout", "command"],
            "properties": {
                "timeout": {"type": ["null", "integer"], "title": "Timeout"},
                "command": {"type": "string"},
            },
            "type": "object",
        });
        assert!(same_shape(&one, &other));
    }

    #[test]
    fn another_property_or_type_is_another_shape() {
        let one = json!({"type": "object", "properties": {"command": {"type": "string"}}});
        let more = json!({"type": "object", "properties": {
            "command": {"type": "string"}, "cwd": {"type": "string"},
        }});
        let retyped = json!({"type": "object", "properties": {"command": {"type": "array"}}});
        assert!(!same_shape(&one, &more));
        assert!(!same_shape(&one, &retyped));
    }

    #[test]
    fn a_property_named_like_an_annotation_is_kept() {
        let one = json!({"properties": {"title": {"type": "string"}}});
        let other = json!({"properties": {}});
        assert!(!same_shape(&one, &other));
    }
}
