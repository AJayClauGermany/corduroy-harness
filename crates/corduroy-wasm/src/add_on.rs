//! A WebAssembly component as a [`Plugin`].

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use corduroy_core::add_on::{self as contract, CASCADE, LENT, STATE_REMOVE, STATE_SET};
use corduroy_core::{
    CallError, Context, ContextError, Draft, Event, EventStream, GATES, Gate, Gates, Grants, HTTP,
    HttpClients, KERNELS, Keep, Kernels, LogError, MODELS, Models, PROMPTS, Plugin, PluginError,
    PromptPart, Prompts, Query, SECRETS, SERVICES, Scope, Secrets, Service, Services, Source,
    TOOLS, Tool, ToolError, ToolOutput, ToolSpec, Tools, Verdict,
};
use serde_json::Value;
use wasmtime::component::{Component, HasSelf, Linker};

use crate::runtime::{Limits, WasmError, WasmRuntime};
use crate::settings::{ConfigSchema, EffectiveConfig, KEY};

mod bindings;
mod hearing;
mod host;
mod instance;
mod naming;
mod paths;
mod world;

use bindings::corduroy::add_on::{
    add_ons, clock, events, fs_read, fs_write, http, kernel, llm, log, log_read, names, random,
    returned, secret, service, session, state, tools, types,
};
use hearing::Hearing;
use host::{HostState, Lent, Loader};
use instance::{Blueprint, Heard, Instance};
use world::Admits;

/// The package every host interface belongs to, as an import names it.
const PACKAGE: &str = "corduroy:add-on/";

/// The add-on world this add-on host is built against, as `wit/corduroy.wit` names its package: a
/// guest built against another version is a different world.
pub const WORLD: &str = "corduroy:add-on@0.1.0";

/// The capabilities, by the name they are granted under: the core's, which the WIT world
/// imports one host interface for each of.
pub use corduroy_core::add_on::CAPABILITIES;

/// The host interface of the WIT world that is no capability and not in the core's list,
/// since it holds only the types the others share.
const TYPES: &str = "types";

/// An add-on implemented as a WebAssembly component.
///
/// Created by [`WasmRuntime::load`] with no capabilities. The component is instantiated
/// each time the add-on becomes active and dropped when it is unloaded, so a reload starts
/// from fresh memory.
pub struct WasmAddOn {
    runtime: WasmRuntime,
    name: String,
    component: Component,
    requires: Vec<String>,
    grants: Grants,
    config: String,
    schema: Option<ConfigSchema>,
    /// The bare names some of its tools go by, by the tool's own name: see
    /// [`bare`](Self::bare).
    bare: BTreeMap<String, String>,
    /// How long its `llm` and `http` calls wait, where that is not the runtime's own time.
    wait: Option<Duration>,
    /// The decision points it was declared to guard, which a runtime that holds guards
    /// holds it to (a prototype: X39).
    guards: Option<Vec<String>>,
    /// The add-ons whose loads led to this one, top first (a prototype: X39).
    loaders: Vec<String>,
    /// The SHA-256 of the component's bytes, in hex.
    hash: String,
}

impl fmt::Debug for WasmAddOn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WasmAddOn")
            .field("name", &self.name)
            .field("requires", &self.requires)
            .field("grants", &self.grants)
            .finish_non_exhaustive()
    }
}

