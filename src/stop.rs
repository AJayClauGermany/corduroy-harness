//! Asking a run to stop: the flag a run, its sub-agents and its tools share. See
//! [`Harness::stop`](crate::Harness::stop).
//!
//! Waiting for a stop needs no particular executor: whoever waits leaves its waker, and
//! asking wakes them all.
//!
//! The same flag knows since when the run has been driven, which is what a run's time limit
//! is held against ([`Harness::with_time_limit`](crate::Harness::with_time_limit)): by the
//! system's clock with the `std` feature, and without it by the event stream's
//! ([`EventStream::now`](corduroy_core::EventStream::now)), the clock a host hands in. Only
//! the system's rings an alarm: without `std` the limit is looked at between steps, and a
//! model's answer under way is not cut short.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::future::poll_fn;
use core::mem;
use core::pin::pin;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::{Poll, Waker};
use core::time::Duration;
#[cfg(feature = "std")]
use std::thread::{self, JoinHandle};
#[cfg(feature = "std")]
use std::time::Instant;

use corduroy_core::sync::Lock;

use crate::timer::{Bell, Timer};

/// Shared by a run, the child sessions it runs and the tools it calls: once asked, each of
/// them finishes what it can and the run ends as stopped.
#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "std"), derive(Default))]
pub(crate) struct Stop {
    flag: Arc<AtomicBool>,
    /// The tasks waiting in [`asked_now`](Self::asked_now), to wake when the run is asked.
    waiting: Arc<Lock<Vec<Waker>>>,
    /// When whoever drives the run took it on.
    #[cfg(feature = "std")]
    began: Instant,
    /// When whoever drives the run took it on, by the event stream's clock, in
    /// milliseconds: `None` where nobody said.
    #[cfg(not(feature = "std"))]
    began: Option<u64>,
}

#[cfg(feature = "std")]
impl Default for Stop {
    fn default() -> Self {
        Self {
            flag: Arc::default(),
            waiting: Arc::default(),
            began: Instant::now(),
        }
    }
}

impl Stop {
    /// A stop for a run taken on now. Where there is no system clock, `now` reads the event
    /// stream's (in milliseconds), and the run's time limit is held against that.
    #[cfg(not(feature = "std"))]
    pub(crate) fn begun(now: impl FnOnce() -> u64) -> Self {
        Self {
            began: Some(now()),
            ..Self::default()
        }
    }

    /// A stop for a run taken on now, by the system's clock: `now` is not read.
    #[cfg(feature = "std")]
    pub(crate) fn begun(now: impl FnOnce() -> u64) -> Self {
        drop(now);
        Self::default()
    }

    /// Ask the run to stop. Whatever waits in [`asked_now`](Self::asked_now) wakes.
    pub(crate) fn ask(&self) {
        // Through the core, so that work told of a stop ([`corduroy_core::call::on_stop`],
        // a prototype: X32) hears of it now.
        corduroy_core::call::stop(&self.flag);
        // Woken outside the lock: a waker may run code that looks at this stop again.
        for waker in self.waiting.with(mem::take) {
            waker.wake();
        }
    }

    /// Whether the run was asked to stop.
    pub(crate) fn asked(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    /// The flag tools are given, through their current call
    /// ([`corduroy_core::call::stopping`]).
    pub(crate) fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.flag)
    }

    /// Wait until the run is asked to stop; at once if it already was.
    pub(crate) async fn asked_now(&self) {
        poll_fn(|cx| {
            if self.asked() {
                return Poll::Ready(());
            }
            self.waiting.with(|waiting| leave(waiting, cx.waker()));
            // Asked between the first look and leaving the waker: do not sleep through it.
            if self.asked() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }

    /// Wait for `work`, unless the run is asked to stop first: then `None`, and `work` is
    /// dropped unfinished.
    pub(crate) async fn unless_asked<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        let mut asked = pin!(self.asked_now());
        let mut work = pin!(work);
        poll_fn(|cx| {
            if asked.as_mut().poll(cx).is_ready() {
                return Poll::Ready(None);
            }
            work.as_mut().poll(cx).map(Some)
        })
        .await
    }
}

impl Stop {
    /// Whether the run has been driven for `limit`, by whoever took it on with this stop,
    /// by the system's clock: `now` is not read.
    #[cfg(feature = "std")]
    pub(crate) fn driven_for(&self, limit: Duration, now: impl FnOnce() -> u64) -> bool {
        drop(now);
        self.began.elapsed() >= limit
    }

    /// Whether the run has been driven for `limit`, by the event stream's clock, which `now`
    /// reads: never where the stop was not stamped with a start ([`begun`](Self::begun)), or
    /// the clock stands still (no clock was given).
    #[cfg(not(feature = "std"))]
    pub(crate) fn driven_for(&self, limit: Duration, now: impl FnOnce() -> u64) -> bool {
        self.began.is_some_and(|began| past(began, now(), limit))
    }

