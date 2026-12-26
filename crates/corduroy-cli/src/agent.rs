//! The agent file: which plugins an agent has and what each may do.
//!
//! An agent is described by a TOML file, `corduroy.toml` in the workspace by default. It names
//! the model, the providers, the kernels, the secrets add-ons may use without seeing, and the
//! add-ons with their grants. It is the first form of the grant files the design
//! calls for: one place to read, and edit, everything an agent can do.
//!
//! ```toml
//! provider = "anthropic"
//! model = "claude-sonnet-5-5"
//!
//! [providers.anthropic]
//! kind = "anthropic"
//! secret = "anthropic"                   # its key: [secrets.anthropic], in the keyring
//!
//! [secrets.anthropic]
//!
//! [kernels.shell]
//! kind = "shell"                         # a persistent shell in the workspace
//!
//! [[add-ons]]
//! name = "pi-tools"
//! path = "pi_tools.wasm"
//! config = { kernel = "shell" }
//! grants = { fs-read = ["{workspace}/**"], kernel = "shell" }
//! ```
//!
//! MCP servers go under `[mcp.<name>]`, with a `command` (started through a kernel, `shell`
//! by default) or a `url`; their tools are named `<name>__<tool>`:
//!
//! ```toml
//! [mcp.github]
//! command = "npx"
//! args = ["-y", "@modelcontextprotocol/server-github"]
//! env = { GITHUB_PERSONAL_ACCESS_TOKEN = "..." }
//! ```
//!
//! Extensions (plugins compiled into this command, each of a kind it was built with, see
//! [`extension`](crate::extension)) go under `[extensions.<name>]`; `kind` names the kind and
//! every other key is the extension's own configuration. Kernels, MCP servers and secrets are
//! extensions too, built from kinds the same way: `[kernels.<name>]` with `kind = "shell"`
//! builds the kind `shell-kernel` with the entry's other keys (`dir`, `program`) as its
//! configuration, `[mcp.<name>]` the kind `mcp` and `[secrets.<name>]` the kind
//! `keyring-secret`, or `env-secret` where it names a variable (`env`), or `<kind>-secret`
//! where it gives a `kind` (`chatgpt`):
//!
//! ```toml
//! [extensions.scratch]
//! kind = "shell-kernel"
//! dir = "{workspace}/scratch"
//! ```
//!
//! Strings may use `{workspace}` (where the agent works), `{data}` (its `.corduroy`
//! directory) and `{home}`. A grant is a pattern, a list of patterns, or
//! `{ allow = [..], deny = [..] }`; `*` matches any run of characters, `/` included. An add-on
//! is linked only to the capabilities it imports, and is not started at all if one of them
//! is not granted here.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::hash::{DefaultHasher, Hasher};
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use corduroy_add_on::{AddOnHost, CAPABILITIES, Load};
use corduroy_backends::Backends;
use corduroy_experimental::belts::{Offer, Standing, belted};
use corduroy_experimental::packages;
use corduroy_harness::core::{
    FiberId, FiberState, Grants, ModelInfo, Pattern, Plugin, Scope, capability,
};
use corduroy_harness::{Harness, ProcessInfo, provider};
use corduroy_providers::ProviderSpec;
use corduroy_std::add_on_host::{self, Setup};
use corduroy_std::wasm::WORLD;
pub use corduroy_std::{DATA_DIR, Places};
use corduroy_std::{KEYRING_SECRET, MCP, OLD_KEYRING, Standard, kernel_kind, secret_kind};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::belts::{self, Belt, Level};
use crate::experimental::{Experimental, retired};
use crate::extension::{Asked, Extensions};

/// The file an agent is read from when none is named.
pub const AGENT_FILE: &str = "corduroy.toml";

/// An agent file, as written.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentFile {
    /// The start of every system prompt; plugins' prompt parts follow it.
    #[serde(default)]
    pub system: Option<String>,
    /// The provider the loop asks, one of `providers`.
    pub provider: String,
    /// The model to ask it for.
    pub model: String,
    /// Model turns a run may take without answering.
    #[serde(default)]
    pub max_turns: Option<u32>,
    /// Seconds a run may be driven for without answering. Unlimited if not given.
    #[serde(default)]
    pub max_seconds: Option<u64>,
    /// Tokens the model may write in a run without answering. Unlimited if not given.
    #[serde(default)]
    pub max_output_tokens: Option<u64>,
    /// The event log, `{data}/log.jsonl` by default.
    #[serde(default)]
    pub log: Option<String>,
    /// Model providers, by the name the agent refers to them by.
    #[serde(default)]
    pub providers: BTreeMap<String, ProviderEntry>,
    /// Kernels, by name.
    #[serde(default)]
    pub kernels: BTreeMap<String, KernelEntry>,
    /// Secrets add-ons may use through the `secret` capability, by name.
    #[serde(default)]
    pub secrets: BTreeMap<String, SecretEntry>,
    /// MCP servers, by the name their tools are prefixed with.
    #[serde(default)]
    pub mcp: BTreeMap<String, McpEntry>,
    /// Extensions, each of a kind this command was built with, by name. Loaded after the
    /// kernels, providers and MCP servers and before the add-ons.
    #[serde(default)]
    pub extensions: BTreeMap<String, ExtensionEntry>,
    /// Add-ons, loaded in order.
    #[serde(default, rename = "add-ons")]
    pub add_ons: Vec<AddOnEntry>,
    /// The bare tool names there are, each with the full name of the add-on's tool that
    /// goes by it (`todo_write = "todo__write"`). Every other tool of an add-on goes by
    /// `<add-on>__<tool>`.
    #[serde(default)]
    pub tools: BTreeMap<String, String>,
    /// Prototypes switched on, a key each: promised to nobody. Left out, nothing is on.
    #[serde(default)]
    pub experimental: Experimental,
}

/// An extension, of one of the kinds the command was built with.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ExtensionEntry {
    /// Which kind of extension to build.
    pub kind: String,
    /// The extension's own configuration: every other key of the entry.
    #[serde(flatten)]
    pub config: BTreeMap<String, toml::Value>,
}

/// A model provider.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "toml::Table")]
pub struct ProviderEntry {
    /// What to build and how to reach it: every key of the entry but `models`.
    pub spec: ProviderSpec,
    /// What the file states or corrects about models of this provider, by the provider's
    /// name for each. What a provider reports about a model stands where this says nothing.
    pub models: BTreeMap<String, ModelEntry>,
}

impl TryFrom<toml::Table> for ProviderEntry {
    type Error = toml::de::Error;

    /// Taken apart by hand, not flattened, so that a key neither part knows is an error.
    fn try_from(mut entry: toml::Table) -> Result<Self, Self::Error> {
        if entry.contains_key("serve") {
            return Err(serde::de::Error::custom(
                "`serve` is not a key of a provider any more: an add-on's `llm` grant says \
                 which models it may ask, each as `<provider>/<model>`",
            ));
        }
        let models = entry
            .remove("models")
            .map(toml::Value::try_into)
            .transpose()?
            .unwrap_or_default();
        let spec = toml::Value::Table(entry).try_into()?;
        Ok(Self { spec, models })
    }
}

/// What an agent file says about one model: any of what a model's description holds. A model
/// served on this machine often reports nothing, so this is where its context is stated.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelEntry {
    /// How many tokens the model holds at once.
    #[serde(default)]
    pub context_tokens: Option<u64>,
    /// The most tokens it may write in one answer.
    #[serde(default)]
    pub output_tokens: Option<u64>,
    /// The kinds of content it takes: `text`, `image`, `audio`, `video`, `pdf` or another.
    #[serde(default)]
    pub takes: Option<Vec<String>>,
    /// The kinds of content it returns.
    #[serde(default)]
    pub returns: Option<Vec<String>>,
    /// Whether it can be offered tools.
    #[serde(default)]
    pub tools: Option<bool>,
}

impl ModelEntry {
    /// The entry as a model's description, unknown where the file says nothing.
    fn info(&self) -> ModelInfo {
        let mut info = ModelInfo::unknown();
        info.context_tokens = self.context_tokens;
        info.output_tokens = self.output_tokens;
        info.takes.clone_from(&self.takes);
        info.returns.clone_from(&self.returns);
        info.tools = self.tools;
        info
    }
}

/// A kernel: an extension of the kind `<kind>-kernel`, such as `shell-kernel`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct KernelEntry {
    /// `shell` (a persistent POSIX shell, `program` `sh` by default) or `powershell`
    /// (`powershell` on Windows, `pwsh` elsewhere), starting in `dir` (`{workspace}` by
    /// default), unless the command brings other kinds.
    pub kind: String,
    /// The kernel's own configuration: every other key of the entry. The kind refuses a key
    /// it does not know.
    #[serde(flatten)]
    pub config: BTreeMap<String, toml::Value>,
}

/// A secret: an extension of the kind `<kind>-secret`, with the entry's other keys as its
/// configuration.
///
/// Without a `kind` it is kept in the system's keyring (`keyring-secret`), unless it names
/// an environment variable (`env`): then it is read from there (`env-secret`). The safer
/// source is the one that needs nothing written.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SecretEntry {
    /// Where the value comes from: `keyring` (the system's keyring, where
    /// `corduroy secrets set` puts it), `env` (an environment variable, named by `env`) or
    /// `chatgpt` (a sign-in with `ChatGPT`, made with `corduroy login`), unless the command
    /// brings other kinds. Left out, it is `env` for an entry with an `env` key and
    /// `keyring` for any other.
    #[serde(default, skip_serializing)]
    pub kind: Option<String>,
    /// The secret's own configuration: every other key of the entry. The kind refuses a key
    /// it does not know.
    #[serde(flatten)]
    pub config: BTreeMap<String, toml::Value>,
}

impl SecretEntry {
    /// The extension kind this entry is built from.
    #[must_use]
    pub fn extension(&self) -> String {
        secret_kind(self.kind_said())
    }

    /// The kind as the file says it, or as it follows from what the file says: `env` for
    /// an entry that names a variable, `keyring` for one that names nothing.
    #[must_use]
    pub fn kind_said(&self) -> &str {
        match &self.kind {
            Some(kind) => kind,
            None if self.config.contains_key("env") => "env",
            None => "keyring",
        }
    }
}

/// An MCP server: a `command` started through a kernel, or a `url`. An extension of the kind
/// `mcp`, with the entry's keys as its configuration.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct McpEntry {
    /// The program to start, speaking MCP over its standard input and output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Its arguments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Environment variables to set for it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// The kernel that starts it, `shell` by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kernel: Option<String>,
    /// Where a server reached over streamable HTTP is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The secret sent as the bearer token for `url`: one of `secrets`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
    /// The environment variable holding a bearer token for `url`, where no `secret` is
    /// named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bearer_token_env: Option<String>,
    /// Seconds to wait for it to start and for each tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u64>,
}

/// An add-on and what it may do.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddOnEntry {
    /// The name it is loaded under.
    pub name: String,
    /// The component: absolute, or found on the add-on path, which ends with the agent
    /// file's directory.
    pub path: String,
    /// Its configuration, passed to `activate` as JSON.
    #[serde(default)]
    pub config: Option<toml::Value>,
    /// Each capability it is granted, with its scope.
    #[serde(default)]
    pub grants: BTreeMap<String, Grant>,
    /// Gone: a tool takes another's name by a line of `[tools]`. Read only to be refused
    /// with the line to write in its place.
    #[serde(default)]
    pub replaces: Vec<String>,
    /// How many seconds its `llm` and `http` calls wait for an answer, where that is not
    /// the two minutes every add-on gets.
    #[serde(default)]
    pub wait_seconds: Option<u64>,
    /// Set to `false` to keep the entry without loading the add-on.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// The add-on host it is loaded by, a kind of the command's `Standard`; `wasm`, the
    /// reference add-on host, when left out.
    #[serde(default)]
    pub runtime: Option<String>,
    /// The decision points it guards, such as `["tool/call"]`. Only
    /// `[experimental] guards = "declared"` holds it to them: an add-on that gates a point
    /// not listed is then refused as it starts. A prototype (D13 and H19; X39).
    #[serde(default)]
    pub gates: Option<Vec<String>>,
}

impl AddOnEntry {
    /// Why one of its grants cannot be read, if one cannot.
    fn flaw(&self) -> Option<String> {
        self.grants.iter().find_map(|(capability, grant)| {
            grant
                .patterns()
                .into_iter()
                .find_map(|pattern| capability::flaw(capability, &Pattern::new(pattern)))
                .map(|why| format!("its grant of `{capability}` cannot be read: {why}"))
        })
    }
}

const fn yes() -> bool {
    true
}

/// The scope of one grant.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Grant {
    /// One pattern.
    One(String),
    /// Any of these patterns.
    Many(Vec<String>),
    /// These patterns, except those.
    Scoped {
        /// Patterns reached.
        allow: Vec<String>,
        /// Patterns never reached, whatever `allow` says.
        #[serde(default)]
        deny: Vec<String>,
    },
}

/// Why an agent could not be read or put together.
#[derive(Debug)]
pub struct AgentError(String);

impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AgentError {}

impl AgentError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl AgentFile {
    /// Where the event log is kept: `log`, or `log.jsonl` in the agent's own directory (the
    /// folder `log` there, where the log is [kept as one](Experimental::standard)). A
    /// relative path is in the workspace, like every other path the file names.
    #[must_use]
    pub fn log_path(&self, places: &Places) -> PathBuf {
        self.log.as_deref().map_or_else(
            || places.data.join(self.experimental.log_name()),
            |path| places.workspace.join(places.expand(path)),
        )
    }

    /// Parse an agent file.
    ///
    /// # Errors
    ///
    /// Returns what is wrong with the text, with its line.
    pub fn parse(text: &str) -> Result<Self, AgentError> {
        let mut file: Self = toml::from_str(text).map_err(|error| {
            let error = error.to_string();
            let became = retired(&error).unwrap_or_default();
            AgentError::new(format!("agent file: {error}{became}"))
        })?;
        file.check_belts()?;
        file.unpack();
        file.check()?;
        Ok(file)
    }

    /// Read and parse the agent file at `path`.
    ///
    /// # Errors
    ///
    /// As [`parse`](Self::parse), or if the file cannot be read.
    pub fn read(path: &Path) -> Result<Self, AgentError> {
        let text = fs::read_to_string(path)
            .map_err(|error| AgentError::new(format!("{}: {error}", path.display())))?;
        Self::parse(&text).map_err(|error| AgentError::new(format!("{}: {error}", path.display())))
    }

