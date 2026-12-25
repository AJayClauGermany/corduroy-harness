//! What a thread is being called for: the session it serves, the tool call if there is one,
//! the signals that call waits for, and whether the run was asked to stop.
//!
//! A tool runs synchronously on the thread that calls it, and so does everything it calls in
//! turn: an add-on's host calls, a service another plugin provides. Whoever
//! calls into plugins on behalf of a session says so with [`Serve`] (or [`within`], for a
//! tool call), and anything on that call chain can then ask which session and which call it
//! serves ([`current`]). That is how a plugin keeps something of its own for each session
//! (a list per session, a sub-agent's apart from its parent's), and how the events it
//! raises carry the session.
//!
//! Three things use it:
//!
//! * **Session.** A tool call, a prompt part being rendered and a gate being asked are all
//!   served for one session.
//! * **Waiting.** A tool call can say that its result is not ready yet but will come with a
//!   signal ([`wait_for`]). That is not a failure: whoever ran the call records that it
//!   waits; the run stops before the model sees anything, waits in the log, and takes the
//!   call's result from the signal when it comes. A parent session waits for a child
//!   session this way.
//! * **Stopping.** When a person stops a run, whatever is still working for it can find out
//!   ([`stopping`]) and finish early: a kernel ends the cell it is running, a long tool
//!   returns what it has.
//!
//! **The current call is closed.** What it carries for every call is the four things above
//! (the session, the tool call, the waits and the stop), what the session is held to
//! ([`grants`]) and the bound on a call's result
//! ([`budget`]), which the add-on world reads as `result-budget`. Anything more rides on
//! one general slot, [`Serve::lend`] and [`lent`], so that a prototype carried with a call
//! (progress, below) changes no frame of the frozen core. And none of it has to be read
//! from the thread: [`served`] gives the same as a value, [`Served`], which is what
//! [`Tool::call_served`](crate::Tool::call_served) hands a tool.
//!
//! With the `std` feature each thread has a current call of its own. Without it there is one
//! for the whole program, which is right for a single-threaded executor and wrong for anything that
//! serves two sessions at once.
//!
//! **Work handed to another thread takes the current call with it.** A thread a tool starts
//! serves nothing, so what it does there is done for no session: no stop reaches it, and what it
//! calls is attributed to nobody. [`carry`] takes what this thread serves, and
//! [`Carried::enter`] serves it on another: the same session, held to the same grants, told
//! of the same stop, and a wait said there is the call's. Work that is a future enters it
//! around every poll, since an executor may poll it on any thread.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::any::Any;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::capability::{Denied, SessionGrants};
use crate::event::SessionId;
use crate::sync::Lock;

/// What a thread is serving: its *current call*. Not a capability's
/// [`Scope`](crate::Scope), which is what a grant reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Current {
    /// The session being served.
    pub session: SessionId,
    /// The id of the tool call being served, if it is one: not when a prompt part is
    /// rendered or a gate is asked.
    pub call: Option<String>,
}

/// The signals a call said it waits for, shared with wherever the call is [carried](carry).
/// `None` once the call has returned: nothing said after that can hold it.
#[derive(Debug, Clone)]
struct Waits(Arc<Lock<Option<Vec<String>>>>);

impl Waits {
    /// A call just begun: it waits for nothing yet.
    fn begun() -> Self {
        Self(Arc::new(Lock::new(Some(Vec::new()))))
    }

    /// Add `signal`. Returns `false`, and adds nothing, once the call has returned.
    fn add(&self, signal: &str) -> bool {
        self.0.with(|waits| {
            waits
                .as_mut()
                .map(|waits| waits.push(signal.to_owned()))
                .is_some()
        })
    }

    /// The call returns: what it waits for, and nothing more is added.
    fn end(&self) -> Vec<String> {
        self.0.with(Option::take).unwrap_or_default()
    }
}

#[derive(Debug, Clone)]
struct Serving {
    current: Current,
    waits: Waits,
    stop: Option<Arc<AtomicBool>>,
    budget: Option<u32>,
    grants: Option<Arc<SessionGrants>>,
    lent: Vec<Lent>,
    /// Whether a tool already runs as this call ([`tool`]): another called now is a call
    /// inside it.
    running: bool,
}

#[cfg(feature = "std")]
std::thread_local! {
    static SERVING: core::cell::RefCell<Vec<Serving>> =
        const { core::cell::RefCell::new(Vec::new()) };
}

/// Run `work` with this thread's stack of calls being served, innermost last.
#[cfg(feature = "std")]
fn serving<R>(work: impl FnOnce(&mut Vec<Serving>) -> R) -> R {
    SERVING.with(|serving| work(&mut serving.borrow_mut()))
}

#[cfg(not(feature = "std"))]
static SERVING: Lock<Vec<Serving>> = Lock::new(Vec::new());

/// Run `work` with the program's stack of calls being served, innermost last.
#[cfg(not(feature = "std"))]
fn serving<R>(work: impl FnOnce(&mut Vec<Serving>) -> R) -> R {
    SERVING.with(work)
}