    /// Wait for `work`, unless the run has been driven for `limit` first: then `None`, and
    /// `work` is dropped unfinished. Without a limit, or without a clock, `work` is simply
    /// waited for.
    pub(crate) async fn within<T>(
        &self,
        limit: Option<Duration>,
        work: impl Future<Output = T>,
    ) -> Option<T> {
        #[cfg(feature = "std")]
        if let Some(alarm) = limit.and_then(|limit| Alarm::at(self.began.checked_add(limit)?)) {
            return alarm.rang.unless_asked(work).await;
        }
        #[cfg(not(feature = "std"))]
        let _: Option<Duration> = limit;
        Some(work.await)
    }
}

impl Stop {
    /// How much of `limit` is left of the run's time: by the system's clock with `std`, by
    /// `now` (the event stream's, in milliseconds) without it. `None` where there is no
    /// start to count from.
    #[cfg_attr(
        feature = "std",
        expect(
            clippy::unnecessary_wraps,
            reason = "without `std` there may be no start to count from"
        )
    )]
    fn left(&self, limit: Duration, now: &(dyn Fn() -> u64 + Sync)) -> Option<Duration> {
        #[cfg(feature = "std")]
        {
            let _: &(dyn Fn() -> u64 + Sync) = now;
            Some(limit.saturating_sub(self.began.elapsed()))
        }
        #[cfg(not(feature = "std"))]
        {
            let driven = now().checked_sub(self.began?).unwrap_or_default();
            Some(limit.saturating_sub(Duration::from_millis(driven)))
        }
    }

    /// [`within`](Self::within), woken by the host's `timer` rather than a thread of the
    /// harness's, and so kept without `std` as well: `None` once the run has been driven for
    /// `limit`, by the harness's clock (`now` without `std`), and `work` is dropped where it
    /// stood. Without a limit, or with no start to count from, `work` is simply waited for.
    ///
    /// A prototype (G26 in `docs/open-questions.md`): see [`crate::timer`].
    pub(crate) async fn within_timed<T>(
        &self,
        limit: Option<Duration>,
        timer: &dyn Timer,
        now: &(dyn Fn() -> u64 + Sync),
        work: impl Future<Output = T>,
    ) -> Option<T> {
        let Some(limit) = limit else {
            return Some(work.await);
        };
        let bell = Bell::new();
        let ring = Waker::from(Arc::clone(&bell));
        let mut work = pin!(work);
        poll_fn(|cx| {
            if let Poll::Ready(done) = work.as_mut().poll(cx) {
                return Poll::Ready(Some(done));
            }
            let Some(left) = self.left(limit, now) else {
                return Poll::Pending;
            };
            if left.is_zero() {
                return Poll::Ready(None);
            }
            if bell.wait(cx.waker()) {
                timer.wake_after(left, ring.clone());
            }
            Poll::Pending
        })
        .await
    }
}

/// Whether a run begun at `began` has been driven for `limit` at `now`, both milliseconds by
/// one clock. A clock that went back says not yet.
#[cfg(any(not(feature = "std"), test))]
fn past(began: u64, now: u64, limit: Duration) -> bool {
    let limit = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX);
    now.checked_sub(began).is_some_and(|driven| driven >= limit)
}

impl Stop {
    /// Wait for `work`, a tool call, for at most `limit`: `None` once the time is up, and
    /// `work` is then dropped where it stood. `ended` is what the call is told to stop by,
    /// and it is set as soon as the run is asked to stop or the time is up, whichever
    /// comes first, so a tool that looks ends early either way. Without a clock the work
    /// is simply waited for.
    ///
    /// A prototype (G15 in `docs/open-questions.md`): see
    /// [`Harness::with_tool_limit`](crate::Harness::with_tool_limit).
    pub(crate) async fn call_within<T>(
        &self,
        limit: Duration,
        ended: &AtomicBool,
        work: impl Future<Output = T>,
    ) -> Option<T> {
        #[cfg(feature = "std")]
        let alarm = Instant::now().checked_add(limit).and_then(Alarm::at);
        #[cfg(feature = "std")]
        let rang = alarm
            .as_ref()
            .map_or_else(Self::default, |alarm| alarm.rang.clone());
        #[cfg(not(feature = "std"))]
        let (rang, _): (Self, Duration) = (Self::default(), limit);
        let mut rang = pin!(rang.asked_now());
        let mut asked = pin!(self.asked_now());
        let mut work = pin!(work);
        let mut told = false;
        poll_fn(|cx| {
            if !told && asked.as_mut().poll(cx).is_ready() {
                corduroy_core::call::stop(ended);
                told = true;
            }
            // Work that is done in time counts, even if the time is up as it is looked at.
            if let Poll::Ready(done) = work.as_mut().poll(cx) {
                return Poll::Ready(Some(done));
            }
            if rang.as_mut().poll(cx).is_ready() {
                corduroy_core::call::stop(ended);
                return Poll::Ready(None);
            }
            Poll::Pending
        })
        .await
    }
}