    /// Refuse a grant whose pattern is none, as its capability reads patterns.
    fn check_patterns(&self) -> Result<(), AgentError> {
        let flaw = self
            .add_ons
            .iter()
            .filter(|add_on| add_on.enabled)
            .find_map(|add_on| Some((&add_on.name, add_on.flaw()?)));
        if let Some((add_on, why)) = flaw {
            return Err(AgentError::new(format!("add-on `{add_on}`: {why}")));
        }
        Ok(())
    }

    /// The grants a `*` narrows: what an entry allows one level of, where before `*` stopped
    /// at a segment's end it allowed the whole tree.
    #[must_use]
    pub fn narrow(&self) -> Vec<Narrow> {
        self.add_ons
            .iter()
            .filter(|add_on| add_on.enabled)
            .flat_map(|add_on| {
                add_on.grants.iter().flat_map(|(capability, grant)| {
                    grant
                        .narrow(capability)
                        .into_iter()
                        .map(|(pattern, folder)| Narrow {
                            add_on: add_on.name.clone(),
                            capability: capability.clone(),
                            wide: deeper(capability, &pattern),
                            pattern,
                            folder,
                        })
                })
            })
            .collect()
    }

    fn check(&self) -> Result<(), AgentError> {
        if !self.providers.contains_key(&self.provider) {
            return Err(AgentError::new(format!(
                "`provider = \"{}\"` names no [providers.{}] entry",
                self.provider, self.provider
            )));
        }
        let unknown = self.add_ons.iter().find_map(|add_on| {
            add_on
                .grants
                .keys()
                .find(|capability| !CAPABILITIES.contains(&capability.as_str()))
                .map(|capability| (&add_on.name, capability))
        });
        if let Some((add_on, capability)) = unknown {
            return Err(AgentError::new(format!(
                "add-on `{add_on}` is granted `{capability}`, which is not a capability (known: {})",
                CAPABILITIES.join(", ")
            )));
        }
        self.check_patterns()?;
        self.no_old_keyring_word()?;
        self.check_tools()?;
        let belted = self.experimental.belts.values().flat_map(|belt| &belt.mcp);
        for (name, server) in self.mcp.iter().chain(belted) {
            if let Some(secret) = &server.secret
                && !self.secrets.contains_key(secret)
            {
                return Err(AgentError::new(format!(
                    "MCP server `{name}` names the secret `{secret}`, and there is no \
                     [secrets.{secret}]"
                )));
            }
            let kernel = server.kernel.as_deref().unwrap_or("shell");
            match (&server.command, &server.url) {
                (Some(_), None) if !self.kernels.contains_key(kernel) => {
                    return Err(AgentError::new(format!(
                        "MCP server `{name}` is started by the kernel `{kernel}`, which has no \
                         [kernels.{kernel}] entry"
                    )));
                }
                (Some(_), None) | (None, Some(_)) => {}
                _ => {
                    return Err(AgentError::new(format!(
                        "MCP server `{name}` needs a `command` or a `url`, not both"
                    )));
                }
            }
        }
        self.experimental.check(self)
    }

    /// What is wrong with `[tools]`, if anything is: a bare name a model could not be sent,
    /// a full name that is not `<add-on>__<tool>` of an add-on the file lists, or an add-on
    /// entry that still says `replaces`.
    fn check_tools(&self) -> Result<(), AgentError> {
        for (bare, full) in &self.tools {
            let plain = bare
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            if bare.is_empty() || !plain || bare.contains("__") || bare.len() > 64 {
                return Err(AgentError::new(format!(
                    "`[tools] {bare}`: a bare name holds letters, digits, `-` and single `_` \
                     only, 64 at most"
                )));
            }
            let listed = full.split_once("__").filter(|(add_on, tool)| {
                !tool.is_empty() && self.add_ons.iter().any(|entry| entry.name == *add_on)
            });
            if listed.is_none() {
                return Err(AgentError::new(format!(
                    "`[tools] {bare} = \"{full}\"`: the value is an add-on's tool, \
                     `<add-on>__<tool>`, of an add-on this file lists"
                )));
            }
        }
        if let Some(entry) = self.add_ons.iter().find(|entry| !entry.replaces.is_empty()) {
            let tool = entry.replaces.first().map_or("", String::as_str);
            return Err(AgentError::new(format!(
                "add-on `{}` says `replaces`, which is gone: a tool takes another's name by a \
                 line of [tools]. Write `{tool} = \"{}__{tool}\"` there instead",
                entry.name, entry.name
            )));
        }
        Ok(())
    }

    /// The tools of the add-on `name` that go by a bare name: each tool's own name, with
    /// the bare one.
    /// The parts of `other` that are not as they are here, but for its add-ons and its
    /// `[tools]` table: what is put in place only when the agent is put together again.
    fn differs_beyond_add_ons(&self, other: &Self) -> Vec<&'static str> {
        let parts = [
            ("system", self.system == other.system),
            ("provider", self.provider == other.provider),
            ("model", self.model == other.model),
            ("max_turns", self.max_turns == other.max_turns),
            ("max_seconds", self.max_seconds == other.max_seconds),
            (
                "max_output_tokens",
                self.max_output_tokens == other.max_output_tokens,
            ),
            ("log", self.log == other.log),
            ("providers", self.providers == other.providers),
            ("kernels", self.kernels == other.kernels),
            ("secrets", self.secrets == other.secrets),
            ("mcp", self.mcp == other.mcp),
            ("extensions", self.extensions == other.extensions),
            (
                "experimental",
                self.experimental.same_but_belts(&other.experimental),
            ),
        ];
        parts
            .into_iter()
            .filter(|(_, same)| !same)
            .map(|(part, _)| part)
            .collect()
    }

    /// The bare names `[tools]` gives the tools of the add-ons that are listed and off.
    fn names_off(&self) -> Vec<String> {
        self.add_ons
            .iter()
            .filter(|entry| !entry.enabled)
            .flat_map(|entry| self.bare_of(&entry.name))
            .map(|(_, bare)| bare)
            .collect()
    }

    /// The add-ons that are on, each with what its tools go by and what its belt takes.
    fn wanted(&self) -> Vec<Wanted<'_>> {
        self.add_ons
            .iter()
            .filter(|entry| entry.enabled)
            .map(|entry| Wanted {
                entry,
                bare: self.bare_of(&entry.name),
                offer: self.offer_of(&entry.name),
            })
            .collect()
    }

    fn bare_of(&self, name: &str) -> Vec<(String, String)> {
        self.tools
            .iter()
            .filter_map(|(bare, full)| {
                let (add_on, tool) = full.split_once("__")?;
                (add_on == name).then(|| (tool.to_owned(), bare.clone()))
            })
            .collect()
    }

    /// Refuses the word the keyring had before it was renamed, with the line to change: it
    /// is not read as a second spelling.
    fn no_old_keyring_word(&self) -> Result<(), AgentError> {
        let old = |place: String, key: &str, was: &str, is: &str| {
            AgentError::new(format!(
                "{place} says `{key} = \"{was}\"`, the old word: write `{key} = \"{is}\"`"
            ))
        };
        for (name, entry) in &self.secrets {
            if entry.kind.as_deref() == Some(OLD_KEYRING) {
                return Err(old(
                    format!("[secrets.{name}]"),
                    "kind",
                    OLD_KEYRING,
                    "keyring",
                ));
            }
            if entry.config.get("keep").and_then(toml::Value::as_str) == Some(OLD_KEYRING) {
                return Err(old(
                    format!("[secrets.{name}]"),
                    "keep",
                    OLD_KEYRING,
                    "keyring",
                ));
            }
        }
        let old_kind = format!("{OLD_KEYRING}-secret");
        for (name, entry) in &self.extensions {
            if entry.kind == old_kind {
                return Err(old(
                    format!("[extensions.{name}]"),
                    "kind",
                    &old_kind,
                    KEYRING_SECRET,
                ));
            }
        }
        Ok(())
    }

    /// The default agent for a workspace with no agent file: a model served on this machine
    /// by Ollama, which needs no key, the Pi toolset on a shell in the workspace (PowerShell
    /// on Windows, told to the model, `sh` elsewhere), `search` and `fetch`, the approval and
    /// inspect gates, the Goose-baseline add-ons (skills, hints, todo, memory, recall,
    /// summarize, compact, subagents), `today`, `review` and the `viewer` page.
    ///
    /// It reads nothing from the environment: no key is looked for, and none decides whose
    /// model is asked. An agent for a vendor that takes a key is what `corduroy init` writes
    /// ([`Starter::from_environment`]), with where the key comes from written in it.
    #[must_use]
    pub fn default_text() -> String {
        Starter::local().text()
    }
}

/// Whose model the default agent asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    /// Anthropic's API, with a key.
    Anthropic,
    /// `OpenAI`'s API, with a key.
    OpenAi,
    /// `OpenAI`'s API, paid by a `ChatGPT` plan the person signs in to.
    ChatGpt,
    /// A model served on this machine by Ollama, which needs no key.
    Ollama,
}

impl Vendor {
    /// The words `corduroy init` takes for each.
    pub const WORDS: [&'static str; 4] = ["anthropic", "openai", "chatgpt", "ollama"];

    /// The vendor `word` names, if it names one.
    #[must_use]
    pub fn named(word: &str) -> Option<Self> {
        match word {
            "anthropic" => Some(Self::Anthropic),
            "openai" => Some(Self::OpenAi),
            "chatgpt" => Some(Self::ChatGpt),
            "ollama" => Some(Self::Ollama),
            _ => None,
        }
    }

    /// The provider kind and the model the default agent uses.
    const fn provider(self) -> (&'static str, &'static str) {
        match self {
            Self::Anthropic => ("anthropic", "claude-sonnet-5-5"),
            Self::OpenAi => ("openai", "gpt-5"),
            Self::ChatGpt => ("openai", "gpt-6-luna"),
            Self::Ollama => ("ollama", "qwen3"),
        }
    }

    /// The name of the secret its provider sends, if it sends one.
    #[must_use]
    pub const fn secret(self) -> Option<&'static str> {
        match self {
            Self::Anthropic => Some("anthropic"),
            Self::OpenAi => Some("openai"),
            Self::ChatGpt => Some("chatgpt"),
            Self::Ollama => None,
        }
    }

    /// The environment variable its key is in by convention, if it has a key.
    #[must_use]
    pub const fn variable(self) -> Option<&'static str> {
        match self {
            Self::Anthropic => Some("ANTHROPIC_API_KEY"),
            Self::OpenAi => Some("OPENAI_API_KEY"),
            Self::ChatGpt | Self::Ollama => None,
        }
    }
}

/// Where the key of a model `init` is told of comes from. See [`Served`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyFrom {
    /// This variable of the environment of whoever starts the command.
    Environment(String),
    /// The system's keyring, as the item `main`.
    Keyring,
}

/// A model `init` is told of and does not know: where it is served, what it is called
/// there, which API it speaks and where its key comes from, if it has one.
///
/// **A prototype** of the direction of H18 in `docs/open-questions.md`: an agent that sets
/// corduroy up for a person knows these four things, and without this had to write the
/// default agent and then change the model's name in seven places. Its form, the options
/// of `init` that fill it in included, is promised to nobody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
    /// The provider kind: one of [`Served::KINDS`].
    pub kind: String,
    /// The address the provider is reached at, as its `base_url`.
    pub url: String,
    /// The model's name there.
    pub model: String,
    /// How many tokens it holds at once, as it is served, if that is known. Without it a
    /// long conversation is not summarised before a small model can read no more of it.
    pub context: Option<u64>,
    /// Where its key comes from, if it needs one.
    pub key: Option<KeyFrom>,
}

impl Served {
    /// The provider kinds a model can be said to be served as: the five the agent file
    /// promises.
    pub const KINDS: [&'static str; 5] = [
        "openai-compatible",
        "anthropic-compatible",
        "openai",
        "anthropic",
        "ollama",
    ];

    /// The name of the secret its key is, where it has one.
    pub const SECRET: &'static str = "main";

    /// What is wrong with it as something to write into an agent file, if anything is: a
    /// kind that is none, or a value that would not stay inside the quotes it is written in.
    ///
    /// # Errors
    ///
    /// Names what is wrong and what it may be.
    pub fn check(&self) -> Result<(), String> {
        if !Self::KINDS.contains(&self.kind.as_str()) {
            return Err(format!(
                "`{}` is not a kind of provider: one of {}",
                self.kind,
                Self::KINDS.join(", ")
            ));
        }
        let variable = match &self.key {
            Some(KeyFrom::Environment(variable)) => variable.as_str(),
            _ => "KEY",
        };
        for (what, value) in [
            ("--url", self.url.as_str()),
            ("--model", self.model.as_str()),
            ("--key-env", variable),
        ] {
            let plain = !value.is_empty()
                && !value
                    .chars()
                    .any(|character| character.is_control() || "\"\\ ".contains(character));
            if !plain {
                return Err(format!(
                    "{what} `{value}` cannot be written into an agent file: it is empty, or \
                     holds a space, a quote, a backslash or a control character"
                ));
            }
        }
        Ok(())
    }

    /// The agent file: the default agent, asking this model for everything a model is
    /// asked for.
    #[must_use]
    pub fn text(&self) -> String {
        let secret = Self::SECRET;
        let (credential, secrets) = match &self.key {
            None => (String::new(), String::new()),
            Some(KeyFrom::Environment(variable)) => (
                format!("secret = \"{secret}\"   # its key: [secrets.{secret}], below\n"),
                format!(
                    "\n# Read from the environment of whoever starts corduroy.\n\
                     [secrets.{secret}]\nenv = \"{variable}\"\n"
                ),
            ),
            Some(KeyFrom::Keyring) => (
                format!("secret = \"{secret}\"   # its key: [secrets.{secret}], below\n"),
                format!(
                    "\n# Read from your keyring, never from this file. Put it there with \
                     `corduroy secrets set {secret}`.\n[secrets.{secret}]\nkind = \
                     \"keyring\"\n"
                ),
            ),
        };
        let reached = format!("base_url = \"{}\"\n{credential}", self.url);
        let (stated, tokens) = self.context.map_or(("# ", 32768), |tokens| ("", tokens));
        let holds = format!(
            "\n# What the model holds at once, as it is served. A long conversation is summarised, \
             and\n# what tools return is cut, to stay within it; not said, neither is.\n\
             {stated}[providers.main.models.\"{}\"]\n{stated}context_tokens = {tokens}\n",
            self.model
        );
        let (shell, said) = shell_of_this_system();
        DEFAULT
            .replace("{{reviewer}}", "")
            .replace("{{review_off}}", REVIEW_OFF)
            .replace("{{secrets}}", &format!("{holds}{secrets}"))
            .replace("{{credential}}", &reached)
            .replace(
                "{{review_said}}",
                "The same model, with fresh eyes, reviews",
            )
            .replace("{{review_model}}", &format!("main/{}", self.model))
            .replace("{{kind}}", &self.kind)
            .replace("{{model}}", &self.model)
            .replace("{{shell}}", shell)
            .replace("{{shell_said}}", said)
    }
}

