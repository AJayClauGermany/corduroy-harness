//! What a session is started with, beside its name and its task: the loop that takes its
//! steps, the text its system prompt starts with, what it is held to and its limits.
//!
//! A [`Setup`] is written into the session's `session/start` under `with`, as values and not
//! as a name for them, so a session picked up after its agent file changed runs as it
//! started. Nothing of it changes while the session lives. What it leaves out is as the
//! agent is configured, and a `session/start` without `with`, as every one was before there
//! was any, leaves out everything.
//!
//! ```json
//! {"loop": "test-first", "instructions": "You write tests.",
//!  "grants": {"fs-read": ["/w/tests/**"], "tools": {"allow": ["read"], "deny": []}},
//!  "limits": {"turns": 12}}
//! ```
//!
//! That is how whoever starts a session writes it. In the log each capability has a list of
//! scopes that must *all* allow a resource, the session's own first and then those of the
//! sessions above it, so taking one of those out of the log never widens the session.
//!
//! The model is the fifth thing a session is to be started with, and is not built.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use corduroy_core::{Scope, SessionGrants};
use serde_json::{Map, Value, json};

/// What a session is started with. See [the module](self).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Setup {
    /// The name in [`Loops`](crate::Loops) of the loop that takes its steps; the harness's
    /// own where it is `None`.
    pub looping: Option<String>,
    /// The text its system prompt starts with, in place of the agent's. Plugins' prompt
    /// parts follow it.
    pub instructions: Option<String>,
    /// What it is held to, whichever plugin works for it.
    pub grants: Arc<SessionGrants>,
    /// How many times its model may answer in a run, held to the harness's own limit.
    pub turns: Option<u32>,
}

impl Setup {
    /// Nothing said: a session as the agent is configured.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Take its steps with the loop registered as `name`.
    #[must_use]
    pub fn with_loop(mut self, name: impl Into<String>) -> Self {
        self.looping = Some(name.into());
        self
    }

    /// Start its system prompt with `text` in place of the agent's.
    #[must_use]
    pub fn with_instructions(mut self, text: impl Into<String>) -> Self {
        self.instructions = Some(text.into());
        self
    }

    /// Hold it to `scope` in `capability`, besides what it was held to already.
    #[must_use]
    pub fn narrowed(mut self, capability: impl Into<String>, scope: Scope) -> Self {
        let held = Arc::unwrap_or_clone(self.grants);
        self.grants = Arc::new(held.narrow(capability, scope));
        self
    }

    /// End a run of it after this many model turns.
    #[must_use]
    pub const fn with_turns(mut self, turns: u32) -> Self {
        self.turns = Some(turns);
        self
    }

    /// This, for a session started by one that is held to `outer`: narrowed in all that one
    /// is.
    #[must_use]
    pub(crate) fn within(mut self, outer: &SessionGrants) -> Self {
        if !outer.is_empty() {
            self.grants = Arc::new(Arc::unwrap_or_clone(self.grants).within(outer));
        }
        self
    }