/// A description of what a thread is about to do for a session. Build it, then
/// [`run`](Self::run) the work inside it.
///
/// ```
/// use corduroy_core::SessionId;
/// use corduroy_core::call::{Serve, current};
///
/// let session = SessionId::new("main");
/// let (seen, _waits) = Serve::session(session.clone()).run(|| current().map(|now| now.session));
/// assert_eq!(seen, Some(session));
/// assert_eq!(current(), None);
/// ```
#[derive(Debug, Clone)]
pub struct Serve {
    current: Current,
    stop: Option<Arc<AtomicBool>>,
    budget: Option<u32>,
    grants: Option<Arc<SessionGrants>>,
    lent: Vec<Lent>,
}

/// A value lent to a call ([`Serve::lend`]), found again by its type ([`lent`]).
#[derive(Clone)]
struct Lent(Arc<dyn Any + Send + Sync>);

impl core::fmt::Debug for Lent {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Lent")
    }
}

impl Serve {
    /// Serve `session`, with no tool call: rendering a prompt part, asking a gate.
    #[must_use]
    pub const fn session(session: SessionId) -> Self {
        Self {
            current: Current {
                session,
                call: None,
            },
            stop: None,
            budget: None,
            grants: None,
            lent: Vec::new(),
        }
    }

    /// Hold the work to `grants`, what the session was started with: whoever acts for a
    /// plugin on this call chain (an add-on host, a kernel, whoever makes a tool call) checks
    /// them through [`permits`] beside the plugin's own.
    ///
    /// Work served inside this that names none is held to these too: leaving them out never
    /// widens anything.
    #[must_use]
    pub fn held_to(mut self, grants: Arc<SessionGrants>) -> Self {
        self.grants = Some(grants);
        self
    }

    /// Serve the tool call `id` of the session. Only a tool call can [wait](wait_for).
    #[must_use]
    pub fn call(mut self, id: impl Into<String>) -> Self {
        self.current.call = Some(id.into());
        self
    }

    /// Let the work find out, through [`stopping`], when `flag` is set: the run it is for
    /// was asked to stop.
    #[must_use]
    pub fn stopped_by(mut self, flag: Arc<AtomicBool>) -> Self {
        self.stop = Some(flag);
        self
    }

    /// Let the work find out, through [`budget`], the most its result should take of the
    /// model's context: `tokens`, counted as
    /// [`BYTES_PER_TOKEN`](crate::BYTES_PER_TOKEN) bytes of text to a token.
    #[must_use]
    pub const fn budget(mut self, tokens: u32) -> Self {
        self.budget = Some(tokens);
        self
    }

    /// Lend `value` to the work, which finds it by its type through [`lent`]. One value of a
    /// type is lent to a call; a second replaces the first.
    ///
    /// This is the one slot by which whoever runs a call hands it more than the session,
    /// the call, the stop and the bound: what is lent is an agreement between that one and
    /// the work, and the core gives it no meaning.
    #[must_use]
    pub fn lend<T: Any + Send + Sync>(mut self, value: Arc<T>) -> Self {
        self.lent.retain(|held| !held.0.is::<T>());
        self.lent.push(Lent(value));
        self
    }

    /// Let the work tell how far it has got, through [`progress`]: each report goes to
    /// `to`. Short for [lending](Self::lend) a reporter. A prototype (E14 in
    /// `docs/open-questions.md`; X33 in `docs/prototypes.md`).
    #[must_use]
    pub fn progress(self, to: Arc<dyn Progress>) -> Self {
        self.lend(Arc::new(Reporter(to)))
    }

    /// Run `serve` as this call. Returns what it returned, and the signals anything on the
    /// call chain said the call waits for, in order.
    ///
    /// Calls nest: work that serves another call inside this one serves the inner call
    /// until it returns, then this one again.
    pub fn run<R>(self, serve: impl FnOnce() -> R) -> (R, Vec<String>) {
        let waits = Waits::begun();
        serving(|serving| {
            let outer = serving.last().and_then(|served| served.grants.clone());
            serving.push(Serving {
                current: self.current,
                waits: waits.clone(),
                stop: self.stop,
                budget: self.budget,
                grants: self.grants.or(outer),
                lent: self.lent,
                running: false,
            });
        });
        // Popped even if `serve` panics, so a later call on this thread is not misattributed.
        let guard = Pop;
        let result = serve();
        drop(guard);
        (result, waits.end())
    }
}

/// What a thread was serving when [`carry`] was called, to serve it on another thread.
///
/// ```
/// use corduroy_core::SessionId;
/// use corduroy_core::call::{carry, current, within};
///
/// let session = SessionId::new("main");
/// let (seen, _waits) = within(session.clone(), "call-1".into(), || {
///     let carried = carry().expect("a call is being served");
///     // The thread starts serving nothing, and serves the call inside `enter`.
///     std::thread::spawn(move || carried.enter(current)).join().ok().flatten()
/// });
/// assert_eq!(seen.map(|now| now.session), Some(session));
/// ```
#[derive(Debug, Clone)]
pub struct Carried {
    /// The calls that were being served, outermost first.
    serving: Vec<Serving>,
}

