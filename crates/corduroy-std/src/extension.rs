//! Extension kinds: the extensions an agent file can ask for.
//!
//! An *extension* is a plugin compiled into the command: native Rust, trusted with the host's
//! authority, and loaded into the same plugin tree as everything else. It is how an agent
//! gets what the core deliberately does not have: a kernel that runs in a container, a step
//! of the loop, a decision point of its own, a service add-ons call. Being compiled in, the
//! extensions an agent file can ask for are the *kinds* its command was built with, and a
//! new kind means rebuilding the command; an add-on (a WebAssembly component) needs no rebuild:
//!
//! ```toml
//! [extensions.scratch]
//! kind = "shell-kernel"            # every other key is the extension's own configuration
//! dir = "{workspace}/scratch"
//! ```
//!
//! The agent file's other native entries are built the same way. `[kernels.<name>]` with
//! `kind = "shell"` asks for the kind `shell-kernel` ([`kernel_kind`]), `[mcp.<name>]` for the
//! kind [`MCP`] and `[secrets.<name>]` for the kind [`KEYRING_SECRET`], or [`ENV_SECRET`]
//! where the entry names a variable, or `<kind>-secret` where it gives a `kind`
//! ([`secret_kind`]: [`CHATGPT_SECRET`]), each
//! with the entry's keys as its configuration. So a command built for another system can
//! bring a kernel, an MCP client or a source of secrets of its own, under a kind of its own
//! or under the standard kind's name.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use corduroy_chatgpt::{ChatGpt, Store, Vault, chatgpt_secret};
use corduroy_harness::core::{
    KernelError, Plugin, SECRETS, Scope, Secret, Secrets, Spawn, plugin_fn,
};
use corduroy_keyring::{Keyring, Os, keyring_secret};
use corduroy_mcp::{Transport, mcp_server};
use corduroy_shell::{Confinement, ShellKernel, shell_kernel_of};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::places::Places;

/// The extension kind a `[mcp.<name>]` entry is built from.
pub const MCP: &str = "mcp";

/// The extension kind of a secret read from the environment: what a `[secrets.<name>]` entry
/// that names a variable (`env`) is built from.
pub const ENV_SECRET: &str = "env-secret";

/// The extension kind of a secret that is a `ChatGPT` sign-in: what a `[secrets.<name>]`
/// entry with `kind = "chatgpt"` is built from.
pub const CHATGPT_SECRET: &str = "chatgpt-secret";

/// The extension kind of a secret kept in the system's keyring: what a `[secrets.<name>]`
/// entry is built from when it says `kind = "keyring"`, or says nothing at all.
pub const KEYRING_SECRET: &str = "keyring-secret";

/// The word the keyring had before it was renamed. An agent file or a command line that
/// still says it is refused with the word to write instead, never read as a second spelling.
pub const OLD_KEYRING: &str = "keychain";

/// The extension kind that serves the agent's page in a browser.
pub const PAGE: &str = "page";

/// The extension kind that speaks to a model that has lost its way: one that answers with
/// nothing, or makes the same call over and over ([`crate::nudges`]).
pub const NUDGES: &str = "nudges";

/// The extension kind a `[secrets.<name>]` entry of `kind` is built from: `<kind>-secret`.
#[must_use]
pub fn secret_kind(kind: &str) -> String {
    format!("{kind}-secret")
}

/// The extension kind a `[kernels.<name>]` entry of `kind` is built from: `<kind>-kernel`.
#[must_use]
pub fn kernel_kind(kind: &str) -> String {
    format!("{kind}-kernel")
}

/// One `[extensions.<name>]` (or `[kernels.<name>]`) entry, as the function that builds its
/// kind sees it.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    /// The entry's name. The plugin built should go by it, or by a name made from it.
    pub name: &'a str,
    /// The entry's keys other than `kind`, as a JSON object, with `{workspace}`, `{data}`
    /// and `{home}` filled in.
    pub config: &'a Value,
    /// Where the agent works and keeps its things.
    pub places: &'a Places,
}

