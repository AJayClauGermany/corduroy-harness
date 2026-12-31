//! Prompts kept as files, each typed as a chat command.
//!
//! **A prototype** (H21 in `docs/open-questions.md`; X47 in `docs/prototypes.md`), which does
//! nothing unless the agent file's switch `chat_commands` is on. It provides the service
//! `chat-commands/saved-prompts`: `list` names the prompts it finds, and `call` gives one to
//! be said to the agent as the person's message. So the agent file has to name it
//! `saved-prompts`.
//!
//! A prompt is a file `<name>.md` in the add-on's directory. What it says is said, with
//! `$ARGUMENTS` replaced by whatever was typed after the name, or that put at the end where
//! the file has no such place. Front matter may give a `description` and an
//! `argument-hint`; without a description its first line is one.
//!
//! The files are read each time, so one that was changed is said as it is now. The add-on
//! needs `fs-read` on its directory and nothing else.
//!
//! Configuration: `dir`, the directory (`.corduroy/prompts` by default; a relative path is in
//! the workspace).

mod prompt;

use std::sync::OnceLock;

use corduroy_guest::host::fs_read;
use corduroy_guest::{AddOn, AddOnInfo, CallError, ServiceCall};
use serde::Deserialize;
use serde_json::json;

/// The service the harness's front end asks, named after the add-on.
const SERVICE: &str = "chat-commands/saved-prompts";

/// Who the front end calls it as: the person, whose name no plugin can have.
const PERSON: &str = "user";

#[derive(Deserialize)]
#[serde(default)]
struct Config {
    dir: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            dir: ".corduroy/prompts".to_owned(),
        }
    }
}

/// What a `call` asks for.
#[derive(Deserialize)]
struct Typed {
    name: String,
    #[serde(default)]
    rest: String,
}

static CONFIG: OnceLock<Config> = OnceLock::new();

fn dir() -> String {
    CONFIG
        .get()
        .map_or_else(|| Config::default().dir, |config| config.dir.clone())
}

/// The prompts of the directory, by name. One that cannot be read, or that says nothing, is
/// left out; so is every prompt where there is no directory.
fn prompts() -> Vec<(String, prompt::Prompt)> {
    fs_read::list(&dir())
        .unwrap_or_default()
        .iter()
        .filter_map(|file| {
            let name = file
                .strip_suffix(".md")
                .filter(|name| prompt::is_name(name))?;
            Some((name.to_owned(), read(name).ok()?))
        })
        .collect()
}

/// The prompt `name`.
fn read(name: &str) -> Result<prompt::Prompt, CallError> {
    let path = format!("{}/{name}.md", dir());
    let text = fs_read::read(&path).map_err(|error| CallError::Failed(error.said().to_owned()))?;
    prompt::read(&text).ok_or_else(|| CallError::Failed(format!("{path} says nothing")))
}

struct SavedPrompts;

impl AddOn for SavedPrompts {
    fn activate(config: String) -> Result<AddOnInfo, String> {
        let config: Config = corduroy_guest::config(&config)?;
        // A second activation of the same instance keeps the first configuration.
        let _ = CONFIG.set(config);
        Ok(AddOnInfo::new("saved-prompts", env!("CARGO_PKG_VERSION")).provide(SERVICE))
    }

    fn handle_call(call: ServiceCall) -> Result<String, CallError> {
        // What is in the files is for the person to say, and for no other plugin to read.
        if call.caller != PERSON {
            return Err(CallError::Denied(
                "saved prompts are for the person to type".to_owned(),
            ));
        }
        match call.method.as_str() {
            "list" => {
                let listed: Vec<_> = prompts()
                    .into_iter()
                    .map(|(name, prompt)| {
                        json!({"name": name, "args": prompt.args, "does": prompt.does})
                    })
                    .collect();
                Ok(json!(listed).to_string())
            }
            "call" => {
                let typed: Typed = serde_json::from_str(&call.payload)
                    .map_err(|error| CallError::InvalidInput(error.to_string()))?;
                if !prompt::is_name(&typed.name) {
                    return Err(CallError::InvalidInput(format!(
                        "`{}` is no prompt's name",
                        typed.name
                    )));
                }
                let prompt = read(&typed.name)?;
                Ok(json!({"say": prompt.with(&typed.rest)}).to_string())
            }
            method => Err(CallError::Unknown(format!("method `{method}`"))),
        }
    }
}

corduroy_guest::export!(SavedPrompts);
