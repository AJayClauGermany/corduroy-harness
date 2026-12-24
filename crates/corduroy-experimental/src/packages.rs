//! `x-packages`: add-ons the agent writes as packages, which the person allows and which
//! come back at every start.
//!
//! **A prototype** of what `docs/design.md` decides and has not built ("How people meet
//! it": an add-on ships as a package; what it wants is a request; the yes attaches to the
//! grants, not to the code; an approved package comes back), and so of I6, E16, P10 and
//! H7 in `docs/open-questions.md`. Nothing here is promised; `docs/prototypes.md`, X26,
//! says what it found.
//!
//! A *package* is a folder in the project's place for them (`.corduroy/packages/<name>/`)
//! holding a manifest and the code it names: a script the script host runs, or a
//! component of its own. The manifest says what the package wants, as an `[[add-ons]]`
//! entry of the agent file says what an add-on is granted:
//!
//! ```toml
//! # .corduroy/packages/shout/add-on.toml
//! description = "Says text back in capitals."
//! version = "0.1.0"
//! script = "main.js"            # or: component = "shout.wasm"
//! [config]                      # handed to the code
//! [wants]                       # capability = patterns, or { allow, deny }
//! log = "*"
//! ```
//!
//! The agent writes one with the file tools it has, and asks for it to be loaded with the
//! tool `<plugin>__load`. A package that wants nothing the person has not allowed it is
//! loaded at once. One that wants more is a question for the person, asked through the
//! gates at `tool/call` so that it reaches them wherever gates' questions do (the terminal,
//! the page, a client of the Agent Client Protocol), and naming only what is new. Their yes
//! is kept in their own directory, for this workspace, with what was allowed; from then on
//! the package is loaded at every start, and reloaded after the agent changes its code,
//! without asking, for as long as it wants no more than that.
//!
//! What it adds, all under the plugin's name (`packages` below):
//!
//! | What | Name | Does |
//! | --- | --- | --- |
//! | tool | `packages__list` | each package, and how it stands |
//! | tool | `packages__load` | loads one, or loads it again; asks the person first if it wants more than they allowed |
//! | tool | `packages__unload` | unloads one until it is loaded again or the next start |
//! | tool | `packages__guide` | how to write one |
//! | tool | `packages__write` | writes a package of one tool from its name, what it takes and its code |
//! | layer | `packages` | sends the result of a package's last load as what the load came to |
//! | gate | `packages` | asks the person about a load that wants more than they allowed |
//! | service | `packages` | `list`, `load`, `unload` for add-ons, a load that wants more refused |
//! | prompt part | `packages` | one line for each package: running, failed and why, or waiting for the person |

mod answers;
mod author;
mod manifest;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use corduroy_harness::core::call;
use corduroy_harness::core::{
    CallError, Context, FiberId, GATES, Gates, Grants, Message, PROMPTS, Part, Plugin, PluginError,
    Prompts, Requests, SERVICES, Scope, Service, Services, TOOL_CALL, TOOLS, Tool, ToolError,
    ToolOutput, ToolSpec, Tools, Verdict,
};
use corduroy_harness::wasm::{WasmAddOn, WasmRuntime};
use corduroy_harness::{LAYERS, Layers, shape_fn};
use serde_json::{Value, json};

pub use manifest::MANIFESTS;

use self::answers::Answers;
use self::manifest::{Code, Package, Want, Wants, beyond};
use corduroy_std::Places;

/// The name under which the host provides the [`WasmRuntime`] packages are loaded by.
///
/// So they are held to what every other add-on of the agent is held to: the same protected
/// paths, the same limits, the same naming of tools.
pub const RUNTIME: &str = "x-add-on-runtime";

/// The file name of the script host, which runs a package whose code is a script.
pub const SCRIPT_HOST: &str = "script_host_js.wasm";

/// The file the person's answers are kept in, in their own directory.
pub const ANSWERS: &str = "packages.json";

/// The longest reason a package did not start that the model is shown in its
/// instructions; `<plugin>__list` shows it whole.
const SHOWN: usize = 300;

/// Where packages are found, where the person's answers are kept, and what runs a script.
#[derive(Debug, Clone)]
pub struct Setup {
    places: Places,
    dir: PathBuf,
    answers: PathBuf,
    script_host: Option<PathBuf>,
}