impl Asked<'_> {
    /// The string under `key` of the configuration, if there is one.
    #[must_use]
    pub fn text(&self, key: &str) -> Option<&str> {
        self.config.get(key).and_then(Value::as_str)
    }

    /// The strings under `key`: a list of strings, or none if there is no `key`.
    ///
    /// # Errors
    ///
    /// If `key` holds something other than a list of strings.
    pub fn texts(&self, key: &str) -> Result<Vec<String>, String> {
        let Some(value) = self.config.get(key) else {
            return Ok(Vec::new());
        };
        value
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .map(|item| item.as_str().map(str::to_owned))
                    .collect()
            })
            .ok_or_else(|| format!("`{key}` must be a list of strings"))
    }

    /// The table of strings under `key`, or an empty one if there is no `key`.
    ///
    /// # Errors
    ///
    /// If `key` holds something other than a table of strings.
    pub fn table(&self, key: &str) -> Result<BTreeMap<String, String>, String> {
        let Some(value) = self.config.get(key) else {
            return Ok(BTreeMap::new());
        };
        value
            .as_object()
            .and_then(|fields| {
                fields
                    .iter()
                    .map(|(name, item)| item.as_str().map(|item| (name.clone(), item.to_owned())))
                    .collect()
            })
            .ok_or_else(|| format!("`{key}` must be a table of strings"))
    }

    /// Refuse a configuration with a key other than `keys`, so that a misspelt key is an
    /// error rather than a setting silently ignored.
    ///
    /// # Errors
    ///
    /// Names the first key that is not one of `keys`, and the keys there are.
    pub fn only(&self, keys: &[&str]) -> Result<(), String> {
        let unknown = self
            .config
            .as_object()
            .and_then(|config| config.keys().find(|key| !keys.contains(&key.as_str())));
        match unknown {
            Some(key) if keys.is_empty() => Err(format!("`{key}` is not a setting of this kind")),
            Some(key) => Err(format!(
                "`{key}` is not a setting of this kind (it has: {})",
                keys.join(", ")
            )),
            None => Ok(()),
        }
    }
}

/// A persistent shell with an initially empty environment.
#[derive(Deserialize, JsonSchema, Default)]
#[serde(default, deny_unknown_fields)]
struct ShellSettings {
    /// Working directory. Defaults to the workspace.
    dir: Option<String>,
    /// Executable to run in place of the default shell.
    program: Option<String>,
    /// Variables to set in the shell.
    env: BTreeMap<String, String>,
    /// Variables inherited from the command.
    pass: Vec<String>,
    /// Launcher and arguments before the shell program.
    prefix: Vec<String>,
}

impl ShellSettings {
    fn build(self, asked: &Asked<'_>, shell: ShellKernel) -> Box<dyn Plugin> {
        let dir = self
            .dir
            .map_or_else(|| asked.places.workspace.clone(), PathBuf::from);
        let shell = self.env.into_iter().fold(
            shell.in_dir(dir).with_prefix(self.prefix),
            |shell, (name, value)| shell.with_env(name, value),
        );
        let shell = self.pass.into_iter().fold(shell, ShellKernel::passing);
        Box::new(shell_kernel_of(asked.name.to_owned(), shell))
    }
}

/// A shell with operating system limits on files and network access.
#[derive(Deserialize, JsonSchema, Default)]
#[serde(default, deny_unknown_fields)]
struct ConfinedSettings {
    /// Working directory. Defaults to the workspace.
    dir: Option<String>,
    /// Executable to run in place of the default shell.
    program: Option<String>,
    /// Variables to set in the shell.
    env: BTreeMap<String, String>,
    /// Variables inherited from the command.
    pass: Vec<String>,
    /// Folders the shell may read.
    read: Vec<String>,
    /// Folders the shell may read and write. Defaults to the working directory.
    write: Option<Vec<String>>,
    /// Protected paths within writable folders. Defaults to the agent file and data directory.
    read_only: Option<Vec<String>>,
    /// Host names the shell may reach.
    hosts: Vec<String>,
    /// Whether the shell may start if network confinement is unavailable.
    network: Network,
}

#[derive(Deserialize, Serialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
enum Network {
    #[default]
    Held,
    Unconfined,
}