/// The default agent's shell on this system, as its entry's lines, and what its system
/// prompt says of it. Confined where the system can hold a shell (Linux and macOS), and the
/// plain `PowerShell` elsewhere.
const fn shell_of_this_system() -> (&'static str, &'static str) {
    if cfg!(windows) {
        (POWERSHELL, " Commands run in PowerShell.")
    } else {
        (CONFINED, "")
    }
}

/// The default agent's shell where the system confines one.
const CONFINED: &str = r#"kind = "confined"   # a shell the system holds to what is listed here; "shell" is one held to nothing
write = ["{workspace}"]
# Read and not written, even so. Seatbelt (macOS) holds this; Landlock (Linux) cannot yet,
# and corduroy says so each time it starts.
read_only = ["{workspace}/corduroy.toml", "{data}"]
# read = ["{home}/.cargo", "{home}/.rustup"]   # folders it may read as well, such as a toolchain
# hosts = ["**.crates.io"]                      # host names it may reach; none by default
# network = "unconfined"   # Linux 6.2 to 6.6 cannot hold connections: start anyway, said each time
"#;

/// The default agent's shell on Windows, where nothing confines one yet.
const POWERSHELL: &str = r#"kind = "powershell"   # a persistent shell in {workspace}, held to nothing
"#;

/// Where the default agent's keys come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    /// The system's keyring: a `[secrets.<name>]` entry of `kind = "keyring"` for each.
    Keyring,
    /// The environment, written down: a `[secrets.<name>]` entry with `env` for each.
    Environment,
}

/// What the default agent is written for: whose model it asks, whose model reviews, and
/// where the keys come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Starter {
    /// Whose model the loop asks.
    pub vendor: Vendor,
    /// The other vendor, whose model reviews, where the person has a key for both.
    pub reviewer: Option<Vendor>,
    /// Where the keys come from.
    pub keys: Keys,
}

impl Starter {
    /// The default agent with a model served on this machine by Ollama: no key, so nothing
    /// to say about where one comes from. What an agent with no file is.
    #[must_use]
    pub const fn local() -> Self {
        Self {
            vendor: Vendor::Ollama,
            reviewer: None,
            keys: Keys::Keyring,
        }
    }

    /// The default agent for `vendor`, or for the vendor whose key the environment holds
    /// (Anthropic's, then `OpenAI`'s, else a local Ollama), with its keys from `keys`. With
    /// both keys in the environment, the vendor not asked reviews.
    #[must_use]
    pub fn from_environment(vendor: Option<Vendor>, keys: Keys) -> Self {
        let set = |key: &str| std::env::var_os(key).is_some();
        Self::choose(
            vendor,
            set("ANTHROPIC_API_KEY"),
            set("OPENAI_API_KEY"),
            keys,
        )
    }

    /// As [`from_environment`](Self::from_environment), told which keys are set.
    #[must_use]
    pub fn choose(vendor: Option<Vendor>, anthropic: bool, openai: bool, keys: Keys) -> Self {
        let vendor = vendor.unwrap_or(if anthropic {
            Vendor::Anthropic
        } else if openai {
            Vendor::OpenAi
        } else {
            Vendor::Ollama
        });
        let reviewer = match vendor {
            Vendor::Anthropic if anthropic && openai => Some(Vendor::OpenAi),
            Vendor::OpenAi if anthropic && openai => Some(Vendor::Anthropic),
            _ => None,
        };
        Self {
            vendor,
            reviewer,
            keys,
        }
    }

    /// The vendors whose secrets the agent names, the loop's first.
    #[must_use]
    pub fn secrets(self) -> Vec<Vendor> {
        [Some(self.vendor), self.reviewer]
            .into_iter()
            .flatten()
            .filter(|vendor| vendor.secret().is_some())
            .collect()
    }

    /// The line of a provider's entry that names `vendor`'s secret, if it has one.
    fn credential(self, vendor: Vendor) -> String {
        match vendor.secret() {
            Some(secret) if self.secrets().contains(&vendor) => {
                format!("secret = \"{secret}\"   # its key: [secrets.{secret}], below\n")
            }
            _ => String::new(),
        }
    }

    /// The `[secrets.*]` entries, with a line above them on how a value gets there.
    fn secrets_text(self) -> String {
        let mut text = String::new();
        for vendor in self.secrets() {
            let (Some(name), variable) = (vendor.secret(), vendor.variable()) else {
                continue;
            };
            let entry = match (vendor, self.keys, variable) {
                (Vendor::ChatGpt, Keys::Keyring, _) => {
                    "# Your ChatGPT plan pays for the model: sign in once with `corduroy login`. \
                     The sign-in is\n# kept in your keyring.\n[secrets.chatgpt]\nkind = \
                     \"chatgpt\"\n"
                        .to_owned()
                }
                (Vendor::ChatGpt, ..) => {
                    "# Your ChatGPT plan pays for the model: sign in once with `corduroy login`. \
                     The sign-in is\n# kept in a file of your own, outside every workspace: \
                     without this line it is kept in\n# your keyring.\n[secrets.chatgpt]\n\
                     kind = \"chatgpt\"\nkeep = \"file\"\n"
                        .to_owned()
                }
                (_, Keys::Keyring, _) => format!(
                    "# Read from your keyring, never from this file. Put it there with \
                     `corduroy secrets set {name}`.\n[secrets.{name}]\nkind = \"keyring\"\n"
                ),
                (_, _, Some(variable)) => format!(
                    "# Read from the environment of whoever starts corduroy.\n\
                     [secrets.{name}]\nenv = \"{variable}\"\n"
                ),
                (_, _, None) => continue,
            };
            text.push('\n');
            text.push_str(&entry);
        }
        text
    }

    /// The agent file: the model, the shell, the shipped add-ons with their grants, most of
    /// them off, and where the keys come from, if that is said.
    #[must_use]
    pub fn text(self) -> String {
        let (kind, model) = self.vendor.provider();
        // With a key for both, the vendor the loop does not use reviews its work.
        let alone = || {
            (
                String::new(),
                format!("main/{model}"),
                "The same model, with fresh eyes, reviews",
                REVIEW_OFF,
            )
        };
        let (reviewer, review_model, review_said, review_off) =
            self.reviewer.map_or_else(alone, |other| {
                let (kind, model) = other.provider();
                (
                    format!(
                        "\n# A second provider, so another vendor's model reviews what the main \
                     one writes.\n[providers.reviewer]\nkind = \"{kind}\"\n{}",
                        self.credential(other)
                    ),
                    format!("reviewer/{model}"),
                    "Another vendor's model reviews",
                    "",
                )
            });
        let (shell, said) = shell_of_this_system();
        DEFAULT
            .replace("{{reviewer}}", &reviewer)
            .replace("{{review_off}}", review_off)
            .replace("{{secrets}}", &self.secrets_text())
            .replace("{{credential}}", &self.credential(self.vendor))
            .replace("{{review_said}}", review_said)
            .replace("{{review_model}}", &review_model)
            .replace("{{kind}}", kind)
            .replace("{{model}}", model)
            .replace("{{shell}}", shell)
            .replace("{{shell_said}}", said)
    }
}

/// The line that leaves `review` off, where the model that reviews would be the one that
/// wrote the change.
const REVIEW_OFF: &str = "enabled = false   # take this line out to turn it on\n";

/// The agent `corduroy init` writes, and the one used when there is no agent file.
///
/// It lists every shipped add-on with its grants, and turns on the few an agent needs to
/// work in a workspace: each tool more is paid for in every request.
const DEFAULT: &str = r#"# A corduroy agent. Everything it can do is listed here; edit to change it.
# Strings may use {workspace}, {data} (the .corduroy directory) and {home}.

system = """
You are a careful coding agent working in {workspace}. Read before you change anything, \
keep changes small, and say what you did.{{shell_said}}"""
provider = "main"
model = "{{model}}"
max_turns = 50

[providers.main]
kind = "{{kind}}"   # anthropic, openai, ollama, *-compatible, or a provider oi-kit knows
{{credential}}# max_tokens = 16000   # the most one answer may take; by default, the model's own limit
# thinking = "medium"  # off, low, medium, high or max, for a model that can think
{{reviewer}}{{secrets}}
[kernels.shell]
{{shell}}
# The agent's page in a browser, served on this machine while corduroy runs: what the agent
# does as it does it, Allow and Refuse for what a gate asks, a box to type a prompt in and
# a button that stops a run. Take the # off the two lines below to turn it on. corduroy
# then says the address when it starts: a new one each time, which lets in whoever has it.
# A third line, port = 4747, keeps the port the same.
# [extensions.page]
# kind = "page"

# For a model that loses its way, a small one most of all: a reply that says nothing is
# asked for once more, and a tool call made three times in a row with the same result is
# not run a fourth time. Take the # off the two lines below to turn it on; a third line,
# repeats = 5, lets a call be repeated more often.
# [extensions.nudges]
# kind = "nudges"

# The names the model knows the tools by. Each add-on's tool is named <add-on>__<tool>
# (pi-tools__read); a line here gives it a shorter name, and a name belongs to one tool.
# Take a line out and the tool keeps its full name; point one at another add-on's tool to
# have that tool go by the name. The names of an add-on that is off wait for it.
#
# Seven are on. Two more of the add-ons that are on are left out, because the seven do
# their work: tree (find and read show what a directory holds) and now (the date is in the
# system prompt). To have one, take the # off its line here and name it in its add-on's
# `tools` below.
[tools]
read = "pi-tools__read"
write = "pi-tools__write"
edit = "pi-tools__edit"
bash = "pi-tools__bash"
# tree = "pi-tools__tree"
grep = "search__grep"
find = "search__find"
web_fetch = "fetch__web_fetch"
skills_list = "skills__list"
skill_view = "skills__view"
skill_manage = "skills__manage"
# now = "today__now"
todo_read = "todo__read"
todo_write = "todo__write"
memory_save = "memory__save"
memory_recall = "memory__recall"
memory_forget = "memory__forget"
recall_search = "recall__search"
recall_sessions = "recall__sessions"
summarize = "summarize__summarize"
review = "review__review"
delegate = "subagents__delegate"
add_on_search = "add-on-manager__search"
add_on_list = "add-on-manager__list"
add_on_load = "add-on-manager__load"
add_on_unload = "add-on-manager__unload"

# read, write, edit and bash, within the workspace. The agent file and the log are out of
# reach whatever this says.
[[add-ons]]
name = "pi-tools"
path = "pi_tools.wasm"
config = { kernel = "shell", tools = ["read", "write", "edit", "bash"] }
[add-ons.grants]
fs-read = ["{workspace}/**"]
fs-write = { allow = ["{workspace}/**"], deny = ["{workspace}/.git/**"] }
kernel = "shell"

# bash from another add-on, in pi-tools' place: each command goes through rtk, which
# shortens what it prints before the model reads it (it has to be installed; a call says so
# when it is not). To turn it on, take the # off these lines, write
# bash = "lean-shell__bash" in [tools] above, and give pi-tools
# config = { kernel = "shell", tools = ["read", "write", "edit"] }, so that the
# model is not offered two shells.
# [[add-ons]]
# name = "lean-shell"
# path = "lean_shell.wasm"
# config = { kernel = "shell" }
# grants = { kernel = "shell" }

# grep and find: searching the workspace without a command. They only look, so the approval
# gate below does not ask about them as it does about a grep run in the shell.
[[add-ons]]
name = "search"
path = "search.wasm"
grants = { fs-read = ["{workspace}/**"] }

# web_fetch: a page on the web, as text. It may ask any host name, and the approval gate asks you
# about each fetch, since an address is something sent out. To stop the asking, add
# "web_fetch" to approval's allow list; to keep it to some host names, name them here in place
# of "*" (http = ["docs.rs", "github.com"]).
[[add-ons]]
name = "fetch"
path = "fetch.wasm"
grants = { http = "*" }

# Asks you before any tool that changes something: auto, smart, approve or chat. Tools that
# only change the agent's own notes are allowed.
[[add-ons]]
name = "approval"
path = "approval.wasm"
config = { mode = "smart", allow = ["todo_write", "memory_save", "skill_manage", "delegate"] }
# What it guards, which only `[experimental] guards = "declared"` holds it to.
gates = ["tool/call"]

# Asks you about destructive commands and credentials in a call, stops a model repeating
# itself, and warns it when a tool's output tries to give it instructions.
[[add-ons]]
name = "inspect"
path = "inspect.wasm"
# What it hears, which only `[experimental] hearing = "granted"` holds it to.
grants = { log-read = ["*:tool/result", "*:run/end"] }
# What it guards, which only `[experimental] guards = "declared"` holds it to.
gates = ["tool/call"]

# AGENTS.md, .goosehints and CLAUDE.md in the workspace, in the system prompt.
[[add-ons]]
name = "hints"
path = "hints.wasm"
config = { files = ["{workspace}/AGENTS.md", "{workspace}/.goosehints", "{workspace}/CLAUDE.md"] }
grants = { fs-read = ["{workspace}/AGENTS.md", "{workspace}/.goosehints", "{workspace}/CLAUDE.md"] }

# Today's date in the system prompt, which a model otherwise takes from its training. It is
# the date in UTC unless you say how far your clock is from it, with
# utc_offset = "+01:00" in the config. tools = ["now"] offers the time as a tool as well.
[[add-ons]]
name = "today"
path = "today.wasm"
config = { tools = [] }
grants = { clock = "wall" }

# Condenses the start of a long conversation into a summary once a request passes three
# quarters of what the model holds (100000 tokens if the model does not say; set max_tokens
# to choose). The messages stay in the log.
[[add-ons]]
name = "compact"
path = "compact.wasm"
config = { model = "main/{{model}}" }
grants = { llm = "main/{{model}}" }

# The log as a page, written as files: open {data}/viewer/index.html in a browser to see
# each session's conversation, tool calls, timings, tokens and what went wrong, following a
# run as it goes. It shows and cannot be answered on: for that, turn on the page above. The
# directory holds a copy of the log, so set enabled = false if nothing should hold one.
[[add-ons]]
name = "viewer"
path = "viewer.wasm"
config = { dir = "{data}/viewer" }
[add-ons.grants]
log-read = "*"
fs-read = ["{data}/viewer/**"]
fs-write = ["{data}/viewer/**"]
log = "*"

