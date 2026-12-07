//! How an add-on host is plugged in: the [`AddOnHost`] trait.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use crate::capability::Grants;
use crate::context::Plugin;

/// An extension that loads add-ons: code the person did not compile in, held to the
/// contract of [`crate::add_on`] and sandboxed however the add-on host can.
///
/// What it returns is a [`Plugin`] the host plugs in, or an add-on's loader asks the plugin
/// tree for. It holds the add-on to its grants from then on: every call it makes is checked
/// against them, and it never starts if it needs a capability it was not granted.
pub trait AddOnHost: Send + Sync {
    /// Load the add-on `load` describes, with its grants, ready to be plugged in. Nothing of
    /// it runs yet: it starts when the plugin tree applies it.
    ///
    /// # Errors
    ///
    /// Why it cannot be loaded: the code is not there, is not of this add-on host's form, or
    /// was built for a contract this add-on host does not keep.
    fn load(&self, load: Load) -> Result<Loaded, String>;
}

/// What an add-on host is asked to load: the add-on's code and everything an agent file
/// entry says of it.
#[derive(Clone)]
#[non_exhaustive]
pub struct Load {
    /// The name it is loaded under, which its tools, events and `state` go by.
    pub name: String,
    /// Where its code is.
    pub path: PathBuf,
    /// Passed to the add-on when it starts, as JSON text. `{}` unless given.
    pub config: String,
    /// What it may do.
    pub grants: Grants,
    /// The bare names some of its tools go by, by the tool's own name; every other tool is
    /// `<add-on>__<tool>`.
    pub bare: BTreeMap<String, String>,
    /// How long its calls out (`llm`, `http`) wait, where that is not the add-on host's own
    /// time.
    pub wait: Option<Duration>,
    /// The decision points it was declared to guard, where an add-on host holds an add-on to
    /// that: one that answers for a point not listed is refused as it starts
    /// ([`undeclared`](super::undeclared)). `None` says nothing, and an add-on host that does
    /// not hold guards ignores it.
    ///
    /// **A prototype** of D13 and H19 in `docs/open-questions.md` (X39 in
    /// `docs/prototypes.md`): where a guard is said, and how a loader passes it on, are not
    /// settled.
    pub guards: Option<Vec<String>>,
    /// The add-ons whose loads led to this one, top first, each as `plugin:<name>`: empty
    /// for one the host loaded. A prototype too (X39), which the `add-on/load` request
    /// shows a gate as `loaders`.
    pub loaders: Vec<String>,
}

impl fmt::Debug for Load {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Load")
            .field("name", &self.name)
            .field("path", &self.path)
            .field("grants", &self.grants)
            .field("guards", &self.guards)
            .field("loaders", &self.loaders)
            .finish_non_exhaustive()
    }
}

impl Load {
    /// The add-on at `path`, loaded under `name`, with no grants and no configuration.
    #[must_use]
    pub fn new(name: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            path: path.into(),
            config: "{}".to_owned(),
            grants: Grants::none(),
            bare: BTreeMap::new(),
            wait: None,
            guards: None,
            loaders: Vec::new(),
        }
    }

    /// With `config`, as JSON text.
    #[must_use]
    pub fn config(mut self, config: impl Into<String>) -> Self {
        self.config = config.into();
        self
    }

    /// With `grants` in place of what was granted so far.
    #[must_use]
    pub fn grants(mut self, grants: Grants) -> Self {
        self.grants = grants;
        self
    }

    /// With the bare names `bare`, each pair a tool's own name and the name it goes by.
    #[must_use]
    pub fn bare(mut self, bare: BTreeMap<String, String>) -> Self {
        self.bare = bare;
        self
    }

    /// Waiting `wait` on calls out.
    #[must_use]
    pub const fn wait(mut self, wait: Duration) -> Self {
        self.wait = Some(wait);
        self
    }

    /// Declared to guard `points` and no others, where the add-on host holds guards. A
    /// prototype (X39).
    #[must_use]
    pub fn guards(mut self, points: Vec<String>) -> Self {
        self.guards = Some(points);
        self
    }

    /// Loaded through the loads of `loaders`, top first. A prototype (X39).
    #[must_use]
    pub fn loaders(mut self, loaders: Vec<String>) -> Self {
        self.loaders = loaders;
        self
    }
}

/// An add-on an add-on host loaded, not yet plugged in.
#[non_exhaustive]
pub struct Loaded {
    /// The add-on, as a plugin.
    pub plugin: Box<dyn Plugin>,
    /// The capabilities its code asks for, and so must be granted before it can start.
    pub requires: Vec<String>,
    /// The SHA-256 of its code, in lowercase hex: what a gate deciding whether to load it is
    /// shown.
    pub hash: String,
}

impl fmt::Debug for Loaded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Loaded")
            .field("name", &self.plugin.name())
            .field("requires", &self.requires)
            .field("hash", &self.hash)
            .finish()
    }
}

impl Loaded {
    /// `plugin`, which asks for the capabilities `requires`, from code whose SHA-256 is `hash`.
    #[must_use]
    pub fn new(plugin: Box<dyn Plugin>, requires: Vec<String>, hash: impl Into<String>) -> Self {
        Self {
            plugin,
            requires,
            hash: hash.into(),
        }
    }
}

/// Run `work` on a thread of its own and wait for it a little longer than `wait`.
///
/// `wait` is the bound `work` was given, so its own timeout error comes back if it honours
/// it. `None` if it did not finish by then; the thread is left to end on its own. This is how
/// an add-on host keeps a call out (`llm`, `http`) bounded whether or not what serves it
/// honours the bound.
pub fn bounded<T: Send + 'static>(
    wait: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (done, finished) = mpsc::channel();
    thread::spawn(move || drop(done.send(work())));
    finished
        .recv_timeout(wait.saturating_add(Duration::from_secs(1)))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_is_bounded_whatever_the_work_does() {
        let slow = bounded(Duration::from_millis(1), || {
            thread::sleep(Duration::from_secs(5));
        });
        assert!(slow.is_none());
        assert_eq!(bounded(Duration::from_secs(1), || 7), Some(7));
    }
}
