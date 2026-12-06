//! The `[experimental]` table of an agent file: prototypes switched on, a key each.
//!
//! Some of the questions still open before 1.0 are easier to answer by use than by
//! thought. Where one form of an answer is built, a *switch* turns it on for one agent, so
//! that a person can try an agent with it and without it against a real model:
//!
//! ```toml
//! [experimental]
//! tool_seconds = 120            # a tool call is given up on after two minutes
//! tool_input = true             # a call whose input does not fit its schema is refused
//! trim_results = 4              # tool results older than the last steps are sent as stubs
//! tool_descriptions = "short"   # tools are described to the model in a sentence
//! go_on = 2                     # a cut-off answer is asked to go on, twice at most
//! fallback = "other/model"      # another provider's model answers when the loop's cannot
//! queue = "after"               # a message for a working session waits: "after" or "steer"
//! store = "folder"              # the log as a folder, a file for each session
//! loop = "default"              # the loop that takes each step, by name
//! page_json = true              # the page serves what it reads as JSON, for another front end
//!
//! [experimental.harnesses.other]    # another harness, handed tasks over the Agent Client Protocol
//! command = "corduroy"
//! args = ["--workspace", "/other/work", "acp"]
//!
//! [experimental.tool_names]         # an add-on's tools are `<add-on>__<tool>`, but for these
//! read = "pi-tools"
//! bash = "lean-shell"
//!
//! [experimental]
//! packages = true               # add-ons the agent writes, as packages the person allows
//! scheduler = true              # a tool call, the model's or an add-on's, waits for a time
//! shaping = true                # the add-on that provides `shaping` shapes each request
//! ```
//!
//! **Nothing in the table is promised.** A key may change or go, and each is listed in
//! `docs/prototypes.md` with the question it is for and what it found. With the table left
//! out, an agent is what it was before any of this existed, and every key has a value that
//! turns it off, so a line can stay in the file while it is tried both ways.
//! [`SWITCHES`] is the one list of them; `corduroy experiments` prints it.

use std::collections::BTreeMap;
use std::time::Duration;

use corduroy_harness::core::LogError;
use corduroy_harness::core::model::split_name;
use corduroy_harness::{Harness, Queueing};
use corduroy_std::Standard;
use corduroy_std::experimental::{
    ACP_AGENT, ACP_CLIENT, ADD_ON_SHAPING, FALLBACK, GO_ON, PACKAGES, SCHEDULER, SHORT_TOOLS,
    TOOL_INPUT, TRIM_RESULTS, page_json,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agent::{AddOnEntry, AgentError, AgentFile, ExtensionEntry};

/// The `[experimental]` table, as written. See the [module](self).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Experimental {
    /// Seconds a tool call is waited for. 0, or left out, is until its tool returns.
    #[serde(default)]
    pub tool_seconds: Option<u64>,
    /// Whether a tool call whose input does not fit its tool's schema is refused before
    /// the gates are asked.
    #[serde(default)]
    pub tool_input: Option<bool>,
    /// How many steps' tool results are sent whole at the least; older ones are sent as
    /// stubs. 0, or left out, sends every result whole.
    #[serde(default)]
    pub trim_results: Option<u64>,
    /// `short` to describe each tool to the model in a sentence, `full` (or left out) to
    /// send each description as its tool gave it.
    #[serde(default)]
    pub tool_descriptions: Option<String>,
    /// How many times in a row a model is asked to go on after an answer that was cut
    /// off. 0, or left out, ends the run there.
    #[serde(default)]
    pub go_on: Option<u64>,
    /// The model that answers when the loop's provider cannot, as `<provider>/<model>`.
    #[serde(default)]
    pub fallback: Option<String>,
    /// What becomes of a message for a session that is working: `after` (it begins the
    /// next run), `steer` (it is said before the model's next request) or `off` (it is
    /// refused, as when the key is left out).
    #[serde(default)]
    pub queue: Option<String>,
    /// How the log is kept: `folder` (a file for each session) or `file` (one file, as
    /// when the key is left out).
    #[serde(default)]
    pub store: Option<String>,
    /// The loop that takes each step, by the name it is registered under.
    #[serde(default, rename = "loop")]
    pub looping: Option<String>,
    /// Other harnesses connected to this agent over the Agent Client Protocol, by the name
    /// each one's tool is prefixed with. None, or left out, connects none.
    #[serde(default)]
    pub harnesses: BTreeMap<String, HarnessEntry>,
    /// Whether an add-on's tools are named `<add-on>__<tool>`, and which of them hold a
    /// bare name all the same. Left out, every tool is bare, as its add-on names it.
    #[serde(default)]
    pub tool_names: Option<ToolNames>,
    /// Whether the agent can write add-ons of its own as packages in `.corduroy/packages`,
    /// which the person allows and which are loaded again at every start.
    #[serde(default)]
    pub packages: Option<bool>,
    /// Whether a tool call, the model's or an add-on's, can wait for a time.
    #[serde(default)]
    pub scheduler: Option<bool>,
    /// Whether the add-on that provides the service `shaping` shapes each request.
    #[serde(default)]
    pub shaping: Option<bool>,
    /// Whether the page serves what it reads as JSON as well, for a front end that is not
    /// the page. Left out, it does not.
    #[serde(default)]
    pub page_json: Option<bool>,
}

