//! Tool belts: add-ons and MCP servers turned on together, by one word of the agent file.
//!
//! **A prototype** (H20 in `docs/open-questions.md`; X46 in `docs/prototypes.md`), promised
//! to nobody. A belt is a table of its own, with a `level` and, under its heading, the
//! entries that are its *members*, written as they would be at the top of the file:
//!
//! ```toml
//! [experimental.belts.notes]
//! level = "read-only"                    # "none", "read-only" or "full"
//! tools = { todo_read = "todo__read", todo_write = "todo__write" }
//!
//! [[experimental.belts.notes.add-ons]]
//! name = "todo"
//! path = "todo.wasm"
//! grants = { state = "*", session = "*" }
//!
//! [experimental.belts.github]
//! level = "none"
//!
//! [experimental.belts.github.mcp.github]
//! command = "github-mcp-server"
//! ```
//!
//! As the file is read, a belt's add-ons and bare names are put after the file's own
//! (`AgentFile::unpack`), so that everything that goes by those lists (a grant's check,
//! the bare names, reading the file again) takes a member for any other add-on. What a
//! member offers is held to the level where it is loaded
//! ([`belted`](corduroy_experimental::belts::belted)). A belt's MCP servers are kept apart
//! from the file's own (`Server`), because they are put in place while the agent is up,
//! which the file's own are not.

use std::collections::{BTreeMap, BTreeSet};

pub use corduroy_experimental::belts::Level;
use corduroy_experimental::belts::{Offer, Standing};
use corduroy_harness::Harness;
use corduroy_harness::core::{FiberId, FiberState};
use corduroy_std::{MCP, Places, Standard};
use serde::Deserialize;

use crate::agent::{AddOnEntry, AgentError, AgentFile, Grant, McpEntry, extension_of};

/// One `[experimental.belts.<name>]` table. See the [module](self).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeltEntry {
    /// Which of its members' tools are offered: `none` (nothing is loaded; also when left
    /// out), `read-only` or `full`.
    #[serde(default)]
    pub level: Level,
    /// Tools of its members that only look though they do not say so, by the names they go
    /// by here: for an MCP server that marks none.
    #[serde(default)]
    pub read_only: Vec<String>,
    /// The bare names its add-ons' tools go by, as in the file's own `[tools]`.
    #[serde(default)]
    pub tools: BTreeMap<String, String>,
    /// Its add-ons, as in the file's own `[[add-ons]]`.
    #[serde(default, rename = "add-ons")]
    pub add_ons: Vec<AddOnEntry>,
    /// Its MCP servers, as in the file's own `[mcp.<name>]`.
    #[serde(default)]
    pub mcp: BTreeMap<String, McpEntry>,
}

impl BeltEntry {
    /// What its members may offer.
    fn offer(&self) -> Offer {
        Offer::new(self.level).looks(self.read_only.iter().cloned())
    }

    /// Whether `tool`, the name a tool goes by, would be one of its members'.
    fn names(&self, tool: &str) -> bool {
        let member = |name: &str| {
            tool.strip_prefix(name)
                .is_some_and(|rest| rest.starts_with("__"))
        };
        self.tools.contains_key(tool)
            || self.add_ons.iter().any(|add_on| member(&add_on.name))
            || self.mcp.keys().any(|server| member(server))
    }

    /// Whether `full` is the full name of a tool of an add-on in it.
    fn holds(&self, full: &str) -> bool {
        full.split_once("__")
            .is_some_and(|(owner, _)| self.add_ons.iter().any(|add_on| add_on.name == owner))
    }

    /// Its add-ons as they are loaded at its level: off where it offers nothing, and with
    /// no file to write where it only looks. The capability stays linked, so an add-on that
    /// imports it starts.
    fn unpacked(&self) -> impl Iterator<Item = AddOnEntry> {
        let level = self.level;
        self.add_ons.iter().cloned().map(move |mut add_on| {
            add_on.enabled &= level != Level::None;
            if level == Level::ReadOnly
                && let Some(writes) = add_on.grants.get_mut("fs-write")
            {
                *writes = Grant::Many(Vec::new());
            }
            add_on
        })
    }
}

