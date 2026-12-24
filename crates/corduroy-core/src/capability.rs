//! What an add-on is allowed to do.
//!
//! A *capability* is the name of something the add-on host can do on an add-on's behalf, such
//! as `fs-read` or `kernel`. An add-on starts with none. The host hands each add-on a set of
//! [`Grants`]: the capabilities it may use, each narrowed by a [`Scope`] that says which
//! resources (paths, kernel names, topics) the capability reaches.
//!
//! The model follows Deno's permissions and Tauri's capabilities: nothing is ambient, a grant
//! names both the ability and its reach, and a `deny` entry always beats an `allow` entry.
//! A `deny` is also read more widely: its `*` crosses segments, where an `allow`'s does not.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::error::Error;
use core::fmt;

use crate::pattern::Pattern;

/// The capability whose resources are host names.
const HOSTS: &str = "http";

/// Which resources a granted capability reaches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scope {
    allow: Vec<Pattern>,
    deny: Vec<Pattern>,
    /// Scopes this one is narrowed to: a resource must be inside each of them as well.
    within: Vec<Self>,
}

impl Scope {
    /// A scope that reaches nothing until [`allow`](Self::allow) is called.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// A scope that reaches every resource.
    #[must_use]
    pub fn any() -> Self {
        Self::none().allow(Pattern::any())
    }

    /// A scope that reaches `root` and everything below it, for `/`-separated resources.
    #[must_use]
    pub fn subtree(root: &str) -> Self {
        Self::none().allow(format!("{}/**", root.trim_end_matches('/')))
    }

    /// Also reach resources matching `pattern`.
    #[must_use]
    pub fn allow(mut self, pattern: impl Into<Pattern>) -> Self {
        self.allow.push(pattern.into());
        self
    }

    /// Never reach resources matching `pattern`, whatever is allowed. Here a `*` matches
    /// across segments too, so `*.env` keeps out `/work/.env`: a `deny` errs on the side of
    /// refusing.
    #[must_use]
    pub fn deny(mut self, pattern: impl Into<Pattern>) -> Self {
        self.deny.push(pattern.into());
        self
    }

    /// Narrow this scope to what `outer` also reaches: the result never reaches further
    /// than either. This is how an add-on passes on part of a capability without passing
    /// on more than it holds.
    #[must_use]
    pub fn within(mut self, outer: &Self) -> Self {
        self.within.push(outer.clone());
        self
    }

    /// The scopes a resource must be inside each of, for it to be inside this one: this
    /// scope's own patterns, and those of every scope it was narrowed to. Each is without a
    /// narrowing of its own, so written down one by one they say all this scope does.
    #[must_use]
    pub fn flattened(&self) -> Vec<Self> {
        let own = Self {
            allow: self.allow.clone(),
            deny: self.deny.clone(),
            within: Vec::new(),
        };
        let mut all = Vec::from([own]);
        for scope in self.within.iter().flat_map(Self::flattened) {
            if !all.contains(&scope) {
                all.push(scope);
            }
        }
        all
    }

    /// Whether this scope reaches nothing at all: it allows no pattern.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.allow.is_empty()
    }

    /// The patterns this scope allows, before any narrowing.
    pub fn allowed(&self) -> impl Iterator<Item = &str> {
        self.allow.iter().map(Pattern::as_str)
    }

    /// The patterns this scope denies, before any narrowing.
    pub fn denied(&self) -> impl Iterator<Item = &str> {
        self.deny.iter().map(Pattern::as_str)
    }

    /// Whether `resource` is inside this scope.
    #[must_use]
    pub fn permits(&self, resource: &str) -> bool {
        self.allow.iter().any(|pattern| pattern.matches(resource))
            && !self.deny.iter().any(|pattern| pattern.denies(resource))
            && self.within.iter().all(|outer| outer.permits(resource))
    }

    /// Whether this scope, one over host names, permits `host` at `port`; `usual` where the
    /// port need not be named. It is what a secret that lists its host names is held to.
    #[must_use]
    pub fn permits_address(&self, host: &str, port: u16, usual: bool) -> bool {
        self.allow
            .iter()
            .any(|pattern| pattern.names(host, port, usual))
            && !self
                .deny
                .iter()
                .any(|pattern| pattern.denies_at(host, port))
            && self
                .within
                .iter()
                .all(|outer| outer.permits_address(host, port, usual))
    }

    /// Whether the host name `host` is inside this scope: as [`permits`](Self::permits), with
    /// the patterns read label by label ([`Pattern::matches_host`]).
    #[must_use]
    pub fn permits_host(&self, host: &str) -> bool {
        self.allow.iter().any(|pattern| pattern.matches_host(host))
            && !self.deny.iter().any(|pattern| pattern.denies(host))
            && self.within.iter().all(|outer| outer.permits_host(host))
    }

    /// Whether `part` of `whole` is inside this scope, for a resource written
    /// `whole:part`, as a method of a service is.
    ///
    /// A pattern that matches `whole` alone speaks for every part of it: allowing
    /// `sessions` reaches `sessions:start`, and denying `sessions` denies each of its
    /// methods. A pattern that matches `whole:part` reaches, or denies, that part only.
    #[must_use]
    pub fn permits_part(&self, whole: &str, part: &str) -> bool {
        let resource = format!("{whole}:{part}");
        let covers = |pattern: &Pattern| pattern.matches(whole) || pattern.matches(&resource);
        let denies = |pattern: &Pattern| pattern.denies(whole) || pattern.denies(&resource);
        self.allow.iter().any(covers)
            && !self.deny.iter().any(denies)
            && self
                .within
                .iter()
                .all(|outer| outer.permits_part(whole, part))
    }
}