/// What `tool_names` takes: a table of the bare names there are, each with the add-on
/// whose tool holds it, or `true` for none and `false` for off.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum ToolNames {
    /// `true`: every add-on's tool goes by its full name. `false`: off.
    Named(bool),
    /// A bare name to the add-on whose tool of that name holds it.
    Bare(BTreeMap<String, String>),
}

/// One `[experimental.harnesses.<name>]` entry: another harness this agent hands tasks to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessEntry {
    /// The program that speaks the protocol as the agent, such as `corduroy`.
    pub command: String,
    /// Its arguments, such as `["--workspace", "/other", "acp"]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Variables set for it, on top of the plain ones a kernel gives every process.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// The kernel that starts it: `shell` unless this names another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kernel: Option<String>,
    /// The directory its sessions are started for: `{workspace}` unless this says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// What its requests for permission are answered with where no gate says: `gated`
    /// (refused, the default) or `allowed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<String>,
    /// Seconds it has to start, and to start a session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u64>,
    /// What it is for, as the model is told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
}

/// One switch of the `[experimental]` table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Switch {
    /// Its key in the table.
    pub key: &'static str,
    /// The open question it is one answer to, as `docs/open-questions.md` numbers it.
    pub question: &'static str,
    /// What the key takes, and the value that turns it off.
    pub takes: &'static str,
    /// What an agent does with it on.
    pub does: &'static str,
}