fn confined_kernel_in(asked: &Asked<'_>, entry: ConfinedSettings) -> Built {
    let dir = entry
        .dir
        .map_or_else(|| asked.places.workspace.clone(), PathBuf::from);
    let paths = |items: Vec<String>| {
        items
            .into_iter()
            .map(|path| asked.places.workspace.join(path))
            .collect::<Vec<_>>()
    };
    let write = entry.write.map_or_else(|| vec![dir.clone()], paths);
    let read_only = entry.read_only.map_or_else(
        || {
            asked
                .places
                .file
                .iter()
                .cloned()
                .chain([asked.places.data.clone()])
                .collect()
        },
        paths,
    );
    let confinement = Confinement::new()
        .network_unconfined_where_unheld(matches!(entry.network, Network::Unconfined));
    let confinement = paths(entry.read)
        .into_iter()
        .fold(confinement, Confinement::reading);
    let confinement = write.into_iter().fold(confinement, Confinement::writing);
    let confinement = read_only
        .into_iter()
        .fold(confinement, Confinement::read_only);
    let confined = entry
        .hosts
        .into_iter()
        .fold(confinement, Confinement::reaching)
        .with_temporary_folder()
        .prepare()
        .map_err(|error| match error {
            KernelError::Unavailable(why) => why,
            other => other.to_string(),
        })?;
    let shell = entry
        .program
        .map_or_else(ShellKernel::new, ShellKernel::program)
        .in_dir(dir)
        .confined(confined);
    let shell = entry
        .env
        .into_iter()
        .fold(shell, |shell, (name, value)| shell.with_env(name, value));
    let shell = entry.pass.into_iter().fold(shell, ShellKernel::passing);
    Ok(Box::new(shell_kernel_of(asked.name.to_owned(), shell)))
}

/// Serve the agent's page on the loopback interface.
#[derive(Debug, Deserialize, JsonSchema, Default)]
#[serde(default, deny_unknown_fields)]
pub struct PageSettings {
    /// Port to listen on. Zero selects any free port.
    pub port: u16,
}

impl PageSettings {
    /// The page as configured, before any experimental switches.
    #[must_use]
    pub const fn config(&self) -> corduroy_page::Config {
        corduroy_page::Config::new().port(self.port)
    }
}

/// Read the settings of a page.
///
/// # Errors
///
/// A key the page does not take, or a port outside the range of a `u16`.
pub fn page_config(asked: &Asked<'_>) -> Result<corduroy_page::Config, String> {
    Ok(decode::<PageSettings>(asked.config)?.config())
}

/// An MCP server: a `command` started through a kernel, or a `url`. An extension of the kind
/// `mcp`, with the entry's keys as its configuration.
#[derive(schemars::JsonSchema, Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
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

/// The MCP server `[mcp.<name>]` describes: a `command` started through a kernel (`shell` by
/// default), or a `url`, with the `secret` or the variable (`bearer_token_env`) its bearer
/// token comes from.
fn mcp_server_in(asked: &Asked<'_>, entry: McpEntry) -> Built {
    if entry.secret.is_some() && entry.url.is_none() {
        return Err("`secret` is the bearer token of a server at a `url`".to_owned());
    }
    if entry.secret.is_some() && entry.bearer_token_env.is_some() {
        return Err("names both a `secret` and a `bearer_token_env`: give one".to_owned());
    }
    let transport = match (entry.command, entry.url) {
        (Some(program), None) => Transport::Stdio {
            kernel: entry.kernel.unwrap_or_else(|| "shell".to_owned()),
            spawn: Spawn {
                program,
                args: entry.args,
                env: entry.env.into_iter().collect(),
            },
        },
        (None, Some(url)) => {
            let bearer_token = entry
                .bearer_token_env
                .map(|variable| {
                    std::env::var(&variable).map_err(|_| format!("${variable} is not set"))
                })
                .transpose()?;
            Transport::Http { url, bearer_token }
        }
        _ => return Err("needs a `command` or a `url`, not both".to_owned()),
    };
    let server = mcp_server(asked.name, transport);
    let server = match entry.secret {
        Some(secret) => server.with_secret(secret),
        None => server,
    };
    Ok(Box::new(match entry.timeout_seconds {
        None => server,
        Some(seconds) => server.with_timeout(Duration::from_secs(seconds)),
    }))
}

#[derive(JsonSchema)]
#[schemars(deny_unknown_fields)]
struct NoSettings {}