/// The belts of an agent file, by name.
pub type Belts = BTreeMap<String, BeltEntry>;

impl AgentFile {
    /// Put the belts' add-ons and bare names after the file's own, as each belt's level
    /// says, in place of what was put there before.
    pub(crate) fn unpack(&mut self) {
        let belts = &self.experimental.belts;
        let members: BTreeSet<&str> = belts
            .values()
            .flat_map(|belt| &belt.add_ons)
            .map(|add_on| add_on.name.as_str())
            .collect();
        self.add_ons
            .retain(|add_on| !members.contains(add_on.name.as_str()));
        for belt in belts.values() {
            self.add_ons.extend(belt.unpacked());
            self.tools.extend(belt.tools.clone());
        }
    }

    /// What is wrong with the belts as written, if anything is: a member or a bare name
    /// that is somewhere else as well, or a bare name for a tool of no member. Asked before
    /// they are [unpacked](Self::unpack), while what is a belt's can be told from the rest.
    pub(crate) fn check_belts(&self) -> Result<(), AgentError> {
        let twice = |belt: &str, what: &str, name: &str| {
            AgentError::new(format!(
                "`[experimental.belts.{belt}]`: {what} `{name}` is in this file twice, and \
                 belongs in one place: in one belt, or in none"
            ))
        };
        let mut add_ons: BTreeSet<&str> = self.add_ons.iter().map(|a| a.name.as_str()).collect();
        let mut servers: BTreeSet<&str> = self.mcp.keys().map(String::as_str).collect();
        let mut names: BTreeSet<&str> = self.tools.keys().map(String::as_str).collect();
        for (name, belt) in &self.experimental.belts {
            if let Some(add_on) = belt.add_ons.iter().find(|a| !add_ons.insert(&a.name)) {
                return Err(twice(name, "the add-on", &add_on.name));
            }
            if let Some(server) = belt.mcp.keys().find(|server| !servers.insert(server)) {
                return Err(twice(name, "the MCP server", server));
            }
            if let Some(bare) = belt.tools.keys().find(|bare| !names.insert(bare)) {
                return Err(twice(name, "the bare name", bare));
            }
            let stray = belt.tools.iter().find(|(_, full)| !belt.holds(full));
            if let Some((bare, full)) = stray {
                return Err(AgentError::new(format!(
                    "`[experimental.belts.{name}.tools] {bare} = \"{full}\"`: the value is a \
                     tool of an add-on in this belt, `<add-on>__<tool>`"
                )));
            }
        }
        Ok(())
    }

    /// What the add-on `name` may offer, where it is in a belt.
    pub(crate) fn offer_of(&self, name: &str) -> Option<Offer> {
        self.experimental
            .belts
            .values()
            .find(|belt| belt.add_ons.iter().any(|add_on| add_on.name == name))
            .map(BeltEntry::offer)
    }

    /// The MCP servers of the belts that offer something, by name.
    fn belted_servers(&self) -> impl Iterator<Item = (&String, &McpEntry, Offer)> {
        self.experimental
            .belts
            .values()
            .filter(|belt| belt.level != Level::None)
            .flat_map(|belt| {
                belt.mcp
                    .iter()
                    .map(|(name, entry)| (name, entry, belt.offer()))
            })
    }
}

/// An MCP server of a belt, in place, and what it was built from.
#[derive(Debug)]
pub(crate) struct Server {
    name: String,
    entry: McpEntry,
    offer: Offer,
    pub(crate) fiber: FiberId,
    pub(crate) standing: Standing,
}

impl Server {
    /// What it is called where something that did not start is named.
    pub(crate) fn said(&self) -> String {
        format!("mcp {}", self.name)
    }
}

/// What putting the belts' servers in place came to.
#[derive(Debug, Default)]
pub(crate) struct Changed {
    pub(crate) loaded: Vec<String>,
    pub(crate) removed: Vec<String>,
}

