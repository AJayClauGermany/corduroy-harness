//! What a running tool call tells of how far it has got: shown on the live channel, and
//! checkpointed now and then in the log as `tool/progress`.
//!
//! **A prototype, promised to nobody** (E14 in `docs/open-questions.md`; X33 in
//! `docs/prototypes.md`). A tool reports through its current call
//! ([`corduroy_core::call::progress`]); the harness hands each call it runs a reporter
//! where the host turned this on
//! ([`Harness::with_tool_progress`](crate::Harness::with_tool_progress)). Each report is
//! shown to whoever watches the session ([`Seen::Progress`]) and kept, at the grain of the
//! harness's [`Checkpoints`], as a `tool/progress` holding what was reported since the
//! one before. Like a model's checkpoints it is not part of the conversation: the model
//! is shown the call's result and nothing else.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::sync::Arc;
use core::mem;
#[cfg(feature = "std")]
use std::time::Instant;

use corduroy_core::call::Progress;
use corduroy_core::sync::Lock;
use serde_json::json;

use crate::hearing::Checkpoints;
use crate::live::Seen;
use crate::outside::Outside;
use crate::session::{Journal, TOOL_PROGRESS};

/// How many bytes of a call's reports go into one checkpoint where there is no clock to go
/// by.
#[cfg(not(feature = "std"))]
const CHECKPOINT_BYTES: usize = 8 * 1024;

/// Takes the reports of one tool call: shows each, and checkpoints them now and then.
pub(crate) struct Reporter {
    journal: Arc<Journal>,
    outside: Arc<Outside>,
    call: String,
    checkpoints: Checkpoints,
    kept: Lock<Kept>,
}

/// What a call reported since its last checkpoint.
#[derive(Default)]
struct Kept {
    since: String,
    /// When the last checkpoint was written, or the first report came.
    #[cfg(feature = "std")]
    marked: Option<Instant>,
}

impl Reporter {
    /// A reporter for the call `call` of `journal`'s session.
    pub(crate) fn new(
        journal: Arc<Journal>,
        outside: Arc<Outside>,
        call: &str,
        checkpoints: Checkpoints,
    ) -> Self {
        Self {
            journal,
            outside,
            call: call.to_owned(),
            checkpoints,
            kept: Lock::default(),
        }
    }
}

impl Kept {
    /// Whether a checkpoint is due now; if so, it is taken to be written.
    #[cfg(feature = "std")]
    fn due(&mut self, checkpoints: Checkpoints) -> bool {
        let Checkpoints::Every(interval) = checkpoints else {
            return false;
        };
        let now = Instant::now();
        // The first report starts the clock.
        let since = *self.marked.get_or_insert(now);
        let due = interval.is_zero() || now.duration_since(since) >= interval;
        if due {
            self.marked = Some(now);
        }
        due
    }

    /// Whether a checkpoint is due now.
    #[cfg(not(feature = "std"))]
    const fn due(&self, checkpoints: Checkpoints) -> bool {
        let Checkpoints::Every(interval) = checkpoints else {
            return false;
        };
        interval.is_zero() || self.since.len() >= CHECKPOINT_BYTES
    }
}

impl Progress for Reporter {
    fn report(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        let seen = Seen::Progress {
            call: self.call.clone(),
            text: text.to_owned(),
        };
        self.outside.live.tell(self.journal.id(), &seen);
        let checkpoint = self.kept.with(|kept| {
            kept.since.push_str(text);
            kept.due(self.checkpoints)
                .then(|| mem::take(&mut kept.since))
        });
        if let Some(text) = checkpoint {
            // A checkpoint that cannot be stored is lost; the call's result is not, and a
            // stream that refused it is closed, which the call's own trail reports.
            drop(
                self.journal
                    .noted(TOOL_PROGRESS, &json!({"id": self.call, "text": text})),
            );
        }
    }
}