# {{review_said}} the changes in the workspace (git diff and new files) and says
# what is wrong, for the agent to fix before it reports the work done. To have another model
# review, name it here and in the llm grant, as <provider>/<model>.
[[add-ons]]
name = "review"
path = "review.wasm"
{{review_off}}config = { model = "{{review_model}}", kernel = "shell", dir = "{workspace}" }
grants = { fs-read = ["{workspace}/**"], kernel = "shell", llm = "{{review_model}}" }

# The add-ons from here on are off: each offers the model more tools, and what a tool says of
# itself is sent with every request. To turn one on, take its `enabled = false` out. Its
# grants, its tools' names in [tools] and their place on approval's allow list are ready.

# Procedures the agent saves for itself.
[[add-ons]]
name = "skills"
path = "skills.wasm"
enabled = false
config = { dir = "{data}/skills" }
[add-ons.grants]
fs-read = ["{data}/skills/**"]
fs-write = ["{data}/skills/**"]
events = "skills/*"
# What it hears, which only `[experimental] hearing = "granted"` holds it to.
log-read = ["*:tool/result", "*:run/end"]

# A todo list for each session, kept across turns and restarts.
[[add-ons]]
name = "todo"
path = "todo.wasm"
enabled = false
grants = { state = "*", session = "*" }

# Memories by category, as Markdown files you can read and edit.
[[add-ons]]
name = "memory"
path = "memory.wasm"
enabled = false
config = { dir = "{data}/memory" }
grants = { fs-read = ["{data}/memory/**"], fs-write = ["{data}/memory/**"] }

# Search earlier sessions in the log.
[[add-ons]]
name = "recall"
path = "recall.wasm"
enabled = false
grants = { log-read = ["*:message", "*:session/start"] }

# Files read and summarized by a model of its own. An add-on names a model as
# <provider>/<model>, and its llm grant says which models it may ask.
[[add-ons]]
name = "summarize"
path = "summarize.wasm"
enabled = false
config = { model = "main/{{model}}" }
grants = { fs-read = ["{workspace}/**"], llm = "main/{{model}}" }

# Hands a task to a sub-agent with the same tools and its own conversation, and waits for
# its answer. The sub-agent's own tool calls pass the same gates.
[[add-ons]]
name = "subagents"
path = "subagents.wasm"
enabled = false
grants = { service = "sessions" }

# Lets the model load more add-ons from the add-on directory, never granting more than this
# entry holds.
[[add-ons]]
name = "add-on-manager"
path = "add_on_manager.wasm"
enabled = false
config = { dirs = ["{data}/add-ons"] }
grants = { fs-read = ["{data}/add-ons/**"], add-ons = "*", state = "*", session = "*" }

# Prototypes of answers that are still open, a key each: promised to nobody, and off unless
# you take the # off. `corduroy experiments` lists them and says which are on.
# [experimental]
# tool_seconds = 300            # a tool call is given up on after five minutes
# go_on = 2                     # a cut-off answer is asked to go on, twice at most
# queue = "after"               # what is typed on the page while a run is under way waits
# store = "folder"              # the log as a folder, a file for each session
"#;

impl Grant {
    /// The patterns the grant reaches, as written.
    #[must_use]
    pub fn allowed(&self) -> Vec<&str> {
        match self {
            Self::One(pattern) => vec![pattern.as_str()],
            Self::Many(patterns)
            | Self::Scoped {
                allow: patterns, ..
            } => patterns.iter().map(String::as_str).collect(),
        }
    }

    /// Every pattern of the grant, denied ones included, as written.
    fn patterns(&self) -> Vec<&str> {
        let mut patterns = self.allowed();
        if let Self::Scoped { deny, .. } = self {
            patterns.extend(deny.iter().map(String::as_str));
        }
        patterns
    }

    /// The patterns allowed that hold a `*` as one level of a resource that has more, and that
    /// no other pattern of the grant covers; with each, whether the folder it is in is
    /// allowed beside it, which is how a whole tree was once written.
    fn narrow(&self, capability: &str) -> Vec<(String, bool)> {
        if !DEEP.contains(&capability) {
            return Vec::new();
        }
        let allowed = self.allowed();
        let covered = |pattern: &str| {
            allowed.iter().any(|other| {
                *other != pattern
                    && capability::covers(capability, &Pattern::new(*other), &Pattern::new(pattern))
            })
        };
        allowed
            .iter()
            .filter(|pattern| {
                pattern.contains('*')
                    && **pattern != "*"
                    && !pattern.contains("**")
                    && !covered(pattern)
            })
            .map(|pattern| {
                let folder = pattern
                    .strip_suffix("/*")
                    .is_some_and(|folder| allowed.contains(&folder));
                ((*pattern).to_owned(), folder)
            })
            .collect()
    }

    fn scope(&self, places: &Places) -> Scope {
        let (allow, deny): (Vec<&String>, Vec<&String>) = match self {
            Self::One(pattern) => (vec![pattern], Vec::new()),
            Self::Many(patterns) => (patterns.iter().collect(), Vec::new()),
            Self::Scoped { allow, deny } => (allow.iter().collect(), deny.iter().collect()),
        };
        let scope = allow.into_iter().fold(Scope::none(), |scope, pattern| {
            scope.allow(places.expand(pattern))
        });
        deny.into_iter()
            .fold(scope, |scope, pattern| scope.deny(places.expand(pattern)))
    }
}

/// The capabilities whose resources go more than one level deep, so that a `*` in a grant of
/// one may reach less than whoever wrote it thinks.
const DEEP: [&str; 4] = ["fs-read", "fs-write", "http", "llm"];

/// `pattern` with its `*` levels made `**`, where that is how to write the whole tree.
fn deeper(capability: &str, pattern: &str) -> Option<String> {
    if capability == "http" {
        pattern
            .strip_prefix("*.")
            .map(|under| format!("**.{under}"))
    } else {
        pattern
            .strip_suffix("/*")
            .map(|folder| format!("{folder}/**"))
    }
}

/// A grant whose `*` reaches one level, of a resource that has more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Narrow {
    /// The add-on it is granted to.
    pub add_on: String,
    /// The capability.
    pub capability: String,
    /// The pattern, as the agent file has it.
    pub pattern: String,
    /// What to write for everything below as well, where the pattern ends in a `*`.
    pub wide: Option<String>,
    /// Whether the folder the pattern is in is granted beside it: how a whole tree was
    /// written while `*` crossed `/`.
    pub folder: bool,
}

impl fmt::Display for Narrow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} `{}` reaches one level",
            self.add_on, self.capability, self.pattern
        )?;
        self.wide.as_ref().map_or(Ok(()), |wide| {
            write!(f, "; write `{wide}` for everything below as well")
        })
    }
}

/// An agent put together: the harness, and what went wrong loading its plugins.
#[derive(Debug)]
pub struct Agent {
    /// The harness, with every plugin loaded.
    pub harness: Harness,
    /// What the plugins reach outside it through: the kernels, the secrets, the HTTP
    /// clients.
    pub backends: Backends,
    /// What it was put together from.
    pub file: AgentFile,
    /// The agent file that was read, if it came from one and is not the default agent.
    pub source: Option<PathBuf>,
    /// Where the event log is.
    pub log: PathBuf,
    /// Plugins that did not start.
    pub failed: Vec<Unstarted>,
    /// The add-ons as they are in place now, which reading the agent file again changes.
    pub in_place: InPlace,
}

/// The add-ons of an agent as they are in place now: [`Agent::read_again`] changes them.
#[derive(Debug)]
pub struct InPlace(Mutex<Held>);

