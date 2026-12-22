//! One way to take part in a step: a layer, asked about what the step is about to do.
//!
//! Saying what to record, changing what the model is sent, making the calls or asking the
//! model in another way: whatever a plugin or the host adds to a run's steps, it adds as a
//! [`Layer`]. A plugin registers one in [`Layers`] through its context, and it leaves with
//! the plugin; the host puts one in with [`Harness::layers`](crate::Harness::layers).
//!
//! A step of the [standard loop](crate::StandardLoop) goes from one *point* to the next, and
//! at each it asks every [`Layer`] in the [`Layers`] registry, in name order. [`Due`] says
//! which point it is, and holds what the step is about to do there:
//!
//! | [`Due`] | The step is about to | A layer here can |
//! | --- | --- | --- |
//! | [`Gate`](Due::Gate) | put the calls the model asked for to the gates | answer a call itself, so that no gate is asked |
//! | [`Calls`](Due::Calls) | make them, the gates having let them through | make them its own way |
//! | [`Wait`](Due::Wait) | wait for a person or a signal | record something first |
//! | [`End`](Due::End) | end the run | say something that keeps it going |
//! | [`Shape`](Due::Shape) | settle what the model is sent | change the request |
//! | [`Ask`](Due::Ask) | send it | ask its own way |
//! | [`Keep`](Due::Keep) | keep the model's answer | set it aside, so that it is asked for again |
//!
//! A layer looks and answers with a [`Taken`]: it leaves the point to the next layer,
//! changes the request, says what to record, or does the whole step. The first to do more
//! than leave or change has made the step, and the next step begins again from the log. What
//! nobody takes, the standard step does.
//!
//! Three things hold whatever the layers are. A layer is lent what is due and cannot alter
//! it, but for the request at `Shape`: the calls the gates are asked about are the model's,
//! and so are the calls that are made and the answer that is kept. The gates are asked
//! between `Gate` and `Calls`, whatever the layers left; a layer that makes a call makes it
//! at `Calls`, since at any other point no gate has been asked. And a layer keeps nothing
//! the log does not hold: an answer set aside is read back from the
//! [session](crate::Session::asides) at the next step.
//!
//! # Being hooked into
//!
//! A layer that others may want to take part in says so with what every plugin has, and
//! never knows who answers: a decision point of its own
//! ([`Gates::declare`](corduroy_core::Gates::declare)) where another plugin may refuse, a
//! [service](corduroy_core::Service) it calls by name where another plugin does part of the
//! work ([`Run::call_service`]), and an event of its own where others only need to know.
//! Compaction is one, in the standard extensions: the layer decides where to cut, and the
//! plugin that provides the service [`COMPACTION`](crate::COMPACTION) decides when and writes
//! the summary.
//!
//! Layers are native code and run with the host's authority; an add-on takes part in a step
//! through gates, tools, events and the services layers call.
//!
//! ```
//! use std::sync::Arc;
//! use corduroy_harness::core::Message;
//! use corduroy_harness::scripted::{ScriptedProvider, say};
//! use corduroy_harness::{Due, Effect, Harness, HarnessError, Layer, Run, Taken};
//!
//! /// Ask for the tests to be run once, before the run may end.
//! struct Tested;
//!
//! #[async_trait::async_trait]
//! impl Layer for Tested {
//!     async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
//!         if !matches!(due, Due::End(_)) || run.session().model_turns() > 1 {
//!             return Ok(Taken::Left);
//!         }
//!         let ask = Message::user().text("Run the tests before you finish.");
//!         Ok(Taken::Record(vec![Effect::from(ask)]))
//!     }
//! }
//!
//! # tokio::runtime::Runtime::new()?.block_on(async {
//! let model = Arc::new(ScriptedProvider::new([say("Done."), say("Tested, and done.")]));
//! let harness = Harness::new(model)?;
//! harness.layers().insert("tested", Arc::new(Tested))?;
//!
//! let outcome = harness.run("fix it").await?;
//! assert_eq!(outcome.status.to_string(), "finished: Tested, and done.");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! # })?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use async_trait::async_trait;
use corduroy_core::{ModelReply, ModelRequest, Registry, ToolCall};

use crate::harness::HarnessError;
use crate::loops::{Run, Step};
use crate::session::{Effect, End};
use crate::shape::Shaped;

/// Name under which the harness provides the [`Layers`] registry.
pub const LAYERS: &str = "layers";

/// The registry of every layer, by name. They are asked in name order.
pub type Layers = Registry<dyn Layer>;

/// Something that takes part in the steps of a run. See [the module](self).
#[async_trait]
pub trait Layer: Send + Sync {
    /// Look at `due`, what the step is about to do, and say what becomes of it. A layer
    /// leaves every point it does not name.
    ///
    /// # Errors
    ///
    /// An error is a broken pipeline: the run stops and its caller gets it. A failure the
    /// model or a person should hear of is something to record, or an
    /// [`End::Failed`].
    async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError>;
}

/// The point a step has come to, and what it is about to do there. See [the module](self).
#[derive(Debug)]
#[non_exhaustive]
pub enum Due {
    /// Put the calls the model asked for to the gates.
    Gate(Vec<ToolCall>),
    /// Make the calls the model asked for: the gates let them through.
    Calls(Vec<ToolCall>),
    /// Wait, in the log, for a person or a signal.
    Wait,
    /// End the run, as this.
    End(End),
    /// Settle what the model is sent. The one point where what is due can be
    /// [changed](Taken::Changed).
    Shape(Shaped),
    /// Ask the model, with the request as it was settled.
    Ask(Shaped),
    /// Keep what the model answered.
    Keep {
        /// What it was asked.
        asked: Shaped,
        /// Its answer, not recorded yet.
        reply: ModelReply,
    },
}

impl Due {
    /// Go on with `request`, as the layer `name` left it, or say why that cannot be: the
    /// request is settled at [`Shape`](Self::Shape) and nowhere else.
    pub(crate) fn change(&mut self, name: &str, request: ModelRequest) -> Result<(), String> {
        if let Self::Shape(shaped) = self {
            shaped.change(name, request);
            return Ok(());
        }
        Err(format!(
            "the layer `{name}` changed the request at `{}`, and only `Shape` is where it can \
             be changed",
            self.name()
        ))
    }

    /// The point's name, for a message.
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::Gate(_) => "Gate",
            Self::Calls(_) => "Calls",
            Self::Wait => "Wait",
            Self::End(_) => "End",
            Self::Shape(_) => "Shape",
            Self::Ask(_) => "Ask",
            Self::Keep { .. } => "Keep",
        }
    }
}

/// What a layer made of a point ([`Layer::take`]).
#[derive(Debug)]
#[non_exhaustive]
pub enum Taken {
    /// It leaves it to the next layer, and to the standard step after them all.
    Left,
    /// Go on with this request in the place of the one at [`Due::Shape`]. The next layer is
    /// asked about it, and the record of the request names the layers that changed it. The
    /// model it is for is the session's, and is not changed. Said at any other point, it
    /// ends the run as failed.
    Changed(ModelRequest),
    /// Record these as one commit. That is the step, under the layer's name, and the run
    /// goes on with the next.
    Record(Vec<Effect>),
    /// It did it, with the parts [`Run`] offers, and this is the step.
    Step(Step),
}