/// Every switch, in the order `corduroy experiments` lists them.
pub const SWITCHES: [Switch; 15] = [
    Switch {
        key: "tool_seconds",
        question: "G15",
        takes: "seconds; 0 is off",
        does: "the harness stops waiting for a tool call after this long: the tool is told \
               to stop, and the model that the call timed out",
    },
    Switch {
        key: "tool_input",
        question: "B25",
        takes: "true or false",
        does: "a tool call whose input does not fit the tool's schema is refused before \
               the gates are asked, and the model is told which parameter is wrong",
    },
    Switch {
        key: "trim_results",
        question: "G19",
        takes: "steps kept whole; 0 is off",
        does: "tool results older than the last steps are sent to the model as a first \
               line and a note; the log keeps them whole",
    },
    Switch {
        key: "tool_descriptions",
        question: "G19",
        takes: "\"short\" or \"full\"",
        does: "each tool is described to the model by the first sentence of its description",
    },
    Switch {
        key: "go_on",
        question: "G10",
        takes: "times in a row; 0 is off",
        does: "a model whose answer was cut off is asked to go on from where it stopped",
    },
    Switch {
        key: "fallback",
        question: "G21",
        takes: "\"<provider>/<model>\"",
        does: "when the loop's provider cannot answer, that provider's model is asked, and \
               the record names the model that answered",
    },
    Switch {
        key: "queue",
        question: "the queue",
        takes: "\"steer\", or \"after\" or \"off\"",
        does: "a message for a session that is working is said before the model's next \
               request, in the run under way (steer); without it, or with after or off, it \
               waits in the log and begins the next run, as decided",
    },
    Switch {
        key: "store",
        question: "C21",
        takes: "\"folder\" or \"file\"",
        does: "the log is kept as a folder with a file for each session; each store keeps \
               a log of its own, so changing this begins an empty one",
    },
    Switch {
        key: "loop",
        question: "H3",
        takes: "the name of a loop",
        does: "each step is taken by the loop registered under that name, which an \
               extension brings; \"default\" is the standard loop",
    },
    Switch {
        key: "harnesses",
        question: "the connected harness",
        takes: "a table for each, [experimental.harnesses.NAME]: command, args, env, \
                kernel, cwd, permissions, timeout_seconds, purpose; none is off",
        does: "another harness that speaks the Agent Client Protocol (corduroy itself, as \
               `corduroy acp`) is started through a kernel when the model first hands it \
               a task with the tool NAME__prompt; the run waits for its answer, its \
               progress is in the log, and a stop reaches it",
    },
    Switch {
        key: "tool_names",
        question: "B26",
        takes: "a table, [experimental.tool_names]: a bare tool name = the add-on that \
                holds it; true for no bare names; false is off",
        does: "each add-on's tools are named ADD-ON__TOOL, as an MCP server's are, and a \
               tool goes by a bare name only where the table gives it one, so no name is \
               taken by the order add-ons load in",
    },
    Switch {
        key: "packages",
        question: "I6",
        takes: "true or false",
        does: "the agent writes add-ons of its own as packages in .corduroy/packages (a \
               manifest and a script) and loads them with packages__load; what a package \
               asks for is put to the person, their yes is kept in their own directory, and \
               an allowed package is loaded again at every start",
    },
    Switch {
        key: "scheduler",
        question: "I6",
        takes: "true or false",
        does: "the model can wait for a time with scheduler__wait, and an add-on's tool \
               call can through the service scheduler; the run waits in the log, the \
               command stays with it, and a later process arms what an earlier one left",
    },
    Switch {
        key: "shaping",
        question: "G19",
        takes: "true or false",
        does: "before each request, the add-on that provides the service shaping (a \
               package the agent wrote, say) is handed the system prompt, the messages and \
               the tools, and may change the first two and leave tools out; the log keeps \
               what happened whole",
    },
    Switch {
        key: "page_json",
        question: "P14",
        takes: "true or false",
        does: "the page serves what it reads as JSON as well (agent.json, events.json, \
               asks.json, live.json, index.json), for a front end that is not the page: a \
               desktop shell, a script, a client on another device",
    },
];

/// The name of the front end `corduroy acp` loads, where the agent file has none of its
/// kind.
pub const ACP_FRONT: &str = "acp";

/// The name of the extension of `file` that speaks the Agent Client Protocol as the agent.
pub(crate) fn acp_front_of(file: &AgentFile) -> String {
    file.extensions
        .iter()
        .find(|(_, entry)| entry.kind == ACP_AGENT)
        .map_or_else(|| ACP_FRONT.to_owned(), |(name, _)| name.clone())
}

/// Give `file` the front end that speaks the Agent Client Protocol as the agent, unless
/// it names one itself: an `[extensions.<name>]` entry of the kind `x-acp-agent`. A
/// prototype, which `corduroy acp` turns on (H16 in `docs/open-questions.md`).
///
/// # Errors
///
/// If the file has an extension named [`ACP_FRONT`] that is something else.
pub(crate) fn acp_front(file: &mut AgentFile) -> Result<(), AgentError> {
    if file
        .extensions
        .values()
        .any(|entry| entry.kind == ACP_AGENT)
    {
        return Ok(());
    }
    if file.extensions.contains_key(ACP_FRONT) {
        return Err(AgentError::new(format!(
            "`corduroy acp` loads an extension named `{ACP_FRONT}`, and the agent file has \
             one of that name already: name it otherwise, or give it `kind = \"{ACP_AGENT}\"`"
        )));
    }
    let entry = ExtensionEntry {
        kind: ACP_AGENT.to_owned(),
        config: BTreeMap::new(),
    };
    file.extensions.insert(ACP_FRONT.to_owned(), entry);
    Ok(())
}