impl InPlace {
    /// Run `work` with what is in place, held for no longer.
    fn with<R>(&self, work: impl FnOnce(&mut Held) -> R) -> R {
        work(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// The bare names an add-on's tools go by: each its own name and the bare one.
type Bare = Vec<(String, String)>;

/// What of the agent file is in place: its add-ons and `[tools]` table as last read, each
/// add-on with the plugin it is.
#[derive(Debug)]
struct Held {
    tools: BTreeMap<String, String>,
    /// The bare names of the tools of the add-ons that are listed and off.
    off: Vec<String>,
    add_ons: Vec<Placed>,
    /// The MCP servers of its tool belts (a prototype: H20).
    servers: Vec<belts::Server>,
    /// The levels of its tool belts a person changed for this process, each with the level
    /// the file had then (a prototype: H20).
    flipped: BTreeMap<String, Flip>,
    /// The tool belts as they are in place, levels changed here included.
    belts: belts::Belts,
    /// The rest of the file, as the agent was put together from it.
    rest: AgentFile,
}

/// A belt's level changed for this process: what the file said then, and what it is now.
#[derive(Debug, Clone, Copy)]
struct Flip {
    was: Level,
    now: Level,
}

impl Held {
    /// The tool belts, each with what became of its members' tools.
    fn standing(&self) -> Vec<Belt> {
        let add_ons = self.add_ons.iter().filter_map(|placed| {
            Some((
                placed.entry.name.clone(),
                placed.belted.as_ref().map(|(_, standing)| standing)?,
            ))
        });
        let servers = self
            .servers
            .iter()
            .map(|server| (server.said(), &server.standing));
        belts::standing(&self.belts, &add_ons.chain(servers).collect())
    }

    /// `file` with the levels changed for this process in place of its own. A level the
    /// file has changed since stands: the later word is the one that holds.
    fn flipped(&mut self, file: &AgentFile) -> AgentFile {
        let mut file = file.clone();
        self.flipped.retain(|name, flip| {
            file.experimental
                .belts
                .get(name)
                .is_some_and(|belt| belt.level == flip.was)
        });
        for (name, flip) in &self.flipped {
            if let Some(belt) = file.experimental.belts.get_mut(name) {
                belt.level = flip.now;
            }
        }
        file.unpack();
        file
    }
}

/// One add-on in place, and what it was built from.
#[derive(Debug)]
struct Placed {
    entry: AddOnEntry,
    bare: Bare,
    fiber: FiberId,
    /// What its code was when it was loaded, to tell when the file changes (a prototype:
    /// F8). `None` where the file could not be read.
    code: Option<u64>,
    /// What it may offer and what became of its tools, where it is in a tool belt.
    belted: Option<(Offer, Standing)>,
}

impl Placed {
    /// Whether it is what `wanted` asks for.
    fn is(&self, wanted: &Wanted<'_>) -> bool {
        *wanted.entry == self.entry
            && wanted.bare == self.bare
            && wanted.offer.as_ref() == self.belted.as_ref().map(|(offer, _)| offer)
    }

    /// The same add-on, kept in place.
    fn again(&self) -> Self {
        Self {
            entry: self.entry.clone(),
            bare: self.bare.clone(),
            fiber: self.fiber,
            code: self.code,
            belted: self.belted.clone(),
        }
    }
}

/// An add-on the file asks for: its entry, the bare names its tools go by, and what it may
/// offer where it is in a tool belt.
struct Wanted<'a> {
    entry: &'a AddOnEntry,
    bare: Bare,
    offer: Option<Offer>,
}

/// A fingerprint of the code of `entry`, to tell whether its file changed since it was
/// loaded; `None` where it cannot be read. Not a check of what the code is: the add-on host
/// hashes what it loads for that.
fn fingerprint(places: &Places, entry: &AddOnEntry) -> Option<u64> {
    let bytes = fs::read(places.find(&entry.path).ok()?).ok()?;
    let mut hasher = DefaultHasher::new();
    hasher.write(&bytes);
    Some(hasher.finish())
}

/// What reading the agent file again changed. See [`Agent::read_again`].
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct ReadAgain {
    /// The add-ons loaded again, or loaded for the first time, by name.
    pub loaded: Vec<String>,
    /// The add-ons taken out and not loaded again, by name.
    pub removed: Vec<String>,
    /// The parts of the file that changed and are put in place only when the agent is put
    /// together again: everything but `[[add-ons]]` and `[tools]`.
    pub on_restart: Vec<&'static str>,
    /// The add-ons that did not start.
    pub failed: Vec<Unstarted>,
    /// The add-ons whose code changed, their entries the same, now replaced in place by
    /// the new code, by name. Only with `[experimental] replace_add_ons` (a prototype: F8).
    pub replaced: Vec<String>,
    /// The add-ons whose new code did not start, each with why: the old code goes on.
    pub not_replaced: Vec<(String, String)>,
}

impl ReadAgain {
    /// Whether anything changed.
    #[must_use]
    pub const fn changed(&self) -> bool {
        !(self.loaded.is_empty()
            && self.removed.is_empty()
            && self.on_restart.is_empty()
            && self.replaced.is_empty()
            && self.not_replaced.is_empty())
    }
}

impl Agent {
    /// Put in place what changed of the add-ons and the `[tools]` table in `file`, the
    /// agent file read again, while the agent is up: each add-on whose entry or bare names
    /// changed is taken out and loaded again, one no longer listed is taken out, and a new
    /// one is loaded. An add-on that did not start is tried again, whether or not its entry
    /// changed. The other parts of the file are not put in place, and are named in what
    /// this returns. Call it between runs, never while one is driven.
    ///
    /// # Errors
    ///
    /// Returns an [`AgentError`] if an add-on cannot be found or compiled.
    pub fn read_again(
        &self,
        file: &AgentFile,
        places: &Places,
        standard: &Standard,
    ) -> Result<ReadAgain, AgentError> {
        // The add-on hosts as the file's switches make them, as when the agent was put
        // together.
        let standard = &file.experimental.standard(standard);
        let (on_restart, before, servers, file) = self.in_place.with(|held| {
            let on_restart = held.rest.differs_beyond_add_ons(file);
            let file = held.flipped(file);
            let servers = mem::take(&mut held.servers);
            (on_restart, mem::take(&mut held.add_ons), servers, file)
        });
        let file = &file;
        let mut read = ReadAgain {
            on_restart,
            ..ReadAgain::default()
        };
        let wanted = file.wanted();
        // Taken out first, all of them: a bare name may go from one to another.
        let kept = self.take_out(before, &wanted, &mut read.removed);
        let mut hosts = Hosts::new(standard, setup(places, &self.log));
        let mut now = Vec::new();
        let mut loaded = Vec::new();
        for Wanted { entry, bare, .. } in wanted {
            if let Some(held) = kept.iter().find(|held| held.entry == *entry) {
                let mut held = held.again();
                self.replace_changed(&mut held, (file, places), &mut hosts, &mut read)?;
                now.push(held);
                continue;
            }
            if !standard.add_ons() {
                return Err(AgentError::new(format!(
                    "this command loads no add-ons, and the agent file lists `{}`",
                    entry.name
                )));
            }
            let (plugin, belted) = built(&mut hosts, file, places, entry)?;
            let fiber = self.harness.plugin(plugin);
            read.removed.retain(|name| *name != entry.name);
            read.loaded.push(entry.name.clone());
            loaded.push((entry.name.clone(), fiber));
            now.push(Placed {
                entry: entry.clone(),
                bare,
                fiber,
                code: fingerprint(places, entry),
                belted,
            });
        }
        let (servers, changed) = belts::servers(&self.harness, (file, places), standard, servers)?;
        read.loaded.extend(changed.loaded);
        read.removed.extend(changed.removed);
        loaded.extend(servers.iter().map(|server| (server.said(), server.fiber)));
        read.failed = unstarted(&self.harness, loaded);
        self.in_place.with(|held| {
            held.add_ons = now;
            held.servers = servers;
            held.belts.clone_from(&file.experimental.belts);
            held.tools.clone_from(&file.tools);
            held.off = file.names_off();
        });
        Ok(read)
    }

    /// Where `[experimental] replace_add_ons` is on, replace `held` in place where its code changed since it was loaded, its entry the
    /// same: the new code is built from the same entry, so it has the same grants and bare
    /// names, and takes the old one's place in the plugin tree. Where it does not start the
    /// old code goes on, and `read` says why. A prototype (F8 in `docs/open-questions.md`;
    /// X38 in `docs/prototypes.md`).
    fn replace_changed(
        &self,
        held: &mut Placed,
        (file, places): (&AgentFile, &Places),
        hosts: &mut Hosts<'_>,
        read: &mut ReadAgain,
    ) -> Result<(), AgentError> {
        if !file.experimental.replaces_add_ons() {
            return Ok(());
        }
        let code = fingerprint(places, &held.entry);
        if code.is_none() || code == held.code {
            return Ok(());
        }
        let name = held.entry.name.clone();
        let (plugin, belted) = match built(hosts, file, places, &held.entry) {
            Ok(built) => built,
            Err(error) => {
                read.not_replaced.push((name, error.to_string()));
                return Ok(());
            }
        };
        let refused = self
            .harness
            .app()
            .replace(held.fiber, plugin)
            .map_err(|error| AgentError::new(error.to_string()))?;
        match refused {
            None => {
                held.code = code;
                held.belted = belted;
                read.replaced.push(name);
            }
            Some(reason) => read.not_replaced.push((name, reason)),
        }
        Ok(())
    }

    /// Take out each of `placed` that is not as `wanted` says or did not start, naming it in
    /// `removed`, and return the rest.
    fn take_out(
        &self,
        placed: Vec<Placed>,
        wanted: &[Wanted<'_>],
        removed: &mut Vec<String>,
    ) -> Vec<Placed> {
        let started = |fiber: FiberId| {
            let state = self.harness.app().state(fiber).cloned();
            matches!(state, Some(FiberState::Active))
        };
        let (kept, out): (Vec<Placed>, Vec<Placed>) = placed.into_iter().partition(|placed| {
            started(placed.fiber) && wanted.iter().any(|wanted| placed.is(wanted))
        });
        for gone in out {
            let _disposed = self.harness.app().dispose(gone.fiber);
            removed.push(gone.entry.name);
        }
        kept
    }

    /// The names on the `allow` and `deny` lists of the shipped approval gate (an add-on
    /// whose component is `approval.wasm`) that no tool goes by: a line of `[tools]` taken
    /// out, or a tool renamed, leaves a list naming nothing, and a `deny` that names nothing
    /// refuses nothing. A name on `allow` that `[tools]` gives to an add-on listed and off
    /// is not one of them: it waits for the add-on to be turned on. Nor, on either list, is
    /// a tool a [belt](crate::belts) holds back or has off: there is nothing to refuse until
    /// the belt offers it, and then the list is looked at again.
    #[must_use]
    pub fn unmatched(&self) -> Vec<Unmatched> {
        let (gates, off, belts, standing) = self.in_place.with(|held| {
            let gates: Vec<AddOnEntry> = held
                .add_ons
                .iter()
                .filter(|placed| {
                    Path::new(&placed.entry.path).file_name() == Some(OsStr::new(APPROVAL))
                })
                .map(|placed| placed.entry.clone())
                .collect();
            (gates, held.off.clone(), held.belts.clone(), held.standing())
        });
        let tools = self.harness.tools();
        let mut unmatched = Vec::new();
        for gate in &gates {
            for list in ["deny", "allow"] {
                unmatched.extend(
                    listed(gate, list)
                        .filter(|name| tools.get(name).is_none())
                        .filter(|name| list == "deny" || !off.contains(name))
                        .filter(|name| !belts::accounts_for(&belts, &standing, name))
                        .map(|name| Unmatched {
                            add_on: gate.name.clone(),
                            list,
                            name,
                        }),
                );
            }
        }
        unmatched
    }

    /// The add-ons in place that did not start, by name, each with why: those of the agent
    /// as it was put together, and those reading its file again left.
    #[must_use]
    pub fn not_started(&self) -> Vec<Unstarted> {
        let names: Vec<(String, FiberId)> = self.in_place.with(|held| {
            let servers = held
                .servers
                .iter()
                .map(|server| (server.said(), server.fiber));
            held.add_ons
                .iter()
                .map(|placed| (placed.entry.name.clone(), placed.fiber))
                .chain(servers)
                .collect()
        });
        unstarted(&self.harness, names)
    }

    /// The agent's [tool belts](crate::belts) as they are in place, by name. A prototype
    /// (H20 in `docs/open-questions.md`).
    #[must_use]
    pub fn belts(&self) -> Vec<Belt> {
        self.in_place.with(|held| held.standing())
    }

    /// Change the belt `name` to `level` for as long as this process lasts, from the next
    /// time the file is [read again](Self::read_again). The file is not written, and a level
    /// changed in it afterwards takes this one's place. A prototype (H20).
    ///
    /// # Errors
    ///
    /// Names the belts there are, if `name` is none of them.
    pub fn flip(&self, name: &str, level: Level) -> Result<(), AgentError> {
        self.in_place.with(|held| {
            let Some(belt) = held.belts.get(name) else {
                let names: Vec<&str> = held.belts.keys().map(String::as_str).collect();
                return Err(AgentError::new(format!(
                    "there is no belt `{name}`: this agent has {}",
                    if names.is_empty() {
                        "none".to_owned()
                    } else {
                        names.join(", ")
                    }
                )));
            };
            // What the file says: the level in place, unless that is itself a change.
            let was = held.flipped.get(name).map_or(belt.level, |flip| flip.was);
            held.flipped
                .insert(name.to_owned(), Flip { was, now: level });
            Ok(())
        })
    }

    /// The parts that did not start and that a run cannot do without: every one but a
    /// provider the loop does not ask. Any of them may have been a gate, and an agent
    /// without its gate would allow what the gate was there to ask about, so no run is
    /// driven while one is missing.
    pub fn missing(&self) -> impl Iterator<Item = &Unstarted> {
        self.failed.iter().filter(|unstarted| unstarted.needed)
    }
}

/// The names on the list `list` of the configuration of `entry`.
fn listed(entry: &AddOnEntry, list: &str) -> impl Iterator<Item = String> {
    entry
        .config
        .as_ref()
        .and_then(|config| config.get(list))
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect::<Vec<_>>()
        .into_iter()
}

/// The component of the shipped approval gate, whose `allow` and `deny` lists name tools.
const APPROVAL: &str = "approval.wasm";

/// A name on a list of the approval gate's that no tool goes by. See [`Agent::unmatched`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Unmatched {
    /// The approval gate's name in the agent file.
    pub add_on: String,
    /// The list: `allow` or `deny`.
    pub list: &'static str,
    /// The name no tool goes by.
    pub name: String,
}

/// A plugin that was loaded but did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unstarted {
    /// Its name.
    pub plugin: String,
    /// Why not.
    pub reason: String,
    /// Whether a run needs it: false only for a provider the loop does not ask, which the
    /// agent can do without.
    pub needed: bool,
}

/// Put the agent `file` describes together in `places`, from the standard extensions. See
/// [`assemble_from`].
///
/// # Errors
///
/// As [`assemble_from`].
pub fn assemble(file: &AgentFile, places: &Places) -> Result<Agent, AgentError> {
    assemble_from(file, places, &Standard::new())
}

/// Put the agent `file` describes together in `places`, from the standard extensions with the
/// kinds in `extensions` added. See [`assemble_from`].
///
/// # Errors
///
/// As [`assemble_from`].
pub fn assemble_with(
    file: &AgentFile,
    places: &Places,
    extensions: &Extensions,
) -> Result<Agent, AgentError> {
    assemble_from(file, places, &Standard::new().with_kinds(extensions))
}

/// Put the agent `file` describes together in `places`, from the parts in `standard`.
///
/// Opens its log, loads the extensions every agent gets, builds its providers and kernels,
/// registers its secrets, and loads its extensions and then its add-ons with their grants.
/// The log, the agent file and the compiled-code cache are out of reach of every add-on's
/// `fs-read` and `fs-write`, so an add-on cannot change its own grants or rewrite the record.
///
/// # Errors
///
/// Returns an [`AgentError`] if the log cannot be opened, a provider cannot be built, a
/// kernel or extension is of a kind `standard` does not have or cannot be built, an add-on is
/// listed while `standard` loads no add-ons, or an add-on cannot be found or compiled. A
/// plugin that is loaded but does not start is reported in [`Agent::failed`] instead.
pub fn assemble_from(
    file: &AgentFile,
    places: &Places,
    standard: &Standard,
) -> Result<Agent, AgentError> {
    fs::create_dir_all(&places.data)
        .map_err(|error| AgentError::new(format!("{}: {error}", places.data.display())))?;
    // The log is kept as the file's switches say, if they say.
    let standard = &file.experimental.standard(standard);
    let log = file.log_path(places);
    let events = standard.open_log(&log).map_err(|error| {
        let holder = holder(standard, &log);
        AgentError::new(format!("log {}: {error}{holder}", log.display()))
    })?;
    // What this process runs as, before anything else it writes.
    let platform = format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS);
    let mut process =
        ProcessInfo::new("corduroy", env!("CARGO_PKG_VERSION"), platform).pid(std::process::id());
    // The add-on world is the reference add-on host's: a command without it speaks none.
    if standard.add_on_hosts().contains(&add_on_host::WASM) {
        process = process.world(WORLD);
    }
    events
        .emit(process.start())
        .map_err(|error| AgentError::new(format!("log {}: {error}", log.display())))?;
    let mut harness = Harness::open(Arc::new(events))
        .map_err(|error| AgentError::new(error.to_string()))?
        .with_provider(file.provider.clone())
        .with_model(&file.model);
    if let Some(system) = &file.system {
        harness = harness.with_system_prompt(places.expand(system));
    }
    let harness = file.experimental.settings(limited(harness, file), file);
    let backends = Backends::new();
    harness.plugin(backends.clone());
    let mut failed = natives(&harness, &backends, file, places, standard)?;
    failed.extend(extend(&harness, file, places, standard)?);
    failed.extend(tried(&harness, file, places, standard)?);
    let (unstarted_add_ons, in_place) = add_ons(&harness, file, places, standard, &log)?;
    failed.extend(unstarted_add_ons);
    let (servers, _) = belts::servers(&harness, (file, places), standard, Vec::new())?;
    let belted = servers.iter().map(|server| (server.said(), server.fiber));
    failed.extend(unstarted(&harness, belted.collect()));
    failed.extend(packages(&harness, file, places, standard, &log)?);
    file.experimental.settle(&harness)?;
    let held = Held {
        tools: file.tools.clone(),
        off: file.names_off(),
        add_ons: in_place,
        servers,
        flipped: BTreeMap::new(),
        belts: file.experimental.belts.clone(),
        rest: file.clone(),
    };
    Ok(Agent {
        harness,
        backends,
        file: file.clone(),
        source: places.file.clone(),
        log,
        failed,
        in_place: InPlace(Mutex::new(held)),
    })
}

/// `harness` with the limits `file` puts on a run.
const fn limited(mut harness: Harness, file: &AgentFile) -> Harness {
    if let Some(max_turns) = file.max_turns {
        harness = harness.with_max_turns(max_turns);
    }
    if let Some(seconds) = file.max_seconds {
        harness = harness.with_time_limit(Duration::from_secs(seconds));
    }
    if let Some(tokens) = file.max_output_tokens {
        harness = harness.with_output_limit(tokens);
    }
    harness
}

/// Which process last opened the log at `log`, said after why it could not be opened: the
/// one that holds it, where another does. A prototype (H17 in `docs/open-questions.md`):
/// a program that did not start the run can then send that process the signal that stops
/// it. Nothing, where the log cannot be read alongside its writer or names no process.
fn holder(standard: &Standard, log: &Path) -> String {
    let opened = standard.read_log(log).ok().and_then(|events| {
        let start = events
            .iter()
            .rev()
            .find(|event| event.topic == "process/start")?;
        let said: Value = serde_json::from_str(&start.payload).ok()?;
        said.get("pid")?.as_u64()
    });
    opened.map_or_else(String::new, |pid| {
        format!(" (the process that last opened it is {pid})")
    })
}

/// Build the extension `name` of `kind` from `config` and load it. `what` names the entry in
/// an error.
fn load(
    harness: &Harness,
    places: &Places,
    kinds: &Extensions,
    entry: (&str, &str, &str),
    config: Value,
) -> Result<FiberId, AgentError> {
    Ok(harness.plugin(extension_of(places, kinds, entry, config)?))
}

/// Build the extension `name` of `kind` from `config`, as [`load`] does, and leave the
/// loading to whoever asked.
pub(crate) fn extension_of(
    places: &Places,
    kinds: &Extensions,
    entry: (&str, &str, &str),
    config: Value,
) -> Result<Box<dyn Plugin>, AgentError> {
    let (what, name, kind) = entry;
    let failed = |error: &dyn fmt::Display| AgentError::new(format!("{what}: {error}"));
    let config = places.expand_json(config);
    let asked = Asked {
        name,
        config: &config,
        places,
    };
    kinds
        .build(kind, &asked)
        .ok_or_else(|| {
            failed(&format!(
                "this command has no extension kind `{kind}` (it has: {})",
                kinds.kinds().join(", ")
            ))
        })?
        .map_err(|reason| failed(&reason))
}