impl<'de> Deserialize<'de> for NoSettings {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fields = BTreeMap::<String, serde::de::IgnoredAny>::deserialize(deserializer)?;
        if let Some(key) = fields.keys().next() {
            return Err(serde::de::Error::unknown_field(key, &[]));
        }
        Ok(Self {})
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EnvSettings {
    /// Name of the environment variable holding the secret.
    env: String,
    /// Host names the secret may be sent to. An empty list permits none.
    hosts: Option<Vec<String>>,
}

/// The secret `[secrets.<name>]` describes, read from the environment variable `env` each
/// time a request needs it.
fn env_secret_in(asked: &Asked<'_>, entry: EnvSettings) -> Built {
    let variable = entry.env;
    let hosts = entry.hosts.map(host_scope).transpose()?;
    let name = asked.name.to_owned();
    Ok(Box::new(plugin_fn(
        format!("secret-{name}"),
        &[SECRETS],
        move |ctx| {
            let variable = variable.clone();
            let secret: Arc<dyn Secret> = Arc::new(move || {
                std::env::var(&variable).map_err(|_| format!("${variable} is not set"))
            });
            let secret = match hosts.clone() {
                Some(hosts) => corduroy_harness::core::secret::to_hosts(secret, hosts),
                None => secret,
            };
            ctx.injected::<Secrets>(SECRETS)?
                .register(ctx, name.clone(), secret)?;
            Ok(())
        },
    )))
}

/// The variable a `[secrets.<name>]` entry of the kind [`ENV_SECRET`] reads.
///
/// # Errors
///
/// If the entry has another setting, or no `env`.
pub fn env_variable<'a>(asked: &'a Asked<'_>) -> Result<&'a str, String> {
    asked.only(&["env", HOSTS])?;
    asked
        .text("env")
        .ok_or_else(|| "`env` is required".to_owned())
}

/// The key by which a `[secrets.<name>]` entry lists the host names its value may be sent to.
///
/// A prototype, for a secret read from the environment: the meaning is decided and the
/// form is not (B9 in `docs/open-questions.md`; see `docs/prototypes.md`).
pub const HOSTS: &str = "hosts";

/// The host names a `[secrets.<name>]` entry names under [`HOSTS`], if it has the key: a list of
/// host names, each a pattern as an `http` grant's are. An empty list names none, and the
/// secret then goes nowhere.
///
/// # Errors
///
/// If the key holds something other than a list of host names.
pub fn hosts_said(asked: &Asked<'_>) -> Result<Option<Scope>, String> {
    if asked.config.get(HOSTS).is_none() {
        return Ok(None);
    }
    host_scope(asked.texts(HOSTS)?).map(Some)
}

fn host_scope(hosts: Vec<String>) -> Result<Scope, String> {
    if let Some(bad) = hosts.iter().find(|host| !host_pattern(host)) {
        return Err(format!(
            "`{HOSTS}` names `{bad}`, which is no host name: a host name is one such as \
             api.example.com, without a scheme, a port or a path"
        ));
    }
    Ok(hosts.into_iter().fold(Scope::none(), Scope::allow))
}

/// Whether `host` can be a host name, or a pattern over host names: lowercase letters, digits, `.`,
/// `-`, `:` (in an IPv6 address) and `*`.
#[must_use]
pub fn host_pattern(host: &str) -> bool {
    let plain = |character: char| {
        character.is_ascii_lowercase() || character.is_ascii_digit() || ".-:*".contains(character)
    };
    !host.is_empty() && host.chars().all(plain)
}

/// The entry's name, if it can name what a person keeps: a sign-in's file, an item of a
/// keyring. `what` says which, for the error.
fn plain_name<'a>(asked: &Asked<'a>, what: &str) -> Result<&'a str, String> {
    let plain = |character: char| character.is_ascii_alphanumeric() || "-_".contains(character);
    if asked.name.is_empty() || !asked.name.chars().all(plain) {
        return Err(format!(
            "{what} is kept under its entry's name, which may hold only letters, digits, `-` \
             and `_`"
        ));
    }
    Ok(asked.name)
}

/// The name of the item a `[secrets.<name>]` entry of the kind [`KEYRING_SECRET`] is kept
/// as: the entry's own, so that every agent of a person's that names it shares the value.
///
/// # Errors
///
/// If the entry has a setting (the kind takes none), or its name cannot name an item.
pub fn keyring_item<'a>(asked: &Asked<'a>) -> Result<&'a str, String> {
    asked.only(&[])?;
    plain_name(asked, "a secret in the keyring")
}

/// A `ChatGPT` sign-in as one item of a keyring. No entry's name holds a `.`, so the
/// item is never one a `[secrets.<name>]` entry of the kind [`KEYRING_SECRET`] reads.
struct SignInItem {
    keyring: Arc<dyn Keyring>,
    item: String,
}

impl Vault for SignInItem {
    fn name(&self) -> String {
        self.keyring.name()
    }

    fn load(&self) -> Result<Option<String>, String> {
        self.keyring.get(&self.item)
    }

