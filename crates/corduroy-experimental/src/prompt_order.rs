//! `x-prompt-order`: a layer that takes the prompt parts that vary out of the system prompt
//! and sends them after the conversation.
//!
//! **A prototype** of one answer to B10 in `docs/open-questions.md` (in what order are prompt
//! parts rendered?); X30 in `docs/prototypes.md` says what it found. A model's cache holds a
//! request up to the first thing that changed since the request before, and the system prompt
//! is sent before the conversation. So a part that changes (a todo list, what was
//! remembered) takes with it not only the parts after it but the whole conversation, which
//! the model then reads again. Sent after the conversation, such a part takes nothing.
//!
//! A part varies if it says so ([`PromptText::varies`]), or if it was seen to change between
//! two requests of a session: its text, or whether it said anything at all. An add-on cannot
//! say so (the add-on world has no word for it, and a prototype does not change the world),
//! so for an add-on's part the second is the only way: from the request it is first seen to
//! change in, in every session. That move costs the cache once, as the change itself would
//! have. What has been seen is kept in memory and not on the stream: a host that restarts
//! sees it again.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use corduroy_harness::core::{Message, Plugin, SessionId, plugin_fn};
use corduroy_harness::{Due, HarnessError, LAYERS, Layer, Layers, PromptText, Run, Taken};

/// The name the layer is registered under, unless the entry is named otherwise.
pub const PROMPT_ORDER: &str = "prompt-order";

/// What the message that holds the parts that vary begins with, so that the model does not
/// take it for something the person said.
///
/// It must not ask for anything: told to go on with the work, a small model whose work was
/// done went on working in three answers of six (X30 in `docs/prototypes.md`).
pub const NOTE: &str = "[Not from the person, and nothing to answer: your notes and settings \
                        as they stand now.]";

/// The extension, as the plugin `name`: the layer, registered in [`Layers`] under `name`.
#[must_use]
pub fn varying_last(name: impl Into<String>) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[LAYERS], move |ctx| {
        ctx.injected::<Layers>(LAYERS)?.register(
            ctx,
            name.clone(),
            Arc::new(VaryingLast::default()),
        )?;
        Ok(())
    })
}

/// The layer, and what it has seen of the prompt parts.
#[derive(Debug, Default)]
pub struct VaryingLast {
    seen: Mutex<Seen>,
}

#[derive(Debug, Default)]
struct Seen {
    /// Each session's parts as last sent.
    last: BTreeMap<SessionId, BTreeMap<String, String>>,
    /// The parts seen to change, in any session.
    varied: BTreeSet<String>,
}

#[async_trait]
impl Layer for VaryingLast {
    async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        Ok(match due {
            Due::Shape(shaped) if !shaped.prompt.is_empty() => {
                let (steady, varying) = self.parted(run.session().id(), &shaped.prompt);
                let mut request = shaped.arranged(&steady);
                if !varying.is_empty() {
                    let texts = varying.iter().map(|part| part.text.as_str());
                    let note: Vec<&str> = std::iter::once(NOTE).chain(texts).collect();
                    request
                        .messages
                        .push(Message::user().text(note.join("\n\n")));
                }
                Taken::Changed(request)
            }
            _ => Taken::Left,
        })
    }
}

impl VaryingLast {
    /// `parts`, rendered for `session` in name order, as those that stay the same and those
    /// that vary.
    fn parted(
        &self,
        session: &SessionId,
        parts: &[PromptText],
    ) -> (Vec<PromptText>, Vec<PromptText>) {
        let now: BTreeMap<String, String> = parts
            .iter()
            .map(|part| (part.name.clone(), part.text.clone()))
            .collect();
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        // A part that came or went since the request before changed as well: it moves what
        // follows it. The first request of a session has nothing to compare with.
        if let Some(last) = seen.last.insert(session.clone(), now.clone()) {
            let changed = last
                .keys()
                .chain(now.keys())
                .filter(|name| last.get(*name) != now.get(*name));
            seen.varied.extend(changed.cloned());
        }
        let varied = seen.varied.clone();
        drop(seen);
        parts
            .iter()
            .cloned()
            .partition(|part| !part.varies && !varied.contains(&part.name))
    }
}
