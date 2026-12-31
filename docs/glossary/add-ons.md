# Glossary: add-ons

Part of the [glossary](../../GLOSSARY.md). The words for an add-on as something that runs
and as something that is kept: its instances, what bounds them, and the forms an add-on
takes. *Add-on* is in the [top-level file](../../GLOSSARY.md#plugins), and the boundary it
sits behind is under [capabilities](capabilities.md).

## Instances

### instance

One live instantiation of an add-on's component, with a memory of its own (`Instance`).
Today one instance serves every session, one call at a time.

- **Planned:** an instance for each session that calls the add-on.
- **Not** a [fiber](plugins.md#fiber), which is a loaded plugin's place in the tree: an
  add-on has one fiber and, over its life, many instances.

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
`add-on/trapped`, `add-on/restarted` and `add-on/stopped`.

- **Not** a [restart of a run](runs.md#restart-of-a-run), which is a run picked up after
  the process died.
- **Not** a reload, which unloads the add-on and applies it again.

### memory (of an instance)

An instance's own WebAssembly memory. It is a cache: it is gone after a trap, a reload or a
new process, and the add-on host is to be free to let an unused instance go. What must last
goes through [state](#state).

- **Not** the `memory` add-on's [memories](#memory-saved), and not a read
  [from memory](log.md#from-memory).

### state

The `state` capability's store: a durable key-value store of the add-on's own. Each write
is a `state/set` or `state/remove` event from the add-on, and the store is what those
events add up to, so it outlives a restart, a reload and the process. The writes of one
call are kept only if the call returns.

- **Not** a fiber's [state](plugins.md#pending-active-failed), a kernel's state (what it
  keeps between cells), or how a secret [stands](secrets.md#stands).

## What bounds an add-on

### fuel

What a call into an add-on is metered in: one unit is roughly one WebAssembly instruction.
Each call has a fuel budget (`Limits::fuel_per_call`), and a call that runs out traps.

### limits (of the add-on host)

`corduroy_wasm::Limits`: what bounds every add-on, whatever it was granted.

| Limit | Bounds | Default |
| --- | --- | --- |
| `fuel_per_call` | the work of one call | 2 000 000 000 |
| `memory_bytes` | an instance's memory | 64 MiB |
| `restarts` | restarts after a trap, before the add-on is stopped | 3 |
| `nested_wait` | how long a call from inside an add-on waits for an add-on busy elsewhere | 30 s |
| `cascade` | how many causes deep an event may be and still be delivered | 16 |
| `outbound_wait` | how long `llm` and `http` wait (an entry's `wait_seconds` changes it) | 120 s |
| `missed_events` | events kept for an add-on while it is in a call | 1024 |

- **Not** the [limits of a run](runs.md#limits-of-a-run).

### cascade

A chain of causes: an event an add-on raises while handling another names that one as its
cause. An add-on is not called for an event more than `Limits::cascade` causes deep, so
add-ons that set each other off are stopped, with `add-on/cascade` recorded.

### re-entry

A call that would enter an add-on already running further up the same chain of calls (an
add-on calling its own tool, or A calling B calling A). It is refused at once. A *nested
call*, made from inside one add-on to another that is busy on another thread, waits at most
`Limits::nested_wait`.

### missed event

An event an add-on did not hear because it was in a call and its queue was full. An event
that arrives while an add-on is in a call is otherwise kept and handed over when the call
returns. A full queue is recorded as `add-on/missed`, never dropped in silence.

## What an add-on may be

### script host

One shipped add-on (`sdk/js/script-host`) that runs automations written as JavaScript text.
The same component is loaded once for each automation, with that automation's *script* as
its configuration and its own grants, so nothing is compiled. A script is handed a `host`
object and returns an *add-on object*.

- The `host` object is not a capability and grants nothing. It is how a script reaches the
  capabilities, each call still checked against that automation's grants.
- **Not** [the host](../../GLOSSARY.md#the-whole), nor the
  [add-on host](capabilities.md#add-on-host): it is an add-on, on the guest side of the
  boundary. Always the two words.

### automation

An add-on that does without a model what the agent used to do by hand. It has a trigger (an
event subscription), an action (host calls, and other plugins' tools through the `tools`
capability) and, if it wants one, a model (`llm` for one question, the `sessions` service
for a run). Most are scripts the script host runs. A trigger by event is built. A trigger by
time needs a scheduler extension, which is not; a tool call that waits for a time is a
[prototype](../prototypes.md#x27-a-tool-call-that-waits-for-a-time).

### package

**Planned.** How an add-on is kept and passed on: a folder holding a manifest and either a
component or a script. What a package wants is a request, and a person's yes is kept for
the grants and not for the code. A bare `.wasm` file with an `[[add-ons]]` entry stays.
One form of it is a [prototype](../prototypes.md#x26-packages-the-agent-writes), a folder
in `.corduroy/packages/` that the agent writes and loads with `packages__load`.

- **Not** the WIT package (`corduroy:add-on`), a language's packages (npm, PyPI), or the
  archive `scripts/package.sh` makes of a build.

### manifest

**Planned.** The small text file of a package: a name, a description, a version, and what
the add-on wants. It grants nothing. The
[prototype](../prototypes.md#x26-packages-the-agent-writes) reads it as `add-on.toml` or
`corduroy-add-on.toml`, with what is wanted under `[wants]`.

- Today there is no manifest: what an add-on needs is read from its
  [imports](capabilities.md#import).

### promote

**Planned.** A person's act of copying a package from a project to the account level, to
have it in every workspace. The agent cannot change a promoted package.

### shipped add-on

An add-on built from `add-ons/` and distributed with the command. Their tools and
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
| `saved-prompts` | prompts kept as files, typed as [chat commands](command.md#chat-command); a prototype, off in the default agent |
| `today` | the date in the prompt, and the tool `now` |
| `todo` | a todo list for each session |
| `memory` | memories saved by category |
| `recall` | search of earlier conversations in the log |
| `summarize` | a file or directory summarised by a model of its own |
| `review` | a second model reviews the change |
| `compact` | the `compaction` service |
| `subagents` | `delegate`: a child session for a task |
| `viewer` | the log as a page of files |
| `add-on-manager` | tools to find, load and unload add-ons; off in the default agent |

`testbed` is for the tests only. `add-ons/guest` and `add-ons/shell-tool` are
libraries, not add-ons.

### add-on path

Where an add-on given by a relative `path` is looked for, in order: each directory in
`CORDUROY_ADD_ON_PATH`, the `add-ons` directory beside the program, the source tree's
`add-ons/target`, and last the agent file's directory. What ships comes before what a
workspace holds, so a repository cannot stand its own `approval.wasm` in for the shipped
one.

## What an add-on manages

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
