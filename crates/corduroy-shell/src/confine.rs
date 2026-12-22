//! A confined shell: one the operating system holds to the files and host names listed for
//! it, as an add-on is held to its grants.
//!
//! **The proof the freeze waits on, built** (decided 6 December 2026: "What is safe by
//! default" in `docs/design.md`; findings in `docs/prototypes.md`, X29). On Linux it is
//! Landlock, from Linux 6.2 for files and 6.7 for connections; on macOS it is Seatbelt,
//! through `sandbox-exec`. Elsewhere a confined shell does not start.
//!
//! - *Files.* What is listed is read beneath, or read and written beneath, and nothing
//!   else; the system's program and library folders are read as well, without which no
//!   command runs.
//! - *Host names.* The operating system holds a connection to a port, not to a name. So the
//!   shell may connect to one port of loopback, where a proxy of the kernel's connects it on
//!   only for a host name the list allows, and is told of the proxy through the variables
//!   programs read for one (`HTTPS_PROXY` and the rest). A program that ignores them reaches
//!   nothing.
//! - *No silent downgrade.* Where the system cannot hold what is listed, the shell does not
//!   start, and the error says why and what to change. The one exception is the person's
//!   to make: a network said to go unconfined where it cannot be held (Linux 6.2 to 6.6),
//!   which [`Confined::unheld`] then says, every time.
//! - *What is read only.* Paths the shell is not to write even inside a folder it writes
//!   (the agent file, the log) are held by Seatbelt. Landlock cannot refuse a path inside a
//!   folder it allows, so on Linux they are not held, and [`Confined::unheld`] says so.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};

use corduroy_backends::KernelError;

#[cfg(target_os = "linux")]
mod landlock;
mod proxy;
#[cfg(target_os = "macos")]
mod seatbelt;

use proxy::Proxy;

/// The folders every confined shell reads, without which no command runs.
#[cfg(target_os = "linux")]
const SYSTEM: &[&str] = &[
    "/bin", "/sbin", "/usr", "/lib", "/lib32", "/lib64", "/etc", "/proc", "/dev",
];

/// The folders every confined shell reads, without which no command runs.
#[cfg(target_os = "macos")]
const SYSTEM: &[&str] = &[
    "/bin",
    "/sbin",
    "/usr",
    "/System",
    "/Library",
    "/private/etc",
    "/private/var/db",
    // Which shell `/bin/sh` runs.
    "/private/var/select",
    // Where Homebrew puts programs on Apple silicon.
    "/opt/homebrew",
    "/dev",
];

/// The files every confined shell reads and writes.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const DEVICES: &[&str] = &["/dev/null", "/dev/zero", "/dev/tty"];

/// What a confined shell is given: the files it reads and writes, the paths it only reads,
/// and the host names it reaches. Nothing by default.
#[derive(Debug, Clone, Default)]
pub struct Confinement {
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
    read_only: Vec<PathBuf>,
    hosts: Vec<String>,
    unconfined_network: bool,
    temporary: bool,
}

impl Confinement {
    /// A confinement that gives nothing but the system's own folders.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Let the shell read beneath `folder`, and run what is there.
    #[must_use]
    pub fn reading(mut self, folder: impl Into<PathBuf>) -> Self {
        self.read.push(folder.into());
        self
    }

    /// Let the shell read and write beneath `folder`.
    #[must_use]
    pub fn writing(mut self, folder: impl Into<PathBuf>) -> Self {
        self.write.push(folder.into());
        self
    }

    /// Let the shell read `path` and not write it, even inside a folder it writes: the
    /// agent file, the log. Held where the system can hold it, and said where it cannot.
    #[must_use]
    pub fn read_only(mut self, path: impl Into<PathBuf>) -> Self {
        self.read_only.push(path.into());
        self
    }

    /// Let the shell reach `host`: a host name, or a pattern over them as an `http` grant's
    /// are (`*.example.org`).
    #[must_use]
    pub fn reaching(mut self, host: impl Into<String>) -> Self {
        self.hosts.push(host.into());
        self
    }

    /// Where the system cannot hold the shell's connections (Linux 6.2 to 6.6), start it all
    /// the same, with its network unconfined. The person's choice alone; what is returned
    /// then says so every time ([`Confined::unheld`]).
    #[must_use]
    pub const fn network_unconfined_where_unheld(mut self, allowed: bool) -> Self {
        self.unconfined_network = allowed;
        self
    }