/// The extensions: those every agent gets, the providers, the secrets, the kernels and the
/// MCP servers, in that order. Returns those that did not start, and the
/// providers that could not be built but that the agent can do without.
fn natives(
    harness: &Harness,
    backends: &Backends,
    file: &AgentFile,
    places: &Places,
    standard: &Standard,
) -> Result<Vec<Unstarted>, AgentError> {
    let kinds = standard.kinds();
    let mut loaded = Vec::new();
    for kind in standard.defaults() {
        let entry = (
            &*format!("extension `{kind}`"),
            kind.as_str(),
            kind.as_str(),
        );
        let id = load(
            harness,
            places,
            kinds,
            entry,
            Value::Object(serde_json::Map::new()),
        )?;
        loaded.push((format!("extension {kind}"), id));
    }
    let mut failed = providers(harness, backends, file)?;
    // Before what names one: an MCP server reveals its token when it connects.
    for (name, secret) in &file.secrets {
        let what = format!("secret `{name}`");
        let config = serde_json::to_value(secret)
            .map_err(|error| AgentError::new(format!("{what}: {error}")))?;
        let kind = secret.extension();
        if !kinds.has(&kind) {
            return Err(AgentError::new(format!(
                "{what} is of kind `{}`, which this command does not have",
                secret.kind_said(),
            )));
        }
        let id = load(harness, places, kinds, (&what, name, &kind), config)?;
        loaded.push((format!("secret {name}"), id));
    }
    for (name, kernel) in &file.kernels {
        let what = format!("kernel `{name}`");
        let kind = kernel_kind(&kernel.kind);
        if !kinds.has(&kind) {
            return Err(AgentError::new(format!(
                "{what} is of kind `{}`, which this command does not have (it has: {})",
                kernel.kind,
                kinds.kernel_kinds().join(", ")
            )));
        }
        let config = serde_json::to_value(&kernel.config)
            .map_err(|error| AgentError::new(format!("{what}: {error}")))?;
        let id = load(harness, places, kinds, (&what, name, &kind), config)?;
        loaded.push((format!("kernel {name}"), id));
    }
    for (name, server) in &file.mcp {
        let what = format!("MCP server `{name}`");
        let config = serde_json::to_value(server)
            .map_err(|error| AgentError::new(format!("{what}: {error}")))?;
        let id = load(harness, places, kinds, (&what, name, MCP), config)?;
        loaded.push((format!("mcp {name}"), id));
    }
    failed.extend(unstarted(harness, loaded));
    Ok(failed)
}

/// The providers. Returns those that could not be built but that the agent can do without.
fn providers(
    harness: &Harness,
    backends: &Backends,
    file: &AgentFile,
) -> Result<Vec<Unstarted>, AgentError> {
    let mut failed = Vec::new();
    for (name, entry) in &file.providers {
        if let Some(secret) = &entry.spec.secret
            && !file.secrets.contains_key(secret)
        {
            return Err(AgentError::new(format!(
                "provider `{name}` names the secret `{secret}`, and there is no \
                 [secrets.{secret}]"
            )));
        }
        // What the file states about a model is the provider's to know as well: an answer's
        // default limit comes from it.
        let mut spec = entry.spec.clone();
        spec.models = entry
            .models
            .iter()
            .map(|(model, stated)| (model.clone(), stated.info()))
            .collect();
        match corduroy_providers::build_with(name, &spec, backends.secrets()) {
            Ok(built) => {
                let described = entry
                    .models
                    .iter()
                    .fold(provider(name.clone(), built), |plugin, (model, stated)| {
                        plugin.describing(model.clone(), stated.info())
                    });
                harness.plugin(described);
            }
            // The provider the loop asks is needed. Without another, the add-ons granted its
            // models are told it is unknown when they ask.
            Err(error) if *name == file.provider => {
                return Err(AgentError::new(error.to_string()));
            }
            Err(error) => failed.push(Unstarted {
                plugin: format!("provider {name}"),
                reason: error.to_string(),
                needed: false,
            }),
        }
    }
    Ok(failed)
}

/// The extensions, each built from its kind. Returns those that did not start.
fn extend(
    harness: &Harness,
    file: &AgentFile,
    places: &Places,
    standard: &Standard,
) -> Result<Vec<Unstarted>, AgentError> {
    let mut loaded = Vec::new();
    for (name, entry) in &file.extensions {
        let what = format!("extension `{name}`");
        let config = serde_json::to_value(&entry.config)
            .map_err(|error| AgentError::new(format!("{what}: {error}")))?;
        let id = load(
            harness,
            places,
            standard.kinds(),
            (&what, name, &entry.kind),
            config,
        )?;
        loaded.push((format!("extension {name}"), id));
    }
    Ok(unstarted(harness, loaded))
}

/// The extensions the `[experimental]` table turns on, each built from its kind. Returns
/// those that did not start.
fn tried(
    harness: &Harness,
    file: &AgentFile,
    places: &Places,
    standard: &Standard,
) -> Result<Vec<Unstarted>, AgentError> {
    let mut loaded = Vec::new();
    for part in file.experimental.parts(file) {
        let what = format!("[experimental] `{}`", part.name);
        let kinds = standard.kinds();
        if !kinds.has(part.kind) {
            return Err(AgentError::new(format!(
                "{what}: this command has no extension kind `{}`",
                part.kind
            )));
        }
        let entry = (what.as_str(), part.name.as_str(), part.kind);
        let id = load(harness, places, kinds, entry, part.config)?;
        loaded.push((format!("experimental {}", part.name), id));
    }
    Ok(unstarted(harness, loaded))
}

/// The extension that looks after the packages the agent writes, where the
/// `[experimental]` table turns it on, with the runtime the agent's add-ons are loaded by.
/// A prototype (I6 in `docs/open-questions.md`). Returns it, if it did not start.
fn packages(
    harness: &Harness,
    file: &AgentFile,
    places: &Places,
    standard: &Standard,
    log: &Path,
) -> Result<Vec<Unstarted>, AgentError> {
    let Some(part) = file.experimental.packages() else {
        return Ok(Vec::new());
    };
    if !standard.add_ons() {
        return Err(AgentError::new(
            "`[experimental] packages = true`: this command loads no add-ons, and a package \
             is one",
        ));
    }
    // A package's code is a component, or a script the script host (one) runs: they are
    // loaded by the reference add-on host.
    let mut runtime = add_on_host::wasm_runtime(&setup(places, log)).map_err(AgentError::new)?;
    // A package hears no more than an add-on of the file does (a prototype: D13).
    if file.experimental.granted_hearing() {
        runtime = runtime.with_granted_hearing();
    }
    // Nor guards more: a package is declared to guard nothing yet (a prototype: X39).
    if file.experimental.declared_guards() {
        runtime = runtime.with_declared_guards();
    }
    harness
        .app()
        .provide(packages::RUNTIME, Arc::new(runtime))
        .map_err(|error| AgentError::new(error.to_string()))?;
    let what = format!("[experimental] `{}`", part.name);
    let entry = (what.as_str(), part.name.as_str(), part.kind);
    let id = load(harness, places, standard.kinds(), entry, part.config)?;
    Ok(unstarted(
        harness,
        vec![(format!("experimental {}", part.name), id)],
    ))
}

/// Those of `loaded` that are not running, with why.
fn unstarted(harness: &Harness, loaded: Vec<(String, FiberId)>) -> Vec<Unstarted> {
    let app = harness.app();
    loaded
        .into_iter()
        .filter_map(|(plugin, id)| {
            let reason = match app.state(id)? {
                FiberState::Failed(reason) => reason.clone(),
                FiberState::Pending => "it is waiting for something it injects".to_owned(),
                FiberState::Active => return None,
                other => format!("it is {other:?}"),
            };
            Some(Unstarted {
                plugin,
                reason,
                needed: true,
            })
        })
        .collect()
}

/// What the agent's add-on hosts are made with: compiled code kept in the agent's own
/// directory, and the log, the agent file and what is the person's own out of every
/// add-on's reach.
fn setup(places: &Places, log: &Path) -> Setup {
    let mut setup = Setup::new(&places.workspace)
        .cache(places.data.join("cache"))
        .protect(log);
    if let Some(path) = &places.file {
        setup = setup.protect(path);
    }
    // What is the person's own, a sign-in among it, is no add-on's to read.
    if let Ok(own) = Places::person() {
        setup = setup.protect(own);
    }
    setup
}

/// The add-on hosts of one agent, each made the first time an entry names its kind.
struct Hosts<'a> {
    standard: &'a Standard,
    setup: Setup,
    made: BTreeMap<String, Arc<dyn AddOnHost>>,
}

impl<'a> Hosts<'a> {
    const fn new(standard: &'a Standard, setup: Setup) -> Self {
        Self {
            standard,
            setup,
            made: BTreeMap::new(),
        }
    }

    /// The add-on host `entry` is loaded by.
    fn of(&mut self, entry: &AddOnEntry) -> Result<Arc<dyn AddOnHost>, AgentError> {
        let kind = entry.runtime.as_deref().unwrap_or(add_on_host::WASM);
        if let Some(host) = self.made.get(kind) {
            return Ok(Arc::clone(host));
        }
        let host = self
            .standard
            .add_on_host(kind, &self.setup)
            .ok_or_else(|| {
                AgentError::new(format!(
                    "add-on `{}`: `runtime = \"{kind}\"` is no add-on host this command has \
                     (it has: {})",
                    entry.name,
                    self.standard.add_on_hosts().join(", ")
                ))
            })?
            .map_err(|error| {
                AgentError::new(format!(
                    "add-on `{}`: add-on host `{kind}`: {error}",
                    entry.name
                ))
            })?;
        self.made.insert(kind.to_owned(), Arc::clone(&host));
        Ok(host)
    }
}

/// The add-ons, each with its grants. Returns those that did not start, and each add-on as
/// it is in place.
fn add_ons(
    harness: &Harness,
    file: &AgentFile,
    places: &Places,
    standard: &Standard,
    log: &Path,
) -> Result<Started, AgentError> {
    let mut enabled = file.add_ons.iter().filter(|entry| entry.enabled).peekable();
    if enabled.peek().is_none() {
        return Ok((Vec::new(), Vec::new()));
    }
    if !standard.add_ons() {
        let names: Vec<&str> = enabled.map(|entry| entry.name.as_str()).collect();
        return Err(AgentError::new(format!(
            "this command loads no add-ons, and the agent file lists {}; set `enabled = false` \
             on them or use a command that does",
            names.join(", ")
        )));
    }
    let mut hosts = Hosts::new(standard, setup(places, log));
    let mut loaded = Vec::new();
    let mut each = Vec::new();
    for entry in enabled {
        let (plugin, belted) = built(&mut hosts, file, places, entry)?;
        let fiber = harness.plugin(plugin);
        loaded.push((entry.name.clone(), fiber));
        each.push(Placed {
            entry: entry.clone(),
            bare: file.bare_of(&entry.name),
            fiber,
            code: fingerprint(places, entry),
            belted,
        });
    }
    Ok((unstarted(harness, loaded), each))
}

/// The add-ons that did not start, and each add-on as it is in place.
type Started = (Vec<Unstarted>, Vec<Placed>);

/// An add-on ready to be plugged in; and, where it is in a tool belt, what it may offer and
/// where to read what became of its tools.
type BuiltAddOn = (Box<dyn Plugin>, Option<(Offer, Standing)>);

/// The add-on of `entry`, loaded by the add-on host it names, with its configuration, its
/// grants and the bare names `file` gives its tools, held to its belt's level if it is in
/// one.
fn built(
    hosts: &mut Hosts<'_>,
    file: &AgentFile,
    places: &Places,
    entry: &AddOnEntry,
) -> Result<BuiltAddOn, AgentError> {
    let failed =
        |error: &dyn fmt::Display| AgentError::new(format!("add-on `{}`: {error}", entry.name));
    let host = hosts.of(entry)?;
    let code = places.find(&entry.path).map_err(AgentError::new)?;
    let config = match &entry.config {
        Some(config) => {
            places.expand_json(serde_json::to_value(config).map_err(|error| failed(&error))?)
        }
        None => Value::Object(serde_json::Map::new()),
    };
    let grants = entry
        .grants
        .iter()
        .fold(Grants::none(), |grants, (capability, grant)| {
            grants.grant(capability.clone(), grant.scope(places))
        });
    let mut load = Load::new(entry.name.clone(), code)
        .config(config.to_string())
        .grants(grants)
        .bare(file.bare_of(&entry.name).into_iter().collect());
    match entry.wait_seconds {
        None => {}
        Some(0) => {
            return Err(failed(
                &"`wait_seconds` is how long its `llm` and `http` calls wait, and 0 is \
                  no time at all; leave it out for the usual two minutes",
            ));
        }
        Some(seconds) => load = load.wait(Duration::from_secs(seconds)),
    }
    if let Some(gates) = &entry.gates {
        load = load.guards(gates.clone());
    }
    let loaded = host.load(load).map_err(|error| failed(&error))?;
    let Some(offer) = file.offer_of(&entry.name) else {
        return Ok((loaded.plugin, None));
    };
    let (member, standing) = belted(loaded.plugin, offer.clone());
    Ok((Box::new(member), Some((offer, standing))))
}

#[cfg(test)]
mod tests {
    use corduroy_backends::{SECRETS, Secret, Secrets};
    use corduroy_harness::core::plugin_fn;
    use corduroy_std::ENV_SECRET;

    use super::*;

    #[test]
    fn the_default_agent_parses() {
        let file = AgentFile::parse(&AgentFile::default_text()).unwrap();
        assert_eq!(file.provider, "main");
        assert_eq!(file.add_ons.len(), 17);
        let on: Vec<&str> = file
            .add_ons
            .iter()
            .filter(|add_on| add_on.enabled)
            .map(|add_on| add_on.name.as_str())
            .collect();
        assert_eq!(
            on,
            [
                "pi-tools", "search", "fetch", "approval", "inspect", "hints", "today", "compact",
                "viewer"
            ]
        );
        assert!(file.add_ons[0].grants.contains_key("kernel"));
        assert_eq!(file.narrow(), Vec::<Narrow>::new());
    }

