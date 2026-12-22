//! `x-trim-results` and `x-short-tools`: two layers that change what the model is sent,
//! for a model that holds little.
//!
//! **Prototypes** (G19 in `docs/open-questions.md`, and X2 in `docs/prototypes.md`, which
//! had no shaper anybody could turn on). Each takes [`Due::Shape`]: it changes the request and not the record, so the log holds every result
//! whole and every description as its tool gave it. Nothing is promised of either.
//!
//! - **Old results as stubs** ([`trim_results`]). The results of the last few steps are
//!   sent whole. An older one is sent as its first line and a note of how much was left
//!   out. Where the line between old and new falls moves a block of steps at a time, not
//!   at every step, so that what a request begins with stays the same from one request to
//!   the next and a provider (or a server on this machine) can reuse what it has read.
//! - **Tools in a sentence** ([`short_descriptions`]). Each tool is described by the first
//!   sentence of its description. The parameters are sent as they are.

use std::sync::Arc;

use async_trait::async_trait;
use corduroy_harness::core::{Content, Message, Part, Plugin, ToolOutput, plugin_fn};
use corduroy_harness::{Due, HarnessError, LAYERS, Layer, Layers, Run, Taken};

/// How many steps' results are sent whole at the least, unless the entry says.
pub const KEEP: usize = 4;

/// A result this long or shorter, in bytes of text, is sent as it is however old.
const SMALL: usize = 240;

/// How much of an old result's start is sent, in characters.
const START: usize = 120;

/// The extension that sends old tool results as stubs, as the plugin `name`.
///
/// It is a layer of that name, which leaves with it. The results of the last `keep` steps
/// are always sent whole, and up to twice as many, since the line moves `keep` steps at a
/// time.
#[must_use]
pub fn trim_results(name: impl Into<String>, keep: usize) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[LAYERS], move |ctx| {
        ctx.injected::<Layers>(LAYERS)?
            .register(ctx, name.clone(), Arc::new(Trimmed { keep }))?;
        Ok(())
    })
}

/// Sends old tool results as stubs.
struct Trimmed {
    keep: usize,
}

#[async_trait]
impl Layer for Trimmed {
    async fn take(&self, _run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        let Due::Shape(shaped) = due else {
            return Ok(Taken::Left);
        };
        let mut request = shaped.request.clone();
        trim(&mut request.messages, self.keep);
        Ok(Taken::Changed(request))
    }
}

/// The extension that describes each tool in a sentence, as the plugin `name`: a layer of
/// that name, which leaves with it.
#[must_use]
pub fn short_descriptions(name: impl Into<String>) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[LAYERS], move |ctx| {
        ctx.injected::<Layers>(LAYERS)?
            .register(ctx, name.clone(), Arc::new(Sentences))?;
        Ok(())
    })
}

/// Describes each tool in a sentence.
struct Sentences;

#[async_trait]
impl Layer for Sentences {
    async fn take(&self, _run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        let Due::Shape(shaped) = due else {
            return Ok(Taken::Left);
        };
        let mut request = shaped.request.clone();
        for tool in &mut request.tools {
            tool.description = sentence(&tool.description).to_owned();
        }
        Ok(Taken::Changed(request))
    }
}

/// The first sentence of `text`: up to the first full stop that a capital letter follows,
/// or the first line where there is none.
#[must_use]
pub fn sentence(text: &str) -> &str {
    let line = text.lines().next().unwrap_or_default();
    line.match_indices(". ")
        .find(|(at, stop)| {
            line.get(at.saturating_add(stop.len())..)
                .and_then(|rest| rest.chars().next())
                .is_some_and(char::is_uppercase)
        })
        .and_then(|(at, _)| line.get(..=at))
        .unwrap_or(line)
        .trim()
}

/// How many of `carrying` messages with tool results are old, when the last `keep` at
/// least are sent whole and the line moves `keep` at a time.
const fn old(carrying: usize, keep: usize) -> usize {
    if keep == 0 {
        return 0;
    }
    (carrying / keep).saturating_sub(1).saturating_mul(keep)
}

