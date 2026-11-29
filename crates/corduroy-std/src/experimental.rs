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
//!
//! Each is an extension like any other (a native plugin, registered through its
//! `Context`), and each is an extension kind of the [`Standard`](crate::Standard), under a
//! name that begins with `x-` so that nobody takes it for part of what is promised.

pub mod fallback;
pub mod go_on;
pub mod input;
pub mod shapers;

use serde_json::Value;

use crate::extension::{Asked, Built, Extensions};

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

/// `kinds` with the kinds of this module added, each built from its entry's keys:
///
/// | Kind | Configuration | What it adds |
/// | --- | --- | --- |
/// | `x-tool-input` | none | [`input::tool_input`] |
/// | `x-trim-results` | `keep` (4) | [`shapers::trim_results`] |
/// | `x-short-tools` | none | [`shapers::short_descriptions`] |
/// | `x-go-on` | `times` (2) | [`go_on::go_on`] |
/// | `x-fallback` | `first`, `second` (providers), `model` (the second's) | [`fallback::fallback`] |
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