/// The capabilities one add-on has been given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Grants {
    scopes: BTreeMap<String, Scope>,
}

impl Grants {
    /// No capabilities at all: the starting point for every add-on.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// Grant `capability` within `scope`, replacing any earlier grant of the same capability.
    #[must_use]
    pub fn grant(mut self, capability: impl Into<String>, scope: Scope) -> Self {
        self.scopes.insert(capability.into(), scope);
        self
    }

    /// The scope `capability` was granted in, if it was granted.
    #[must_use]
    pub fn scope(&self, capability: &str) -> Option<&Scope> {
        self.scopes.get(capability)
    }

    /// Whether `capability` was granted, in any scope.
    #[must_use]
    pub fn has(&self, capability: &str) -> bool {
        self.scopes.contains_key(capability)
    }

    /// Names of the granted capabilities, sorted.
    pub fn capabilities(&self) -> impl Iterator<Item = &str> {
        self.scopes.keys().map(String::as_str)
    }

    /// Why a grant cannot be read, if one cannot: a pattern in it is none, as its capability
    /// reads patterns ([`Pattern::flaw`], [`Pattern::host_flaw`]). An add-on host refuses an
    /// add-on given such a grant.
    #[must_use]
    pub fn flaw(&self) -> Option<String> {
        self.scopes.iter().find_map(|(capability, scope)| {
            scope
                .allow
                .iter()
                .chain(&scope.deny)
                .find_map(|pattern| flaw(capability, pattern))
                .map(|why| format!("its grant of `{capability}` cannot be read: {why}"))
        })
    }

    /// Check that `capability` was granted and that its scope reaches `resource`: a host name
    /// for `http`, read label by label.
    ///
    /// # Errors
    ///
    /// Returns [`Denied`] naming the capability and resource if either check fails.
    pub fn check(&self, capability: &str, resource: &str) -> Result<(), Denied> {
        let permitted = self.scopes.get(capability).is_some_and(|scope| {
            if capability == HOSTS {
                scope.permits_host(resource)
            } else {
                scope.permits(resource)
            }
        });
        if permitted {
            Ok(())
        } else {
            Err(Denied {
                capability: capability.to_owned(),
                resource: resource.to_owned(),
            })
        }
    }
}

impl Grants {
    /// Check that `capability` was granted and that its scope reaches `part` of `whole`,
    /// as [`Scope::permits_part`] reads it: a grant of `whole` reaches every part.
    ///
    /// # Errors
    ///
    /// Returns [`Denied`] naming the capability and `whole:part` if either check fails.
    pub fn check_part(&self, capability: &str, whole: &str, part: &str) -> Result<(), Denied> {
        let permitted = self
            .scopes
            .get(capability)
            .is_some_and(|scope| scope.permits_part(whole, part));
        if permitted {
            Ok(())
        } else {
            Err(Denied {
                capability: capability.to_owned(),
                resource: format!("{whole}:{part}"),
            })
        }
    }
}

/// What a session is held to, whichever plugin works for it: for each capability named here,
/// a scope that whatever is done for the session has to be inside *as well as* the plugin's
/// own grant.
///
/// It only takes away. A capability it does not name is not narrowed, where one [`Grants`]
/// does not name is refused: the two are read opposite ways, so they are two types.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionGrants {
    held: Grants,
}

impl SessionGrants {
    /// Nothing narrowed.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// Hold the session's use of `capability` to `scope`, and to what it was held to
    /// already.
    #[must_use]
    pub fn narrow(mut self, capability: impl Into<String>, scope: Scope) -> Self {
        let capability = capability.into();
        let scope = match self.held.scope(&capability) {
            Some(held) => scope.within(held),
            None => scope,
        };
        self.held = self.held.grant(capability, scope);
        self
    }