impl WasmAddOn {
    pub(crate) fn new(
        runtime: WasmRuntime,
        name: String,
        component: Component,
        hash: String,
        schema: Option<ConfigSchema>,
    ) -> Result<Self, WasmError> {
        // What the component imports: the capabilities it needs, the interfaces this add-on host
        // does not have, and the version of the world it was built against.
        let mut requires = Vec::new();
        let mut unknown = Vec::new();
        let mut built = None;
        for (import, _) in component.component_type().imports(runtime.engine()) {
            let Some((interface, version)) = world::import(import) else {
                return Err(WasmError::Invalid(format!(
                    "it imports `{import}`, which no capability provides"
                )));
            };
            built = built.max(version);
            if CAPABILITIES.contains(&interface) {
                requires.push(interface.to_owned());
            } else if interface != TYPES && !contract::UNGRANTED.contains(&interface) {
                unknown.push(interface.to_owned());
            }
        }
        // Before anything is instantiated, and in the add-on host's own words: an add-on built for
        // another world would otherwise fail when it is started, with the engine's error.
        let admits = built.map_or(Admits::Yes, |built| world::admits(world::HOST, built));
        let built = built.unwrap_or(world::HOST);
        if let Some(refused) = world::refusal(admits, built, unknown.first().map(String::as_str)) {
            return Err(WasmError::Invalid(refused));
        }
        let add_on = Self {
            runtime,
            name,
            component,
            requires,
            grants: Grants::none(),
            config: "{}".to_owned(),
            schema,
            bare: BTreeMap::new(),
            wait: None,
            guards: None,
            loaders: Vec::new(),
            hash,
        };
        // Built for a later version of this major: it loads only if each function it
        // imports is here too, which the engine can say without instantiating anything.
        if admits == Admits::IfComplete {
            add_on
                .complete()
                .map_err(|missing| WasmError::Invalid(world::incomplete(built, &missing)))?;
        }
        Ok(add_on)
    }

    /// Declare the decision points this add-on guards. Where the runtime holds guards
    /// ([`WasmRuntime::with_declared_guards`]) an add-on that answers for any other point is
    /// refused as it starts, and one never declared may guard none. A prototype (D13 and
    /// H19 in `docs/open-questions.md`; X39 in `docs/prototypes.md`).
    #[must_use]
    pub fn guarding(mut self, points: Vec<String>) -> Self {
        self.guards = Some(points);
        self
    }

    /// Say that this add-on was loaded through the loads of `loaders`, top first, each as
    /// `plugin:<name>`; what it loads in turn is shown to the gates with them and itself
    /// after them. A prototype (X39).
    #[must_use]
    pub fn loaded_by(mut self, loaders: Vec<String>) -> Self {
        self.loaders = loaders;
        self
    }

    /// The points it may guard where the runtime holds guards: those declared, or none.
    fn may_guard(&self) -> Option<Vec<String>> {
        self.runtime
            .declared_guards()
            .then(|| self.guards.clone().unwrap_or_default())
    }

    /// Use `name` for this add-on in events and diagnostics instead of its file name.
    #[must_use]
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Grant one capability within `scope`.
    #[must_use]
    pub fn grant(mut self, capability: impl Into<String>, scope: Scope) -> Self {
        self.grants = self.grants.grant(capability, scope);
        self
    }

    /// Replace everything granted so far.
    #[must_use]
    pub fn with_grants(mut self, grants: Grants) -> Self {
        self.grants = grants;
        self
    }

    /// The settings declared by these bytes when checking is enabled (prototype X46).
    #[must_use]
    pub const fn config_schema(&self) -> Option<&ConfigSchema> {
        self.schema.as_ref()
    }

    /// Configuration passed to the add-on's `activate`, as JSON text. Defaults to `{}`.
    #[must_use]
    pub fn config(mut self, json: impl Into<String>) -> Self {
        self.config = json.into();
        self
    }

    /// Register some of the add-on's tools under a bare name of their own, each pair the
    /// tool's own name and the name it goes by; every other tool is registered as
    /// `<add-on>__<tool>`. The add-on does not start if it offers no tool of one of those
    /// names, or if a bare name is one a model cannot be sent. A bare name is the agent
    /// file's to give (its `[tools]` table), so that no bare name is taken by the order
    /// add-ons load in; an add-on that an add-on loads is given none.
    #[must_use]
    pub fn bare(
        mut self,
        tools: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
    ) -> Self {
        self.bare = tools
            .into_iter()
            .map(|(own, bare)| (own.into(), bare.into()))
            .collect();
        self
    }

    /// Have this add-on's `llm` and `http` calls wait `wait` for an answer, in place of the
    /// runtime's [`Limits::outbound_wait`](crate::Limits::outbound_wait): for an add-on that
    /// asks a model slower than that, such as one served on the same machine. The wait is
    /// still bounded, by `wait`. An add-on this one loads waits the runtime's time.
    #[must_use]
    pub const fn waiting(mut self, wait: Duration) -> Self {
        self.wait = Some(wait);
        self
    }

