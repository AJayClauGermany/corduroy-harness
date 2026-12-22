//! What the agent has, as a front end reads it: the registries its plugins contributed to,
//! as they stand now. The page's counterpart of `corduroy check`.
//!
//! It only reads names and specs. Nothing here renders a prompt part or asks a model: those
//! may call into an add-on, and what the model was shown is in the log already
//! (`model/shown`), where the page reads it.

use std::sync::Arc;

use corduroy_backends::{KERNELS, Kernels};
use corduroy_harness::core::{
    Context, GATES, Gates, MODELS, Models, PluginError, SERVICES, Services, TOOLS, Tools,
};
use corduroy_harness::{
    FRONTS, Fronts, LAYERS, LOOPS, Layers, Loops, OPERATIONS, Operations, SHAPERS, Shapers,
};
use serde_json::{Value, json};

/// The names of the provisions [`Registries::injected`] takes, for the plugin's `inject`.
pub(super) const INJECTED: [&str; 10] = [
    TOOLS, GATES, KERNELS, SERVICES, MODELS, OPERATIONS, LOOPS, LAYERS, SHAPERS, FRONTS,
];

/// The registries the page reads.
pub(super) struct Registries {
    tools: Arc<Tools>,
    gates: Arc<Gates>,
    kernels: Arc<Kernels>,
    services: Arc<Services>,
    models: Arc<Models>,
    operations: Arc<Operations>,
    loops: Arc<Loops>,
    layers: Arc<Layers>,
    shapers: Arc<Shapers>,
    fronts: Arc<Fronts>,
}

impl Registries {
    /// The registries, as provided to the plugin behind `ctx`.
    ///
    /// # Errors
    ///
    /// If one of [`INJECTED`] is not provided.
    pub(super) fn injected(ctx: &Context<'_>) -> Result<Self, PluginError> {
        Ok(Self {
            tools: ctx.injected(TOOLS)?,
            gates: ctx.injected(GATES)?,
            kernels: ctx.injected(KERNELS)?,
            services: ctx.injected(SERVICES)?,
            models: ctx.injected(MODELS)?,
            operations: ctx.injected(OPERATIONS)?,
            loops: ctx.injected(LOOPS)?,
            layers: ctx.injected(LAYERS)?,
            shapers: ctx.injected(SHAPERS)?,
            fronts: ctx.injected(FRONTS)?,
        })
    }

    /// What the agent has now, as JSON: every tool with its spec, every gate and decision
    /// point, and the names in each other registry.
    pub(super) fn shown(&self) -> Value {
        let tools: Vec<Value> = self
            .tools
            .specs()
            .into_iter()
            .map(|spec| {
                let schema = serde_json::from_str(&spec.input_schema)
                    .unwrap_or(Value::String(spec.input_schema));
                json!({
                    "name": spec.name,
                    "description": spec.description,
                    "input_schema": schema,
                    "read_only": spec.read_only,
                    "replay_safe": spec.replay_safe,
                })
            })
            .collect();
        let points: Vec<Value> = self
            .gates
            .points()
            .into_iter()
            .map(|point| {
                let description = self.gates.describe(&point);
                json!({"name": point, "description": description.as_deref()})
            })
            .collect();
        json!({
            "tools": tools,
            "gates": self.gates.names(),
            "points": points,
            "models": self.models.names(),
            "kernels": self.kernels.names(),
            "services": self.services.names(),
            "steps": self.operations.names(),
            "loops": self.loops.names(),
            "layers": self.layers.names(),
            "shapers": self.shapers.names(),
            "fronts": self.fronts.names(),
        })
    }
}
