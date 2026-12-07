//! `QuickJS`, as one add-on's instance: a runtime and a context, owned by the instance's thread.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use corduroy_core::Draft;
use rquickjs::function::This;
use rquickjs::{Array, Context, Ctx, Exception, Function, Object, Runtime, Value};

use super::{Access, Limits, Offered, text_of};

/// What an instance is started from.
pub(super) struct Setup {
    pub(super) name: String,
    pub(super) script: Arc<str>,
    pub(super) config: String,
    pub(super) access: Access,
    pub(super) limits: Limits,
}

/// A call that ended its instance.
pub(super) struct Trap {
    /// Why, in words.
    pub(super) reason: String,
    /// How many times the add-on has trapped.
    pub(super) traps: u32,
    /// Whether it is stopped for good: it trapped more often than it may be started again.
    pub(super) stopped: bool,
}

/// What one call gave back.
pub(super) struct Answer {
    pub(super) result: Result<String, String>,
    /// What the call raised, to be recorded once it has returned.
    pub(super) outbox: Vec<Draft>,
    pub(super) trap: Option<Trap>,
}

impl Answer {
    pub(super) fn stopped(why: &str) -> Self {
        Self {
            result: Err(format!("the add-on is stopped: {why}")),
            outbox: Vec::new(),
            trap: None,
        }
    }
}

/// One running instance, and what it needs to start again after a trap.
pub(super) struct Engine {
    inner: Option<Inner>,
    traps: u32,
    stopped: bool,
    /// How many times it may be started again after a trap.
    restarts: u32,
}

/// `QuickJS` itself, for one instance.
struct Inner {
    // The context is dropped before the runtime it was made in.
    context: Context,
    _runtime: Runtime,
    /// When the call under way must end.
    deadline: Rc<Cell<Option<Instant>>>,
    /// Whether the interrupt ended a call.
    interrupted: Rc<Cell<bool>>,
    /// What the call under way raised.
    outbox: Rc<RefCell<Vec<Draft>>>,
}

impl Engine {
    /// Start an instance and activate the add-on: the engine, and the tools it offers.
    pub(super) fn start(setup: &Setup) -> Result<(Self, Vec<Offered>), String> {
        let (inner, offered) = Inner::start(setup)?;
        Ok((
            Self {
                inner: Some(inner),
                traps: 0,
                stopped: false,
                restarts: setup.limits.restarts,
            },
            offered,
        ))
    }

    /// Call the add-on's tool `tool` with `input`, starting the instance again first if a
    /// call trapped it.
    pub(super) fn call(&mut self, setup: &Setup, tool: &str, input: &str) -> Answer {
        if self.stopped {
            return Answer::stopped("it trapped more often than it may be started again");
        }
        let inner = match self.inner.take() {
            Some(inner) => inner,
            None => match Inner::start(setup) {
                Ok((inner, _)) => inner,
                Err(reason) => return self.trapped(reason, Vec::new()),
            },
        };
        let called = inner.call(setup, tool, input);
        let outbox = inner.outbox.take();
        match called {
            Called::Answered(result) => {
                self.inner = Some(inner);
                Answer {
                    result,
                    outbox,
                    trap: None,
                }
            }
            // The instance is dropped: the next call starts another.
            Called::Trapped(reason) => self.trapped(reason, outbox),
        }
    }

    fn trapped(&mut self, reason: String, outbox: Vec<Draft>) -> Answer {
        self.traps = self.traps.saturating_add(1);
        self.stopped = self.traps > self.restarts;
        Answer {
            result: Err(format!("the add-on trapped: {reason}")),
            outbox,
            trap: Some(Trap {
                reason,
                traps: self.traps,
                stopped: self.stopped,
            }),
        }
    }
}

/// How a call ended.
enum Called {
    /// The add-on answered, or threw.
    Answered(Result<String, String>),
    /// The call ended the instance.
    Trapped(String),
}