    /// These, and everything `outer` holds to besides: what a session started by one held to
    /// `outer` gets. It never reaches further than either.
    #[must_use]
    pub fn within(mut self, outer: &Self) -> Self {
        for (capability, scope) in outer.scopes() {
            self = self.narrow(capability, scope.clone());
        }
        self
    }

    /// What `capability` is narrowed to, if it is.
    #[must_use]
    pub fn scope(&self, capability: &str) -> Option<&Scope> {
        self.held.scope(capability)
    }

    /// Whether nothing is narrowed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.held.scopes.is_empty()
    }

    /// Each capability that is narrowed, by name, with what to.
    pub fn scopes(&self) -> impl Iterator<Item = (&str, &Scope)> {
        self.held
            .scopes
            .iter()
            .map(|(capability, scope)| (capability.as_str(), scope))
    }

    /// Why one of the patterns cannot be read, if one cannot ([`Grants::flaw`]).
    #[must_use]
    pub fn flaw(&self) -> Option<String> {
        self.held.flaw()
    }

    /// Check that the session may reach `resource` with `capability`.
    ///
    /// # Errors
    ///
    /// Returns [`Denied`] if `capability` is narrowed to a scope `resource` is outside of.
    pub fn check(&self, capability: &str, resource: &str) -> Result<(), Denied> {
        if self.held.has(capability) {
            self.held.check(capability, resource)
        } else {
            Ok(())
        }
    }

    /// Check that the session may reach `part` of `whole` with `capability`, as
    /// [`Grants::check_part`] reads it.
    ///
    /// # Errors
    ///
    /// Returns [`Denied`] if `capability` is narrowed to a scope that part is outside of.
    pub fn check_part(&self, capability: &str, whole: &str, part: &str) -> Result<(), Denied> {
        if self.held.has(capability) {
            self.held.check_part(capability, whole, part)
        } else {
            Ok(())
        }
    }
}

/// Why `pattern` cannot be one of a grant of `capability`, if it cannot.
#[must_use]
pub fn flaw(capability: &str, pattern: &Pattern) -> Option<String> {
    if capability == HOSTS {
        pattern.host_flaw()
    } else {
        pattern.flaw()
    }
}

/// Whether a grant of `capability` to `given` reaches all that one to `wanted` does.
#[must_use]
pub fn covers(capability: &str, given: &Pattern, wanted: &Pattern) -> bool {
    if capability == HOSTS {
        given.covers_host(wanted)
    } else {
        given.covers(wanted)
    }
}

/// A capability check that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Denied {
    /// The capability that was needed.
    pub capability: String,
    /// The resource the add-on tried to reach.
    pub resource: String,
}

impl fmt::Display for Denied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "capability `{}` does not cover `{}`",
            self.capability, self.resource
        )
    }
}

impl Error for Denied {}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn nothing_is_granted_by_default() {
        let grants = Grants::none();