impl Setup {
    /// Packages in `{data}/packages`, the person's answers in `answers`, and scripts run by
    /// the script host found on the add-on path.
    #[must_use]
    pub fn new(places: &Places, answers: PathBuf) -> Self {
        Self {
            dir: places.data.join("packages"),
            script_host: places.find(SCRIPT_HOST).ok(),
            places: places.clone(),
            answers,
        }
    }

    /// Look for packages in `dir` instead.
    #[must_use]
    pub fn dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.dir = dir.into();
        self
    }

    /// Run scripts with the component at `path`.
    #[must_use]
    pub fn script_host(mut self, path: impl Into<PathBuf>) -> Self {
        self.script_host = Some(path.into());
        self
    }
}

/// The extension, as the plugin `name`.
#[must_use]
pub fn packages(name: impl Into<String>, setup: Setup) -> PackagesPlugin {
    PackagesPlugin {
        name: name.into(),
        setup,
    }
}

/// See [the module](self).
#[derive(Debug)]
pub struct PackagesPlugin {
    name: String,
    setup: Setup,
}

/// How a package that was loaded stands, as its lifecycle events said.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Started {
    /// Asked for, not yet applied.
    Starting,
    /// Running.
    Running,
    /// It did not start, for this reason.
    Failed(String),
}

/// The packages loaded, each with its fiber (none if it could not be put together) and how
/// it stands.
type Loaded = BTreeMap<String, (Option<FiberId>, Started)>;

/// A tool call, as its session and its id.
type CallOf = (String, String);

/// What a person was asked to allow: the package, and what it wanted then.
type Asked = (String, Wants);

/// What the plugin keeps between calls.
#[derive(Debug, Default)]
struct Held {
    loaded: Loaded,
    /// How many disposals of a package loaded again are still to be heard, by name. A
    /// lifecycle event names a plugin and not its fiber, so the old one's going is told
    /// from the new one's only by counting.
    replaced: BTreeMap<String, usize>,
    /// What a person was asked to allow, by the tool call that asked.
    asked: BTreeMap<CallOf, Asked>,
}

/// Everything the plugin's parts share.
struct Keeper {
    name: String,
    setup: Setup,
    runtime: WasmRuntime,
    requests: Requests,
    fiber: FiberId,
    /// The tools there are, to say which of them a package offers.
    tools: Arc<Tools>,
    answers: Answers,
    held: Mutex<Held>,
}

impl fmt::Debug for Keeper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keeper")
            .field("name", &self.name)
            .field("dir", &self.setup.dir)
            .finish_non_exhaustive()
    }
}

impl Plugin for PackagesPlugin {
    fn name(&self) -> &str {
        &self.name
    }

    fn inject(&self) -> Vec<String> {
        [TOOLS, GATES, SERVICES, PROMPTS, LAYERS, RUNTIME]
            .map(str::to_owned)
            .to_vec()
    }

    fn apply(&mut self, ctx: &mut Context<'_>) -> Result<(), PluginError> {
        let runtime = ctx.injected::<WasmRuntime>(RUNTIME)?;
        let tools = ctx.injected::<Tools>(TOOLS)?;
        let keeper = Arc::new(Keeper {
            name: self.name.clone(),
            answers: Answers::new(self.setup.answers.clone(), &self.setup.places.workspace),
            setup: self.setup.clone(),
            runtime: (*runtime).clone(),
            requests: ctx.requests(),
            fiber: ctx.fiber(),
            tools: Arc::clone(&tools),
            held: Mutex::new(Held::default()),
        });
        keeper.load_allowed();
        for (tool, spec) in specs(&self.name) {
            let entry: Arc<dyn Tool> = Arc::new(PackageTool {
                keeper: Arc::clone(&keeper),
                tool,
                spec: spec.clone(),
            });
            tools.register(ctx, spec.name, entry)?;
        }
        let gate = Arc::clone(&keeper);
        ctx.injected::<Gates>(GATES)?.register(
            ctx,
            self.name.clone(),
            Arc::new(move |point: &str, request: &str| gate.check(point, request)),
        )?;
        let service: Arc<dyn Service> = Arc::new(PackageService(Arc::clone(&keeper)));
        ctx.injected::<Services>(SERVICES)?
            .register(ctx, self.name.clone(), service)?;
        let part = Arc::clone(&keeper);
        ctx.injected::<Prompts>(PROMPTS)?.register(
            ctx,
            self.name.clone(),
            Arc::new(move || part.prompt()),
        )?;
        let told = Arc::clone(&keeper);
        let came_to = shape_fn(move |_run, mut request| {
            told.tell(&mut request.messages);
            request
        });
        ctx.injected::<Layers>(LAYERS)?
            .register(ctx, self.name.clone(), Arc::new(came_to))?;
        for topic in ["plugin/activated", "plugin/failed", "plugin/disposed"] {
            let heard = Arc::clone(&keeper);
            ctx.on(topic, move |event| {
                heard.heard(&event.topic, &event.payload);
            });
        }
        Ok(())
    }
}