/// An extension a switch turns on: the name its plugin goes by, its kind, and its
/// configuration.
pub(crate) struct Part {
    pub(crate) name: String,
    pub(crate) kind: &'static str,
    pub(crate) config: Value,
}

impl Experimental {
    /// The switches that are on, each with its value as written, in [`SWITCHES`]' order.
    #[must_use]
    pub fn on(&self) -> Vec<(&'static str, String)> {
        let count = |count: Option<u64>| count.filter(|count| *count > 0).map(|n| n.to_string());
        let word = |word: &Option<String>, off: &str| {
            word.as_ref()
                .filter(|word| *word != off)
                .map(|word| format!("{word:?}"))
        };
        let values = [
            count(self.tool_seconds),
            self.tool_input.filter(|on| *on).map(|on| on.to_string()),
            count(self.trim_results),
            word(&self.tool_descriptions, "full"),
            count(self.go_on),
            word(&self.fallback, ""),
            // `after` is what an agent does without the switch, as decided.
            self.queue
                .as_ref()
                .filter(|word| *word == "steer")
                .map(|word| format!("{word:?}")),
            word(&self.store, "file"),
            word(&self.looping, ""),
            (!self.harnesses.is_empty()).then(|| {
                let names: Vec<&str> = self.harnesses.keys().map(String::as_str).collect();
                format!("[{}]", names.join(", "))
            }),
            self.bare_names().map(|bare| {
                let given: Vec<String> = bare
                    .iter()
                    .map(|(tool, add_on)| format!("{tool} = {add_on}"))
                    .collect();
                format!("{{{}}}", given.join(", "))
            }),
            self.packages.filter(|on| *on).map(|on| on.to_string()),
            self.scheduler.filter(|on| *on).map(|on| on.to_string()),
            self.shaping.filter(|on| *on).map(|on| on.to_string()),
            self.page_json.filter(|on| *on).map(|on| on.to_string()),
        ];
        SWITCHES
            .iter()
            .zip(values)
            .filter_map(|(switch, value)| Some((switch.key, value?)))
            .collect()
    }

    /// What the table says of `key`, as the switches that are on say it.
    fn said(&self, key: &str) -> Option<String> {
        self.on()
            .into_iter()
            .find_map(|(on, value)| (on == key).then_some(value))
    }

    /// Whether the log is kept as a folder.
    fn folder(&self) -> bool {
        self.store.as_deref() == Some("folder")
    }

    /// What becomes of a message for a session that is working: it waits for the run to end,
    /// as decided (G24), unless the switch steers it in before the model's next request.
    fn queueing(&self) -> Queueing {
        match self.queue.as_deref() {
            Some("steer") => Queueing::NextRequest,
            _ => Queueing::AfterRun,
        }
    }

    /// The bare tool names there are, each with the add-on that holds it, where add-ons'
    /// tools are named by add-on; `None` where they are not.
    pub(crate) fn bare_names(&self) -> Option<BTreeMap<&str, &str>> {
        match self.tool_names.as_ref()? {
            ToolNames::Named(false) => None,
            ToolNames::Named(true) => Some(BTreeMap::new()),
            ToolNames::Bare(bare) => Some(
                bare.iter()
                    .map(|(tool, add_on)| (tool.as_str(), add_on.as_str()))
                    .collect(),
            ),
        }
    }

    /// The tools of the add-on `name` that hold a bare name, where add-ons' tools are
    /// named by add-on; `None` where they are not.
    pub(crate) fn bare_of(&self, name: &str) -> Option<Vec<String>> {
        let bare = self.bare_names()?;
        Some(
            bare.into_iter()
                .filter(|(_, add_on)| *add_on == name)
                .map(|(tool, _)| tool.to_owned())
                .collect(),
        )
    }