    fn save(&self, text: &str) -> Result<(), String> {
        self.keyring.set(&self.item, text)
    }

    fn remove(&self) -> Result<bool, String> {
        self.keyring.remove(&self.item)
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SignInSettings {
    /// Where to store the sign-in.
    #[serde(default)]
    keep: Keep,
}

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
enum Keep {
    #[default]
    Keyring,
    File,
}

/// The `ChatGPT` sign-in `[secrets.<name>]` names.
///
/// It is the one kept under the entry's name, so that every agent of the person's that
/// names it shares it. It is kept in `keyring`, as the item `chatgpt-sign-in.<name>`,
/// unless the entry says `keep = "file"`: then in a file in the person's own directory.
/// The file is the choice to write down, and never what a machine without a keyring gets
/// by itself.
///
/// # Errors
///
/// If the entry has another setting, `keep` is neither, its name cannot name a file, or
/// there is no directory of the person's own.
pub fn chatgpt_in(asked: &Asked<'_>, keyring: &Arc<dyn Keyring>) -> Result<ChatGpt, String> {
    if asked.text("keep") == Some(OLD_KEYRING) {
        return Err(format!(
            "`keep = \"{OLD_KEYRING}\"` is the old word: write `keep = \"keyring\"`"
        ));
    }
    sign_in(asked, keyring, decode::<SignInSettings>(asked.config)?.keep)
}

fn sign_in(asked: &Asked<'_>, keyring: &Arc<dyn Keyring>, keep: Keep) -> Result<ChatGpt, String> {
    let name = plain_name(asked, "a ChatGPT sign-in")?;
    let store = Store::named(&Places::person()?, name);
    let store = match keep {
        Keep::Keyring => store.kept_in(Arc::new(SignInItem {
            keyring: Arc::clone(keyring),
            item: format!("chatgpt-sign-in.{name}"),
        })),
        Keep::File => store,
    };
    Ok(ChatGpt::new(store))
}

/// The plugin of an extension, or what is wrong with its entry.
pub type Built = Result<Box<dyn Plugin>, String>;

/// Builds the plugin of one extension kind.
type Build = dyn Fn(&Asked<'_>) -> Built + Send + Sync;

// A prototype (H3, E13, X45). Keep the parser and schema with the builder, so
// replacing a kind cannot leave the previous kind's settings behind.
struct Kind {
    build: Box<Build>,
    settings: Option<Settings>,
}

type Validate = fn(&Value) -> Result<(), String>;

struct Settings {
    schema: fn(&mut SchemaGenerator) -> Schema,
    validate: Validate,
}

// Decode the expanded entry through TOML's value deserializer, which keeps the
// failing key path in the error even after the original spans have gone.
fn decode<T: DeserializeOwned>(config: &Value) -> Result<T, String> {
    toml::Value::deserialize(config)
        .map_err(|error| error.to_string())?
        .try_into()
        .map_err(|error| setting_error(&error))
}

// Serde includes the offending value in type and enum errors. Keep the key and
// expectation, without repeating a potentially sensitive configuration value.
fn setting_error(error: &toml::de::Error) -> String {
    let message = error.message();
    let rendered = error.to_string();
    let path = rendered.strip_prefix(message).unwrap_or_default().trim();
    let reason = if message.starts_with("unknown field") || message.starts_with("missing field") {
        message.to_owned()
    } else if let Some((_, expected)) = message.rsplit_once(", expected ") {
        match expected {
            "u16" => format!("expected a whole number from 0 to {}", u16::MAX),
            "usize" | "u64" | "u32" => "expected a nonnegative whole number".to_owned(),
            _ => format!("expected {expected}"),
        }
    } else {
        "invalid setting".to_owned()
    };
    if path.is_empty() {
        reason
    } else {
        format!("{reason} {path}")
    }
}

/// The extension kinds a command was built with, by name.
#[derive(Clone, Default)]
pub struct Extensions {
    kinds: BTreeMap<String, Arc<Kind>>,
}

impl fmt::Debug for Extensions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Extensions").field(&self.kinds()).finish()
    }
}

impl Extensions {
    /// No kinds at all.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// The kinds the standard extensions bring:
    ///
    /// | Kind | Configuration | What it adds |
    /// | --- | --- | --- |
    /// | `shell-kernel` | `dir` (default `{workspace}`), `program` (default `sh`; any POSIX shell, such as `bash`, Git for Windows' included), `prefix` (a launcher argv), `env` (variables to set), `pass` (variables of the command's own environment to hand through) | a persistent shell as the kernel named like the entry, starting from an empty environment; what `[kernels.<name>]` with `kind = "shell"` builds |
    /// | `powershell-kernel` | `dir` (default `{workspace}`), `program` (default `powershell` on Windows, `pwsh` elsewhere), `prefix`, `env`, `pass` | a persistent PowerShell as the kernel named like the entry; what `[kernels.<name>]` with `kind = "powershell"` builds |
    /// | `confined-kernel` | `dir` (default `{workspace}`), `program`, `env`, `pass` as `shell-kernel`'s; `read` and `write` (folders read beneath, and read and written beneath: `write` is the workspace by default), `read_only` (paths read and not written even there: the agent file and `{data}` by default), `hosts` (host names it reaches, or patterns over them: none by default), `network` (`held`, or `unconfined` to start where the system cannot hold connections) | a shell the operating system holds to what is listed (Landlock on Linux 6.2 and later, Seatbelt on macOS), with a temporary folder of its own, as the kernel named like the entry; it does not start where it cannot be held; what `[kernels.<name>]` with `kind = "confined"` builds |
    /// | `http-client` | none | the client the `http` capability sends through, for `http` and `https` |
    /// | `page` | `port` (any free one by default) | the agent's page in a browser, served on `127.0.0.1` at an address the command says when it is about to run the agent: the record as it grows, a gate's question answered there, a prompt typed and a run stopped |
    /// | `nudges` | `empty_answer` (`true`), `repeats` (3; 0 for no limit) | two steps of the loop for a model that has lost its way: a reply with no words and no tool call is answered once with a request for the answer, and a call made `repeats` times in a row with the same input and the same result (or that begins a cycle of two or three calls come round `repeats` times, each the same each time) is answered with why instead of being run again |
    /// | `mcp` | `command` (with `args`, `env` and `kernel`, `shell` by default) or `url` (with `secret` or `bearer_token_env`), and `timeout_seconds` | the tools of one MCP server, as `<name>__<tool>`; what `[mcp.<name>]` builds |
    /// | `env-secret` | `env`, and `hosts` (a prototype: the host names the value may be sent to) | the secret named like the entry, read from that environment variable when it is used; what `[secrets.<name>]` builds |
    /// | `keyring-secret` | none | the secret named like the entry, read from the system's keyring (the macOS Keychain, the Windows Credential Manager, the Secret Service) when it is first used; what `[secrets.<name>]` with `kind = "keyring"` builds |
    /// | `chatgpt-secret` | `keep` (`keyring`, the default, or `file`) | the secret named like the entry: the access token of a `ChatGPT` sign-in (`corduroy login`), renewed as it runs out; what `[secrets.<name>]` with `kind = "chatgpt"` builds |
    ///
    /// The prototypes a switch loads, under kinds that begin with `x-`, are not among them:
    /// they are the crate `corduroy-experimental`'s, which the command adds as it reads an
    /// agent file's `[experimental]` table.
    #[must_use]
    pub fn builtin() -> Self {
        let kinds = Self::none()
            .typed(kernel_kind("shell"), |asked, entry: ShellSettings| {
                let shell = entry
                    .program
                    .as_deref()
                    .map_or_else(ShellKernel::new, ShellKernel::program);
                Ok(entry.build(asked, shell))
            })
            .typed(kernel_kind("powershell"), |asked, entry: ShellSettings| {
                let shell = entry
                    .program
                    .as_deref()
                    .map_or_else(ShellKernel::powershell, ShellKernel::powershell_program);
                Ok(entry.build(asked, shell))
            })
            .typed(kernel_kind("confined"), confined_kernel_in)
            .typed("http-client", |_, _: NoSettings| {
                Ok(Box::new(corduroy_http::http_client()))
            })
            .typed(PAGE, |asked, entry: PageSettings| {
                Ok(Box::new(corduroy_page::page(asked.name, entry.config())))
            })
            .typed(NUDGES, |asked, config| {
                Ok(Box::new(crate::nudges::nudges(
                    asked.name.to_owned(),
                    config,
                )))
            })
            .typed(MCP, mcp_server_in);
        let system: Arc<dyn Keyring> = Arc::new(Os::new());
        kinds.typed(ENV_SECRET, env_secret_in).keeping_in(&system)
    }

