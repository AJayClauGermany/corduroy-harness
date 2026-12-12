//! What an add-on accepts and what it actually used (prototype X46, H3 and E13).
//!
//! Read a small, closed subset of JSON Schema from the artifact. Deserializing
//! and re-serializing the supported shapes keeps external references and
//! unimplemented assertions out of editor schemas.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use corduroy_core::{App, ContextError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasmparser::{Parser, Payload};

/// Both the custom section and the named value in the WIT activation result.
pub(crate) const KEY: &str = "corduroy.config.v1";
const MAX_BYTES: usize = 64 * 1024;

/// An add-on's advertised settings. This version describes a closed table.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ConfigSchema {
    #[serde(rename = "$schema", default, skip_serializing)]
    draft: Option<String>,
    #[serde(rename = "type")]
    kind: Object,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    properties: BTreeMap<String, Field>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    required: Vec<String>,
    additional_properties: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Object {
    Object,
}

#[derive(Debug, Deserialize, Serialize)]
struct Field {
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    // Preserve explicit null so it fails the same check as any other invalid default.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    default: Option<Value>,
    #[serde(flatten)]
    shape: Shape,
}

fn present<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
enum Shape {
    Choices {
        #[serde(rename = "oneOf")]
        choices: Vec<Choice>,
    },
    List {
        #[serde(rename = "type")]
        kind: Array,
        items: Scalar,
    },
    Scalar(Scalar),
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Array {
    Array,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    #[serde(rename = "type")]
    kind: Text,
    #[serde(rename = "const")]
    value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Text {
    String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Scalar {
    #[serde(rename = "type")]
    kind: Primitive,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Primitive {
    String,
    Boolean,
    Integer,
}

impl Scalar {
    fn check(&self, path: &str, value: &Value) -> Result<(), String> {
        match self.kind {
            Primitive::String if !value.is_string() => Err(format!("{path}: expected a string")),
            Primitive::Boolean if !value.is_boolean() => Err(format!("{path}: expected a boolean")),
            Primitive::Integer if !value.is_i64() && !value.is_u64() => {
                Err(format!("{path}: expected an integer"))
            }
            _ => Ok(()),
        }
    }
}

impl Shape {
    fn check(&self, path: &str, value: &Value) -> Result<(), String> {
        match self {
            Self::Scalar(scalar) => scalar.check(path, value),
            Self::List { items, .. } => {
                let array = value
                    .as_array()
                    .ok_or_else(|| format!("{path}: expected a list"))?;
                for (index, item) in array.iter().enumerate() {
                    items.check(&format!("{path}[{index}]"), item)?;
                }
                Ok(())
            }
            Self::Choices { choices } => {
                if choices.iter().any(|choice| value == &choice.value) {
                    return Ok(());
                }
                let names: Vec<_> = choices
                    .iter()
                    .map(|choice| format!("{:?}", choice.value))
                    .collect();
                Err(format!("{path}: expected one of {}", names.join(", ")))
            }
        }
    }
}

impl ConfigSchema {
    /// Read only the outer artifact's declaration. A component cannot inherit
    /// a schema accidentally from a nested module or adapter.
    ///
    /// # Errors
    ///
    /// Invalid WebAssembly framing, duplicate declarations or an unsupported schema.
    pub fn read(bytes: &[u8]) -> Result<Option<Self>, String> {
        let mut found = None;
        let mut depth = 0_usize;
        for part in Parser::new(0).parse_all(bytes) {
            match part.map_err(|error| error.to_string())? {
                Payload::ModuleSection { .. } | Payload::ComponentSection { .. } => depth += 1,
                Payload::End(_) => depth = depth.saturating_sub(1),
                Payload::CustomSection(section) if depth == 0 && section.name() == KEY => {
                    found = Some(match found {
                        None => Self::parse(section.data())?,
                        Some(_) => return Err(format!("duplicate {KEY} section")),
                    });
                }
                _ => {}
            }
        }
        Ok(found)
    }

    fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_BYTES {
            return Err(format!("{KEY} exceeds {MAX_BYTES} bytes"));
        }
        let schema: Self = serde_json::from_slice(bytes)
            .map_err(|_| format!("invalid or unsupported {KEY} schema"))?;
        if let Some(draft) = &schema.draft
            && draft != "http://json-schema.org/draft-07/schema#"
        {
            return Err(format!("expected draft 7 for {KEY}"));
        }
        let mut required = std::collections::BTreeSet::new();
        if schema.additional_properties
            || schema
                .required
                .iter()
                .any(|k| !schema.properties.contains_key(k) || !required.insert(k))
        {
            return Err(format!(
                "expected a closed {KEY} table with known required fields"
            ));
        }
        for (key, field) in &schema.properties {
            let mut seen = std::collections::BTreeSet::new();
            if let Shape::Choices { choices } = &field.shape
                && (choices.is_empty() || choices.iter().any(|choice| !seen.insert(&choice.value)))
            {
                return Err(format!("invalid choices for {key:?}"));
            }
            if let Some(default) = &field.default {
                field.shape.check(&format!("default of {key:?}"), default)?;
            }
        }
        Ok(schema)
    }

    /// Whether omitting the entire config table would leave required fields unset.
    #[must_use]
    pub const fn requires_input(&self) -> bool {
        !self.required.is_empty()
    }

    /// Check supplied settings, leaving defaults to the add-on.
    ///
    /// # Errors
    ///
    /// The first bad field and its expected type, without its value.
    pub fn validate(&self, config: &Value) -> Result<(), String> {
        let fields = config.as_object().ok_or("expected a configuration table")?;
        for key in &self.required {
            if !fields.contains_key(key) {
                return Err(format!("missing setting {key:?}"));
            }
        }
        for (key, value) in fields {
            let field = self
                .properties
                .get(key)
                .ok_or_else(|| format!("unknown setting {key:?}"))?;
            field
                .shape
                .check(&format!("config.{}", key.escape_default()), value)?;
        }
        Ok(())
    }

    pub(crate) fn reported(&self, text: &str) -> Result<EffectiveConfig, String> {
        if text.len() > MAX_BYTES {
            return Err("effective settings too large".into());
        }
        let value = serde_json::from_str(text).map_err(|_| "invalid effective settings JSON")?;
        self.validate(&value)?;
        Ok(EffectiveConfig(value))
    }
}

/// Public settings reported by an active add-on via WIT at activation.
/// A description of what the guest claims, never a grant or a host policy.
pub struct EffectiveConfig(Value);

impl fmt::Debug for EffectiveConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EffectiveConfig").finish_non_exhaustive()
    }
}

impl EffectiveConfig {
    pub(crate) fn key(name: &str) -> String {
        format!("{KEY}:{name}")
    }

