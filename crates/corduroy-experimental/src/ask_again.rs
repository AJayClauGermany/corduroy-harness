//! `x-ask-again`: a layer that looks at the model's answer before it is recorded, and asks
//! again, once or a few times, where the answer calls a tool it was not offered.
//!
//! **A prototype** of one answer to G28 in `docs/open-questions.md` (can a loop ask the
//! model and look before the answer is recorded?); X34 in `docs/prototypes.md` says what it
//! found. An answer whose every call is to a tool the request offered, with an input that is
//! a JSON object, is left at [`Due::Keep`] and recorded as the standard step records it. Any
//! other is set aside ([`Effect::aside`]): in the log as `model/aside`, outside the
//! conversation, its cost counted. The next step asks the model again, and at [`Due::Shape`]
//! its request gets a note after the conversation that says what was wrong, read back from
//! the session. The last time it may be asked, its answer is kept whatever it holds, so the
//! run goes on as it would have and the tool's error result tells the model.
//!
//! What it trades against the standard step: a bad call never reaches the conversation, so
//! the model is not shown it and its error result at every later request; and a request is
//! made again, whole, for each answer set aside.

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use corduroy_harness::core::{Message, ModelReply, Plugin, plugin_fn};
use corduroy_harness::{
    Due, Effect, HarnessError, LAYERS, Layer, Layers, Run, Session, Shaped, Taken,
};
use serde_json::Value;

/// The name the layer is registered under, unless the entry is named otherwise.
pub const ASK_AGAIN: &str = "ask-again";

/// How many times the model is asked again, unless the entry says.
pub const TIMES: usize = 1;

/// The extension, as the plugin `name`: the layer, registered in [`Layers`] under `name`,
/// which asks again `times` times at most before an answer is kept.
#[must_use]
pub fn ask_again(name: impl Into<String>, times: usize) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[LAYERS], move |ctx| {
        let asks = AskAgain {
            name: name.clone(),
            times,
        };
        ctx.injected::<Layers>(LAYERS)?
            .register(ctx, name.clone(), Arc::new(asks))?;
        Ok(())
    })
}

/// The layer.
#[derive(Debug, Clone)]
pub struct AskAgain {
    /// The name it is registered under, which the answers it sets aside carry.
    name: String,
    /// How many times it asks again at most.
    times: usize,
}

impl AskAgain {
    /// What was wrong with each answer this layer set aside since the last message.
    fn asides<'a>(&'a self, session: &'a Session) -> impl DoubleEndedIterator<Item = &'a str> {
        session
            .asides()
            .iter()
            .filter(|aside| aside.by == self.name)
            .map(|aside| aside.why.as_str())
    }
}

#[async_trait]
impl Layer for AskAgain {
    async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        let session = run.session();
        Ok(match due {
            Due::Keep { asked, reply } if self.asides(&session).count() < self.times => {
                wrong(asked, reply).map_or(Taken::Left, |why| {
                    Taken::Record(Effect::aside(reply.clone(), &self.name, &why))
                })
            }
            Due::Shape(shaped) => self
                .asides(&session)
                .next_back()
                .map_or(Taken::Left, |why| {
                    let mut request = shaped.request.clone();
                    request.messages.push(Message::user().text(why));
                    Taken::Changed(request)
                }),
            _ => Taken::Left,
        })
    }
}

/// What is wrong with `reply` to `shaped`, if anything: a call to a tool the request did
/// not offer, or one whose input is not a JSON object.
fn wrong(shaped: &Shaped, reply: &ModelReply) -> Option<String> {
    let offered: BTreeSet<&str> = shaped
        .request
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect();
    reply.message.tool_calls().find_map(|call| {
        if !offered.contains(call.name.as_str()) {
            let tools = offered.iter().copied().collect::<Vec<_>>().join(", ");
            return Some(format!(
                "Your last answer called `{}`, which is not one of your tools. Your tools are: \
                 {tools}. Answer again, calling only those.",
                call.name
            ));
        }
        let object =
            serde_json::from_str::<Value>(&call.input).is_ok_and(|input| input.is_object());
        (!object).then(|| {
            format!(
                "Your last answer called `{}` with an input that is not a JSON object. Answer \
                 again, with the input as one JSON object.",
                call.name
            )
        })
    })
}