    /// With the kinds that keep something in a keyring reading `keyring`:
    /// [`KEYRING_SECRET`], and [`CHATGPT_SECRET`] for an entry that does not say `keep = "file"`.
    #[must_use]
    pub fn keeping_in(self, keyring: &Arc<dyn Keyring>) -> Self {
        let (items, sign_ins) = (Arc::clone(keyring), Arc::clone(keyring));
        self.typed(KEYRING_SECRET, move |asked, _: NoSettings| {
            let item = plain_name(asked, "a secret in the keyring")?;
            Ok(Box::new(keyring_secret(
                asked.name.to_owned(),
                Arc::clone(&items),
                item.to_owned(),
            )))
        })
        .typed(CHATGPT_SECRET, move |asked, entry: SignInSettings| {
            Ok(Box::new(chatgpt_secret(
                asked.name.to_owned(),
                sign_in(asked, &sign_ins, entry.keep)?,
            )))
        })
    }

    /// Add the kind `name`, built by `build`. A kind of that name already there is replaced.
    #[must_use]
    pub fn kind(
        mut self,
        name: impl Into<String>,
        build: impl Fn(&Asked<'_>) -> Built + Send + Sync + 'static,
    ) -> Self {
        self.kinds.insert(
            name.into(),
            Arc::new(Kind {
                build: Box::new(build),
                settings: None,
            }),
        );
        self
    }

    /// Register a kind with its own settings (prototype H3, E13, X45).
    /// Use a named-field struct with `#[serde(deny_unknown_fields)]`. The entry's
    /// `kind` is reserved and has already been removed. Use doc comments for hints.
    #[must_use]
    pub fn typed<T: DeserializeOwned + JsonSchema>(
        mut self,
        name: impl Into<String>,
        build: impl Fn(&Asked<'_>, T) -> Built + Send + Sync + 'static,
    ) -> Self {
        let kind = Kind {
            build: Box::new(move |asked| build(asked, decode::<T>(asked.config)?)),
            settings: Some(Settings {
                schema: T::json_schema,
                validate: |config| decode::<T>(config).map(drop),
            }),
        };
        self.kinds.insert(name.into(), Arc::new(kind));
        self
    }

    /// Describe a typed kind without building it. Share the generator across kinds
    /// so references to nested types resolve in the same document.
    pub fn schema(&self, kind: &str, generator: &mut SchemaGenerator) -> Option<Schema> {
        let settings = self.kinds.get(kind)?.settings.as_ref()?;
        Some((settings.schema)(generator))
    }

    /// Check expanded settings without building. An untyped kind returns `Ok(false)`.
    ///
    /// # Errors
    ///
    /// An unknown kind or settings its type cannot read.
    pub fn validate(&self, kind: &str, config: &Value) -> Result<bool, String> {
        let entry = self
            .kinds
            .get(kind)
            .ok_or_else(|| format!("unknown extension kind `{kind}`"))?;
        if let Some(settings) = &entry.settings {
            (settings.validate)(config)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Add every kind of `other`, replacing kinds of the same name.
    #[must_use]
    pub fn merged(mut self, other: &Self) -> Self {
        self.kinds.extend(
            other
                .kinds
                .iter()
                .map(|(name, build)| (name.clone(), Arc::clone(build))),
        );
        self
    }

    /// Without the kind `name`, if there was one.
    #[must_use]
    pub fn without(mut self, name: &str) -> Self {
        self.kinds.remove(name);
        self
    }

    /// Whether there is a kind `name`.
    #[must_use]
    pub fn has(&self, name: &str) -> bool {
        self.kinds.contains_key(name)
    }

    /// The names of the kinds, sorted.
    #[must_use]
    pub fn kinds(&self) -> Vec<&str> {
        self.kinds.keys().map(String::as_str).collect()
    }

    /// The kinds a `[kernels.<name>]` entry can have: those of the `<kind>-kernel` kinds.
    #[must_use]
    pub fn kernel_kinds(&self) -> Vec<&str> {
        self.kinds
            .keys()
            .filter_map(|kind| kind.strip_suffix("-kernel"))
            .collect()
    }

    /// Build the plugin `asked` describes as an extension of `kind`. `None` if there is no
    /// such kind.
    #[must_use]
    pub fn build(&self, kind: &str, asked: &Asked<'_>) -> Option<Built> {
        self.kinds.get(kind).map(|entry| (entry.build)(asked))
    }
}
