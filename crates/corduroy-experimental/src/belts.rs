//! Tool belts: the tools of several plugins, offered or held back together by one word.
//!
//! **A prototype** of one answer to H20 in `docs/open-questions.md` (how are tools turned on
//! together?); X46 in `docs/prototypes.md` says what it found. An add-on or an MCP server put
//! in a belt is a *member* of it, and the belt's [`Level`] says which of its members' tools
//! the model is offered: none, those that only look, or all of them.
//!
//! [`belted`] is a member as a plugin: the plugin it was, applied as it always is, after
//! which each tool the level does not take is taken out of the [`Tools`] registry again. So
//! a tool held back is not hidden from the model alone: nothing can call it, a sub-agent and
//! an add-on with the `tools` capability included. Neither the add-on host nor the MCP
//! client knows of belts.
//!
//! What a tool is held to is its own word that it only looks
//! ([`read_only`](corduroy_harness::core::ToolSpec::read_only)), or the person's
//! ([`Offer::looks`]). A tool that says so and is wrong is offered. What backs the word is
//! the member's grants, where it has any: the command withholds `fs-write` from an add-on in
//! a belt that is `read-only`. An MCP server has none.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use corduroy_harness::core::{Context, GATES, Gates, Plugin, PluginError, TOOLS, ToolSpec, Tools};
use serde::Deserialize;

/// Which of its tools a belt offers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    /// None: its members are not loaded at all.
    #[default]
    None,
    /// The tools that only look.
    ReadOnly,
    /// Every tool.
    Full,
}

impl Level {
    /// Every level, from the least offered to the most.
    pub const ALL: [Self; 3] = [Self::None, Self::ReadOnly, Self::Full];

    /// The word an agent file has for it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::ReadOnly => "read-only",
            Self::Full => "full",
        }
    }

    /// The level `word` names, if it names one.
    #[must_use]
    pub fn named(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.as_str() == word)
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What a member of a belt may offer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    level: Level,
    looks: BTreeSet<String>,
}

impl Offer {
    /// What `level` takes, by what each tool says of itself.
    #[must_use]
    pub const fn new(level: Level) -> Self {
        Self {
            level,
            looks: BTreeSet::new(),
        }
    }

    /// Take `names`, as the tools go by in the agent, for tools that only look, whatever
    /// they say of themselves: for a server that does not say.
    #[must_use]
    pub fn looks(mut self, names: impl IntoIterator<Item = String>) -> Self {
        self.looks.extend(names);
        self
    }

    /// Whether the tool of `spec` is offered.
    fn takes(&self, spec: &ToolSpec) -> bool {
        match self.level {
            Level::None => false,
            Level::ReadOnly => spec.read_only || self.looks.contains(&spec.name),
            Level::Full => true,
        }
    }
}

/// The tools of a member, by whether they are offered, each by the name it goes by.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sorted {
    /// Those the model is offered.
    pub offered: Vec<String>,
    /// Those the belt's level holds back.
    pub held_back: Vec<String>,
}

/// What became of a member's tools when it was last applied, for whoever loaded it to read.
#[derive(Debug, Clone, Default)]
pub struct Standing(Arc<Mutex<Sorted>>);

impl Standing {
    /// The member's tools as they are now; none before it has started.
    #[must_use]
    pub fn sorted(&self) -> Sorted {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set(&self, sorted: Sorted) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = sorted;
    }
}

/// A member of a belt. See [`belted`].
pub struct Belted {
    member: Box<dyn Plugin>,
    offer: Offer,
    standing: Standing,
}

impl fmt::Debug for Belted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Belted")
            .field("member", &self.member.name())
            .field("offer", &self.offer)
            .finish_non_exhaustive()
    }
}

/// `member` as a member of a belt: the same plugin under its own name, offering the tools
/// `offer` takes; and where to read what became of them.
///
/// It does not start if it answers for a decision point. A guard in a belt would go when
/// the belt is turned off to have fewer tools, and nothing would then ask what it was there
/// to ask.
#[must_use]
pub fn belted(member: Box<dyn Plugin>, offer: Offer) -> (Belted, Standing) {
    let standing = Standing::default();
    let belted = Belted {
        member,
        offer,
        standing: standing.clone(),
    };
    (belted, standing)
}

impl Plugin for Belted {
    fn name(&self) -> &str {
        self.member.name()
    }

    fn inject(&self) -> Vec<String> {
        let mut inject = self.member.inject();
        for needed in [TOOLS, GATES] {
            if !inject.iter().any(|name| name == needed) {
                inject.push(needed.to_owned());
            }
        }
        inject
    }