    /// Give the shell a temporary folder of its own, which it writes, named to it by
    /// `TMPDIR` (and `TMP`, `TEMP`), since the system's own is not given. Made fresh when
    /// prepared, and removed with what was prepared.
    #[must_use]
    pub const fn with_temporary_folder(mut self) -> Self {
        self.temporary = true;
        self
    }

    /// Make ready to start shells held to this: find what the system can hold, and start the
    /// proxy for host names.
    ///
    /// # Errors
    ///
    /// Returns [`KernelError::Unavailable`] where the system cannot hold what is listed (it
    /// says what is missing, and what to change), or the proxy cannot be started.
    pub fn prepare(&self) -> Result<Confined, KernelError> {
        let proxy = Proxy::start(self.hosts.clone())
            .map_err(|error| unavailable(&format!("its proxy could not start: {error}")))?;
        let temporary = self
            .temporary
            .then(Temporary::make)
            .transpose()
            .map_err(|error| {
                unavailable(&format!("its temporary folder could not be made: {error}"))
            })?;
        let mut given = self.clone();
        if let Some(temporary) = &temporary {
            given.write.push(temporary.0.clone());
        }
        let mut unheld = Vec::new();
        let how = given.how(&proxy, &mut unheld)?;
        Ok(Confined {
            how,
            proxy,
            unheld,
            temporary,
        })
    }

    /// The folders it reads, the system's first.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn reads(&self) -> Vec<PathBuf> {
        SYSTEM
            .iter()
            .map(PathBuf::from)
            .chain(self.read.iter().cloned())
            .collect()
    }

    #[cfg(target_os = "linux")]
    fn how(&self, proxy: &Proxy, unheld: &mut Vec<String>) -> Result<How, KernelError> {
        let port = match landlock::support() {
            landlock::Support::Both => Some(proxy.port()),
            landlock::Support::Files if self.unconfined_network => {
                unheld.push(
                    "its network is unconfined: the agent file lets it start so where \
                     Landlock cannot hold connections, which it does from Linux 6.7"
                        .to_owned(),
                );
                None
            }
            landlock::Support::Files => {
                return Err(unavailable(
                    "Landlock here holds files and not connections, which it does from \
                     Linux 6.7; to start the shell with its network unconfined, set \
                     `network = \"unconfined\"` on its entry",
                ));
            }
            landlock::Support::Nothing => {
                return Err(unavailable(
                    "Landlock is not here, or older than Linux 6.2; the plain shell is \
                     `kind = \"shell\"`, the person's choice",
                ));
            }
        };
        let writable: Vec<String> = self
            .read_only
            .iter()
            .filter(|path| self.write.iter().any(|folder| path.starts_with(folder)))
            .map(|path| format!("`{}`", path.display()))
            .collect();
        if !writable.is_empty() {
            unheld.push(format!(
                "{} can be written all the same: Landlock cannot keep a path from being \
                 written inside a folder the shell writes",
                writable.join(" and ")
            ));
        }
        Ok(How::Landlock(landlock::Rules {
            read: self.reads(),
            write: self.write.clone(),
            files: DEVICES.iter().map(PathBuf::from).collect(),
            port,
        }))
    }

    #[cfg(target_os = "macos")]
    fn how(&self, proxy: &Proxy, _unheld: &mut Vec<String>) -> Result<How, KernelError> {
        if !seatbelt::support() {
            return Err(unavailable(&format!(
                "`{}` is not here; the plain shell is `kind = \"shell\"`, the person's choice",
                seatbelt::SANDBOX_EXEC
            )));
        }
        let rules = seatbelt::Rules {
            read: self.reads(),
            write: self.write.clone(),
            files: DEVICES.iter().map(PathBuf::from).collect(),
            read_only: self.read_only.clone(),
            port: Some(proxy.port()),
        };
        Ok(How::Seatbelt(seatbelt::profile(&rules)))
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    #[expect(
        clippy::unused_self,
        reason = "the same call as on Linux and macOS, where what is listed is read"
    )]
    fn how(&self, _proxy: &Proxy, _unheld: &mut Vec<String>) -> Result<How, KernelError> {
        Err(unavailable(
            "nothing confines a shell on this system yet; the plain shell is \
             `kind = \"shell\"` (or `powershell`), the person's choice",
        ))
    }
}

