//! `x-layers`: a loop made of other loops, each taking the part of the standard step it
//! changes.
//!
//! **A prototype** of one answer to G5 in `docs/open-questions.md` (which of the loop's
//! types are in the stable set, and what a loop may answer with); X35 in
//! `docs/prototypes.md` says what it found. A loop that changes one part of the standard
//! step takes only that part ([`Loop::take`]) and leaves the rest. This one asks the
//! loops it names, in order, at every step ([`Run::take_with`]): what the standard step
//! would do is offered to each, the first that takes it makes the step, and what none
//! takes is done as the standard step would. So `x-together`, which takes the calls, and
//! `x-ask-again`, which takes asking the model, are on together.
//!
//! The loops are looked up by name in [`Loops`] at every step, as the harness looks up its
//! own, never held: a layer whose plugin is unloaded is gone from the next step. A layer
//! that is not there ends the run as failed, as a loop the harness cannot find does.

use std::sync::Arc;

use async_trait::async_trait;
use corduroy_harness::core::{Plugin, plugin_fn};
use corduroy_harness::{End, HarnessError, LOOPS, Loop, Loops, Run, Step};

/// The name the loop is registered under, unless the entry is named otherwise.
pub const LAYERS: &str = "layers";

/// The extension, as the plugin `name`: the loop, registered in [`Loops`] under `name`,
/// which takes each step with the loops named `layers`, in that order.
#[must_use]
pub fn layers(name: impl Into<String>, layers: Vec<String>) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[LOOPS], move |ctx| {
        let loops = ctx.injected::<Loops>(LOOPS)?;
        let layered = Layers {
            loops: Arc::clone(&loops),
            layers: layers.clone(),
        };
        loops.register(ctx, name.clone(), Arc::new(layered))?;
        Ok(())
    })
}

/// The loop.
struct Layers {
    /// Where the layers are looked up.
    loops: Arc<Loops>,
    /// Their names, in the order each is offered what is due.
    layers: Vec<String>,
}

#[async_trait]
impl Loop for Layers {
    async fn step(&self, run: &Run<'_>) -> Result<Step, HarnessError> {
        let mut found = Vec::with_capacity(self.layers.len());
        for name in &self.layers {
            let Some(layer) = self.loops.get(name) else {
                let reason = format!("no loop is registered as `{name}`, a layer of this one");
                return Ok(Step::End(End::Failed(reason)));
            };
            found.push(layer);
        }
        let offered: Vec<&dyn Loop> = found.iter().map(AsRef::as_ref).collect();
        run.take_with(&offered).await
    }
}