impl Inner {
    fn start(setup: &Setup) -> Result<(Self, Vec<Offered>), String> {
        let runtime = Runtime::new().map_err(|error| error.to_string())?;
        runtime.set_memory_limit(setup.limits.memory_bytes);
        let deadline = Rc::new(Cell::new(None::<Instant>));
        let interrupted = Rc::new(Cell::new(false));
        let (until, over) = (Rc::clone(&deadline), Rc::clone(&interrupted));
        runtime.set_interrupt_handler(Some(Box::new(move || {
            let past = until.get().is_some_and(|until| Instant::now() >= until);
            if past {
                over.set(true);
            }
            // A run asked to stop ends the call too, as a kernel's cell ends: the current
            // call was carried to this thread with the job.
            past || corduroy_core::call::stopping()
        })));
        let context = Context::full(&runtime).map_err(|error| error.to_string())?;
        let outbox = Rc::new(RefCell::new(Vec::new()));
        let inner = Self {
            context,
            _runtime: runtime,
            deadline,
            interrupted,
            outbox,
        };
        let offered = inner.activate(setup)?;
        Ok((inner, offered))
    }

    /// Bind what the add-on was granted, run its script and call its `activate`.
    fn activate(&self, setup: &Setup) -> Result<Vec<Offered>, String> {
        self.deadline
            .set(Instant::now().checked_add(setup.limits.call));
        let outbox = Rc::clone(&self.outbox);
        let activated = self.context.with(|ctx| -> Result<Vec<Offered>, String> {
            let failed = |error| failure(&ctx, &error);
            unreach(&ctx).map_err(failed)?;
            bind(&ctx, &setup.access, &outbox).map_err(failed)?;
            ctx.eval::<(), _>(setup.script.as_bytes()).map_err(failed)?;
            let add_on = add_on(&ctx).map_err(failed)?;
            let activate: Function<'_> = add_on.get("activate").map_err(failed)?;
            let config = ctx.json_parse(setup.config.as_str()).map_err(failed)?;
            let info: Object<'_> = activate
                .call((This(add_on.clone()), config))
                .map_err(failed)?;
            offered(&ctx, &info).map_err(failed)
        });
        self.deadline.set(None);
        activated
    }

    fn call(&self, setup: &Setup, tool: &str, input: &str) -> Called {
        self.interrupted.set(false);
        self.deadline
            .set(Instant::now().checked_add(setup.limits.call));
        let result = self.context.with(|ctx| -> Result<String, String> {
            let failed = |error| failure(&ctx, &error);
            let add_on = add_on(&ctx).map_err(failed)?;
            let call: Function<'_> = add_on.get("callTool").map_err(failed)?;
            let input = ctx.json_parse(input).map_err(failed)?;
            let answer: Value<'_> = call
                .call((This(add_on.clone()), tool, input))
                .map_err(failed)?;
            if let Some(text) = answer.as_string() {
                return text.to_string().map_err(failed);
            }
            let text = ctx.json_stringify(answer).map_err(failed)?;
            text.map_or_else(
                || Ok(String::new()),
                |text| text.to_string().map_err(failed),
            )
        });
        self.deadline.set(None);
        match result {
            Err(_) if !self.interrupted.get() && corduroy_core::call::stopping() => {
                Called::Answered(Err("stopped: the run was asked to stop".to_owned()))
            }
            Err(reason) if self.interrupted.get() => Called::Trapped(format!(
                "a call ran past its {} ms: {reason}",
                setup.limits.call.as_millis()
            )),
            Err(reason) if reason.contains("out of memory") => Called::Trapped(reason),
            result => Called::Answered(result),
        }
    }
}

/// The global `addOn` the script set.
fn add_on<'js>(ctx: &Ctx<'js>) -> rquickjs::Result<Object<'js>> {
    ctx.globals().get("addOn")
}