/// What this thread is serving, to hand to another thread. `None` if it serves nothing.
///
/// That is the session and what it is held to, the tool call and what it waits for, what
/// stops the run and what bounds the call's result.
#[must_use]
pub fn carry() -> Option<Carried> {
    let mut carried = serving(|serving| serving.clone());
    // What is carried is the work of a tool already running: another tool called there is a
    // call inside it.
    for served in &mut carried {
        served.running = true;
    }
    (!carried.is_empty()).then_some(Carried { serving: carried })
}

impl Carried {
    /// Run `work` on this thread as what was [carried](carry) here: it serves the same
    /// session and call, learns of the same stop, and a wait it says ([`wait_for`]) is the
    /// call's, as one said on the thread the tool was called on.
    ///
    /// The handle may outlive the call. Work entered after the call has returned is still
    /// done for its session, and `wait_for` in it returns `false`: the call has answered.
    pub fn enter<R>(&self, work: impl FnOnce() -> R) -> R {
        let depth = self.serving.len();
        serving(|serving| serving.extend(self.serving.iter().cloned()));
        // Popped even if `work` panics, as a call served here is.
        let _popped = PopAll(depth);
        work()
    }
}

/// Pops as many calls as it holds on drop: when [`Carried::enter`] returns, or its work
/// panics.
struct PopAll(usize);

impl Drop for PopAll {
    fn drop(&mut self) {
        serving(|serving| {
            let kept = serving.len().saturating_sub(self.0);
            serving.truncate(kept);
        });
    }
}

/// Run `serve` as the tool call `call` of `session`. Returns what it returned, and the
/// signals anything on the call chain said the call waits for, in order.
///
/// Short for [`Serve::session`], [`call`](Serve::call) and [`run`](Serve::run).
pub fn within<R>(session: SessionId, call: String, serve: impl FnOnce() -> R) -> (R, Vec<String>) {
    Serve::session(session).call(call).run(serve)
}

/// Pops the innermost call on drop: when [`Serve::run`] returns, or its work panics.
struct Pop;

impl Drop for Pop {
    fn drop(&mut self) {
        drop(serving(Vec::pop));
    }
}

/// Run `work` as a call made inside the one this thread serves: a tool that calls another.
///
/// It serves the same session and stops with the outer call, its progress is the outer
/// call's, and it is no tool call of its own: [`wait_for`] in it returns `false`, so the
/// inner tool answers now and a wait never lands on the outer call, which did not ask for
/// it. Where nothing is served, `work` simply runs.
///
/// Whether a call made inside a call should be a call of its own, with an id and a trail,
/// is open (B30 and G31 in `docs/open-questions.md`).
///
/// ```
/// use corduroy_core::SessionId;
/// use corduroy_core::call::{current, nested, wait_for, within};
///
/// let session = SessionId::new("main");
/// let ((inner_waited, inner_call), outer_waits) = within(session, "c1".into(), || {
///     nested(|| (wait_for("inner/done"), current().and_then(|now| now.call)))
/// });
/// assert_eq!((inner_waited, inner_call), (false, None));
/// assert!(outer_waits.is_empty());
/// ```
pub fn nested<R>(work: impl FnOnce() -> R) -> R {
    match current() {
        Some(outer) => Serve::session(outer.session).run(work).0,
        None => work(),
    }
}

/// Run a tool, `work`, for the call this thread serves. The first tool run in a tool call
/// is that call; one run while it is still running is a call inside it, run as
/// [`nested`]. What [`Tools::call`](crate::Tools) does.
pub(crate) fn tool<R>(work: impl FnOnce() -> R) -> R {
    let depth = serving(|serving| {
        let depth = serving.len().checked_sub(1)?;
        let served = serving
            .last_mut()
            .filter(|served| served.current.call.is_some() && !served.running)?;
        served.running = true;
        Some(depth)
    });
    let Some(depth) = depth else {
        return nested(work);
    };
    // Unmarked even if `work` panics, as a call served here is popped.
    let _running = Running(depth);
    work()
}

/// Says a call's tool is no longer running, on drop: when [`tool`] returns, or its work
/// panics.
struct Running(usize);

impl Drop for Running {
    fn drop(&mut self) {
        serving(|serving| {
            if let Some(served) = serving.get_mut(self.0) {
                served.running = false;
            }
        });
    }
}

/// What this thread is serving, if anything.
#[must_use]
pub fn current() -> Option<Current> {
    serving(|serving| serving.last().map(|served| served.current.clone()))
}

