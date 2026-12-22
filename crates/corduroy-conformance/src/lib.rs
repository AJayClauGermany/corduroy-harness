//! Checks for what someone else writes against the core's traits.
//!
//! **A prototype** (A12 in `docs/open-questions.md`; `docs/prototypes.md`, X12, says what it
//! found). A store for the log, an HTTP client, a kernel and an add-on host each have rules
//! to keep, which the traits' documentation states and nothing checks: a store reads back
//! what was committed and numbers on from it, a client follows no redirect, a kernel ends
//! its cell when the run is stopped, an add-on host refuses a call beyond the grant. The
//! check of an add-on host is F7's, decided: it comes before a second add-on host. This crate is one form of the checks: a function for each
//! trait, handed the implementation, which returns every rule it found [`Broken`]. Nothing
//! here is promised: not the names, not the rules' wording, not which traits have a check.
//!
//! | Trait | Check | Handed |
//! | --- | --- | --- |
//! | [`Log`](corduroy_core::Log) | [`log::check`] | how to open a store that holds nothing, as a stream |
//! | [`HttpClient`](corduroy_backends::HttpClient) | [`http::check`] | the client |
//! | [`Kernel`](corduroy_backends::Kernel) | [`kernel::check`] | the kernel, and cells in its language |
//! | [`AddOnHost`](corduroy_add_on::AddOnHost) | [`add_on::check`] | the add-on host, a probe in its form, and a directory to write in |
//!
//! Each check is ordinary code with no test framework in it, so it runs in a test of the
//! implementer's own:
//!
//! ```
//! # let path = std::env::temp_dir().join(format!("corduroy-conformance-doc-{}", std::process::id()));
//! use corduroy_core::{Event, EventStream, Log, LogError};
//! use std::sync::{Arc, Mutex};
//!
//! /// A store that keeps its commits in memory.
//! #[derive(Clone, Default)]
//! struct Memory(Arc<Mutex<Vec<Event>>>);
//!
//! impl Log for Memory {
//!     fn commit(&mut self, batch: &[Event]) -> Result<(), LogError> {
//!         self.0.lock().map_err(|_| LogError::new("poisoned"))?.extend_from_slice(batch);
//!         Ok(())
//!     }
//! }
//!
//! let broken = corduroy_conformance::log::check(|| {
//!     let store = Memory::default();
//!     move || {
//!         let held = store.0.lock().map_err(|_| LogError::new("poisoned"))?.clone();
//!         Ok(EventStream::load(held).with_log(store.clone()))
//!     }
//! });
//! // It keeps every rule but one: nothing stops a second writer.
//! let rules: Vec<&str> = broken.iter().map(|broken| broken.rule).collect();
//! assert_eq!(rules, [corduroy_conformance::log::ONE_WRITER]);
//! ```

use std::fmt;

pub mod add_on;
pub mod http;
pub mod kernel;
pub mod log;

/// A rule an implementation did not keep, and what was found instead.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Broken {
    /// The rule, as one of the constants of the check's module.
    pub rule: &'static str,
    /// What the check saw.
    pub found: String,
}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.rule, self.found)
    }
}

/// Note `rule` as broken if its check `ended` with what it found.
fn note(broken: &mut Vec<Broken>, rule: &'static str, ended: Result<(), String>) {
    if let Err(found) = ended {
        broken.push(Broken { rule, found });
    }
}

/// `Ok` if `kept`, and otherwise what was found.
fn hold(kept: bool, found: impl FnOnce() -> String) -> Result<(), String> {
    if kept { Ok(()) } else { Err(found()) }
}