    /// Whether nothing is said, and so nothing recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.looping.is_none()
            && self.instructions.is_none()
            && self.grants.is_empty()
            && self.turns.is_none()
    }

    /// Why a session cannot be started with this, if it cannot: a pattern that cannot be
    /// read, or one for files that is not a whole path. No session has a directory a
    /// relative one could be read against, and one that is never met would hold nothing back
    /// where it denies.
    #[must_use]
    pub fn flaw(&self) -> Option<String> {
        if let Some(flaw) = self.grants.flaw() {
            return Some(flaw);
        }
        let mut files = self
            .grants
            .scopes()
            .filter(|(capability, _)| capability.starts_with("fs-"));
        files.find_map(|(capability, scope)| {
            let relative = scope.flattened().iter().find_map(relative)?;
            Some(format!(
                "`{relative}` of `{capability}` is not a whole path: a session is held to paths \
                 from the root, such as `/work/tests/**`"
            ))
        })
    }

    /// This as `with` in a `session/start` holds it.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut with = Map::new();
        if let Some(name) = &self.looping {
            with.insert("loop".to_owned(), json!(name));
        }
        if let Some(text) = &self.instructions {
            with.insert("instructions".to_owned(), json!(text));
        }
        if !self.grants.is_empty() {
            let grants: Map<String, Value> = self
                .grants
                .scopes()
                .map(|(capability, scope)| {
                    let scopes: Value = scope.flattened().iter().map(written).collect();
                    (capability.to_owned(), scopes)
                })
                .collect();
            with.insert("grants".to_owned(), Value::Object(grants));
        }
        if let Some(turns) = self.turns {
            with.insert("limits".to_owned(), json!({ "turns": turns }));
        }
        Value::Object(with)
    }

    /// Read `with`, as whoever starts a session writes it or as the log holds it.
    ///
    /// # Errors
    ///
    /// Says what cannot be read, a key this version does not know included: what a session
    /// was to be held to is never passed over in silence.
    pub fn read(with: &Value) -> Result<Self, String> {
        let mut setup = Self::new();
        for (key, value) in fields("with", with)? {
            match key.as_str() {
                "loop" => setup.looping = Some(text(key, value)?),
                "instructions" => setup.instructions = Some(text(key, value)?),
                "grants" => setup.grants = Arc::new(grants_of(fields(key, value)?)?),
                "limits" => setup.turns = turns_of(fields(key, value)?)?,
                other => return Err(format!("a session is not started with a `{other}`")),
            }
        }
        Ok(setup)
    }
}

/// What `held`, an object with a key for each capability, holds a session to.
fn grants_of(held: &Map<String, Value>) -> Result<SessionGrants, String> {
    let mut grants = SessionGrants::none();
    for (capability, scopes) in held {
        // The last first: the one narrowed to last is the session's own.
        for scope in scopes_of(capability, scopes)?.into_iter().rev() {
            grants = grants.narrow(capability, scope);
        }
    }
    Ok(grants)
}

/// The limit of turns among `limits`, if it is there, which is the one limit there is.
fn turns_of(limits: &Map<String, Value>) -> Result<Option<u32>, String> {
    if let Some(other) = limits.keys().find(|limit| *limit != "turns") {
        return Err(format!("a session has no limit `{other}`"));
    }
    let whole = |turns: &Value| {
        turns
            .as_u64()
            .and_then(|turns| u32::try_from(turns).ok())
            .ok_or_else(|| "`turns` is a whole number".to_owned())
    };
    limits.get("turns").map(whole).transpose()
}

/// The first pattern of `scope` for files that is not a whole path.
fn relative(scope: &Scope) -> Option<String> {
    let mut patterns = scope.allowed().chain(scope.denied());
    patterns
        .find(|pattern| !whole_path(pattern))
        .map(str::to_owned)
}

/// Whether `pattern` can match a path from the root on: it begins with one, or with a `*`.
fn whole_path(pattern: &str) -> bool {
    let drive = || {
        let mut start = pattern.chars();
        start
            .next()
            .is_some_and(|letter| letter.is_ascii_alphabetic())
            && start.next() == Some(':')
            && start.next() == Some('/')
    };
    pattern.starts_with('/') || pattern.starts_with('*') || drive()
}

/// One scope, without what it was narrowed to.
fn written(scope: &Scope) -> Value {
    let allow: Value = scope.allowed().collect();
    let deny: Value = scope.denied().collect();
    json!({ "allow": allow, "deny": deny })
}

fn fields<'a>(name: &str, value: &'a Value) -> Result<&'a Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| format!("`{name}` is an object"))
}

fn text(name: &str, value: &Value) -> Result<String, String> {
    value
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("`{name}` is a text"))
}