    /// The runtime's limits, with this add-on's own wait where it was given one.
    fn limits(&self) -> Limits {
        let limits = self.runtime.limits();
        Limits {
            outbound_wait: self.wait.unwrap_or(limits.outbound_wait),
            ..limits
        }
    }

    /// The SHA-256 of the component's bytes, in lowercase hex: what a gate deciding whether to
    /// load it is shown, and what the compiled code is cached under.
    #[must_use]
    pub fn hash(&self) -> &str {
        &self.hash
    }

    /// The capabilities this add-on imports, and so must be granted before it can start.
    #[must_use]
    pub fn requires(&self) -> &[String] {
        &self.requires
    }

    /// Whether this add-on host has every function the component imports. The engine says without
    /// instantiating anything.
    fn complete(&self) -> Result<(), String> {
        let linker = self.linker().map_err(|error| error.to_string())?;
        linker
            .instantiate_pre(&self.component)
            .map(drop)
            .map_err(|error| format!("{error:#}"))
    }

    /// A linker holding the interfaces this add-on imports, and nothing else.
    fn linker(&self) -> Result<Linker<HostState>, PluginError> {
        let mut linker: Linker<HostState> = Linker::new(self.runtime.engine());
        types::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)
            .map_err(|error| link_error(&error))?;
        names::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)
            .map_err(|error| link_error(&error))?;
        returned::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)
            .map_err(|error| link_error(&error))?;
        for capability in &self.requires {
            match capability.as_str() {
                "fs-read" => fs_read::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "fs-write" => fs_write::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "kernel" => kernel::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "events" => events::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "log" => log::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "clock" => clock::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "random" => random::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "tools" => tools::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "state" => state::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "service" => service::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "add-ons" => add_ons::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "llm" => llm::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "secret" => secret::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "http" => http::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "log-read" => log_read::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                "session" => session::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state),
                _ => Ok(()),
            }
            .map_err(|error| link_error(&error))?;
        }
        Ok(linker)
    }

    /// Whether the component imports `capability`.
    fn imports(&self, capability: &str) -> bool {
        self.requires.iter().any(|required| required == capability)
    }

    /// What `get` returns, if this add-on imports `capability`.
    fn lends<T>(
        &self,
        capability: &str,
        get: impl FnOnce() -> Result<Arc<T>, ContextError>,
    ) -> Result<Option<Arc<T>>, PluginError> {
        if self.imports(capability) {
            Ok(Some(get()?))
        } else {
            Ok(None)
        }
    }

    /// Prepare the component with exactly the granted interfaces linked.
    fn prepare(&self, ctx: &Context<'_>) -> Result<Instance, PluginError> {
        let missing = contract::missing(&self.requires, &self.grants);
        if !missing.is_empty() {
            return Err(PluginError::new(format!(
                "add-on `{}` was not granted: {}",
                self.name,
                missing.join(", ")
            )));
        }

        let lent = Lent {
            kernels: self.lends("kernel", || ctx.injected::<Kernels>(KERNELS))?,
            tools: self.lends("tools", || ctx.injected::<Tools>(TOOLS))?,
            gates: if self.imports("tools") || self.imports("add-ons") {
                Some(ctx.injected::<Gates>(GATES)?)
            } else {
                None
            },
            services: self.lends("service", || ctx.injected::<Services>(SERVICES))?,
            models: self.lends("llm", || ctx.injected::<Models>(MODELS))?,
            secrets: self.lends("secret", || ctx.injected::<Secrets>(SECRETS))?,
            http: self.lends("http", || ctx.injected::<HttpClients>(HTTP))?,
            events: self.imports("log-read").then(|| ctx.events()),
            state: Arc::new(Mutex::new(
                stored_state(&ctx.events(), &self.name).map_err(|error| {
                    PluginError::new(format!("add-on `{}`: {error}", self.name))
                })?,
            )),
            loader: self.imports("add-ons").then(|| Loader {
                host: Arc::new(self.runtime.clone()),
                requests: ctx.requests(),
                fiber: ctx.fiber(),
                children: Arc::default(),
                guards: self.may_guard(),
                loaders: self
                    .loaders
                    .iter()
                    .cloned()
                    .chain([Source::Plugin(self.name.clone()).to_string()])
                    .collect(),
            }),
        };
        let blueprint = Blueprint {
            name: self.name.clone(),
            engine: self.runtime.engine().clone(),
            component: self.component.clone(),
            linker: self.linker()?,
            grants: self.grants.clone(),
            root: self.runtime.root().to_owned(),
            protected: self.runtime.protected().to_vec(),
            lent,
            limits: self.limits(),
            config: self.config.clone(),
            tools: self.tool_names(),
        };
        Ok(Instance::new(blueprint, ctx.events()))
    }
}

