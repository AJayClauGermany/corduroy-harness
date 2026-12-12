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
//! prompt_order = "steady-first" # prompt parts that vary are sent after those that do not
//! calls = "together"            # a step's read-only tool calls are made side by side
//! tool_progress = true          # a running tool's progress is shown and checkpointed
//! ask_again = 1                 # an answer calling a tool not offered is set aside, once
//!
//! [experimental.harnesses.other]    # another harness, handed tasks over the Agent Client Protocol
//! command = "corduroy"
//! args = ["--workspace", "/other/work", "acp"]
//!
//! [experimental]
//! packages = true               # add-ons the agent writes, as packages the person allows
//! scheduler = true              # a tool call, the model's or an add-on's, waits for a time
//! shaping = true                # the add-on that provides `shaping` shapes each request
//! js_add_ons = true             # add-ons in JavaScript, by `runtime = "x-js"`
//! wasm_config = true            # check and publish declared WebAssembly settings
//! hearing = "granted"           # an add-on hears only what its `log-read` grant reaches
//! guards = "declared"           # an add-on gates only the points its entry lists in `gates`
//! replace_add_ons = true        # an add-on whose code changed is replaced before the next run
//! step_limit = 200              # a run ends after this many steps in a row ask the model nothing
//! ```
//!
//! **Nothing in the table is promised.** A key may change or go, and each is listed in
//! `docs/prototypes.md` with the question it is for and what it found. With the table left
//! out, an agent is what it was before any of this existed, and every key has a value that
//! turns it off, so a line can stay in the file while it is tried both ways.
//! [`SWITCHES`] is the one list of them; `corduroy experiments` prints it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use corduroy_experimental::ask_again::ASK_AGAIN as ASK_AGAIN_LOOP;
use corduroy_experimental::kinds as experimental_kinds;
use corduroy_experimental::layers::LAYERS as LAYERS_LOOP;
use corduroy_experimental::together::TOGETHER;
use corduroy_experimental::{
    ACP_AGENT, ACP_CLIENT, ADD_ON_SHAPING, ASK_AGAIN, CALLS_TOGETHER, FALLBACK, GO_ON, LAYERS,
    PACKAGES, SCHEDULER, SHORT_TOOLS, TOOL_INPUT, TRIM_RESULTS, page_json,
};
use corduroy_harness::core::LogError;
use corduroy_harness::core::model::split_name;
use corduroy_harness::{Harness, PromptOrder, Queueing};
use corduroy_std::add_on_host::{self, Made, Setup};
use corduroy_std::{Extensions, Standard};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agent::{AgentError, AgentFile, ExtensionEntry};

/// The `[experimental]` table, as written. See the [module](self).
#[derive(schemars::JsonSchema, Debug, Clone, Default, PartialEq, Eq, Deserialize)]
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
    /// `steady-first` to send the prompt parts that vary after those that stay the same,
    /// `names` (or left out) to send them in name order.
    #[serde(default)]
    pub prompt_order: Option<String>,
    /// `together` to make the read-only tool calls of a step side by side, `in-order` (or
    /// left out) to make every call after the one before.
    #[serde(default)]
    pub calls: Option<String>,
    /// Whether what a running tool call reports of how far it has got is shown and
    /// checkpointed. Left out, it goes nowhere.
    #[serde(default)]
    pub tool_progress: Option<bool>,
    /// How many times in one step the model is asked again when its answer calls a tool
    /// it was not offered, the answer set aside. 0, or left out, keeps every answer.
    #[serde(default)]
    pub ask_again: Option<u64>,
    /// Whether an `[[add-ons]]` entry can name the add-on host for JavaScript,
    /// `runtime = "x-js"`.
    #[serde(default)]
    pub js_add_ons: Option<bool>,
    /// Check WebAssembly settings against the add-on's declaration and publish its
    /// public activation report (H3 and E13, X46).
    #[serde(default)]
    pub wasm_config: Option<bool>,
    /// `granted` to hold what each add-on hears to its `log-read` grant, `open` (or left
    /// out) for it to hear whatever it subscribes to.
    #[serde(default)]
    pub hearing: Option<String>,
    /// `declared` to let an add-on gate only the decision points its entry lists in
    /// `gates` (one loaded by an add-on, only what its loader may), `open` (or left out) for
    /// it to gate whatever it names as it starts.
    #[serde(default)]
    pub guards: Option<String>,
    /// Whether an add-on whose code changed, its entry the same, is replaced in place when
    /// the agent file is read again before a run, keeping the old code where the new does
    /// not start.
    #[serde(default)]
    pub replace_add_ons: Option<bool>,
    /// How many steps in a row may ask the model nothing before the run is ended as
    /// failed. 0, or left out, bounds them only by the run's time.
    #[serde(default)]
    pub step_limit: Option<u32>,
}