/// The error a confined shell that cannot start gives.
fn unavailable(why: &str) -> KernelError {
    KernelError::Unavailable(format!("the confined shell cannot start: {why}"))
}

/// A folder made for one confined shell, removed when it is dropped.
#[derive(Debug)]
struct Temporary(PathBuf);

impl Temporary {
    /// A fresh folder under the system's temporary folder, named as the system names it.
    fn make() -> io::Result<Self> {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let made = MADE.fetch_add(1, Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("corduroy-shell-{}-{made}", std::process::id()));
        std::fs::create_dir(&folder)?;
        Ok(Self(folder.canonicalize()?))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}

/// How the system holds the shell.
#[derive(Debug, Clone)]
enum How {
    #[cfg(target_os = "linux")]
    Landlock(landlock::Rules),
    #[cfg(target_os = "macos")]
    Seatbelt(String),
}

/// A confinement made ready: what starts a shell held to it. See [`Confinement`].
pub struct Confined {
    how: How,
    proxy: Proxy,
    unheld: Vec<String>,
    temporary: Option<Temporary>,
}

impl fmt::Debug for Confined {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Confined")
            .field("port", &self.proxy.port())
            .field("unheld", &self.unheld)
            .field("temporary", &self.temporary)
            .finish_non_exhaustive()
    }
}

impl Confined {
    /// What was listed and is not held here, each a sentence for the person, said every
    /// time the shell is started: the network where it was allowed to go unconfined, and a
    /// path to be read only that the system cannot keep from being written.
    #[must_use]
    pub fn unheld(&self) -> &[String] {
        &self.unheld
    }

    /// The host names the shell asked for and was refused, oldest first, each once.
    #[must_use]
    pub fn refused_hosts(&self) -> Vec<String> {
        self.proxy.refused()
    }

    /// The shell's own temporary folder, if it was given one.
    #[must_use]
    pub fn temporary_folder(&self) -> Option<&Path> {
        self.temporary
            .as_ref()
            .map(|temporary| temporary.0.as_path())
    }

    /// The variables that tell programs of the proxy, and of the temporary folder.
    pub(crate) fn variables(&self) -> Vec<(String, String)> {
        let temporary = self.temporary_folder().into_iter().flat_map(|folder| {
            ["TMPDIR", "TMP", "TEMP"]
                .map(|name| (name.to_owned(), folder.to_string_lossy().into_owned()))
        });
        self.proxy_variables()
            .into_iter()
            .chain(temporary)
            .collect()
    }

    /// The variables that tell programs of the proxy.
    fn proxy_variables(&self) -> Vec<(String, String)> {
        let proxy = format!("http://127.0.0.1:{}", self.proxy.port());
        ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"]
            .into_iter()
            .flat_map(|name| [name.to_owned(), name.to_ascii_lowercase()])
            .map(|name| (name, proxy.clone()))
            .chain([("NO_PROXY".to_owned(), String::new())])
            .collect()
    }

    /// The launcher to put before the shell, where the system confines through one.
    #[cfg(target_os = "macos")]
    pub(crate) fn prefix(&self) -> Vec<String> {
        let How::Seatbelt(profile) = &self.how;
        vec![
            seatbelt::SANDBOX_EXEC.to_owned(),
            "-p".to_owned(),
            profile.clone(),
        ]
    }

    /// The launcher to put before the shell, where the system confines through one.
    #[cfg(not(target_os = "macos"))]
    #[expect(
        clippy::unused_self,
        reason = "the same call as on macOS, where the launcher is the confinement"
    )]
    pub(crate) const fn prefix(&self) -> Vec<String> {
        Vec::new()
    }

    /// Start `command` held to this.
    #[cfg(target_os = "linux")]
    pub(crate) fn spawn(&self, command: Command) -> io::Result<Child> {
        let How::Landlock(rules) = &self.how;
        landlock::spawn(rules, command)
    }

    /// Start `command` held to this: the launcher before it does the holding.
    #[cfg(target_os = "macos")]
    #[expect(
        clippy::unused_self,
        reason = "the same call as on Linux, where the thread that starts it is held"
    )]
    pub(crate) fn spawn(&self, mut command: Command) -> io::Result<Child> {
        command.spawn()
    }

    /// Start `command` held to this. Nothing is confined here, so there is no such thing.
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    pub(crate) const fn spawn(&self, _command: Command) -> io::Result<Child> {
        match self.how {}
    }
}
