//! Prototypes a person can switch on: one form each of an answer that is still open.
//!
//! **Nothing here is promised.** Each part is one way of answering a question in
//! `docs/open-questions.md`, built so that it can be tried against a real model, and
//! `docs/prototypes.md` says what each is for and what it found. The `corduroy` command
//! turns them on from the `[experimental]` table of an agent file, a key to a part; with
//! the table left out, an agent is what it was before any of these existed.
//!
//! | Part | Question | What it is |
//! | --- | --- | --- |
//! | [`input`] | B25 | a step of the loop that refuses a tool call whose input does not fit the tool's schema, before the gates are asked |
//! | [`shapers`] | G19 | two steps that change what the model is sent: old tool results sent as stubs, and tools described in a sentence |
//! | [`go_on`] | G10 | a step that asks the model to go on after an answer that was cut off |
//! | [`fallback`] | G21 | a provider made of two: the second answers when the first cannot |
//! | [`corduroy_acp::agent()`] | H16 | the agent as something a program drives over the Agent Client Protocol, on standard input and output |
//! | [`corduroy_acp::connected()`] | the connected harness | another harness connected as a plugin, over the same protocol: a tool that hands it a task and waits for its answer |
//! | [`scheduler`] | I6, E6, G29 | a tool call, the model's or an add-on's, that waits for a time, and is armed again by a later process |
//! | [`shaping`] | G19 | an add-on shapes what the model is sent, through the service `shaping` |
//! | [`packages`] | I6, E16 | add-ons the agent writes as packages, which the person allows and which come back at every start |
//! | [`together`] | G25 | a loop that makes the read-only calls of a step side by side, and records their results in the model's order |
//! | [`ask_again`] | G28 | a loop that looks at the model's answer before it is recorded, and asks again where it calls a tool it was not offered |
//! | [`layers`] | G5 | a loop made of other loops, each taking the part of the standard step it changes |
//! | [`page_json`] | P14 | the `page` kind, built with what the page reads served as JSON as well, for another front end |
//!
//! Each is an extension like any other (a plugin compiled in, registered through its
//! `Context`), and each but the last is an extension kind under a name that begins with `x-`
//! ([`kinds`]), so that nobody takes it for part of what is promised. They are a crate of
//! their own, apart from the standard set (`corduroy-std`), which holds only what ships
//! promised: the command adds these kinds to its [`Standard`](corduroy_std::Standard) as it
//! reads an agent file's `[experimental]` table.
//! The last is no extension of its own: it changes how the page is built, so a switch puts
//! it in place of the [`PAGE`](corduroy_std::extension::PAGE) kind, and the page's entry in an
//! agent file stays as it is.

#![expect(
    clippy::multiple_crate_versions,
    reason = "the wasmtime and oi-kit dependency trees each pull several versions of shared crates"
)]

pub mod ask_again;
pub mod fallback;
pub mod go_on;
pub mod input;
pub mod layers;
pub mod packages;
pub mod scheduler;
pub mod shapers;
pub mod shaping;
pub mod together;

use std::path::PathBuf;
use std::time::Duration;

use corduroy_acp::{Connect, Permissions};
use corduroy_harness::core::Spawn;
use serde_json::Value;

use corduroy_std::Places;
use corduroy_std::{Asked, Built, Extensions};

/// The extension kind of [`input::tool_input`].
pub const TOOL_INPUT: &str = "x-tool-input";

/// The extension kind of [`shapers::trim_results`].
pub const TRIM_RESULTS: &str = "x-trim-results";

/// The extension kind of [`shapers::short_descriptions`].
pub const SHORT_TOOLS: &str = "x-short-tools";

/// The extension kind of [`go_on::go_on`].
pub const GO_ON: &str = "x-go-on";

/// The extension kind of [`fallback::fallback`].
pub const FALLBACK: &str = "x-fallback";

/// The extension kind of [`corduroy_acp::agent()`]: the front end that speaks the Agent
/// Client Protocol as the agent. `corduroy acp` loads it.
pub const ACP_AGENT: &str = "x-acp-agent";

/// The extension kind of [`corduroy_acp::connected()`]: another harness connected as a
/// plugin, which this agent hands tasks to.
pub const ACP_CLIENT: &str = "x-acp-client";

/// The extension kind of [`packages::packages`]: add-ons the agent writes as packages.
pub const PACKAGES: &str = "x-packages";

/// The extension kind of [`shaping::add_on_shaping`]: an add-on shapes what the model is
/// sent.
pub const ADD_ON_SHAPING: &str = "x-add-on-shaping";