/// One `[experimental.harnesses.<name>]` entry: another harness this agent hands tasks to.
#[derive(schemars::JsonSchema, Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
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
pub const SWITCHES: [Switch; 24] = [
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
    Switch {
        key: "prompt_order",
        question: "B10",
        takes: "\"steady-first\" or \"names\" (off)",
        does: "the prompt parts that stay the same are sent first and those that vary \
               after them (a part that says so, or one seen to change in a session), so \
               that a provider's cache holds more of each request",
    },
    Switch {
        key: "calls",
        question: "G25",
        takes: "\"together\" or \"in-order\" (off)",
        does: "the tool calls of one step whose tools say they are read-only, next to one \
               another in the model's order, are made side by side; any other call is made \
               alone, and the results are recorded in the model's order. Takes the loop's \
               place, so it cannot be on with loop",
    },
    Switch {
        key: "tool_progress",
        question: "E14",
        takes: "true or false",
        does: "what a running tool call reports of how far it has got (each line a shell \
               command writes, say) is shown while it runs and checkpointed in the log as \
               tool/progress; the model is still shown only the result",
    },
    Switch {
        key: "ask_again",
        question: "G28",
        takes: "a number of times, or 0 (off)",
        does: "an answer that calls a tool the model was not offered, or with an input that \
               is not a JSON object, is set aside (model/aside, outside the conversation) and \
               the model asked again with a note, up to that many times in a step; the last \
               answer is kept whatever it holds. Takes the loop's place, so it cannot be on \
               with loop; with calls, the two are layered",
    },
    Switch {
        key: "js_add_ons",
        question: "F7",
        takes: "true or false",
        does: "an [[add-ons]] entry with runtime = \"x-js\" is a JavaScript add-on, run on \
               QuickJS by an add-on host built from the core's contract alone; it may ask for \
               fs-read and nothing else yet",
    },
    Switch {
        key: "wasm_config",
        question: "H3",
        takes: "true or false",
        does: "check declared WebAssembly settings and publish each add-on's public settings at activation",
    },
    Switch {
        key: "hearing",
        question: "D13",
        takes: "\"granted\" or \"open\" (off)",
        does: "a WebAssembly add-on hears only what its log-read grant reaches, as a read \
               would return it: a subscription the grant reaches nothing of refuses it as it \
               starts. Without a grant it hears its own topics and its own tools' tool/* \
               events",
    },
    Switch {
        key: "guards",
        question: "D13",
        takes: "\"declared\" or \"open\" (off)",
        does: "a WebAssembly add-on gates only the decision points its [[add-ons]] entry \
               lists in gates = [...]: one that answers for another point refuses it as it \
               starts, and an add-on loaded by an add-on may guard only what its loader may. \
               The default agent's approval and inspect list tool/call",
    },
    Switch {
        key: "replace_add_ons",
        question: "F8",
        takes: "true or false",
        does: "before each run of a command that stays up, an add-on whose code file changed, \
               its entry the same, is replaced in place: same name, grants and bare names, \
               its state read back from the log. Where the new code does not start, the old \
               goes on and the command says why",
    },
    Switch {
        key: "step_limit",
        question: "G33",
        takes: "steps in a row; 0 is off",
        does: "a run ends as failed once this many steps in a row have asked the model \
               nothing (an operation, the gates, the tools or a loop that never asks), with \
               a reason that names what took the last step; a model turn counts again",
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

/// The kind of the add-on host for JavaScript, which `js_add_ons` adds: what an
/// `[[add-ons]]` entry's `runtime` names. A prototype (F7 in `docs/open-questions.md`;
/// X36 in `docs/prototypes.md`).
pub const JS: &str = "x-js";

/// The add-on host for JavaScript, made as `setup` says.
#[expect(
    clippy::unnecessary_wraps,
    reason = "an add-on host is made as a `MakeHost`, which may fail"
)]
fn js_host(setup: &Setup) -> Made {
    let host = setup
        .protected
        .iter()
        .fold(corduroy_js::JsHost::new(&setup.root), |host, path| {
            host.protect(path)
        });
    Ok(Arc::new(host))
}