    /// What is wrong with `tool_names` as written in `file`, if anything is: a bare name
    /// a model could not be sent, one given to an add-on the file does not load, or an
    /// add-on that still says which tools it replaces.
    fn check_names(&self, file: &AgentFile) -> Result<(), AgentError> {
        let Some(bare) = self.bare_names() else {
            return Ok(());
        };
        for (tool, add_on) in bare {
            let plain = tool
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            if tool.is_empty() || !plain || tool.contains("__") {
                return Err(AgentError::new(format!(
                    "`[experimental.tool_names] {tool}`: a bare name holds letters, digits, \
                     `-` and single `_` only"
                )));
            }
            let loaded = |entry: &AddOnEntry| entry.enabled && entry.name == add_on;
            if !file.add_ons.iter().any(loaded) {
                return Err(AgentError::new(format!(
                    "`[experimental.tool_names] {tool} = \"{add_on}\"` names the add-on \
                     `{add_on}`, and this agent loads no add-on of that name"
                )));
            }
        }
        let replacing = |entry: &&AddOnEntry| entry.enabled && !entry.replaces.is_empty();
        file.add_ons.iter().find(replacing).map_or(Ok(()), |entry| {
            Err(AgentError::new(format!(
                "add-on `{}` says `replaces`, and with `[experimental.tool_names]` no tool \
                 takes another's name: give it the bare name in that table instead \
                 (`{} = \"{}\"`)",
                entry.name,
                entry.replaces.first().map_or("", String::as_str),
                entry.name
            )))
        })
    }

    /// The provider and the model `fallback` names, if it names one.
    fn fallback_to(&self) -> Option<(&str, &str)> {
        split_name(self.fallback.as_deref().filter(|name| !name.is_empty())?)
    }

    /// The name of the provider that asks the loop's and then the fallback's.
    fn fallback_name(file: &AgentFile) -> String {
        format!("{}+fallback", file.provider)
    }

    /// What is wrong with the table as written in `file`, if anything is: a word a key
    /// does not take, or a fallback that names no provider of the file.
    ///
    /// # Errors
    ///
    /// Names the key and what it takes.
    pub(crate) fn check(&self, file: &AgentFile) -> Result<(), AgentError> {
        let word = |key: &str, said: &Option<String>, takes: &[&str]| match said.as_deref() {
            Some(said) if !takes.contains(&said) => Err(AgentError::new(format!(
                "`[experimental] {key} = \"{said}\"`: `{key}` is one of \"{}\"",
                takes.join("\", \"")
            ))),
            _ => Ok(()),
        };
        word(
            "tool_descriptions",
            &self.tool_descriptions,
            &["short", "full"],
        )?;
        word("queue", &self.queue, &["after", "steer", "off"])?;
        word("store", &self.store, &["folder", "file"])?;
        self.check_names(file)?;
        let Some(fallback) = self.fallback.as_deref().filter(|name| !name.is_empty()) else {
            return Ok(());
        };
        match split_name(fallback) {
            Some((provider, _)) if file.providers.contains_key(provider) => Ok(()),
            Some((provider, _)) => Err(AgentError::new(format!(
                "`[experimental] fallback = \"{fallback}\"` names the provider `{provider}`, \
                 and there is no [providers.{provider}]"
            ))),
            None => Err(AgentError::new(format!(
                "`[experimental] fallback = \"{fallback}\"`: a model is named \
                 `<provider>/<model>`"
            ))),
        }
    }