/// Take away what `QuickJS`'s intrinsics reach outside the script: the clock and randomness,
/// which are capabilities.
fn unreach(ctx: &Ctx<'_>) -> rquickjs::Result<()> {
    let globals = ctx.globals();
    globals.remove("Date")?;
    let math: Object<'_> = globals.get("Math")?;
    math.remove("random")
}

/// Set the global `host`, holding an object for each capability the add-on holds.
fn bind(ctx: &Ctx<'_>, access: &Access, outbox: &Rc<RefCell<Vec<Draft>>>) -> rquickjs::Result<()> {
    let host = Object::new(ctx.clone())?;
    if access.holds("fs-read") {
        let fs_read = Object::new(ctx.clone())?;
        let (access, outbox) = (access.clone(), Rc::clone(outbox));
        let read = Function::new(
            ctx.clone(),
            move |ctx: Ctx<'_>, path: String| -> rquickjs::Result<String> {
                access
                    .read(&path, &mut outbox.borrow_mut())
                    .map_err(|why| Exception::throw_message(&ctx, &why))
            },
        )?;
        fs_read.set("read", read)?;
        host.set("fsRead", fs_read)?;
    }
    ctx.globals().set("host", host)
}

/// The tools `info` says the add-on offers.
fn offered<'js>(ctx: &Ctx<'js>, info: &Object<'js>) -> rquickjs::Result<Vec<Offered>> {
    let tools: Option<Array<'js>> = info.get("tools")?;
    let mut offered = Vec::new();
    for tool in tools.iter().flat_map(Array::iter::<Object<'js>>) {
        let tool = tool?;
        let schema: Option<Value<'js>> = tool.get("inputSchema")?;
        let input_schema = match schema {
            Some(schema) => ctx
                .json_stringify(schema)?
                .map(|text| text.to_string())
                .transpose()?,
            None => None,
        };
        offered.push(Offered {
            name: tool.get("name")?,
            description: tool
                .get::<_, Option<String>>("description")?
                .unwrap_or_default(),
            input_schema: input_schema.unwrap_or_else(|| text_of(None)),
        });
    }
    Ok(offered)
}

/// `error` in words: the message of the exception it threw, where it threw one.
fn failure(ctx: &Ctx<'_>, error: &rquickjs::Error) -> String {
    if !error.is_exception() {
        return error.to_string();
    }
    let caught = ctx.catch();
    if let Some(exception) = caught.as_exception() {
        return exception.message().unwrap_or_default();
    }
    caught
        .as_string()
        .and_then(|text| text.to_string().ok())
        .unwrap_or_else(|| "the add-on threw".to_owned())
}

/// The capabilities `script` asks for, read by running it with nothing bound: it reaches
/// nothing while it is read.
pub(super) fn declared(script: &str, limits: Limits) -> Result<Vec<String>, String> {
    let runtime = Runtime::new().map_err(|error| error.to_string())?;
    runtime.set_memory_limit(limits.memory_bytes);
    let until = Instant::now().checked_add(limits.call);
    runtime.set_interrupt_handler(Some(Box::new(move || {
        until.is_some_and(|until| Instant::now() >= until)
    })));
    let context = Context::full(&runtime).map_err(|error| error.to_string())?;
    context.with(|ctx| {
        let failed = |error| failure(&ctx, &error);
        unreach(&ctx).map_err(failed)?;
        ctx.globals()
            .set("host", Object::new(ctx.clone()).map_err(failed)?)
            .map_err(failed)?;
        ctx.eval::<(), _>(script.as_bytes()).map_err(failed)?;
        let add_on: Option<Object<'_>> = ctx.globals().get("addOn").map_err(failed)?;
        let add_on = add_on.ok_or_else(|| "it sets no global `addOn`".to_owned())?;
        let requires: Option<Vec<String>> = add_on.get("requires").map_err(failed)?;
        Ok(requires.unwrap_or_default())
    })
}