/// What a call is served for, as a value rather than read from its thread: the session, the
/// tool call, whether the run was asked to stop, and the bound on the result.
///
/// [`served`] takes it from the thread, and
/// [`Tool::call_served`](crate::Tool::call_served) is handed it. Work that keeps it may
/// look at [`stopping`](Self::stopping) from any thread.
#[derive(Debug, Clone)]
pub struct Served {
    current: Current,
    /// The stop of this call and of every call it was made inside.
    stops: Vec<Arc<AtomicBool>>,
    budget: Option<u32>,
}

impl Served {
    /// The session being served.
    #[must_use]
    pub const fn session(&self) -> &SessionId {
        &self.current.session
    }

    /// The id of the tool call being served, if it is one.
    #[must_use]
    pub fn call(&self) -> Option<&str> {
        self.current.call.as_deref()
    }

    /// The session and call together, as [`current`] gives them.
    #[must_use]
    pub const fn current(&self) -> &Current {
        &self.current
    }

    /// Whether the run this call works for was asked to stop: as [`stopping`].
    #[must_use]
    pub fn stopping(&self) -> bool {
        self.stops.iter().any(|flag| flag.load(Ordering::SeqCst))
    }

    /// The most the result should take, in tokens: as [`budget`].
    #[must_use]
    pub const fn budget(&self) -> Option<u32> {
        if self.current.call.is_some() {
            self.budget
        } else {
            None
        }
    }
}

/// What this thread is serving, as a value: see [`Served`]. `None` if it serves nothing.
#[must_use]
pub fn served() -> Option<Served> {
    serving(|serving| {
        let innermost = serving.last()?;
        Some(Served {
            current: innermost.current.clone(),
            stops: serving
                .iter()
                .filter_map(|served| served.stop.clone())
                .collect(),
            budget: innermost.budget,
        })
    })
}

/// What the session this thread serves is held to ([`Serve::held_to`]). `None` if nothing is
/// served, or nothing of it is narrowed.
#[must_use]
pub fn grants() -> Option<Arc<SessionGrants>> {
    serving(|serving| serving.last().and_then(|served| served.grants.clone()))
        .filter(|grants| !grants.is_empty())
}

/// Check that what this thread serves may reach `resource` with `capability`. Work done for
/// no session is held by its plugin's own grant alone, and so is a capability the session
/// was not narrowed in.
///
/// # Errors
///
/// Returns [`Denied`] if the session was started with less.
pub fn permits(capability: &str, resource: &str) -> Result<(), Denied> {
    grants().map_or(Ok(()), |held| held.check(capability, resource))
}

/// The value of type `T` lent to the call this thread serves ([`Serve::lend`]), looking
/// from the innermost call outwards. `None` if nothing served was lent one.
#[must_use]
pub fn lent<T: Any + Send + Sync>() -> Option<Arc<T>> {
    let held = serving(|serving| {
        serving
            .iter()
            .rev()
            .find_map(|served| served.lent.iter().find(|held| held.0.is::<T>()).cloned())
    })?;
    held.0.downcast::<T>().ok()
}

/// Say that the tool call this thread is serving waits for `signal`: its result will be the
/// signal's payload.
///
/// Returns `false`, and does nothing, if no tool call is being served, or
/// the one that was [carried](carry) here has returned.
#[must_use = "a call that cannot wait must answer now"]
pub fn wait_for(signal: &str) -> bool {
    let waits = serving(|serving| {
        serving
            .last()
            .filter(|served| served.current.call.is_some())
            .map(|served| served.waits.clone())
    });
    waits.is_some_and(|waits| waits.add(signal))
}

/// Whether the run this thread works for was asked to stop. Work that can take long should
/// look now and then, and finish early when it is: the result it returns is still recorded.
///
/// `false` when nothing is being served, or whoever serves it cannot be stopped.
#[must_use]
pub fn stopping() -> bool {
    serving(|serving| {
        // A call made for an outer call stops with it.
        serving.iter().any(|served| {
            served
                .stop
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::SeqCst))
        })
    })
}

