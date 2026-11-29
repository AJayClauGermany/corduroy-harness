# Glossary

The words this project uses with a meaning of its own, each defined once. Many are ordinary
words given a narrow sense (*effect*, *commit*, *step*, *host*), and several mean one thing
here and another elsewhere, or two things here. This page is for remembering which.

It is written for two readers: a person who wants the exact meaning of a word as it was
fixed, and an agent reading the code that needs the same vocabulary the code was written
in.

- [The core vocabulary](#who-and-what) is on this page: the forty or so words everything
  else is said in.
- [Words with more than one meaning](#words-with-more-than-one-meaning) is the place to
  look when a sentence does not make sense.
- The rest is in a file for each topic, listed under [Parts](#parts).
- [The index](#index) lists every word and where it is defined.

## How to read an entry

An entry says what the word means *here*, in a sentence or two. Then, where it helps:

- **Not** says what the word is taken for and is not, or which other meaning it has.
- *Code* names what carries the word: a type, a key of the agent file, a topic.
- **Planned**, **Decided, not built** and **Prototype** mark something that is not simply
  built. An entry with no mark describes the code as it is.

A word is defined in one place only. Where this glossary and the code or the
[design record](docs/design.md) disagree, the glossary is the one that is wrong: correct
it. A word that is new, or whose meaning has moved, gets its entry in the same change.

## Parts

| File | Holds the words for |
| --- | --- |
| [Plugins and the plugin tree](docs/glossary/plugins.md) | how a plugin gets in, what it sets up, how it leaves; kernels; how an extension is built in |
| [Add-ons, capabilities and the sandbox](docs/glossary/add-ons.md) | the plugin world, scopes, instances and traps, what an add-on may be, the shipped add-ons |
| [Events, the log and the conversation](docs/glossary/record.md) | the stream and its store, an event's fields, committing and hearing, reading back |
| [Sessions, runs and the loop](docs/glossary/runs.md) | a run's life and its endings, the loop's parts, tool calls, asking the model, compaction |
| [Gates, asks and answers](docs/glossary/gates.md) | deciding whether something may happen, and a person's part in it |
| [The command, the agent file and secrets](docs/glossary/command.md) | the command's words, an entry and its kind, secrets and sign-ins, what a person looks at |
| [How the project speaks of itself](docs/glossary/project.md) | how settled something is, where a question lives, what 1.0 is measured by, what was borrowed |

## Who and what

### person

The human who uses an agent: who gives it goals, grants and answers. The docs say *the
person* and not "the user", because `user` is taken twice over, as an event source and as a
message role: see [user](docs/glossary/record.md#user).

### agent

One configured whole that a person talks to: a plugin tree, an event stream and a loop
around a model, as one agent file describes it. In code it is a `Harness`.

- **Not** the event source `agent`, which is the model alone: a `message` or a `tool/call`
  from `agent` is something the model wrote.
- A *sub-agent* is a [child session](docs/glossary/runs.md#child-session) of the same
  agent, not a second agent.

### model

What is asked and answers. A plugin and a grant name a model as `<provider>/<model>`. The
agent file's `model` key holds the provider's own name for it. A model is never trusted:
whatever it can do through its tools, anyone who gets text in front of it can do, so the
limits are on what its tools reach and never on what it is told.

- In code `Model` is also a trait: see
  [provider and model](docs/glossary/runs.md#provider-and-model-the-two-traits).

### provider

A named source of models: a `[providers.<name>]` entry of the agent file, built into a
`Provider` that the loop asks on every request, looked up by name in the `Providers`
registry. The model is a service: swapping the plugin that supplies the provider swaps the
model.

- **Not** the *provider of a service*, which is whichever plugin provides that service.
- A provider's [kind](docs/glossary/command.md#provider-kind) is the protocol it speaks.

### harness

Three things, told apart by context.

1. This project, as against other agent harnesses (Goose, Pi and the rest).
2. `Harness`, the value a host holds: one [agent](#agent).
3. The crate `corduroy-harness` (`src/`), which the docs also call *the loop*. "The harness
   records" and "the harness keeps" mean this crate's code that holds for every run,
   outside any [`Loop`](#loop).

### host

The program that holds a `Harness`: it puts the agent together, opens the log and drives
the runs. The `corduroy` command is one, and a program that
[embeds](docs/glossary/project.md#embed) the harness is another.

- Four other things are called *host*: see
  [words with more than one meaning](#words-with-more-than-one-meaning).

### command

The `corduroy` binary (`crates/corduroy-cli`): the shipped host. "The command" in the docs
is always this program. Its subcommands are *commands* too (`check`, `doctor`).

- **Not** a shell command the model runs in a kernel, and not a
  [chat command](docs/glossary/command.md#chat-command).

### core

Two things, and which is meant decides what a sentence about it covers.

1. The crate `corduroy-core`: the plugin tree, capabilities, the event stream, and the
   registries with their traits. It builds without the standard library and has no
   dependencies. "The core is frozen at 1.0" and "the core knows nothing about WebAssembly
   or models" mean this.
2. The core *tier*: everything that is always there and cannot be unloaded. That is
   `corduroy-core`, the plugin world, the WebAssembly host that enforces it
   (`corduroy-wasm`) and the loop (`corduroy-harness`). It is the
   [trusted base](docs/glossary/project.md#trusted-base).

## Plugins and what they may do

### plugin

Anything plugged into the core through `corduroy_core::Plugin` and unplugged again:
everything it registers is an [effect](#effect), reverted when it is unloaded. There are
two kinds, extensions and add-ons, told apart by how they get in and not by what they
contribute.

- Several identifiers say *plugin* and reach add-ons only (`[[plugins]]`, the `plugins`
  capability, `plugin/load`): see
  [names older than the terms](docs/glossary/plugins.md#names-older-than-the-terms).

### extension

A native plugin: Rust compiled into the command, trusted with the host's authority. It gets
in by rebuilding the command, and the agent file then turns it on by
[kind](docs/glossary/plugins.md#extension-kind). It may do what only native code can: start
processes, open sockets, add a kernel, a decision point or a step of the loop.

- The line is how it gets in, not what it does: `corduroy-mcp` contributes nothing but
  tools and is an extension, because it starts processes.
- **Not** what other harnesses call an extension, which is their word for any plugin.

### add-on

A WebAssembly plugin: a component built against the plugin world, plugged in as a `.wasm`
file at start (`[[plugins]]`) or while the agent runs, with nothing rebuilt. It holds no
authority beyond its [grants](#grant). Anything a third party or the agent itself wrote is
an add-on.

### effect

Something a plugin set up through its `Context`, recorded on the plugin with the function
that undoes it: a tool registered, a service provided, a listener, a child plugin.
Unloading the plugin runs its effects backwards, so it leaves nothing behind.

- **Not** the loop's `Effect`, which is something a step wants recorded: see
  [effect (of a step)](docs/glossary/runs.md#effect-of-a-step). The two are unrelated.
- **Not** "side effect" in general.

*Code:* `Context::effect`, `ctx.provide`, `ctx.on`, `Registry::register`.

### service

Two things, both reached by name.

1. A value a plugin or the host [provides](docs/glossary/plugins.md#provide) under a name,
   which other plugins list in [inject](docs/glossary/plugins.md#inject) and use. It is
   typed, and native only. The registries are services of this sort (`tools`, `gates`,
   `loops`). "A plugin follows the services it injects" means this.
2. A `Service` in the `Services` registry: called by name, with a method and a payload of
   JSON text, and told the caller's name. It is what crosses the WebAssembly boundary (the
   `service` capability, the `handle-call` export). `sessions` and `compaction` are of this
   sort, and a `service` grant means this.

### registry

A named collection plugins contribute entries to (`Registry`). A name has one entry in use,
and an entry is removed when the plugin that registered it is unloaded. The core has eight,
one for each [kind of contribution](docs/glossary/plugins.md#kinds-of-contribution):
`Tools`, `Prompts`, `Kernels`, `Gates`, `Services`, `Models`, `Secrets`, `HttpClients`. The
loop has its own: `Providers`, `Operations`, `Loops`.

- **Not** a package registry. There is none.

### capability

One host interface of the plugin world that an add-on may import: `fs-read`, `kernel`,
`http` and thirteen more. An add-on reaches nothing any other way. Capabilities are for
add-ons only: an extension holds the host's authority and is checked by nothing.

- **Not** an ability in general. "The capabilities" is always this list of sixteen.

### grant

A capability given to an add-on together with its scope (`Grants`, the `grants` table of a
`[[plugins]]` entry). An add-on that imports a capability it was not granted never starts.

- **Planned:** a session holds grants too, and a host call has to pass both.

### scope

Two things.

1. A capability's scope (`capability::Scope`): allow patterns and deny patterns over the
   capability's [resources](docs/glossary/add-ons.md#resource), where deny wins. Every host
   call checks its resource against it.
2. The [call scope](docs/glossary/runs.md#call-scope) (`call::Scope`): what a thread is
   being called for.

## What plugins contribute

### tool

Something the model can ask the harness to do, registered by a plugin in `Tools` under a
name and described by a `ToolSpec`. The harness has no tool of its own. A name belongs to
one plugin unless another is said to [stand in](docs/glossary/plugins.md#stand-in) for it.

### tool call

One request to run a tool with an input, made by the model or, through the `tools`
capability, by a plugin. It has an id, passes the gates, and leaves a
[trail](docs/glossary/runs.md#trail) in the log. A tool that fails gives an error result,
which goes back to the model: it is data, not a failure of the run.

- *Call* alone may also be a service call, a host call or a model call.

### kernel

A long-lived interpreter that keeps its state between calls (`Kernel`): in what ships, a
persistent shell whose variables and working directory carry over. Code runs in it one
[cell](docs/glossary/plugins.md#cell) at a time. It is also the only way a process is
started.

- **Not** the operating system's kernel.
- **Not** a sandbox. The shipped shell can do whatever the person's account can, so *which
  kernel an add-on may use* is the security decision.

### gate

A plugin asked, before something happens, whether it may (`Gate`, the `gate` export). It
answers with a [verdict](#verdict) or has no opinion. Gates decide and events observe: an
event's emitter gets nothing back, and a gate's answer is had before the thing happens.

### decision point

A named place where the gates are asked: `tool/call` and `plugin/load` (the core's),
`session/start` (the loop's), and any an extension
[declares](docs/glossary/gates.md#declare). *Point* for short. Asking at a point nobody
declared is denied.

- A point shares its name with the topic of the event that records the thing happening.
  They are different: the point is the question, the event is the record.

### verdict

A gate's answer: `allow`, `ask` or `deny`. The set is closed. An `ask` and a `deny` carry a
reason. The strictest of all gates' verdicts wins, and it is recorded before the thing
happens.

## The record

### event

One thing that happened, on the event stream (`Event`). It has an id, the time its commit
was stored, a [source](docs/glossary/record.md#source), a
[topic](docs/glossary/record.md#topic) and a payload, and, where they apply, a session and
a cause. Whoever emits an event gets nothing back.

### commit

A batch of events stored whole or not at all, before any listener or the next step sees
them. One step of the loop is one commit, and a tool call leaves several.

- **Not** a git commit.

### log

Three things.

1. *The log*: everything committed, as it is kept. For the command it is
   `.corduroy/log.jsonl`. Three nearby words pick out sides of it: the
   [event stream](docs/glossary/record.md#event-stream) is the log in the running process,
   with its listeners; a [store](docs/glossary/record.md#store) is what keeps it durably;
   the [record](docs/glossary/record.md#record) is the same thing taken as an account of
   what happened.
2. `Log`: the core's trait that a store implements.
3. The `log` capability: a diagnostic line an add-on writes, recorded as `plugin/log`. The
   `log-read` capability reads the log in the first sense.

### session

One conversation among the many a log holds, with an id (`main` to begin with). Every event
of a run names its session. A session may be started from another for a task. It is the
unit of concurrency: inside one, one thing happens at a time.

- It is not a login or a process's lifetime: a session outlives any number of processes.
- `Session` in code is one conversation as a step of the loop sees it. The `session`
  capability and the `sessions` service are different things again: see
  [sessions service](docs/glossary/runs.md#sessions-service).

### conversation

The messages of one session, in order, rebuilt from its `message` events. It is a
[projection](docs/glossary/record.md#projection) of the log and is kept nowhere else. What
the *model is sent* is the conversation with a summary in place of whatever a
[compaction](docs/glossary/runs.md#compaction) hid.

### message

One thing said in a conversation (the core's `Message`): said by one of two
[roles](docs/glossary/record.md#role) and made of
[parts](docs/glossary/record.md#part-of-a-message). It is recorded as a `message` event.

## Running

### run

The work one message starts, from that `message` to the `turn/end` that says how it ended:
a series of steps over one session. A session has at most one run under way.

- `Run` in code is one step of a run as a loop sees it.
- `turn/end` ends a run, whatever its name says.

### turn

Four things. The first two are the ones that matter.

1. *The current turn*: the messages of a conversation from the last one a person wrote on.
2. A *model turn*: one answer of the model's within the current turn. `max_turns` and the
   ending `turn-limit` count these.
3. `turn/end`: the event that ends a [run](#run).
4. In the plugin world, `turn` is one message of an `llm` request.

A run usually spans one turn. A message recorded under the person's role in the middle of
a run (a [nudge](docs/glossary/runs.md#nudge)) starts a new turn inside the same run.

### step

Two things, one seen from the loop and one from the conversation.

1. One pass of the loop: the first part that does something is the step, and its effects
   become one commit.
2. In a conversation: one message of the model's with the results of the calls it asked
   for. "The results of one step" and "the cut falls where a step begins" mean this.

### loop

Two things.

1. The agent loop as a whole: steps taken until the run ends or waits. *The loop* is also
   the docs' name for the crate `corduroy-harness`.
2. A `Loop`: what one step of a run does, registered by name in `Loops` and looked up on
   every step. The [standard loop](docs/glossary/runs.md#standard-loop) is the one
   registered as `default`.

What every run must keep (a stop, a wait, child sessions, the recorded end) stays in the
harness, outside any `Loop`.

### operation

One step added to the standard loop (`Operation`): it looks at the session and says what to
record, and never acts itself. The host adds one with `Harness::with_operation`, and an
extension registers one in `Operations`. Operations are native. A step that calls a tool or
asks the model is a `Loop`, not an operation.

### wait

A tool call *waits* when whatever served it says its result will come with a signal
(`call::wait_for`). The call gets a placeholder and a `tool/wait`, and the run stops before
the model is asked again. The wait is in the log, so it outlives the process. A run also
waits when a gate asks and a person has not answered: see
[waiting](docs/glossary/runs.md#waiting).

### signal

A named event that brings a waiting tool call its result (the topic `signal`,
`Harness::signal`). A child session's end is one. A signal resumes, where an event is only
watched.

- **Not** an operating system's signal, such as the one Ctrl-C sends.

### stop

A person's request that a run end now: Ctrl-C, `corduroy stop`, the page, `Harness::stop`.
It is recorded as `run/stop`, the running tool is told through its call scope, calls not
yet begun are answered as not run, and the run ends as `stopped`.

- **Not** a [stop reason](docs/glossary/runs.md#stop-reason), which is why a model stopped
  writing.
- **Not** an add-on that was *stopped* after trapping too often, and not `Next::Stop`, by
  which an operation ends a run without the ending `stopped`.

### resume

To carry on from the log after the process ended. In prose it means continuing an
unfinished run, with the guarantee that no tool is run twice unless it said that is safe.
In code it is two steps: `Harness::resume` rebuilds the sessions from a loaded stream, and
`Harness::continue_run` (`corduroy continue`) picks the unfinished run up.

- It re-executes nothing: see [replay](docs/glossary/record.md#replay).

## Where an agent lives

### agent file

`corduroy.toml`: one TOML file describing everything one agent can do. It names the model,
the providers, kernels, secrets, MCP servers and extensions, and the add-ons with what each
is granted. One file is one whole agent: there is no merging. Its keys are only ever added
to.

### workspace

The folder an agent works in: `--workspace`, or the current directory. `{workspace}` in an
agent file, and where `.corduroy/` is kept.

- Grants bound the file tools to it. A shell kernel is not bound by it.
- **Not** a Cargo workspace. The repository has two of those: the host's and `plugins/`.

## How settled something is

### built, planned, decided not built

The marks the design record puts on what it describes.

| Mark | Means |
| --- | --- |
| built | in the code, as described |
| planned | where the design is going. A section or a table row marked so describes the target, not the code |
| decided, not built | the question is answered and the answer is not yet in the code |
| still to do | the remaining part of something partly built |

A sentence of the design record with no mark describes the code as it is.

### prototype

One form of an open answer, built so that it can be used and argued with. It decides
nothing: its question stays in `docs/open-questions.md`. Its code says it is a prototype
and names the question, it is listed in `docs/prototypes.md` (X-numbered) with what it
found, and it is promised to nobody.

### frozen, stable

The two levels a contract holds at from 1.0.

| Level | Means | Holds for |
| --- | --- | --- |
| frozen | closed: no new concept, and growth only where it was marked before 1.0 | `corduroy-core`; the plugin world's exports and shared types |
| stable | changes only by adding: nothing written against what was there breaks | the plugin world's imports, the loop's traits and registries, the WebAssembly host's API, the log, the standard extensions and the agent file |

Before 1.0 nothing is frozen. See
[marked for growth](docs/glossary/project.md#marked-for-growth).

## Words with more than one meaning

Each row is a word that means more than one thing in this repository, or one thing here and
another elsewhere. The first meaning listed is the one meant when nothing says otherwise.

| Word | Meanings |
| --- | --- |
| agent | the configured whole a person talks to ([agent](#agent)) · the event source `agent`, which is the model · a *sub-agent*, which is a [child session](docs/glossary/runs.md#child-session) |
| answer | what the model says without asking for a tool ([answer and progress](docs/glossary/command.md#answer-and-progress)) · a person's reply to an ask ([answer](docs/glossary/gates.md#answer-a-persons)) · what a service returns |
| ask | the verdict `ask` · one question waiting for a person · the plain verb, as in "ask the model" ([ask](docs/glossary/gates.md#ask)) |
| budget | a tool's [result budget](docs/glossary/runs.md#result-budget) · a run's budgets ([limits of a run](docs/glossary/runs.md#limits-of-a-run)) · the [fuel](docs/glossary/add-ons.md#fuel) of one call · the [trusted base](docs/glossary/project.md#trusted-base)'s size |
| call | a [tool call](#tool-call) · a call to a [service](#service) · a [host call](docs/glossary/add-ons.md#host-call) · a model call ([model request](docs/glossary/runs.md#model-request)) · the [call scope](docs/glossary/runs.md#call-scope) |
| check | the command `check` ([check, doctor](docs/glossary/command.md#check-doctor)) · a host function checking a resource against a scope · the [conformance](docs/glossary/project.md#conformance) checks |
| commit | events stored together ([commit](#commit)) · a git commit |
| compaction | an event topic · a service · a step of the loop · the add-on `compact` ([compaction](docs/glossary/runs.md#compaction)) |
| context | a plugin's handle on the tree ([context](docs/glossary/plugins.md#context)) · how much a model holds ([context](docs/glossary/runs.md#context-of-a-model)) |
| core | the crate `corduroy-core` · the core tier ([core](#core)) · Rust's `core` library, and a WebAssembly *core module* |
| cut | a tool result shortened for the model ([cut](docs/glossary/runs.md#cut)) · where a compaction's summary begins · the ending `cut-off` · a run *cut short*, which is [interrupted](docs/glossary/runs.md#interrupted) |
| effect | a plugin's registration with its undo ([effect](#effect)) · something a step wants recorded ([effect](docs/glossary/runs.md#effect-of-a-step)) |
| entry | a named table of the agent file ([entry](docs/glossary/command.md#entry)) · what is registered under a name in a [registry](#registry) |
| environment | the event source `environment`: a tool or kernel reporting ([source](docs/glossary/record.md#source)) · a process's environment variables ([plain variables](docs/glossary/plugins.md#plain-variables)) |
| harness | this project · the value `Harness` · the crate `corduroy-harness` ([harness](#harness)) · another project's harness |
| host | the program that holds a `Harness` ([host](#host)) · the WebAssembly host, `corduroy-wasm`, as in [host call](docs/glossary/add-ons.md#host-call) · the event source `host`, which is the harness itself · a network host name, as in an `http` grant or a secret's [hosts](docs/glossary/command.md#hosts-of-a-secret) · the [script host](docs/glossary/add-ons.md#script-host) and the `host` object it hands a script |
| instance | one live instantiation of an add-on ([instance](docs/glossary/add-ons.md#instance)) · a "plugin instance" in the core's comments, which is a [fiber](docs/glossary/plugins.md#fiber) |
| interrupted | a run whose process died · the error result of a call that was running then ([interrupted](docs/glossary/runs.md#interrupted)) |
| keep | where a sign-in is kept · how a value is put into a secret · which part of a long result is kept ([keep](docs/glossary/command.md#keep)) · `keep_from`, the first message a compaction leaves |
| kernel | a long-lived interpreter ([kernel](#kernel)) · the operating system's kernel |
| kind | an [extension kind](docs/glossary/plugins.md#extension-kind) · a kernel's, secret's or provider's kind, and others ([kind](docs/glossary/command.md#kind)) · one of the eight [kinds of contribution](docs/glossary/plugins.md#kinds-of-contribution) |
| limit | a run's limits ([limits of a run](docs/glossary/runs.md#limits-of-a-run)) · the WebAssembly host's [limits](docs/glossary/add-ons.md#limits-of-the-webassembly-host) · the [stop reason](docs/glossary/runs.md#stop-reason) `limit` · the restart limit |
| log | the event log · the trait `Log` · the `log` capability ([log](#log)) |
| loop | the agent loop, and the crate · a `Loop` ([loop](#loop)) |
| memory | an add-on instance's memory ([memory](docs/glossary/add-ons.md#memory-of-an-instance)) · what the `memory` add-on saves ([memory](docs/glossary/add-ons.md#memory-saved)) · a read [from memory](docs/glossary/record.md#from-memory) |
| model | what is asked and answers ([model](#model)) · the trait `Model` ([provider and model](docs/glossary/runs.md#provider-and-model-the-two-traits)) · the name in a request ([model name](docs/glossary/runs.md#model-name)) |
| package | how an add-on is to be kept and passed on ([package](docs/glossary/add-ons.md#package)) · the WIT package · a language's packages · the archive of a build |
| page | the `page` extension · the `viewer` add-on's files · a page of a paged read ([page](docs/glossary/command.md#page)) · a web page |
| part | a [part of a message](docs/glossary/record.md#part-of-a-message) · a [prompt part](docs/glossary/plugins.md#prompt-part) · a part of the [standard](docs/glossary/plugins.md#standard) · the [parts of a run](docs/glossary/runs.md#parts-of-a-run) · the `part` of a resource written `whole:part`, as a service's method is |
| piece | a fragment of an answer being written ([piece](docs/glossary/runs.md#piece)) · a numbered piece of a long [keychain](docs/glossary/command.md#keychain) value |
| placeholder | `{workspace}` and its like in an agent file ([placeholder](docs/glossary/command.md#placeholder)) · a waiting call's result ([placeholder](docs/glossary/runs.md#placeholder-of-a-waiting-call)) · what a [masked](docs/glossary/command.md#absent-masked-passed-through) secret is set to |
| plugin | an extension or an add-on ([plugin](#plugin)) · in older identifiers, an add-on only ([names older than the terms](docs/glossary/plugins.md#names-older-than-the-terms)) |
| progress | what the command writes that is not the answer ([answer and progress](docs/glossary/command.md#answer-and-progress)) · a `model/progress` [checkpoint](docs/glossary/runs.md#checkpoint) · how far the log says a tool call got · output from a running tool (planned) |
| provider | a source of models ([provider](#provider)) · the plugin that provides a [service](#service) |
| replay | three things kept apart ([replay](docs/glossary/record.md#replay)) · [replay-safe](docs/glossary/runs.md#replay-safe) |
| request | a [model request](docs/glossary/runs.md#model-request) · a [request to the plugin tree](docs/glossary/plugins.md#request-to-the-plugin-tree) · a [request to a gate](docs/glossary/gates.md#request-to-a-gate) · an HTTP request · what a workspace's file or a package asks for ([request](docs/glossary/command.md#request-of-a-workspace-or-a-package)) · what the person asked for in a turn |
| restart | a [run](docs/glossary/runs.md#restart-of-a-run) picked up after a crash · a new [instance](docs/glossary/add-ons.md#restart-of-an-add-on) after a trap · a new process |
| scope | a capability's scope · the call scope ([scope](#scope)) |
| service | a provided value · a `Service` called in JSON ([service](#service)) |
| session | a conversation in the log · `Session`, a step's view of it · the `session` capability · the `sessions` service ([session](#session)) |
| settle | the plugin tree applying what is pending ([settle](docs/glossary/plugins.md#settle)) · `End::settled`, how a run with nothing left to do ends · `Gates::settle`, a prototype |
| shape | a data format, as in "the conversation's shape" · [shaping](docs/glossary/runs.md#shaping) a request |
| signal | what a waiting call waits for ([signal](#signal)) · an operating system's signal |
| source | who produced an event ([source](docs/glossary/record.md#source)) · where a secret's value comes from · "source of truth" |
| state | an add-on's durable store ([state](docs/glossary/add-ons.md#state)) · a fiber's state ([pending, active, failed](docs/glossary/plugins.md#pending-active-failed)) · what a kernel keeps between cells · how a secret [stands](docs/glossary/command.md#stands) |
| step | a pass of the loop · a model's message with its results ([step](#step)) · "step 9" of the design record's order of work |
| stop | a person's request ([stop](#stop)) · a [stop reason](docs/glossary/runs.md#stop-reason) · an operation ending a run ([step result](docs/glossary/runs.md#step-result)) · an add-on stopped after traps ([restart](docs/glossary/add-ons.md#restart-of-an-add-on)) |
| store | what keeps the log ([store](docs/glossary/record.md#store)) · an add-on's [state](docs/glossary/add-ons.md#state) store · where a [sign-in](docs/glossary/command.md#sign-in) is kept |
| tier | core, extensions, add-ons ([tier](docs/glossary/project.md#tier)) · a level of task in the model bench |
| token | the unit of a model's context ([token](docs/glossary/runs.md#token-of-a-model)) · the page's admission token ([token](docs/glossary/command.md#token-the-pages)) · an access or bearer token, which is a [credential](docs/glossary/command.md#credential) |
| trial | a question tried both ways · one attempt in the model bench ([trial](docs/glossary/project.md#trial)) |
| turn | the current turn · a model turn · `turn/end` · a message of an `llm` request ([turn](#turn)) |
| user | the event source: the person · the message role: the person's side ([user](docs/glossary/record.md#user)) |
| wait | a tool call or a run waiting in the log ([wait](#wait), [waiting](docs/glossary/runs.md#waiting)) · a bounded wait inside a host call ([limits](docs/glossary/add-ons.md#limits-of-the-webassembly-host)) |
| workspace | the folder an agent works in ([workspace](#workspace)) · a Cargo workspace · the folder store's workspace file |
| world | the plugin world ([plugin world](docs/glossary/add-ons.md#plugin-world)) · the outside world, in plain speech |

## Index

Every word, and where it is defined. Words in parentheses say which sense is meant.

**0–9** [1.0](docs/glossary/project.md#10)

**A** [absent](docs/glossary/command.md#absent-masked-passed-through) · [account level](docs/glossary/command.md#account-level-project-level) · [ACP](docs/glossary/project.md#connected-harness) · [activate](docs/glossary/add-ons.md#activate) · [active](docs/glossary/plugins.md#pending-active-failed) · [add-on](#add-on) · [agent](#agent) · [agent file](#agent-file) · [allow list, deny list](docs/glossary/gates.md#permission-mode) · [ambient authority](docs/glossary/add-ons.md#wasi) · [answer (a person's)](docs/glossary/gates.md#answer-a-persons) · [answer (the model's)](docs/glossary/command.md#answer-and-progress) · [apply](docs/glossary/plugins.md#apply) · [as it stands](docs/glossary/project.md#as-it-stands) · [ask](docs/glossary/gates.md#ask) · [ask at any point](docs/glossary/gates.md#ask-at-any-point) · [attempt](docs/glossary/runs.md#retry) · [authority does not travel](docs/glossary/add-ons.md#authority-does-not-travel) · [automation](docs/glossary/add-ons.md#automation)

**B** [batch](docs/glossary/record.md#batch) · [blueprint](docs/glossary/add-ons.md#blueprint) · [bound](docs/glossary/runs.md#result-budget) · [branch](docs/glossary/runs.md#branch) · [budget (of the trusted base)](docs/glossary/project.md#trusted-base) · [built](#built-planned-decided-not-built)

**C** [call scope](docs/glossary/runs.md#call-scope) · [caller](docs/glossary/gates.md#caller) · [capability](#capability) · [cascade](docs/glossary/add-ons.md#cascade) · [cause](docs/glossary/record.md#cause) · [cell](docs/glossary/plugins.md#cell) · [changed from the plan](docs/glossary/project.md#changed-from-the-plan) · [chat command](docs/glossary/command.md#chat-command) · [check (the command)](docs/glossary/command.md#check-doctor) · [checkpoint](docs/glossary/runs.md#checkpoint) · [child plugin](docs/glossary/plugins.md#child-plugin) · [child session](docs/glossary/runs.md#child-session) · [code mode](docs/glossary/project.md#code-mode) · [command](#command) · [command of one's own](docs/glossary/plugins.md#command-of-ones-own) · [commit](#commit) · [commit, then deliver](docs/glossary/record.md#commit-then-deliver) · [compaction](docs/glossary/runs.md#compaction) · [completion](docs/glossary/runs.md#completion) · [component](docs/glossary/add-ons.md#component) · [confined shell](docs/glossary/plugins.md#confined-shell) · [conformance](docs/glossary/project.md#conformance) · [connected harness](docs/glossary/project.md#connected-harness) · [content block](docs/glossary/record.md#content-block) · [context (of a model)](docs/glossary/runs.md#context-of-a-model) · [context (of a plugin)](docs/glossary/plugins.md#context) · [continue (the command)](docs/glossary/command.md#continue-stop) · [contract](docs/glossary/project.md#contract) · [conversation](#conversation) · [core](#core) · [cost](docs/glossary/runs.md#usage) · [credential](docs/glossary/command.md#credential) · [cut](docs/glossary/runs.md#cut) · [cut short](docs/glossary/runs.md#interrupted)

**D** [data directory](docs/glossary/command.md#data-directory) · [decided against](docs/glossary/project.md#decided-against) · [decided, not built](#built-planned-decided-not-built) · [decided since](docs/glossary/project.md#decided-since) · [decision](docs/glossary/gates.md#decision) · [decision point](#decision-point) · [declare](docs/glossary/gates.md#declare) · [default agent](docs/glossary/command.md#default-agent) · [definition of done](docs/glossary/project.md#definition-of-done) · [delegate](docs/glossary/runs.md#sub-agent) · [demonstration](docs/glossary/project.md#demonstration) · [depth](docs/glossary/runs.md#child-session) · [direction](docs/glossary/project.md#direction) · [dispose](docs/glossary/plugins.md#dispose) · [doctor](docs/glossary/command.md#check-doctor) · [draft](docs/glossary/record.md#batch) · [drive](docs/glossary/runs.md#drive) · [driver](docs/glossary/runs.md#drive) · [drop-in replacement](docs/glossary/plugins.md#stand-in)

**E** [effect](#effect) · [effect (of a step)](docs/glossary/runs.md#effect-of-a-step) · [eight kinds](docs/glossary/plugins.md#kinds-of-contribution) · [embed](docs/glossary/project.md#embed) · [embedder](docs/glossary/project.md#embed) · [empty scope](docs/glossary/add-ons.md#empty-scope) · [ending](docs/glossary/runs.md#ending) · [entry](docs/glossary/command.md#entry) · [env, pass](docs/glossary/plugins.md#plain-variables) · [env secret](docs/glossary/command.md#env-secret) · [eval](docs/glossary/project.md#eval) · [event](#event) · [event of no session](docs/glossary/record.md#event-of-no-session) · [event stream](docs/glossary/record.md#event-stream) · [exit code](docs/glossary/command.md#exit-code) · [export](docs/glossary/add-ons.md#export) · [extension](#extension) · [extension kind](docs/glossary/plugins.md#extension-kind)

**F** [fail closed](docs/glossary/gates.md#fail-closed) · [failed](docs/glossary/plugins.md#pending-active-failed) · [failure kind](docs/glossary/runs.md#failure-kind) · [fiber](docs/glossary/plugins.md#fiber) · [folder store](docs/glossary/record.md#store) · [freeze](docs/glossary/project.md#freeze) · [from memory](docs/glossary/record.md#from-memory) · [front](docs/glossary/runs.md#front-end) · [front end](docs/glossary/runs.md#front-end) · [frozen](#frozen-stable) · [fuel](docs/glossary/add-ons.md#fuel)

**G** [gate](#gate) · [gate does not make tool calls](docs/glossary/gates.md#a-gate-does-not-make-tool-calls) · [Goose baseline](docs/glossary/project.md#goose-baseline) · [grant](#grant) · [guard](docs/glossary/gates.md#guard) · [guest](docs/glossary/add-ons.md#guest) · [guest language](docs/glossary/add-ons.md#guest)

**H** [handle](docs/glossary/command.md#handle) · [harness](#harness) · [harness event](docs/glossary/record.md#event-of-no-session) · [hear](docs/glossary/record.md#listener) · [held down](docs/glossary/project.md#as-it-stands) · [hint file](docs/glossary/add-ons.md#hint-file) · [hook](docs/glossary/gates.md#hook) · [host](#host) · [host call](docs/glossary/add-ons.md#host-call) · [host configuration](docs/glossary/plugins.md#host-configuration) · [host function](docs/glossary/add-ons.md#host-call) · [hosts (of a secret)](docs/glossary/command.md#hosts-of-a-secret) · [HTTP client](docs/glossary/plugins.md#http-client)

**I** [implementation](docs/glossary/plugins.md#implementation) · [import](docs/glossary/add-ons.md#import) · [init (the command)](docs/glossary/command.md#init) · [inject](docs/glossary/plugins.md#inject) · [instance](docs/glossary/add-ons.md#instance) · [interrupted](docs/glossary/runs.md#interrupted) · [item](docs/glossary/command.md#keychain)

**J** [journal](docs/glossary/runs.md#journal)

**K** [keep](docs/glossary/command.md#keep) · [kernel](#kernel) · [key](docs/glossary/command.md#key) · [keychain](docs/glossary/command.md#keychain) · [kind](docs/glossary/command.md#kind) · [kinds of contribution](docs/glossary/plugins.md#kinds-of-contribution)

**L** [lean](docs/glossary/project.md#local-model) · [left out](docs/glossary/project.md#decided-against) · [limits of a run](docs/glossary/runs.md#limits-of-a-run) · [limits (of the WebAssembly host)](docs/glossary/add-ons.md#limits-of-the-webassembly-host) · [linked](docs/glossary/add-ons.md#linked) · [listener](docs/glossary/record.md#listener) · [live channel](docs/glossary/runs.md#live-channel) · [loader](docs/glossary/plugins.md#child-plugin) · [local model](docs/glossary/project.md#local-model) · [log](#log) · [log (the command)](docs/glossary/command.md#log-report) · [login](docs/glossary/command.md#secrets-set-login) · [loop](#loop)

**M** [manifest](docs/glossary/add-ons.md#manifest) · [marked for growth](docs/glossary/project.md#marked-for-growth) · [marker](docs/glossary/record.md#removal) · [masked](docs/glossary/command.md#absent-masked-passed-through) · [MCP](docs/glossary/project.md#mcp) · [MCP server](docs/glossary/plugins.md#mcp-server) · [memory (of an instance)](docs/glossary/add-ons.md#memory-of-an-instance) · [memory (saved)](docs/glossary/add-ons.md#memory-saved) · [message](#message) · [metered](docs/glossary/add-ons.md#fuel) · [missed event](docs/glossary/add-ons.md#missed-event) · [model](#model) · [model bench](docs/glossary/project.md#eval) · [model description](docs/glossary/runs.md#model-description) · [model name](docs/glossary/runs.md#model-name) · [model request](docs/glossary/runs.md#model-request) · [model turn](#turn)

**N** [name (of a plugin)](docs/glossary/plugins.md#name) · [names older than the terms](docs/glossary/plugins.md#names-older-than-the-terms) · [native plugin](docs/glossary/plugins.md#native-plugin-webassembly-plugin) · [nested call](docs/glossary/add-ons.md#re-entry) · [no amplification](docs/glossary/add-ons.md#within) · [no impersonation](docs/glossary/add-ons.md#no-impersonation) · [nudge](docs/glossary/runs.md#nudge)

**O** [oi-kit](docs/glossary/project.md#oi-kit) · [open question](docs/glossary/project.md#open-question) · [operation](#operation) · [outcome](docs/glossary/project.md#outcome) · [outer sandbox](docs/glossary/add-ons.md#sandbox) · [outside](docs/glossary/runs.md#outside) · [overflowed](docs/glossary/runs.md#compaction)

**P** [package](docs/glossary/add-ons.md#package) · [page](docs/glossary/command.md#page) · [parent](docs/glossary/record.md#parent) · [part (of a message)](docs/glossary/record.md#part-of-a-message) · [part (of the standard)](docs/glossary/plugins.md#standard) · [partial](docs/glossary/runs.md#checkpoint) · [parts of a run](docs/glossary/runs.md#parts-of-a-run) · [passed through](docs/glossary/command.md#absent-masked-passed-through) · [pattern](docs/glossary/add-ons.md#pattern) · [payload](docs/glossary/record.md#payload) · [pending](docs/glossary/plugins.md#pending-active-failed) · [permission mode](docs/glossary/gates.md#permission-mode) · [person](#person) · [piece](docs/glossary/runs.md#piece) · [placeholder (in an agent file)](docs/glossary/command.md#placeholder) · [placeholder (of a waiting call)](docs/glossary/runs.md#placeholder-of-a-waiting-call) · [plain shell](docs/glossary/plugins.md#plain-shell) · [plain variables](docs/glossary/plugins.md#plain-variables) · [planned](#built-planned-decided-not-built) · [plugin](#plugin) · [plugin path](docs/glossary/command.md#plugin-path) · [plugin tree](docs/glossary/plugins.md#plugin-tree) · [plugin world](docs/glossary/add-ons.md#plugin-world) · [plugin-info](docs/glossary/add-ons.md#activate) · [point](#decision-point) · [policy](docs/glossary/gates.md#policy) · [process](docs/glossary/plugins.md#spawn) · [process start](docs/glossary/record.md#process-start) · [progress](docs/glossary/command.md#answer-and-progress) · [project level](docs/glossary/command.md#account-level-project-level) · [projection](docs/glossary/record.md#projection) · [promise](docs/glossary/project.md#promise) · [promised to nobody](docs/glossary/project.md#promise) · [promote](docs/glossary/add-ons.md#promote) · [prompt part](docs/glossary/plugins.md#prompt-part) · [proof](docs/glossary/project.md#proof) · [property that leads](docs/glossary/project.md#property-that-leads) · [protected path](docs/glossary/add-ons.md#protected-path) · [prototype](#prototype) · [provide](docs/glossary/plugins.md#provide) · [provider](#provider) · [provider and model (the two traits)](docs/glossary/runs.md#provider-and-model-the-two-traits) · [provider kind](docs/glossary/command.md#provider-kind)

**R** [reading back](docs/glossary/record.md#replay) · [read-only](docs/glossary/runs.md#read-only) · [record](docs/glossary/record.md#record) · [re-entry](docs/glossary/add-ons.md#re-entry) · [re-executing](docs/glossary/record.md#replay) · [registry](#registry) · [reload](docs/glossary/plugins.md#dispose) · [removal](docs/glossary/record.md#removal) · [replaces](docs/glossary/plugins.md#stand-in) · [replay](docs/glossary/record.md#replay) · [replay-safe](docs/glossary/runs.md#replay-safe) · [report (the command)](docs/glossary/command.md#log-report) · [request (of a workspace or a package)](docs/glossary/command.md#request-of-a-workspace-or-a-package) · [request (to a gate)](docs/glossary/gates.md#request-to-a-gate) · [request (to the plugin tree)](docs/glossary/plugins.md#request-to-the-plugin-tree) · [reserved names](docs/glossary/plugins.md#reserved-names) · [resource](docs/glossary/add-ons.md#resource) · [restart limit](docs/glossary/runs.md#restart-of-a-run) · [restart (of a run)](docs/glossary/runs.md#restart-of-a-run) · [restart (of an add-on)](docs/glossary/add-ons.md#restart-of-an-add-on) · [result budget](docs/glossary/runs.md#result-budget) · [resume](#resume) · [retry](docs/glossary/runs.md#retry) · [reveal](docs/glossary/command.md#reveal) · [rewrite](docs/glossary/gates.md#rewrite) · [role](docs/glossary/record.md#role) · [run](#run)

**S** [sandbox](docs/glossary/add-ons.md#sandbox) · [schema version](docs/glossary/record.md#schema-version) · [scope](#scope) · [script](docs/glossary/add-ons.md#script-host) · [script host](docs/glossary/add-ons.md#script-host) · [scripted provider](docs/glossary/runs.md#scripted-provider) · [secret](docs/glossary/command.md#secret) · [secrets set](docs/glossary/command.md#secrets-set-login) · [service](#service) · [session](#session) · [session id](docs/glossary/record.md#session-id) · [sessions service](docs/glossary/runs.md#sessions-service) · [settle](docs/glossary/plugins.md#settle) · [shaper](docs/glossary/runs.md#shaping) · [shaping](docs/glossary/runs.md#shaping) · [shipped](docs/glossary/project.md#shipped) · [shipped add-on](docs/glossary/add-ons.md#shipped-add-on) · [shorthand](docs/glossary/command.md#provider-kind) · [shown](docs/glossary/record.md#shown) · [signal](#signal) · [sign-in](docs/glossary/command.md#sign-in) · [six guarantees](docs/glossary/project.md#six-guarantees) · [six inspirations](docs/glossary/project.md#six-inspirations) · [skill](docs/glossary/add-ons.md#skill) · [source](docs/glossary/record.md#source) · [spawn](docs/glossary/plugins.md#spawn) · [spike](docs/glossary/project.md#spike) · [stable](#frozen-stable) · [stable contract](docs/glossary/project.md#contract) · [standard](docs/glossary/plugins.md#standard) · [standard loop](docs/glossary/runs.md#standard-loop) · [standard set](docs/glossary/plugins.md#standard) · [stand-in](docs/glossary/plugins.md#stand-in) · [stands](docs/glossary/command.md#stands) · [starter](docs/glossary/runs.md#starter) · [state (an add-on's store)](docs/glossary/add-ons.md#state) · [status (of a run)](docs/glossary/runs.md#ending) · [step](#step) · [step result](docs/glossary/runs.md#step-result) · [still to do](#built-planned-decided-not-built) · [stop](#stop) · [stop reason](docs/glossary/runs.md#stop-reason) · [stop (the command)](docs/glossary/command.md#continue-stop) · [stopped (of an add-on)](docs/glossary/add-ons.md#restart-of-an-add-on) · [store](docs/glossary/record.md#store) · [stream](docs/glossary/record.md#event-stream) · [strictest wins](docs/glossary/gates.md#strictest-wins) · [sub-agent](docs/glossary/runs.md#sub-agent) · [summary](docs/glossary/runs.md#compaction) · [suspend](docs/glossary/plugins.md#suspend)

**T** [take on](docs/glossary/runs.md#take-on) · [terminal](docs/glossary/command.md#terminal) · [test-driven pair](docs/glossary/project.md#test-driven-pair) · [the loop](#loop) · [thinking](docs/glossary/record.md#thinking) · [three properties](docs/glossary/project.md#property-that-leads) · [tier](docs/glossary/project.md#tier) · [token (of a model)](docs/glossary/runs.md#token-of-a-model) · [token (the page's)](docs/glossary/command.md#token-the-pages) · [tool](#tool) · [tool call](#tool-call) · [topic](docs/glossary/record.md#topic) · [trail](docs/glossary/runs.md#trail) · [trap](docs/glossary/add-ons.md#trap) · [trial](docs/glossary/project.md#trial) · [trusted base](docs/glossary/project.md#trusted-base) · [turn](#turn) · [two uses](docs/glossary/project.md#two-uses)

**U** [unattended run](docs/glossary/gates.md#unattended-run) · [unfinished](docs/glossary/runs.md#unfinished) · [unit of concurrency](docs/glossary/runs.md#unit-of-concurrency) · [unload](docs/glossary/plugins.md#dispose) · [usage](docs/glossary/runs.md#usage) · [user](docs/glossary/record.md#user)

**V** [vault](docs/glossary/command.md#vault) · [verdict](#verdict) · [via](docs/glossary/record.md#via) · [viewer](docs/glossary/command.md#page)

**W** [wait](#wait) · [waiting](docs/glossary/runs.md#waiting) · [WASI](docs/glossary/add-ons.md#wasi) · [watch](docs/glossary/runs.md#live-channel) · [WebAssembly plugin](docs/glossary/plugins.md#native-plugin-webassembly-plugin) · [what is missing](docs/glossary/project.md#what-is-missing) · [within](docs/glossary/add-ons.md#within) · [working answer](docs/glossary/project.md#direction) · [workspace](#workspace) · [world](docs/glossary/add-ons.md#plugin-world)