/// The tools, each with its spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    List,
    Load,
    Unload,
    Guide,
    Write,
}

fn specs(plugin: &str) -> [(Which, ToolSpec); 5] {
    let named = r#"{"type":"object","properties":{"name":{"type":"string","description":"The package: its folder's name"}},"required":["name"]}"#;
    let nothing = r#"{"type":"object","properties":{}}"#;
    [
        (
            Which::List,
            ToolSpec::new(
                format!("{plugin}__list"),
                "List the packages you have built: add-ons of your own, kept as folders in \
                 the project, with how each stands (running, failed and why, or waiting \
                 for the person to allow what it asks for).",
                nothing,
            )
            .read_only(true)
            .replay_safe(true),
        ),
        (
            Which::Load,
            ToolSpec::new(
                format!("{plugin}__load"),
                format!(
                    "Load a package you wrote, or load it again after changing it. Its tools \
                     are offered from your next step. If it asks for more than the person has \
                     allowed it, they are asked first, about what is new only; once allowed, \
                     it is loaded at every start. `{plugin}__guide` says how to write one."
                ),
                named,
            ),
        ),
        (
            Which::Unload,
            ToolSpec::new(
                format!("{plugin}__unload"),
                "Unload a package until it is loaded again or the agent next starts.",
                named,
            ),
        ),
        (
            Which::Guide,
            ToolSpec::new(
                format!("{plugin}__guide"),
                "How to write a package: an add-on of your own, a script the agent runs \
                 with what the person allows it. Read this before writing one.",
                nothing,
            )
            .read_only(true)
            .replay_safe(true),
        ),
        (
            Which::Write,
            ToolSpec::new(
                format!("{plugin}__write"),
                format!(
                    "Make yourself a tool: give its name, what it takes and its code, and it \
                     is written as a package. Then call `{plugin}__load` with its name to \
                     have it. To change it, write it again and load it again."
                ),
                author::INPUT,
            ),
        ),
    ]
}

/// One of the plugin's tools.
struct PackageTool {
    keeper: Arc<Keeper>,
    tool: Which,
    spec: ToolSpec,
}

impl fmt::Debug for PackageTool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PackageTool")
            .field("tool", &self.spec.name)
            .finish_non_exhaustive()
    }
}

/// The package `input` names.
fn named(input: &str) -> Result<String, String> {
    let input: Value = serde_json::from_str(input).map_err(|error| error.to_string())?;
    input
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "`name` is required: the package's folder name".to_owned())
}

impl Tool for PackageTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn call(&self, input: &str) -> Result<ToolOutput, ToolError> {
        let keeper = &self.keeper;
        match self.tool {
            Which::List => Ok(keeper.list().into()),
            Which::Guide => Ok(guide(&keeper.name, &keeper.shown(&keeper.setup.dir)).into()),
            Which::Write => {
                let written: author::Written = serde_json::from_str(input)
                    .map_err(|error| ToolError::InvalidInput(error.to_string()))?;
                let name = written
                    .write(&keeper.setup.dir)
                    .map_err(ToolError::InvalidInput)?;
                Ok(format!(
                    "Written, in {}. It is not loaded yet: call `{}__load` with the name \
                     `{name}`, and your next step offers it as the tool `{name}__{}`.",
                    keeper.shown(&keeper.setup.dir.join(&name)),
                    keeper.name,
                    author::TOOL,
                )
                .into())
            }
            Which::Load => {
                let name = named(input).map_err(ToolError::InvalidInput)?;
                keeper
                    .load_asked(&name)
                    .map(Into::into)
                    .map_err(ToolError::Failed)
            }
            Which::Unload => {
                let name = named(input).map_err(ToolError::InvalidInput)?;
                keeper
                    .unload(&name)
                    .map(Into::into)
                    .map_err(ToolError::Failed)
            }
        }
    }
}

