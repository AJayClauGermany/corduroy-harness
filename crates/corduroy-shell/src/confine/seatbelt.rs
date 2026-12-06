//! Confinement on macOS, by Seatbelt: the shell is started through `sandbox-exec` with a
//! profile that denies everything and then allows the files and the one port listed.
//!
//! `sandbox-exec` is deprecated and still works. Unlike Landlock, a profile can refuse a
//! file inside a folder it allows, so the paths that are read only are held here.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Where `sandbox-exec` is.
pub(super) const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// What a profile holds a shell to.
#[derive(Debug, Clone)]
pub(super) struct Rules {
    pub(super) read: Vec<PathBuf>,
    pub(super) write: Vec<PathBuf>,
    pub(super) files: Vec<PathBuf>,
    /// Paths read and not written, even inside a folder that is written.
    pub(super) read_only: Vec<PathBuf>,
    pub(super) port: Option<u16>,
}

/// Whether `sandbox-exec` is there.
pub(super) fn support() -> bool {
    Path::new(SANDBOX_EXEC).exists()
}

/// The profile for `rules`. Writing to a `String` cannot fail.
pub(super) fn profile(rules: &Rules) -> String {
    let mut profile = String::from(
        "(version 1)\n(deny default)\n\
         (allow process-fork process-exec signal sysctl-read mach-lookup ipc-posix-shm)\n\
         (allow file-read-metadata)\n(allow file-read* (literal \"/\"))\n",
    );
    let each = |paths: &[PathBuf], form: &str| -> String {
        paths.iter().fold(String::new(), |mut said, path| {
            write!(said, " ({form} \"{}\")", quoted(&real(path))).unwrap_or_default();
            said
        })
    };
    writeln!(
        profile,
        "(allow file-read*{})",
        each(&rules.read, "subpath")
    )
    .unwrap_or_default();
    writeln!(
        profile,
        "(allow file-read* file-write*{}{})",
        each(&rules.write, "subpath"),
        each(&rules.files, "literal")
    )
    .unwrap_or_default();
    if !rules.read_only.is_empty() {
        writeln!(
            profile,
            "(deny file-write*{})",
            each(&rules.read_only, "subpath")
        )
        .unwrap_or_default();
    }
    if let Some(port) = rules.port {
        writeln!(
            profile,
            "(allow network-outbound (remote ip \"localhost:{port}\"))"
        )
        .unwrap_or_default();
    }
    profile
}

/// `path` as the system names it, with its links followed (`/tmp` is `/private/tmp`), where
/// it can be; as it is written otherwise.
fn real(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_owned())
        .to_string_lossy()
        .into_owned()
}

/// `text` as a string of the profile's language.
fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}
