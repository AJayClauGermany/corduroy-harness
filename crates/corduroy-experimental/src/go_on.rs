//! `x-go-on`: a model whose answer was cut off is asked to go on from where it stopped.
//!
//! **A prototype** of one answer to G10 in `docs/open-questions.md` (what the loop does
//! with why the model stopped). A run whose answer was cut off at the most its model may
//! write ends as `cut-off`, and what to do then is policy, "for a step of the loop an
//! extension adds". This is that step: an [`Operation`] that, a few times at most, answers
//! a cut-off reply with a request to go on. Nothing is promised of it; `docs/prototypes.md`
//! says what it found.

use std::sync::Arc;

use async_trait::async_trait;
use corduroy_harness::core::{Message, Plugin, Role, StopReason, plugin_fn};
use corduroy_harness::{Effect, Next, OPERATIONS, Operation, Operations, Session};

/// What a model is told when its answer was cut off.
pub const GO_ON: &str = "Your last reply was cut off at the most you may write in one reply. \
     Go on from exactly where it stopped, without repeating what you already wrote. If you \
     were about to call a tool, call it now.";

/// How many times in a row a model is asked to go on, unless the entry says.
pub const TIMES: usize = 2;

/// The extension, as the plugin `name`. Its step is `<name>/cut-off`, and leaves the loop
/// with it. A model is asked to go on `times` times in a row at most; the run then ends as
/// cut off, as it would have.
#[must_use]
pub fn go_on(name: impl Into<String>, times: usize) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[OPERATIONS], move |ctx| {
        let step = format!("{name}/cut-off");
        let asks = GoOn {
            name: step.clone(),
            times,
        };
        ctx.injected::<Operations>(OPERATIONS)?
            .register(ctx, step, Arc::new(asks))?;
        Ok(())
    })
}

/// Asks for the rest of an answer that was cut off.
struct GoOn {
    name: String,
    times: usize,
}

#[async_trait]
impl Operation for GoOn {
    fn name(&self) -> &str {
        &self.name
    }

    async fn run(&self, session: &Session) -> anyhow::Result<Next> {
        let cut_off = session.answer().is_some() && session.stopped() == Some(StopReason::Limit);
        Ok(if cut_off && asked(session) < self.times {
            Next::Continue(vec![Effect::from(Message::user().text(GO_ON))])
        } else {
            Next::Pass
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