/// The extension kind of [`scheduler::scheduler`]: a tool call that waits for a time.
pub const SCHEDULER: &str = "x-scheduler";

/// The extension kind of [`together::together`]: a loop that makes the read-only calls of a
/// step side by side.
pub const CALLS_TOGETHER: &str = "x-together";

/// The extension kind of [`ask_again::ask_again`]: a loop that asks the model again where
/// its answer calls a tool it was not offered.
pub const ASK_AGAIN: &str = "x-ask-again";

/// The extension kind of [`layers::layers`]: a loop made of other loops.
pub const LAYERS: &str = "x-layers";

/// The page, with what it reads served as JSON as well.
///
/// It is the [`PAGE`](corduroy_std::extension::PAGE) kind as the standard set has it, but for
/// that. **A prototype** (P14 in `docs/open-questions.md`; X25 in `docs/prototypes.md`):
/// the switch `page_json` puts it in place of the standard kind.
#[must_use]
pub fn page_json() -> Extensions {
    Extensions::none().typed(
        corduroy_std::extension::PAGE,
        |asked, entry: corduroy_std::extension::PageSettings| {
            let config = entry.config().json(true);
            Ok(Box::new(corduroy_page::page(asked.name, config)))
        },
    )
}

/// A whole number under `key` of `asked`, or `default` where the entry has no such key.
fn count(asked: &Asked<'_>, key: &str, default: usize) -> Result<usize, String> {
    let Some(value) = asked.config.get(key) else {
        return Ok(default);
    };
    value
        .as_u64()
        .and_then(|count| usize::try_from(count).ok())
        .filter(|count| *count > 0)
        .ok_or_else(|| format!("`{key}` is a whole number, 1 or more"))
}

/// The text under `key` of `asked`, which the kind cannot do without.
fn needed<'a>(asked: &'a Asked<'_>, key: &str) -> Result<&'a str, String> {
    asked
        .config
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("`{key}` is required"))
}