impl Plugin for WasmAddOn {
    fn name(&self) -> &str {
        &self.name
    }

    fn inject(&self) -> Vec<String> {
        // What an add-on contributes is known only once it is running, so every registry it
        // might contribute to is a dependency.
        let mut services = vec![
            TOOLS.to_owned(),
            PROMPTS.to_owned(),
            GATES.to_owned(),
            SERVICES.to_owned(),
        ];
        // And so is each registry a capability it imports reaches.
        for (capability, service) in LENT.iter().copied() {
            if self.imports(capability) {
                services.push(service.to_owned());
            }
        }
        services
    }

    fn apply(&mut self, ctx: &mut Context<'_>) -> Result<(), PluginError> {
        let invalid =
            |reason: String| PluginError::new(format!("add-on `{}`: {reason}", self.name));
        if let Some(schema) = &self.schema {
            let config = serde_json::from_str(&self.config)
                .map_err(|_| invalid("invalid configuration JSON".into()))?;
            schema.validate(&config).map_err(invalid)?;
        }
        let instance = Arc::new(self.prepare(ctx)?);
        let info = instance
            .call(|add_on, store| add_on.call_activate(store, &self.config))
            .map_err(PluginError::new)?
            .map_err(|reason| {
                PluginError::new(format!("add-on `{}` refused to start: {reason}", self.name))
            })?;

        self.report_settings(ctx, &info.more)?;

        // What it hears, held to its grant where the runtime says so (a prototype: D13).
        let hearing = self.hearing(&info.tools, &info.subscriptions)?;

        // Where a bare name moved, recorded once the add-on is in place.
        let named = self.register_tools(ctx, &instance, info.tools)?;

        for topics in info.subscriptions {
            let listener = Arc::clone(&instance);
            let hearing = hearing.clone();
            ctx.on(topics, move |event| {
                deliver(&listener, hearing.as_deref(), event);
            });
        }

        if info.prompt {
            let prompts = ctx.injected::<Prompts>(PROMPTS)?;
            let part: Arc<dyn PromptPart> = Arc::new(WasmPrompt(Arc::clone(&instance)));
            prompts.register(ctx, self.name.clone(), part)?;
        }

        self.register_gate(ctx, &instance, info.gates)?;

        let services = ctx.injected::<Services>(SERVICES)?;
        for name in info.provides {
            let provider: Arc<dyn Service> = Arc::new(WasmService {
                instance: Arc::clone(&instance),
                name: name.clone(),
            });
            services.register(ctx, name, provider)?;
        }
        if !named.is_empty() {
            ctx.events().commit(named).map_err(|error| {
                PluginError::new(format!(
                    "add-on `{}`: where its tools' names went could not be recorded: {error}",
                    self.name
                ))
            })?;
        }
        Ok(())
    }
}

impl WasmAddOn {
    // X46. Only the host chooses the provision name. The report leaves
    // with the plugin, just like its tools.
    fn report_settings(
        &self,
        ctx: &mut Context<'_>,
        more: &[types::NamedValue],
    ) -> Result<(), PluginError> {
        let Some(schema) = &self.schema else {
            return Ok(());
        };
        let mut reports = more.iter().filter(|item| item.name == KEY);
        let Some(report) = reports.next() else {
            return Ok(());
        };
        if reports.next().is_some() {
            return Err(PluginError::new("duplicate effective settings"));
        }
        let settings = schema.reported(&report.value).map_err(|reason| {
            PluginError::new(format!(
                "add-on `{}` reported invalid settings: {reason}",
                self.name
            ))
        })?;
        ctx.provide(EffectiveConfig::key(&self.name), Arc::new(settings))?;
        Ok(())
    }

