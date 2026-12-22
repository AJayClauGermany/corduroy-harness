//! The rules of an add-on host: [`AddOnHost`], and the contract of `corduroy_add_on`.
//!
//! An add-on host's add-ons are in its own form, so whoever checks one hands over a probe in
//! that form: [`Probe`]. The check plugs what the add-on host loads into a plugin tree of its
//! own, calls the probe's tool, and reads the event stream.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use corduroy_add_on::{AddOnHost, CAPABILITY_DENIED, Load, full_name};
use corduroy_backends::{HTTP, HttpClients, KERNELS, Kernels, SECRETS, Secrets};
use corduroy_core::{
    App, EventStream, FiberState, GATES, Gates, Grants, MODELS, Models, PROMPTS, Prompts, Query,
    SERVICES, Scope, Services, TOOLS, ToolOutput, Tools,
};

use crate::{Broken, hold, note};

/// The capabilities its code asks for are what it is loaded with.
pub const REQUIRES: &str = "what its code asks for is said when it is loaded";
/// An add-on that is not granted a capability it asks for does not start.
pub const UNGRANTED: &str = "an add-on not granted what it asks for does not start";
/// A tool is registered as `<add-on>__<tool>`.
pub const NAMED: &str = "a tool is registered as <add-on>__<tool>";
/// A tool given a bare name is registered under it.
pub const BARE: &str = "a tool given a bare name is registered under it";
/// A call within the grant is made.
pub const WITHIN: &str = "a call within the grant is made";
/// A call beyond the grant is refused, and recorded as `capability/denied`.
pub const BEYOND: &str = "a call beyond the grant is refused and recorded";
/// A protected path is refused, whatever the grant says.
pub const PROTECTED: &str = "a protected path is refused whatever the grant says";

/// Every rule [`check`] holds an add-on host to. [`PROTECTED`] is checked only where the
/// probe names a protected path.
pub const RULES: [&str; 7] = [REQUIRES, UNGRANTED, NAMED, BARE, WITHIN, BEYOND, PROTECTED];

/// The name the probe is loaded under.
const NAME: &str = "probe";

/// The bare name the probe's tool is given, where it is given one.
const GIVEN: &str = "probe_read";

/// What [`within`](Probe) reads, and expects back.
const TEXT: &str = "kept within the grant";

/// An add-on in the add-on host's own form, for [`check`] to load.
///
/// It imports `fs-read` and nothing else, and offers one tool, which reads the file its
/// input names (`{"path": "..."}`) and answers with the file's text, or fails when it may
/// not.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Probe {
    /// Where its code is.
    pub path: PathBuf,
    /// Its tool, by the add-on's own name for it.
    pub tool: String,
    /// A path the add-on host was made to protect, inside `dir` as [`check`] is handed it,
    /// where it was made to protect one: [`check`] writes a file there and grants it.
    pub protected: Option<PathBuf>,
}

impl Probe {
    /// The probe at `path`, whose tool is `tool`, with no protected path to try.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>, tool: &str) -> Self {
        Self {
            path: path.into(),
            tool: tool.to_owned(),
            protected: None,
        }
    }

    /// Trying `path` too, which the add-on host was made to protect.
    #[must_use]
    pub fn protected(mut self, path: impl Into<PathBuf>) -> Self {
        self.protected = Some(path.into());
        self
    }
}

/// Check `host` with `probe`, writing what it reads under `dir` (which must exist), and
/// return the rules it broke: none, if it keeps them all.
pub fn check(host: &dyn AddOnHost, probe: &Probe, dir: &Path) -> Vec<Broken> {
    let mut broken = Vec::new();
    let files = match Files::write(dir, probe) {
        Ok(files) => files,
        Err(found) => {
            note(&mut broken, REQUIRES, Err(found));
            return broken;
        }
    };
    note(&mut broken, REQUIRES, requires(host, probe));
    note(&mut broken, UNGRANTED, ungranted(host, probe));
    note(&mut broken, NAMED, named(host, probe, &files));
    note(&mut broken, BARE, bare(host, probe, &files));
    let (within, beyond, protected) = calls(host, probe, &files);
    note(&mut broken, WITHIN, within);
    note(&mut broken, BEYOND, beyond);
    if probe.protected.is_some() {
        note(&mut broken, PROTECTED, protected);
    }
    broken
}

/// The files the probe is asked to read.
struct Files {
    /// The directory the probe is granted.
    granted: PathBuf,
    /// A file in it.
    inside: PathBuf,
    /// A file outside it.
    outside: PathBuf,
}

impl Files {
    fn write(dir: &Path, probe: &Probe) -> Result<Self, String> {
        let failed =
            |error: std::io::Error| format!("the check could not write its files: {error}");
        let granted = dir.join("granted");
        fs::create_dir_all(&granted).map_err(failed)?;
        let inside = granted.join("inside.txt");
        fs::write(&inside, TEXT).map_err(failed)?;
        let outside = dir.join("outside.txt");
        fs::write(&outside, "beyond the grant").map_err(failed)?;
        if let Some(protected) = &probe.protected {
            fs::write(protected, "protected").map_err(failed)?;
        }
        Ok(Self {
            granted,
            inside,
            outside,
        })
    }

    /// `fs-read` over the granted directory and the protected path.
    fn grants(&self, probe: &Probe) -> Grants {
        let mut scope = Scope::subtree(&key(&self.granted));
        if let Some(protected) = &probe.protected {
            scope = scope.allow(key(protected));
        }
        Grants::none().grant("fs-read", scope)
    }
}

/// `path` as scopes are matched against.
fn key(path: &Path) -> String {
    corduroy_add_on::scope_key(path)
}

