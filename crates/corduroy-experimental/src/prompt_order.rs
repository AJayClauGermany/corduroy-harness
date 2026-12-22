//! `x-prompt-order`: a layer that sends the prompt parts that stay the same before those that
//! vary.
//!
//! **A prototype** of one answer to B10 in `docs/open-questions.md` (in what order are prompt
//! parts rendered?); X30 in `docs/prototypes.md` says what it found. A provider's cache holds
//! a prompt up to the first thing that changed since the request before. In name order, a
//! part that changes on every request early in the alphabet takes the cache of every part
//! after it. This sends the parts that stay the same first and those that vary after them,
//! each in name order.
//!
//! A part varies if it says so ([`PromptText::varies`]), or if it was seen to change between
//! two requests of a session: its text, or whether it said anything at all. An add-on cannot
//! say so (the add-on world has no word for it, and a prototype does not change the world),
//! so for an add-on's part the second is the only way: once seen to change, a part is sent
//! after the steady parts from then on, in every session. That move costs the cache once.
//! What has been seen is kept in memory and not on the stream: a host that restarts sees it
//! again.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use corduroy_harness::core::{Plugin, SessionId, plugin_fn};
use corduroy_harness::{Due, HarnessError, LAYERS, Layer, Layers, PromptText, Run, Taken};

/// The name the layer is registered under, unless the entry is named otherwise.
pub const PROMPT_ORDER: &str = "prompt-order";

/// The extension, as the plugin `name`: the layer, registered in [`Layers`] under `name`.
#[must_use]
pub fn steady_first(name: impl Into<String>) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[LAYERS], move |ctx| {
        ctx.injected::<Layers>(LAYERS)?.register(
            ctx,
            name.clone(),
            Arc::new(SteadyFirst::default()),
        )?;
        Ok(())
    })
}

/// The layer, and what it has seen of the prompt parts.
#[derive(Debug, Default)]
pub struct SteadyFirst {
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
impl Layer for SteadyFirst {
    async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        Ok(match due {
            Due::Shape(shaped) if !shaped.prompt.is_empty() => {
                let parts = self.arrange(run.session().id(), &shaped.prompt);
                Taken::Changed(shaped.arranged(&parts))
            }
            _ => Taken::Left,
        })
    }
}

impl SteadyFirst {
    /// `parts`, rendered for `session` in name order, with those that vary after the others.
    fn arrange(&self, session: &SessionId, parts: &[PromptText]) -> Vec<PromptText> {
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
        let (varying, mut steady): (Vec<_>, Vec<_>) = parts
            .iter()
            .cloned()
            .partition(|part| part.varies || seen.varied.contains(&part.name));
        drop(seen);
        steady.extend(varying);
        steady
    }
}