    #[test]
    fn the_default_agent_gives_each_shipped_tool_its_own_name_bare() {
        // The two it leaves out have their lines too, which wait to have their # taken off.
        let text = ["tree", "now"]
            .iter()
            .fold(AgentFile::default_text(), |text, left_out| {
                let line = format!("\n{left_out} = ");
                assert!(!text.contains(&line), "{left_out}");
                text.replace(&format!("\n# {left_out} = "), &line)
            });
        let file = AgentFile::parse(&text).unwrap();
        let given: Vec<(String, String)> = file.tools.into_iter().collect();
        let mut shipped: Vec<(String, String)> = corduroy_test_support::SHIPPED_NAMES
            .iter()
            .map(|(add_on, tool, bare)| ((*bare).to_owned(), format!("{add_on}__{tool}")))
            .collect();
        shipped.sort();
        assert_eq!(given, shipped);
    }

    #[test]
    fn a_line_of_tools_is_refused_unless_it_names_a_listed_add_ons_tool() {
        let file = |tools: &str| {
            let text = format!(
                "provider = \"p\"\nmodel = \"m\"\n[providers.p]\nkind = \"ollama\"\n[[add-ons]]\nname = \"files\"\npath = \"pi_tools.wasm\"\n\
                 [add-ons.grants]\nkernel = \"shell\"\n[tools]\n{tools}"
            );
            AgentFile::parse(&text).map(|file| file.bare_of("files"))
        };
        assert_eq!(
            file("read = \"files__read\"\nsh = \"files__bash\"").unwrap(),
            [
                ("read".to_owned(), "read".to_owned()),
                ("bash".to_owned(), "sh".to_owned())
            ]
        );
        let refused = |tools: &str| file(tools).unwrap_err().to_string();
        assert!(refused("read = \"other__read\"").contains("of an add-on this file lists"));
        assert!(refused("read = \"files\"").contains("`<add-on>__<tool>`"));
        assert!(refused("\"a.b\" = \"files__read\"").contains("a bare name holds"));
        assert!(refused("a__b = \"files__read\"").contains("a bare name holds"));
    }

    #[test]
    fn replaces_is_refused_with_the_line_that_says_it_now() {
        let text = "provider = \"p\"\nmodel = \"m\"\n[providers.p]\nkind = \"ollama\"\n[[add-ons]]\nname = \"lean-shell\"\npath = \"lean_shell.wasm\"\n\
                    replaces = [\"bash\"]\n";
        let refused = AgentFile::parse(text).unwrap_err().to_string();
        assert!(
            refused.contains("Write `bash = \"lean-shell__bash\"` there instead"),
            "{refused}"
        );
    }

