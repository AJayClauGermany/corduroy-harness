//! Prompt parts: text that plugins contribute to the system prompt.
//!
//! A part is rendered afresh for every model request, so a plugin can describe its current
//! state (the skills it knows, the kernels that are running) rather than a snapshot.

use crate::registry::Registry;
use alloc::string::String;
use alloc::vec::Vec;

/// Name under which the host provides the [`Prompts`] registry.
pub const PROMPTS: &str = "prompts";

/// The registry of every prompt part, rendered in name order.
pub type Prompts = Registry<dyn PromptPart>;

/// A contribution to the system prompt.
pub trait PromptPart: Send + Sync {
    /// The text to include in the next request, or `None` to contribute nothing this time.
    fn render(&self) -> Option<String>;

    /// Whether the text may differ from one request to the next: a clock, a list the agent
    /// edits as it works. A provider's cache holds a prompt up to the first thing that
    /// changed, so a host may send the parts that vary after those that do not. `false`
    /// unless the part says so.
    ///
    /// A prototype (B10 in `docs/open-questions.md`; X30 in `docs/prototypes.md`): what a
    /// part may say of where it belongs is still open, and this is one form of it.
    fn varies(&self) -> bool {
        false
    }
}

impl<F> PromptPart for F
where
    F: Fn() -> Option<String> + Send + Sync,
{
    fn render(&self) -> Option<String> {
        self()
    }
}

impl Registry<dyn PromptPart> {
    /// Render every part that has something to say, as `(name, text)` in name order.
    #[must_use]
    pub fn render(&self) -> Vec<(String, String)> {
        self.names()
            .into_iter()
            .filter_map(|name| {
                let text = self.get(&name)?.render()?;
                Some((name, text))
            })
            .collect()
    }

    /// The names of the parts that say their text [varies](PromptPart::varies), in name
    /// order. A prototype (B10; X30).
    #[must_use]
    pub fn varying(&self) -> Vec<String> {
        self.names()
            .into_iter()
            .filter(|name| self.get(name).is_some_and(|part| part.varies()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned;
    use alloc::sync::Arc;

    use super::*;

    #[test]
    fn renders_non_empty_parts_in_name_order() {
        let prompts = Prompts::new();
        prompts
            .insert("b", Arc::new(|| Some("second".to_owned())))
            .unwrap();
        prompts.insert("quiet", Arc::new(|| None)).unwrap();
        prompts
            .insert("a", Arc::new(|| Some("first".to_owned())))
            .unwrap();

        assert_eq!(
            prompts.render(),
            [
                ("a".to_owned(), "first".to_owned()),
                ("b".to_owned(), "second".to_owned())
            ]
        );
    }

    struct Clock;

    impl PromptPart for Clock {
        fn render(&self) -> Option<String> {
            Some("now".to_owned())
        }

        fn varies(&self) -> bool {
            true
        }
    }

    #[test]
    fn a_part_varies_only_where_it_says_so() {
        let prompts = Prompts::new();
        prompts
            .insert("a", Arc::new(|| Some("steady".to_owned())))
            .unwrap();
        prompts.insert("clock", Arc::new(Clock)).unwrap();

        assert_eq!(prompts.varying(), ["clock".to_owned()]);
    }
}