/// Use the same WebAssembly switches for packages and agent file entries.
/// Prototypes X37 (D13), X39 (H19) and X46 (H3, E13).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct WasmSwitches {
    hearing: bool,
    guards: bool,
    config: bool,
}

impl WasmSwitches {
    pub(crate) fn runtime(self, setup: &Setup) -> Result<corduroy_std::wasm::WasmRuntime, String> {
        let mut runtime = add_on_host::wasm_runtime(setup)?;
        if self.hearing {
            runtime = runtime.with_granted_hearing();
        }
        if self.guards {
            runtime = runtime.with_declared_guards();
        }
        if self.config {
            runtime = runtime.with_checked_config();
        }
        Ok(runtime)
    }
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
            self.packages.filter(|on| *on).map(|on| on.to_string()),
            self.scheduler.filter(|on| *on).map(|on| on.to_string()),
            self.shaping.filter(|on| *on).map(|on| on.to_string()),
            self.page_json.filter(|on| *on).map(|on| on.to_string()),
            word(&self.prompt_order, "names"),
            word(&self.calls, "in-order"),
            self.tool_progress.filter(|on| *on).map(|on| on.to_string()),
            count(self.ask_again),
            self.js_add_ons.filter(|on| *on).map(|on| on.to_string()),
            self.wasm_config.filter(|on| *on).map(|on| on.to_string()),
            word(&self.hearing, "open"),
            word(&self.guards, "open"),
            self.replace_add_ons
                .filter(|on| *on)
                .map(|on| on.to_string()),
            count(self.step_limit.map(u64::from)),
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

    pub(crate) fn wasm(&self) -> WasmSwitches {
        WasmSwitches {
            hearing: self.hearing.as_deref() == Some("granted"),
            guards: self.guards.as_deref() == Some("declared"),
            config: self.wasm_config == Some(true),
        }
    }

    /// Whether an add-on whose code changed is replaced in place when the agent file is
    /// read again (F8).
    pub(crate) fn replaces_add_ons(&self) -> bool {
        self.replace_add_ons == Some(true)
    }

    /// Whether the read-only calls of a step are made side by side.
    fn together(&self) -> bool {
        self.calls.as_deref() == Some("together")
    }

    /// Whether an answer is looked at, and asked for again, before it is recorded.
    fn asks_again(&self) -> bool {
        self.ask_again.is_some_and(|times| times > 0)
    }