        assert!(!grants.has("fs-read"));
        assert!(grants.check("fs-read", "/etc/passwd").is_err());
    }

    #[test]
    fn a_grant_reaches_only_its_scope() {
        let grants = Grants::none().grant("fs-read", Scope::subtree("/work/"));

        assert!(grants.check("fs-read", "/work").is_ok());
        assert!(grants.check("fs-read", "/work/src/lib.rs").is_ok());
        assert!(grants.check("fs-read", "/workshop/x").is_err());
        assert!(grants.check("fs-write", "/work/src/lib.rs").is_err());
    }

    #[test]
    fn a_scope_within_another_reaches_only_what_both_reach() {
        let outer = Scope::subtree("/work").deny("*.env");
        let wide = Scope::any().within(&outer);
        let narrow = Scope::subtree("/work/out").within(&outer);

        assert!(wide.permits("/work/a.rs"));
        assert!(!wide.permits("/etc/passwd"));
        assert!(!wide.permits("/work/.env"));
        assert!(narrow.permits("/work/out/b"));
        assert!(!narrow.permits("/work/a.rs"));
        assert!(Scope::none().is_empty() && !Scope::any().is_empty());
        assert_eq!(outer.denied().collect::<Vec<_>>(), ["*.env"]);
        assert_eq!(
            Scope::subtree("/w").allowed().collect::<Vec<_>>(),
            ["/w/**"]
        );
        assert!(Scope::subtree("/").permits("/") && Scope::subtree("/").permits("/a/b"));
    }

    #[test]
    fn a_host_name_is_read_by_label_and_a_path_by_segment() {
        let grants = Grants::none()
            .grant(
                "http",
                Scope::none()
                    .allow("*.example.org")
                    .deny("*.eu.example.org"),
            )
            .grant("fs-read", Scope::none().allow("/w/*"));

        assert!(grants.check("http", "api.example.org").is_ok());
        assert!(grants.check("http", "a.b.example.org").is_err());
        assert!(grants.check("fs-read", "/w/a.b.c").is_ok());
        assert!(grants.check("fs-read", "/w/a/b").is_err());
        assert_eq!(grants.flaw(), None);
        let odd = grants.grant("http", Scope::any().deny("*example.org"));
        assert!(odd.flaw().is_some_and(|why| why.contains("`http`")));
    }

    #[test]
    fn a_deny_written_with_one_star_keeps_out_the_whole_tree() {
        let scope = Scope::subtree("/w").deny("/w/.git/*");

        assert!(scope.permits("/w/src/main.rs"));
        assert!(!scope.permits("/w/.git/hooks/pre-commit"));
        // Passed on, it is kept to by what was loaded.
        assert!(
            !Scope::any()
                .within(&scope)
                .permits("/w/.git/hooks/pre-commit")
        );
    }

    #[test]
    fn a_grant_of_the_whole_reaches_every_part_and_one_of_a_part_only_that() {
        let whole = Scope::none().allow("sessions");
        let one = Scope::none().allow("sessions:start");
        let but_one = Scope::none().allow("sessions").deny("sessions:signal");

        assert!(whole.permits_part("sessions", "start"));
        assert!(whole.permits_part("sessions", "signal"));
        assert!(!whole.permits_part("compaction", "due"));
        assert!(one.permits_part("sessions", "start"));
        assert!(!one.permits_part("sessions", "signal"));
        assert!(but_one.permits_part("sessions", "start"));
        assert!(!but_one.permits_part("sessions", "signal"));
        // Denying the whole denies each part, whatever is allowed.
        assert!(
            !Scope::any()
                .deny("sessions")
                .permits_part("sessions", "start")
        );
        // The same grant, written three ways.
        for pattern in ["sessions", "sessions:*", "*"] {
            assert!(
                Scope::none()
                    .allow(pattern)
                    .permits_part("sessions", "start")
            );
        }
    }

    #[test]
    fn a_part_passed_on_is_within_what_its_loader_holds() {
        let loader = Scope::none().allow("sessions:start");
        let child = Scope::none().allow("sessions").within(&loader);
        let grants = Grants::none().grant("service", child);

        assert!(grants.check_part("service", "sessions", "start").is_ok());
        assert_eq!(
            grants
                .check_part("service", "sessions", "signal")
                .unwrap_err()
                .to_string(),
            "capability `service` does not cover `sessions:signal`"
        );
        assert!(
            Grants::none()
                .check_part("service", "sessions", "start")
                .is_err()
        );
    }

    #[test]
    fn a_session_is_held_only_to_what_is_named_and_a_child_to_both() {
        let parent =
            SessionGrants::none().narrow("fs-read", Scope::subtree("/w").deny("/w/.git/**"));
        assert!(parent.check("fs-read", "/w/a.rs").is_ok());
        assert!(parent.check("fs-read", "/etc/passwd").is_err());
        // Not named, so not narrowed: the plugin's own grant is what holds it.
        assert!(parent.check("http", "example.org").is_ok());
        assert!(parent.check_part("service", "sessions", "start").is_ok());

        let child = SessionGrants::none()
            .narrow("fs-read", Scope::any())
            .narrow("tools", Scope::none().allow("read"))
            .within(&parent);
        assert!(child.check("fs-read", "/w/a.rs").is_ok());
        assert!(child.check("fs-read", "/w/.git/config").is_err());
        assert!(child.check("fs-read", "/etc/passwd").is_err());
        assert!(child.check("tools", "bash").is_err());
        assert!(SessionGrants::none().is_empty() && !child.is_empty());
        // A child that names nothing is held as its parent is.
        assert_eq!(SessionGrants::none().within(&parent), parent);
    }

    #[test]
    fn a_scope_written_down_flat_says_all_it_did() {
        let inner = Scope::subtree("/w").deny("*.env");
        let scope = Scope::any().within(&Scope::subtree("/w/src").within(&inner));
        let flat = scope.flattened();
        assert_eq!(flat.len(), 3);
        for path in ["/w/src/a.rs", "/w/src/.env", "/w/tests/a.rs", "/etc/passwd"] {
            let each = flat.iter().all(|part| part.permits(path));
            assert_eq!(each, scope.permits(path), "{path}");
        }
    }

    #[test]
    fn deny_beats_allow() {
        let scope = Scope::any().deny("*.env");

        assert!(scope.permits("/work/readme.md"));
        assert!(!scope.permits("/work/.env"));
        assert!(!Scope::none().permits("anything"));
    }

    #[test]
    fn denial_names_capability_and_resource() {
        let denied = Grants::none().check("kernel", "shell").unwrap_err();

        assert_eq!(
            denied.to_string(),
            "capability `kernel` does not cover `shell`"
        );
        assert_eq!(
            Grants::none()
                .grant("b", Scope::any())
                .grant("a", Scope::any())
                .capabilities()
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
    }
}