    /// What `names` answers: the names the add-on's tools go by, as far as they are known
    /// before its tools are listed.
    fn tool_names(&self) -> host::ToolNames {
        host::ToolNames::new(self.name.clone(), self.bare.clone())
    }

    /// The name the tool this add-on calls `tool` is registered under: the bare name it
    /// was given, or `<add-on>__<tool>`.
    /// What the add-on may hear, where the runtime holds hearing to the grant, or why it
    /// is refused: a subscription its grant reaches nothing of (D13; X37).
    fn hearing(
        &self,
        tools: &[types::ToolSpec],
        subscriptions: &[String],
    ) -> Result<Option<Arc<Hearing>>, PluginError> {
        if !self.runtime.granted_hearing() {
            return Ok(None);
        }
        let own = tools
            .iter()
            .map(|spec| self.registered(&spec.name))
            .collect::<Result<_, _>>()?;
        let hearing = Hearing::new(&self.name, own, self.grants.clone());
        if let Some(reason) = subscriptions
            .iter()
            .find_map(|topics| hearing.refused(topics))
        {
            return Err(PluginError::new(format!(
                "add-on `{}` may not hear what it asks to: {reason}",
                self.name
            )));
        }
        Ok(Some(Arc::new(hearing)))
    }

    fn registered(&self, tool: &str) -> Result<String, PluginError> {
        contract::tool_name(&self.name, tool, self.bare.get(tool).map(String::as_str))
            .map_err(PluginError::new)
    }

    /// Register the tools the add-on said it offers, each under the name it goes by here,
    /// and return what records where a bare name went, for the log.
    fn register_tools(
        &self,
        ctx: &mut Context<'_>,
        instance: &Arc<Instance>,
        specs: Vec<types::ToolSpec>,
    ) -> Result<Vec<Draft>, PluginError> {
        let tools = ctx.injected::<Tools>(TOOLS)?;
        let gates = ctx.injected::<Gates>(GATES)?;
        let mut own = Vec::new();
        let mut named = Vec::new();
        for spec in specs {
            let name = spec.name.clone();
            // The name the tool goes by here: its bare one, or under the add-on's name.
            let registered = self.registered(&name)?;
            if self.bare.contains_key(&name) {
                let naming = naming::Naming {
                    name: &registered,
                    tool: &self.tool_names().full(&name),
                    input_schema: &spec.input_schema,
                };
                named.extend(self.hand_over(&ctx.events(), &gates, &tools, &naming)?);
            }
            let tool = WasmTool {
                instance: Arc::clone(instance),
                spec: said(
                    ToolSpec::new(registered.clone(), spec.description, spec.input_schema)
                        .replay_safe(spec.replay_safe)
                        .read_only(spec.read_only),
                    &spec.more,
                ),
                own: spec.name,
            };
            own.push(name);
            tools.register(ctx, registered, Arc::new(tool))?;
        }
        if let Some(missing) = self.bare.keys().find(|name| !own.contains(name)) {
            return Err(PluginError::new(format!(
                "add-on `{}` is to give its tool `{missing}` a bare name, and offers no tool of \
                 that name",
                self.name
            )));
        }
        Ok(named)
    }

    /// Whether the bare name of `naming` may go to its tool, and what records it, if it
    /// moved.
    fn hand_over(
        &self,
        events: &EventStream,
        gates: &Gates,
        tools: &Tools,
        naming: &naming::Naming<'_>,
    ) -> Result<Option<Draft>, PluginError> {
        let handed = naming::hand_over(events, gates, tools, naming).map_err(|error| {
            PluginError::new(format!(
                "add-on `{}`: the log could not be read: {error}",
                self.name
            ))
        })?;
        match handed {
            naming::Handed::To(record) => Ok(record),
            naming::Handed::Refused(why) => Err(PluginError::new(format!(
                "add-on `{}` does not start: {why}",
                self.name
            ))),
        }
    }