    /// Look up one active add-on's reported settings.
    ///
    /// # Errors
    ///
    /// No such report is available.
    pub fn get(app: &App, name: &str) -> Result<Arc<Self>, ContextError> {
        app.provided(&Self::key(name))
    }

    /// The public settings returned by the add-on.
    #[must_use]
    pub const fn value(&self) -> &Value {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn with_field(field: &Value) -> Result<ConfigSchema, String> {
        let schema = json!({
            "type":"object", "properties":{"count":field},
            "required":["count"], "additionalProperties":false
        });
        ConfigSchema::parse(schema.to_string().as_bytes())
    }

    #[test]
    fn input_and_report_obey_the_same_contract() {
        let schema = with_field(&json!({"type":"integer"})).unwrap();
        assert!(schema.requires_input());
        assert!(schema.validate(&json!({})).is_err());
        assert!(
            schema
                .validate(&json!({"count":1, "unknown":false}))
                .is_err()
        );
        let error = schema.reported(r#"{"count":"private"}"#).unwrap_err();
        assert_eq!(error, "config.count: expected an integer");
        assert!(schema.reported(&" ".repeat(MAX_BYTES + 1)).is_err());
        let value = json!({"count":3});
        assert_eq!(schema.reported(&value.to_string()).unwrap().value(), &value);
    }

    #[test]
    fn unsupported_assertions_and_invalid_defaults_fail_closed() {
        for field in [
            json!({"type":"integer", "default":true}),
            json!({"type":"integer", "default":null}),
            json!({"type":"integer", "maximum":3}),
            json!({"type":"array","items":{"type":"string"},"$ref":"other.json"}),
            json!({"oneOf":[{"type":"string","const":"a"},{"type":"string","const":"a"}]}),
        ] {
            assert!(with_field(&field).is_err(), "{field}");
        }
        assert!(ConfigSchema::parse(&vec![b' '; MAX_BYTES + 1]).is_err());
    }

    #[test]
    fn only_one_outer_declaration_is_allowed() {
        let data = br#"{"type":"object","properties":{},"additionalProperties":false}"#;
        let name_len = u8::try_from(KEY.len()).unwrap();
        let mut section = vec![
            0,
            name_len + 1 + u8::try_from(data.len()).unwrap(),
            name_len,
        ];
        section.extend(KEY.as_bytes());
        section.extend(data);
        let mut module = b"\0asm\x01\0\0\0".to_vec();
        module.extend(&section);
        assert!(ConfigSchema::read(&module).unwrap().is_some());
        let mut component = b"\0asm\x0d\0\x01\0".to_vec();
        component.extend([1, u8::try_from(module.len()).unwrap()]);
        component.extend(&module);
        assert!(ConfigSchema::read(&component).unwrap().is_none());
        component.extend(&section);
        assert!(ConfigSchema::read(&component).unwrap().is_some());
        module.extend(&section);
        assert!(
            ConfigSchema::read(&module)
                .unwrap_err()
                .contains("duplicate")
        );
    }
}
