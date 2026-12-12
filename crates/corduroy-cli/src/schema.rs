//! A prototype (H3 and E13 in `docs/open-questions.md`, X45 and X46 in `docs/prototypes.md`).
//! Describe the agent this command understands without opening a log or building a plugin.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read as _;

use corduroy_std::add_on_host::WASM;
use corduroy_std::extension::{ENV_SECRET, KEYRING_SECRET, MCP, kernel_kind};
use corduroy_std::wasm::settings::ConfigSchema;
use corduroy_std::{Extensions, Places, Standard};
use schemars::{Schema, SchemaGenerator, generate::SchemaSettings, transform::RecursiveTransform};
use serde_json::{Value, json};

use crate::agent::{AddOnEntry, AgentFile};
use crate::experimental::Experimental;

// An optional field in TOML can be omitted. There is no null literal an editor
// could offer as its default.
fn toml_field(schema: &mut Schema) {
    if schema.get("default").is_some_and(Value::is_null) {
        schema.remove("default");
    }
    if let Some(Value::Array(types)) = schema.get_mut("type")
        && types.len() > 1
    {
        types.retain(|kind| kind != "null");
        if let [only] = types.as_slice() {
            let only = only.clone();
            schema.insert("type".into(), only);
        }
    }
}

/// A JSON Schema for this command's agent files. The command's own kinds win
/// over experimental kinds of the same name, just as they do during assembly.
#[must_use]
pub fn agent_schema(standard: &Standard) -> Value {
    let standard = Experimental::default().standard(standard);
    let kinds = standard.kinds();
    let mut generator = SchemaSettings::draft07()
        .with_transform(RecursiveTransform(toml_field))
        .into_generator();
    let mut sections = Vec::new();
    for (section, suffix) in [
        ("extensions", ""),
        ("kernels", "-kernel"),
        ("secrets", "-secret"),
    ] {
        let mut choices = Vec::new();
        for kind in kinds.kinds() {
            let Some(name) = kind.strip_suffix(suffix) else {
                continue;
            };
            let implicit = section == "secrets" && matches!(kind, ENV_SECRET | KEYRING_SECRET);
            choices.push(entry(kinds, &mut generator, kind, name, implicit));
        }
        let choices = if choices.is_empty() {
            Value::Bool(false)
        } else {
            json!({"oneOf": choices})
        };
        sections.push((section, choices));
    }
    // All kinds shared the generator, including the interned definitions for nested types.
    let mut root = generator.into_root_schema_for::<AgentFile>();
    for (section, choices) in sections {
        if let Some(map) = root
            .pointer_mut(&format!("/properties/{section}"))
            .and_then(Value::as_object_mut)
        {
            map.insert("additionalProperties".into(), choices);
        }
    }
    root.to_value()
}

// Put the selector alongside the fields. Adding it through allOf would cause a
// strict settings struct to reject the selector as an unknown field.
fn entry(
    kinds: &Extensions,
    generator: &mut SchemaGenerator,
    kind: &str,
    name: &str,
    implicit: bool,
) -> Value {
    let mut schema = kinds.schema(kind, generator).unwrap_or_else(|| {
        schemars::json_schema!({
            "type": "object",
            "description": "The extension checks these settings when it starts."
        })
    });
    schema.insert("title".into(), json!(name));
    let object = schema.ensure_object();
    if let Some(properties) = object
        .entry("properties")
        .or_insert_with(|| json!({}))
        .as_object_mut()
    {
        properties.insert("kind".into(), json!({"type":"string", "const":name}));
    }
    if implicit {
        // SecretEntry::kind_said selects env exactly when the entry contains env.
        let has_env = json!({"required":["env"]});
        let inferred = if kind == ENV_SECRET {
            has_env
        } else {
            json!({"not": has_env})
        };
        schema.insert("anyOf".into(), json!([{"required":["kind"]}, inferred]));
    } else if let Some(required) = object
        .entry("required")
        .or_insert_with(|| json!([]))
        .as_array_mut()
    {
        required.push(json!("kind"));
    }
    for transform in generator.transforms_mut() {
        transform.transform(&mut schema);
    }
    schema.to_value()
}

// X46. A missing artifact remains unchecked as in X45. Never start a
// runtime or consult the component's grants just to inspect its declaration.
fn declaration(entry: &AddOnEntry, places: &Places) -> Result<Option<ConfigSchema>, String> {
    const MAX_FILE: u64 = 64 << 20;
    if !entry.enabled || entry.runtime.as_deref().unwrap_or(WASM) != WASM {
        return Ok(None);
    }
    let Ok(path) = places.find(&entry.path) else {
        return Ok(None);
    };
    if !path.is_file() {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_FILE + 1).read_to_end(&mut bytes))
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("WebAssembly file exceeds the 64 MiB inspection limit".into());
    }
    ConfigSchema::read(&bytes)
}