/// The scopes `value` holds `capability` to: a list of patterns or one `{"allow", "deny"}`,
/// as a person writes a grant, or a list of those, each of which must allow.
fn scopes_of(capability: &str, value: &Value) -> Result<Vec<Scope>, String> {
    match value {
        Value::Array(scopes) if scopes.first().is_some_and(Value::is_object) => {
            scopes.iter().map(|one| scope_of(capability, one)).collect()
        }
        other => scope_of(capability, other).map(|scope| [scope].into()),
    }
}

fn scope_of(capability: &str, value: &Value) -> Result<Scope, String> {
    let patterns = |value: &Value| -> Result<Vec<String>, String> {
        value
            .as_array()
            .and_then(|patterns| {
                patterns
                    .iter()
                    .map(|pattern| pattern.as_str().map(str::to_owned))
                    .collect()
            })
            .ok_or_else(|| format!("`{capability}` is held to a list of patterns"))
    };
    if value.is_array() {
        return Ok(patterns(value)?
            .into_iter()
            .fold(Scope::none(), Scope::allow));
    }
    let mut scope = Scope::none();
    let mut said = false;
    for (key, value) in fields(capability, value)? {
        scope = match key.as_str() {
            "allow" => {
                said = true;
                patterns(value)?.into_iter().fold(scope, Scope::allow)
            }
            "deny" => patterns(value)?.into_iter().fold(scope, Scope::deny),
            other => return Err(format!("`{capability}` has no `{other}`")),
        };
    }
    // Only a `deny`: all the starter holds, but for that.
    Ok(if said { scope } else { scope.allow("*") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_session_is_started_with_is_read_back_from_the_log() {
        let parent = Setup::new().narrowed("fs-read", Scope::none().allow("/w/**"));
        let asked = json!({
            "loop": "test-first",
            "instructions": "You write tests.",
            "grants": {"fs-read": ["/w/tests/**"], "tools": {"deny": ["bash"]}},
            "limits": {"turns": 12},
        });
        let setup = Setup::read(&asked).unwrap().within(&parent.grants);
        assert_eq!(setup.flaw(), None);
        let written = setup.to_value();
        assert_eq!(written["grants"]["fs-read"].as_array().unwrap().len(), 2);

        let back = Setup::read(&written).unwrap();
        assert_eq!(back.to_value(), written);
        assert_eq!(
            (back.turns, back.looping.as_deref()),
            (Some(12), Some("test-first"))
        );
        for (capability, resource, allowed) in [
            ("fs-read", "/w/tests/a.rs", true),
            ("fs-read", "/w/src/a.rs", false),
            ("tools", "read", true),
            ("tools", "bash", false),
            ("http", "example.org", true),
        ] {
            for held in [&setup.grants, &back.grants] {
                assert_eq!(
                    held.check(capability, resource).is_ok(),
                    allowed,
                    "{resource}"
                );
            }
        }
        assert!(Setup::read(&json!({})).unwrap().is_empty());
    }

    #[test]
    fn what_cannot_be_read_or_held_to_is_said() {
        for unread in [
            json!({"model": "a/b"}),
            json!({"limits": {"hours": 1}}),
            json!({"limits": {"turns": -1}}),
            json!({"grants": {"fs-read": "/w/**"}}),
            json!({"grants": {"fs-read": {"only": []}}}),
            json!({"loop": ""}),
            json!([]),
        ] {
            assert!(Setup::read(&unread).is_err(), "{unread}");
        }
        for relative in [json!(["tests/**"]), json!({"deny": ["src/**"]})] {
            let setup = Setup::read(&json!({"grants": {"fs-read": relative}})).unwrap();
            assert!(setup.flaw().unwrap().contains("not a whole path"));
        }
        // No pattern at all is nothing at all, and not everything.
        let none = Setup::read(&json!({"grants": {"tools": []}})).unwrap();
        assert!(none.grants.check("tools", "read").is_err());
    }
}