/// Be told when the run this thread works for is asked to stop, for work that is blocked
/// and so cannot look at [`stopping`].
///
/// `notify` is called once, on the thread that asks, as soon as it asks; at once, here, if
/// the run was already asked. Work that waits on a read with no timeout, a request to a
/// server or a process can end the wait from it.
///
/// Returns what takes the notification back when dropped, so that work which finished
/// first is not told. `None`, and `notify` is dropped uncalled, if nothing is being served
/// or whoever serves it cannot be stopped. A call made for an outer call is told when
/// either is asked.
///
/// `notify` runs on whatever thread asks the run to stop, which may be the loop's own: it
/// must not block, and should only tell (a channel, a waker, a flag of the work's own).
///
/// **A prototype** (B19 in `docs/open-questions.md`; X32 in `docs/prototypes.md`): one form
/// of the notification polling could be joined by. Whoever sets a stop flag says so with
/// [`stop`], or nobody is told.
///
/// ```
/// use std::sync::Arc;
/// use std::sync::atomic::AtomicBool;
/// use std::sync::mpsc;
/// use corduroy_core::SessionId;
/// use corduroy_core::call::{self, Serve};
///
/// let flag = Arc::new(AtomicBool::new(false));
/// let (told, heard) = mpsc::channel();
/// let (_told, _waits) = Serve::session(SessionId::new("main"))
///     .stopped_by(Arc::clone(&flag))
///     .run(|| call::on_stop(move || told.send(()).unwrap_or_default()));
/// call::stop(&flag);
/// assert!(heard.try_recv().is_ok());
/// ```
#[must_use = "the notification is taken back when what this returns is dropped"]
pub fn on_stop(notify: impl FnOnce() + Send + 'static) -> Option<OnStop> {
    let flags: Vec<usize> = serving(|serving| {
        serving
            .iter()
            .filter_map(|served| served.stop.as_ref().map(address))
            .collect()
    });
    if flags.is_empty() {
        return None;
    }
    if stopping() {
        notify();
        return Some(OnStop { id: 0 });
    }
    let id = NEXT_LISTENER.fetch_add(1, Ordering::Relaxed).max(1);
    let notify: Notify = Arc::new(Lock::new(Some(Box::new(notify))));
    LISTENERS.with(|listeners| {
        listeners.extend(flags.into_iter().map(|flag| Listener {
            flag,
            id,
            notify: Arc::clone(&notify),
        }));
    });
    // Asked between the first look and the listener being kept: tell it now.
    if stopping() {
        tell(&notify);
    }
    Some(OnStop { id })
}

/// Set `flag`, the stop a call is [stopped by](Serve::stopped_by), and tell everything
/// waiting on it through [`on_stop`], on this thread. Whoever stops a run calls this rather
/// than setting the flag itself.
///
/// A prototype (B19; X32): see [`on_stop`].
pub fn stop(flag: &AtomicBool) {
    flag.store(true, Ordering::SeqCst);
    let key = core::ptr::from_ref(flag).addr();
    let told: Vec<Notify> = LISTENERS.with(|listeners| {
        let mut told = Vec::new();
        listeners.retain(|listener| {
            let asked = listener.flag == key;
            if asked {
                told.push(Arc::clone(&listener.notify));
            }
            !asked
        });
        told
    });
    // Told outside the lock: a notification may look at the stop again, or ask for another.
    for notify in told {
        tell(&notify);
    }
}

/// What [`on_stop`] kept. Dropping it takes the notification back, if it has not been
/// given.
#[derive(Debug)]
#[must_use = "the notification is taken back when this is dropped"]
pub struct OnStop {
    /// `0` for a notification already given.
    id: u32,
}

impl Drop for OnStop {
    fn drop(&mut self) {
        if self.id != 0 {
            let id = self.id;
            LISTENERS.with(|listeners| listeners.retain(|listener| listener.id != id));
        }
    }
}

/// A notification, given at most once whichever of its flags is set first.
type Notify = Arc<Lock<Option<Box<dyn FnOnce() + Send>>>>;

/// One flag a notification waits on.
struct Listener {
    /// The flag's address: whoever sets it names it by reference.
    flag: usize,
    id: u32,
    notify: Notify,
}

/// The notifications waiting for a stop, across every thread.
static LISTENERS: Lock<Vec<Listener>> = Lock::new(Vec::new());

/// The id of the next notification. Never 0.
static NEXT_LISTENER: AtomicU32 = AtomicU32::new(1);

/// The address `flag` is known by.
fn address(flag: &Arc<AtomicBool>) -> usize {
    Arc::as_ptr(flag).addr()
}

/// Give `notify`, unless it was given already.
fn tell(notify: &Notify) {
    if let Some(notify) = notify.with(Option::take) {
        notify();
    }
}

/// Where the progress of a call goes: whoever runs the call gives it one
/// ([`Serve::progress`]), and the work tells it how far it has got ([`progress`]).
///
/// **A prototype** (E14 in `docs/open-questions.md`; X33 in `docs/prototypes.md`): one form
/// of a running tool reporting progress.
pub trait Progress: Send + Sync {
    /// Take `text`, more of what the work has to show: a line of a command's output, say.
    /// Called on the work's own thread, so it must not wait long.
    fn report(&self, text: &str);
}

/// A [`Progress`], [lent](Serve::lend) to a call.
struct Reporter(Arc<dyn Progress>);

/// Tell whoever runs the call this thread works for how far it has got.
///
/// `text` is more of what the work has to show, such as a line of a command's output. It
/// goes to the innermost call that takes progress, so work an add-on does for a tool call
/// reports to that call; where nothing is served, or nothing served takes progress, it goes
/// nowhere. What becomes of it is whoever runs the call's: shown to a person while the call
/// runs, kept now and then in the log. It is never the call's result.
///
/// **A prototype** (E14 in `docs/open-questions.md`; X33 in `docs/prototypes.md`).
pub fn progress(text: &str) {
    if let Some(reporter) = lent::<Reporter>() {
        reporter.0.report(text);
    }
}