/// The service add-ons reach the packages through.
struct PackageService(Arc<Keeper>);

impl fmt::Debug for PackageService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PackageService").field(&self.0.name).finish()
    }
}

impl Service for PackageService {
    fn call(&self, caller: &str, method: &str, payload: &str) -> Result<String, CallError> {
        let keeper = &self.0;
        match method {
            "list" => Ok(keeper.listed().to_string()),
            "load" => {
                let name = named(payload).map_err(CallError::InvalidInput)?;
                let package = keeper.find(&name).map_err(CallError::Failed)?;
                if let Some(asks) = keeper.asks(&package).map_err(CallError::Failed)? {
                    return Err(CallError::Denied(format!(
                        "the package `{name}` {asks}, and only the person can allow that: \
                         `{caller}` cannot ask them. The model can, with `{}__load`",
                        keeper.name
                    )));
                }
                keeper
                    .load(&package)
                    .map(|hash| json!({ "hash": hash }).to_string())
                    .map_err(CallError::Failed)
            }
            "unload" => {
                let name = named(payload).map_err(CallError::InvalidInput)?;
                keeper
                    .unload(&name)
                    .map(|_| "{}".to_owned())
                    .map_err(CallError::Failed)
            }
            other => Err(CallError::Unknown(format!("method `{other}`"))),
        }
    }
}

impl Keeper {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `path` as the person and the model are shown it: from the workspace where it is in
    /// it.
    fn shown(&self, path: &Path) -> String {
        path.strip_prefix(&self.setup.places.workspace).map_or_else(
            |_| path.display().to_string(),
            |inside| inside.display().to_string(),
        )
    }

    /// The package called `name`.
    fn find(&self, name: &str) -> Result<Package, String> {
        let dir = self.setup.dir.join(name);
        if !dir.is_dir() {
            return Err(format!(
                "there is no package `{name}`: a package is a folder in {}",
                self.shown(&self.setup.dir)
            ));
        }
        manifest::read(&dir).map_err(|error| format!("package `{name}`: {error}"))
    }

    /// What the person is to be asked about `package`, as words that follow its name, or
    /// `None` if they have allowed it everything it asks for.
    ///
    /// A package the person has never answered about is asked about even if it asks for
    /// nothing: whatever the agent builds is loaded only once a person allowed it.
    fn asks(&self, package: &Package) -> Result<Option<String>, String> {
        let places = &self.setup.places;
        let Some(allowed) = self.answers.allowed(&package.name)? else {
            let all = beyond(&package.wants, &Wants::new(), places);
            return Ok(Some(if all.is_empty() {
                "is new, and asks for nothing: it can only compute".to_owned()
            } else {
                format!("is new, and asks for {}", all.join("; "))
            }));
        };
        let more = beyond(&package.wants, &allowed.wants, places);
        Ok((!more.is_empty())
            .then(|| format!("asks for more than was allowed it: {}", more.join("; "))))
    }

    /// Load every package the person allowed what it wants now. One that wants more, or
    /// cannot be read, is left for the model to see in its instructions.
    fn load_allowed(&self) {
        let allowed = manifest::all(&self.setup.dir)
            .into_iter()
            .filter_map(|(_, found)| found.ok())
            .filter(|package| self.asks(package).is_ok_and(|asks| asks.is_none()));
        for package in allowed {
            // One that cannot be put together says so as a failure to start.
            if let Err(reason) = self.load(&package) {
                self.held()
                    .loaded
                    .insert(package.name, (None, Started::Failed(reason)));
            }
        }
    }

