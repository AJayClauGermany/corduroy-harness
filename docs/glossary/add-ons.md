# Glossary: add-ons, capabilities and the sandbox

Part of the [glossary](../../GLOSSARY.md). The words for the boundary an add-on sits behind,
and for what the host does to keep it there. [Add-on](../../GLOSSARY.md#add-on),
[capability](../../GLOSSARY.md#capability), [grant](../../GLOSSARY.md#grant) and
[scope](../../GLOSSARY.md#scope) are in the top-level file. The sixteen capabilities, with
what each is scoped by, are in the
[capabilities reference](../reference/capabilities.md).

## The boundary

### plugin world

The WIT world `corduroy:plugin/plugin` in `wit/corduroy.wit`: the typed boundary between
the host and an add-on. It has sixteen imports, each a capability, and six exports. *The
world* for short. Its version is the WIT package's (`corduroy:plugin@0.1.0`), and a host
checks it when it loads an add-on.

- **Not** "the outside world", which the docs also say in the ordinary sense.

### component

A WebAssembly component: the built form of an add-on, a `.wasm` file. The host also takes a
core module that carries component type information and wraps it, which is what a Rust
add-on builds to.

### guest

The add-on's side of the boundary, as against the host's. A *guest language* is a language
add-ons are written in: Rust is the reference, and JavaScript, TypeScript and Python have
SDKs (`sdk/js`, `sdk/python`). `corduroy-guest` is the crate every Rust add-on builds on.

### import

An interface of the world that an add-on's component uses. Each is one capability, so what
an add-on needs is what it imports, and there is no separate manifest to fall out of step.
A Rust add-on imports only what it calls. A JavaScript or Python one imports every interface
of the world it was built against, so its author declares by choosing a world.

### export

A function the host calls in an add-on. There are six, every add-on has all of them, and
the set is closed for all of 1.x.

| Export | Called |
| --- | --- |
| `activate` | when an instance starts, with the add-on's configuration |
| `call-tool` | for each call of one of its tools |
| `on-event` | for each event matching its subscriptions |
| `prompt-part` | before each model request, if it has prompt text |
| `gate` | at a decision point it guards |
| `handle-call` | for a call to a service it provides |

What the host newly needs to ask an add-on goes through `handle-call`, under a service name
the harness defines.

### activate

The export that starts an add-on's instance. It returns `plugin-info`: the add-on's name
and version, its tools, the topics it subscribes to, whether it has prompt text, the
decision points it gates and the services it provides. It is called again on each fresh
instance after a trap.

- Related to, and not the same as, a fiber being [active](plugins.md#pending-active-failed).

### host call

A call from an add-on into a function of an interface it imports, which the WebAssembly
host implements (a *host function*). Every side effect of an add-on is a host call, and
every host call checks its resource against the grant's scope before it acts.

### WASI

The standard system interface for WebAssembly. It is deliberately not in the linker, so an
add-on has no clock, environment, filesystem or network of its own: no *ambient authority*.
A component that imports WASI is refused at load.

### linked

An interface is linked when the host makes it available to an add-on's instance. Only
granted interfaces are linked, so an add-on that imports one it was not granted never
starts. A capability granted with an [empty scope](#empty-scope) is linked and lets nothing
through.

## Scopes

### resource

What a scope's patterns are matched against. It depends on the capability: an absolute
path, a kernel's name, a topic, a tool's name, a `state` key, `<service>:<method>`, a model
as `<provider>/<model>`, a secret's name, a host name, `<session>:<topic>`.

- **Not** a WIT `resource`, which is a handle type. The world has one, `credential`: see
  [handle](command.md#handle).

### pattern

The glob that scopes and event subscriptions are written in (`Pattern`). `*` matches any
run of characters, `/` and `.` included, and there is no other syntax. In a scope, a deny
pattern beats an allow pattern.

- **Decided, not built:** `*` within one segment and `**` across segments, with a host's
  name read label by label ([Capabilities](../design.md#capabilities)).
- **Not** the glob of the `find` tool, which has a syntax of its own.

### empty scope

A scope with no allow pattern (`Scope::none()`, `kernel = []` in an agent file). The
capability is linked, so the add-on starts, and every call to it is refused.

### within

`Scope::within`: a scope narrowed to what another also reaches, so that a resource must be
in both. It is how a loader passes on part of what it holds. *No amplification* is the rule
it keeps: a plugin never grants a plugin it loads more than it holds itself.

### no impersonation

The rule that a plugin cannot take another's identity. A plugin's stored state and its
place as a caller go by [name](plugins.md#name), so the tree never applies a plugin whose
name another loaded plugin holds.

### authority does not travel

A service acts with the grants of the plugin that provides it, never the caller's. So
providing a service is a deliberate grant of some of the provider's power to whoever may
call it, and the `service` scope says who may.

### protected path

A path no add-on can read or write through `fs-read` or `fs-write`, whatever its grant
says. The host binary and the compiled-code cache are protected from the start. The host
adds the rest with `WasmRuntime::protect`: the command adds the agent file, the log and the
person's own directory.

- It holds for add-ons only. A shell kernel is not held to it.

## Instances

### instance

One live instantiation of an add-on's component, with a memory of its own (`Instance`).
Today one instance serves every session, one call at a time.

- **Planned:** an instance for each session that calls the add-on.
- **Not** a "plugin instance" in the core's doc comments, which is a
  [fiber](plugins.md#fiber).

### blueprint

Everything needed to make a fresh instance of an add-on (`Blueprint`): used once when the
add-on is applied, and again each time it is restarted after a trap.

### trap

A fault that ends a call into an add-on: out of fuel, out of memory, a panic, or a call the
build stubbed out. A trap kills the instance, not the add-on, and the writes the call made
to `state` are dropped. A gate that traps denies.

### restart (of an add-on)

A new instance made from the blueprint after a trap and activated again. The add-on keeps
its registrations and loses its memory. After `Limits::restarts` restarts (3 by default)
the next trap *stops* the add-on: every call fails until it is reloaded. Recorded as
`plugin/trapped`, `plugin/restarted` and `plugin/stopped`.

- **Not** a [restart of a run](runs.md#restart-of-a-run), which is a run picked up after
  the process died.
- **Not** a reload, which unloads the add-on and applies it again.

### memory (of an instance)

An instance's own WebAssembly memory. It is a cache: it is gone after a trap, a reload or a
new process, and the host is to be free to let an unused instance go. What must last goes
through [state](#state).

- **Not** the `memory` add-on's [memories](#memory-saved), and not a read
  [from memory](record.md#from-memory).

### fuel

What a call into an add-on is metered in: one unit is roughly one WebAssembly instruction.
Each call has a fuel budget (`Limits::fuel_per_call`), and a call that runs out traps.

### limits (of the WebAssembly host)

`corduroy_wasm::Limits`: what bounds every add-on, whatever it was granted.

| Limit | Bounds | Default |
| --- | --- | --- |
| `fuel_per_call` | the work of one call | 2 000 000 000 |
| `memory_bytes` | an instance's memory | 64 MiB |
| `restarts` | restarts after a trap, before the add-on is stopped | 3 |
| `nested_wait` | how long a call from inside a plugin waits for a plugin busy elsewhere | 30 s |
| `cascade` | how many causes deep an event may be and still be delivered | 16 |
| `outbound_wait` | how long `llm` and `http` wait (an entry's `wait_seconds` changes it) | 120 s |
| `missed_events` | events kept for an add-on while it is in a call | 1024 |

- **Not** the [limits of a run](runs.md#limits-of-a-run).

### cascade

A chain of causes: an event an add-on raises while handling another names that one as its
cause. An add-on is not called for an event more than `Limits::cascade` causes deep, so
add-ons that set each other off are stopped, with `plugin/cascade` recorded.

### re-entry

A call that would enter an add-on already running further up the same chain of calls (an
add-on calling its own tool, or A calling B calling A). It is refused at once. A *nested
call*, made from inside one plugin to another that is busy on another thread, waits at most
`Limits::nested_wait`.

### missed event

An event an add-on did not hear because it was in a call and its queue was full. An event
that arrives while an add-on is in a call is otherwise kept and handed over when the call
returns. A full queue is recorded as `plugin/missed`, never dropped in silence.

### state

The `state` capability's store: a durable key-value store of the add-on's own. Each write
is a `state/set` or `state/remove` event from the add-on, and the store is what those
events add up to, so it outlives a restart, a reload and the process. The writes of one
call are kept only if the call returns.

- **Not** a fiber's [state](plugins.md#pending-active-failed), a kernel's state (what it
  keeps between cells), or how a secret [stands](command.md#stands).

## What an add-on may be

### script host

One shipped add-on (`sdk/js/script-host`) that runs automations written as JavaScript text.
The same component is loaded once for each automation, with that automation's *script* as
its configuration and its own grants, so nothing is compiled. A script is handed a `host`
object and returns a *plugin object*.

- The `host` object is not a capability and grants nothing. It is how a script reaches the
  capabilities, each call still checked against that automation's grants.
- **Not** [the host](../../GLOSSARY.md#host).

### automation

An add-on that does without a model what the agent used to do by hand. It has a trigger (an
event subscription), an action (host calls, and other plugins' tools through the `tools`
capability) and, if it wants one, a model (`llm` for one question, the `sessions` service
for a run). Most are scripts the script host runs.

### package

**Planned.** How an add-on is kept and passed on: a folder holding a manifest and either a
component or a script. What a package wants is a request, and a person's yes is kept for
the grants and not for the code. A bare `.wasm` file with a `[[plugins]]` entry stays.

- **Not** the WIT package (`corduroy:plugin`), a language's packages (npm, PyPI), or the
  archive `scripts/package.sh` makes of a build.

### manifest

**Planned.** The small text file of a package: a name, a description, a version, and what
the add-on wants. It grants nothing.

- Today there is no manifest: what an add-on needs is read from its
  [imports](#import).

### promote

**Planned.** A person's act of copying a package from a project to the account level, to
have it in every workspace. The agent cannot change a promoted package.

### shipped add-on

An add-on built from `plugins/` and distributed with the command. Their tools and
configuration are in the [shipped add-ons reference](../reference/shipped-add-ons.md), and
keep changing after 1.0.

| Add-on | Contributes |
| --- | --- |
| `pi-tools` | the tools `read`, `write`, `edit`, `bash`, `tree` |
| `lean-shell` | `bash` in `pi-tools`' place, each command through `rtk`; off in the default agent |
| `search` | `grep`, `find`, through `fs-read` alone |
| `fetch` | `web_fetch` |
| `skills` | tools to list, view and manage skills, and their index in the prompt |
| `approval` | a gate at `tool/call`: [permission modes](gates.md#permission-mode) |
| `inspect` | a gate at `tool/call`: dangerous commands, credentials, repetition, injected instructions |
| `hints` | hint files in the prompt |
| `today` | the date in the prompt, and the tool `now` |
| `todo` | a todo list for each session |
| `memory` | memories saved by category |
| `recall` | search of earlier conversations in the log |
| `summarize` | a file or directory summarised by a model of its own |
| `review` | a second model reviews the change |
| `compact` | the `compaction` service |
| `subagents` | `delegate`: a child session for a task |
| `viewer` | the log as a page of files |
| `plugin-manager` | tools to find, load and unload add-ons; off in the default agent |

`testbed` is for the host's tests only. `plugins/guest` and `plugins/shell-tool` are
libraries, not add-ons.

### skill

A directory holding a `SKILL.md` that describes how to do something, which the agent writes
for itself and the `skills` add-on manages. It is text the model reads, and data, not a
plugin.

### hint file

A context file the `hints` add-on puts in the system prompt (`AGENTS.md`, `.goosehints`).
Data, not a plugin.

### memory (saved)

A short note the `memory` add-on keeps for later, filed under a category. Data, not a
plugin.

- **Not** an instance's [memory](#memory-of-an-instance).

## Sandboxing

### sandbox

Three different things go by the name, and they land in different places.

| Layer | Answers | Where |
| --- | --- | --- |
| Plugin isolation | What can an add-on's code do? | the core tier: no WASI, granted interfaces only, scope checks, fuel and memory limits |
| Execution sandbox | What can a command the model runs do? | a kernel. The shipped shell is not one |
| Policy | Should this call happen at all? | a gate. Policy is not a sandbox |

"Add-ons are sandboxed" means the first. The *outer sandbox* is a container or virtual
machine a person puts round the whole harness, which nothing here promises or relies on.
The *inner* one is the harness's own: capabilities for add-ons, and the
[confined shell](plugins.md#confined-shell) for what a kernel runs.
