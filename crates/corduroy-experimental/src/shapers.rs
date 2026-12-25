//! `x-short-tools`: a layer that shortens what the model is sent.
//!
//! It is for a model that holds little. Each tool is described by the first sentence of its description
//! ([`short_descriptions`]); the parameters are sent as they are.
//!
//! **A prototype** (G19 in `docs/open-questions.md`, and X16 in `docs/prototypes.md`).
//! It takes the point `Due::Shape`: it changes the request and not the record, so the log
//! holds every description as its tool gave it. Nothing is promised of it.

use std::sync::Arc;

use corduroy_harness::core::{Plugin, plugin_fn};
use corduroy_harness::{LAYERS, Layers, shape_fn};

/// The extension that describes each tool in a sentence, as the plugin `name`: a layer of
/// that name, which leaves with it.
#[must_use]
pub fn short_descriptions(name: impl Into<String>) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[LAYERS], move |ctx| {
        let sentences = shape_fn(|_run, mut request| {
            for tool in &mut request.tools {
                tool.description = sentence(&tool.description).to_owned();
            }
            request
        });
        ctx.injected::<Layers>(LAYERS)?
            .register(ctx, name.clone(), Arc::new(sentences))?;
        Ok(())
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_is_cut_to_its_first_sentence() {
        assert_eq!(sentence("Read a file. Lines are numbered."), "Read a file.");
        assert_eq!(sentence("Read a file\n\nMore."), "Read a file");
        assert_eq!(sentence("Fetch e.g. a page"), "Fetch e.g. a page");
        assert_eq!(sentence(""), "");
    }
}