    /// The add-on `package` is, with what it wants granted and every other capability its
    /// code imports linked and reaching nothing.
    fn add_on(&self, package: &Package) -> Result<WasmAddOn, String> {
        let (path, config) = match &package.code {
            Code::Script(script) => {
                let host = self.setup.script_host.clone().ok_or_else(|| {
                    format!(
                        "a script needs the script host, `{SCRIPT_HOST}`, which this agent \
                         cannot find (it is built by `scripts/guests.sh`)"
                    )
                })?;
                let config = json!({
                    "name": package.name,
                    "script": script,
                    "config": package.config,
                });
                (host, config.to_string())
            }
            Code::Component(path) => (path.clone(), package.config.to_string()),
        };
        let add_on = self
            .runtime
            .load(&path)
            .map_err(|error| format!("package `{}`: {error}", package.name))?
            .named(package.name.clone())
            .config(config);
        let linked = add_on
            .requires()
            .iter()
            .fold(Grants::none(), |grants, capability| {
                grants.grant(capability.clone(), Scope::none())
            });
        let grants = package
            .wants
            .iter()
            .fold(linked, |grants, (capability, want)| {
                grants.grant(capability.clone(), self.scope(want))
            });
        Ok(add_on.with_grants(grants))
    }

    fn scope(&self, want: &Want) -> Scope {
        let places = &self.setup.places;
        let scope = want.allow.iter().fold(Scope::none(), |scope, pattern| {
            scope.allow(places.expand(pattern))
        });
        want.deny
            .iter()
            .fold(scope, |scope, pattern| scope.deny(places.expand(pattern)))
    }

    /// Load `package`, in place of the one of its name if that is loaded, as a child of
    /// this plugin. It starts when the plugin tree next settles: before the model's next
    /// step. Returns its hash.
    fn load(&self, package: &Package) -> Result<String, String> {
        let add_on = self.add_on(package)?;
        let old = self.held().loaded.remove(&package.name);
        if let Some((Some(old), _)) = old {
            *self
                .held()
                .replaced
                .entry(package.name.clone())
                .or_default() += 1;
            self.requests.dispose(old);
        }
        let id = self.requests.load(Some(self.fiber), add_on);
        self.held()
            .loaded
            .insert(package.name.clone(), (Some(id), Started::Starting));
        Ok(package.hash.clone())
    }

    /// Load the package `name` for the model, which a gate has had a person allow where it
    /// wants more than they allowed before.
    fn load_asked(&self, name: &str) -> Result<String, String> {
        // The name of a tool, where a package's was asked for: the model has it already.
        if let Some(tool) = self.tools.get(name) {
            return Err(format!(
                "`{name}` is a tool, not a package, and you have it: call {} itself, as you \
                 call any other tool",
                usage(name, &tool.spec().input_schema)
            ));
        }
        let package = self.find(name)?;
        if let Some(asks) = self.asks(&package)? {
            let serving = call::current().and_then(|now| Some((now.session, now.call?)));
            let asked = serving.and_then(|(session, id)| {
                self.held().asked.remove(&(session.as_str().to_owned(), id))
            });
            // The person was shown what the package wanted when the gate asked. What they
            // allowed is that, and only if the package still wants no more is it this.
            match asked {
                Some((asked, wants))
                    if asked == name
                        && beyond(&package.wants, &wants, &self.setup.places).is_empty() =>
                {
                    self.answers.allow(name, &wants, &package.hash)?;
                }
                _ => {
                    return Err(format!(
                        "the package `{name}` {asks}, and no answer of the person's to this \
                         call is known here: it changed while they were asked, or they \
                         answered in another process. Call `{}__load` again to ask them",
                        self.name
                    ));
                }
            }
        }
        self.load(&package)?;
        let kind = match package.code {
            Code::Script(_) => "a script",
            Code::Component(_) => "a component",
        };
        Ok(format!(
            "Loading the package `{name}` ({kind}, sha256 {}). Its tools are offered from \
             your next step, each named `{name}__<tool>`. If it does not start, your \
             instructions say why, and so does `{}__list`.",
            package.hash.get(..12).unwrap_or_default(),
            self.name
        ))
    }