    /// The loop the switches that are loops of their own make: one of them, or, where more
    /// than one is on, a loop made of them as layers (X35), each taking its own part of
    /// the step.
    fn layered_loop(&self) -> Option<&'static str> {
        match (self.together(), self.asks_again()) {
            (true, true) => Some(LAYERS_LOOP),
            (true, false) => Some(TOGETHER),
            (false, true) => Some(ASK_AGAIN_LOOP),
            (false, false) => None,
        }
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
        word(
            "prompt_order",
            &self.prompt_order,
            &["steady-first", "names"],
        )?;
        word("calls", &self.calls, &["together", "in-order"])?;
        word("hearing", &self.hearing, &["granted", "open"])?;
        word("guards", &self.guards, &["declared", "open"])?;
        if self.together() && self.looping.as_deref().is_some_and(|name| !name.is_empty()) {
            return Err(AgentError::new(
                "`[experimental] calls = \"together\"` is a loop of its own, and `loop` names \
                 another: leave one of them out",
            ));
        }
        if self.asks_again() && self.looping.as_deref().is_some_and(|name| !name.is_empty()) {
            return Err(AgentError::new(
                "`[experimental] ask_again` is a loop of its own, and `loop` names another: \
                 leave one of them out",
            ));
        }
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

    /// `standard`, with the prototypes' kinds (`corduroy-experimental`'s, each beginning
    /// with `x-`), and as the table says: keeping the log as it does, or as a folder with a
    /// file for each session (`corduroy-folder`, a prototype); building the page as it
    /// does, or serving what it reads as JSON as well (`page_json`, a prototype); and with
    /// the add-on host for JavaScript as the kind [`JS`] (`js_add_ons`, a prototype), where
    /// it has add-ons at all.
    #[must_use]
    pub fn standard(&self, standard: &Standard) -> Standard {
        // The prototypes' kinds, each beginning with `x-`, are there for every agent, as
        // the kinds of the standard set are: a switch names one, and so may an entry. A kind
        // the standard handed in under the same name is kept.
        let kinds = experimental_kinds(Extensions::none()).merged(standard.kinds());
        let standard = standard.clone().with_kinds(&kinds);
        let mut standard = if self.page_json == Some(true) {
            standard.with_kinds(&page_json())
        } else {
            standard
        };
        if self.js_add_ons == Some(true) && standard.add_ons() {
            standard = standard.with_add_on_host(JS, js_host);
        }
        let wasm = self.wasm();
        if wasm != WasmSwitches::default() && standard.add_on_hosts().contains(&add_on_host::WASM) {
            standard = standard.with_add_on_host(add_on_host::WASM, move |setup: &Setup| -> Made {
                Ok(Arc::new(wasm.runtime(setup)?))
            });
        }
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
    /// tool call, the loop, the provider the loop asks where one falls back, the order of
    /// the prompt parts and the bound on steps that ask the model nothing.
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
        if let Some(looping) = self.layered_loop() {
            harness = harness.with_loop(looping);
        }
        if self.tool_progress == Some(true) {
            harness = harness.with_tool_progress(true);
        }
        if self.prompt_order.as_deref() == Some("steady-first") {
            harness = harness.with_prompt_order(PromptOrder::SteadyFirst);
        }
        if let Some(steps) = self.step_limit.filter(|steps| *steps > 0) {
            harness = harness.with_step_limit(steps);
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
        if self.together() {
            part(TOGETHER, CALLS_TOGETHER, json!({}));
        }
        if let Some(times) = self.ask_again.filter(|times| *times > 0) {
            part(ASK_AGAIN_LOOP, ASK_AGAIN, json!({"times": times}));
        }
        if self.together() && self.asks_again() {
            part(
                LAYERS_LOOP,
                LAYERS,
                json!({"layers": [TOGETHER, ASK_AGAIN_LOOP]}),
            );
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
             queue = \"steer\"\nstore = \"folder\"\n\
             packages = true\nscheduler = true\nshaping = true\npage_json = true\n\
             prompt_order = \"steady-first\"\ncalls = \"together\"\ntool_progress = true\n\
             ask_again = 1\njs_add_ons = true\nwasm_config = true\nhearing = \"granted\"\n\
             guards = \"declared\"\nreplace_add_ons = true\nstep_limit = 200\n\
             [experimental.harnesses.other]\ncommand = \"corduroy\"\nargs = [\"acp\"]\n",
        )
        .unwrap();

        let on: Vec<&str> = file
            .experimental
            .on()
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        // Every switch but `loop`: `calls = "together"` and `ask_again` are loops of their
        // own, which are layered.
        let keys: Vec<&str> = SWITCHES
            .iter()
            .map(|switch| switch.key)
            .filter(|key| *key != "loop")
            .collect();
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
                "x-together",
                "x-ask-again",
                "x-layers",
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
    fn a_switch_that_is_a_loop_is_on_alone() {
        let looping = agent("[experimental]\nloop = \"default\"\n").unwrap();
        assert_eq!(
            looping.experimental.on(),
            [("loop", "\"default\"".to_owned())]
        );
        let again = agent("[experimental]\nask_again = 2\n").unwrap();
        assert_eq!(again.experimental.on(), [("ask_again", "2".to_owned())]);
        let part = again.experimental.parts(&again).pop().unwrap();
        assert_eq!(
            (part.name.as_str(), part.kind, part.config),
            ("ask-again", "x-ask-again", json!({"times": 2}))
        );
    }

    #[test]
    fn each_key_has_a_value_that_turns_it_off() {
        let file = agent(
            "[experimental]\ntool_seconds = 0\ntool_input = false\ntrim_results = 0\n\
             tool_descriptions = \"full\"\ngo_on = 0\nfallback = \"\"\nqueue = \"off\"\n\
             store = \"file\"\nloop = \"\"\nharnesses = {}\n\
             packages = false\nscheduler = false\nshaping = false\n\
             prompt_order = \"names\"\ncalls = \"in-order\"\ntool_progress = false\n\
             ask_again = 0\njs_add_ons = false\nstep_limit = 0\n",
        )
        .unwrap();

        assert_eq!(file.experimental.on(), Vec::new());
        assert_eq!(
            file.experimental.standard(&Standard::new()).add_on_hosts(),
            ["wasm"]
        );
        assert!(file.experimental.parts(&file).is_empty());
        assert!(file.experimental.packages().is_none());
        // What waits for the run to end is decided, and no switch.
        assert_eq!(file.experimental.queueing(), Queueing::AfterRun);
    }

    #[test]
    fn a_word_a_key_does_not_take_and_a_key_there_is_not_are_named() {
        let wrong = |table: &str| agent(table).unwrap_err().to_string();

        let error = wrong("[experimental]\ncalls = \"together\"\nloop = \"mine\"\n");
        assert!(error.contains("leave one of them out"), "{error}");
        let error = wrong("[experimental]\nask_again = 1\nloop = \"mine\"\n");
        assert!(error.contains("leave one of them out"), "{error}");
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
    fn javascript_add_ons_are_loaded_where_the_switch_is_on() {
        let workspace = corduroy_test_support::scratch("cli-js-add-ons");
        std::fs::write(
            workspace.join("hello.js"),
            "var addOn = { requires: [], activate() { return { tools: [{ name: \"hi\", \
             description: \"Says hi.\", inputSchema: { type: \"object\" } }] }; }, \
             callTool(name, input) { return \"hi from \" + name; } };",
        )
        .unwrap();
        let places = crate::agent::Places::new(workspace, None);
        let entry = format!(
            "[[add-ons]]\nname = \"hello\"\npath = \"{{workspace}}/hello.js\"\n\
             runtime = \"{JS}\"\n"
        );

        // Off, the command has no add-on host of that kind.
        let off = agent(&entry).unwrap();
        let error = crate::agent::assemble(&off, &places)
            .unwrap_err()
            .to_string();
        assert!(error.contains("(it has: wasm)"), "{error}");

        // On, the entry is loaded by it, and its tool answers.
        let on = agent(&format!("{entry}[experimental]\njs_add_ons = true\n")).unwrap();
        assert_eq!(
            on.experimental.standard(&Standard::new()).add_on_hosts(),
            ["wasm", JS]
        );
        let assembled = crate::agent::assemble(&on, &places).unwrap();
        let said = assembled
            .harness
            .tools()
            .get("hello__hi")
            .unwrap()
            .call("{}")
            .unwrap();
        assert_eq!(said.to_text(), "hi from hi");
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