/// The harness an entry of the kind [`ACP_CLIENT`] connects: the `command` a kernel starts
/// (`shell` unless it names another), with the directory its sessions are for, what its
/// requests for permission are answered with where no gate says, and what it is for.
/// The `x-layers` kind: a loop made of the loops `layers` names, in order.
fn layers_in(asked: &Asked<'_>) -> Built {
    asked.only(&["layers"])?;
    let names = asked
        .config
        .get("layers")
        .and_then(Value::as_array)
        .ok_or("`layers` is required: the names of the loops, in order")?;
    let names = names
        .iter()
        .map(|name| name.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()
        .ok_or("each of `layers` is the name of a loop")?;
    Ok(Box::new(layers::layers(asked.name, names)))
}

fn connected_in(asked: &Asked<'_>) -> Built {
    asked.only(&[
        "command",
        "args",
        "env",
        "kernel",
        "cwd",
        "permissions",
        "timeout_seconds",
        "purpose",
    ])?;
    let spawn = Spawn {
        program: needed(asked, "command")?.to_owned(),
        args: asked.texts("args")?,
        env: asked.table("env")?.into_iter().collect(),
    };
    let cwd = asked
        .text("cwd")
        .map_or_else(|| asked.places.workspace.clone(), PathBuf::from);
    let permissions = match asked.config.get("permissions").map(Value::as_str) {
        None | Some(Some("gated")) => Permissions::Gated,
        Some(Some("allowed")) => Permissions::Allowed,
        Some(_) => return Err("`permissions` is \"gated\" or \"allowed\"".to_owned()),
    };
    let seconds = match asked.config.get("timeout_seconds") {
        None => corduroy_acp::DEFAULT_TIMEOUT.as_secs(),
        Some(seconds) => seconds
            .as_u64()
            .filter(|seconds| *seconds > 0)
            .ok_or("`timeout_seconds` is a whole number, 1 or more")?,
    };
    let connect = Connect::new(asked.text("kernel").unwrap_or("shell"), spawn, cwd)
        .permissions(permissions)
        .timeout(Duration::from_secs(seconds))
        .purpose(asked.text("purpose").unwrap_or_default());
    Ok(Box::new(corduroy_acp::connected(asked.name, connect)))
}

/// The packages an entry of the kind [`PACKAGES`] looks after: where they are, where the
/// person's answers about them are kept, and what runs a script.
fn packages_in(asked: &Asked<'_>) -> Built {
    asked.only(&["dir", "answers", "script_host"])?;
    let answers = match asked.text("answers") {
        Some(file) => PathBuf::from(file),
        None => Places::person()?.join(packages::ANSWERS),
    };
    let mut setup = packages::Setup::new(asked.places, answers);
    if let Some(dir) = asked.text("dir") {
        setup = setup.dir(dir);
    }
    if let Some(host) = asked.text("script_host") {
        setup = setup.script_host(asked.places.find(host)?);
    }
    Ok(Box::new(packages::packages(asked.name, setup)))
}

/// `kinds` with the kinds of this module added, each built from its entry's keys:
///
/// | Kind | Configuration | What it adds |
/// | --- | --- | --- |
/// | `x-tool-input` | none | [`input::tool_input`] |
/// | `x-trim-results` | `keep` (4) | [`shapers::trim_results`] |
/// | `x-short-tools` | none | [`shapers::short_descriptions`] |
/// | `x-go-on` | `times` (2) | [`go_on::go_on`] |
/// | `x-fallback` | `first`, `second` (providers), `model` (the second's) | [`fallback::fallback`] |
/// | `x-acp-agent` | none | [`corduroy_acp::agent()`], for the agent's workspace |
/// | `x-packages` | `dir` (`{data}/packages`), `answers` (`packages.json` in the person's own directory), `script_host` | [`packages::packages`], under the entry's name; needs the host to provide [`packages::RUNTIME`] |
/// | `x-add-on-shaping` | none | [`shaping::add_on_shaping`], under the entry's name |
/// | `x-scheduler` | `most_seconds` (3600) | [`scheduler::scheduler`], under the entry's name |
/// | `x-together` | none | [`together::together`], a loop registered under the entry's name |
/// | `x-ask-again` | `times` (1) | [`ask_again::ask_again`], a loop registered under the entry's name |
/// | `x-layers` | `layers` (loop names, in order) | [`layers::layers`], a loop registered under the entry's name |
/// | `x-acp-client` | `command`, `args`, `env`, `kernel` (`shell`), `cwd` (`{workspace}`), `permissions` (`gated` or `allowed`), `timeout_seconds` (60), `purpose` | [`corduroy_acp::connected()`], under the entry's name |
#[must_use]
pub fn kinds(kinds: Extensions) -> Extensions {
    kinds
        .kind(TOOL_INPUT, |asked| -> Built {
            asked.only(&[])?;
            Ok(Box::new(input::tool_input(asked.name.to_owned())))
        })
        .kind(TRIM_RESULTS, |asked| -> Built {
            asked.only(&["keep"])?;
            let keep = count(asked, "keep", shapers::KEEP)?;
            Ok(Box::new(shapers::trim_results(asked.name.to_owned(), keep)))
        })
        .kind(SHORT_TOOLS, |asked| -> Built {
            asked.only(&[])?;
            Ok(Box::new(shapers::short_descriptions(asked.name.to_owned())))
        })
        .kind(GO_ON, |asked| -> Built {
            asked.only(&["times"])?;
            let times = count(asked, "times", go_on::TIMES)?;
            Ok(Box::new(go_on::go_on(asked.name.to_owned(), times)))
        })
        .kind(ACP_AGENT, |asked| -> Built {
            asked.only(&[])?;
            let workspace = asked.places.workspace.clone();
            Ok(Box::new(corduroy_acp::agent(asked.name, workspace)))
        })
        .kind(CALLS_TOGETHER, |asked| -> Built {
            asked.only(&[])?;
            Ok(Box::new(together::together(asked.name)))
        })
        .kind(ASK_AGAIN, |asked| -> Built {
            asked.only(&["times"])?;
            let times = count(asked, "times", ask_again::TIMES)?;
            Ok(Box::new(ask_again::ask_again(asked.name, times)))
        })
        .kind(LAYERS, layers_in)
        .kind(ACP_CLIENT, connected_in)
        .kind(PACKAGES, packages_in)
        .kind(ADD_ON_SHAPING, |asked| -> Built {
            asked.only(&[])?;
            Ok(Box::new(shaping::add_on_shaping(asked.name)))
        })
        .kind(SCHEDULER, |asked| -> Built {
            asked.only(&["most_seconds"])?;
            let most = count(asked, "most_seconds", 0)?;
            let most = match most {
                0 => scheduler::MOST,
                seconds => Duration::from_secs(u64::try_from(seconds).unwrap_or(u64::MAX)),
            };
            Ok(Box::new(scheduler::scheduler(asked.name, most)))
        })
        .kind(FALLBACK, |asked| -> Built {
            asked.only(&["first", "second", "model"])?;
            let both = fallback::Both::new(
                needed(asked, "first")?,
                needed(asked, "second")?,
                needed(asked, "model")?,
            );
            Ok(Box::new(fallback::fallback(asked.name.to_owned(), both)))
        })
}
