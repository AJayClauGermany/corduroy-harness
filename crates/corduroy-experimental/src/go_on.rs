//! `x-go-on`: a model whose answer was cut off is asked to go on from where it stopped.
//!
//! **A prototype** of one answer to G10 in `docs/open-questions.md` (what the loop does
//! with why the model stopped). A run whose answer was cut off at the most its model may
//! write ends as `cut-off`, and what to do then is policy, "for a step of the loop an
//! extension adds". This is that step: a [`Layer`] that, a few times at most, answers a run
//! about to end as cut off with a request to go on. Nothing is promised of it; `docs/prototypes.md`
//! says what it found.

use std::sync::Arc;

use async_trait::async_trait;
use corduroy_harness::core::{Message, Plugin, Role, plugin_fn};
use corduroy_harness::{
    Due, Effect, End, HarnessError, LAYERS, Layer, Layers, Run, Session, Taken,
};

/// What a model is told when its answer was cut off.
pub const GO_ON: &str = "Your last reply was cut off at the most you may write in one reply. \
     Go on from exactly where it stopped, without repeating what you already wrote. If you \
     were about to call a tool, call it now.";

/// How many times in a row a model is asked to go on, unless the entry says.
pub const TIMES: usize = 2;

/// The extension, as the plugin `name`. Its layer is registered under `name`,
/// and leaves with it. A model is asked to go on `times` times in a row at most; the run then ends as
/// cut off, as it would have.
#[must_use]
pub fn go_on(name: impl Into<String>, times: usize) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[LAYERS], move |ctx| {
        ctx.injected::<Layers>(LAYERS)?
            .register(ctx, name.clone(), Arc::new(GoOn { times }))?;
        Ok(())
    })
}

/// Asks for the rest of an answer that was cut off.
struct GoOn {
    times: usize,
}

#[async_trait]
impl Layer for GoOn {
    async fn take(&self, run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        Ok(match due {
            Due::End(End::CutOff) if asked(&run.session()) < self.times => {
                Taken::Record(vec![Effect::from(Message::user().text(GO_ON))])
            }
            _ => Taken::Left,
        })
    }
}

/// How many times in a row the model of `session` has been asked to go on: the requests
/// to go on since a person last said anything else.
fn asked(session: &Session) -> usize {
    session
        .conversation()
        .iter()
        .rev()
        .filter(|message| message.role == Role::User && !message.is_tool_results())
        .take_while(|message| message.text_content() == GO_ON)
        .count()
}
