//! In what order the prompt parts are sent: by name, or the parts that stay the same first.
//!
//! **A prototype, promised to nobody** (B10 in `docs/open-questions.md`; X30 in
//! `docs/prototypes.md`). A provider's cache holds a prompt up to the first thing that
//! changed since the request before. In name order a part that changes on every request
//! early in the alphabet takes the cache of every part after it. [`PromptOrder::SteadyFirst`]
//! sends the parts that stay the same first and those that vary after them, each in name
//! order.
//!
//! A part varies if it says so ([`PromptPart::varies`](corduroy_core::PromptPart::varies)),
//! or if it was seen to change between two requests of a session: its text, or whether it
//! said anything at all. An add-on cannot say
//! so (the add-on world has no word for it, and a prototype does not change the world), so
//! for an add-on's part the second is the only way: once seen to change, a part is sent
//! after the steady parts from then on, in every session. That move costs the cache once.
//! What has been seen is kept in memory and not on the stream: a host that restarts sees
//! it again.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use corduroy_core::SessionId;
use corduroy_core::sync::Lock;

/// The order the prompt parts are sent in. A prototype (B10; X30).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum PromptOrder {
    /// By name, as without the prototype.
    #[default]
    Names,
    /// The parts that stay the same first, by name, then those that vary, by name.
    SteadyFirst,
}

/// The system prompt: the host's text, then each prompt part, in an [`Arrangement`].
#[derive(Debug, Default)]
pub(crate) struct SystemPrompt {
    /// The host's text, sent first.
    pub(crate) text: String,
    /// The order of the parts after it.
    pub(crate) arrangement: Arrangement,
}

impl SystemPrompt {
    /// The system prompt for a request of `session`, given its parts as `(name, text)` in
    /// name order and the names of those that say they vary.
    pub(crate) fn compose(
        &self,
        session: &SessionId,
        parts: Vec<(String, String)>,
        says: &[String],
    ) -> String {
        let parts = self.arrangement.arrange(session, parts, says);
        let text = (!self.text.is_empty()).then(|| self.text.clone());
        text.into_iter()
            .chain(parts)
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// What the harness has seen of the prompt parts, for [`PromptOrder::SteadyFirst`].
#[derive(Debug, Default)]
pub(crate) struct Arrangement {
    order: PromptOrder,
    seen: Lock<Seen>,
}

#[derive(Debug, Default)]
struct Seen {
    /// Each session's parts as last sent.
    last: BTreeMap<SessionId, BTreeMap<String, String>>,
    /// The parts seen to change, in any session.
    varied: BTreeSet<String>,
}

impl Arrangement {
    /// An arrangement in `order`.
    pub(crate) fn new(order: PromptOrder) -> Self {
        Self {
            order,
            seen: Lock::new(Seen::default()),
        }
    }

    /// `parts`, rendered for `session` as `(name, text)` in name order, arranged in this
    /// order. `says` names the parts that say they vary.
    pub(crate) fn arrange(
        &self,
        session: &SessionId,
        parts: Vec<(String, String)>,
        says: &[String],
    ) -> Vec<String> {
        if self.order == PromptOrder::Names {
            return parts.into_iter().map(|(_, text)| text).collect();
        }
        let now: BTreeMap<String, String> = parts.iter().cloned().collect();
        let varied = self.seen.with(|seen| {
            // A part that came or went since the request before changed as well: it moves
            // what follows it. The first request of a session has nothing to compare with.
            if let Some(last) = seen.last.insert(session.clone(), now.clone()) {
                let changed = last
                    .keys()
                    .chain(now.keys())
                    .filter(|name| last.get(*name) != now.get(*name))
                    .cloned()
                    .collect::<Vec<_>>();
                seen.varied.extend(changed);
            }
            seen.varied.clone()
        });
        let (varying, steady): (Vec<_>, Vec<_>) = parts
            .into_iter()
            .partition(|(name, _)| varied.contains(name) || says.contains(name));
        steady
            .into_iter()
            .chain(varying)
            .map(|(_, text)| text)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned;
    use alloc::vec;

    use super::*;

    fn parts(memory: &str) -> Vec<(String, String)> {
        vec![
            ("hints".to_owned(), "hints".to_owned()),
            ("memory".to_owned(), memory.to_owned()),
            ("skills".to_owned(), "skills".to_owned()),
        ]
    }

    #[test]
    fn a_part_that_comes_varies() {
        let arrangement = Arrangement::new(PromptOrder::SteadyFirst);
        let main = SessionId::new("main");
        let without = vec![
            ("hints".to_owned(), "hints".to_owned()),
            ("skills".to_owned(), "skills".to_owned()),
        ];
        assert_eq!(
            arrangement.arrange(&main, without, &[]),
            ["hints", "skills"]
        );
        assert_eq!(
            arrangement.arrange(&main, parts("one"), &[]),
            ["hints", "skills", "one"]
        );
    }

    #[test]
    fn names_keeps_name_order() {
        let arrangement = Arrangement::new(PromptOrder::Names);
        let main = SessionId::new("main");
        assert_eq!(
            arrangement.arrange(&main, parts("one"), &["hints".to_owned()]),
            ["hints", "one", "skills"]
        );
    }

    #[test]
    fn a_part_that_says_it_varies_goes_last() {
        let arrangement = Arrangement::new(PromptOrder::SteadyFirst);
        let main = SessionId::new("main");
        assert_eq!(
            arrangement.arrange(&main, parts("one"), &["hints".to_owned()]),
            ["one", "skills", "hints"]
        );
    }

    #[test]
    fn a_part_seen_to_change_goes_last_from_then_on() {
        let arrangement = Arrangement::new(PromptOrder::SteadyFirst);
        let main = SessionId::new("main");
        let other = SessionId::new("other");
        assert_eq!(
            arrangement.arrange(&main, parts("one"), &[]),
            ["hints", "one", "skills"]
        );
        assert_eq!(
            arrangement.arrange(&main, parts("two"), &[]),
            ["hints", "skills", "two"]
        );
        assert_eq!(
            arrangement.arrange(&main, parts("two"), &[]),
            ["hints", "skills", "two"]
        );
        // Seen once, in any session.
        assert_eq!(
            arrangement.arrange(&other, parts("one"), &[]),
            ["hints", "skills", "one"]
        );
    }
}