    fn apply(&mut self, ctx: &mut Context<'_>) -> Result<(), PluginError> {
        self.standing.set(Sorted::default());
        let tools = ctx.injected::<Tools>(TOOLS)?;
        let gates = ctx.injected::<Gates>(GATES)?;
        // One plugin is applied at a time, so what is there after it and was not before is
        // the member's.
        let others: BTreeSet<String> = tools.names().into_iter().collect();
        let guards = gates.names();
        self.member.apply(ctx)?;
        if gates.names().iter().any(|name| !guards.contains(name)) {
            return Err(PluginError::new(
                "it guards a decision point, and a guard in a tool belt would go when the \
                 belt is turned off: list it outside the belt",
            ));
        }
        let mut sorted = Sorted::default();
        for spec in tools.specs() {
            if others.contains(&spec.name) {
                continue;
            }
            if self.offer.takes(&spec) {
                sorted.offered.push(spec.name);
            } else {
                // Its registration is undone with the member's others, and finds nothing.
                let _held_back = tools.remove(&spec.name);
                sorted.held_back.push(spec.name);
            }
        }
        self.standing.set(sorted);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use corduroy_harness::core::{App, FiberState, Gate, Tool, Verdict, plugin_fn, tool_fn};

    use super::*;

    fn tool(name: &str, read_only: bool) -> Arc<dyn Tool> {
        let spec = ToolSpec::new(name, "does it", r#"{"type":"object"}"#).read_only(read_only);
        Arc::new(tool_fn(spec, |_| Ok(String::new())))
    }

    /// A plugin with a tool that looks, one that changes something, and one that only looks
    /// and does not say so.
    fn shelf() -> Box<dyn Plugin> {
        Box::new(plugin_fn("shelf", &[TOOLS], |ctx| {
            let tools = ctx.injected::<Tools>(TOOLS)?;
            for (name, read_only) in [("look", true), ("change", false), ("peek", false)] {
                tools.register(ctx, name, tool(name, read_only))?;
            }
            Ok(())
        }))
    }

    /// An app with the two registries a member needs, and another plugin's tool.
    fn app() -> (App, Arc<Tools>) {
        let mut app = App::new();
        let tools = Arc::new(Tools::new());
        tools.insert("other", tool("other", false)).unwrap();
        app.provide(TOOLS, Arc::clone(&tools)).unwrap();
        app.provide(GATES, Arc::new(Gates::new())).unwrap();
        (app, tools)
    }

    #[test]
    fn a_level_says_which_tools_are_there() {
        let all = ["change", "look", "other", "peek"];
        for (offer, there) in [
            (Offer::new(Level::None), vec!["other"]),
            (Offer::new(Level::ReadOnly), vec!["look", "other"]),
            (
                Offer::new(Level::ReadOnly).looks(["peek".to_owned()]),
                vec!["look", "other", "peek"],
            ),
            (Offer::new(Level::Full), all.to_vec()),
        ] {
            let (mut app, tools) = app();
            let (member, standing) = belted(shelf(), offer.clone());
            let id = app.plugin(member);

            assert!(matches!(app.state(id), Some(FiberState::Active)));
            assert_eq!(tools.names(), there, "{offer:?}");
            let sorted = standing.sorted();
            assert_eq!(sorted.offered.len(), there.len() - 1, "{offer:?}");
            assert_eq!(sorted.held_back.len(), 4 - there.len(), "{offer:?}");

            app.dispose(id).unwrap();
            assert_eq!(tools.names(), ["other"], "{offer:?}");
        }
    }

    /// A name held back is free, and whoever takes it keeps it when the member goes.
    #[test]
    fn unloading_a_member_leaves_a_name_another_took_since() {
        let (mut app, tools) = app();
        let (member, _standing) = belted(shelf(), Offer::new(Level::ReadOnly));
        let id = app.plugin(member);
        tools.insert("change", tool("change", false)).unwrap();

        app.dispose(id).unwrap();

        assert_eq!(tools.names(), ["change", "other"]);
    }

    #[test]
    fn a_guard_is_not_a_member() {
        let (mut app, _tools) = app();
        let guard = plugin_fn("guard", &[GATES], |ctx| {
            let gates = ctx.injected::<Gates>(GATES)?;
            let open: Arc<dyn Gate> = Arc::new(|_: &str, _: &str| Some(Verdict::Allow));
            gates.register(ctx, "guard", open)?;
            Ok(())
        });
        let (member, _standing) = belted(Box::new(guard), Offer::new(Level::Full));
        let id = app.plugin(member);

        let Some(FiberState::Failed(why)) = app.state(id).cloned() else {
            panic!("{:?}", app.state(id));
        };
        assert!(why.contains("outside the belt"), "{why}");
        let gates = app.provided::<Gates>(GATES).unwrap();
        assert!(gates.names().is_empty(), "{:?}", gates.names());
    }

    #[test]
    fn a_level_is_the_word_the_file_has_for_it() {
        for level in Level::ALL {
            assert_eq!(Level::named(level.as_str()), Some(level));
        }
        assert_eq!(Level::named("write"), None);
        assert_eq!(Level::default(), Level::None);
    }
}