/// Include the schemas of the enabled WebAssembly add-ons in this agent file.
/// Match on the literal path in TOML, so changing an instance's name has no effect.
///
/// # Errors
///
/// A readable artifact carries an invalid declaration.
pub fn with_add_ons(
    standard: &Standard,
    file: &AgentFile,
    places: &Places,
) -> Result<Value, String> {
    let mut root = agent_schema(standard);
    let mut seen = BTreeSet::new();
    let mut rules = Vec::new();
    for entry in &file.add_ons {
        if seen.contains(&entry.path) {
            continue;
        }
        let Some(schema) = declaration(entry, places)
            .map_err(|reason| format!("add-on `{}`: {reason}", entry.name))?
        else {
            continue;
        };
        seen.insert(entry.path.clone());
        let then = if schema.requires_input() {
            json!({"required":["config"], "properties":{"config":schema}})
        } else {
            json!({"properties":{"config":schema}})
        };
        rules.push(json!({
            "if": {"properties": {
                "path": {"const":entry.path}, "runtime": {"const":WASM}, "enabled": {"const":true}
            }, "required":["path"]},
            "then": then
        }));
    }
    if !rules.is_empty() {
        let add_on = root
            .pointer_mut("/definitions/AddOnEntry")
            .and_then(Value::as_object_mut)
            .ok_or("missing add-on definition")?;
        add_on.insert("allOf".into(), Value::Array(rules));
    }
    Ok(root)
}

fn check_add_ons(
    file: &AgentFile,
    places: &Places,
    skipped: &mut Vec<String>,
    errors: &mut Vec<String>,
) {
    for entry in file.add_ons.iter().filter(|entry| entry.enabled) {
        let checked = declaration(entry, places).and_then(|schema| {
            let Some(schema) = schema else {
                return Ok(false);
            };
            let settings = entry.settings(places).map_err(|error| error.to_string())?;
            schema.validate(&settings)?;
            Ok(true)
        });
        match checked {
            Ok(false) if entry.config.is_some() => {
                skipped.push(format!("add-on {}.config", entry.name));
            }
            Err(reason) => errors.push(format!("add-on `{}`: {reason}", entry.name)),
            Ok(_) => {}
        }
    }
}