    fn unload(&self, name: &str) -> Result<String, String> {
        let Some((id, _)) = self.held().loaded.remove(name) else {
            return Err(format!("the package `{name}` is not loaded"));
        };
        if let Some(id) = id {
            self.requests.dispose(id);
        }
        Ok(format!(
            "Unloading the package `{name}`. It comes back at the next start if the person \
             allowed it; remove its folder to have it gone."
        ))
    }

    /// The gate: a load the model asked for, of a package that wants more than the person
    /// allowed it, is the person's to answer. Asked about anything else, it has no opinion.
    fn check(&self, point: &str, request: &str) -> Option<Verdict> {
        if point != TOOL_CALL {
            return None;
        }
        let asked: Value = serde_json::from_str(request).ok()?;
        let text = |key: &str| asked.get(key).and_then(Value::as_str);
        if text("tool")? != format!("{}__load", self.name) {
            return None;
        }
        let name = asked.get("input")?.get("name")?.as_str()?;
        // One that cannot be read is the tool's to say what is wrong with.
        let package = self.find(name).ok()?;
        let asks = match self.asks(&package) {
            Ok(asks) => asks?,
            // A gate that cannot answer denies.
            Err(error) => return Some(Verdict::Deny(error)),
        };
        if let (Some(session), Some(id)) = (text("session"), text("id")) {
            self.held().asked.insert(
                (session.to_owned(), id.to_owned()),
                (name.to_owned(), package.wants.clone()),
            );
        }
        let code = match &package.code {
            Code::Script(_) => "a script for the script host",
            Code::Component(_) => "a component of its own",
        };
        Some(Verdict::Ask(format!(
            "the package `{name}` ({code}, sha256 {}) {asks}. Read it in {} before you \
             answer. Allowed, the answer is kept for this workspace in {}, and the package is \
             loaded at every start while it asks for no more",
            package.hash.get(..12).unwrap_or_default(),
            self.shown(&package.dir),
            self.answers.file().display()
        )))
    }

    /// Hear a plugin's lifecycle event, and keep how a package of this plugin stands.
    fn heard(&self, topic: &str, payload: &str) {
        let payload: Value = serde_json::from_str(payload).unwrap_or(Value::Null);
        let Some(plugin) = payload.get("plugin").and_then(Value::as_str) else {
            return;
        };
        let reason = payload.get("reason").and_then(Value::as_str);
        let mut held = self.held();
        if topic == "plugin/disposed"
            && let Some(count) = held.replaced.get_mut(plugin).filter(|count| **count > 0)
        {
            *count -= 1;
            return;
        }
        let Some((_, started)) = held.loaded.get_mut(plugin) else {
            return;
        };
        match topic {
            "plugin/activated" => *started = Started::Running,
            "plugin/failed" => *started = Started::Failed(reason.unwrap_or_default().to_owned()),
            _ => {
                held.loaded.remove(plugin);
            }
        }
    }

    /// Each package, with how it stands, as JSON: what the service answers `list` with.
    fn listed(&self) -> Value {
        let loaded = self.held().loaded.clone();
        let packages: Vec<Value> = manifest::all(&self.setup.dir)
            .into_iter()
            .map(|(name, found)| {
                let standing = self.standing(&name, found.as_ref(), &loaded);
                let mut entry = json!({ "name": name, "standing": standing });
                if let (Ok(package), Some(fields)) = (&found, entry.as_object_mut()) {
                    fields.insert("description".to_owned(), json!(package.description));
                    fields.insert("version".to_owned(), json!(package.version));
                    fields.insert("hash".to_owned(), json!(package.hash));
                }
                entry
            })
            .collect();
        Value::Array(packages)
    }

    /// How the package `name` stands, in a line.
    fn standing(&self, name: &str, found: Result<&Package, &String>, loaded: &Loaded) -> String {
        let package = match found {
            Ok(package) => package,
            Err(error) => return format!("cannot be read: {error}"),
        };
        match loaded.get(name).map(|(_, started)| started) {
            Some(Started::Running) => return self.running(name),
            Some(Started::Starting) => return "starting".to_owned(),
            // The file is named, and where it is, or a model mends the manifest or goes
            // looking.
            Some(Started::Failed(reason)) => {
                let file = self.shown(&package.dir.join(&package.file));
                return format!("did not start: `{file}`: {reason}");
            }
            None => {}
        }
        match self.asks(package) {
            Err(error) => format!("unknown: {error}"),
            Ok(None) => format!("not loaded (load it with `{}__load`)", self.name),
            Ok(Some(asks)) => format!(
                "not loaded: it {asks}, which the person has not allowed (ask them with \
                 `{}__load`)",
                self.name
            ),
        }
    }

