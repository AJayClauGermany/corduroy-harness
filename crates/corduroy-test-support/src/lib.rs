//! Helpers shared by the integration tests of the corduroy workspace.
//!
//! The add-ons under `add-ons/` are built separately, with `cargo add-ons`. Tests find
//! the results through [`add_on`], which refuses to hand out an artifact that is missing or
//! older than its sources, so a test never silently runs against a stale add-on.
//!
//! Add-ons written in JavaScript and Python are built with `scripts/guests.sh`, which needs
//! Node.js and Python; tests find them through [`guest`], and skip when they are not built
//! unless `CORDUROY_REQUIRE_GUESTS` is set, as it is in CI.
//!
//! This crate is test-only: its functions panic on failure rather than return errors.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The repository root: the nearest ancestor of this crate that holds the WIT world.
fn root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .ancestors()
        .find(|dir| dir.join("wit/corduroy.wit").is_file())
        .unwrap_or(manifest)
        .to_owned()
}

/// Directories of installed packages and caches, which are not sources.
const NOT_SOURCES: [&str; 4] = ["node_modules", ".venv", "__pycache__", "target"];

/// The most recent modification time of any file below `dir`.
fn newest(dir: &Path) -> SystemTime {
    let Ok(entries) = fs::read_dir(dir) else {
        return SystemTime::UNIX_EPOCH;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            !NOT_SOURCES.contains(&name.as_ref()) && !name.ends_with(".egg-info")
        })
        .map(|entry| entry.path())
        .map(|path| {
            if path.is_dir() {
                newest(&path)
            } else {
                modified(&path).unwrap_or(SystemTime::UNIX_EPOCH)
            }
        })
        .max()
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
}

/// Path to the built add-on `name`, a crate under `add-ons/`.
///
/// # Panics
///
/// Panics with instructions if the add-on has not been built, or was built before its
/// crate, a crate of `add-ons/` it builds on or the WIT world last changed.
#[must_use]
pub fn add_on(name: &str) -> PathBuf {
    let root = root();
    let artifact = root.join(format!(
        "add-ons/target/wasm32-unknown-unknown/release/{}.wasm",
        name.replace('-', "_")
    ));
    let built = modified(&artifact);
    assert!(
        built.is_some(),
        "add-on `{name}` is not built: run `cargo add-ons` first"
    );
    // The add-on's own crate, the guest crate every add-on builds on, and the world; and
    // `bash`'s contract for the add-ons that build on that too.
    let add_ons = root.join("add-ons");
    let mut sources = vec![add_ons.join(name), add_ons.join("guest"), root.join("wit")];
    let manifest = fs::read_to_string(add_ons.join(name).join("Cargo.toml")).unwrap_or_default();
    if manifest.contains("shell-tool") {
        sources.push(add_ons.join("shell-tool"));
    }
    let sources = sources
        .iter()
        .map(|path| newest(path))
        .max()
        .unwrap_or(SystemTime::UNIX_EPOCH);
    assert!(
        built >= Some(sources),
        "add-on `{name}` is older than its sources: run `cargo add-ons` again"
    );
    artifact
}

/// Path to the built guest-language add-on `name`, or `None` if it is not built, so the test
/// can skip.
///
/// `scripts/guests.sh` builds `notes_js` from `examples/notes-js` with `sdk/js`, and
/// `notes_py` from `examples/notes-py` with `sdk/python`.
///
/// # Panics
///
/// Panics with instructions if it is older than the SDKs, the examples or the WIT world, or
/// if it is missing while `CORDUROY_REQUIRE_GUESTS` is set.
#[must_use]
pub fn guest(name: &str) -> Option<PathBuf> {
    let root = root();
    let artifact = root.join(format!("add-ons/target/guests/{name}.wasm"));
    let Some(built) = modified(&artifact) else {
        assert!(
            std::env::var_os("CORDUROY_REQUIRE_GUESTS").is_none(),
            "add-on `{name}` is not built: run `scripts/guests.sh` first"
        );
        return None;
    };
    // `notes_js` is built from `examples/notes-js` with `sdk/js`.
    let language = match name.rsplit_once('_') {
        Some((_, "py")) => "python",
        Some((_, language)) => language,
        None => "",
    };
    let sources = [
        root.join("wit"),
        root.join("sdk").join(language),
        root.join("examples").join(name.replace('_', "-")),
    ]
    .iter()
    .map(|dir| newest(dir))
    .max()
    .unwrap_or(SystemTime::UNIX_EPOCH);
    assert!(
        built >= sources,
        "add-on `{name}` is older than its sources: run `scripts/guests.sh` again"
    );
    Some(artifact)
}

/// A directory for wasmtime's compiled-code cache shared by every test process, so a large
/// component is compiled once per change rather than once per test.
#[must_use]
pub fn compile_cache() -> PathBuf {
    root().join("target/wasm-cache-tests")
}

/// A fresh, empty directory for the test called `test`, with symbolic links resolved so its
/// path can be used in capability scopes.
///
/// # Panics
///
/// Panics if the directory cannot be created.
#[must_use]
pub fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("corduroy-{test}-{}", std::process::id()));
    assert!(
        !dir.exists() || fs::remove_dir_all(&dir).is_ok(),
        "cannot clear {}",
        dir.display()
    );
    assert!(
        fs::create_dir_all(&dir).is_ok(),
        "cannot create {}",
        dir.display()
    );
    dir.canonicalize().unwrap_or(dir)
}

/// The bare names the agent `corduroy init` writes gives the shipped add-ons' tools, in its
/// `[tools]` table: each the add-on, the tool's own name, and its bare name.
///
/// The lines of `tree` and `now`, which that agent does not offer, are commented out there.
/// The command's tests hold its template to this list.
pub const SHIPPED_NAMES: [(&str, &str, &str); 26] = [
    ("pi-tools", "read", "read"),
    ("pi-tools", "write", "write"),
    ("pi-tools", "edit", "edit"),
    ("pi-tools", "bash", "bash"),
    ("pi-tools", "tree", "tree"),
    ("search", "grep", "grep"),
    ("search", "find", "find"),
    ("fetch", "web_fetch", "web_fetch"),
    ("skills", "list", "skills_list"),
    ("skills", "view", "skill_view"),
    ("skills", "manage", "skill_manage"),
    ("today", "now", "now"),
    ("todo", "read", "todo_read"),
    ("todo", "write", "todo_write"),
    ("memory", "save", "memory_save"),
    ("memory", "recall", "memory_recall"),
    ("memory", "forget", "memory_forget"),
    ("recall", "search", "recall_search"),
    ("recall", "sessions", "recall_sessions"),
    ("summarize", "summarize", "summarize"),
    ("review", "review", "review"),
    ("subagents", "delegate", "delegate"),
    ("add-on-manager", "search", "add_on_search"),
    ("add-on-manager", "list", "add_on_list"),
    ("add-on-manager", "load", "add_on_load"),
    ("add-on-manager", "unload", "add_on_unload"),
];

/// The bare names of the add-on `add_on`'s tools, as the agent `corduroy init` writes gives
/// them (see [`SHIPPED_NAMES`]): each pair the tool's own name and the name it goes by, as
/// `WasmAddOn::bare` takes them.
#[must_use]
pub fn bare_names(add_on: &str) -> Vec<(&'static str, &'static str)> {
    SHIPPED_NAMES
        .iter()
        .filter(|(of, _, _)| *of == add_on)
        .map(|(_, tool, bare)| (*tool, *bare))
        .collect()
}