/// Put the MCP servers of `file`'s belts in place: those of `held` that are as the file has
/// them and started stay, the others are taken out, and the rest are loaded. Returns them
/// all, with what changed.
pub(crate) fn servers(
    harness: &Harness,
    (file, places): (&AgentFile, &Places),
    standard: &Standard,
    held: Vec<Server>,
) -> Result<(Vec<Server>, Changed), AgentError> {
    let mut changed = Changed::default();
    let (mut kept, out): (Vec<Server>, Vec<Server>) = held.into_iter().partition(|held| {
        let started = matches!(harness.app().state(held.fiber), Some(FiberState::Active));
        started
            && file.belted_servers().any(|(name, entry, offer)| {
                *name == held.name && *entry == held.entry && offer == held.offer
            })
    });
    for gone in out {
        let _disposed = harness.app().dispose(gone.fiber);
        changed.removed.push(gone.name);
    }
    for (name, entry, offer) in file.belted_servers() {
        if kept.iter().any(|held| held.name == *name) {
            continue;
        }
        let what = format!("MCP server `{name}`");
        let config = serde_json::to_value(entry)
            .map_err(|error| AgentError::new(format!("{what}: {error}")))?;
        let plugin = extension_of(places, standard.kinds(), (&what, name, MCP), config)?;
        let (member, standing) = corduroy_experimental::belts::belted(plugin, offer.clone());
        let fiber = harness.plugin(member);
        changed.removed.retain(|removed| removed != name);
        changed.loaded.push(name.clone());
        kept.push(Server {
            name: name.clone(),
            entry: entry.clone(),
            offer,
            fiber,
            standing,
        });
    }
    Ok((kept, changed))
}

/// A belt as it is in place: its level, and its tools by whether they are offered.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Belt {
    /// Its name.
    pub name: String,
    /// Its level.
    pub level: Level,
    /// The tools the model is offered.
    pub offered: Vec<String>,
    /// The tools its level holds back. A belt that is off has not asked its members what
    /// they have, and says nothing here.
    pub held_back: Vec<String>,
    /// Its members, by name.
    pub members: Vec<String>,
}

impl std::fmt::Display for Belt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} = {}: ", self.name, self.level)?;
        if self.level == Level::None {
            return write!(f, "{} not loaded", self.members.join(", "));
        }
        if self.offered.is_empty() {
            f.write_str("no tools")?;
        } else {
            f.write_str(&self.offered.join(", "))?;
        }
        if self.held_back.is_empty() {
            return Ok(());
        }
        write!(f, " (held back: {})", self.held_back.join(", "))
    }
}

/// `belts` as they are in place, with what each member's tools came to by its name.
pub(crate) fn standing(belts: &Belts, members: &BTreeMap<String, &Standing>) -> Vec<Belt> {
    belts
        .iter()
        .map(|(name, entry)| {
            let named: Vec<String> = entry
                .add_ons
                .iter()
                .map(|add_on| add_on.name.clone())
                .chain(entry.mcp.keys().map(|server| format!("mcp {server}")))
                .collect();
            let mut belt = Belt {
                name: name.clone(),
                level: entry.level,
                offered: Vec::new(),
                held_back: Vec::new(),
                members: named.clone(),
            };
            for sorted in named.iter().filter_map(|member| members.get(member)) {
                let sorted = sorted.sorted();
                belt.offered.extend(sorted.offered);
                belt.held_back.extend(sorted.held_back);
            }
            belt.offered.sort();
            belt.held_back.sort();
            belt
        })
        .collect()
}

/// Whether `tool` is a name the belts account for though no tool goes by it now: held back
/// by a level, or a tool of a belt that is off.
pub(crate) fn accounts_for(belts: &Belts, standing: &[Belt], tool: &str) -> bool {
    standing
        .iter()
        .any(|belt| belt.held_back.iter().any(|held| held == tool))
        || belts
            .values()
            .any(|belt| belt.level == Level::None && belt.names(tool))
}