    /// Say in the result of each package's last load in `messages` what the load came to.
    ///
    /// A load is applied once the call that asked for it has returned, so its result cannot
    /// say. The model's next request can: the plugin tree has settled by then. The record
    /// keeps the result as the call gave it. Without this a small model takes "loading" for
    /// "loaded", or goes looking for what it now has.
    fn tell(&self, messages: &mut [Message]) {
        let load = format!("{}__load", self.name);
        let mut last: BTreeMap<String, (usize, String)> = BTreeMap::new();
        for (at, message) in messages.iter().enumerate() {
            let loads = message.tool_calls().filter(|call| call.name == load);
            last.extend(loads.filter_map(|call| {
                let package = named(&call.input).ok()?;
                Some((package, (at, call.id.clone())))
            }));
        }
        let loaded = self.held().loaded.clone();
        for (name, (at, id)) in last {
            let came_to = match loaded.get(&name).map(|(_, started)| started) {
                Some(Started::Running) => format!(
                    "The package `{name}` is {}. Call it as you call any other tool, not from \
                     a shell.",
                    self.running(&name)
                ),
                Some(Started::Failed(_)) => {
                    let found = self.find(&name);
                    format!(
                        "The package `{name}` {}. Mend that file, then call `{load}` again.",
                        self.standing(&name, found.as_ref(), &loaded)
                    )
                }
                Some(Started::Starting) | None => continue,
            };
            // The first result of that id after the call: a server may give every call the
            // same one, and another call's result is not this one's to change.
            let result = messages
                .iter_mut()
                .skip(at)
                .flat_map(|message| &mut message.parts)
                .find_map(|part| match part {
                    Part::ToolResult(result) if result.id == id => Some(result),
                    _ => None,
                });
            if let Some(result) = result.filter(|result| result.ok) {
                result.output = ToolOutput::text(came_to);
            }
        }
    }

    /// How the running package `name` is said to stand: with its tools by the names they
    /// are called by and what each takes, since a small model that is offered one tool more
    /// overlooks it, and looks for it on the disk or in the shell.
    fn running(&self, name: &str) -> String {
        let own = format!("{name}__");
        let offered: Vec<String> = self
            .tools
            .specs()
            .into_iter()
            .filter(|tool| tool.name.starts_with(&own))
            .map(|tool| usage(&tool.name, &tool.input_schema))
            .collect();
        if offered.is_empty() {
            "running".to_owned()
        } else {
            format!("running, call your tool {}", offered.join(", or "))
        }
    }

    /// What `<plugin>__list` answers.
    fn list(&self) -> String {
        let found = manifest::all(&self.setup.dir);
        if found.is_empty() {
            return format!(
                "No packages: none is in {}. `{}__guide` says how to write one.",
                self.shown(&self.setup.dir),
                self.name
            );
        }
        let loaded = self.held().loaded.clone();
        let mut lines = vec![format!("Packages in {}:", self.shown(&self.setup.dir))];
        for (name, package) in &found {
            let standing = self.standing(name, package.as_ref(), &loaded);
            let about = package.as_ref().map_or_else(
                |_| String::new(),
                |package| {
                    let version = package
                        .version
                        .as_deref()
                        .map(|version| format!(" {version}"))
                        .unwrap_or_default();
                    format!(
                        "{version} — {} [{}, sha256 {}]",
                        package.description,
                        package.manifest,
                        package.hash.get(..12).unwrap_or_default()
                    )
                },
            );
            lines.push(format!("- {name}{about}: {standing}"));
        }
        lines.join("\n")
    }