    /// The model the default agent's `review` asks, whether it is on, and the providers the
    /// agent has.
    fn reviewing(anthropic: bool, openai: bool) -> (String, String, bool, Vec<String>) {
        let starter = Starter::choose(None, anthropic, openai, Keys::Keyring);
        let file = AgentFile::parse(&starter.text()).unwrap();
        let review = file.add_ons.iter().find(|p| p.name == "review").unwrap();
        let model = review.config.as_ref().unwrap()["model"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(review.grants.contains_key("llm"));
        let providers = file.providers.keys().cloned().collect();
        (file.model, model, review.enabled, providers)
    }

    #[test]
    fn with_both_keys_the_other_vendor_reviews() {
        let (main, review, on, providers) = reviewing(true, true);
        assert!(on);
        assert_eq!(main, Vendor::Anthropic.provider().1);
        assert_eq!(review, format!("reviewer/{}", Vendor::OpenAi.provider().1));
        assert_eq!(providers, ["main", "reviewer"]);
    }

    #[test]
    fn a_provider_entry_states_what_its_models_hold() {
        let text = "provider = \"p\"\nmodel = \"m\"\n[providers.p]\nkind = \"ollama\"\n\
                    [providers.p.models.m]\ncontext_tokens = 16384\ntools = true\n\
                    takes = [\"text\", \"image\", \"audio\"]\n";
        let file = AgentFile::parse(text).unwrap();
        let stated = file.providers["p"].models["m"].info();
        assert_eq!(stated.context_tokens, Some(16384));
        assert_eq!(stated.tools, Some(true));
        assert_eq!(stated.output_tokens, None);
        assert_eq!(stated.takes("audio"), Some(true));
        assert_eq!(stated.takes("video"), Some(false));
        assert_eq!(stated.returns("text"), None);

        // The `llm` grant is the one list of models an add-on may ask, so there is no other.
        let served = "provider = \"p\"\nmodel = \"m\"\n[providers.p]\nkind = \"ollama\"\n\
                      serve = [\"m\"]\n";
        let error = AgentFile::parse(served).unwrap_err().to_string();
        assert!(error.contains("`llm` grant"), "{error}");
        // A key nobody knows is an error, in the provider's entry and in a model's.
        for typo in [
            text.replace("context_tokens", "context"),
            text.replace("kind = \"ollama\"\n", "kind = \"ollama\"\nmax_token = 5\n"),
        ] {
            let error = AgentFile::parse(&typo).unwrap_err().to_string();
            assert!(error.contains("unknown field"), "{error}");
        }
    }

    /// The secrets an agent file names, each with its kind and its other keys.
    fn secrets_of(file: &AgentFile) -> Vec<(String, String, String)> {
        file.secrets
            .iter()
            .map(|(name, entry)| {
                let config = serde_json::to_string(&entry.config).unwrap();
                (name.clone(), entry.kind_said().to_owned(), config)
            })
            .collect()
    }

    #[test]
    fn the_agent_init_writes_says_where_each_key_comes_from() {
        let entry = |name: &str, kind: &str, config: &str| {
            (name.to_owned(), kind.to_owned(), config.to_owned())
        };
        // An agent with no file asks a model served here: no key, no secret, and nothing
        // read from the environment to decide either.
        let file = AgentFile::parse(&AgentFile::default_text()).unwrap();
        assert!(file.secrets.is_empty());
        assert_eq!(file.providers.len(), 1);
        assert_eq!(file.providers["main"].spec.kind, "ollama");
        assert_eq!(file.providers["main"].spec.key_variable(), None);

        // In the keyring: an entry for each vendor, named by its provider.
        let kept = Starter::choose(None, true, true, Keys::Keyring);
        let file = AgentFile::parse(&kept.text()).unwrap();
        assert_eq!(
            secrets_of(&file),
            [
                entry("anthropic", "keyring", "{}"),
                entry("openai", "keyring", "{}")
            ]
        );
        assert_eq!(
            file.providers["main"].spec.secret.as_deref(),
            Some("anthropic")
        );
        assert_eq!(
            file.providers["reviewer"].spec.secret.as_deref(),
            Some("openai")
        );

        // In the environment, written down.
        let env = Starter::choose(Some(Vendor::OpenAi), false, false, Keys::Environment);
        let file = AgentFile::parse(&env.text()).unwrap();
        assert_eq!(
            secrets_of(&file),
            [entry("openai", "env", r#"{"env":"OPENAI_API_KEY"}"#)]
        );
        assert_eq!(file.model, Vendor::OpenAi.provider().1);

        // A ChatGPT plan is a sign-in whatever else is said: kept in the keyring, which
        // needs nothing written, or in a file where keys are not kept in the keyring.
        for (keys, config) in [
            (Keys::Environment, r#"{"keep":"file"}"#),
            (Keys::Keyring, "{}"),
        ] {
            let plan = Starter::choose(Some(Vendor::ChatGpt), true, true, keys);
            let file = AgentFile::parse(&plan.text()).unwrap();
            assert_eq!(secrets_of(&file), [entry("chatgpt", "chatgpt", config)]);
            assert_eq!(
                file.providers["main"].spec.secret.as_deref(),
                Some("chatgpt")
            );
            assert_eq!(file.providers.len(), 1);
        }

        // A model served here has no key to keep anywhere.
        let local = Starter::choose(Some(Vendor::Ollama), true, true, Keys::Keyring);
        let file = AgentFile::parse(&local.text()).unwrap();
        assert!(file.secrets.is_empty());
        assert_eq!(file.providers["main"].spec.kind, "ollama");
    }

    #[test]
    fn a_secret_that_says_nothing_is_kept_in_the_keyring_and_one_that_names_a_variable_is_read() {
        let kinds = |secrets: &str| {
            let file = AgentFile::parse(&format!("{BARE}{secrets}")).unwrap();
            file.secrets
                .values()
                .map(|entry| (entry.kind_said().to_owned(), entry.extension()))
                .collect::<Vec<_>>()
        };
        let kind = |said: &str, extension: &str| (said.to_owned(), extension.to_owned());
        // Nothing said: the keyring. Naming a variable is what makes it the environment.
        assert_eq!(kinds("[secrets.a]\n"), [kind("keyring", "keyring-secret")]);
        assert_eq!(
            kinds("[secrets.a]\nenv = \"A_TOKEN\"\n"),
            [kind("env", "env-secret")]
        );
        // A kind that is said is the kind, whatever else the entry holds.
        assert_eq!(
            kinds("[secrets.a]\nkind = \"env\"\nenv = \"A_TOKEN\"\n"),
            [kind("env", "env-secret")]
        );
        assert_eq!(
            kinds("[secrets.a]\nkind = \"chatgpt\"\n"),
            [kind("chatgpt", "chatgpt-secret")]
        );

        // A misspelt `env` does not quietly become a variable or anything else: the
        // keyring kind takes no setting, and says so.
        let places = Places::new(corduroy_test_support::scratch("cli-secret-default"), None);
        let typo = AgentFile::parse(&format!("{BARE}[secrets.a]\nenvv = \"A_TOKEN\"\n")).unwrap();
        let error = assemble(&typo, &places).unwrap_err().to_string();
        assert_eq!(error, "secret `a`: `envv` is not a setting of this kind");
    }

    #[test]
    fn a_model_init_is_told_of_is_asked_for_everything_and_its_key_comes_from_where_said() {
        let served = |key| Served {
            kind: "openai-compatible".to_owned(),
            url: "http://127.0.0.1:8080/v1".to_owned(),
            model: "lfm3-1.7b".to_owned(),
            context: None,
            key,
        };
        // One command's worth: nothing left to change by hand, and it reads as an agent.
        let local = served(None);
        local.check().unwrap();
        let file = AgentFile::parse(&local.text()).unwrap();
        assert_eq!(
            (file.provider.as_str(), file.model.as_str()),
            ("main", "lfm3-1.7b")
        );
        let main = &file.providers["main"].spec;
        assert_eq!(main.kind, "openai-compatible");
        assert_eq!(main.base_url.as_deref(), Some("http://127.0.0.1:8080/v1"));
        assert_eq!(main.secret, None);
        assert!(file.secrets.is_empty());
        // Every add-on that asks a model asks this one, in its config and in its grant.
        let text = local.text();
        assert!(!text.contains("qwen3") && !text.contains("{{"), "{text}");
        assert_eq!(text.matches("main/lfm3-1.7b").count(), 6, "{text}");

        // What it holds is written where it is known, and is a line to fill in where not.
        assert!(file.providers["main"].models.is_empty());
        assert!(text.contains("# context_tokens = 32768"), "{text}");
        let mut sized = served(None);
        sized.context = Some(32768);
        let file = AgentFile::parse(&sized.text()).unwrap();
        let model = &file.providers["main"].models["lfm3-1.7b"];
        assert_eq!(model.context_tokens, Some(32768));

        let kept = served(Some(KeyFrom::Environment("GATEWAY_KEY".to_owned())));
        let file = AgentFile::parse(&kept.text()).unwrap();
        assert_eq!(file.providers["main"].spec.secret.as_deref(), Some("main"));
        assert_eq!(secrets_of(&file)[0].0, "main");
        assert!(kept.text().contains("env = \"GATEWAY_KEY\""));
        let kept = served(Some(KeyFrom::Keyring));
        let file = AgentFile::parse(&kept.text()).unwrap();
        assert_eq!(file.secrets["main"].extension(), "keyring-secret");

        // What would not stay inside its quotes, or is no kind, is refused before a file
        // is written.
        let mut odd = served(None);
        odd.model = "a\"b".to_owned();
        assert!(odd.check().unwrap_err().contains("--model"));
        odd = served(None);
        odd.kind = "gemini".to_owned();
        assert!(odd.check().unwrap_err().contains("openai-compatible"));
    }

    #[test]
    fn with_one_key_the_same_model_would_review_and_is_off() {
        for (anthropic, openai) in [(true, false), (false, true), (false, false)] {
            let (main, review, on, providers) = reviewing(anthropic, openai);
            assert!(
                !on,
                "the model that wrote the change reviews only where asked to"
            );
            assert_eq!(format!("main/{main}"), review);
            assert_eq!(providers, ["main"]);
        }
    }

    #[test]
    fn mistakes_are_named() {
        let unknown_provider = "provider = \"x\"\nmodel = \"m\"\n";
        assert!(
            AgentFile::parse(unknown_provider)
                .unwrap_err()
                .to_string()
                .contains("[providers.x]")
        );
        let bad_grant = "provider = \"p\"\nmodel = \"m\"\n[providers.p]\nkind = \"ollama\"\n\
                         [[add-ons]]\nname = \"a\"\npath = \"a.wasm\"\ngrants = { fs = \"*\" }\n";
        let error = AgentFile::parse(bad_grant).unwrap_err().to_string();
        assert!(error.contains("`fs`, which is not a capability"), "{error}");
        let typo =
            "provider = \"p\"\nmodel = \"m\"\nmax_turn = 3\n[providers.p]\nkind = \"ollama\"\n";
        assert!(
            AgentFile::parse(typo)
                .unwrap_err()
                .to_string()
                .contains("max_turn")
        );
    }

    /// An agent with no plugins, whose log is in a scratch directory.
    const BARE: &str = "provider = \"p\"\nmodel = \"m\"\n[providers.p]\nkind = \"ollama\"\n";

    #[test]
    fn the_keyrings_old_word_is_refused_with_the_line_to_write() {
        for (entry, write) in [
            ("[secrets.s]\nkind = \"keychain\"\n", "kind = \"keyring\""),
            (
                "[secrets.s]\nkind = \"chatgpt\"\nkeep = \"keychain\"\n",
                "keep = \"keyring\"",
            ),
            (
                "[extensions.e]\nkind = \"keychain-secret\"\n",
                "kind = \"keyring-secret\"",
            ),
        ] {
            let said = AgentFile::parse(&format!("{BARE}{entry}"))
                .unwrap_err()
                .to_string();
            assert!(said.contains(write), "{said}");
        }
    }

    #[test]
    fn an_extension_is_built_from_its_kind_and_its_configuration() {
        use corduroy_harness::core::{GATES, Gates};

        let workspace = corduroy_test_support::scratch("cli-extension");
        let places = Places::new(workspace.clone(), None);
        // A kind that declares a decision point named in its configuration.
        let extensions = Extensions::builtin().kind("point", |asked| {
            let point = asked.text("point").ok_or("`point` is required")?.to_owned();
            Ok(Box::new(plugin_fn(asked.name, &[GATES], move |ctx| {
                let gates = ctx.injected::<Gates>(GATES)?;
                gates.declare(ctx, point.clone(), "a point of the test's own")?;
                Ok(())
            })))
        });
        let text = format!(
            "{BARE}[extensions.outbound]\nkind = \"point\"\npoint = \"{{workspace}}/leave\"\n\
             [extensions.scratch]\nkind = \"shell-kernel\"\n"
        );
        let file = AgentFile::parse(&text).unwrap();

        let agent = assemble_with(&file, &places, &extensions).unwrap();

        assert_eq!(agent.failed, Vec::new());
        let point = format!("{}/leave", workspace.display());
        assert!(agent.harness.gates().declared(&point));
        assert_eq!(agent.backends.kernels().names(), ["scratch"]);
    }

    #[test]
    fn an_extension_of_no_known_kind_or_with_a_bad_entry_is_named() {
        let places = Places::new(corduroy_test_support::scratch("cli-extension-bad"), None);
        let unknown = format!("{BARE}[extensions.box]\nkind = \"docker-kernel\"\n");
        let file = AgentFile::parse(&unknown).unwrap();
        let error = assemble(&file, &places).unwrap_err().to_string();
        assert_eq!(
            error,
            "extension `box`: this command has no extension kind `docker-kernel` (it has: \
             chatgpt-secret, compaction-layer, confined-kernel, env-secret, http-client, keyring-secret, mcp, nudges, \
             page, powershell-kernel, shell-kernel, x-acp-agent, x-acp-client, \
             x-add-on-shaping, x-fallback, x-go-on, x-packages, x-prompt-order, \
             x-scheduler, x-together)"
        );

        let refusing = Extensions::none().kind("picky", |_| Err("`image` is required".into()));
        let picky = format!("{BARE}[extensions.box]\nkind = \"picky\"\n");
        let file = AgentFile::parse(&picky).unwrap();
        let error = assemble_with(&file, &places, &refusing)
            .unwrap_err()
            .to_string();
        assert_eq!(error, "extension `box`: `image` is required");
    }

    #[test]
    fn a_kernel_is_built_from_its_kind_and_refuses_what_it_does_not_know() {
        let places = Places::new(corduroy_test_support::scratch("cli-kernel-kinds"), None);
        let bash = format!("{BARE}[kernels.work]\nkind = \"shell\"\nprogram = \"bash\"\n");
        let agent = assemble(&AgentFile::parse(&bash).unwrap(), &places).unwrap();
        assert_eq!(agent.backends.kernels().names(), ["work"]);
        // The log stays locked while an agent holds it.
        drop(agent);

        let typo = format!("{BARE}[kernels.work]\nkind = \"shell\"\ndri = \"/tmp\"\n");
        let error = assemble(&AgentFile::parse(&typo).unwrap(), &places)
            .unwrap_err()
            .to_string();
        assert_eq!(
            error,
            "kernel `work`: `dri` is not a setting of this kind (it has: dir, program, env, pass, prefix)"
        );

        let docker = format!("{BARE}[kernels.box]\nkind = \"docker\"\n");
        let file = AgentFile::parse(&docker).unwrap();
        let error = assemble(&file, &places).unwrap_err().to_string();
        assert_eq!(
            error,
            "kernel `box` is of kind `docker`, which this command does not have (it has: \
             confined, powershell, shell)"
        );
        // A command that brings the kind has it.
        let with_docker =
            Standard::new().with_kinds(&Extensions::none().kind(kernel_kind("docker"), |asked| {
                Ok(Box::new(corduroy_std::shell::shell_kernel(asked.name, "/")))
            }));
        let agent = assemble_from(&file, &places, &with_docker).unwrap();
        assert_eq!(agent.backends.kernels().names(), ["box"]);
    }

    #[test]
    fn the_standard_parts_can_be_swapped() {
        use corduroy_harness::core::EventStream;

        let workspace = corduroy_test_support::scratch("cli-standard-parts");
        let places = Places::new(workspace, None);
        let file = AgentFile::parse(BARE).unwrap();

        // The HTTP client comes with every agent, unless the command leaves it out.
        let agent = assemble(&file, &places).unwrap();
        assert_eq!(agent.backends.http().names(), ["http", "https"]);
        drop(agent);
        let bare = Standard::new().without_kind("http-client");
        let agent = assemble_from(&file, &places, &bare).unwrap();
        assert_eq!(agent.backends.http().names(), Vec::<String>::new());
        drop(agent);

        // Another store for the log: here, none at all.
        let elsewhere = Places::new(corduroy_test_support::scratch("cli-standard-log"), None);
        let in_memory = Standard::new().with_log(|_| Ok(EventStream::new()));
        let agent = assemble_from(&file, &elsewhere, &in_memory).unwrap();
        assert!(!agent.log.exists());

        // A command without add-ons refuses an agent that lists one.
        let listed = format!("{BARE}[[add-ons]]\nname = \"a\"\npath = \"a.wasm\"\n");
        let error = assemble_from(
            &AgentFile::parse(&listed).unwrap(),
            &places,
            &Standard::new().without_add_ons(),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("loads no add-ons"), "{error}");
    }

    /// An add-on host of the tests' own: the add-on it loads offers one tool, `<name>__said`,
    /// which answers with what the host was asked to load.
    struct Echoing;

    impl AddOnHost for Echoing {
        fn load(&self, load: Load) -> Result<corduroy_add_on::Loaded, String> {
            use corduroy_add_on::Loaded;

            let said = format!(
                "{} {} {}",
                load.path.file_name().unwrap().to_string_lossy(),
                load.config,
                load.grants.capabilities().collect::<Vec<_>>().join(",")
            );
            let plugin = echo(load.name, said);
            Ok(Loaded::new(
                Box::new(plugin),
                vec!["fs-read".to_owned()],
                "0",
            ))
        }
    }

    /// The add-on [`Echoing`] loads: one tool, answering `said`.
    fn echo(name: String, said: String) -> impl Plugin {
        use corduroy_harness::core::{TOOLS, Tool, ToolSpec, Tools, tool_fn};

        let tool = format!("{name}__said");
        plugin_fn(name, &[TOOLS], move |ctx| {
            let said = said.clone();
            let spec = ToolSpec::new(tool.clone(), "what was loaded", "{}");
            let entry: Arc<dyn Tool> = Arc::new(tool_fn(spec, move |_| Ok(said.clone())));
            ctx.injected::<Tools>(TOOLS)?
                .register(ctx, tool.clone(), entry)?;
            Ok(())
        })
    }

    #[test]
    fn an_entry_is_loaded_by_the_add_on_host_its_runtime_names() {
        let workspace = corduroy_test_support::scratch("cli-add-on-hosts");
        fs::write(workspace.join("echo.js"), "").unwrap();
        let places = Places::new(workspace, None);
        let listed = format!(
            "{BARE}[[add-ons]]\nname = \"echo\"\npath = \"{{workspace}}/echo.js\"\nruntime = \"echoing\"\n\
             config = {{ loud = true }}\ngrants = {{ fs-read = \"{{workspace}}/*\" }}\n"
        );
        let file = AgentFile::parse(&listed).unwrap();

        // The standard set has the reference add-on host alone.
        let error = assemble(&file, &places).unwrap_err().to_string();
        assert!(
            error.contains(
                "`runtime = \"echoing\"` is no add-on host this command has (it has: wasm)"
            ),
            "{error}"
        );

        // A command of its own adds one; the entry is loaded by it, with what it says.
        let own = Standard::new().with_add_on_host("echoing", |_| Ok(Arc::new(Echoing)));
        assert_eq!(own.add_on_hosts(), ["echoing", "wasm"]);
        let agent = assemble_from(&file, &places, &own).unwrap();
        let said = agent
            .harness
            .tools()
            .get("echo__said")
            .unwrap()
            .call("{}")
            .unwrap();
        assert_eq!(said.to_text(), "echo.js {\"loud\":true} fs-read");
    }

    #[test]
    fn secrets_and_mcp_servers_are_built_from_kinds_a_command_can_swap() {
        let places = Places::new(corduroy_test_support::scratch("cli-secret-kinds"), None);
        let file = AgentFile::parse(&format!(
            "{BARE}[secrets.token]\nenv = \"CORDUROY_TEST_TOKEN\"\n\
             [mcp.remote]\nurl = \"http://127.0.0.1:9/mcp\"\nbearer_token_env = \"CORDUROY_UNSET\"\n"
        ))
        .unwrap();

        // The standard kinds: the secret from the environment; the MCP server's bearer token
        // is read when it is built, and its variable is not set.
        let error = assemble(&file, &places).unwrap_err().to_string();
        assert_eq!(error, "MCP server `remote`: $CORDUROY_UNSET is not set");

        // A command of its own keeps secrets elsewhere and reaches MCP servers its own way.
        let own = Extensions::none()
            .kind(ENV_SECRET, |asked| {
                let name = format!("{}-from-the-keyring", asked.name);
                Ok(Box::new(plugin_fn(asked.name, &[SECRETS], move |ctx| {
                    let secret: Arc<dyn Secret> = Arc::new(|| Ok("value".to_owned()));
                    ctx.injected::<Secrets>(SECRETS)?
                        .register(ctx, name.clone(), secret)?;
                    Ok(())
                })))
            })
            .kind(MCP, |asked| {
                Ok(Box::new(plugin_fn(asked.name, &[], |_| Ok(()))))
            });
        let agent = assemble_with(&file, &places, &own).unwrap();
        assert_eq!(agent.backends.secrets().names(), ["token-from-the-keyring"]);
        assert!(agent.failed.is_empty(), "{:?}", agent.failed);
    }

    #[test]
    fn an_mcp_server_sends_the_secret_it_names_which_is_there_before_it_connects() {
        use corduroy_std::keyring::{Keyring as _, Memory};

        let server = "[mcp.remote]\nurl = \"http://127.0.0.1:9/mcp\"\nsecret = \"token\"\n\
                      timeout_seconds = 2\n";
        // A secret the file does not have is refused when the file is read.
        let error = AgentFile::parse(&format!("{BARE}{server}"))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("names the secret `token`, and there is no [secrets.token]"),
            "{error}"
        );

        // One source for a token, not two.
        let places = Places::new(corduroy_test_support::scratch("cli-mcp-secret"), None);
        let kept = format!("{BARE}{server}[secrets.token]\nkind = \"keyring\"\n");
        let both = kept.replace(
            "secret = \"token\"",
            "secret = \"token\"\nbearer_token_env = \"X\"",
        );
        let error = assemble(&AgentFile::parse(&both).unwrap(), &places)
            .unwrap_err()
            .to_string();
        assert_eq!(
            error,
            "MCP server `remote`: names both a `secret` and a `bearer_token_env`: give one"
        );

        // Kept in the keyring, the token is read when the server is connected to. Nothing
        // listens there, so the server does not start, for that reason and not for its token.
        let keyring = Arc::new(Memory::new());
        keyring.set("token", "t0ken").unwrap();
        let standard = Standard::new().with_keyring(Arc::<Memory>::clone(&keyring));
        let agent = assemble_from(&AgentFile::parse(&kept).unwrap(), &places, &standard).unwrap();
        // Read twice: the value, and then the host names it may go to, kept beside it.
        assert_eq!(keyring.reads(), 2);
        let [unstarted] = agent.failed.as_slice() else {
            panic!(
                "only the server should not have started: {:?}",
                agent.failed
            );
        };
        assert_eq!(unstarted.plugin, "mcp remote");
        assert!(!unstarted.reason.contains("secret"), "{}", unstarted.reason);
        assert!(!unstarted.reason.contains("t0ken"), "{}", unstarted.reason);

        // Put in for another host name, the token is not sent to this one, and that is why the
        // server does not start.
        // The log has one writer at a time.
        drop(agent);
        keyring.set("token.hosts", "mcp.example.org").unwrap();
        let agent = assemble_from(&AgentFile::parse(&kept).unwrap(), &places, &standard).unwrap();
        let [refused] = agent.failed.as_slice() else {
            panic!(
                "only the server should not have started: {:?}",
                agent.failed
            );
        };
        assert!(
            refused.reason.contains(
                "secret `token` does not name `127.0.0.1` among the hosts it may be sent to"
            ),
            "{}",
            refused.reason
        );
    }

    #[test]
    fn grants_expand_their_places() {
        let places = Places::new(PathBuf::from("/work"), None);
        let grant = Grant::Scoped {
            allow: vec!["{workspace}/*".into()],
            deny: vec!["{workspace}/.git/**".into()],
        };
        let scope = grant.scope(&places);
        assert!(scope.permits("/work/main.rs"));
        assert!(!scope.permits("/work/src/main.rs"));
        assert!(!scope.permits("/work/.git/config"));
        assert!(!scope.permits("/elsewhere"));
        assert_eq!(places.expand("{data}/skills"), "/work/.corduroy/skills");
    }

    #[test]
    fn a_grant_that_reaches_one_level_is_pointed_at() {
        let listed = |grants: &str| {
            let entry = "[[add-ons]]\nname = \"a\"\npath = \"a.wasm\"\n";
            AgentFile::parse(&format!("{BARE}{entry}[add-ons.grants]\n{grants}\n"))
        };
        let file = listed(
            "fs-read = [\"{workspace}\", \"{workspace}/*\"]\n\
             fs-write = [\"{workspace}/out/*\", \"{workspace}/**\"]\n\
             http = \"*.example.org\"\nllm = \"*\"\nevents = \"skills/*\"\n",
        )
        .unwrap();

        let said: Vec<(String, bool)> = file
            .narrow()
            .iter()
            .map(|narrow| (narrow.to_string(), narrow.folder))
            .collect();
        assert_eq!(
            said,
            [
                (
                    "a: fs-read `{workspace}/*` reaches one level; write `{workspace}/**` for \
                     everything below as well"
                        .to_owned(),
                    true
                ),
                (
                    "a: http `*.example.org` reaches one level; write `**.example.org` for \
                     everything below as well"
                        .to_owned(),
                    false
                ),
            ]
        );

        for (grants, why) in [
            ("http = \"*example.org\"", "`*example` is neither"),
            (
                "fs-read = { allow = [\"*\"], deny = [\"/a**\"] }",
                "`**` is a whole segment",
            ),
        ] {
            let refused = listed(grants).unwrap_err().to_string();
            assert!(refused.contains(why), "{refused}");
        }
    }
}
