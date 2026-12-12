//! A timer the host hands the harness: "wake me after this long".
//!
//! **A prototype, promised to nobody** (G26 in `docs/open-questions.md`, where the loop gets
//! what a runtime gives; `docs/prototypes.md`, X44, says what it found).
//!
//! The loop chooses no executor, and so has no timer of its own. With the `std` feature it
//! starts a thread that sleeps for each limit of time; without it, a run's time limit is
//! read from the event stream's clock (the one a host hands in) between steps, and a model's
//! answer under way is not cut short at the run's time. A web page that drives the loop
//! kept a timer of its own to cut that answer at the deadline.
//!
//! A [`Timer`] is the one thing that was missing: given a moment's distance and a waker, it
//! wakes the waker once that long has passed. The harness reads the time from its own clock
//! (the system's with `std`, the event stream's without), so the timer only has to wake, and
//! need not agree with the clock to the millisecond: a wake that comes early is looked at
//! and the timer asked again. Handed in with [`Harness::with_timer`](crate::Harness::with_timer),
//! it takes the place of the thread a model request's time limit would start, on any build.

use alloc::sync::Arc;
use alloc::task::Wake;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::Waker;
use core::time::Duration;

use corduroy_core::sync::Lock;

/// Wakes a task after a while. A prototype: see [the module](self).
///
/// The host's own timer: tokio's `sleep`, a web page's `setTimeout`, a device's hardware
/// timer. It must not block, and it may be called from any thread the loop runs on.
pub trait Timer: Send + Sync {
    /// Wake `waker` once `after` has passed, or later. Waking it early is allowed (the
    /// harness looks at its clock and asks again), and waking it after nobody waits for it
    /// any more does nothing.
    fn wake_after(&self, after: Duration, waker: Waker);
}

impl<F> Timer for F
where
    F: Fn(Duration, Waker) + Send + Sync,
{
    fn wake_after(&self, after: Duration, waker: Waker) {
        self(after, waker);
    }
}

/// What one wait for a moment hands the [`Timer`]: a waker that notes it rang, and then
/// wakes whichever task waits now.
pub(crate) struct Bell {
    rang: AtomicBool,
    waiting: Lock<Option<Waker>>,
}

impl Bell {
    /// A bell nobody has asked the timer to ring yet.
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            rang: AtomicBool::new(true),
            waiting: Lock::new(None),
        })
    }

    /// Leave `waker` to be woken, and say whether the timer is to be asked (again): it is
    /// once at first, and again only after it rang.
    pub(crate) fn wait(&self, waker: &Waker) -> bool {
        self.waiting.with(|waiting| {
            if !waiting.as_ref().is_some_and(|left| left.will_wake(waker)) {
                *waiting = Some(waker.clone());
            }
        });
        self.rang.swap(false, Ordering::SeqCst)
    }
}

impl Wake for Bell {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.rang.store(true, Ordering::SeqCst);
        if let Some(waker) = self.waiting.with(Option::take) {
            waker.wake();
        }
    }
}