    /// One line for the model's instructions, naming each package and how it stands, or
    /// nothing where there are none.
    fn prompt(&self) -> Option<String> {
        let found = manifest::all(&self.setup.dir);
        if found.is_empty() {
            return None;
        }
        let loaded = self.held().loaded.clone();
        let each: Vec<String> = found
            .iter()
            .map(|(name, package)| {
                let mut standing = self.standing(name, package.as_ref(), &loaded);
                if standing.chars().count() > SHOWN {
                    standing = standing.chars().take(SHOWN).collect();
                    standing.push('…');
                }
                format!("{name} ({standing})")
            })
            .collect();
        Some(format!(
            "Packages you built, add-ons of your own in {} (`{}__list` says more): {}.",
            self.shown(&self.setup.dir),
            self.name,
            each.join("; ")
        ))
    }
}

/// How the tool `name` is called, from its input schema: `` `seal__run` with {"text": string} ``.
fn usage(name: &str, schema: &str) -> String {
    let schema: Value = serde_json::from_str(schema).unwrap_or(Value::Null);
    let takes: Vec<String> = schema
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(parameter, about)| {
            let kind = about.get("type").and_then(Value::as_str).unwrap_or("any");
            format!("\"{parameter}\": {kind}")
        })
        .collect();
    format!("`{name}` with {{{}}}", takes.join(", "))
}

/// How to write a package, for a model about to: what `<plugin>__guide` answers.
fn guide(plugin: &str, dir: &str) -> String {
    format!(
        r#"A package is an add-on of your own: tools (and more) that run as code the agent loads, with only what the person allows it. Write one when you have done something by hand that a tool could do from now on.

Layout: a folder {dir}/<name>/, named in lowercase letters, digits and `-`. In it, a manifest `add-on.toml` and the code it names.

add-on.toml:
  description = "What it is for, in a sentence."
  version = "0.1.0"          # a label for people
  script = "main.js"         # JavaScript the script host runs
  [config]                   # handed to the script's activate(config)
  [wants]                    # what it asks the person for; leave out what it does not use
  fs-read = ["{{workspace}}/**"]       # files it reads ({{workspace}}, {{data}} and {{home}} are filled in)
  fs-write = {{ allow = ["{{workspace}}/out/**"], deny = ["{{workspace}}/.env"] }}
  log = "*"
  Capabilities: fs-read, fs-write, kernel, events, log, clock, random, tools, state, service, add-ons, llm, secret, http, log-read, session. In a path `*` stops at a `/` and `**` does not; for the others `"*"` is all of it.

main.js is the body of a function that returns the add-on:
  return {{
    tools: {{
      shout: {{
        description: 'Say text back in capitals.',
        input: {{ type: 'object', properties: {{ text: {{ type: 'string' }} }}, required: ['text'] }},
        readOnly: true,
        run({{ text }}) {{ return text.toUpperCase(); }},
      }},
    }},
  }};
  In reach: `host` (each capability, camel-cased: host.fsRead.read(path), host.fsRead.list(dir), host.fsWrite.write(path, text), host.state.get/set(key, value), host.log.write('info', text), host.tools.call(name, inputJson), host.llm.complete(model, {{ system, messages: [{{ role, text }}] }}), host.http.send({{ method, url, headers: [], body }})), `ToolError` (throw new ToolError('invalid-input', why)), `Content`. A tool's `run` returns text, or anything else as JSON. Other fields: `subscriptions` and `onEvent(event)`, `prompt()`, and `services: {{ <service>: {{ <method>(payload, call) {{ … }} }} }}`, where `payload` arrives already parsed from JSON and what is returned goes back as JSON. Where the agent has it on, a package that provides the service `shaping` (method `shape`) is handed each request before it is sent, as {{ session, system, messages, tools }}, and may answer with {{ system, messages, tools }} to change it (tools only left out).
  No `fetch`, no `require`, no files but through host. `Date` and `Math.random` need `clock` and `random`. A call outside what was allowed throws `denied`: ask for it in [wants].

(For one tool that computes, or reads and writes files, `{plugin}__write` writes both files for you. The rest of this is for more than that.)

Then call `{plugin}__load` with its name. The first time, and whenever [wants] asks for more, the person is asked about what is new; while it asks for no more you may change the code and load it again as often as you like. Its tools are offered from your next step. If it does not start, the reason is in your instructions and in `{plugin}__list`: mend the file and load it again. Once allowed it is loaded at every start."#
    )
}