    /// Register the add-on as a gate at `points`, if it named any.
    fn register_gate(
        &self,
        ctx: &mut Context<'_>,
        instance: &Arc<Instance>,
        points: Vec<String>,
    ) -> Result<(), PluginError> {
        if points.is_empty() {
            return Ok(());
        }
        // Where guards are held, a guard is known to be one before it starts (X39).
        if let Some(point) = self
            .may_guard()
            .and_then(|declared| contract::undeclared(&points, &declared).map(str::to_owned))
        {
            return Err(PluginError::new(format!(
                "add-on `{}` wants to gate `{point}`, which it was not declared to guard: an \
                 add-on of the agent file says so with `gates = [\"{point}\"]` on its entry, \
                 and one loaded by an add-on may guard only what its loader may",
                self.name
            )));
        }
        let gates = ctx.injected::<Gates>(GATES)?;
        // A gate for a point nobody asks at would guard nothing, and say nothing about it.
        if let Some(unknown) = points.iter().find(|point| !gates.declared(point)) {
            return Err(PluginError::new(format!(
                "add-on `{}` wants to gate `{unknown}`, which is not a declared decision \
                 point; the points are: {}",
                self.name,
                gates.points().join(", ")
            )));
        }
        // An add-on's own tool calls and loads pass the gates, so it would be asked about them
        // while it runs. Gating a kind of call and making it are kept apart.
        if let Some((point, capability)) =
            contract::gates_its_own(&points, |capability| self.imports(capability))
        {
            return Err(PluginError::new(format!(
                "add-on `{}` gates `{point}` and imports `{capability}`: an add-on may \
                 decide such calls or make them, not both",
                self.name
            )));
        }
        let gate: Arc<dyn Gate> = Arc::new(WasmGate {
            instance: Arc::clone(instance),
            points,
        });
        gates.register(ctx, self.name.clone(), gate)?;
        Ok(())
    }
}

/// The `state` store of the add-on `name`, as its `state/set` and `state/remove` events in
/// the log behind `events` leave it.
fn stored_state(events: &EventStream, name: &str) -> Result<BTreeMap<String, String>, LogError> {
    /// How many events one read of the log asks for.
    const PAGE: usize = 1000;
    let source = Source::Plugin(name.to_owned());
    let mut writes = Vec::new();
    let mut query = Query::first(PAGE).topics("state/*");
    loop {
        let page = events.read_where(&query, |event| event.source == source)?;
        let full = page.len() >= PAGE;
        if let Some(last) = page.last() {
            query = query.after(last.id);
        }
        writes.extend(page);
        if !full {
            break;
        }
    }
    let mut store = BTreeMap::new();
    for event in writes {
        let Ok(payload) = serde_json::from_str::<Value>(&event.payload) else {
            continue;
        };
        let Some(key) = payload.get("key").and_then(Value::as_str) else {
            continue;
        };
        match (
            event.topic.as_str(),
            payload.get("value").and_then(Value::as_str),
        ) {
            (STATE_SET, Some(value)) => store.insert(key.to_owned(), value.to_owned()),
            (STATE_REMOVE, _) => store.remove(key),
            _ => None,
        };
    }
    Ok(store)
}

fn link_error(error: &wasmtime::Error) -> PluginError {
    PluginError::new(format!("{error:#}"))
}

/// `spec` with what an add-on said about its tool by name. A name this add-on host does not know,
/// or a value it cannot read, is passed over: a later world says more there.
fn said(spec: ToolSpec, more: &[types::NamedValue]) -> ToolSpec {
    let value = |name: &str| {
        more.iter()
            .find(|named| named.name == name)
            .map(|named| named.value.as_str())
    };
    let Some(tokens) = value(host::RESULT_TOKENS).and_then(|tokens| tokens.parse().ok()) else {
        return spec;
    };
    let keep = value(host::RESULT_KEEP)
        .and_then(Keep::parse)
        .unwrap_or_default();
    spec.result(tokens, keep)
}