/// Replace the long tool results of the old messages of `messages` with stubs.
fn trim(messages: &mut [Message], keep: usize) {
    let carrying = messages
        .iter()
        .filter(|message| message.tool_results().next().is_some())
        .count();
    let mut left = old(carrying, keep);
    for message in messages {
        if left == 0 {
            return;
        }
        if message.tool_results().next().is_none() {
            continue;
        }
        left = left.saturating_sub(1);
        for part in &mut message.parts {
            if let Part::ToolResult(result) = part
                && let Some(stub) = stub(&result.output)
            {
                result.output = stub;
            }
        }
    }
}

/// What stands for `output` once it is old: the start of its text and how much was left
/// out. `None` for a result short enough to send as it is.
fn stub(output: &ToolOutput) -> Option<ToolOutput> {
    let images = output
        .content()
        .iter()
        .filter(|block| matches!(block, Content::Image { .. }))
        .count();
    let text: String = output
        .content()
        .iter()
        .filter(|block| !matches!(block, Content::Image { .. }))
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    if text.len() <= SMALL && images == 0 {
        return None;
    }
    let line = text.lines().next().unwrap_or_default();
    let start: String = line.chars().take(START).collect();
    let rest = text.len().saturating_sub(start.len());
    let pictures = match images {
        0 => String::new(),
        1 => " and a picture".to_owned(),
        more => format!(" and {more} pictures"),
    };
    Some(ToolOutput::text(format!(
        "{start}\n[{rest} more bytes{pictures} of this earlier result were left out to save \
         room. Call the tool again if you need them.]"
    )))
}

#[cfg(test)]
mod tests {
    use corduroy_harness::core::{ToolCall, ToolResult};

    use super::*;

    /// A conversation of `steps` steps: a call and its result of `bytes` bytes each.
    fn conversation(steps: usize, bytes: usize) -> Vec<Message> {
        let mut messages = vec![Message::user().text("do it")];
        for step in 0..steps {
            let id = format!("c{step}");
            messages.push(Message::assistant().call(ToolCall::new(id.clone(), "read", "{}")));
            let output = format!("step {step}\n{}", "x".repeat(bytes));
            messages.push(Message::user().result(ToolResult::new(id, true, output)));
        }
        messages
    }

    /// Which steps' results `messages` hold as stubs.
    fn stubbed(messages: &[Message]) -> Vec<usize> {
        messages
            .iter()
            .flat_map(Message::tool_results)
            .enumerate()
            .filter(|(_, result)| result.output.to_text().contains("were left out"))
            .map(|(step, _)| step)
            .collect()
    }

    #[test]
    fn the_last_steps_are_whole_and_the_line_moves_a_block_at_a_time() {
        let trimmed = |steps: usize| {
            let mut messages = conversation(steps, 1000);
            trim(&mut messages, 4);
            stubbed(&messages)
        };

        // Nothing is old until there are twice as many steps as are kept.
        assert_eq!(trimmed(7), Vec::<usize>::new());
        assert_eq!(trimmed(8), [0, 1, 2, 3]);
        // For the next three steps the same four are stubs, so every request begins as
        // the one before did.
        assert_eq!(trimmed(11), [0, 1, 2, 3]);
        assert_eq!(trimmed(12), [0, 1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn a_stub_keeps_the_first_line_and_says_what_was_left_out() {
        let mut messages = conversation(8, 1000);
        trim(&mut messages, 4);

        let first = messages
            .iter()
            .flat_map(Message::tool_results)
            .next()
            .unwrap()
            .output
            .to_text();
        assert!(first.starts_with("step 0\n["), "{first}");
        assert!(first.contains("1001 more bytes"), "{first}");
        // A short result is sent as it is, however old.
        let mut small = conversation(8, 10);
        trim(&mut small, 4);
        assert_eq!(stubbed(&small), Vec::<usize>::new());
    }

    #[test]
    fn a_description_is_cut_to_its_first_sentence() {
        assert_eq!(sentence("Read a file. Lines are numbered."), "Read a file.");
        assert_eq!(sentence("Read a file\n\nMore."), "Read a file");
        assert_eq!(sentence("Fetch e.g. a page"), "Fetch e.g. a page");
        assert_eq!(sentence(""), "");
    }
}