/// The most the result of the tool call this thread is serving should take, in tokens.
///
/// It is a share of the model's context, counted as
/// [`BYTES_PER_TOKEN`](crate::BYTES_PER_TOKEN) bytes of text to a token. A longer result is
/// cut by whoever runs the call; a tool that asks can choose what to leave out.
///
/// `None` when no tool call is being served, or nothing bounds its result.
#[must_use]
pub fn budget() -> Option<u32> {
    serving(|serving| {
        serving
            .last()
            .filter(|served| served.current.call.is_some())
            .and_then(|served| served.budget)
    })
}

#[cfg(test)]
mod tests {
    use core::pin::Pin;
    use core::task::{Context, Poll, Waker};

    use super::*;

    /// A tool that says it waits, and whether it could.
    fn waits() -> bool {
        wait_for("done")
    }

    #[test]
    fn work_inside_a_call_is_held_as_the_call_is() {
        let held = Arc::new(
            SessionGrants::none().narrow("fs-read", crate::Scope::none().allow("/w/tests/**")),
        );
        let main = SessionId::new("main");
        let serve = Serve::session(main.clone()).call("1").held_to(held);
        let ((inside, carried), _) = serve.run(|| {
            assert!(permits("fs-read", "/w/tests/a.rs").is_ok());
            assert!(permits("http", "example.org").is_ok());
            // Neither names what the session is held to, and neither gets out of it.
            let nested = nested(|| permits("fs-read", "/w/src/a.rs"));
            let (served, _) =
                Serve::session(main.clone()).run(|| permits("fs-read", "/w/src/a.rs"));
            ((nested, served), carry())
        });
        assert!(inside.0.is_err() && inside.1.is_err());
        let elsewhere = carried.unwrap().enter(|| permits("fs-read", "/w/src/a.rs"));
        assert!(elsewhere.is_err());
        // Nothing is served here, so nothing is narrowed.
        assert!(permits("fs-read", "/w/src/a.rs").is_ok() && grants().is_none());
    }

    #[test]
    fn the_first_tool_of_a_call_is_the_call_and_one_it_calls_is_inside_it() {
        let session = SessionId::new("main");
        let ((first, inner), outer_waits) = within(session.clone(), "c1".into(), || {
            tool(|| (waits(), tool(waits)))
        });
        assert_eq!((first, inner), (true, false));
        assert_eq!(outer_waits, ["done"]);

        // Once the call's tool has returned, the next one run for it is the call again.
        let (again, waits_again) = within(session, "c2".into(), || {
            tool(|| ());
            tool(waits)
        });
        assert!(again);
        assert_eq!(waits_again, ["done"]);
    }

    #[test]
    fn what_is_served_is_handed_over_as_a_value_with_the_outer_calls_stop() {
        assert!(served().is_none());
        let flag = Arc::new(AtomicBool::new(false));
        let outer = Serve::session(SessionId::new("main"))
            .call("c1")
            .stopped_by(Arc::clone(&flag))
            .budget(7);
        let (inner, _) = outer.run(|| tool(|| tool(served)));
        let inner = inner.expect("a session is served");
        assert_eq!((inner.session().as_str(), inner.call()), ("main", None));
        // The bound is the tool call's, and the inner call is none.
        assert_eq!(inner.budget(), None);
        assert!(!inner.stopping());
        // Kept past the call, it still learns of the stop of the call it was made inside.
        flag.store(true, Ordering::SeqCst);
        assert!(inner.stopping());

        let (outer, _) = within(SessionId::new("main"), "c2".into(), served);
        assert_eq!(
            outer
                .and_then(|now| now.call().map(str::to_owned))
                .as_deref(),
            Some("c2")
        );
    }

    #[test]
    fn a_value_lent_to_a_call_is_found_by_its_type_from_the_innermost_call_out() {
        assert!(lent::<u32>().is_none());
        let outer = Serve::session(SessionId::new("main"))
            .lend(Arc::new(1_u32))
            .lend(Arc::new(String::from("outer")))
            .lend(Arc::new(2_u32));
        let (seen, _) = outer.run(|| {
            let outer_seen = (lent::<u32>(), lent::<String>());
            let (inner_seen, _) = Serve::session(SessionId::new("main"))
                .lend(Arc::new(3_u32))
                .run(|| (lent::<u32>(), lent::<String>()));
            (outer_seen, inner_seen)
        });
        let ((outer_number, outer_text), (inner_number, inner_text)) = seen;
        // A second value of a type replaces the first; the inner call's is found first, and
        // what it was not lent is found outside it.
        assert_eq!(outer_number.as_deref(), Some(&2));
        assert_eq!(inner_number.as_deref(), Some(&3));
        assert_eq!(outer_text.as_deref().map(String::as_str), Some("outer"));
        assert_eq!(inner_text.as_deref().map(String::as_str), Some("outer"));
        assert!(lent::<u32>().is_none());
    }