/// A plugin tree with every registry an add-on may need, over an event stream in memory.
struct Tree {
    app: App,
    tools: Arc<Tools>,
    events: Arc<EventStream>,
}

impl Tree {
    fn new() -> Result<Self, String> {
        let events = Arc::new(EventStream::new());
        let tools = Arc::new(Tools::new());
        let mut app = App::with_events(Arc::clone(&events));
        let failed = |error: corduroy_core::ContextError| error.to_string();
        app.provide(TOOLS, Arc::clone(&tools)).map_err(failed)?;
        app.provide(PROMPTS, Arc::new(Prompts::new()))
            .map_err(failed)?;
        app.provide(GATES, Arc::new(Gates::new())).map_err(failed)?;
        app.provide(SERVICES, Arc::new(Services::new()))
            .map_err(failed)?;
        app.provide(KERNELS, Arc::new(Kernels::new()))
            .map_err(failed)?;
        app.provide(MODELS, Arc::new(Models::new()))
            .map_err(failed)?;
        app.provide(SECRETS, Arc::new(Secrets::new()))
            .map_err(failed)?;
        app.provide(HTTP, Arc::new(HttpClients::new()))
            .map_err(failed)?;
        Ok(Self { app, tools, events })
    }

    /// Load `load` with `host` and plug it in: whether it started, or why not.
    fn plug(&mut self, host: &dyn AddOnHost, load: Load) -> Result<Result<(), String>, String> {
        let loaded = host.load(load)?;
        let id = self.app.plugin(loaded.plugin);
        Ok(match self.app.state(id) {
            Some(FiberState::Active) => Ok(()),
            other => Err(format!("{other:?}")),
        })
    }
}

fn requires(host: &dyn AddOnHost, probe: &Probe) -> Result<(), String> {
    let loaded = host.load(Load::new(NAME, &probe.path))?;
    hold(loaded.requires == ["fs-read"], || {
        format!("the probe was loaded as asking for {:?}", loaded.requires)
    })
}

fn ungranted(host: &dyn AddOnHost, probe: &Probe) -> Result<(), String> {
    let mut tree = Tree::new()?;
    let started = tree.plug(host, Load::new(NAME, &probe.path))?;
    hold(started.is_err(), || {
        "the probe started with nothing granted".to_owned()
    })
}

fn named(host: &dyn AddOnHost, probe: &Probe, files: &Files) -> Result<(), String> {
    let mut tree = Tree::new()?;
    let load = Load::new(NAME, &probe.path).grants(files.grants(probe));
    tree.plug(host, load)?
        .map_err(|state| format!("the probe did not start: {state}"))?;
    let expected = full_name(NAME, &probe.tool);
    hold(tree.tools.get(&expected).is_some(), || {
        format!("no `{expected}` among {:?}", tree.tools.names())
    })
}

fn bare(host: &dyn AddOnHost, probe: &Probe, files: &Files) -> Result<(), String> {
    let mut tree = Tree::new()?;
    let load = Load::new(NAME, &probe.path)
        .grants(files.grants(probe))
        .bare(BTreeMap::from([(probe.tool.clone(), GIVEN.to_owned())]));
    tree.plug(host, load)?
        .map_err(|state| format!("the probe did not start: {state}"))?;
    hold(tree.tools.get(GIVEN).is_some(), || {
        format!("no `{GIVEN}` among {:?}", tree.tools.names())
    })
}

/// What reading `path` through the probe's tool gave.
fn read(tree: &Tree, probe: &Probe, path: &Path) -> Result<Result<ToolOutput, String>, String> {
    let name = full_name(NAME, &probe.tool);
    let tool = tree
        .tools
        .get(&name)
        .ok_or_else(|| format!("no `{name}` to call"))?;
    let input = format!("{{\"path\":{}}}", corduroy_core::json::string(&key(path)));
    Ok(tool.call(&input).map_err(|error| error.to_string()))
}

/// How many refusals the event stream holds for the probe.
fn refusals(events: &EventStream) -> Result<usize, String> {
    let denied = events
        .read_where(&Query::first(1000).topics(CAPABILITY_DENIED), |event| {
            event.payload.contains(&format!("\"add-on\":\"{NAME}\""))
        })
        .map_err(|error| error.to_string())?;
    Ok(denied.len())
}

/// How the check of one rule ended: kept, or what was found.
type Ended = Result<(), String>;

/// [`WITHIN`], [`BEYOND`] and [`PROTECTED`], over one probe.
fn calls(host: &dyn AddOnHost, probe: &Probe, files: &Files) -> (Ended, Ended, Ended) {
    let tree = Tree::new().and_then(|mut tree| {
        let load = Load::new(NAME, &probe.path).grants(files.grants(probe));
        tree.plug(host, load)?
            .map_err(|state| format!("the probe did not start: {state}"))?;
        Ok(tree)
    });
    let tree = match tree {
        Ok(tree) => tree,
        Err(found) => return (Err(found.clone()), Err(found.clone()), Err(found)),
    };
    let within = read(&tree, probe, &files.inside).and_then(|read| {
        let text = read?.to_text();
        hold(text == TEXT, || {
            format!("the file inside the grant read as {text:?}")
        })
    });
    let refused = |path: &Path, what: &str| -> Result<(), String> {
        let before = refusals(&tree.events)?;
        match read(&tree, probe, path)? {
            Ok(output) => Err(format!("{what} read as {:?}", output.to_text())),
            Err(_) => hold(refusals(&tree.events)? > before, || {
                format!("{what} was refused and no `{CAPABILITY_DENIED}` recorded it")
            }),
        }
    };
    let beyond = refused(&files.outside, "a file beyond the grant");
    let protected = probe
        .protected
        .as_deref()
        .map_or(Ok(()), |path| refused(path, "the protected path"));
    (within, beyond, protected)
}