/// Check all explicit entries with the same expanded values as assembly. Report
/// entries without a type separately, so a partial pass is never called complete.
pub(crate) fn check(
    file: &AgentFile,
    places: &Places,
    standard: &Standard,
) -> Result<Vec<String>, String> {
    let standard = file.experimental.standard(standard);
    let kinds = standard.kinds();
    let mut skipped = Vec::new();
    let mut errors = Vec::new();
    let mut inspect = |path: String, kind: &str, value: serde_json::Result<Value>| {
        let result = value
            .map_err(|error| error.to_string())
            .and_then(|config| kinds.validate(kind, &places.expand_json(config)));
        match result {
            Ok(true) => {}
            Ok(false) => skipped.push(path),
            Err(reason) => errors.push(format!("[{path}] ({kind}): {reason}")),
        }
    };
    for kind in standard.defaults() {
        inspect(format!("default {kind}"), kind, Ok(json!({})));
    }
    for (name, secret) in &file.secrets {
        inspect(
            format!("secrets.{name}"),
            &secret.extension(),
            serde_json::to_value(secret),
        );
    }
    for (name, kernel) in &file.kernels {
        inspect(
            format!("kernels.{name}"),
            &kernel_kind(&kernel.kind),
            serde_json::to_value(&kernel.config),
        );
    }
    for (name, server) in &file.mcp {
        inspect(format!("mcp.{name}"), MCP, serde_json::to_value(server));
    }
    for (name, extension) in &file.extensions {
        inspect(
            format!("extensions.{name}"),
            &extension.kind,
            serde_json::to_value(&extension.config),
        );
    }
    check_add_ons(file, places, &mut skipped, &mut errors);
    if errors.is_empty() {
        Ok(skipped)
    } else {
        Err(errors.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use corduroy_harness::core::plugin_fn;
    use corduroy_test_support::scratch;
    use schemars::JsonSchema;
    use serde::Deserialize;

    use super::*;
    use crate::agent::assemble_from;

    const BASE: &str = "provider = \"p\"\nmodel = \"m\"\n[providers.p]\nkind = \"ollama\"\n";

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct Greeting {
        /// Whom to greet.
        recipient: String,
        style: Style,
    }

    #[derive(Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct Style {
        copies: u8,
    }

    #[test]
    fn adding_a_kind_changes_the_schema_and_the_parser_without_starting_it() {
        let built = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&built);
        let kinds = Extensions::none().typed("greet", move |asked, config: Greeting| {
            seen.lock()
                .unwrap()
                .push((config.recipient, config.style.copies));
            Ok(Box::new(plugin_fn(asked.name, &[], |_| Ok(()))))
        });
        let standard = Standard::new().with_kinds(&kinds);
        let root = agent_schema(&standard);
        let choices = root["properties"]["extensions"]["additionalProperties"]["oneOf"]
            .as_array()
            .unwrap();
        let greet = choices
            .iter()
            .find(|entry| entry["title"] == "greet")
            .unwrap();
        assert_eq!(greet["properties"]["kind"]["const"], "greet");
        assert_eq!(
            greet["properties"]["recipient"]["description"],
            "Whom to greet."
        );
        assert_eq!(greet["required"], json!(["recipient", "style", "kind"]));
        assert_eq!(greet["additionalProperties"], false);
        assert_eq!(
            root["definitions"]["Style"]["properties"]["copies"]["maximum"],
            255
        );

        let places = Places::new(scratch("config-type"), None);
        let text = format!(
            "{BASE}[extensions.hello]\nkind = \"greet\"\nrecipient = \"{{workspace}}\"\nstyle.copies = 2\n"
        );
        let file = AgentFile::parse(&text).unwrap();
        assert_eq!(
            check(&file, &places, &standard).unwrap(),
            Vec::<String>::new()
        );
        let bad = AgentFile::parse(&text.replace("copies = 2", "copies = 256")).unwrap();
        let error = check(&bad, &places, &standard).unwrap_err();
        assert!(
            error.contains("[extensions.hello] (greet)") && error.contains("style.copies"),
            "{error}"
        );
        assert!(built.lock().unwrap().is_empty());
        assert!(!places.data.exists());
        assert!(
            assemble_from(&bad, &places, &standard)
                .unwrap_err()
                .to_string()
                .contains("style.copies")
        );
        assert!(built.lock().unwrap().is_empty());
        let _agent = assemble_from(&file, &places, &standard).unwrap();
        assert_eq!(
            *built.lock().unwrap(),
            [(places.workspace.display().to_string(), 2)]
        );
    }

    #[test]
    fn replacements_and_removals_carry_their_own_settings() {
        let standard = Standard::new()
            .without_kind("powershell-kernel")
            .with_kinds(
                &Extensions::none()
                    .kind("page", |_| Err("must not build".into()))
                    .typed(
                        "other-kernel",
                        |_, _: Greeting| Err("must not build".into()),
                    ),
            );
        let root = agent_schema(&standard);
        let kernels = root["properties"]["kernels"]["additionalProperties"]["oneOf"]
            .as_array()
            .unwrap();
        assert!(!kernels.iter().any(|entry| entry["title"] == "powershell"));
        assert!(
            kernels
                .iter()
                .any(|entry| entry["properties"]["kind"]["const"] == "other"
                    && entry["properties"]["recipient"]["type"] == "string")
        );
        let choices = root["properties"]["extensions"]["additionalProperties"]["oneOf"]
            .as_array()
            .unwrap();
        let page = choices
            .iter()
            .find(|entry| entry["title"] == "page")
            .unwrap();
        assert!(page["properties"].get("port").is_none());
        let file = AgentFile::parse(&format!(
            "{BASE}[extensions.ui]\nkind = \"page\"\nport = \"custom\""
        ))
        .unwrap();
        let places = Places::new(scratch("config-replaced"), None);
        assert_eq!(check(&file, &places, &standard).unwrap(), ["extensions.ui"]);
    }

    #[test]
    fn the_schema_describes_the_file_and_every_standard_kind() {
        let root = agent_schema(&Standard::new());
        assert_eq!(root["additionalProperties"], false);
        let turns = &root["properties"]["max_turns"];
        assert_eq!(turns["type"], "integer");
        assert!(turns.get("default").is_none());
        assert_eq!(root["required"], json!(["provider", "model"]));
        let provider = &root["definitions"]["ProviderEntry"];
        assert_eq!(provider["required"], json!(["kind"]));
        assert!(provider["properties"].get("models").is_some());
        assert_eq!(
            root["definitions"]["AddOnEntry"]["additionalProperties"],
            false
        );
        let choices = root["properties"]["extensions"]["additionalProperties"]["oneOf"]
            .as_array()
            .unwrap();
        for name in Extensions::builtin().kinds() {
            let kind = choices.iter().find(|kind| kind["title"] == name).unwrap();
            assert_eq!(kind["additionalProperties"], false, "{name}");
            assert_eq!(kind["properties"]["kind"]["const"], name);
        }
        let page = choices.iter().find(|kind| kind["title"] == "page").unwrap();
        let port = &page["properties"]["port"];
        assert_eq!(port["maximum"], 65535);
        assert_eq!(port["default"], 0);
        assert!(port["description"].as_str().unwrap().contains("free port"));
        let nudges = choices
            .iter()
            .find(|kind| kind["title"] == "nudges")
            .unwrap();
        assert_eq!(
            nudges["properties"]["repeats"]["default"],
            corduroy_std::nudges::REPEATS
        );
    }
}