    #[test]
    fn a_call_inside_a_call_keeps_its_session_and_its_stop() {
        let flag = Arc::new(AtomicBool::new(true));
        let outer = Serve::session(SessionId::new("main"))
            .call("c1")
            .stopped_by(flag);
        let ((now, stopped), _) = outer.run(|| tool(|| tool(|| (current(), stopping()))));
        let now = now.expect("a session is served");
        assert_eq!((now.session.as_str(), now.call), ("main", None));
        assert!(stopped);
        // With nothing served, a tool simply runs.
        assert!(!tool(waits));
    }

    #[test]
    fn a_call_is_told_of_a_stop_once_and_not_after_it_is_done() {
        let flag = Arc::new(AtomicBool::new(false));
        let told = Arc::new(AtomicU32::new(0));
        let serve = Serve::session(SessionId::new("main"))
            .call("1")
            .stopped_by(Arc::clone(&flag));
        let count = |told: &Arc<AtomicU32>| {
            let told = Arc::clone(told);
            move || {
                told.fetch_add(1, Ordering::SeqCst);
            }
        };
        let ((kept, taken_back), _waits) = serve.clone().run(|| {
            let kept = on_stop(count(&told));
            let taken_back = on_stop(count(&told));
            (kept, taken_back)
        });
        drop(taken_back);
        stop(&flag);
        stop(&flag);
        assert_eq!(told.load(Ordering::SeqCst), 1);
        drop(kept);
        // Already asked: told at once.
        let (now, _waits) = serve.run(|| on_stop(count(&told)));
        assert!(now.is_some());
        assert_eq!(told.load(Ordering::SeqCst), 2);
        // Nothing served, or nothing that stops: nobody to tell.
        let never: Box<dyn FnOnce() + Send> = Box::new(count(&told));
        assert!(on_stop(never).is_none());
        let (unstoppable, _waits) =
            Serve::session(SessionId::new("main")).run(|| on_stop(count(&told)));
        assert!(unstoppable.is_none());
        assert_eq!(told.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_nested_call_is_told_when_the_outer_one_stops() {
        let outer = Arc::new(AtomicBool::new(false));
        let inner = Arc::new(AtomicBool::new(false));
        let told = Arc::new(AtomicU32::new(0));
        let counted = Arc::clone(&told);
        let listen = move || {
            on_stop(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            })
        };
        let nested = Serve::session(SessionId::new("main"))
            .call("2")
            .stopped_by(Arc::clone(&inner));
        let (kept, _waits) = Serve::session(SessionId::new("main"))
            .stopped_by(Arc::clone(&outer))
            .run(|| nested.run(listen).0);
        stop(&outer);
        stop(&inner);
        assert_eq!(told.load(Ordering::SeqCst), 1);
        drop(kept);
    }

    #[test]
    fn progress_goes_to_the_innermost_call_that_takes_it() {
        struct Kept(Lock<Vec<String>>);
        impl Progress for Kept {
            fn report(&self, text: &str) {
                self.0.with(|kept| kept.push(text.to_owned()));
            }
        }
        let kept = Arc::new(Kept(Lock::new(Vec::new())));
        progress("nobody");
        let to: Arc<dyn Progress> = Arc::<Kept>::clone(&kept);
        let serve = Serve::session(SessionId::new("main"))
            .call("1")
            .progress(to);
        let ((), _waits) = serve.run(|| {
            progress("one");
            // Work done for the call, served as a call of its own, reports to it.
            within(SessionId::new("main"), "2".into(), || progress("two"));
        });
        assert_eq!(kept.0.with(|kept| kept.clone()), ["one", "two"]);
    }

    #[test]
    fn a_call_knows_what_its_result_may_take() {
        assert_eq!(budget(), None);
        let serve = Serve::session(SessionId::new("main"))
            .call("1")
            .budget(2048);
        let ((inside, nested), _waits) = serve.run(|| {
            // A call made for this one has a result of its own, and no bound unless given.
            let (nested, _) = within(SessionId::new("main"), "2".into(), budget);
            (budget(), nested)
        });
        assert_eq!(inside, Some(2048));
        assert_eq!(nested, None);
        // A session served without a call has no result to bound.
        let (unserved, _) = Serve::session(SessionId::new("main")).budget(9).run(budget);
        assert_eq!(unserved, None);
    }

    #[test]
    fn a_call_knows_its_session_and_collects_its_waits() {
        assert_eq!(current(), None);
        assert!(!wait_for("nobody"));
        let (inner, waits) = within(SessionId::new("main"), "1".into(), || {
            let outer = current();
            assert!(wait_for("session/main/1/end"));
            let (nested, nested_waits) = within(SessionId::new("main"), "2".into(), || {
                assert!(wait_for("inner"));
                current().and_then(|now| now.call)
            });
            assert_eq!(nested_waits, ["inner"]);
            assert_eq!(current(), outer);
            nested
        });
        assert_eq!(inner.as_deref(), Some("2"));
        assert_eq!(waits, ["session/main/1/end"]);
        assert_eq!(current(), None);
    }

    #[test]
    fn a_session_is_served_without_a_call_and_then_cannot_wait() {
        let session = SessionId::new("main/1");
        let ((served, waited), waits) =
            Serve::session(session.clone()).run(|| (current(), wait_for("anything")));

        assert_eq!(
            served,
            Some(Current {
                session,
                call: None
            })
        );
        assert!(!waited);
        assert_eq!(waits, Vec::<String>::new());
    }

    #[test]
    fn work_learns_that_its_run_was_asked_to_stop() {
        assert!(!stopping());
        let flag = Arc::new(AtomicBool::new(false));
        let serve = Serve::session(SessionId::new("main"))
            .call("1")
            .stopped_by(Arc::clone(&flag));

        let ((before, after, nested), _waits) = serve.run(|| {
            let before = stopping();
            flag.store(true, Ordering::SeqCst);
            // A call made for this one, with no flag of its own, stops with it.
            let (nested, _) = within(SessionId::new("main"), "2".into(), stopping);
            (before, stopping(), nested)
        });

        assert_eq!((before, after, nested), (false, true, true));
        assert!(!stopping());
    }

    /// What a thread sees of its current call: what it serves, whether to stop, the result's
    /// bound.
    type Seen = (Option<Current>, bool, Option<u32>);

    fn seen() -> Seen {
        (current(), stopping(), budget())
    }

    /// On a thread of its own: what it sees bare, what it sees inside `carried`, and
    /// whether the call could be said there to wait for `ci/done`.
    fn elsewhere(carried: Carried) -> (Seen, Seen, bool) {
        let work = move || {
            let bare = seen();
            let (inside, waited) = carried.enter(|| (seen(), wait_for("ci/done")));
            assert_eq!(current(), None);
            (bare, inside, waited)
        };
        std::thread::spawn(work).join().unwrap()
    }

    #[test]
    fn work_on_another_thread_serves_what_was_carried_to_it() {
        assert!(carry().is_none());
        let flag = Arc::new(AtomicBool::new(false));
        let serve = Serve::session(SessionId::new("main"))
            .call("1")
            .budget(64)
            .stopped_by(Arc::clone(&flag));

        let ((kept, (bare, inside, waited)), waits) = serve.run(|| {
            let carried = carry().unwrap();
            flag.store(true, Ordering::SeqCst);
            (carried.clone(), elsewhere(carried))
        });

        // A thread of its own serves nothing until it enters what was carried.
        assert_eq!(bare, (None, false, None));
        let served = Current {
            session: SessionId::new("main"),
            call: Some("1".to_owned()),
        };
        assert_eq!(inside, (Some(served), true, Some(64)));
        // A wait said on the other thread is the call's, until the call has returned.
        assert!(waited);
        assert_eq!(waits, ["ci/done"]);
        assert!(!elsewhere(kept).2);
    }

    /// A future that enters `carried` around every poll, is pending once, and says what it
    /// served each time.
    struct Entered {
        carried: Carried,
        served: Vec<Option<Current>>,
    }

    impl Future for Entered {
        type Output = Vec<Option<Current>>;

        fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
            let now = self.carried.enter(current);
            self.served.push(now);
            if self.served.len() == 1 {
                Poll::Pending
            } else {
                Poll::Ready(core::mem::take(&mut self.served))
            }
        }
    }