/// Hand an event to an add-on's `on-event`, unless the add-on raised it itself. An add-on in
/// a call hears it when the call returns.
fn deliver(instance: &Instance, hearing: Option<&Hearing>, event: &Event) {
    if event.source == Source::Plugin(instance.name().to_owned()) {
        return;
    }
    // Where hearing is held to the grant (a prototype: D13), what it does not reach is left
    // out, as a read leaves it out.
    if hearing.is_some_and(|hearing| !hearing.hears(event)) {
        return;
    }
    if instance.too_deep(event.id) {
        // A cascade's own record is deeper still, so answering it with another would never
        // end for an add-on that listens to it.
        if event.topic == CASCADE {
            return;
        }
        let payload = format!(
            "{{\"add-on\":{},\"event\":{}}}",
            corduroy_core::json::string(instance.name()),
            event.id.get()
        );
        let stopped = Draft::new(Source::Harness, CASCADE)
            .cause(event.id)
            .payload(payload);
        drop(instance.events().emit(stopped));
        return;
    }
    instance.hear(Heard {
        cause: event.id,
        session: event.session.clone(),
        event: host::event_of(event),
    });
}

struct WasmTool {
    instance: Arc<Instance>,
    /// What the tool says of itself, under the name it is registered by.
    spec: ToolSpec,
    /// The name the add-on knows the tool by, which is the one it is called with.
    own: String,
}

impl Tool for WasmTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn call(&self, input: &str) -> Result<ToolOutput, ToolError> {
        let (result, returned) = self
            .instance
            .call(|add_on, store| {
                store.data_mut().returned = None;
                let result = add_on.call_call_tool(&mut *store, &self.own, input)?;
                Ok((result, store.data_mut().returned.take()))
            })
            .map_err(ToolError::Failed)?;
        result
            .map(|blocks| {
                let output: ToolOutput = blocks.into_iter().map(host::content_from).collect();
                output.with_returned(returned.unwrap_or_default())
            })
            .map_err(|error| match error {
                types::ToolError::UnknownTool(name) => ToolError::UnknownTool(name),
                types::ToolError::InvalidInput(reason) => ToolError::InvalidInput(reason),
                types::ToolError::Failed(reason) => ToolError::Failed(reason),
                types::ToolError::Denied(reason) => ToolError::Denied(reason),
            })
    }
}

struct WasmPrompt(Arc<Instance>);

impl PromptPart for WasmPrompt {
    fn render(&self) -> Option<String> {
        self.0
            .call(|add_on, store| add_on.call_prompt_part(store))
            .ok()
            .flatten()
    }
}

/// An add-on's `gate` export, asked only at the points the add-on listed.
struct WasmGate {
    instance: Arc<Instance>,
    points: Vec<String>,
}

impl Gate for WasmGate {
    fn check(&self, point: &str, request: &str) -> Option<Verdict> {
        if !self.points.iter().any(|guarded| guarded == point) {
            return None;
        }
        let verdict = self
            .instance
            .call(|add_on, store| add_on.call_gate(store, point, request));
        // A gate that cannot answer fails closed: a policy that trapped is no reason to let
        // through what it was there to stop.
        Some(match verdict {
            Ok(types::Verdict::Allow) => Verdict::Allow,
            Ok(types::Verdict::Ask(reason)) => Verdict::Ask(reason),
            Ok(types::Verdict::Deny(reason)) => Verdict::Deny(reason),
            Err(trapped) => Verdict::Deny(trapped),
        })
    }
}

/// A service the add-on provides, answered by its `handle-call` export.
struct WasmService {
    instance: Arc<Instance>,
    name: String,
}

impl Service for WasmService {
    fn call(&self, caller: &str, method: &str, payload: &str) -> Result<String, CallError> {
        let call = types::ServiceCall {
            caller: caller.to_owned(),
            service: self.name.clone(),
            method: method.to_owned(),
            payload: payload.to_owned(),
        };
        self.instance
            .call(|add_on, store| add_on.call_handle_call(store, &call))
            .map_err(CallError::Failed)?
            .map_err(|error| match error {
                types::CallError::Unknown(what) => CallError::Unknown(what),
                types::CallError::InvalidInput(reason) => CallError::InvalidInput(reason),
                types::CallError::Failed(reason) => CallError::Failed(reason),
                types::CallError::Denied(reason) => CallError::Denied(reason),
            })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_world_is_the_package_the_wit_file_names() {
        let wit = include_str!("../../../wit/corduroy.wit");
        assert!(
            wit.starts_with(&format!("package {};", super::WORLD)),
            "{wit:.40}"
        );
    }
}
