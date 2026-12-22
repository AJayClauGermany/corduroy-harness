//! Shaping a request: changing what the model is sent, and not the record.
//!
//! What the model is sent is the session's projection, which only a `compaction` event
//! changes. Other ways of keeping a context small or cheap (dropping old tool results,
//! trimming images, adding a reminder) change what is *sent* and not what happened. Each is
//! a [`Layer`] at [`Due::Shape`]: handed the request the loop is about to make, it gives
//! back the one to send. One that does nothing else is a function, by [`shape_fn`].
//!
//! A shaped request may differ in its messages, its system prompt and the tools it offers.
//! It is for the same model: a session keeps the one it has. What was done is in the record
//! as far as a review needs: a shaped `model/request` names the layers that changed it
//! (`shaped`) and what the messages it carried came to (`messages_hash`).
//!
//! ```
//! use std::sync::Arc;
//! use corduroy_harness::scripted::{ScriptedProvider, say};
//! use corduroy_harness::{Harness, shape_fn};
//!
//! # tokio::runtime::Runtime::new()?.block_on(async {
//! let harness = Harness::new(Arc::new(ScriptedProvider::new([say("one"), say("two")])))?;
//! // Send only the last message.
//! let latest = shape_fn(|_run, mut request| {
//!     request.messages = request.messages.split_off(request.messages.len().saturating_sub(1));
//!     request
//! });
//! harness.layers().insert("latest", Arc::new(latest))?;
//!
//! harness.run("first").await?;
//! harness.run("second").await?;
//! // The record holds the whole conversation, whatever was sent.
//! assert_eq!(harness.journal(&corduroy_harness::MAIN.into())?.session().conversation().len(), 4);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! # })?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use async_trait::async_trait;
use corduroy_core::ModelRequest;

use crate::harness::HarnessError;
use crate::layer::{Due, Layer, Taken};
use crate::loops::Run;

/// A [`Layer`] that changes the request and does nothing else.
///
/// `shape` is handed the run and the request at [`Due::Shape`], and gives back the one to
/// send. Giving it back as it came changes nothing. It is called on the loop's own thread
/// before every request, so it does little.
pub fn shape_fn<F>(shape: F) -> impl Layer + 'static
where
    F: Fn(&Run<'_>, ModelRequest) -> ModelRequest + Send + Sync + 'static,
{
    ShapeFn(shape)
}

/// See [`shape_fn`].
struct ShapeFn<F>(F);

#[async_trait]
impl<F> Layer for ShapeFn<F>
where
    F: Fn(&Run<'_>, ModelRequest) -> ModelRequest + Send + Sync,
{
    async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        Ok(match due {
            Due::Shape(shaped) => Taken::Changed((self.0)(run, shaped.request.clone())),
            _ => Taken::Left,
        })
    }
}

/// One plugin's part of the system prompt, as rendered for a request.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PromptText {
    /// The name the part is registered under.
    pub name: String,
    /// What it said.
    pub text: String,
    /// Whether it says its text may differ at the next request
    /// ([`PromptPart::varies`](corduroy_core::PromptPart::varies)).
    pub varies: bool,
}

/// A request as the layers left it: what to send, and which of them
/// changed it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Shaped {
    /// The request to send.
    pub request: ModelRequest,
    /// The names of what changed the request, in the order they ran. Empty for a request
    /// that is the session's projection as the harness made it.
    pub by: Vec<String>,
    /// The host's text, which the system prompt starts with
    /// ([`Harness::with_system_prompt`](crate::Harness::with_system_prompt)).
    pub host: String,
    /// The parts the request's system prompt is made of after the host's text, in the order
    /// they are in. Empty once the system prompt has been changed, when they no longer say
    /// what it holds.
    pub prompt: Vec<PromptText>,
}

impl Shaped {
    /// `request` as nobody shaped it.
    #[must_use]
    pub const fn plain(request: ModelRequest) -> Self {
        Self {
            request,
            by: Vec::new(),
            prompt: Vec::new(),
            host: String::new(),
        }
    }

    /// `request`, whose system prompt is still to be written, with one made of the text
    /// `host` and then `prompt`.
    pub(crate) fn drafted(request: ModelRequest, host: String, prompt: Vec<PromptText>) -> Self {
        let mut shaped = Self {
            request,
            by: Vec::new(),
            prompt: Vec::new(),
            host,
        };
        shaped.request = shaped.arranged(&prompt);
        shaped.prompt = prompt;
        shaped
    }

    /// The request with its system prompt made of the host's text and then `parts`, in the
    /// order given: how a layer sends the [parts](Self::prompt) in another order.
    #[must_use]
    pub fn arranged(&self, parts: &[PromptText]) -> ModelRequest {
        let host = (!self.host.is_empty()).then_some(self.host.as_str());
        let mut request = self.request.clone();
        request.system = host
            .into_iter()
            .chain(parts.iter().map(|part| part.text.as_str()))
            .collect::<Vec<_>>()
            .join("\n\n");
        request
    }

    /// Go on with `request`, as what is named `name` left it. The model is the session's,
    /// and not for what shapes a request to choose.
    pub(crate) fn change(&mut self, name: &str, mut request: ModelRequest) {
        request.model.clone_from(&self.request.model);
        if request == self.request {
            return;
        }
        if request.system != self.request.system {
            self.prompt.clear();
        }
        self.by.push(name.to_owned());
        self.request = request;
    }
}