    /// The name of the log in the agent's own directory, where the file names none.
    pub(crate) fn log_name(&self) -> &'static str {
        if self.folder() { "log" } else { "log.jsonl" }
    }

    /// `standard`, as the table says: keeping the log as it does, or as a folder with a
    /// file for each session (`corduroy-folder`, a prototype); and building the page as it
    /// does, or serving what it reads as JSON as well (`page_json`, a prototype).
    #[must_use]
    pub fn standard(&self, standard: &Standard) -> Standard {
        let standard = if self.page_json == Some(true) {
            standard.clone().with_kinds(&page_json())
        } else {
            standard.clone()
        };
        if !self.folder() {
            return standard;
        }
        standard
            .with_log(|path| corduroy_folder::open(path).map_err(|error| error.to_string()))
            .with_removal(|path, session| {
                let removed = corduroy_folder::remove(path, |events| {
                    corduroy_harness::removal(events, session)
                        .map(|removal| (removal.sessions, removal.markers))
                        .map_err(|error| LogError::new(error.to_string()))
                });
                removed
                    .map(|sessions| sessions.into_iter().collect())
                    .map_err(|error| error.to_string())
            })
    }

    /// `harness` with what the table sets on it before anything is loaded: the bound on a
    /// tool call, the loop, and the provider the loop asks where one falls back.
    pub(crate) fn settings(&self, mut harness: Harness, file: &AgentFile) -> Harness {
        if let Some(seconds) = self.tool_seconds.filter(|seconds| *seconds > 0) {
            harness = harness.with_tool_limit(Duration::from_secs(seconds));
        }
        if let Some(looping) = self.looping.as_deref().filter(|name| !name.is_empty()) {
            harness = harness.with_loop(looping);
        }
        if self.fallback_to().is_some() {
            harness = harness.with_provider(Self::fallback_name(file));
        }
        harness
    }

    /// The extensions the table turns on, in the order they are loaded.
    pub(crate) fn parts(&self, file: &AgentFile) -> Vec<Part> {
        let mut parts = Vec::new();
        let mut part = |name: &str, kind, config| {
            parts.push(Part {
                name: name.to_owned(),
                kind,
                config,
            });
        };
        if self.tool_input == Some(true) {
            part("tool-input", TOOL_INPUT, json!({}));
        }
        if let Some(keep) = self.trim_results.filter(|keep| *keep > 0) {
            part("trim-results", TRIM_RESULTS, json!({"keep": keep}));
        }
        if self.tool_descriptions.as_deref() == Some("short") {
            part("short-tools", SHORT_TOOLS, json!({}));
        }
        if let Some(times) = self.go_on.filter(|times| *times > 0) {
            part("go-on", GO_ON, json!({"times": times}));
        }
        if let Some((second, model)) = self.fallback_to() {
            let config = json!({"first": file.provider, "second": second, "model": model});
            part(&Self::fallback_name(file), FALLBACK, config);
        }
        if self.scheduler == Some(true) {
            part("scheduler", SCHEDULER, json!({}));
        }
        if self.shaping == Some(true) {
            part("add-on-shaping", ADD_ON_SHAPING, json!({}));
        }
        for (name, harness) in &self.harnesses {
            // An entry is strings, lists and tables of them, which always have a JSON form.
            let config = serde_json::to_value(harness).unwrap_or(Value::Null);
            part(name, ACP_CLIENT, config);
        }
        parts
    }

    /// The extension that looks after the packages the agent writes, where the table turns
    /// it on. It is loaded after the agent file's add-ons, so that a package never takes a
    /// name one of them holds, and needs the runtime they were loaded by.
    pub(crate) fn packages(&self) -> Option<Part> {
        self.packages.filter(|on| *on).map(|_| Part {
            name: "packages".to_owned(),
            kind: PACKAGES,
            config: json!({}),
        })
    }

    /// Set on `harness` what the table says once everything is loaded, and say what is
    /// wrong with it then: a loop nothing registered.
    ///
    /// # Errors
    ///
    /// Names the loop, and the loops there are.
    pub(crate) fn settle(&self, harness: &Harness) -> Result<(), AgentError> {
        harness.queues_messages(self.queueing());
        match self.looping.as_deref().filter(|name| !name.is_empty()) {
            Some(looping) if harness.loops().get(looping).is_none() => {
                Err(AgentError::new(format!(
                    "`[experimental] loop = \"{looping}\"` names no loop: this agent has {}",
                    harness.loops().names().join(", ")
                )))
            }
            _ => Ok(()),
        }
    }

    /// What `corduroy experiments` prints: every switch, whether this agent has it on,
    /// the question it is one answer to and what it does.
    #[must_use]
    pub fn listed(&self) -> Vec<String> {
        let mut lines = vec![
            "The [experimental] table of the agent file: prototypes of answers that are \
             still open, a key each."
                .to_owned(),
            "Nothing here is promised. docs/prototypes.md says what each is for and what \
             it found."
                .to_owned(),
            String::new(),
        ];
        for switch in SWITCHES {
            let state = self.said(switch.key).map_or_else(
                || format!("off  {}", switch.key),
                |value| format!("on   {} = {value}", switch.key),
            );
            lines.push(format!("{state}  ({}; {})", switch.question, switch.takes));
            lines.push(format!("       {}", switch.does));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(table: &str) -> Result<AgentFile, AgentError> {
        AgentFile::parse(&format!(
            "provider = \"main\"\nmodel = \"m\"\n[providers.main]\nkind = \"ollama\"\n\
             [providers.other]\nkind = \"ollama\"\n{table}"
        ))
    }

    #[test]
    fn an_agent_without_the_table_has_nothing_on() {
        let file = agent("").unwrap();

        assert_eq!(file.experimental, Experimental::default());
        assert_eq!(file.experimental.on(), Vec::new());
        assert!(file.experimental.parts(&file).is_empty());
        assert_eq!(file.experimental.log_name(), "log.jsonl");
    }

    #[test]
    fn every_key_is_a_switch_and_every_switch_a_key() {
        // Every switch turned on, by the key the table lists it under.
        let file = agent(
            "[experimental]\ntool_seconds = 120\ntool_input = true\ntrim_results = 4\n\
             tool_descriptions = \"short\"\ngo_on = 2\nfallback = \"other/small\"\n\
             queue = \"steer\"\nstore = \"folder\"\nloop = \"default\"\ntool_names = true\n\
             packages = true\nscheduler = true\nshaping = true\npage_json = true\n\
             [experimental.harnesses.other]\ncommand = \"corduroy\"\nargs = [\"acp\"]\n",
        )
        .unwrap();

        let on: Vec<&str> = file
            .experimental
            .on()
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        let keys: Vec<&str> = SWITCHES.iter().map(|switch| switch.key).collect();
        assert_eq!(on, keys);
        let kinds: Vec<&str> = file
            .experimental
            .parts(&file)
            .iter()
            .map(|part| part.kind)
            .collect();
        assert_eq!(
            kinds,
            [
                "x-tool-input",
                "x-trim-results",
                "x-short-tools",
                "x-go-on",
                "x-fallback",
                "x-scheduler",
                "x-add-on-shaping",
                "x-acp-client"
            ]
        );
        let harness = file.experimental.parts(&file).pop().unwrap();
        assert_eq!(harness.name, "other");
        assert_eq!(
            harness.config,
            json!({"command": "corduroy", "args": ["acp"]})
        );
        assert_eq!(file.experimental.log_name(), "log");
        assert_eq!(file.experimental.queueing(), Queueing::NextRequest);
        // The packages come after the agent file's add-ons, and so apart from the rest.
        assert_eq!(file.experimental.packages().unwrap().kind, "x-packages");
    }

    #[test]
    fn each_key_has_a_value_that_turns_it_off() {
        let file = agent(
            "[experimental]\ntool_seconds = 0\ntool_input = false\ntrim_results = 0\n\
             tool_descriptions = \"full\"\ngo_on = 0\nfallback = \"\"\nqueue = \"off\"\n\
             store = \"file\"\nloop = \"\"\nharnesses = {}\ntool_names = false\n\
             packages = false\nscheduler = false\nshaping = false\n",
        )
        .unwrap();

        assert_eq!(file.experimental.on(), Vec::new());
        assert!(file.experimental.parts(&file).is_empty());
        assert!(file.experimental.packages().is_none());
        // What waits for the run to end is decided, and no switch.
        assert_eq!(file.experimental.queueing(), Queueing::AfterRun);
    }

    #[test]
    fn a_word_a_key_does_not_take_and_a_key_there_is_not_are_named() {
        let wrong = |table: &str| agent(table).unwrap_err().to_string();

        let error = wrong("[experimental]\nqueue = \"later\"\n");
        assert!(
            error.contains("`queue` is one of \"after\", \"steer\", \"off\""),
            "{error}"
        );
        let error = wrong("[experimental]\nfallback = \"nobody/m\"\n");
        assert!(error.contains("there is no [providers.nobody]"), "{error}");
        let error = wrong("[experimental]\nfallback = \"small\"\n");
        assert!(error.contains("`<provider>/<model>`"), "{error}");
        let error = wrong("[experimental.harnesses.other]\nprogram = \"corduroy\"\n");
        assert!(error.contains("unknown field `program`"), "{error}");
        let error = wrong("[experimental]\ntool_second = 5\n");
        assert!(error.contains("unknown field `tool_second`"), "{error}");
    }

    #[test]
    fn tool_names_gives_each_bare_name_to_an_add_on_the_file_loads() {
        let add_ons = "[[add-ons]]\nname = \"pi-tools\"\npath = \"pi_tools.wasm\"\n\
                       [[add-ons]]\nname = \"lean-shell\"\npath = \"lean_shell.wasm\"\n";
        let names = "[experimental.tool_names]\nread = \"pi-tools\"\nedit = \"pi-tools\"\n\
                     bash = \"lean-shell\"\n";
        let file = agent(&format!("{names}{add_ons}")).unwrap();

        let table = &file.experimental;
        assert_eq!(table.bare_of("pi-tools").unwrap(), ["edit", "read"]);
        assert_eq!(table.bare_of("lean-shell").unwrap(), ["bash"]);
        // An add-on the table does not name is named by add-on all the same.
        assert_eq!(table.bare_of("search").unwrap(), Vec::<String>::new());
        assert_eq!(
            table.said("tool_names").unwrap(),
            "{bash = lean-shell, edit = pi-tools, read = pi-tools}"
        );
        // With no table every tool is bare, and no add-on is told anything.
        assert_eq!(
            agent(add_ons).unwrap().experimental.bare_of("pi-tools"),
            None
        );
    }

    #[test]
    fn a_bare_name_nothing_can_hold_is_found_when_the_file_is_read() {
        let add_ons = "[[add-ons]]\nname = \"pi-tools\"\npath = \"pi_tools.wasm\"\n";
        let wrong = |table: &str| agent(&format!("{table}{add_ons}")).unwrap_err().to_string();

        let error = wrong("[experimental.tool_names]\nread = \"files\"\n");
        assert!(error.contains("loads no add-on of that name"), "{error}");
        let error = wrong("[experimental.tool_names]\n\"pi-tools__read\" = \"pi-tools\"\n");
        assert!(error.contains("a bare name holds"), "{error}");
        // A name written twice is one the file itself refuses, before anything is loaded.
        let error = wrong("[experimental.tool_names]\nread = \"pi-tools\"\nread = \"pi-tools\"\n");
        assert!(error.contains("duplicate key"), "{error}");
        let error = wrong(
            "[experimental]\ntool_names = true\n[[add-ons]]\nname = \"lean-shell\"\n\
             path = \"lean_shell.wasm\"\nreplaces = [\"bash\"]\n",
        );
        assert!(error.contains("bash = \"lean-shell\""), "{error}");
    }

    #[test]
    fn the_list_says_which_switches_this_agent_has_on() {
        let file = agent("[experimental]\ntool_seconds = 90\n").unwrap();

        let listed = file.experimental.listed().join("\n");
        assert!(
            listed.contains("on   tool_seconds = 90  (G15; seconds; 0 is off)"),
            "{listed}"
        );
        assert!(
            listed.contains("off  tool_input  (B25; true or false)"),
            "{listed}"
        );
        for switch in SWITCHES {
            assert!(listed.contains(switch.key) && listed.contains(switch.does));
        }
    }
}