/// A thread that sleeps until a moment and then wakes whoever waits for it, on any
/// executor. Dropped first, it wakes nobody.
#[cfg(feature = "std")]
struct Alarm {
    /// Asked once the moment has come.
    rang: Stop,
    /// Set when nobody waits any more.
    dropped: Arc<AtomicBool>,
    sleeper: JoinHandle<()>,
}

#[cfg(feature = "std")]
impl Alarm {
    /// An alarm for `moment`. `None` if the thread could not be started.
    fn at(moment: Instant) -> Option<Self> {
        let rang = Stop::default();
        let dropped = Arc::new(AtomicBool::new(false));
        let (bell, gone) = (rang.clone(), Arc::clone(&dropped));
        let sleeper = thread::Builder::new()
            .name("corduroy-time-limit".into())
            .spawn(move || sleep_until(moment, &gone, &bell))
            .ok()?;
        Some(Self {
            rang,
            dropped,
            sleeper,
        })
    }
}

/// Sleep until `moment` and then ask `bell`, unless `gone` is set first.
#[cfg(feature = "std")]
fn sleep_until(moment: Instant, gone: &AtomicBool, bell: &Stop) {
    while !gone.load(Ordering::SeqCst) {
        let left = moment.saturating_duration_since(Instant::now());
        if left.is_zero() {
            bell.ask();
            return;
        }
        thread::park_timeout(left);
    }
}

#[cfg(feature = "std")]
impl Drop for Alarm {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
        self.sleeper.thread().unpark();
    }
}

/// Add `waker` to `waiting`, unless one there would wake the same task.
fn leave(waiting: &mut Vec<Waker>, waker: &Waker) {
    if !waiting.iter().any(|left| left.will_wake(waker)) {
        waiting.push(waker.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn waiting_for_a_stop_wakes_when_it_is_asked() {
        let stop = Stop::default();
        let asker = stop.clone();
        let waiting = tokio::spawn(async move { stop.asked_now().await });
        tokio::task::yield_now().await;

        asker.ask();

        waiting.await.unwrap();
        assert!(asker.asked());
        // Once asked, waiting returns at once.
        asker.asked_now().await;
    }

    #[tokio::test]
    async fn work_that_outlasts_the_time_left_is_dropped() {
        let stop = Stop::default();
        let limit = Some(Duration::from_millis(20));

        let never = stop.within(limit, core::future::pending::<()>()).await;

        assert_eq!(never, None);
        assert!(stop.driven_for(Duration::from_millis(20), || 0));
        // Work that is done in time is waited for, and so is any work without a limit.
        let stop = Stop::default();
        let hour = Some(Duration::from_secs(3600));
        assert_eq!(stop.within(hour, async { 1 }).await, Some(1));
        assert_eq!(stop.within(None, async { 2 }).await, Some(2));
    }

    #[test]
    fn a_limit_by_milliseconds_of_one_clock_is_reached_once_that_long_has_gone() {
        let limit = Duration::from_millis(1500);
        assert!(!past(1_000, 2_499, limit));
        assert!(past(1_000, 2_500, limit));
        // A clock that went back has not reached it, and one that stands still never does.
        assert!(!past(5_000, 4_000, limit));
        assert!(!past(0, 0, limit));
    }

    #[tokio::test]
    async fn a_call_that_outlasts_its_bound_is_dropped_and_told_to_stop() {
        let stop = Stop::default();
        let ended = AtomicBool::new(false);
        let limit = Duration::from_millis(20);

        let never = stop
            .call_within(limit, &ended, core::future::pending::<()>())
            .await;

        assert_eq!(never, None);
        assert!(ended.load(Ordering::SeqCst));
        // The run itself was not asked to stop: only the call was.
        assert!(!stop.asked());
        // A call done in time is waited for and told nothing.
        let ended = AtomicBool::new(false);
        let hour = Duration::from_secs(3600);
        assert_eq!(stop.call_within(hour, &ended, async { 1 }).await, Some(1));
        assert!(!ended.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_stop_of_the_run_reaches_a_bounded_call() {
        let stop = Stop::default();
        let ended = Arc::new(AtomicBool::new(false));
        let (asker, flag) = (stop.clone(), Arc::clone(&ended));
        // Work that ends only once its own flag is set, as a tool that looks does.
        let work = poll_fn(move |cx| {
            cx.waker().wake_by_ref();
            let told = flag.load(Ordering::SeqCst);
            told.then_some(7).map_or(Poll::Pending, Poll::Ready)
        });
        let hour = Duration::from_secs(3600);
        let waiting = tokio::spawn(async move { stop.call_within(hour, &ended, work).await });
        tokio::task::yield_now().await;

        asker.ask();

        assert_eq!(waiting.await.unwrap(), Some(7));
    }
}