    #[test]
    fn a_future_that_moves_between_threads_serves_its_call_at_every_poll() {
        fn poll(future: &mut Entered) -> Poll<Vec<Option<Current>>> {
            Pin::new(future).poll(&mut Context::from_waker(Waker::noop()))
        }
        let (mut future, _) = within(SessionId::new("main"), "1".into(), || Entered {
            carried: carry().unwrap(),
            served: Vec::new(),
        });

        assert!(poll(&mut future).is_pending());
        let Poll::Ready(served) = std::thread::spawn(move || poll(&mut future))
            .join()
            .unwrap()
        else {
            panic!("the second poll is its last");
        };

        assert_eq!(served.len(), 2);
        assert!(
            served
                .iter()
                .all(|served| { served.as_ref().and_then(|now| now.call.as_deref()) == Some("1") })
        );
    }

    #[test]
    fn a_stop_of_an_outer_call_is_carried_with_the_inner_one() {
        let flag = Arc::new(AtomicBool::new(true));
        let outer = Serve::session(SessionId::new("main"))
            .call("1")
            .stopped_by(flag);

        let (carried, _) = outer.run(|| within(SessionId::new("main"), "2".into(), carry).0);
        let stopped = carried.unwrap().enter(stopping);

        assert!(stopped);
        assert_eq!(current(), None);
    }

    #[test]
    fn a_panicking_call_leaves_nothing_being_served() {
        let panicked = std::panic::catch_unwind(|| {
            within(SessionId::new("main"), "1".into(), || panic!("boom"))
        });
        assert!(panicked.is_err());
        assert_eq!(current(), None);
    }
}
