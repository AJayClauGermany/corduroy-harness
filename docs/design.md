# Design

corduroy-harness is a small harness you can trust to build and maintain itself, with only the
capabilities you allow it, growing into the helper your own work needs. [What it is
for](#what-it-is-for) says for whom, and what follows from it.

The means is one idea: an agent harness in which nearly everything is a plugin, plugins can
be WebAssembly, and an add-on can do only what it was granted. It takes one
mechanism from each of six existing harnesses. This document records what each
of those mechanisms is (checked against the projects' sources in November 2026), what was
borrowed, where it lives here, and what was left out.

**Why a Rust core and add-ons.** The core is meant to be fixed: compiled, small,
and not something an agent or a plugin can change. It holds the security boundaries (the log,
the capability checks, the gates) and the contract plugins are written against. Plugins are
the part that adapts: they can be added, rewritten and removed, by people or by the agent
itself, without the core moving. The aim is that whatever the plugins become, the same core
is underneath and still enforcing the same rules.

corduroy has three tiers, from what changes least to what changes most: the **core**,
**extensions** (plugins compiled into the command: native, trusted, extending what the core
can do) and **add-ons** (plugins that are WebAssembly components: granted capabilities,
plugged in without a rebuild). *Plugin* is the word for both of the last two. [Three
tiers](#three-tiers-core-extensions-add-ons) says what goes where, and [What is
stable](#what-is-stable) which contracts are meant to hold from here on.

The second half records where the design is going. Sections and table rows marked *planned*
describe that target, not the code as it is.

## What it is for

**A small harness you can trust to build and maintain itself, with only the capabilities you
allow it, growing into the helper your own work needs.**

**Who it is for.** Someone who has used several harnesses and is tired of wiring each one up:
installing the pieces, connecting them, writing what is missing. The harnesses that do more
of this themselves show too little of how they work to be controlled. This one is for the
place between: the person gives a goal and the limits, and the agent builds the structure
around the task (tools, automations, connections), keeps it, and uses it again. It is
written first for its author's own use. Wide adoption is not a goal of 1.0, and a question
that only serves adoption can wait.

**Growth is the point; trust and little effort are its conditions.** What the agent builds
is code, and code it has written takes the place of model calls it used to make: what was
once reasoned through each time is afterwards just run (see [Automations](#automations)).
The same tokens then go further, and a smaller model can do more, because less is asked of
it each time. So "the agent extends itself" is a claim of 1.0, and the first thing to be
demonstrated.

**Any model, small and local ones included.** A working goal, not yet a promise: the
harness is meant to work well with whatever model it is given, and to make up for what a
small one lacks instead of leaving it to work things out itself. A larger model can do more
and recover from more; a small one should not be left behind for want of something the
harness could have done (a bound on what a tool returns, a limit on an answer, a refusal
that says what would have worked). It is the other side of growth: the more of the work is
structure the harness keeps, the less of it has to be thought through each time, and the
smaller the model that can do it. What it means in practice is that a change is weighed
against a small model on this machine as well as a large one elsewhere, and
[`scripts/model-bench`](../scripts/model-bench/README.md) is the regression suite for
that: tasks done several times against a local model, judged by outcome
([what the first pass found](local-model-findings.md)). One model has been through it so
far, so what is that model's and what is any small model's is not yet told apart.

**It is made for no one model, and for no one kind of model** (decided 2 December 2026).
Working with a small model stays a goal and does not become a promise of 1.0. A small
model served on this machine is first of all how the harness is tried with no provider
outside it; most people will bring a model of their own, hosted or served nearby, so there
is no model the harness is tuned to. Nor is it tuned to one kind: a model that writes
text, one that only turns what is asked into tool calls, and one that only decides are all
models here ([What the core is made of](#what-the-core-is-made-of)). What makes up for a
model that lacks something (results trimmed, an answer asked to go on) is an extension of the standard set which an agent file turns on, and never a
case in the loop, which stays ignorant of any model. A tool's input is the tool's own to
check: the harness does not know what tools there are, which is what lets the agent build
its own, so it does not hold an input to a schema on a tool's behalf.

**A model is optional.** The same harness drives a run whether it asks a model at every
step, occasionally or never. A workflow that needs no model must be able to run with
no provider installed. It uses the same tools, grants, gates, limits and durable record.

For example, a model might start by reviewing a pull request itself. Over time, tools
can collect the commits and diffs, group related changes and rank them by impact.
A decision model might flag changes that need closer review, or a language model might
write a summary. A run that only needs the ranked list can finish there. The loop
decides when it has enough information. [H3](open-questions.md#h3-what-of-the-harness-can-the-agent-file-set)
tracks how to express that choice in the agent file.

**Which property leads.** Three properties serve that, and the value is in having them
together:

| Property | What it is for here |
| --- | --- |
| An add-on can do only what it was granted | The reason growth can be allowed at all. The person approves *what a thing may do*, not how it works, so the agent can give itself only what the person would have given it. This one leads. |
| A plugin leaves nothing behind when unloaded | The undo. Something the agent built wrongly is unplugged, and it tries again from a clean state. |
| The run is durable | The safety net, and the account. When something goes wrong the run can be stopped, read, and recovered, in the same run or another; and what the agent did can be reviewed afterwards, by the person and by the agent ([What the record promises](#what-the-record-promises)). |

**What 1.0 is measured against.** Two uses, and every other answer is judged by them:

1. *An agent at a terminal that extends itself.* One person, one machine. The agent writes
   the add-ons, automations and connections its task needs, keeps them, and uses them again.
2. *One agent growing into several that cooperate.* Starting from the first use, the agent
   builds what it takes for more than one agent to work on a task, each with its own loop,
   its own tools and its own limits on what it can see, and they coordinate. It shows that
   the harness changes shape and not only gains tools, and it tests the capabilities: the
   agents are trusted to build what the goal needs because none can give itself more than
   it was allowed. The test-driven pair described below is the case.

Possible, and not promised by 1.0: an agent working unattended for days and woken by events,
a long-lived service holding many sessions for many people, and a device without an
operating system. Each follows from the design and is welcome as a trial of it. None
decides a question before 1.0.

**Growth comes first** (decided 24 December 2026). The first use is finished before the
second is begun: the pair builds on an agent that can already write a tool, be allowed it and
have it tomorrow. The harness in a web page is another way in to the same thing, made because
it was convenient to work with. It is kept working and does not set the order.

**A harness to use, not a kit.** The primary thing is the agent a person sits at. That
others can rebuild the command with their own parts is how it is made, not what it is for.
What it should be able to do is reach *other* harnesses (one running in the cloud, another on
this machine) as plugins: each behind the same boundary as any plugin, able to exchange
messages with the rest and reachable through this harness's one interface, without having
the run of it. That is something the flexibility allows, and the agent should be able to
grow such a connection itself. A manager of many harnesses is not the product.

**An embedder is not promised at 1.0** (decided 2 December 2026). A program other than the
command that holds a `Harness` itself is an embedder, and a build for a device would be
one: the standard set is for an ordinary computer, so swapping its parts does not reach a
microcontroller. Embedding works, and `tests/embedder.rs` keeps it working, as the check
that the core and the loop are enough to build an agent from. What is stable at 1.0 is
what an extension implements, registers in and is handed. What only a host touches (the
`Harness` it drives, the journal, how a run's outcome is told) may still move after it.
The promised way to a different agent is a command built from a `Standard` with parts
swapped ([Three tiers](#three-tiers-core-extensions-add-ons)).

**Tools come over MCP; add-ons change the harness.** MCP is the standard other harnesses
share, so a tool is as welcome from an MCP server as from an add-on, and the agent may build
either. An add-on is for what a tool cannot be: a gate, a part of the prompt, a listener,
state in the record, a service, and the shape of the loop itself. The case to hold the design
to: two agents doing test-driven development, one writing tests without being able to see
the code, the other writing code without being able to see the tests, passing work back and
forth until it is done. Each has its own loop, its own tools and its own limits on what it
can see, and either may be another harness. Expressing that needs an add-on to be able to
define a loop ([What a session runs on](#what-a-session-runs-on)) and sessions to be able to
differ ([What an extension can reach](#what-an-extension-can-reach)). Both are built, and
`tests/pair.rs` is the case.

**The pair is a proof, not the demonstration.** It shows that the surface is enough for the
second use, and it is easy to test. It does not show the thesis, which is growth: that what
the agent builds takes the place of model calls it used to make.

**The demonstration is this repository keeping its own account** (decided, not begun). The
work chosen is the standing account of where this project is: what is open, what is a
prototype, what is decided and not built, and what is built, checked against the code and
ending in what can be worked on next. It recurs with every change, and its first piece was
done by hand: a test (`crates/corduroy-cli/tests/topics.rs`) now holds the events
reference to the topics the code raises, where a person used to read both.

- *How it should go.* At the start a model reads the pages and the code each time. As it
  goes, the agent builds the checks and the index, until the account is made by code with
  no model, and choosing what comes next takes at most a small model picking among a few.
- *What is measured.* Model requests, tokens and the outcome, over repeated runs, the last
  of them made with the provider taken out.
- *What starts the work without a model.* A command that calls a loaded tool directly,
  gated and with its trail, as the person's call. A scheduler is not needed for it.
- *Its standing.* It is run before the freeze, as a trial of the surface
  ([What the freeze waits on](#what-the-freeze-waits-on)): what it finds missing may be the
  core's. Its figures are no condition of 1.0.
- *Which models* (decided 1 December 2026, and widened on 24 December). A hosted model may
  write the tools while the models served on this machine run them; a run that is local
  throughout is the one to reach, and best of all with a model of about two billion
  parameters. Helping a small model with another one beside it is fair. What decides is that
  nothing is tied to one system or model: which model does which part is configuration. The
  models served on this machine are the measure still: what is shown has to be something a person can run with no network, and the point
  is how far a model on one's own machine goes with a harness tuned for it. The smallest is
  LFM3 1.7B, which the evals already run against. Two larger ones stand for a machine
  with the memory or the graphics card for them:
  [Qwen3.8 27B](https://huggingface.co/Qwen/Qwen3.8-27B) and
  [Inkling 2 Mini](https://huggingface.co/thinkingmachines/Inkling-2-Mini).

**A skill is not a rung of its own** (decided 1 December 2026). Text the agent writes for
itself is not part of the thesis and is not shown as a stage of growth. The hypothesis is
that whatever could be a skill can be code: kept, adapted, passed on and built upon, with
prose around it as its documentation, where a skill is prose with code inside it. What
looks like a skill and is not code is something else already: a person's preferences are
memory, and a naming convention is a check. The `skills` add-on stays, as an add-on like
any other. What [Hermes](#hermes-skills-the-agent-writes-for-itself) shows with skills is
the mark to reach or pass: what its agent learns by writing text, this one should learn by
writing code.

**Who keeps it** (decided 1 December 2026). Its author, in their own time, with whatever
help agents give. Contributions from outside are not looked for before 1.0, and one that
comes is talked through in person and not sent as a change. The licence is the Boost
Software License, and that is the one meant: as near to the public domain as a licence
gets, asking only that the notice stays with the source. So anyone may take it and go
their own way, its author included, should it later be kept by more people than one.

**Who decides what** (decided 24 December 2026). The person who keeps it says what space the
work is in. What can be undone is settled inside that space by a test and not by asking,
one commit to a decision, so that whatever breaks later is traced to where it changed and
taken back there. [Settled](settled.md) says what that covers, what is still brought to the
person, and lists each one.

**What 1.0 is** (decided 2 December 2026). The property it has, more than a goal or a
promise: were its author to leave it on the day it is released, with no fix after, the
core would still be enough for someone else to build from. Every answer about the freeze
is read against that.

- *Frozen means frozen.* A frozen contract is not broken to mend a mistake of design.
  Whatever might want mending that way is made stable and not frozen, before 1.0. The one
  exception stays the one already decided: a flaw that breaks one of the six guarantees
  ([What is safe by default](#what-is-safe-by-default)).
- *Why freeze at all.* So that what is built on does not change beneath it, and so that
  its questions are answered once and not gone over again.
- *The core freezes first,* ahead of the command's 1.0 ([What is stable](#what-is-stable)).
- *Each contract has a version of its own:* the core's crate, the loop's, the add-on
  world's package and the log's schema move apart. The command's is the one a person
  sees, and "1.0" said of corduroy is the command's.
- *No time of support is promised.* The property is that it can be used with none.

**What is left out.** Nothing is refused for good. The test for anything proposed is whether
it serves the agent adapting itself, for this use; what does not is neither built in nor
promised. The command line is the front end, and enough. A page in a browser showing what
the agent has built and been granted, an editor (through a protocol editors and agents
share), or a terminal interface, may grow from it; none is a condition of 1.0, and the page
is the first of them ([How people meet it](#how-people-meet-it)).

## The shape

```
                 ┌───────────────────────── corduroy-harness (src/) ─────────────────────────┐
                 │  Harness: a loop of [operations, compact, gates, tools, waits, model]       │
                 │  Journal: effects ──► events      Provider ◄── corduroy-providers (oi-kit) │
                 └───────────────┬───────────────────────────────────────┬───────────────────┘
                                 │                                       │
        ┌──────── corduroy-core (no dependencies) ────────┐   ┌──── corduroy-wasm ────┐
        │ App / Context / Plugin   (fibers, effects)      │   │ WasmRuntime, WasmAddOn │
        │ Grants / Scope           (capabilities)         │◄──┤ linker = granted WIT    │
        │ EventStream, Log, SessionId (commits + pub/sub) │   │ interfaces only         │
        │ Message (the conversation's shape), current call│   └───────────┬─────────────┘
        │ Tools, Prompts, Kernels, Gates, Services,       │               │
        │ Models, Secrets, HttpClients (registries)       │               │
        └─────────────────────────────────────────────────┘               │ wit/corduroy.wit
                                                              ┌───────────┴─────────────┐
                                                              │ add-ons/: pi-tools,      │
                                                              │ skills, approval (wasm32)│
                                                              └──────────────────────────┘
```

The core knows nothing about WebAssembly or models. The add-on host knows nothing about
models. The loop speaks the core's `Message`; only `corduroy-providers`, which builds real
model providers, depends on oi-kit, and converts to and from its types at that boundary. `corduroy-jsonl`, not drawn, is a store for the
event stream: it implements the core's `Log` trait over a file.

## The six inspirations

[Where the ideas come from](explanation/inspirations.md) explains each of these at more
length, for a reader new to the projects.

### Cordis: spatio-temporal composability

**What it is.** [Cordis](https://github.com/cordiverse/cordis) is the TypeScript plugin
framework from the Koishi ecosystem ("a meta-framework of spatiotemporal composability").
[DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness) (`dsh`) vendors it and
builds every subsystem as a plugin providing a service (`ctx.tools`, `ctx.llm`, `ctx.agentLoop`).

- *Temporal* composability: every registration (listener, service, child plugin, tool) is an
  effect whose disposer is recorded on the owning plugin's fiber. Unloading runs
  the disposers in reverse, so a plugin's side effects are completely reverted.
- *Spatial* composability: a plugin declares `inject: ['tools']` and stays pending until that
  service exists. If the provider goes away the dependent is unloaded first, and it is applied
  again when the provider returns.

**Here.** `corduroy_core::context`. `App` is the fiber tree; `Context` is the only way a
plugin touches shared state. `ctx.effect`, `ctx.provide`, `ctx.on`, `ctx.plugin` and
`Registry::register(ctx, ..)` all record effects; `App::dispose` and `App::reload` unwind
them newest first, dependents before providers. A plugin whose `apply` fails is rolled back
the same way. `Context::injected` refuses a name the plugin did not list in `inject`, as
Cordis does. What Cordis calls a service is a *provision* here; *service* is kept for what
the `Services` registry holds. A plugin's name is its identity (the source of its events,
the key of its stored state, what a service it calls is told), so the tree gives a name to
one plugin at a time: a second plugin of the same name is not applied until the first is
disposed.

**Left out.** `ctx.isolate` (per-subtree service instances), config-driven plugin trees
(`cordis.yml`), the five event dispatch modes (only plain emit exists), and async `apply`.

### Prime Intellect: long-lived kernels

**What it is.** [Prime Agent](https://github.com/PrimeIntellect-ai/prime-agent) gives the model
essentially one tool, `python_repl`. The kernel is a subprocess speaking newline-delimited JSON;
one namespace persists across cells, with timeouts that interrupt and then kill, an output cap,
snapshot and restore, and a bridge that lets code in the kernel call back into the harness.

**Here.** `corduroy_backends::kernel`. `Kernel` is the trait (`exec(code, timeout) -> Cell`) and
`Kernels` the registry. Implementations live outside the core: `corduroy-shell` has
`ShellKernel`, a persistent shell (POSIX, or PowerShell on Windows) whose variables and working directory survive between cells. A cell that times out or
calls `exit` costs the kernel its state, and the error says so, as Prime's reset notice does.
Add-ons reach kernels through the `kernel` capability, scoped by kernel name; the
`bash` tool in `pi-tools` is a thin layer over it. An add-on is also a small kernel
in its own right: its instance memory lives as long as the add-on stays loaded.

**Left out.** A Python kernel, snapshot and restore, and the bridge from a kernel back to
the harness (programmatic tool calling from inside a cell). Sub-agents are child sessions
here (the `subagents` add-on), not kernels. Kernels are not sandboxes: a shell kernel can do
whatever the account running it can, so *which kernel an add-on may use* is the security
decision.

### Hermes: skills the agent writes for itself

**What it is.** [Hermes Agent](https://github.com/NousResearch/hermes-agent) stores skills as
`<category>/<name>/SKILL.md` with front matter. Only an index goes in the system prompt; the
model loads a body with `skill_view`. It writes skills with `skill_manage` (create, patch,
write_file, delete). After roughly ten tool-calling iterations without a skill being touched,
a background review forks the agent on the conversation with a prompt that prefers patching an
existing skill over creating a new one. A curator ages unused skills out, and agent-written
skills can be scanned and staged for approval.

**Here.** `add-ons/skills`, an add-on holding `fs-read` and `fs-write` on its skills
directory and `events` on `skills/*`, nothing else. It contributes `skills_list`,
`skill_view` and `skill_manage` (create, patch by unique string or whole rewrite, delete),
validates names and front matter, and renders the `<available_skills>` index as a prompt
part. It listens for `tool/result` and `run/end`; when enough tool calls pass without a
skill being saved it emits `skills/review-due` and adds a reminder to the prompt until one
is.

**Left out.** The background review fork (the nudge is in-band here; `skills/review-due` is the
hook a reviewer would attach to), supporting files, usage tracking and the curator, threat
scanning and write approval, and the separate memory files.

### Pi: a durable run

**What it is.** [Pi](https://github.com/earendil-works/pi) is a minimal coding agent.
`@earendil-works/pi-durable` (`packages/durable`, marked experimental) is its durable
runtime: it stores each step of a run so that the run survives a crash. It is a separate
runtime with its own loop, not an extension of Pi's agent core, which is the lesson taken
here: durability is a property of the loop and the log, so it belongs in the core. Its
mechanisms:

- Every change is one atomic commit, and nothing is shown before its commit is stored.
- A tool call's intent is committed before the tool runs. After a crash the call runs again
  only if the tool declared `replay: "safe"`; otherwise the model receives an `interrupted`
  error result and decides what to do.
- Tasks can sleep or wait for a signal, and the wait survives a restart.
- A restart limit (default 5) turns a crash loop into an error.
- Storage is pluggable (memory, JSONL, SQLite) and single-writer.

**Here.** Every run is durable; there is no second runtime to choose. A step of the loop is
one commit (the `Journal`, `EventStream::commit`), stored before anyone sees it; each tool
call leaves `tool/start` and `tool/result`, and `continue_run` runs a call in doubt again only
if its tool is `replay_safe`; a run waiting for a person or a signal waits in the log; each
restart is a `run/restart` counted against `Harness::with_restart_limit`; and stores implement
the core's `Log` trait (`corduroy-jsonl`, locked to one writer). See [Durability](#durability)
for each. A sleep that survives a restart is not built.

**The tools.** Pi's four default tools, `read` (`path`, `offset`, `limit`), `write`, `edit`
(a list of `oldText`/`newText` pairs, each unique, all matched against the original) and
`bash`, with output capped at 2000 lines or 50 KB, gave `add-ons/pi-tools` its schemas and
limits, and `search` its `grep` and `find`. The tools have grown past Pi's (`tree`, a write
refused when the file changed since it was read, the nearest line offered for a missed
`oldText`; `fetch` and `lean-shell` beside them), and a small toolset is where most
harnesses begin, so this is lineage, not the idea taken. `pi-tools` is one add-on among
others rather than a built-in: the harness has no tools of its own.

**Tool results.** A tool returns content blocks, text or images, as MCP tools do, so an
MCP server's image reaches the model and a plugin's tool can return one. Text is the
common case and stays a one-liner in every guest language: a string is one text block.

**Left out.** A sleep that survives a restart (it waits on a `scheduler` extension), an
`edit` that applies a near match, saving truncated `bash` output to a file, per-tool prompt
snippets, and the session tree. Pi's gate-style hooks have an equivalent in
[gates](#events-gates-and-hooks), which add-ons can be, and in
a [layer](#one-way-to-take-part-in-a-step) for native code.

### OpenHands: the event stream as the record

**What it is.** OpenHands V0 was a threaded pub/sub `EventStream` of actions and observations
with `source` and `cause`. The V1 [SDK](https://github.com/OpenHands/software-agent-sdk) made
the events immutable and typed, the agent stateless, and the conversation a *view* over an
append-only log, with condensation as an event rather than a rewrite.

**Here.** `corduroy_core::event` is an append-only log with synchronous, ordered delivery, and
every event has a source, the time its commit was stored, an optional cause and, if it
belongs to one, a session.
`src/session.rs` makes the conversation a projection of it: the `Journal` turns the effects
of one step of the loop into one commit of `message`, `tool/call` (caused by its message),
`tool/result` (caused by its call) and `usage` events, and `Harness::resume` rebuilds every
session from a stream loaded from the log. Plugin lifecycle, capability denials and plugin-defined
topics share the same stream, so plugins and the model see one history. The stream writes
each commit to a `Log` before showing it to anyone; `corduroy-jsonl` is the store on disk.
See [Durability](#durability).

**Elsewhere.** Condensation is the `compaction` event, written by the `compact` add-on.
The security analyser and the confirmation policy are gates: the `inspect` and `approval`
plugins.

**A direction.** The V1 SDK separates where an agent works from the agent: `LocalWorkspace`,
and `DockerWorkspace` and `RemoteAPIWorkspace` behind `openhands-agent-server`, which serves
the conversation and its events over REST and WebSocket. Here a kernel is already the only
way code runs and the log a trait whose store can be anywhere; a session whose kernels and
log are on another machine, followed by a front end on this one, is not built (see
[What a session runs on](#what-a-session-runs-on)).

### Goose: a loop of steps over the persisted conversation

**What it is.** oi-kit ("Open Intelligence Kit") is the set of crates Goose is built from,
published as `oi-kit-*` from the [Goose repository](https://github.com/aaif-goose/goose).
`oi-kit-agent` unrolls the agent loop into a state machine: an ordered list of `Operation`s,
each of which looks at the persisted conversation and either declines or returns effects for
the harness to persist; inference is the last step. `oi-kit-provider-types` has its
`Provider`, `Message` and `Conversation`, and `oi-kit-providers` the HTTP clients for
Anthropic, OpenAI, Ollama and the providers Goose knows.

**Here.** The idea, not the crate. The harness runs a loop of its own of the same shape, and
the loop itself is a part that can be swapped (see [The loop](#the-loop)). The standard one
(`StandardLoop`, `src/loops.rs`) comes at each step to the gates, the tools, waiting for a
signal, the run's end, the turn limit and the model in order, and the first that does
something is the step; its effects become one commit. At each of these points it asks the
[layers](#one-way-to-take-part-in-a-step), which is what a host or an extension adds to a
step, and `Harness::step` runs one step for a caller who wants to watch. The model is looked up, never held (`src/provider.rs`): the loop asks whichever
model is registered under its provider name in the core's `Models` registry, looked up on
every request, so a `provider` plugin supplies it and swapping the plugin swaps the model.
There is one registry of models (decided 7 December 2026): the model the loop asks is one
an extension can ask too, as `<provider>/<model>`.

*Changed from the plan:* the harness used oi-kit's state machine, messages and provider
trait directly. That made oi-kit's `Message` the payload of every `message` event, so the
log, the plugins that read it and every extension depended on an alpha crate's
serialisation, and its `Operation` the extension point for loop steps. oi-kit-agent is 14,000
lines (an MCP client, skills, compaction, sub-agents, a malware check) of which the harness
used about a thousand, much of it overridden. The loop is now some 300 lines here; the
conversation is the core's `Message`; and oi-kit is confined to `corduroy-providers`, whose
`build` returns a harness `Provider` that converts at the boundary. That keeps what is worth
keeping, real and maintained HTTP clients for many providers (oi-kit-providers is 17,000
lines, its formats another 15,000), without letting their types past it. The harness library
lost about 60 crates of dependencies with it. `oi-kit-providers` is the one crate of any of the six that
corduroy depends on: lineage, not an idea taken.

**Not taken from oi-kit.** Its MCP, compaction and sub-agent operations. Here those are
plugins over the core's own primitives (`corduroy-mcp` through a kernel, the `compaction`
event, child sessions), so that they are recorded, gated and unloaded like everything
else.

**The baseline, a yardstick rather than an idea taken.** Goose is also the measure for the
add-ons shipped with the harness: what a person gets from Goose out of the box should be
reachable here with shipped add-ons alone. See
[Shipped add-ons](#shipped-add-ons-the-goose-baseline). Any full-featured harness would
serve; Goose is the one used because its features map one to one onto add-ons, several of
which keep its names (`approval`'s modes, `.goosehints`). That is a test that the plugin
system can express enough, and not a goal: a list someone else writes is not what 1.0 is
judged by. What it is judged by is what a person gets here and not there, which the
[demonstration](#what-it-is-for) is to show.

## Capabilities

**What can this add-on do?** A capability defines the operations available through an
interface. A grant gives an add-on that capability within a scope. **May this action
proceed now?** At a declared decision point, [gates](#events-gates-and-hooks) answer
that question. A gate can stop a tool call even when the tool has every grant it needs.
Allowing the call leaves those grants unchanged. See the
[file read example](explanation/security-model.md#capabilities-grants-and-gates).

**An add-on needs authority to affect other plugins or sessions** (decided, partly
prototyped). It can organize its own work within its grants without asking for additional
permission. Contributing text to a shared prompt, claiming a shared service name, hearing
another session's events or guarding a decision point each needs explicit authorization.
A grant can cover repeated uses. Giving an add-on a name for its own tool gives it no
authority to take over another plugin's name. How to declare these contributions is
open in [D14](open-questions.md#d14-how-are-shared-prompt-parts-and-service-names-authorized).

The add-on world in `wit/corduroy.wit` imports sixteen host interfaces that are
capabilities, two more that are not, and nothing else. There is no WASI in the linker, so an
add-on has no clock, environment, filesystem or network of its own beyond what these give
it. The two that are not capabilities reach nothing outside the add-on and the call it
serves, and so are linked with no grant. `names` (decided on 6 December, B26) is what the
add-on's own tools go by: an add-on that names its tools to the model asks it, since the
agent file, not the add-on, gives a tool its bare name. `returned` (decided on 12
December) is where an add-on says what the work of the tool call it serves came to
([What the record promises](#what-the-record-promises)), as the shipped `bash` says its
exit status.

| Capability | Grants | Scoped by |
| --- | --- | --- |
| `fs-read` | read files, list directories | absolute path |
| `fs-write` | create, replace and delete files | absolute path |
| `kernel` | run code in a kernel | kernel name |
| `events` | publish to the event stream | topic |
| `log` | diagnostic lines, recorded as `plugin/log` under the add-on's name (16 KiB each) | level: `debug`, `info`, `warn`, `error` |
| `clock` | wall-clock time; a monotonic clock that starts with the instance | clock: `wall`, `monotonic` |
| `random` | bytes from the add-on host's secure generator (64 KiB per call) | source: `secure` |
| `tools` | list and call tools other plugins registered, through the gates | tool name |
| `state` | a durable key-value store of the add-on's own | key |
| `service` | call a service another plugin provides | `<service>:<method>`; a service's name alone is every method |
| `add-ons` | load and unload add-ons as its children, granting no more than it holds | the loaded add-on's name |
| `llm` | one completion from a model a provider serves, recorded as `llm/request` and `llm/response` with what it cost | model, as `<provider>/<model>` |
| `secret` | an opaque handle to a named credential, never its value | secret name |
| `http` | an HTTP request through the client registered for its scheme, with credentials written in by the add-on host | host name |
| `log-read` | events of any session, by topic, in pages | `<session>:<topic>`, the session with `%` and `:` percent-encoded (empty for harness events) |
| `session` | which session the add-on is being called for (a tool call, a prompt part, a gate request, an event of the session), the tool call's id, and whether the run was asked to stop | session id |

Two limits hold whatever a grant says. **Protected paths** (the host binary, the compiled-code
cache and whatever the host adds with `WasmRuntime::protect`, such as the event log and grant
files) are out of reach of `fs-read` and `fs-write`. A kernel runs code the core cannot see
into, so protecting paths from a kernel is the kernel's job (a sandboxed kernel). And
**cascades end**: an add-on is not called for an event more than `Limits::cascade` causes
deep (16 by default); events an add-on raises while handling one name it as their cause, so
add-ons setting each other off are measured and stopped, with `add-on/cascade` recorded.

Every capability is scoped, even where there is one obvious resource, so that `Scope::none()`
keeps meaning "linked but lets nothing through", which is how a script-host automation is
denied a capability its interpreter imports.

**What a pattern means (built).** `*` once matched any run of characters, `/` and `.`
included, and there was nothing else. The syntax now is a `.gitignore`'s two stars, and no
more of it:

- *`*` matches within one segment, and `**` across segments.* `/work/*` is what lies
  directly in `/work`, and `/work/**` everything below it.
- *What divides segments depends on the resource:* `/` in a path, a topic, a model's name
  and a session's id, and `.` in a host name. So `*.example.org` is one label, as a
  wildcard certificate reads, and `**.example.org` any number of them.
- *In a host name a wildcard stands for whole labels.* `*example.org`, which would reach
  `evilexample.org`, is refused when the grant is read.
- *A `*` by itself still means everything.* It is the one exception, kept because that is
  what every grant written so far means by it.
- *Nothing else is taken:* no `?`, no `[a-z]`, and no `!`, which a scope's `deny` already
  says.
- *`**` stands for no segment as well as for many* (decided 1 December 2026). `/work/**`
  reaches `/work` itself and everything below it, and `**.example.org` reaches
  `example.org` and every name under it, so the two read alike. What lies below a folder
  and not the folder is said with a `deny`.
- *`**` is a whole segment.* Beside other characters (`a**b`) it is refused when the grant
  is read, and the refusal says to write `*`.
- *The syntax is final* (decided 1 December 2026). Neither `?` nor `[a-z]` is to come:
  each is a convenience over listing the entries one by one, and nothing they say cannot be
  said with the two stars, an allow and a `deny`. So `?` and `[` in a pattern are ordinary
  characters, a path that holds one (`app/[slug]/page.tsx`) needs no escape, and a grant
  written today means the same for good. Anything richer arrives as a new form of entry in
  the agent file, never as new characters in a string, and never as regular expressions.
- *`:` is refused in a service's name and in a method's,* so that `service:method` divides
  one way (built).
- *A resource in two parts is matched part by part* (as built). `log-read` is scoped by
  `<session>:<topic>` and `services` by `<service>:<method>`: each side of the `:` is a
  pattern of its own, so `*:message` still means that topic in every session, a child
  session's (`main/2`) included.
- *A `deny` reads its `*` as before, across segments* (as built). Narrowing an allow fails
  safe, and narrowing a deny would not: `deny = ["{workspace}/.git/*"]`, which every agent file
  `init` wrote holds, would have come to let `.git/hooks/pre-commit` be written. So a deny
  keeps out all it did, and what the two stars say besides.
- *What it changes.* Every `/work/*` already allowed narrows to what lies directly in
  `/work`. That fails safe, granting less and never more. `corduroy check` points at each
  pattern over paths, host names and models that reaches one level, and every start at a tree
  written the old way, as a folder and `/*` beside it.

- **Declared by imports.** An add-on's requirements are its component's imports;
  `WasmAddOn::requires` reports them, and there is no separate manifest to fall out of step.
  For Rust the toolchain derives the imports from the host functions the code actually calls.
  JavaScript and Python components import every interface of the world they were built
  against, used or not, so there the author declares by choosing a world (see
  [Guest languages](guest-languages.md)).
- **Granted by the host.** `WasmAddOn::grant(capability, scope)`. A scope is allow and deny
  globs; deny wins. `Scope::none()` links the interface but lets nothing through.
- **Enforced twice.** At load time only granted interfaces are linked, so an add-on missing
  a grant is never instantiated. At call time every host function resolves its resource
  (paths are made absolute and symbolic links followed first) and checks it against the
  scope; a refusal is returned to the add-on as `denied` and logged as `capability/denied`.
  Calls that list (`tools.list`, `state.keys`, `log-read`) leave out what the scope does not
  reach instead of refusing, and `add-ons.loaded` and `credential.name` only report what the
  add-on already holds.
- **Metered.** Each call into an add-on has a fuel budget and instance memory is capped.

A new capability is a new WIT interface, a `Host` implementation, and an entry in
`CAPABILITIES` (`corduroy_add_on`, so that every add-on host knows of it). Whether something
new is a capability of its own or a function of one that exists is decided by what the grant already covers
([How the add-on world grows](#how-the-add-on-world-grows)). Sandboxes layer on top of this: a kernel that runs in a container is still
just a kernel name in a scope.

## The core boundary

The core gives the shape of a harness and leaves it to extensions to fill it in. It is a
common language, so that two plugins written apart can work together without either writing
the glue, and the few guarantees each may count on whatever else is plugged in. It is not
where abilities come from (decided 22 December 2026). One test says what belongs in it:

> **A part belongs in the core only if removing it would let some plugin break a guarantee
> below for every other plugin.** A part that is only a shape some plugins share belongs in
> the crate of whoever uses it.

| # | Guarantee | Held by |
| --- | --- | --- |
| 1 | **Reversible.** What a plugin contributes is undone when it is unloaded, and a name has one owner. | the plugin tree, `Registry` |
| 2 | **Recorded before seen.** What happens is committed to the log, a batch at a time, before any listener, plugin or model sees it. The record is the state. | `EventStream`, `Log` |
| 3 | **Attributed.** Every event names its source, and an event of a run its session. | `Source`, `SessionId`, `call::Current` |
| 4 | **Decided before done.** At a declared point the gates are asked first, the strictest verdict wins and is recorded, and what cannot be answered is denied. | `Gates` |
| 5 | **Granted reach.** Code the host did not compile in reaches only what it was granted, and a grant passed on only narrows. | `Scope`, `Grants` |
| 6 | **A long wait lives in the log.** Everything a plugin contributes is called and returns; what outlasts the call is a named wait that a signal ends. | `call::wait_for`, signals |
| 7 | **Stoppable and bounded.** A run can be stopped, and its limits hold, whichever loop takes its steps. | `call::stopping`, the driver |
| 8 | **Ordered per session.** One run and one step at a time; commits totally ordered; each call's trail whole and in order; a step's results in the order the model asked. The calls of one step may overlap. | the journal, `PluginTools` |

The first six are the core's and the last two the loop's. The shared nouns (`Message`,
`ToolSpec`, `ModelRequest`) are in the core because the guarantees are written in their
terms. Everything else is a plugin or a crate plugins share, and a plugin may itself offer
primitives to other plugins (see [Plugins extending plugins](#plugins-extending-plugins)).

*What left the core by this test* (built 22 December 2026): the contract every add-on host
keeps, to `corduroy-add-on`, with the two decision points only add-on hosts ask at; and
kernels, secrets and HTTP clients, to `corduroy-backends`, whose registries a plugin
(`Backends`) provides and the harness does not. A harness that wants none has none.
[What the core constrains](core-constraints.md) is the review it came from, with what is
still proposed.

The standard distribution ships a working agent with replaceable defaults.
The test for a standard behaviour is whether someone else could supply it through the
same interfaces while keeping every guarantee above. Where they could, it belongs in a
plugin, as compaction does since 22 December 2026. [G35](open-questions.md#g35-which-of-the-loops-parts-leave-it-for-a-plugin)
tracks the parts of the loop still to sort out.

| Primitive | Status | Target |
| --- | --- | --- |
| Plugin tree (`App`, `Context`, effects, `inject`) | built | A name belongs to one plugin at a time, and never to another event source (`harness`, `agent`, `user`, `environment`, and `host`, which older logs have for `harness`). Built for add-ons: a call that traps kills the instance, and the next call makes a new one and activates it again, keeping the add-on's registrations; after `Limits::restarts` restarts (default 3) the next trap stops the add-on until it is reloaded (`add-on/trapped`, `add-on/restarted`, `add-on/stopped`). Still to do: the same limit in the plugin tree itself, so a stopped add-on shows as suspended in `App` rather than only refusing calls. |
| Event log | built | A fallible `Log` trait. A step's events are one atomic commit, stored before any listener or the model sees them, and stamped with the time it was stored: one reading of the clock per commit, never earlier than the commit before. The core has the trait and the in-memory stream; stores are separate crates. |
| Sessions | built | Many sessions, each with an id and an optional parent. Every event of a run names its session; events about the plugin tree name none. Whatever is done for a session (a tool call, rendering a prompt part, asking a gate, delivering an event of the session) is done as the current call of its thread (`corduroy_core::call`, whose type is `Current`: *scope* is a capability's word alone), so the events a plugin raises then carry the session, and a plugin can ask which session it serves (the `session` capability) and keep something per session: `todo` keeps a list for each, so a sub-agent's plan does not overwrite its parent's. A session may be started by another for a task (a child), and nests at most `MAX_DEPTH` deep. It may be started with a loop, instructions, grants and turns of its own (`Setup`), which whatever it starts cannot exceed. *Planned:* a model, and the other limits ([What an extension can reach](#what-an-extension-can-reach)). |
| Tool lifecycle | built | `tool/call`, `tool/start` and `tool/result` are each committed as they happen, per call; `ToolSpec::replay_safe` says whether a call that was running at a crash may be repeated, and `read_only` whether it changes anything. A run can be stopped (`Harness::stop`): a running tool learns it from the current call (`call::stopping`, the `session` capability's `stopping`), the calls not yet begun are answered as not run, and the run ends as stopped. A run that ends any other way with calls unanswered (an operation stopped it, a loop ended it, it was given up) answers them the same way before its `run/end`. A result is a list of content blocks, text or images (`ToolOutput`, `content` in the WIT), which reach the model as they are; `tool/result` records the result's text as `output` and, when it is anything but one block of text, the blocks as `content`, so a finished result is handed over from the log after a crash. Still to do: progress and cancellation, which need no change to this contract (see [Open questions](#open-questions)). |
| Gates | built | A fourth registry. A gate is asked at a named decision point before something happens and answers allow, deny or ask; the strictest answer wins and is recorded. Reachable from WebAssembly through the `gate` export. Decision points are declared: the core declares `tool/call`, the add-on hosts share `add-on/load` and `tool/name`, an extension declares the points it asks at, and asking at an undeclared point is denied. Still to do: letting a person answer an ask at `add-on/load`. See [Events, gates and hooks](#events-gates-and-hooks). |
| Waits and signals | built | A run whose tool call a gate asked about waits for `Harness::answer`. In general, a tool call may wait for a named signal: whatever serves it says so through `corduroy_core::call::wait_for`, the call gets a placeholder and a `tool/wait`, the loop stops the run before the model is asked again, and a `signal` event (`Harness::signal`) brings the result. A child session's end is such a signal, which the harness raises itself. All of it is in the log, so a wait survives a restart. A plugin raises a signal of its own through `Outside` or the `sessions` service, saying what it brought (`ok`, `failed`; the harness alone says `lost`), and the host's driver takes the run on; a timer is then an extension ([What an extension can reach](#what-an-extension-can-reach)). |
| Services | built | A fifth registry, `Services`: calls between plugins in JSON text, with the caller's name, across the WebAssembly boundary in both directions. See [Plugins extending plugins](#plugins-extending-plugins). |
| Capabilities | sixteen | The mechanism is settled; the set grows (below). |
| Kernels | built | In `corduroy-backends`: the trait and registry, and `Kernel::spawn` for long-lived processes with pipes (MCP servers). `ShellKernel` is an implementation, not a primitive, and lives in `corduroy-shell`. |
| Conversation projection | built | Messages, and the `compaction` event: the messages before `keep_from` stay in the log and the conversation but are hidden from the model, which sees the summary in their place. The harness cuts where a step begins, inside the current turn too ([Keeping within what the model holds](#keeping-within-what-the-model-holds)); when, and the summary, come from the plugin providing the `compaction` service, asked by a layer of the standard set (`compaction-layer`). |
| Model access | built | One registry, the core's `Models`. The loop asks the entry registered under a name, on every request, so a plugin supplies the model and unloading it takes the model away; `Harness::new` registers its argument there for convenience. Plugins ask the same registry: one completion, synchronously, of a model named `<provider>/<model>`. An entry a `provider` plugin made is asynchronous, and the loop asks it as the provider it is, streaming (`Model::native`); any other it asks on a thread of its own. The loop and plugins fill in one request and read one reply, the core's (`ModelRequest`, `ModelReply`, with `Usage` and `StopReason`), and a model describes itself (`ModelInfo`). *Planned:* the general typed part, a cost on the usage, and listing models through `llm` ([What the core is made of](#what-the-core-is-made-of)). |
| Secrets and outbound requests | built | The `Secrets` and `HttpClients` registries, in `corduroy-backends`. The add-on host checks and records; extensions hold the values and send the requests, so an HTTP client is registered by a plugin, as a kernel is. |
| Versioning | WIT package version, log schema version | Built: a schema version in each log's header (5, from which a `session/start` may say what its session is held to; 4 writes the source `harness` and the topic `run/end` where older logs have `host` and `turn/end`; 3 holds a payload as JSON; 2 added the time; 1 to 4 are still read, with the names they have), and the rule for the world in [What is stable](#what-is-stable). and the check of the world's version when an add-on is loaded ([How the add-on world grows](#how-the-add-on-world-grows)). Still to do: a version on each plugin's stored state. |

**Child sessions, a service rather than a capability (built).** The plan was a `session`
capability to start a child session and await it. It became a service the harness
provides, `sessions` (`start` with a task), reached through the existing `service`
capability scoped to `sessions`, so the world did not grow an interface. A parent run waits
for its child in the log, as it waits for a person, rather than blocking a plugin's call
for as long as the child runs: `start` makes the call wait for the child's end, the harness
runs the child to its end and signals the parent, and `continue_run` picks the chain up
after a crash wherever it stopped. A gate asking in a child surfaces on the parent's
outcome, with the child's session on the ask.

## What the core is made of

Four things about the core's own shapes are decided here: what a model call is, what a model
says about itself, that whatever a plugin contributes is called and waited for, and that the
kinds of contribution are closed. The model call is built where it says so below: the one
request and reply, models named by their provider, and a model's description. The rest is
*planned*, and [Order of work](#order-of-work) lists what changes.

**A plugin asks a model as a function; anything that acts is a session.** Code uses a model
in one of two ways. As a function: content goes in and an answer comes back (summarise this,
is this change risky, which of these files matters), and the model cannot act. As an agent:
the model is offered tools, picks one, something runs it, the model sees the result, and so
on until the work is done. The second needs what the harness exists to give (the gates, a
trail for each tool call, a wait for a person, a stop, a resume), so it always happens in a
session the harness runs and never privately inside a plugin: `llm` offers a model no tools.

A session does not have to be started by the person. The agent or an add-on starts one
(`delegate` does, through the `sessions` service) within the limits the person set, and the
harness runs it and keeps its record. That fits what the agent builds for itself. A tool it
wrote is code that takes the place of model calls; where the tool needs a little judgement
it asks a model a question; where the work needs an agent, that is a session. The
[test-driven pair](#what-it-is-for) is then an add-on that starts two sessions and passes
work between them, not an add-on running two loops of its own. The cost is that an add-on
cannot make a new shape of loop out of bare model calls, so two things carry that weight.
What may differ between sessions is decided
([What an extension can reach](#what-an-extension-can-reach)), and so is how an add-on says
what a session's steps are: through a service the harness asks at each step
([What a session runs on](#what-a-session-runs-on)).

**One description of a model call, in the core.** Whatever asks a model fills in the same
request and reads the same reply:

| | Holds |
| --- | --- |
| The request | The model, the system prompt, the conversation as `Message`s, and the tools offered. Only the loop offers tools. It can grow. |
| The reply | A `Message`, what the request cost, why the model stopped, and which model answered where it was not the one asked (`answered_by`: a provider that turned to another model says so, and the `usage` event names that one). It can grow. |

Built: `corduroy_core::model` has `ModelRequest`, `ModelReply`, `Usage` and `StopReason`.
They took the place of the core's `Turn`, `Completion` and bare `String`, and of the
harness's `ModelRequest`, `ModelReply` and `Usage`, which moved into the core. What is added
later (a limit on tokens, a new kind of part) is added once and reaches the loop and plugins
alike. Two ways of asking stay, over the one description: the loop's `Provider`, which is
asynchronous and lives in the loop's crate, and the core's `Model`, which is called and
waited for and is what `llm` reaches. Going from one to the other loses nothing, where it
used to keep only the text.

- *A plugin's call is recorded with its cost* (built). `llm/response` has the usage and the
  reason the model stopped, so a review of the log shows what the agent's own tools spent,
  and whether code it wrote did make the tokens go further. The loop's `usage` event has the
  reason too: `finished`, `limit` (cut off at the most it may write), `tool_calls` or
  `refused`, when the provider says. The reason is the record's, and what to do about it is
  policy, as a gate's answer is: a session says how the model's last answer stopped
  (`Session::stopped`), so a step of the loop can act on it, such as asking the model to go
  on after a cut-off answer; and the terminal tells the person when an answer was cut off or
  declined, and what they can do. The loop itself does nothing different for either: a
  reply that asks for tools goes on, and any other ends the run as before. Which reasons
  there are in the end is still open (G10).
- *A plugin's request carries what a message can*, images included. The core's request
  does; an add-on's is still text until the next point is settled.
- *How the request crosses the WebAssembly boundary* (a typed record, or the JSON a
  `message` event holds) is still open (E8). Until it is, the `llm` interface is as it was
  (text in, text out) and the add-on host fills in the core's request from it.

**The grant is the one list of models** (built). `llm` is scoped by model, and that is the
only thing that says which models an add-on may ask. The `serve` key of a provider entry, a
second list that had to be kept in step with the grants, is gone: an entry of `Models` is a
provider, registered once under its name and asked for any of its models. A plugin names a model as
`<provider>/<model>`: the provider's name in the agent file, then the provider's own name
for the model, divided at the first `/`. Grants are written the same way, with the allow and
deny patterns every scope has, so "only these" and "all but this one" are both a grant. Two
providers that offer a model of the same name no longer collide.

**A model is anything that takes content and returns content.** A chat model is one kind.
An embedding model returns a vector; a decision model returns a yes or a no (is this text
an injected instruction), and it is the tool or the loop that asked which decides what to
do with it. The core does not list the kinds. The request is still messages, and the reply
is a message whose parts are whatever that model returns. For that, `Part` gains one general
kind, a typed value (what kind of data, and the data), so the core need not learn each new
kind of model; `Part` is already marked for growth. A vector database or a search index is
not a kind of thing in the core: it is a service an extension or an add-on provides, over an
embedding model if it wants one.

**A model describes itself** (built). The core has a small description that can grow
(`ModelInfo`), in which every field may be unknown: what the model takes and returns,
whether it can be offered tools, how much context it holds, how much it may write. What it
takes and returns are lists of kinds of content by name (`text`, `image`, `audio`, `video`,
`pdf`), not a field for each, so a new kind of input, or a model that returns a vector,
needs no new field; the core names the common kinds and lists none as all there are. `Model` and `Provider` each have a method with a default that knows
nothing (`describe`). A provider fills in what it knows (`corduroy-providers` from oi-kit's
catalogue), the agent file states or corrects it for a model
(`[providers.<name>.models.<model>]`), and the loop and plugins read it in one place.
"Unknown" is an answer every reader has to cope with, since a model served on this machine
often reports nothing. `compact` starts from a share of the model's own context, three
quarters, which the harness passes on with each question to the `compaction` service, and
its fixed number is an override; one number for every session cannot be right once sessions
differ in their model.

- *The agent can see its models, if it is given the means* (planned). Through `llm`, a
  plugin lists the models its grant reaches, with their descriptions, as `tools.list` leaves
  out what a scope does not reach. The agent sees them only when an add-on that offers this
  is loaded. It waits on the form of E8, and on a provider saying which models it has.
- *A session keeps its choice of model, including none.* Choosing again is for the next
  session or a child. What else `session/start` carries is in
  [What an extension can reach](#what-an-extension-can-reach).
- *Rules about the choice are policy.* That a child may not run on its parent's model, or on
  one of the same family, is a gate's to say, at the decision point for starting a session
  (`session/start`, decided there and not yet built).
- *Cost is reported for each call, not described.* It comes with the usage, as far as the
  provider says, and goes into the log: the tokens read, the tokens written, those spent on
  reasoning (built, for the loop's calls and a plugin's), and what the call cost if the
  provider states it, or else by the price the agent file gives the model (planned; the
  unit is in [What a session runs on](#what-a-session-runs-on)). A figure that is absent
  means neither said; zero means the call was free, as a model on this machine may be. A
  change of price needs nothing: each call records what it cost when it was made.

**Call and wait is the core's contract, for good.** Everything a plugin contributes (a
tool, a service, a gate, a model, an HTTP client, a kernel) is called, and its caller waits
until it returns. Add-ons work this way whatever is decided: a WebAssembly guest is called
and returns, in every guest language. So the question only ever concerned extensions, which
are native and have threads.

- *A call that would take long does not hold its caller.* It says its result will come with
  a signal (`call::wait_for`) and returns; the run waits in the log, and the signal takes it
  on. A wait in the log survives a restart, which a wait in memory does not, and it is also
  the answer on a machine with one thread.
- *A signal resumes; an event is watched.* A signal takes a waiting run on and carries any
  outcome: a result, a failure, or just the next message from the other side. Progress (now
  on the third task) is an event: anything may listen, and nothing has to wait for it. An
  agent that wants to react part-way waits for the next message and not for the last one:
  it gets it, decides, and waits again. That is how two agents pass work back and forth.
- *An extension that holds a connection keeps a thread of its own*, as `corduroy-mcp` does.
  Asynchrony lives in the loop (`Provider`, `Loop`, `Layer`), which is stable and not
  frozen, and keeps growing there. No asynchronous form of a core trait is marked for
  growth, and a frozen contract gains no trait, so this is for good.
- *Something outside may speak first.* A pull request is opened, or a connected harness says
  something nobody here was waiting for. It arrives through an extension as an event, and
  starts a session or resumes one. Automations built on that may ship after 1.0; the way
  for an extension to raise a signal and to start a session has to exist before the freeze,
  and is decided: the `sessions` service records, and the host's driver takes the run on
  ([What an extension can reach](#what-an-extension-can-reach)).

This is the working answer, and one of the proofs [the freeze waits
on](#what-the-freeze-waits-on), another harness connected as a plugin, is what confirms it
or shows it wrong. If it is wrong the core changes, before 1.0.

**What it costs is accepted, and one door is left** (decided 2 December 2026; the door is
not built). A review put the cost together: a call under way holds a thread for as long as
it runs; nothing ends a call that does not look for a stop; what a call is served for
rides on its thread; and on a device with one thread a tool that waits for a network holds
the loop, a stop included. Call and wait is confirmed with all four.

- *Work that should not hold a thread is an extension's to arrange,* not the core's: a
  call starts the work, says its result will come with a signal, and returns, so that
  several are under way while each was made in its turn (reading many files, say).
- *One place is marked before the freeze* (built). `Tool::call_served`, with a default
  that calls `Tool::call`, is handed what a call is served for (`call::Served`: the
  session, the call, the stop, the bound on its result) and does not read it from its
  thread. `Tools::call` runs every tool through it; no shipped tool needs it at 1.0. It is there so that a form of call which can
  be let go where it waits stays possible after the freeze, and it costs the frozen core
  one method that is otherwise not needed.
- *The current call is closed* (decided 7 December 2026; built). What rides on a thread
  for every call is the session, the tool call, the waits, the stop and the bound on the
  result, which the add-on world already reads (`result-budget`). Anything more is lent
  (`call::Serve::lend`, `call::lent`), one general slot whose contents the core gives no
  meaning, so that a prototype carried with a call (a progress report, X33) changes no
  frame of the frozen core and leaves no field behind when it is decided against.
- *A stop is exact where the harness holds what runs, and best effort elsewhere:* see
  [What an extension can reach](#what-an-extension-can-reach).

**The kinds are closed at five in the core, with three backends beside it** (seven were
decided 7 December 2026, from the axis review in [Simplifying the core](core-axes.md); two
of them left the core on 22 December). Every kind is the same `Registry<dyn Trait>` with a
different trait; what sets the groups apart is who consumes them.

- *The harness kinds*: tools, prompt parts, gates and services. The loop consumes them, and
  an add-on can contribute each (they are exactly the world's exports besides `activate`).
  They are in the core because every harness has them and plugins must agree on them. They
  close at four.
- *Models*, the fifth: the loop asks one, and the `llm` capability lends them. Only
  extensions contribute them.
- *The capability backends*: kernels, secrets and HTTP clients, in `corduroy-backends`.
  Each is a choke point (the only way a process starts, a credential that is used and never
  seen, a request that follows no redirect) for the plugins that use it, and a harness with
  no such plugin never meets it. The add-on hosts' capabilities consume them
  (`corduroy_add_on::LENT`), and so do some extensions (`corduroy-mcp`, the providers). A
  capability added after 1.0 gets its backend the same way, from a registry an extension
  provides.

An extension also contributes to the loop's own registries (steps, loops), which
are stable and may gain more. After the freeze the core gains no kind: a new kind is a
registry some extension provides, which an add-on reaches as a service. The test for
another was whether it could not be made from these together with sessions and events,
and none of the candidates passed it:

| Candidate | Where it goes |
| --- | --- |
| Embeddings, classifiers and other models that are not chat | Models, as above. |
| Search, a vector database | A service. |
| Stored bytes (images and large results, which the log holds as text) | Not something plugins contribute. Where a store keeps a large payload is the store's business. At 1.0 the bytes stay in the event that carries them; a kind of part that names bytes kept elsewhere can be added later ([What the record promises](#what-the-record-promises)). |
| Asking the person a question | Not a gate, which decides whether something may happen, and not a registry: a tool that asks and waits for the reply. It is in 1.0, and needs one agreed form before front ends are written: an event a front end must show, and a signal that carries the reply (D10). |
| Schedules and timers | An extension that raises signals ([What an extension can reach](#what-an-extension-can-reach)). |

## Three tiers: core, extensions, add-ons

A **plugin** is anything plugged into the core through `corduroy_core::Plugin` and
unplugged again: everything it registers is an effect, reverted when it is unloaded. There
are two kinds of plugin, extensions and add-ons, told apart by how they get in and what they
are trusted with, not by what they contribute. Underneath both is the core.

| Tier | What it is | Gets in by | Trust |
| --- | --- | --- | --- |
| **Core** | `corduroy-core` (the plugin tree, capabilities, the event stream, the registries); the two crates over it that hold what some plugins share, `corduroy-backends` and `corduroy-add-on` (the contract every add-on host keeps); the WIT world (`wit/corduroy.wit`), the WebAssembly binding of the capabilities; and the loop (`corduroy-harness`: `Harness`, `Journal`, the built-in steps, `PluginTools`, the `Layers` and `Loops` registries, the `sessions` service; the loop that takes the steps is itself registered, `StandardLoop` by default) | is always there, and cannot be unloaded | the trusted base, with the add-on hosts a command loads; changes rarely, as the contract the other two are written against |
| **Extension** | a plugin compiled into the command, in Rust. An **add-on host** is one: it loads add-ons and keeps the core's contract (`corduroy-wasm`, on wasmtime, the reference one the standard set ships) | rebuilding the command with it; the agent file then turns it on (an add-on host, by an `[[add-ons]]` entry's `runtime`) | the host's authority; an add-on host is trusted base too, since it enforces the sandbox |
| **Add-on** | a plugin an add-on host loads: a WebAssembly component built against the add-on world, with the reference one | a file (a `.wasm` file for the reference one), plugged in at start or while the agent runs; nothing is rebuilt but the add-on | none beyond its grants |

**An add-on host is an extension; what every add-on host keeps is the core's** (decided 6
December 2026, and built in large part since: the contract is `corduroy-add-on`,
the `Standard` holds add-on hosts by kind, an entry names one by `runtime`, and
`corduroy-conformance` checks one; F7 in [Open questions](open-questions.md) lists what does
not match yet). The split, as the table above has it:

- *The core tier holds the contract every add-on host keeps*, and no add-on host. The
  contract is the capabilities and what each one reaches and is scoped by; that a grant
  passed on is within its loader's; the protected paths; that a wait on the outside world
  is bounded; that a secret crosses as a handle and is sent only where it says; that an
  add-on's state is `state/*` events; that an add-on is never called back into while it
  runs and the events it misses are said; that a trap ends an instance and not the add-on;
  that a gate of a point does not hold the capability decided there; that a tool is
  `<add-on>__<tool>` until `[tools]` gives it a bare name; and that every load is asked at
  `add-on/load`. Most are now written in `corduroy_add_on`; F7 lists those still
  written in `corduroy-wasm` alone.
- *The contract is written in one place*, `corduroy-add-on`, as data (the capabilities and their
  resources) and as plain functions an add-on host calls (narrowing a grant, the
  protected-path check, naming). It is a crate of its own, `no_std` and over the core and
  the backends alone (changed 22 December 2026; it was a module of the core): a harness with
  no add-on host never meets it, and the list of capabilities is what is likeliest to grow,
  which a frozen core should not carry.
- *The capabilities are the contract, and the add-on world is how WebAssembly says them.*
  `wit/corduroy.wit` is the WebAssembly binding of the capabilities; another add-on host
  binds the same functions in its own language. Each capability is described once, outside
  WIT, and the world is held to that description.
- *An add-on host is an extension.* It loads code the person did not compile in, holds it to
  the contract, and sandboxes it however it can. The standard set ships one: `corduroy-wasm`,
  on wasmtime, the reference add-on host, chosen for being the easiest to sandbox and for
  taking any language that compiles to a component. Another engine for the same world, or an
  add-on host that is not WebAssembly at all (QuickJS or V8 for JavaScript alone, RustPython
  for Python alone, with that language's package manager bundled if its author wants), is a
  part of the `Standard` a command of one's own swaps or adds, as a kernel is. How well one
  sandboxes is its own business and its author's claim; that it keeps the contract is
  checked the same way for each.
- *A command may hold several add-on hosts, and an entry picks one.* An `[[add-ons]]` entry
  gains an optional `runtime` key naming the add-on host it is loaded by, a kind of the
  `Standard`; left out, it is `"wasm"`, the WebAssembly one, so every agent file keeps
  working. What loads an add-on is always said or the default: it is never guessed from
  the file's extension. There
  is no value for "none": a command with no add-on host loads no add-ons, and an
  `[[add-ons]]` entry is then an error, as it is today with `Standard::without_add_ons`. The
  key is `runtime` and not `host` because `host` in a key holds host names.
- *A load may cross add-on hosts.* An add-on of one may load an add-on of another through
  `add-ons`: what is checked is the grant, never the code, and the load is asked at
  `add-on/load` as any other.
- *What is every add-on host's, and what is WebAssembly's.* Every add-on host raises the
  five add-on events (`add-on/trapped`, `add-on/restarted`, `add-on/stopped`,
  `add-on/missed`, `add-on/cascade`), a trap meaning whatever ends one of its instances.
  Fuel, memory caps, instances and the compiled-code cache are WebAssembly's ways of
  keeping the contract and stay `corduroy-wasm`'s; which other `Limits` every add-on host
  shares, and what an agent file sets per add-on host, is left to the first add-on host
  that is not WebAssembly to show, and `Limits` stays as it is until then.
- *An add-on host shows it keeps the contract by the conformance kit.* Checks in
  `corduroy-conformance` drive an add-on host through a fixed add-on of its own form and
  catch a call that reaches past its grant. They are written before a second add-on host
  is, so that it is written against them.
- *The trusted base is no longer the core tier alone.* An add-on host enforces the sandbox,
  so the trusted base of a command is the core tier and the add-on hosts it loads.

What this changes in words, once built: an *add-on* is a plugin an add-on host loads, with
no authority beyond its grants, and a WebAssembly component is the reference form of one;
*the add-on host* is any of them, and `corduroy-wasm` is *the WebAssembly add-on host*. Until
it is built, every other paragraph of this document that says *WebAssembly* of add-ons, or
*the add-on host* of one, describes `corduroy-wasm`.

The names say what each is usually for. An extension *extends what the core can do*: a new
kind of ability, such as a kernel, an HTTP client, a model, a decision point or a step of
the loop. An add-on *adds onto what is already there*, using only the abilities the core
and the extensions offer. That is the usual case, not the definition: `corduroy-mcp`
contributes nothing but tools and is still an extension, because it starts processes. The
definition is how a plugin gets in: **an extension needs the command rebuilt; an add-on is
dropped in.** Trust follows from it: whatever can be added without a rebuild is sandboxed,
and whatever holds the host's authority was compiled in by whoever built the binary.

- **Turning on an extension the command already has is configuration.** The shipped
  command has the providers and the kinds `shell-kernel`, `powershell-kernel`, `mcp`,
  `env-secret`, `keyring-secret`, `chatgpt-secret` and `http-client`; the agent file picks which are loaded (`[providers.*]`,
  `[kernels.*]`, `[mcp.*]`, `[secrets.*]`, `[extensions.<name>]`). Every entry but a
  provider is built from a kind of the command's `Standard`, so a command of one's own can
  swap any of them (secrets from a vault of its own, a sandboxed kernel) without touching
  the rest;
  provider kinds are to join them ([How people meet it](#how-people-meet-it)). A new *kind* of
  extension is Rust in a command of one's own (see [In the `corduroy`
  command](#in-the-corduroy-command) below). Native code is never loaded at run time.
- **An add-on is built on its own** (`cargo add-ons`, `corduroy-js build`, `corduroy-py
  build`) and plugged in either at start, under `[[add-ons]]` in the agent file with its
  grants, or while the agent runs, through the `add-ons` capability (`add-on-manager` gives
  the model tools for it). A load while running is asked of the gates at `add-on/load`, is
  granted at most what its loader holds, and starts before the model's next step.

**A name says which it means.** *Plugin* is for what holds of an extension and an add-on
alike, in prose and in an identifier: the `Plugin` trait, the plugin tree,
`plugin/activated` and its like, the source `plugin:<name>`. What reaches add-ons only says
*add-on*: the `[[add-ons]]` key of the agent file, the WIT package and world
(`corduroy:add-on`, `world add-on`), the `add-ons` capability, the `add-on/load` decision
point, the `add-on/trapped`, `add-on/restarted` and `add-on/stopped` events, `WasmAddOn`,
the `add-ons/` workspace and `add-on-manager`. It is spelled `add-on` in prose, keys and
topics and `add_on` or `AddOn` in code. These names said *plugin* until the word came to
cover extensions as well; they were changed before 1.0, while nothing was frozen, and no old
spelling is read. This document says neither "WebAssembly plugin" nor "native plugin".

**Neither.** Some of what a running agent is made of is not a plugin at all:

- *Host configuration*: what the host hands the core while putting it together, rather than
  plugging in. The log's store (`corduroy-jsonl`'s `JsonlLog`, given to the `EventStream`),
  layers it puts in `Harness::layers` itself, protected paths (`WasmRuntime::protect`).
  None of it is an effect, and none of it is unloaded.
- *Implementations*: libraries that implement a core trait, such as `ShellKernel`,
  `UreqClient` and the providers `corduroy-providers` builds. The extension is the plugin
  that registers one (`shell_kernel`, `http_client`, `provider`).
- *The host*: `corduroy-cli`, which puts the core, its extensions and its add-ons together
  from an agent file.
- *What a plugin manages*: skills, scripts, memories, hint files. Data, not plugins.
- *What an extension reaches*: an MCP server's process, a model's API. Outside the harness.

An extension is not a second mechanism. It is a plugin (its registrations are effects, it
is unloaded like any other, it follows the provisions it injects) that happens to be native,
and so may do the things only native code can:

| An extension contributes | Through | Example |
| --- | --- | --- |
| An implementation of a core trait | the core's registries | `corduroy-shell` (a kernel), `corduroy-http` (the client behind `http`), `provider` (a model), a secret source |
| A service add-ons call | `Services`, reached with the `service` capability | an MCP extension accepting server definitions (the core's `sessions` service has the same shape) |
| A provision: a typed value or registry for other extensions | `ctx.provide`, `inject` | `Fronts` |
| A decision point of its own | `Gates::declare`, then `Gates::decide` | asking the gates before a request leaves the machine |
| A layer: a part in the steps of a run | the harness's `Layers` registry | a policy that answers a call before it runs; a shorter request; a compaction strategy |
| Tools, prompt parts, gates, event listeners | as any plugin does | `corduroy-mcp` |

That table is also the answer to *how extensions make add-ons easier to write*: an add-on
never gains authority from an extension, it gains something to ask. An add-on that needs
what no capability gives (a database, a browser, a queue) calls a service an extension
provides, and its grant names that service; an add-on that wants to veto something the core
knows nothing about gates a point an extension declared. Neither needs a change to
the core or to the WIT world.

What an extension cannot do is widen the add-on boundary. The capabilities are the imports
of the WIT world, and a new one is a change to the core (see
[Capabilities](#capabilities)), because the boundary is what the sandbox is made of: if
extensions could link host functions of their own, "what can an add-on do" would no longer
have one answer in one file. A service is the pressure valve: text in, text out, scoped by
name, with the caller's name attached.

**The standard extensions, and why each is one.** Each needs something no capability gives
an add-on, which is what earns it a place outside the sandbox. Anything that could be built
from the capabilities alone belongs in an add-on instead.

| Extension | Kind | Needs, natively | Could it be an add-on? |
| --- | --- | --- | --- |
| `corduroy-shell` | `shell-kernel`, `powershell-kernel` | processes, pipes, process groups | No: the `kernel` capability is how add-ons reach it. |
| `corduroy-http` | `http-client` | sockets and TLS | No: it is what the `http` capability sends through. |
| `corduroy-providers` | `[providers.*]` | async HTTP clients, credentials, streaming | Not yet: the loop asks a `Provider` for every step, and the world has no export to serve one and gains none in 1.x ([How the add-on world grows](#how-the-add-on-world-grows)). The route, if it is ever wanted, is a service an add-on provides over `http` and `secret`, which an extension registers as a provider. |
| `corduroy-mcp` | `mcp` | starting a server through `Kernel::spawn` and holding its pipes; a streaming HTTP client | Over stdio, no: no capability spawns. Over streamable HTTP, possibly, through `http` (one request at a time, no streams); not done. |
| `corduroy-std` | `env-secret` | the process environment | No: an add-on has no environment, and must never see the value. |

The loop's own built-ins are core tier, not extensions: asking the gates (every tool
call passes them, and no layer can be put in their place) and the `sessions` service (child
runs are the harness's to run). Compaction was one until 22 December 2026: it is the
extension `compaction-layer` of the standard set, which every agent of the command gets, and
which lets an add-on provide the `compaction` service, since an add-on is never a layer.

**Where something goes.** The core if every effect passes through it, if plugins contribute
to it, or if plugins must agree on it ([The core boundary](#the-core-boundary)). An
extension if it needs the host's authority or a native library (a process, a socket, a
database, the loop itself) and the core can stay ignorant of it. An add-on otherwise, and
always if a third party or the agent wrote it.

### In the `corduroy` command

The kernels, providers, MCP servers and secrets of an agent file are extensions with
sections of their own; each section but `[providers.*]` builds a kind of the command's
`Standard` (`<kind>-kernel`, `mcp`, `env-secret`), as `[extensions.*]` does. Any other goes under `[extensions.<name>]`, where `kind` names one of
the kinds the command was built with and the remaining keys are its configuration. Kinds
are compiled in, so a new kind means a command of one's own: the shipped one with more
kinds (`corduroy_cli::command::main_with` and `extension::Extensions`), rebuilt. The agent
file still decides which are loaded. Add-ons are listed under `[[add-ons]]`, each with its
grants.

Add-ons and MCP servers that are turned on together are written under the heading of what
holds them, a [tool belt](glossary/tools.md#tool-belt), each entry as it is written anywhere
else in the file, and not in the ordinary sections with a key that names the belt (decided
26 December 2026). What a belt holds is then read, moved and taken out in one place. Belts
themselves are a [prototype](prototypes.md#x46-tools-turned-on-together-as-a-belt); the rest
of their form is open ([H20](open-questions.md#h20-how-are-tools-turned-on-together)).

## Without the standard library

The core is to an agent what Rust's `core` and `alloc` are to a program: what every build
has, down to a microcontroller with an allocator and no operating system. What needs an
operating system sits over it, as Rust's `std` does; like `std` it is what most people get by
default, and like `std` a device can do without it and bring its own.

**A direction, not a promise of 1.0.** Nothing 1.0 is [measured against](#what-it-is-for)
needs a device, and no agent has to run on one before the freeze. Building without the
standard library is kept because of what it does to the core: a core that assumes no
operating system stays small, has few constraints of its own, and leaves the most room for
things to grow around it, and one frozen with such an assumption could not lose it later.
So the core and the loop keep building this way, CI keeps checking it, and whatever needs an
operating system goes behind `std` or into an extension. It is where the design steers, not
a veto: when a requirement cannot be met by an extension over the core as it is, the core
changes, and it changes before 1.0. Whether a small, synchronous core forces a design that
an extension cannot work around has a working answer, that it does not
([What the core is made of](#what-the-core-is-made-of)); the extensions
[the freeze waits on](#what-the-freeze-waits-on) are how that is confirmed.

**The core** (`corduroy-core`) is `no_std` and needs only `alloc`. Its `std` feature, on by
default and still free of dependencies, adds the standard library's locks, a current call
for each thread, the system clock, and kernels. Without `std`:

- Its lock comes from the `critical-section` feature, whose implementation the device's HAL
  (or the extension made for the device) supplies, so the core needs no `unsafe` and does not
  choose for the device. A critical section may mask interrupts. The core holds it only for
  its own bookkeeping and while the stream's `Log` stores a commit, never while calling a
  plugin or a listener, so a log for a device stores a commit quickly or hands it on.
- The current call (`corduroy_core::call`) is one for the program rather than one per
  thread: right for a single-threaded executor.
- There is no system clock. The host gives the stream one (`EventStream::with_clock`); until
  it does, commits are stamped with the epoch, and never go back in time.
- There are no kernels: `Kernel::spawn` and `Process` are processes and pipes.
- The target needs atomic compare-and-swap, which `Arc` does: Cortex-M3 and up, RISC-V with
  the A extension, Xtensa; not Cortex-M0+ (RP2040) or the ESP32-C3. CI builds and lints the
  core for `thumbv7em-none-eabihf`.

**The loop** (`corduroy-harness`) is `no_std` too, with the same `std` and `critical-section`
features, so a microcontroller runs `Harness`: sessions, the journal, operations, gates, tool
calls, child sessions and the model, over the core. It is plain `async` and chooses no
executor. A stop wakes a run waiting for the model through the waker it left, not through a
runtime's notification, and `tests/executor.rs` drives a run, a tool call and a stop with a
hand-written `block_on`. The `tokio` feature (on by default) only moves each tool call to
tokio's blocking pool when the loop runs on a tokio runtime, so a long tool does not hold up
the runtime's other tasks; anywhere else a tool runs where the loop runs, as it must on a
device with one thread. Offering a provider's models to plugins bridges a synchronous call
to an asynchronous provider with a thread and a runtime, so the `provider` plugin does it
only with `tokio`. CI lints the loop for `thumbv7em-none-eabihf` as it does the core.

**The standard extensions** (`corduroy-std`) are what the shipped command carries over the
core and the loop, for an ordinary computer running macOS, Windows or Linux: tokio, the JSON
Lines log, the shell kernel, the HTTP client, the providers, MCP and the add-on host.
`corduroy_std::Standard` is that set as one value whose parts can each be swapped: the
extension kinds an agent file can ask for (a kernel entry is one: `[kernels.<name>]` with
`kind = "shell"` builds the kind `shell-kernel`), the extensions every agent gets (the HTTP
client), how the event log is kept, and whether add-ons are loaded at all. The `corduroy`
command is put together from a `Standard` (`main_standard`), so a command for another kind
of machine changes the parts that do not fit and keeps the rest; one for a device leaves
`corduroy-std` out and brings its own over the same core and loop: a log on flash, an HTTP
client over its network stack. It has no kernel, since kernels need an operating system
([What a session runs on](#what-a-session-runs-on)). The harness
itself carries none of these, the add-on host included (since 25 December 2026; the feature
`wasm`, which re-exported it, is gone): an add-on host is an extension like the rest. A
build that wants the shell kernel, the file log or add-ons depends on `corduroy-shell`,
`corduroy-jsonl` or `corduroy-wasm` (or on `corduroy-std`), not on a feature of the loop.

**On Windows** the kernel is PowerShell, which every Windows has: `[kernels.<name>]` with
`kind = "powershell"` (`ShellKernel::powershell`), and the default agent's kernel there, with
the system prompt saying so. A cell travels to it as one line of base64, so PowerShell reading
commands from its input never runs half a cell, and is dot-sourced, so what it defines stays;
every stream it writes is its output, and its status is 1 for a terminating error or the exit
code of a native program. Stopping a cell ends the shell's whole tree of processes
(`taskkill /T`), as a process group does elsewhere. CI runs the kernel's tests against
PowerShell 7 on Linux and Windows PowerShell on Windows, where it also builds the command.

*Planned.* The whole test suite on Windows and macOS: CI there builds the command and tests the
core and the PowerShell kernel; the rest of the suite still assumes a POSIX shell.

## The loop

The loop is a part that can be swapped, as the model is. What one step of a run does is a
`Loop` (`src/loops.rs`), registered by name in the `Loops` registry (the provision `loops`)
and looked up on every step, so a plugin can contribute one and unloading the plugin takes
it away. `Harness::with_loop` names the loop a harness takes its steps with; the harness
registers `StandardLoop`, the order described under
[Goose](#goose-a-loop-of-steps-over-the-persisted-conversation), as `default`.

The line between the harness and a loop is what must hold for every run, whichever loop takes
it. The harness applies the changes plugins asked for before each step, ends a run asked to
stop, keeps a run that waits for a person or a signal waiting in the log, runs the child
sessions a run waits for, ends as failed a run that takes a thousand steps in a row without
asking the model (a host says another figure, or none, for a loop whose long work needs no
model), and records how the run ended; `continue_run`, `answer` and
`signal` work the same for any loop. A loop decides what each step does, from the parts
`Run` offers: the session, `ask_gates`, `call_tools` (with each
call's trail in the log), the standard `request` and `ask_model`. Everything those parts do is
recorded, so a run any loop took reads back, resumes and stops the same way. A loop can wrap
the standard one (to watch or adjust its steps) or order the parts differently: ask the model
once without tools, plan before acting, review before answering.

A [layer](#one-way-to-take-part-in-a-step) is how something is added to a step; a `Loop` is
how the order itself is replaced.

**Let the agent automate what it learns to repeat.** Once the agent knows how a project
is formatted and tested, it should be able to arrange for those steps to run after edits
without spending a model turn remembering each one. A gate can require a passing result
for the current changes before a commit tool runs. A failure the steps cannot handle goes
back to the model for diagnosis. The same loop can then do more of the work with a
smaller model.

### One way to take part in a step

**A layer is the one way in** (decided and built 22 December 2026). A step of the standard
loop goes from one point to the next, and at each it asks every `Layer` in the `Layers`
registry (the provision `layers`), in name order, about what it is about to do (`Due`). A
layer leaves the point, changes the request, says what to record, or does the step itself
(`Taken`). The first to do more than leave or change has made the step. What nobody takes,
the standard step does.

| Point | The step is about to | What ships there |
| --- | --- | --- |
| `Gate` | put the calls the model asked for to the gates | `nudges` (a call repeated for nothing) |
| `Calls` | make them, the gates having let them through | `x-together` |
| `Wait` | wait for a person or a signal | |
| `End` | end the run | `nudges` (an empty answer), `x-go-on` |
| `Shape` | settle what the model is sent | `compaction-layer`, `x-prompt-order`, `x-add-on-shaping` |
| `Ask` | send it | |
| `Keep` | keep the model's answer | |

It took the place of three: an `Operation`, which said what to record at the start of a step;
a `Shape`, which changed a request; and a loop that took one part of the standard step. Each
saw something the others did not, and compaction, the order of the prompt parts and an answer
looked at before it is kept fitted none of them. Those moved onto the layer first, as the
test of it, and came out shorter, with nothing private to the loop; the rest followed and the
three were deleted.

- *What is due cannot be altered,* but for the request at `Shape`: the calls the gates are
  asked about are the model's, and so are the calls that are made and the answer that is
  kept.
- *The gates are no layer.* The step asks them itself between `Gate` and `Calls`, so nothing
  registered can come in their place. A layer is trusted all the same: it is handed `Run`,
  which can make a call, and nothing but its own care keeps it from making one at a point
  where no gate has been asked. `Calls` is that point.
- *A layer keeps nothing the log does not hold.* The next step, or the same run picked up
  after a crash, asks it again from the log.
- *Every request is shaped, whichever loop asks.* A loop of one's own that asks with
  `Run::ask_model` has the layers asked at `Shape`, `Ask` and `Keep`. The other points are
  the standard step's, or those of a loop that wraps it.
- *What is due says when a layer acts,* so nothing needed a priority. Name order settles the
  rest. Two layers may both change a request and the second undo the first: the record names
  both, and nothing says that they disagree.
- *Shaping alone is a function,* by `shape_fn`. Each layer that changes the request copies
  it, which nothing has measured.

**What a layer lets others take part in, it says as any plugin does.** It has no hooks of a
kind of its own, and never knows who answers: a decision point it declares, where another
plugin may refuse; a service it calls by name (`Run::call_service`), where another does part
of the work; an event it raises, where others only need to know. Compaction does the second:
the layer decides where to cut, and whichever plugin provides `compaction` decides when and
writes the summary. An add-on takes part in a step this way, and through gates, tools and
events; it is never a layer itself.

### Keeping within what the model holds

A model holds so many tokens at once, and a run that is sent more fails. Three things keep
a conversation inside that, each with one owner. All three start from what the model's
description says it holds (`ModelInfo::context_tokens`, which a provider reports or the
agent file states); where nothing says, only a tool's own budget applies. Sizes are in
tokens counted as three bytes of text, since only the model's own tokenizer knows the real
count: the same 50 KB was 13 700 tokens of prose and 33 000 of a server's log.

**A tool owns the size and the cut of its results.** A tool says, in its `ToolSpec`, the
most one result should take (`ResultBudget`) and which part of a longer one is kept
(`Keep`): the start for a file or a list, the end for a command's output, where the error
is, or both ends with the middle left out. It is a property of the tool, so another tool
under the same name (a shell that condenses its output first, say) brings its own. An
add-on says it through the named values of its `tool-spec` (`result-tokens`,
`result-keep`), the open tail that record was given for what a tool says of itself later
([How the add-on world grows](#how-the-add-on-world-grows)).

**The harness tells each call its bound, and holds it to it.** A call may take its tool's
budget, and at most an eighth of the model's context. Whoever serves the call can ask what
that comes to (`call::budget`; `result-budget` of the `session` capability, which answers
questions about the call being served) and choose what to leave out. A result still longer
is cut by the harness, by the tool's own `Keep`, and says in its text how much was shown.
That happens in `Run::call_tools`, so it holds for every tool, native, from an add-on or
from an MCP server, and for whichever loop runs the calls.

**The results of one step are held together to a quarter of the context.** Eight reads
asked for in one message are one step. The room is shared so that small results are kept
whole and the long ones give way equally.

What is cut is what the model is shown: the `message` that carries the results. Each
`tool/result` holds what its tool returned, whole, so nothing is lost to a person or a
review, and the conversation is still rebuilt from `message` events alone. A result handed
over from the log after a crash is cut the same way. Images are not counted, and the
payload of a signal (a child session's answer) is not bounded.

**Compaction may cut inside a turn.** The cut falls where a step begins, so a tool call is
never parted from its result. While a turn is under way and the calls of its last step are
answered, the model keeps that step, and everything before it gives way to the summary,
the start of the turn included; the person's request is then added to the summary in their
own words, since the model no longer sees their message. One long run from one prompt is
summarised as it goes. A `compaction` event may therefore name any message a step begins
with as `keep_from`; one that named the start of a turn, as every earlier log's does,
reads as before. The service is told what the next request is expected to take (the last
request's count and answer, and an estimate of what was added since), and that a session
`overflowed`: its last run ended because the request was more than the model holds. Such a
session is due whatever the counts say, which is what lets it be used again.

**Shaping a request leaves the record alone (built).** What the
model is sent is the session's projection, which only a `compaction` event changes. Other
ways of keeping a context small or cheap (dropping old tool results, trimming images,
marking where a provider may cache, adding a reminder) change what is *sent* and not what
happened, so they are not written into the conversation, and they should not each need a
loop of their own. Each is a [layer](#one-way-to-take-part-in-a-step) at `Shape`, handed the
request the loop is about to make and giving back the one to send, for every request,
whichever loop asks. It is a part of the loop and not a ninth kind of thing a plugin
contributes; the session in the log is the same whether any ran.
What is left open is in G19 of [Open questions](open-questions.md).

**The record stays exact when a request is shaped** (decided 2 December 2026;
built, but for keeping what was sent whole, and its hash is of the messages alone). Whoever reads a run has to be able to say what happened and
what the model was sent, and to tell the two apart.

- *What happened is the conversation,* which no shaping step changes.
- *A request that was shaped says so, always:* the steps that changed it, in the order
  they ran, and a hash of what was sent. So a reader knows that the model did not see the
  conversation as it stands, and which step to ask why.
- *What was sent is kept whole only where that is asked for.* It is a second copy of most
  of a conversation at every request, so it is off unless the agent is set to keep it; with
  it kept, what was sent and what it was made from are both there, named by the hash.
- *A step may change the messages, the system prompt and the tools, and never the model.*
  Which model is asked is changed in the open, by whoever sets it, and not on the way out.
- *An add-on may come to be such a step,* answering a service the harness defines
  ([How the add-on world grows](#how-the-add-on-world-grows)), so that an agent can build
  how it keeps its own context. It is an addition and is not in 1.0.
- *An answer that was asked for and not kept is in the record.* A loop that asks the model,
  looks, and asks again has paid for both answers. The one it did not keep is recorded as
  not *applied*, outside the conversation; the one it keeps is applied and is the
  `message`.

## What an extension can reach

Five things are decided here: what a session is started with and held to, what something
outside a run may do, who takes a run on, what may run at once, and what a step an extension
wrote may read and write. All of it is *planned*. The code is as [The loop](#the-loop) above
and [Durability](#durability) describe it: every session runs alike, and only the host can
raise a signal. [Order of work](#order-of-work) lists what changes.

**An extension's calls leave the record an add-on's leave** (decided 7 December 2026, from
the axis review in [Simplifying the core](core-axes.md); built). An extension is trusted
and may call a registry directly, and nothing then asks the gates or records the call. The
loop provides `Reach` (the provision `reach`), from which an extension takes a handle under
its own name (`Reach::for_plugin`) and calls through the same checks the add-on host puts
an add-on's calls through: a tool call is asked of the gates at `tool/call` with `caller`
`plugin:<name>`, an ask is a denial, and it leaves `tool/call`, `gate/decision` and
`tool/result`; a model call leaves `llm/request` and `llm/response`; a service call leaves
`service/call`, which the add-on host now writes too. The two paths write the same topics
and payloads, so a review of the log sees one kind of call whichever tier made it. Calling a
registry directly stays possible, for the host and for what is not a plugin's call, and is
unrecorded: that is said, not promised away. Not yet through `Reach`: an HTTP request and
a kernel cell, which an extension that sends or runs on its own behalf still does directly.

**A session holds grants of its own, and whatever it starts holds no more.** Today a grant
belongs to an add-on and never to a session: every session is offered every tool, and `read`
reads the whole workspace for whichever session calls it. A session is to be started with
grants in the shape an add-on's have (`fs-read`, `fs-write`, `kernel`, `http`, `llm`,
`tools`, `log-read` and the rest), and they are the whole of what may be done on its behalf:
which files, which host names, which models, which tools. It is the
[property that leads](#what-it-is-for), applied to a session.

- *Both must allow.* A host call made for a session passes the add-on's grant and the
  session's: a resource has to be in both, as `Scope::within` already says of an add-on a
  add-on loads. An add-on that serves two sessions does for each only what that session may.
- *Narrowing only.* Whatever a session starts holds a part of what it holds itself, and
  never more. The rule is the same whatever is started: a child session, or work handed to
  another harness through a plugin, which acts here only through that plugin and so within
  the session it acts for.
- *What is not narrowed is held as the starter holds it.* A child started with nothing said
  is as capable as its starter, as `delegate`'s is today. The session a person starts holds
  what the agent file allows, with nothing narrowed.
- *A gate is not held.* It guards the session and does not work for it, and a guard kept
  from what it judges would let through what it could not see. So the gates are asked with
  nothing narrowed, at every point.
- *What is loaded for a session is held to it.* An add-on loaded by a call of a narrowed
  session outlives the call and serves every session, so its own grants are narrowed to
  that session's as well as to its loader's.
- *Files are named by their whole path.* A session has no directory of its own to read a
  relative pattern against, and one that never matches would keep nothing out where it
  denies. So a relative `fs-read` or `fs-write` pattern is refused when a session is started.
- *The tools offered are the session's `tools` grant.* The model is offered, and may call,
  only the tools that scope reaches. The registry stays one flat set, and a tool is in a
  session by its name.
- *A tool takes another's name only where the agent file says so.* A name belongs to one
  plugin, and the second to register it is refused. A bare name is given by the agent
  file's `[tools]` table (below, under the rule for names), and moving a line from one
  add-on's tool to another's is how one takes the other's place: the one that held it
  stays, under its full name. Nothing compares the two; what a tool returns could not be
  compared in any case, since no tool declares it ([Open questions](open-questions.md),
  B26). Built, and tried with `lean-shell` in `pi-tools`' place
  (`tests/replacement.rs`).
- *The record is among what a session sees.* `log-read` is narrowed like the rest, so one
  agent of a pair does not read the other's session.
- *A tool from an extension or an MCP server is offered or not.* It is code the grants do
  not reach into, so a session's file grants do not hold it, and offering one to a narrowed
  session is the decision about what that session reaches through it. A server's tools can
  be offered in part, by name: those that read and not those that write.
- *A session that needs more asks.* What it was refused is recorded, as a refusal to an
  add-on is, and it asks the ordinary way: a gate's ask, a question to the person, a message
  to whoever started it. Only the person's answer lifts a ceiling.
- *The grants ride in the current call.* The core's current call says which session a thread
  serves. It is to say what that session is granted as well, so the add-on host and a kernel
  read the grants where they already read the session. That is in the core, and is marked
  before the freeze. Work handed to another thread has to take the current call with it, or
  it is done under no session's limits at all: `call::carry` takes it and `Carried::enter`
  serves it there.
- *It is the fourth guarantee, one step further.* The
  [six](#what-is-safe-by-default) gain no seventh: the fourth is read as covering a session
  started as well as an add-on loaded, and its test covers both.

**A kernel serves sessions.** What a session may read has to hold for `cat` as it does for
`read`, so a kernel keeps the sessions it serves apart and holds each to its grants.

- *Nothing new among the core's kinds.* A kernel is called on the chain of a tool call, so
  it reads the session, and with the above its grants, from the current call.
- *State for each session.* A shell kernel keeps a shell for each session that uses it,
  started on first use. A child does not inherit its starter's variables or directory, a
  sub-agent no longer moves its parent's working directory, and one session's cell does not
  wait behind another's.
- *Confined to both.* A session's shell reaches what the kernel was
  [given](#what-is-safe-by-default) and the session is granted, a resource being in both.
  The operating system fixes a process's confinement when the process starts, which is why
  there is a shell for each session and not one shell whose limits change with its caller.
- *Why not a kernel for each role.* A kernel is a line the person writes in an agent file.
  If a narrower shell needed a kernel of its own, the agent could never build a narrower
  role itself, and [the second use](#what-it-is-for) is the agent doing exactly that.
- *No silent downgrade.* A kernel says whether it can hold a session to its grants: a method
  on `Kernel` with a default that says no, marked before the freeze. One that cannot (the
  plain shell, and for now any shell on Windows) is refused to a narrowed session.
- *The registry stops locking a whole kernel.* `Kernels` holds each kernel behind one lock
  today, so every cell waits for the one before it. That shape freezes with the core, and
  changes first: the trait takes `&self` and each kernel locks inside
  ([What a session runs on](#what-a-session-runs-on)).
- *What a kernel starts for no session is held by the kernel alone.* An MCP server started
  through `Kernel::spawn` serves every session, with what the kernel was given.

Whether "everything but this directory" can be said to the operating system is for the
[confined kernel](#what-the-freeze-waits-on) to find out. Landlock, for one, grants a
directory with what is under it, and has no rule that refuses a directory inside one it
allowed.

**What a session is started with.** Five things, written into its `session/start`, so the
log says what each session ran as:

| | What it is |
| --- | --- |
| Model | None, or a `<provider>/<model>` the starter's `llm` grant reaches. Kept for the session's life, [as decided](#what-the-core-is-made-of). |
| Loop | A name in `Loops`. |
| Instructions | The text its system prompt starts with. Plugins' prompt parts follow it, rendered for the session and so under its grants. |
| Grants | As above. |
| Limits | A set that can grow. Turns are its first entry, counted as the session's loop counts them. Time and what the model writes are the next two, and cost is the fourth, in 1.0. A child's nest in its starter's, and depth is among them ([What a session runs on](#what-a-session-runs-on)). |

Gates are not on the list. They hold for every session, since taking a guard away widens
what an agent may do. A gate is told the session, and may treat sessions differently.

- *What bounds a run.* Three budgets: turns, the time the run is driven for, and the
  tokens the model writes in it. Turns are the loop's to count, since only it knows what a
  turn is. Time and output are the harness's, kept whichever loop takes the steps (they
  are looked at wherever a loop asks the model, and a request still being answered when
  the time is up is dropped), because a limit that holds only while a certain plugin is
  loaded is not a limit. Each ends the run with an ending of its own (`turn-limit`,
  `time-limit`, `output-limit`), none of them a failure: what the run did is done, and the
  next message goes on. Time is a budget of the clock and the other two of fuel; cost is
  fuel too, and joins them at 1.0, priced from the agent file where a provider states no
  cost ([What a session runs on](#what-a-session-runs-on)). A gate may also end a run, for
  a reason no budget expresses (a run about to read what it must not), but that is a guard
  someone adds, never the default. Time is counted while a host drives the run, so waiting for a
  person costs nothing and a run picked up again has all of it; what the model wrote is
  read from the log, so it carries over.
- *The values are recorded, not a name for them.* A session picked up after its agent file
  changed runs as it started. A `session/start` that says none of this, as every log written
  so far does, runs as the agent is configured.
- *Fixed for life.* Nothing a session is started with changes while it lives. The grants are
  a ceiling that only the person's answer lifts (a host name allowed, a credential masked),
  and the answer is recorded. A starter that wants a wider child starts another one.
- *Who says.* The person, for a session they start: the agent file and the command line.
  Whoever starts a child, for the child, within its own session.
- *Instructions replace.* A child's instructions take the place of the agent's own: a test
  writer should not inherit a prompt that describes the code. A starter that wants the
  agent's own text as well names it with a marker the harness fills in, so an add-on never
  has to read that text to pass it on.
- *Coming back to a session.* It runs as it started. `--model` or `--provider` naming
  something else for a session that exists is an error, which says what the session runs on
  and that a new session is how to choose again.
- *Starting a session is a decision point.* The loop declares `session/start`, and the gates
  are asked with who is starting it (the person, a session's agent through a tool, a
  plugin), its parent, and what it would be started with. That a reviewer does not run on
  its starter's model, or that an orchestrator does not start orchestrators, is then a
  gate's to say. A session a gate asked about is recorded and waits, in the log, for the
  person's answer. The point is declared and asked before a child is started, with a
  request that is a [prototype](prototypes.md#x5-the-decision-point-before-a-session-starts)
  and holds only what a child is started with today; an ask there is still a denial.
- *What a grant of `sessions` means.* An add-on granted the `sessions` service can start an
  agent as capable as the session it serves, whatever the add-on's own grants are. That is
  accepted, and stated: it is what `delegate` is for. The gate and the limit on depth are
  what bound it.
- *One file is one agent.* A role is written by whoever starts the session, because the
  agent has to be able to invent one. A role the person wants fixed lives in the
  configuration of the add-on that starts it, as `review`'s configuration names its model
  today. Named agents in an agent file can come after 1.0 as keys of their own, breaking
  nothing. A second agent file is a second harness, which stays possible
  [as a plugin](#what-it-is-for).

**What something outside a run may do.** A connected harness says something, a webhook
fires, a timer goes off. None of it happens inside a tool call, and today only the host,
which holds the `Harness`, can act on it. The `sessions` service, which today starts a child
from inside a tool call, gains three things that work from anywhere:

| | What it does |
| --- | --- |
| Raise a signal | Brings a waiting tool call its result. A signal is named `<plugin>/<what>`, and a plugin raises only those under its own name; the harness's own, such as a child's end, go under a name no plugin can hold. A signal that arrives before its wait was recorded is kept, and answers the wait when it comes. Today it would be dropped, and a quick reply lost. |
| Start a session | With a first message, and what a session is started with. It has no parent, and its `session/start` records who started it. It passes the gate like any other. |
| Send a session a message | To a session with no run under way, it starts one. To one that is working or waiting, it is recorded at once and starts the next run when this one ends. Either way the message is recorded with who sent it, so a review tells it from the person. |

- *The same holds for the person.* A message typed while a run is under way waits in the log
  for the run to end. A run is still what lies between its first message and its `run/end`.
  `corduroy run` for a session whose run waits keeps its prompt the same way, and exits 7
  saying so (decided 6 December 2026, built).
- *A message may carry an id, and is recorded once* (decided 6 December 2026, built:
  `Outside::say_once`, `Harness::run_message_with_id`).
  What reaches a front end can come again: a client sending once more after a timeout, a
  webhook or a scheduler that delivers at least once. So a front end may give a message an
  id of its own (`corduroy run --id`), and the harness hands out none. A message whose id
  the session already holds, searched over the whole session, is not recorded again: the
  call succeeds and names the message recorded before, and the repeat is recorded as an
  event of its own, `message/repeated` (the id, `via`, and the event already recorded),
  which nothing acts on by default. An id is the front end's within the session (`via` and
  the id), so that two front ends that both count from 1 do not refuse each other's
  messages. Ids need no order: a session's are gathered as its conversation is rebuilt from
  the stream, so the whole session costs one lookup.
- *Steering is not promised; what it is built from is* (decided 1 December 2026, not
  built). Steering, a message that matters now and not when the run has ended, stays
  something an extension builds, after 1.0 if it likes. A
  [prototype](prototypes.md#x14-a-message-for-a-session-that-is-working) found that it
  could not be built from what a step is handed, so 1.0 gives the two parts that were
  missing, beside the queue. *A step can take what waits:* it reads the session's waiting
  messages and says one in the run under way. *A run can be interrupted:* what is being
  done now (the model's answer as it is written, or a tool call) is cut short and the run
  goes on to its next step, where a stop would have ended it. What was cut short is
  recorded as that. *Where a step takes what waits* (decided 6 December 2026; the place and
the turn built, the part an extension uses not yet):
  at one place of the loop, after a step's tool results and before the next request, beside
  what shapes the request. A message said there is the
  same run going on, so the turn's counts carry on and `max_turns` still holds. A message
  waits for the run to end unless it is steered. The place is built first and the
  interrupt after it, since the steer most wanted cuts nothing short. A tool call is cut short at once, whether or not it is safe to repeat:
  it is told to stop as a stop tells it, its result is an error that says it was
  interrupted, and nothing calls it again. Picking up what it was doing is a new call,
  which the model or the person makes knowing the first did not finish. A message typed while the agent works is then queued, or said at once
  behind an interrupt, as the front end and the person choose.
- *A stop is the panic button* (decided 1 December 2026). Nothing of the session goes any
  further: the model's answer, its tool calls, and whatever would have woken it. A message
  that waits stays waiting and begins nothing. A timer or an event that would start work
  in the session starts none until the person speaks to it again; whether what was
  silenced is then taken up again is for an extension to offer. The session can be picked
  up later, as any stopped run can.
- *A stop goes downwards only.* Stopping a session stops the sessions it started, and
  theirs. Stopping a child stops neither its starter nor the other children, and no stop
  reaches a session that is not below the one stopped.
- *A stop is exact where the harness holds what runs, and best effort elsewhere* (decided
  2 December 2026). A process a kernel started is ended: the shell kernel ends the shell
  and everything under it (built). An add-on's call is to be ended by the add-on host,
  which holds the instance and can let it go, its memory being a cache; today such a call
  goes on until it looks or its fuel is spent (not built). Code of an extension running on
  a thread cannot be ended from outside, as no thread safely can: it is told, and where it
  does not heed, the harness stops waiting, records that, and leaves the call behind. So
  that a stop ends the run is promised, and that it ends the work is promised only of
  what a kernel or the add-on host holds.
- *The harness owns tool deadlines.* `Harness::with_tool_limit` bounds how long the
  loop waits for each tool on Tokio. The default is unlimited. A timeout records
  `"error": "timed-out"` and tells the model that work may still be running.
  [X13](prototypes.md#x13-a-bound-on-a-tool-call) tries one agent-file limit for all tools.
  The harness requests cancellation when time runs out and applies the
  same rule about what it can end. Where the host can stop waiting independently, the
  harness can leave unresponsive work behind. The record must distinguish a timeout from
  a confirmed stop and say when work may still be running. A host running a blocking tool
  on the loop's only thread must make that limitation explicit.
- *Add-ons too.* It is one service, reached through the `service` grant as `delegate`
  reaches it today. An extension reaches the same three, and reading (which sessions there
  are, how each stands, which calls wait for its signals), through a handle it lists in
  `inject`. The ceilings differ. An extension is trusted, so a session it starts may hold
  what the agent file allows. Outside any session, a session an add-on starts holds at most
  the add-on's own grants. An automation the agent wrote can then start a run when an event
  fires, without holding more than it was given.
- *A stop reaches a plugin whose call has returned as an event.* A run that waits for a
  plugin's signal and is stopped is ended here, and the plugin hears of it as it hears of
  anything else (`run/stop`), and tells the other side.
- *A scheduler is then an extension,* and is not in 1.0.
- *One interface, two bindings* (decided 8 December 2026, built). `Outside` is the
  extension's binding, a provision, and the `sessions` service the add-on's, and the verbs
  they share are done by the same code and leave the same record: a tool call waits for a
  signal under its plugin's name (`call::wait_for`, or the service's `wait`), the plugin
  raises it (`signal`), reads the waits that are its own (`waits`), and says a message to
  a session, recorded as given through it (`say`). What only a person does, answering a
  gate and stopping a run, is `Outside`'s alone, since a front end is an extension; a
  service is not where a gate's question is answered. What is still to build: a signal
  that comes before its wait is recorded is dropped, a session started from outside by a
  plugin, with its gate and its ceiling, is not built (`Outside::start` is a person's, at
  a front end), and the add-on's grant is the `service` grant, a method at a time.
- *A signal says what it brings* (decided 8 December 2026, built). Beside its text, `ok`
  or `failed` from whoever raises it, and `lost` from the harness alone, when it gives a
  wait up: the run was stopped, or the child session is gone. A child that failed or ran
  out of its limits brings `failed`, and one that was stopped `lost`. A failed or lost
  signal's result is an error, to the model and in the log, as any tool's that failed: the
  model has to know the work did not happen, and the record says the same as it does.
- *A signal brings what a tool returns* (decided 12 December 2026; built). Whoever brings
  a waiting call its result says whether the work came, its text or its blocks (text and
  images, as a tool's result has them), and what it came to where it knows (`returned`, as
  a tool says it: [What the record promises](#what-the-record-promises)). The `signal`
  records the text as `payload`, the blocks as `content` where they are anything but one
  block of text, and `returned`; the call's `tool/result` records each as any call's; and
  the model is shown the blocks (`Harness::signal_done`, `Journal::bring_output`). A
  failed signal may say why as a word of the closed list (`error`): the host says
  `interrupted` for work begun by a process before it and not begun again
  (`Harness::signal_undone`).
- *The loop stays with a run that waits for the host's own work* (decided 12 December
  2026, built). A host whose tools answer later (a web page's promise, a worker elsewhere)
  makes each such tool an *errand*: a call that only waits for `<owner>/<call id>`
  (`errand::tool`). `Harness::errands` reads the calls that wait so from the log, each with
  what the model asked and whether its tool is `replay_safe`, and `Harness::carry_out` does
  each with the host's function, one at a time in the order asked, brings what it came to
  and takes the run on until none waits. The trail, a failure as an error and the result's
  bound are the harness's; two hosts had each written the same driver, and now write none.
  Several plugins' errands are done by one call, in the order the model asked whosever each
  is ([Settled](settled.md)). An
  errand found after its process went is made again only if its tool is `replay_safe`, and
  answered as interrupted otherwise (decided 11 December 2026): the host's work gives an
  `errand::Undone::interrupted` with the reason, and the call's `tool/result` says
  `interrupted`, as `continue_run` does of a call it finds started. The work gives a
  `Done` for a result, text or blocks, with what it came to.
- *Nothing records from inside a listener.* An event is heard on the thread that
  committed it, before that commit is whole, so raising a signal or saying a message there
  would wait for itself. The core tells a thread it is in a listener
  (`corduroy_core::listening`), and both bindings refuse there rather than hang.

**The host takes the run on.** A call from outside only records: the signal, the message or
the session's start goes into the log, and the call returns. The harness has one driver,
which the host runs, and it takes on every session the log says is ready. No plugin runs a
loop.

- *Why not the extension's own thread.* The thread a reply arrives on would have to run the
  agent's loop until the run ended or waited again. Every such extension would need an
  executor and the whole harness in its hands; there would be as many drivers as extensions
  and nobody deciding the order, or how many sessions run at once; a stop and the display
  would have to find runs on other people's threads; and an add-on, which is called and
  returns, could never do it. With one driver the same call works from an extension, from
  an add-on, and on a device with one thread.
- *It is an operating system's split.* The host is the kernel: plugins ask it for things,
  and are told when something arrives.
- *Nothing is lost between recording and running.* What was recorded and not yet run is
  taken on by the next process, under the rules a [resume](#durability) already follows.
- *A wait names its plugin.* Since a signal is `<plugin>/<what>`, a run waiting for a plugin
  that is not loaded can be said to be, where today it would wait in silence.
- *One rule for names* (decided 2 December 2026, not built). What a plugin makes is named
  under the plugin's name, and a name with no plugin's name before it is the harness's.
  That is the rule signals already follow, and it is to hold of a topic, a service and a
  decision point as well: `<plugin>/…` for an extension's or an add-on's own. So the names
  the harness defines stay as they are, `sessions` and `compaction` among them, and no
  prefix is set aside for them: a bare name *is* the harness's, and a plugin that claims
  one the harness has not defined is refused.
- *A tool is named under its plugin too, and holds a bare name only where the agent file
  gives it one* (decided 2 December 2026; built for add-ons, see
  [Built from decisions](prototypes.md#built-from-decisions-and-what-that-left-open)). A plugin's tool is `<plugin>__<tool>`, the form an MCP server's
  tools already have, since the APIs a model is asked through take no `/` in a tool's
  name. The agent file says which tools go by a bare name (`read`, `bash`), each written
  down once, so that a clash is found when the file is checked and no name is taken by
  the order of loading.
  - *A tool has one name.* One that is given a bare name goes by it and no longer by its
    full one, so whatever decides by name (a gate's list, a grant, the log) decides once.
  - *Every bare name is written down,* the ordinary ones included, in one table for the
    whole agent and not on each add-on's entry: it is read in one place, and a name
    written twice is a key the file itself refuses. `corduroy init` writes the table for
    the agent it writes, and the person or the agent changes it from there.
  - *The table is `[tools]`, and a line names the tool in full* (decided 6 December 2026,
    built). `todo_write = "todo__write"`: the key is the bare name and the value the
    tool's full name, so the two may differ, and the default agent keeps every bare name a
    model and a gate's list already know while the tools beneath are renamed. The table is
    the one way a tool takes another's name: `Tools::stand_in` went with `replaces`, for an
    extension as for an add-on.
  - *The shipped tools lose the names they put in by hand.* `memory_save` was named so
    because there was one set of names; under its add-on's name it is `memory__save`,
    and the table `init` writes keeps `memory_save` as its bare name.
  - *One tool takes another's place by the line being changed.* `bash` goes from one
    add-on's tool to another's, and the tool that held it goes back to its full name: it
    is still there, and still offered, until it is unloaded or turned off, so no tool is
    lost by a swap and none is hidden. `replaces` went. Whoever swaps a tool for a
    confined one says separately that the other is no longer wanted.
  - *What the agent builds holds no bare name* until the person gives it one, so a tool
    nobody blessed says where it came from wherever it is named.
  - *Still open* (B26 in [Open questions](open-questions.md)): what tells the person that
    a bare name has changed hands, and what is compared then; how an add-on learns what
    its tools go by; how an extension's tools are held to the rule; and what a list of
    names that matches nothing says.
- *A host that drives by hand still can.* `Harness::run_in`, `answer` and `signal` stay for a
  program that embeds the harness and awaits its runs itself.

What the command does follows from it:

| | Takes on | When its run waits |
| --- | --- | --- |
| `corduroy` (talk to the agent) | Whatever arrives, for any session. Work for another session runs in the background, with a notice. | Stays, as a conversation does. |
| `corduroy run <prompt>` | Its own session, and what that session waits for. | For a signal, it stays until the signal comes: leaving would end the process, and with it the connection the reply would come on. For a person's answer with nobody there, it exits and the run waits in the log, as today. |
| A mode that stays up | Whatever arrives, with no terminal and no protocol of its own. It is what the other side of a [connected harness](#what-the-freeze-waits-on) runs as. | Stays. |

- *Ctrl-C.* It stops a run that is working, as today. While a run only waits, it ends the
  command and the run stays waiting in the log; `corduroy stop` is what ends the run.
- *How far this is built.* The command stays with a run that waits for a signal, and
  Ctrl-C then leaves it waiting
  ([Prototypes](prototypes.md#built-from-decisions-and-what-that-left-open)). The mode
  that stays up is tried for one front end, as `corduroy acp`, and takes on one session
  at a time ([a prototype](prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol)).
  Work for another session in the background is not built.
- *The notice is the front end's.* A line in a terminal, a toast in a desktop application.
- *A session from outside can be held for the person.* It passes the gate at
  `session/start`, so a policy can ask before it goes on in the background.
- *1.0 has no protocol for front ends.* The mode that stays up serves plugins, not other
  programs. A front end is an extension with a format of its own, and the handle it drives
  through gains answering an ask and stopping a run
  ([How people meet it](#how-people-meet-it)).

**The session is the unit of concurrency.** The driver makes the question real: the
person's run, a session started from outside and several children can all be ready
together.

| | Rule |
| --- | --- |
| Inside a session | One run and one step at a time. The calls of one step may overlap; the record may not ([guarantee 8](#the-core-boundary)). |
| Across sessions | The driver may run them side by side. How many is a setting. One is allowed, and is what a device with one thread gets. Nothing may depend on two sessions overlapping. |
| What is shared | Takes one caller at a time. The log puts commits in one order, and plugins are loaded and unloaded between steps. |

- *Fan-out is several children.* Three `delegate` calls in one message start three sessions.
  The driver runs them together, and the parent goes on when each has answered. Children
  are no longer run one after another. How deep they nest is a limit a session is started
  with ([What a session runs on](#what-a-session-runs-on)).
- *No parallel tool calls in the loop at 1.0.* A tool that runs a set of calls together, and
  counts as one call of its session, is something an extension may offer. It has to be an
  extension, since an add-on makes one host call at a time, and calls to one add-on still
  take turns within a session. So that a form in the loop can come later, the record's
  contract says now that each call's own trail is in order (`tool/call`, `tool/start`,
  `tool/result`) and the trails of different calls may interleave.
- *An add-on is an instance for each session.* Today one instance serves every session, one
  call at a time, so a build running in `bash` for one session holds `read` and `edit` for
  every other. The add-on host is to keep an instance for each session that calls an add-on,
  and one for what belongs to no session. An add-on's memory is then a session's, and is
  never shared: what must be shared or kept goes through `state`. It costs memory, little
  for a Rust add-on and 9 to 13 MB an instance for JavaScript and Python. It is said now
  because it cannot be said later: an add-on that came to count on one memory for the whole
  agent would break.
- *An add-on may be given more than one instance for a session* (decided 2 December 2026;
  none is built for 1.0). It is said for the same reason, one step further: an add-on
  that came to count on one memory for its session could never be given a second. So an
  instance's memory is a cache within a session too, and what a guard has to remember
  across calls (that a file was read before it is written) belongs in `state`.
- *Calls made together are a loop's or a tool's to offer* (decided 2 December 2026). The
  standard loop makes a step's calls in order. Of a loop that makes them together nothing
  is promised but each call's own trail. Under the standard loop the way to work side by
  side is still several children, and a child need not cost a model request: a session
  whose loop asks no model and only makes the calls it was handed is meant to be possible.
  Whether the surface gives one is not yet checked (G25 in
  [Open questions](open-questions.md)).
- *Each session has its own shell,* as above.
- *A device runs one session at a time.* [Without the standard
  library](#without-the-standard-library) the current call is one for the whole program, and
  that is the contract there: the driver takes one session, then the next.
- *Two sessions and one file.* The harness sees every write an add-on makes and none that a
  shell command makes, so it does not promise that two sessions never write the same file.
  It does two things. Grants keep agents apart: a directory each. And the shipped `write`
  and `edit` refuse a file that changed since the session last read it, with an error that
  says so. That catches another session, a command and the person's own editor alike,
  without knowing which it was; where a tool made the earlier write, the log shows it.
  Built for what one instance of `pi-tools` has seen, kept in its memory: a command and
  the person's editor are caught today, and another session is once an add-on has an
  instance for each session, since one instance serves them all until then.
- *Listeners hear one session's commits in order, and nothing is promised between two
  sessions'* ([Events, gates and hooks](#events-gates-and-hooks)).

**A step reads everything, and writes through effects.** The rules ask whatever runs a tool
to leave the call's trail through the journal, and the trail's methods are private to the
harness. Meanwhile `Journal::record` and `apply` are public, so a loop can write any message
into a conversation with no trail at all. The read side is closed and the write side open,
and it is to be the other way round.

- *Read everything.* A session's snapshot shows each message with its event's id; the
  conversation as the model is sent it; for each call, what the gates said and how far it
  got (not started, running, finished with its result, waiting for a signal); what a
  compaction could summarise; how the last run ended; and what the session was started
  with. With that an extension can write a compaction strategy, as a step that returns
  `Effect::Compacted`.
- *Write through effects and the run's parts.* A layer says what to record, or uses
  what `Run` offers, as a loop does, with one part added: run a single tool call, and leave its whole trail.
  Nobody outside the harness writes half a trail, or a message the journal did not make.
- *Trusted is not leave to be careless.* An extension holds the host's authority, and the
  write side is closed to it all the same. That a tool is
  [never run twice](#what-the-record-promises) unless it said that is safe is promised of
  every run, and one extension writing a careless trail would break it for all of them.
- *A layer says what to record, or acts with the parts `Run` offers.* It is handed the run
  as it stands and what the step is about to do, and both can grow. One that makes a call
  makes it where the gates have let it through; and a tool that needs an agent's work starts a session.
- *A loop is not handed the whole harness.* `Run::harness` gives a loop `run_in` on any
  session, which goes around the driver. A loop is to get the registries and the settings,
  and to reach other sessions as everything else does: start, signal, message, list, read.
- *The journal is the host's.* A program that embeds the harness and drives it by hand
  keeps it. Loops and operations do not write on it.

**What is not promised.**

- *That a session's limits reach inside a tool from an extension or an MCP server.* Offering
  the tool is the decision.
- *That two sessions never write one file,* least of all from a shell. A lock on files is
  not part of 1.0.
- *That sessions do run at once,* or in which order the driver takes them.
- *Steering a run under way,* named agents in an agent file, a scheduler, and a protocol
  for front ends.

**A grant can name one method of a service (built).** The `service`
capability's resource is `service:method`. A bare service name means every method, as it
does today, so agent files already written read as before. `sessions` is why: starting a
child, starting a session from outside, raising a signal and sending a session a message
are four things to allow, and an add-on that delegates is granted the first and no other.
The grant is about what the add-on that calls may ask for, and says nothing of the
sessions it starts, whose own grants are what they are started with. A pattern that
matches the service's name speaks for each of its methods, when it denies as when it allows
(`Scope::permits_part` in the core), and a refusal is recorded with the method asked for.
A `:` inside a service's or a method's own name is refused, so that the two divide one way
([Capabilities](#capabilities)): an add-on that provides such a service does not start, and a
call that names one is answered as unknown.

## Who asks, who answers and who speaks

Four things are decided here: what waits when a person is asked, where an answer that lasts
is kept, who may take a guard away, and how the record says who spoke to the model. All of
it is *planned*. The code is as [Events, gates and hooks](#events-gates-and-hooks) describes
it, with the form that lost still in the tree as a
[prototype](prototypes.md#x9-an-ask-that-reaches-a-person-anywhere).
[Order of work](#order-of-work) lists what changes.

**What was asked for waits; the call that asked returns.** A tool call of the model's that a
gate asks about already makes its run wait. An ask at any other point works by the same
wait, and nothing has to be asked for twice.

- *The request is kept, with its ask.* A load through `add-ons` is only a request, which the
  tree applies later. One a gate asked about stays a request, recorded with the ask, until a
  person answers. Nothing holds a host call open: the add-on is in the middle of a call, an
  instance cannot be kept across a restart, and no wait inside an add-on's call is without a
  bound.
- *The call is told that a person was asked.* The host call returns saying so, with the
  ask's id. A tool that wants the outcome waits for that ask's signal, as a native tool
  waits today (`call::wait_for`) and an add-on will through the interface for waiting
  ([How the add-on world grows](#how-the-add-on-world-grows)). The run then waits, in the
  log.
- *The answer does the work.* A yes applies the request and raises the signal; a no raises
  it with the person's reason. The run goes on by itself, and the model never has to ask
  again.
- *A session's start needs less.* Whoever started a child already waits for its end, so a
  start the person refused is that signal, carrying the reason.
- *An answer is for a request, not for a match.* The form that failed and was asked for
  again had to find "the same request" a second time, to the letter, so a model that worded
  its task differently was asked again. Here the answer belongs to the request that waits,
  and what makes two requests the same never has to be said.
- *Where there is nothing to carry out, the result waits.* A host name the shell was refused
  cannot be kept as a request: the command has failed by then, and the harness runs no
  command twice. The tool call's result waits for the person's answer, and a yes arrives as
  word that the host name is allowed now, for the model to run the command again. A
  credential the agent asked for by name waits the same way. This takes the place of the
  command failing and the model trying again once the person has answered ([What is safe by
  default](#what-is-safe-by-default)).
- *An ask waits as long as it takes, unless it says otherwise.* That is what waiting in the
  log is for, and waiting costs nothing. Whoever asks may state a bound: a gate with its
  ask, or the limits a session is started with. It is counted from the time the ask was
  recorded, so it holds across restarts, and when it passes the harness records a refusal
  that says nobody answered in time. A bound never turns into a yes.
- *The command line tightens and never loosens* (decided 1 December 2026). A run may be
  given, on the command line, less than its agent file allows: fewer turns, less time, a
  gate that refuses more. Nothing said there gives more than the file does, and none of it
  sets an add-on's configuration by name, since whatever can start the command could then
  loosen a guard.
- *That nobody is there is said to the harness, and a gate reads it.* An unattended run is
  a setting of the harness's own, the same for every gate, and not one add-on's
  configuration. In such a run an ask is a refusal at once, since nobody is coming to
  answer it. It only tightens. Whether an unattended run may ever be given leave to go
  ahead where it would have asked is not decided, and is left until it is wanted: a
  refusal can be loosened later, and a yes given now could not be taken back from those
  who came to lean on it.

**An answer that lasts is one of two kinds, and the host records both.** That an answer may
last, and may be wider or narrower than its question, is
[decided](#events-gates-and-hooks). Where it is kept depends on what it does.

- *One that stops a question.* "Always allow `cargo test`" lets a gate stop asking. A gate
  can only narrow what the grants allow, so such an answer never gives more than was
  granted.
- *One that gives more.* A host name allowed, a host name a secret may go to, what a package
  is granted, an agent file accepted. These are grants. They are the host's, and no gate
  keeps one.
- *Both are in the record, written by the host.* A `gate/answer` says how far it reaches,
  and taking an answer back is an event too. A gate builds what it remembers by reading
  them, and keeps no state of its own for it. So a gate put in another's place inherits the
  answers, and one command lists every lasting answer and takes any of them back without
  asking an add-on. "The gate that asked remembers" is kept in this form: the gate applies
  an answer, and the host holds it.
- *What a pattern is matched against is the gate's to say.* A gate's ask names its subject
  (the tool, and the text it was asking about), since only the gate knows what its question
  was. A person's pattern is matched against that, in the syntax every
  [scope](#capabilities) uses.
- *An answer holds where it was said.* There are three reaches, and each has a home:

  | Reach | Home |
  | --- | --- |
  | This person, this workspace | The answers kept at account level for that workspace. It is what "always" means unless more is said. |
  | This person, every workspace | The same record, with the wider reach. Promoting an answer is a step of its own, which the person takes. |
  | Everyone, this workspace | The project's agent file, which is a request each person accepts ([What is safe by default](#what-is-safe-by-default)). |

  Nothing of an answer is written into the project's folder. The wider reach is in the
  record and not in the person's own agent file, because a workspace with an accepted file
  of its own never reads that file.
- *A promoted package starts from nothing in each workspace.* What it wants is asked for
  once there, and the answer is kept for that workspace.

**The person decides which rules are mandatory.** A plugin that guards a decision point stands in
for the person: it stops, or puts to them, what they did not think of when they said what
the agent may do.

- *The agent can propose a guard. The person approves it before it takes effect*
  (decided, not built). For example, the agent can automate a test run within its
  grants. Making a passing result compulsory before a commit requires the operator's
  explicit approval of that rule and the points it guards. Permission to load add-ons
  alone does not authorize a new guard, even for a child session.
- *Delegating that approval is a possible later extension.* An operator could explicitly
  grant authority to apply rules within a defined scope. Until that scope and the review
  of rule changes are defined, each proposed guard needs the person's approval.
- *Removing or replacing one is asked of the person,* by the host, and of no gate. A gate
  asked about its own removal could refuse for good, and one that is broken denies
  everything, its own removal included. So no gate has a say, and the person can always
  take a guard out with a command. The command takes out any guard, one that an agent file
  lists included, and what it did is kept with the person's other answers. The agent can
  ask only about a guard it loaded, since it can unload nothing else.
- *A guard's code is its policy.* For every other package the person's yes is for the
  grants and not the code ([How people meet it](#how-people-meet-it)). A package that
  guards a point is the exception: when its code changes the person is asked again, since a
  guard rewritten to allow everything would hold the same grants.
- *It is the one thing the agent built and cannot remove by itself.*
- *A guard is known to be one before it starts* (decided 1 December 2026, not built).
  Today a plugin says which points it guards only once it has started, so one that did
  not start may have been a guard, and every part that fails to start keeps every run from
  starting. A guard is to be said up front, where the host reads it without running the
  plugin: the agent file says it, with a key on the entry that lists the points
  (`gates = ["tool/call"]`), as it says grants. An add-on that answers with a point its
  entry does not list is refused, so an entry that lists none cannot be a guard, and no
  add-on is trusted to say what it is. A package's manifest asks for its points and the
  person's yes puts them in. An extension's kind says it in the `Standard`. Nothing has to
  load first, and a guard may depend on other plugins. An MCP server contributes tools
  alone: whatever it checks inside itself reaches its own tools and nothing else, so it is
  never a guard here. An agent file written before the key has to gain it, and is told
  which line. Then *a guard that does not start keeps every run from starting,* as today, and
  *any other part that does not start is asked about:* the person says whether to go on
  without it. An ask nobody answers within its bound is a refusal, and in an unattended
  run it is one at once. Nothing is ever let go without a word.
- *A refusal that lasts is then safe.* The host records it, and the gate that applies it
  cannot be dropped by the agent.
- *Three decision points at 1.0:* `tool/call`, `add-on/load` and the loop's
  `session/start`. Unloading is not a fourth. A point is declared, and a gate is asked only
  at the points it lists, so the person's input, the request about to go to a model, or a
  request about to leave for a host name can each be declared later by whatever asks there,
  breaking no gate. Until one is, where data may go is said by the lists: an add-on's
  `http` grant, a kernel's host names, a secret's host names.
- *A verdict is allow, ask or deny, and the set is closed,* in the core and in the add-on
  world.

**The source says who spoke, and `user` is always the person.** Four speakers besides the
person and the model are decided and had no form: a plugin that sends a session a message,
a loop telling the model what its check found, another agent, and a connected harness
speaking unasked.

- *Only the harness writes a `message`.* The topic is refused to `events.emit`, as
  `state/*` is, so a message's source is something the harness vouches for (built).
- *Each speaker has a source.* The person's words are `user`, with `via` where a front end
  passed them on, as now. A message a plugin sends through the `sessions` service is the
  plugin's (`plugin:<name>`). What a loop tells the model is recorded under the plugin that
  provides the loop, and under `harness` for the harness's own. The model is `agent`.
- *Two roles, closed.* A provider knows the model and the other side, and the core's
  `Message` says no more than that, as other harnesses' do. The system prompt is not a
  role: it is a field of the request. What a message holds grows by kinds of part
  ([What the core is made of](#what-the-core-is-made-of)); who said it is the event's
  source.
- *The sources are closed too:* `user`, `agent`, `environment`, `plugin:<name>` and
  `harness`, and with them the names no plugin may take. Which person it was, on a host with
  more than one, is a field a front end may add to the payload, and is not part of 1.0.
- *Telling the model who spoke is a plugin's work.* The record holds it. What the model is
  sent is the conversation in two roles, and marking what is not the person's is a step
  that [shapes the request](#keeping-within-what-the-model-holds). Two things follow for
  such a step: it is handed each message's source, and every request is shaped, whichever
  loop asks, so that the marking does not stop without a word when a loop is swapped. A
  step that marks is to ship switched on in the default agent, since a small model is the
  one that takes a test runner for the person; that is a default and no contract. Safety
  does not rest on it: the limits are on what tools reach, never on what the model is told.
- *A loop's own check is a real tool call.* A loop that runs a tool the model did not ask
  for leaves the call's whole trail, with `caller` naming the loop, and what came of it
  reaches the model as the loop's message. It is never recorded as a call the model made: a
  provider would accept that, and the record would say the model said something it did not.
- *What changes in the code:* a message a layer records says who sent it. `nudges`
  records "the answer was empty" as a plain message of the person's today.

## What a session runs on

Five things are decided here: how an add-on says what a loop is, what an add-on's memory is
worth, where what lasts is kept, what a kernel is to a session, and how a budget passes
from a session to what it starts. The first is built; the rest is *planned*, and
[Order of work](#order-of-work) lists what changes.

**An add-on's loop is a service the harness asks at each step.** The exports stay at six,
and an add-on runs no loop of its own ([What the core is made of](#what-the-core-is-made-of)).
Of the two forms left, a description the harness carries out and a service it asks, it is
the service.

- *One question, one action.* A native loop hands the add-on the session's snapshot and is
  told what to do next, one of a closed set: ask the model (with this request), run the
  calls the model asked for, run a call of its own, say something to the model, end the
  run, wait. The harness carries it out. The add-on reads and returns, as a
  [layer](#one-way-to-take-part-in-a-step) that says what to record does; only the harness acts.
- *As built,* it is the service `loop/<name>`, whose method `step` is handed the session's
  turn (what was said, by whom, the loop's own calls and what they came to) and answers with
  one of `ask`, `calls`, `call`, `say` and `end` (`ServiceLoop`, `src/service_loop.rs`,
  which has the payloads). Waiting is no answer: a run waits because a call of its does,
  which the harness sees for itself. A model's calls not made, a second question with nothing
  new said, or thirty-two things in a row without the model being asked, end the run as
  failed. The names are as open as the rest of the harness's
  ([E18](open-questions.md#e18-which-service-names-are-the-harnesss)).
- *Nothing new freezes.* The actions are the parts of `Run`, which are stable already. A
  description would have frozen a second vocabulary on top of them: repetition, conditions
  on what a tool returned, a loop inside a loop.
- *A trap loses nothing.* The add-on keeps nothing between steps that the snapshot does not
  hold, so the step is asked again.
- *It is found by name,* a session's loop being looked for in `Loops` and then among the
  services, so an add-on that provides `loop/pair/red` has defined the loop `pair/red` and
  nothing has to register it. The name is under the add-on's own, which the add-on host
  holds it to, since what the loop says and does is recorded as that plugin's.
- *A description is an add-on's business.* An add-on that reads a description and answers
  each step from it can be written, and its format may change, being in no contract.
- *One loop for a session's life, and no loop inside a loop.* Work with a stopping
  condition of its own is a child session, started with its own loop and limits. A child
  begins with a task and an empty conversation. Where it needs its starter's, that is said
  in the task, or the child [branches](prototypes.md#x8-a-session-that-branches-from-another)
  from its starter, which gives branching its first use.
- *What a person is shown before allowing one* is what the `session/start` request holds,
  and not how the loop works. Where it starts: the task, the instructions, the conversation
  it begins from. What it can do, as the difference from its starter: what is narrower,
  anything more, and what it may ask for. How it ends, which has two parts. The limits
  (turns, time, tokens, cost) are the harness's and hold whatever the loop does. The loop's
  own condition is code, so a loop is registered with one sentence saying when it ends, and
  that sentence is shown as the loop's own word and no more.
- *The same mechanism* is how an add-on may come to shape a request.

**An add-on's memory is a cache.** An instance for each session is
[decided](#what-an-extension-can-reach); how long one lives is what an author would come to
count on, so the promise is the least there can be.

- *The add-on host may let an instance go whenever none of its calls is running,* as after a
  trap. What must last goes through `state`, and an add-on is to hold as little as it can.
- *How long an instance lives is policy and no contract.* How long one may sit unused and
  how many may live at once are limits of the add-on host (`Limits`). An instance is made at
  the first call of its session, or at the first event of it that the add-on subscribed to.
- *Registrations are the add-on's, not an instance's.* What the first `activate` declares
  is what is registered, and an instance that declares something else is refused.
- *Traps are counted for the add-on,* since a fault is the code's whichever instance met
  it, and are forgiven after a spell of calls that did not trap.
- *A call an add-on makes leaves the whole trail,* in the session it was made for, and
  passes that session's `tools` grant.
- *A host call with no current call, from a thread that is not the host's own, is refused.*
  Work handed to another thread takes the current call with it (`call::carry`), and a wait
  said there is the call's while the call has not returned.
- *A guard kept in memory fails closed.* `write` and `edit` refuse a file that changed
  since it was read. An instance that was let go has seen nothing, so a write to a file
  that exists and was not read since is refused with "read it first". Today it refuses
  nothing.

**Three places hold what lasts,** each for a different thing:

| Place | Holds | Lasts |
| --- | --- | --- |
| `state` | An add-on's own small facts. | In the log, and rebuilt after a restart. |
| A kernel | One session's working state: its directory, its variables, what it left running. | While the process lives. |
| The event stream, with messages, signals and files | What passes between sessions. | In the log, or on the disk. |

A feed between sessions is the third. A sub-agent that gathers findings posts each as an
event. Another session reads on from the last id it saw, which is its cursor, and waits
for a signal when there is nothing new. The feed is append-only, it is read under
`log-read` as any session's record is, and it is there after a restart, which nothing kept
in a kernel would be. An add-on with two tools does it. It needs a child that is started
without holding its starter until it ends, which is
[decided](#what-an-extension-can-reach) (starting a session returns at once) and not built.

**A kernel serves each session apart, and locks inside.**

- *The trait takes `&self`.* Each kernel keeps its sessions inside, behind locks of its
  own, and the registry holds none.
- *A kernel is told when a session is over,* by a method whose default does nothing, so
  shells do not pile up. Letting an unused one go sooner is the kernel's own policy, as it
  is for an add-on's instance.
- *Nothing is shared between sessions through a kernel.* A kernel is for a session's
  working state from one cell to the next, which is what code mode wants: a script that
  builds on what the last one left.
- *Kernels need an operating system.* The trait is not split for a device, which has none.
- *`Cell` and `Spawn` can grow.* A `Spawn` gains a directory, and a reach narrower than the
  kernel's for that one process, so an MCP server need not be given all the shell has, and
  needs no kernel of its own for it.
- *The add-on host bounds a cell's time.* An add-on passes the timeout it wants, and the
  add-on host holds it to a limit, as it does for `llm` and `http`.
- *Code in a kernel calls the agent's tools through the kernel.* There is no method on
  `Kernel` for it. The kernel offers its code the tools over a pipe inside the sandbox and
  makes each call itself through `Tools`, so the call is gated, has its trail and passes
  the session's `tools` grant. The core does not change. A spike has still to show what
  such a call does when a gate asks while the cell runs.

**Budgets nest as grants do.**

- *A child is started with no more than its starter has left,* of time, of tokens written
  and of cost. The starter says how much: all of it, or a part (three tenths for research,
  four for the work, three for the review). With nothing said it is what the starter has
  left, as with everything a session is started with.
- *What a child uses is charged to every session above it.* A session ends when its own
  limit is reached or one above it is. Ten children cannot each spend the whole.
- *A child counts its own as the whole,* and divides it again for what it starts.
- *Turns are each session's own,* since only its loop knows what a turn is.
- *Depth is a limit a session is started with,* one less at each level, in place of the
  constant.
- *A run's end says what was spent in its session:* its own requests, and the model calls
  add-ons made for it. The total over everything a run started is a reader's sum
  (`corduroy report`), since a child may outlive the run that started it.
- *Cost is in 1.0.* A hosted model is paid for, a small one included, so a budget of cost
  stands beside time and tokens and nests as they do.
- *A cost is a whole number of millionths of a currency, with the currency's code beside
  it.* Nothing is rounded, and a price for a million tokens is then a number for one.
- *A price comes from the agent file where the provider states none,* which is the usual
  case: a reply counts tokens and seldom says what they cost. The model's description in
  the file gives its price.
- *A budget of cost needs a price.* A session started with one, on a model that has no
  price, is refused and says so. A model served on this machine says zero in its entry if
  it is to run under one.

## What is stable

Contracts hold at one of two levels, so that extensions and add-ons written against them
keep working.

- **Frozen**: the primitives are closed. After 1.0 a frozen contract gains no new concept:
  no new registry, no new trait, no new kind of thing a plugin contributes. It gets bug
  fixes, and it grows only at places marked for growth before 1.0 (a `#[non_exhaustive]`
  type gaining a field, a trait gaining a method with a default, a message gaining a kind
  of part). What is not marked is closed for good. The marked places are few on purpose,
  since each is an exception to "read it once and it stays true", and the set of primitives
  has to be complete before 1.0 because it cannot be added to after. For the core that set
  is decided: [five kinds](#what-the-core-is-made-of) of thing a plugin contributes.
- **Stable**: changes only by adding. New things arrive, and nothing written against what
  was there breaks.

The idea being worked to is that what is frozen is what things are built from, and what
makes building easier sits on top, in extensions, and is stable. It is the current aim, not
a settled rule: where the line falls may move as the proofs below are built.

| Contract | Where | At 1.0 | Rule for change |
| --- | --- | --- | --- |
| The core | `corduroy-core`: the plugin tree, capabilities, the event stream, the registries and their traits | frozen; `corduroy-backends` and `corduroy-add-on` are stable | New trait methods come with defaults (as `Kernel::spawn` did). Types that grow are `#[non_exhaustive]` with constructors (`ToolSpec`, tool results), so a new field breaks no extension. Both only where growth was marked before 1.0. What the core offers without `std` only grows: something that needs an operating system is added behind `std`. |
| The add-on world: exports and shared types | `wit/corduroy.wit` | frozen | The exports are closed at six. Changing an export, a type a guest sees, or a function that exists is a new major version of the package, and guests are rebuilt against it; so they change only together, rarely, and never to add what an import or a service could add. See [How the add-on world grows](#how-the-add-on-world-grows). |
| The add-on world: imports (the capabilities) | `wit/corduroy.wit` | stable | A minor version adds an import interface, or a function to one where its grant already covers what the function does. Neither breaks a built add-on: one that does not import the addition is unaffected, and a host without it refuses, at load, an add-on that does. So the set of capabilities grows after 1.0, and an add-on built against 1.0 loads on every 1.x host. |
| The loop's traits and registries | `corduroy-harness`: what extensions implement or register in (`Layer`, `Layers`, `Due`, `Taken`, `Loop`, `Loops`, `Provider`) | stable | As for the core: defaults for new methods, `#[non_exhaustive]` for types that grow. |
| The add-on host's Rust API | `corduroy-wasm` | stable | Added to, not changed. |
| The log | The event and the topics marked as contract ([What the record promises](#what-the-record-promises)); `corduroy-jsonl`'s file is one store's format | stable | The header's schema version changes when a line's shape does, or a name every reader depends on (version 4 changed two, before 1.0, and the older names are still read), or when a program that passed over a new field would give a session more than it was started with (version 5: `with` on `session/start`). Events gain fields; they do not lose or repurpose them. A log written by 1.0 or later is read by every later version. The other way round is not promised: an older program is helped with a newer log only by the rule that readers ignore topics and fields they do not know. |
| The standard extensions and the agent file | `corduroy-std`, `crates/corduroy-cli` | stable | What a kind does and how it is configured stays; kinds and keys are added, not renamed. An unknown key is an error, so a typo is never a silently ignored grant. |

Everything else may move. That includes the shipped add-ons: their tools and configuration
keep changing after 1.0, as what the agent builds does.

**Before 1.0 nothing is frozen.** The levels are where each contract is heading, and
everything may still change on the way. The core is meant to get there first, possibly
ahead of 1.0.

*How far a change may go before 1.0* (decided 22 December 2026). Whoever works on the code
may rename, merge, move and delete Rust API without asking first; the person decides by
merging. Four things hold through all of it: logs already written stay readable, agent files
keep working or are converted, the [guarantees](#the-core-boundary) hold, and an add-on
already built keeps loading (`wit/corduroy.wit`). A [prototype](prototypes.md) is given a
test it can pass or fail before it is built. One that passes becomes standard and what it
replaces goes; one that fails is deleted.

The log in particular starts from a clean baseline: shapes that only
unreleased versions wrote (the first schema, without times, and messages in oi-kit's shape)
are read today and need not be read by 1.0.

### What the freeze waits on

Whether the extension tier is enough cannot be argued, only tried. Four things are built
before the freeze, each against the surface as it then stands and without changing the
core. What one of them cannot do becomes a change to the core, made before 1.0, or an
entry in [Open questions](open-questions.md). There is no 1.0 until each has passed or its
failure has been dealt with.

| Proof | What it shows |
| --- | --- |
| A sandboxed kernel | That what the agent starts (an MCP server it wrote included) can be confined through the kernel trait alone. What comes out of it ships, as the default agent's shell ([What is safe by default](#what-is-safe-by-default)). |
| Another harness connected as a plugin | That a long-lived connection exchanging messages fits over a core whose every trait is [called and waited for](#what-the-core-is-made-of). The hardest test of whether the small core forces a design. It has to show four things: a task handed over and its result received through a wait that survives a restart; the other side's progress seen here as events; a stop here reaching the other side; and a message the other side sends unasked getting in. |
| A second store for the log | That the `Log` trait is enough for a store that is not the file: a folder with a file per session, read on request ([What the record promises](#what-the-record-promises)). |
| The test-driven pair, end to end | The second [measured use](#what-it-is-for): two agents with different loops, tools and views finishing one task. It needs an add-on to define a loop and sessions to differ. |

**The pair is built** (24 December 2026), as the add-on `pair`, for the tests only, and
`tests/pair.rs`: one agent writes tests and cannot read the code, the other writes code and
cannot read the tests, each session takes its steps with a loop the add-on answers for, and
the loops run the tests themselves until they fail, or pass. The models are scripted: it
shows that the surface can say it, and not that a model does it well. It took one addition
to the core that no other proof had: what a session is held to, carried in the current call.
What it found:

- *Work goes back only through whoever started both.* The one who writes the code may find
  a test wrong, and cannot hand it back: what it starts is held to what it holds itself, so
  nobody it starts can read a test. That is the rule working, and the starter's model is what
  carries the word across.
- *No kernel holds a session,* so neither has a shell, and the tests are run by a tool of
  the host's that reaches both halves. A shell for each session, confined to both grants, is
  what a real pair waits for most.
- *The person who sets it up writes whole paths,* since a session has no directory of its own.

**The sandboxed kernel is built** ([X29](prototypes.md#x29-the-confined-shell)), as the
confined shell: Landlock on Linux, Seatbelt on macOS. What it starts is confined through
`Kernel::spawn` with no change to the core. Saying what a kernel does not hold took one
change: `Kernel::unheld`, a method added with a default. What the proof found still to do
on Linux (a mount and a network namespace) is listed there.

**The connected harness speaks the Agent Client Protocol (decided, not built).** The proof
is an extension that is the protocol's client, to an agent it starts through
`Kernel::spawn`, so that the other side runs confined, as anything a kernel starts does.
One form of it is built as a [prototype](prototypes.md#x21-another-harness-connected-as-a-plugin),
with another corduroy as the other side; what it showed of the four things below, and the
one it showed only in part, are listed there.

- *The protocol has the four things.* A prompt and its result (`session/prompt`), progress
  as it comes (`session/update`), a stop (`session/cancel`), and the other side asking
  unasked, for permission (`session/request_permission`), which is put to the gates here.
  Taking a session up again after a restart is the protocol's to offer (`session/load`,
  which an agent need not have); where the other side has not got it, the wait ends with
  word that the other side was lost. Checked against the protocol's first version; a second
  is in draft and renames some of this.
- *The first to connect:* Claude Code, Codex, OpenCode, Pi and Hermes. Which of them speak
  it, themselves or through an adapter, is found out as each is tried.
- *Another corduroy is connected the same way,* and by no format of our own. That needs
  corduroy to speak the protocol as the agent, which is a front end like any other
  ([How people meet it](#how-people-meet-it)); whether it is built before 1.0 is open.
  That side is tried too, as a
  [prototype](prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol):
  `corduroy acp`.
- *A harness on another machine is wanted and is not part of the proof:* a run on Linux
  and one on a Mac trading what they found. How the connection reaches the other machine
  is not chosen.
- *The agent grows a connection by asking for one.* At 1.0 it writes a package that asks
  for a connection to a named command; the person approves, and the shipped extension
  makes it. An add-on that holds a connection itself needs a capability the world does not
  have, which can be added after 1.0
  ([How the add-on world grows](#how-the-add-on-world-grows)).

**A fifth thing is run before the freeze, and is not a proof.** The
[demonstration](#what-it-is-for), this repository keeping its own account, is run against
the surface as it then stands. What it finds missing in a contract that is about to freeze
is dealt with first, as for the four. Its figures are no condition of 1.0.

Not waited on: a scheduler and kernel snapshots, which serve unattended work and come after
1.0; and code mode, which may be built before it and need not be. Secrets from a keyring
are no proof of the surface, but they are in the standard set at 1.0, and the second store
ships once it has passed ([How people meet it](#how-people-meet-it)).

The `message` event's payload is the core's `Message` (`{"role", "parts"}`, see
`corduroy_core::message`), part of the log contract like the rest: parts gain kinds, and a
reader keeps what it knows and skips the rest. Logs written while the payload was oi-kit's
message are still read today, so they resume.

Two rules came with the capabilities that reach outside:

- **Secrets never enter the log.** A secret is handed to an add-on as an opaque handle (the
  `credential` resource), and host functions that take one (an HTTP header) write its value
  into what they send and record its name, not its value. Response bodies are not recorded
  either, since they may echo what was sent. HTTP clients must not follow redirects: the
  add-on host checked one host name against the grant, and a redirect elsewhere would go
  around it. For the same reason the add-on host refuses URLs a parser could read
  differently from its own check: a backslash, whitespace, a control character, or a user
  name before the host name.
- **Time and randomness are host calls.** An add-on has no clock of its own, so
  given the same host-call results it computes the same thing. That keeps
  [re-executing an add-on](#what-the-record-promises) possible, though it is not promised,
  and WASI stays out of the linker to keep it true. The guest-language spike confirmed it for JavaScript and Python, with a
  catch: built without WASI their clocks trap or stand still and their random numbers repeat,
  so `clock`, `random` and `log` are needed as soon as either language is.

## How the add-on world grows

Four things about the add-on world after 1.0 are decided here: what is promised to an add-on
that is already built, how the capabilities grow, that the exports do not, and which
versions an add-on host accepts. The check of versions at load is built; the rest is
*planned*, and [Order of work](#order-of-work) lists what changes.

**The world is ours alone, at least until 1.0.** It is the boundary between this add-on host
and its add-ons, and not a specification for other add-on hosts to implement: there is no
second implementation to prove one, no home for it outside this repository, and nobody but
us builds against it. Until 1.0 it changes as it needs to, without breaking for the sake of
it. Whether it is offered to other add-on hosts is taken up after 1.0, if there is someone
who wants it; it is kept typed, versioned and one capability to an interface, so that it
could be.

**A built add-on loads on every 1.x add-on host.** The promise is about the built thing, the
`.wasm` file, and not only its source. An add-on built against the world of 1.0 loads on
every later add-on host whose world is 1.x, with nothing rebuilt, and each function it calls
does what it was documented to do. What the agent built yesterday is then still there after
the command is upgraded, which "the agent extends itself" needs and a rebuild for each
release would quietly break. A change that would stop a built add-on loading is a new major
version of the world.

- *Scripts are inside the promise.* An automation the agent writes is mostly not a `.wasm`
  file of its own: it is a script the script host runs, and the script host ships with the
  command. What such a script depends on is the `host` object it is handed. `host` is not a
  capability and grants nothing. It is how a script reaches the capabilities (`host.fsRead`,
  `host.llm`, `host.state`), each call still checked against that automation's own grants.
  Its names and shapes hold for all of 1.x, as the world they mirror does, and so does the
  shape of the add-on object a script returns. A script written under 1.0 runs on every 1.x.
- *Shipped add-ons need no promise.* They are rebuilt with every release.
- *What "loads" covers.* That the add-on loads, and that each function does what its
  documentation says. Not how fast it is, how fuel is counted, or what the default limits
  are.
- *It is kept by a test.* A built add-on from each released world is kept as a fixture and
  loaded by every later add-on host. An upgrade of the WebAssembly engine that cannot load
  one waits until it can.
- *One exception stands.* A flaw that breaks one of the six guarantees may be fixed by a
  change that breaks a frozen contract ([What is safe by default](#what-is-safe-by-default)),
  this one included.

**Backwards compatible, forwards adaptable.** The promise runs one way. An older add-on on a
newer add-on host always loads. A newer add-on on an older add-on host is not promised: it
loads if everything it asks of the add-on host is there, and is refused otherwise. Growth
starts from a small set and builds on it, so what an add-on host was not built to handle is
handled by the release that adds it and by none before. What an older add-on host does with
something it does not know depends on what is being asked of it:

| What the add-on host does not know | What it does |
| --- | --- |
| Something the add-on needs from it: an interface, or a function of one | Refuses the add-on at load, naming what is missing. It cannot be ignored, since the add-on would call what is not there. |
| Something in data it is handed: a field, a topic | Ignores it, as a reader of the log does ([What is stable](#what-is-stable)). |

**An interface gains a function only inside its grant.** An import interface is a
capability, and a capability is what a person grants. The engine would let an interface gain
any function: an add-on built for 1.0 imports the functions it calls, and links against a
add-on host whose interface has more. The limit is the grant. A function added to an
interface reaches every add-on already granted it, and the person is not asked again, so it
may do only what that grant already covered.

| What is added | Where it goes |
| --- | --- |
| Another way to the same thing: the same resource, under the same scope, with the same kind of effect. A different form of result, or more to say about what is asked for. | A function of the interface, in a minor version. Reading a file as bytes is `fs-read`'s: the same files, and still only reading. Listing models is `llm`'s: it shows only the models the grant reaches. |
| Anything that does something new | A new interface, with a grant of its own. A running tool reporting how far it has got is not `session`'s, which only answers questions about the call being served. A tool call that waits for a signal changes how a run proceeds. |

The test is whether the person who approved the grant under 1.0 would be surprised by what
it now allows.

- *What freezes is what a grant means, not its list of functions.* Each capability has one
  sentence saying what holding it covers: the table under [Capabilities](#capabilities), and
  the interface's own text in the WIT. Before 1.0 each sentence is read again, so that it is
  as wide as is meant and no wider. After 1.0 it does not change, and it is what a proposed
  function is held to.
- *A function, once there, does not change.* The engine checks types, so a changed signature
  would stop a built add-on loading. A different input or result is a new function beside
  the old one. The same holds for the types add-ons share with the add-on host: a record
  gains no field and a variant no case within 1.x, so what must grow is marked before 1.0 or
  is JSON text (E2 and E13 in [Open questions](open-questions.md)). `tool-spec` and
  `add-on-info` are marked: each ends in a list of named values, which a add-on host reads
  the names it knows from and passes over the rest, so a later world says more about a tool
  without a new record. The first names are a tool's `result-tokens` and `result-keep`.
- *`host-error` has its cases* (decided and built, 6 December 2026). They are the least
  every add-on handles, each found returned by a host call and each with its text, and
  `failed` is whatever no other case names, so the set is closed and what it covers is not:
  `denied` (the grant, a gate or a person refused), `asked` (a person was asked and has not
  answered: the ask's id and why), `not-found`, `exists`, `invalid`, `timed-out`,
  `unavailable` (what the grant covers is not there now: no kernel or model by the name,
  nothing the host lends for it), `limit` (a cap reached), `stopped` (the run is stopping)
  and `failed`. A case goes in only where a call returns it and an add-on would do
  something different on it than on `failed`: one no call returns is a promise kept for
  nothing for all of 1.x. The SDKs hand a tool's or a service call's error on as `denied`
  where the host said `denied`, and as `failed`, in the host's words, otherwise. It was
  meant to come with the world's other changes before 1.0, so that every guest is built
  again once; it came first, and a guest built against this world is built again with
  those.
- *The cases already known go in before 1.0.* Progress from a running tool and a tool call
  that waits for a signal are interfaces of the 1.0 world, so that the set is as complete
  as it can be made when it is fixed. Their shapes are still open (E14, E6). Reading bytes
  can come at any time, before 1.0 or after.
- *A new ability is tried as a service first.* An interface added after 1.0 is there for
  good. So an ability nobody has used yet is offered by an extension as a service, reached
  through the `service` capability
  ([the pressure valve](#three-tiers-core-extensions-add-ons)), and becomes a typed
  interface in a minor version once it has proved itself.

**The exports are closed at six.** What the host calls in an add-on is `activate`,
`call-tool`, `on-event`, `prompt-part`, `gate` and `handle-call`, for all of 1.x. Whatever
the harness newly needs to ask an add-on goes through `handle-call`, under a service name
the harness defines, as the loop already asks whichever add-on provides `compaction`. It
follows from the kinds being [closed at seven](#what-the-core-is-made-of): a new kind is a
service, and a service needs no export.

- *The cost is types.* What is asked through a service is JSON text, so a wrong shape shows
  when the call is made and not when the add-on is built. That is accepted.
- *A seventh export is for 2.0.* Something asked through a service that proves itself may
  become a typed export in the next major version, which is a breaking change. Anything
  already known to need an export has to be found before 1.0.
- *Exports stay mandatory.* Every add-on has all six, and the SDKs fill in the ones a add-on
  does not write. An add-on host that tolerates a missing export could come later and would
  break nobody, so it is not decided now.
- *The harness's service names are reserved.* If a later release asked add-ons for a
  service under a name an add-on already used for something of its own, that add-on would
  get calls it does not understand. A prefix is set aside before 1.0 for the services the
  harness defines. Which prefix, and whether `compaction` and `sessions` move under it, is
  still open (E18).
- *A loop from an add-on is not an export.* An add-on says what a run's steps are through
  a service the harness asks at each step ([What a session runs on](#what-a-session-runs-on)),
  not a seventh way of being called. A model served by an add-on, if there ever is one,
  comes the same way.

**Which versions an add-on host accepts.** The world's version is the WIT package's, and it
reads as a semantic version does:

| Change | Version |
| --- | --- |
| A new import interface; a function added to one, inside its grant | minor |
| Wording that changes no shape | patch |
| Anything else: an export, a shared type, a function that exists, something removed | major |

The add-on host checks when it loads an add-on, before anything is instantiated, and says
what it found in its own words (built: `corduroy-wasm` reads the version from the
component's imports; it used to drop it, so an add-on built for another world loaded and
then failed when it was instantiated, with the engine's own error):

| Add-on built for | On a 1.x add-on host |
| --- | --- |
| An earlier 1.x | Loads, always. |
| A later 1.x | Loads if every interface and function it imports is there. Otherwise it is refused, with a message naming the version it was built for, the add-on host's, and what is missing. |
| Another major version | Refused, naming both versions. |
| Any version, before 1.0 | The add-on host promises to load its own version only. It refuses another minor version, as it will another major one, naming both. |

- *The check is on what the add-on imports, not on the number.* An add-on built against 1.3
  that uses only what 1.0 had loads on a 1.1 add-on host. A Rust add-on imports only the
  functions it calls. A JavaScript or Python one imports every function of each interface in
  the world it was built against ([Guest languages](guest-languages.md)), so it more often
  needs an add-on host as new as the one it was built for. Either way this is the forwards
  direction, which is not promised.
- *The engine already matches versions this way.* wasmtime's linker resolves an import of
  `@1.0` against a definition of `@1.2`, and the other way round (checked in the pinned
  51.0.0). The add-on host's own check is there for the message, and so that the rule is
  ours and not a property of one engine. One part of the message is still the engine's: an
  interface this add-on host lacks is named by the add-on host, and a function it lacks
  inside an interface it has is named in the engine's words, after the two versions.
- *An add-on that imports nothing says nothing.* The version is read from the imports, so
  an add-on that imports no capability is loaded whatever it was built for. Whether each
  guest language can be made to say it some other way is still to check.
- *Nothing is promised across a major version, and nothing is ruled out.* A 1.x add-on host
  accepts 1.x. Whether a 2.x add-on host also loads add-ons built for 1.x, by carrying the
  old world beside its own (the engine can link both, and the add-on host would then
  implement and keep safe two worlds), is decided when 2.0 is designed.

## Events, gates and hooks

What other harnesses call hooks are two different things here, and both are plugins.

- **Reacting is an event.** Events stay fire-and-forget: the emitter does not know who
  listens and gets nothing back. A hook that observes (log this, count that, nudge the
  prompt) is a plugin with a subscription. This keeps the log a plain record that reads
  back without re-running anyone's decision.
- **Deciding is a gate.** Where the loop needs an answer before it proceeds, it asks the
  gates registered for that decision point, in a fixed order, and the strictest answer wins
  (deny over ask over allow). The outcome does not depend on which plugin loaded first. The
  decision itself is then recorded as an event.

Decision points are *declared*. The core declares the three it asks at itself
(`corduroy_core::POINTS`): `tool/call`, `add-on/load` and `tool/name`; the loop declares
`session/start`. An extension that needs an answer
before something of its own happens declares a point (`Gates::declare`, an effect like any
other, with a description of the request it sends) and asks the gates there; the person's
input and the request about to be sent to the model are the likely next ones. A point
nobody declared does not exist: asking at one is denied, and an add-on that
lists one is refused at activation, so a policy never silently guards a point that is never
asked. *Changed from the plan:* the points were to be a closed list in the core, each added
as a plugin needed it, which made every new point a change to the core. A plugin that wants
to ask other plugins a question of its own, rather than a yes or no, does so through a
[service](#plugins-extending-plugins), not through the event stream.

**What gates guard, and what scopes guard** (decided 7 December 2026, from the axis
review in [Simplifying the core](core-axes.md)). Gates are asked before four things: a
tool call (`tool/call`), an add-on's load (`add-on/load`), a bare name moving to another
tool (`tool/name`) and a session's start (`session/start`), and at whatever point an
extension declares for something of its own. Everything else an add-on does that leaves the
process or lends authority (a model call through `llm`, an HTTP request, a service call, a
kernel cell, a process started) is held by a fixed scope, its grant, set before the run and
never put to a person. That is the rule at 1.0, not an oversight: a cell of the matrix that
shows one of these ungated points here. A new point is an addition (a point is declared,
and a gate that does not name it is not asked), so one can be declared for any of them
after the freeze without changing the core.

A deny or an ask always carries a reason. A denied tool call becomes an error tool result
holding that reason, so the model learns what was wrong and can try again, as with any other
tool failure.

**How `tool/call` is gated (built).** The standard step asks the gates between the prompt
and the tools step, whatever the layers left, and a loop of one's own does with
`Run::ask_gates`. For each call of the model's message it asks the gates once, with
`{"session", "id", "tool", "input", "read-only", "caller"}` (`caller` is `agent`), and
stores the decision as `gate/decision` in that step's commit, so the decision is in the log before the tool can start. An allowed
call goes on to the tools step; a denied one is answered with an error result. A call a gate
asked about makes the whole message wait: none of its calls runs, the run stops with
`Status::Waiting` and no `run/end`, and the session refuses a new prompt.
`Harness::answer(session, call, Answer)` stores a `gate/answer` and, once nothing else is
waiting, takes the run on; a declined call goes to the model with the person's reason.
`continue_run` leaves a waiting run alone and does not count it as a restart, so a run can
wait across any number of process lifetimes. With no gate registered nothing is asked or
recorded, and the loop is as it was.

- A gate that cannot answer fails closed: a WebAssembly gate that traps denies.
- Gates are asked in name order and only the first gate to give the strictest kind is
  recorded, so the reason the model or the person sees comes from one gate. That is the
  final rule (decided 2 December 2026). Prompt parts are put together in name order too,
  and a part is to be able to say where it belongs, by a method with a default added
  before the freeze (not built), so that one which changes at every request need not come
  ahead of all that a provider could have kept.
- Remembering an answer ("always allow this tool") is the gate plugin's business: it can
  subscribe to `gate/answer`.

**What a person is asked, and what they answer (decided, not built).** Today only a tool
call waits for a person, and the answer is yes or no, once.

- *An ask at any declared point can wait for a person.* A tool call, a load and a session's
  start are asked about in one way and answered in one way: the ask is recorded and waits
  in the log, and one `gate/answer` names whichever it was. An ask at `add-on/load` is
  then no longer a denial, which the fourth [guarantee](#what-is-safe-by-default) waits
  on. What the call that led to an ask does meanwhile is decided: what was asked for
  waits, and the call returns
  ([Who asks, who answers and who speaks](#who-asks-who-answers-and-who-speaks)). The form
  that lost, in which the call fails and is made again, is still in the tree for a host
  that takes answers ([Prototypes](prototypes.md#x9-an-ask-that-reaches-a-person-anywhere)).
- *An answer says how far it reaches.* Allow or deny, for this once or from now on, and from
  now on either for exactly what was asked or within a pattern the person names. So an
  answer may be wider than its question (asked about one host name, the person allows any)
  or narrower.
- *The gate that asked remembers.* A lasting answer is recorded with its reach, by the
  host, and the gate applies it by reading the record; the loop keeps no list of its own.
  A remembered refusal is the same thing pointing the other way, and it is the gate that
  says a question follows one. Where an answer is kept, how far it reaches and how it is
  taken back are in
  [Who asks, who answers and who speaks](#who-asks-who-answers-and-who-speaks).
- *A yes carries no words; a no carries a reason.* Approval means the agent was right to
  ask for this. Anything the person wants done differently is a denial with what to do
  instead, which goes to the model, and the model asks again. That is the same answer as
  to a gate rewriting a call, below.

**How events are heard (decided).** Listeners subscribe by topic, and the stream calls each
one when a matching event has been stored: publish and subscribe, with the log written
first.

- *A listener runs on the thread that committed, before the commit returns to its caller.*
  There is no delivery queue between the stream and its listeners, so a slow listener
  holds the run that committed: a listener does little, and hands on what takes long.
- *One session's commits are heard in the order they were stored. Between two sessions
  nothing is promised.* Sessions run side by side, each committing from its own thread,
  and a listener that needs the order across them reads the log, where every event has
  its place. Built for a run's own commits, since a session does one thing at a time; not
  yet for a commit from outside the run (an answer, a message, a stop recorded at a front
  end) that lands beside one of the run's.
- *An add-on does not miss an event because it was busy.* Built: an event that
  arrives while the add-on is in a call is kept in a queue of the add-on's own and
  delivered when the call returns, as the events it raises itself already are. The queue
  is bounded, and an `add-on/missed` event says which event a full one let go; how many it
  holds and what becomes of it after a trap are the code's choices for now (F6 in
  [Open questions](open-questions.md)).
- *A plugin hears from when it subscribes.* What was committed before is not played to it
  again: it is in the log, which a plugin loaded late reads. Replaying to a late listener
  could be added and is not planned.

**Decided against, for now:** gates that rewrite a call's input and let it run, as Pi's hooks
can. A rewrite saves a model round trip and guarantees the outcome, but the model then
believes it ran something it did not, two gates can rewrite the same call differently (which
"strictest wins" cannot settle), and the log must hold both the requested and the executed
input. Its uses are covered elsewhere:

| Use of a rewrite | Covered by |
| --- | --- |
| Correcting a call | Deny with a reason; the model corrects it. |
| Timeouts, sandbox wrapping | The kernel, which applies them to everything it runs. |
| A person editing a call at the approval prompt | Deny, plus the person's instruction as a new message. |
| Keeping a credential out of a command | The `secret` capability: the add-on host injects the value, so the model never holds it. |
| Stopping a sensitive value being read or sent | Capability scopes, or a gate that denies. |

**Decided against:** a Cordis-style `bail` dispatch mode, in which the first listener to
return a value decides. It is more general, but it gives events return values, and "first
wins" lets a permissive plugin loaded early pre-empt a strict one.

## What the record promises

The log is for three things, in this order: **recovering** a run, **reviewing** what an
agent did, and **the agent reading its own history** to find what to build next. Review is
part of the purpose and not a convenience: a person can let an agent extend itself because
what it did, what it was refused and where it failed can be checked afterwards, failures
included. What follows is decided; which parts are built is said for each.

**Everything that can be logged is logged.** That is the working assumption every other
answer here is read against.

**The core keeps nothing out; a store may.** There is no point in the core where a batch is
filtered before it is stored. Something kept out of the log (a private value in a prompt or
a tool call) is kept out by the store: a `Log` that wraps another and writes what it was
given with the value taken out, which the trait allows as it stands. Three things follow,
and are accepted. Listeners hear the event as it was committed, and the stream holds it so
while the command runs, so the value is out of what is kept and not out of the run. What
is read back after a restart is what the store kept, so a run picked up again, and the
agent reading its own history, see the gap. And checkpoints of live output pass through
the same store, so one wrapper covers them. No such store is shipped yet, and what one
should take out is not settled: every value removed is one the agent and a reviewer can no
longer read, so privacy is paid for in what the record can tell
([Open questions](#open-questions)).

**A payload is JSON.** An event's payload is text in the core, which has no parser, and by
contract JSON for every topic the core and the loop define: an object that gains fields and
loses none. An add-on's own topics may hold any text; JSON is the convention there and
nothing checks it. A store keeps the text as it likes. The JSON Lines file holds a payload
as the JSON it is (from schema version 3), so that a reader of the file decodes a line once,
and as a string wherever nesting it would not give the same text back: what is read from a
log is byte for byte what was committed (built).

**The contract is the event and a list of topics; a file is one store's** (decided
2 December 2026). What every later version reads is the event (its id, time, source,
topic and payload, and where they apply its session and cause) and the topics marked as
contract. The JSON Lines file is the format of one store, `corduroy-jsonl`, with a schema
version of its own, and another store never writes it.

- *Which topics are contract.* Those a session and how it stands are rebuilt from, and
  those a program that drives the command reads a run by: `message`, the trail of a tool
  call (`tool/call`, `tool/start`, `tool/result`, `tool/wait`), `gate/decision` and
  `gate/answer`, `session/start`, `run/end`, `compaction`, and `state/set` and
  `state/remove`. The exact list is the events reference's to hold, marked there and held
  to the code by a test (C11 in [Open questions](open-questions.md)).
- *Every other topic is a diagnostic:* what a plugin, a model request or the add-on host
  said on the way. It may change, and a reader that leans on one does so knowingly.
- *A program reads the log, or speaks the protocol.* The log is the way to read what
  happened without a connection, afterwards or alongside; the Agent Client Protocol is
  the way to be told as it happens and to answer
  ([How people meet it](#how-people-meet-it)). The command gains no output format of its
  own beside the two: no `--json`.
- *A key in a payload is spelled with underscores* (`input_tokens`, `mime_type`), in a
  gate's request as in an event. Hyphens stay where a name is not a key: a topic, a
  capability, the add-on world. Two keys are spelled otherwise today (`read-only` in a
  gate's request, `add-on` in a refusal) and change before 1.0; what a log already holds
  is still read (not built).

**Every tool call has a result, and every retry is said.** A call that waited gets its
`tool/result` with the signal that brings it, so a reader has one rule for calls. A model
request made again after a failed attempt is recorded as `model/retry`, with why, how long
was waited and who retried: a provider tells the harness, which records it, and never
writes to the stream itself (`Provider::complete_reporting`; built).

**A call is told apart from what its work came to** (decided 12 December 2026, from a
prototype and a second web page's use of it; built). A `tool/result` says two things at two levels,
each once:

- *The call.* `ok`, and where it is false, why, as a word from a closed list a reader can
  match without reading the text: `"error"`, the core's `Failure`. The tool's own error
  gives `unknown-tool`, `invalid-input`, `failed` or `denied`; the harness gives `refused`
  (a gate or the person said no), `not-run`, `interrupted`, `timed-out` and `lost`. The list
  grows only by the core adding a word, and a reader takes a word it does not know as
  `failed`, so a log written by a later version still reads. A layer that refuses a
  call says `refused` (`ToolResult::failed_as`), and `failed` where it says nothing.
- *The result.* What the tool says its work came to, `"returned"` (`Returned`): its own
  `code`, a whole number (an exit status, an HTTP status), and, only where the tool can
  tell, whether that was a `success`. Each is optional, and the call stays a success. A
  shell gives the code alone, since it cannot know what an exit status means for the
  command it ran: `grep` finding nothing is `"ok": true` with `"returned": {"code": 1}`. A
  code that is text (an `ENOENT`, an HTTP reason) is not `code`; should one be wanted it is a
  field of its own beside it, added.
- *The model is shown neither.* It reads the result's text, which says the same in the
  tool's words, and a provider marks an error by `ok` alone. Both are written on the
  `message` that carries the results, so a conversation rebuilt from the log equals the one
  in memory.
- *One shape, written once.* The core writes a `tool/result`'s payload
  (`corduroy_core::tool::result_payload`) for whoever records one: the loop, an extension's
  call through `Reach`, an add-on host's `tools.call`. A recorder adds fields of its own
  (the loop's `signal`, `budget`, `cut`) and never writes the common ones again.
- *A signal brings it too* ([What an extension can reach](#what-an-extension-can-reach)):
  whoever brings a waiting call its result may say what the work came to, and the `signal`
  and the call's `tool/result` record it.
- *An add-on says it through an import.* `call-tool` returns its blocks or a `tool-error`,
  and an export does not change, so an add-on reports what its work came to through the
  import interface `returned`, calling `report(code, success)` during the call. It reaches
  nothing beyond the call it serves, so it needs no grant, as `names` does
  ([Capabilities](#capabilities)). The last said during a call holds; outside a tool call,
  or when the call returns a `tool-error`, it is dropped. The shipped `bash` (`pi-tools`,
  `lean-shell`, through `shell-tool`) says its exit status so, as a code alone, and still
  writes `[exit status N]` into its text for the model.

**Falling back to another model is a provider's, and only where the agent file says so**
(decided 2 December 2026). The loop never chooses a second model. A provider made of two
may, and it is in an agent only because its file names the model to fall back to: with
nothing said, a model that cannot answer ends the run as failed, and the person chooses
what to ask next. A reply names the model that wrote it (`ModelReply::answered_by`,
built), so the record shows when the second answered. One form is a
[prototype](prototypes.md#x18-a-second-model-when-the-first-cannot-answer), and what it
found is still to mend: the session's limits are the first model's, and the rule below
needs a clause for a request the second model is asked.

**A request is made again by one layer.** oi-kit's client makes a refused request again by
itself, inside the call that sends it, and has no setting that stops it and no way to be
told of it but a line it logs. The provider listens for that line while it waits for an
attempt and tells each such retry as the `client`'s, so it is recorded like any other; and
what the client gave up on is not tried again above it. The provider's own retries are for
what the client does not retry (an answer that breaks off while it is read, a provider
whose client retries nothing), and both count against the one limit of the provider's
policy. An endpoint that keeps refusing is asked four times, not sixteen (built; a test
counts them). Should the client stop writing that line, nothing is heard and the provider
retries as if the client made none: the retries are then two layers deep again, and the
test says so. The right end of this is a client that can be told not to retry, which is
oi-kit's to offer.

**What a request asked for and what the model was shown.** `model/request` says what the
provider adds on the way, where the provider says (`Provider::asking`: the limit on the
answer as the request carries it, the temperature, the thinking, the time one attempt
has), and what the request is reckoned to take, which is the only size a request that
fails ever has. It names the system prompt and the tool declarations it carried by hash,
and each distinct one is recorded once for a log, as `model/shown`, the first time a
request carries it: in the same log, so there is no second file to keep in step, and of no
session, so removing a session leaves what other sessions' requests still name. The hash
is 64-bit FNV-1a, which the loop can compute without the standard library or a dependency;
it tells one prompt from another and protects nothing. A system prompt holds whatever the
prompt parts hold, and recording it records nothing the provider was not sent, in a log
that already holds every message (built). A `tool/result` says how large the result is,
and where its call had a bound, what the model is shown of it at most and whether it was
cut; a `capability/denied` names the tool call that was being served (built).

**How it is read.** By session, filtered, in order: the tool calls, the asks and their
answers, where a run stopped. A reader wants the shape of a run first (search, reproduce,
fix) and the single steps under it on request. That outline is a view a reader builds from
the events and their causes; the log does not store one. The agent reads the same events
(`log-read`), across sessions, to see where runs keep failing and what it should automate.

**Reading back and resuming are promised; re-executing is not.** "Replay" has meant three
things, and they are kept apart:

| | What it is | At 1.0 |
| --- | --- | --- |
| Reading back | Walking a session's events in order to see what happened | Promised. |
| Resuming | Continuing an unfinished run from the log ([Durability](#durability)) | Promised, as a guarantee: a tool is never run twice unless it declared that safe (`replay_safe`), and the only call ever in doubt is the one that was running when the process died. |
| Re-executing | Feeding the log back through code to rebuild state or reproduce a run | Not promised. Nothing rules it out later: time and randomness stay host calls so that it remains possible. |

What does not come back on a resume is stated, not hidden: a kernel's processes and
variables are gone and the model is told so, and an add-on's memory is gone but for what it
wrote through `state`. The model rebuilds what it needs. Resuming is expected to work on
the same machine with the same build. On another machine or a later build the log is still
read ([What is stable](#what-is-stable)), and resuming there is best effort. So that a
reader or a resume can tell which it is, each process that opens a log records what it is:
the program's version, the add-on world's version and the platform (built: `process/start`,
the first thing the `corduroy` command writes; the identity of the machine is left out until
someone needs it, since it is also something to keep private).

**Live output is a preview; checkpoints are the record of it.** Text from a model as it
arrives, and output from a tool while it runs, reach the terminal as they come. It is
expected of a harness and is part of 1.0, and it is not the core's (built for a model's
answer; *planned* for a tool's output):

- *A live channel in the loop.* Fragments go to whoever displays them, at whatever grain
  the provider or the tool gives, and are not events. The core's rule keeps no exception:
  every event is in the log.
- *Checkpoints in the log.* While a reply or a long tool call is under way, the loop
  commits what has arrived since the last checkpoint as an ordinary event, at a coarse
  grain. A crash loses at most what came after the last checkpoint, and the log shows how
  far the reply or the command got. A reply that never became whole, because the run was
  stopped or ran out of time or the model failed, is recorded once more, whole.
- *The whole is still committed.* The finished message or result is one event, as now.
  Nobody reconstructs anything from checkpoints: a reader, the model and other agents use
  the whole one, and checkpoints matter only where no whole one exists. A view of a session
  may hide them once it does. Nothing is overwritten.
- *Other agents get finished messages.* A plugin or a connected harness subscribes to
  events as today and is not in the path of every fragment.

How often to checkpoint is a setting: off, every fragment, or an interval in between, a
few seconds by default. Streamed text is then stored at most about twice, and the number of
events is bounded by time and not by tokens. A reply cut off part-way is not continued from
its checkpoint, because providers differ on whether they can: on resume the partial text is
evidence for the reader and the request is made again.

The shape, as built for a model's answer and tried against a streamed response on loopback
(`crates/corduroy-providers/tests/wire.rs`):

- *A piece* (`corduroy_harness::Piece`) is more text, more thinking, more of a tool call
  (its id, its tool's name, more of its input's text) or what the request has cost so far.
  The set can grow. Pieces are a preview: the reply still comes back whole.
- *A provider tells pieces through what it is already handed.* `Provider::complete_reporting`
  is the one thing the loop calls, and `Reports`, which it is given, has `piece` beside
  `retry`. The default tells a whole reply as one piece for each of its parts, so a watcher
  is told the same things by a provider that streams and by one that does not. oi-kit gives
  text and thinking as they come and a tool call once it is whole, so that is what the
  shipped providers tell; the `streaming` key of a provider's entry still says only how the
  provider's client reads the response.
- *A retry voids what was told.* The harness hears the retry before the next attempt writes
  anything: it forgets what the failed attempt wrote and the channel says the answer starts
  over (`Seen::Restarted`).
- *A display subscribes by session* (`Harness::watch`, and `Outside::watch` for a front
  end; for one session or for all). It gets a queue of its own and reads it from its own
  task or thread: `take`, an awaited `next`, or a wait on a thread. Telling a piece never
  waits. Text that follows text is joined in the queue, and a watcher that has not read
  64 KiB of it loses the oldest and is told so (`Seen::Missed`). The channel is not in
  the `Services` registry: what a model is writing is for the person, and nothing is to act
  on it.
- *A checkpoint is `model/progress`*: the text, thinking and calls written since the one
  before, the tokens written so far (the provider's count, or an estimate from the length
  of the text, marked as one) and the time since the request went out. It is written when
  a piece arrives and the last one is at least the interval old (`Harness::with_checkpoints`,
  five seconds unless said). The first piece starts the clock, so an answer that comes
  whole, or within one interval, has none. Where there is no clock, one is written for
  every 2048 tokens.
- *What a model thought is kept in a checkpoint whole* (decided 1 December 2026), and not
  only its length: an open model gives its whole reasoning, and that is worth reading
  back. Where a provider gives a summary and a signed or encrypted part to hand back, the
  summary is what a checkpoint holds; the part to hand back is the `message`'s, which
  already keeps it for the next request.
- *What a request that never answered had written is `model/partial`*, once and whole, with
  why: `stopped`, `time-limit` or `failed` and the failure's kind. Neither topic is part of
  the conversation: the model is never shown them, and a tool call in one is never asked
  about or run.
- *The terminal* shows the text as it comes where a person reads answers and progress in
  one place, and does not say an answer again when it is committed; it says once, quietly,
  that the model is thinking. A program reading the output gets each answer whole, once.

Still to do: a way for a running tool to report output through the current call (the one
piece in the core, to be marked before the freeze), the interval as a key of the agent
file, and pieces on the page (`corduroy-page` shows committed events only).

**Whole sessions may leave the log, and nothing smaller.** The stream never removes or
rewrites an event: while a program runs, the log only grows. A store may remove a whole
session, with the sessions it started, as maintenance the person asks for through the
command (built: `corduroy sessions remove`; `corduroy_harness::removal` says which sessions
go and what the markers are, so every store removes the same):

- Ids are never reused. A reader tolerates gaps in them, a cause that names an event no
  longer there, and an event or a parent that names a session the log does not know.
- A removal made through the program leaves a marker: which session, and when
  (`session/removed`, one for each session, stored with the ids after every event the log
  held). The record then says that something is gone, though not what it was.
- Editing the files by hand is outside the contract. What it leaves behind is covered by
  the same tolerance, with no marker.
- Only a person removes at 1.0. An agent removing history would be a capability of its own,
  apart from reading the log, never granted by default and always leaving the marker; the
  set of capabilities grows after 1.0, so it can wait.
- Nothing expires by itself at 1.0. Keeping history for a limited time, or a nudge when it
  grows large, is policy that can be built on removal later.

**A read is complete; memory is not promised.** A read promises a complete answer about
what the log holds, not that the stream holds it in memory. Three things are marked in the
core before the freeze for that, and built:

- The `Log` trait has a read side with a default (`Log::read`), so a store can be asked for
  what the stream does not hold. A store that hands the stream every event when it is
  opened leaves the default, which finds nothing. One that hands over part answers for the
  rest, and says where numbering carries on (`EventStream::continuing`), since the last
  event stored may be one it kept back.
- Reads that are paged and may fail (`EventStream::read`, and `read_where` with a filter
  applied before the limit) are the route that reaches the store: they merge what the
  stream holds with what the store returns. The harness rebuilds sessions and the list of
  them through it, the add-on host rebuilds an add-on's `state` and answers
  `log-read` through it, and `corduroy log` prints through it.
- The one read that remains outside them, `depth()`, cannot fail, so it answers from what
  the stream holds: a chain of causes, which is recent.

**One read answers from memory, and says when it cannot (decided, partly built).** Under a
store that keeps part of the log back, a read from memory that cannot fail answers from a
part and does not say so: an old session reads as an empty one. A
[prototype of the folder store](prototypes.md#x11-the-log-as-a-folder) found three such
reads in the tree, one of which loses a person's words after a restart. So the core is cut
to what cannot mislead.

- *Memory is by whole session.* The stream holds all of a session or none of it.
- *One read from memory stays:* a session's events, or word that the session is not held.
- *The four that read across the whole log from memory go* before the freeze (`events()`,
  `matching()`, `after()`, `get()`). `read` is the primitive, and whatever is convenient is
  built on it, outside the core.
- *Built so far* (21 December 2026): the four are gone, and `session()` with them; `read`
  is the one way to read events, by the loop, the command, the page, the log's writers,
  the conformance checks and the tests alike, and `depth()` the one read from memory. Not
  built: memory by whole session, and the read from memory of one session, which needs it
  (`session()` went rather than answer from a part until then).
- *What a store hands over.* The workspace's own events, and every session with a run
  unfinished or waiting. Any other session is loaded whole the first time a read names it.
  How a store finds either without reading every session's file is still open (C21 in
  [Open questions](open-questions.md)).
- *What the stream lets go.* A session with no run under way may be let go. When is
  policy, as it is for an add-on's instance.

**One process writes a workspace's log (built).** A second `corduroy` in the same
workspace is refused, and told who holds the log. Reading alongside is allowed
(`corduroy log`, `corduroy report`).

- *Two chats on one repository are two workspaces:* a second working tree, which also
  keeps two agents off the same files.
- *Why, when two terminals would be in different sessions.* The sessions would not
  collide; what they share would. Ids are one sequence for the workspace, counted by the
  process that runs. Both processes would write the workspace's own events. And each one's
  add-ons would not see what the other wrote through `state`. Nor could a process tell a run
  that was cut short from one the other is working on: `continue` might take up a live run
  and repeat its tool calls.
- *Looked at again and kept, for now (27 December 2026).* The rule began as the simple form
  for one person working on one thing at a time. When the command came to start a
  new session each time (below), the person who keeps this
  project considered letting several processes run in one workspace, and chose to leave it
  at one: nothing needs it yet, agents that work together do so as
  sub-agents within one process, and agents side by side have a working tree each. It is not
  ruled out. What would open it again is wanting parallel agents in one directory often; it
  then needs ids handed out by the store, `state` that sees the other's writes, and a record
  of which process drives a run.
- *The way is left open.* `Log` gains a method with a default by which a store may hand
  out the ids, marked before the freeze, so that a later store can serve two processes.

**The command starts a new session each time (built, decided 27 December 2026).** A
conversation and a `run` get a session of their own, named for when it was made
(`20261227-035512-7f3a9c`), where they used to share `main`.

- *Why it changed.* One conversation for a workspace put every task into the next one's
  context, and an unrelated task had to be given a name to be kept apart. No reason for the
  old default was written down: `main` is the session a harness starts with, for a host
  that wants one, and the command had taken it over.
- *A time and a random end, not a UUID.* It says its age to a person, sorts by it, fits the
  grammar below, and is short enough to type. Six hexadecimal digits are enough, since a
  name has to be unique only among the sessions of one log and one person's requests.
- *What looks back finds the last.* `continue` and `stop` take the last session with a run
  to finish, `report` the last one spoken in, and `--last` goes on in it.
- *A host keeps `main`.* `Harness::run` and the web page are as they were, and so is
  the one-writer rule above.

**A session's id has a grammar (built).** Lowercase letters, digits and `-`,
in segments joined by `/`, a child under its starter: `main`, `main/2`. Lowercase only, so
that no two ids differ by case alone on a file system that does not tell. `:` and `%` never
occur, so a `log-read` scope needs nothing escaped. The ids the harness makes fit, and a
name a person or a front end gives a session (`/session <name>`) is held to the grammar as
the session is started. It is held to there and never where a log is read: a session from
before the grammar keeps its id and goes on, and what is started under it is held to the
grammar for the new part of its name.

**Bytes stay in the events that carry them at 1.0.** An image is in the log, as text. A
kind of part that names bytes kept elsewhere can be added later, since the kinds of part
can grow; removing a session would then have to remove its bytes.

**The second store is a folder.** The [second store the freeze waits on](#what-the-freeze-waits-on)
is this one (*planned*). A workspace is a folder holding one workspace file and one file per
session. To the stream it is one log with one order of ids; the store decides where each
event goes:

| File | Holds |
| --- | --- |
| The workspace file | Events that belong to no session (plugins loaded and unloaded, what add-ons keep through `state`), each session's start with its parent, and the markers of removed sessions. It is also the list of sessions. |
| A session's file | That session's events. |

Opening a workspace reads the workspace file and the sessions in use, so starting up does
not grow with history; an old session is read when asked for, removing one deletes a file,
and searching history is searching files. A commit that touches two files (a session
starting) must still be stored whole or not at all, which is the store's to solve and part
of what the proof shows. It replaces the single file as the default once it works
([How people meet it](#how-people-meet-it)); the single file stays as the simple store. Anything faster than
paging through old sessions (an index, search) is an add-on's or an extension's to build
beside the log, not a promise of the log. A child's file is kept in its starter's
directory, as its id says, so removing a session with the sessions it started is removing
a directory. Branching a session from an earlier point fits
the layout as a new file whose start names the event it branches from. A branch refers to
the events it began from and holds no copy of them, so removing a session removes the
branches that begin in it (decided 2 December 2026); the rest of branching is still an
open question (C14).

## Durability

A step of the loop reads the persisted conversation and returns effects for the journal to
persist. One step is therefore one commit.
All but the last point are built; kernel state is *planned*.

- **Commit, then deliver.** `Journal::apply` turns a step's effects into one batch
  and hands it to `EventStream::commit`. The batch is written to the `Log`; only then is it
  added to the stream, are listeners called and is the next step allowed to start. A refused
  write closes the stream, since the log may hold part of the batch, and is a broken
  pipeline: `Harness::run` returns `HarnessError::Log`. Emitters with nobody to report to
  (plugin lifecycle, events a plugin queued) drop the error, because the next commit of the
  run fails with the same one.
- **Stores live outside the core.** The core carries the `Log` trait and nothing that
  touches a disk. `corduroy-jsonl` is the first store: a header line with the schema
  version, then one line per commit (each event with its time), written with one `write`
  and synced. Between runs it can [remove whole sessions](#what-the-record-promises),
  writing the file again beside the old one and putting it in place in one step. An
  unfinished last
  line, which is all a crash can leave, is cut off when the file is opened, and the file is
  locked because a log has one writer. *Changed from the plan:* the JSONL store was to live
  in the core, std only. Reading it back needs a JSON parser, and a hand-written parser on
  the path every event takes is not something the core should own, so the store is a crate
  of its own with `serde_json`, like SQLite would be.
- **Sessions are in the log.** A session begins with `session/start`, which records its
  parent, and each session's conversation is rebuilt from its own events. The core knows
  only `SessionId`; which sessions exist and how they relate is a projection the harness
  makes (`Harness::start_session`, `run_in`, `session_list`).
- **Tool intent first, one call at a time.** The model's message and its `tool/call` events
  are one commit, stored before the tools step starts. Each call then leaves a trail of
  its own: `tool/start` is committed just before the tool runs and `tool/result` as soon as
  it returns, each a commit, and only then does the message carrying the step's results go
  to the model, so the conversation keeps one result message per step (`PluginTools`).
- **Continue, not only resume.** A run is *unfinished* from its first message to its
  `run/end`, and a session with an unfinished run refuses a new prompt.
  `Harness::continue_run` picks the run up without one, and treats each unanswered call by
  how far the log says it got:

  | The log has | Then |
  | --- | --- |
  | `tool/result` | The result is handed to the model from the log. The tool is not run again. |
  | no `tool/start` | The tool never ran. It runs now, like any other call. |
  | `tool/start` only | It may or may not have run. It is made again if its tool is `replay_safe`; otherwise the harness records an `interrupted` error result and the model recovers, as with any other tool failure. |

  Only the call that was actually running when the process died is ever in doubt. Results
  that do not come from a plugin's tool (a layer refusing a call, a call nobody
  handles) are still recorded with their message, as before.
- **Crash loops.** Each `continue_run` of an unfinished run is a `run/restart` event; past
  `Harness::with_restart_limit` (default 5) the run ends as `Status::Failed`, recorded in the
  conversation, and the session takes prompts again.
- **Add-on state** (built). Replayed events are not delivered to listeners, so state a
  add-on builds from events is lost on restart. An add-on keeps durable state through the
  `state` capability instead: each write is a `state/set` or `state/remove` event from the
  add-on, and the store is what those events add up to, read when the add-on is applied.
  State is explicit so that it is visible in the log and bounded: restoring an add-on reads
  its current keys, not its history. The writes of one call into the add-on are kept only if
  the call returns (a trapped call's writes are dropped) and are committed with the call's
  other events when it returns. *Changed from the plan:* writes were to join the commit of
  the loop step that caused them; they are committed when the add-on's call returns instead,
  which is the same commit whenever the add-on was called from outside the loop and, inside
  it, at most one commit apart. Values survive a restart of the add-on (they are in the
  log, not in its memory), a reload and a new process. **Decided against, for now:**
  journaling every host-call result and rebuilding an add-on by replaying them. It needs
  nothing from the add-on author, but the log grows with every file read and recovery slows
  as a session ages. It can be added later without changing `state`.
- **Kernel state** (*planned*). A kernel's processes do not survive a crash. The `Kernel`
  trait gains optional `snapshot` and `restore` (Prime Agent has both); a kernel without them
  reports on resume that its state was lost, as a timeout does today.

## Plugins extending plugins

Extensions can already do this: one plugin calls `ctx.provide` with a value, which may
be a `Registry` of its own, and others list it in `inject` and register into it. Unloading
the provider suspends its dependents. Nothing in that path knows about tools or prompts, so a
plugin-defined extension point is as good as a built-in one.

Typed values cannot cross the WebAssembly boundary, so for add-ons (built):

- A fifth registry, `Services`, of things called by name with a method and a payload, JSON
  text by convention, and told the caller's name. Native and add-ons both
  provide and call them.
- `add-on-info.provides` lists the services an add-on answers, through the
  `handle-call` export (which receives a `service-call` record: caller, service, method,
  payload). A `service` capability, scoped by service and method, lets an add-on call them.
- *Changed from the plan:* `add-on-info` was also to gain `inject`, so the plugin tree would
  order add-ons by the services they use. An add-on's info is only known once it
  has been activated, which is after the tree has decided whether to activate it, so a call
  to a service nobody provides fails at the time of the call instead (`unknown`).
- **Never re-entered, never deadlocked.** A call that would enter an add-on already running
  further up the same call (an add-on calling its own tool or service, or A calling B
  calling A) is refused at once. A call from inside an add-on to one busy on another thread
  waits at most `Limits::nested_wait` (30 s by default), so two chains that wait on each
  other give up rather than hang. Only a call from outside every add-on waits for as long as
  it takes.
- **A gate does not make tool calls.** An add-on's own tool calls pass the gates, so an
  add-on that gated `tool/call` would be asked about its own call while making it. An add-on
  that lists `tool/call` in `gates` and imports `tools` is refused at activation. The rule
  is checked from the component's imports, so it holds without trusting the add-on.
- **Authority does not travel.** A plugin handling a call acts with its own grants, so a
  service is a deliberate grant of some of its power to callers. The core passes the
  caller's name with every call, and the `service` scope decides who may call what. A plugin
  that re-exports the filesystem to all callers is a misconfigured grant, visible in one
  place.

**Tools from add-ons.** The `tools` capability lets an add-on list and call the tools the
model can (scoped by tool name), which is what automations and code mode need. Each call is
asked of the gates with `caller` set to `plugin:<name>`, so a policy can treat add-ons
differently from the model; a gate's ask becomes a denial, since an add-on's call cannot
wait for a person. The call leaves `tool/call`, `gate/decision` and `tool/result` events
with the add-on as their source, committed when the add-on's own call returns. These calls
are not durable intent: they carry no session yet, and after a crash the add-on's own call
is what is repeated or not.

The built-in registries the loop itself consumes (`tools`, `prompts`, `gates`, `models`)
and those host functions consume (`kernels`, `models`, `secrets`, `http`) are the cases where
the harness is the consumer. A plugin that wants its own extension point (an MCP plugin accepting
server definitions, a skills plugin accepting skill sources) provides a service.

## Automations

The purpose of the plugin system is that the agent can adapt the harness to its task: having
done something by hand, it writes an automation that does it from then on without a model
in the loop. This extends Hermes's idea from skills (text the model reads) to add-ons (code
the harness runs). An automation is an add-on with three parts:

| Part | Provided by |
| --- | --- |
| A trigger | An event subscription (built). Time-based triggers are events too, emitted by a `scheduler` extension (not built), since an add-on cannot wake itself. |
| An action | Capabilities, and among them `tools`, to call other plugins' tools. Such calls pass through the gates and are logged like the model's, with the add-on as their source. |
| Optionally, the model | The `llm` capability for one request, or the `sessions` service to start a run. |

What the core must guarantee, because the author is now the agent (built):

- **No impersonation.** An add-on loads a child under a name of its choosing, and a
  plugin's stored state and its place as a caller go by name. The plugin tree therefore
  never applies a plugin whose name another loaded plugin holds: a child named after an
  existing plugin fails to start (`plugin/failed`) instead of reading that plugin's state.
- **No amplification.** An add-on holding the `add-ons` capability grants an add-on it loads
  each requested scope *within* its own (`Scope::within`: a resource must be in both), so
  never more than it holds. A capability it does not hold at all it can grant only with an
  empty scope, which is how a child is linked to an import it may not use. The child's path
  must be one the loader can read with `fs-read`, and its name one the loader's `add-ons`
  scope reaches.
- **Loading is a decision point.** `add-on/load` is asked of the gates with the loader, the
  child's name, the SHA-256 of its component, the capabilities it imports and the grants
  requested; the decision is recorded as `gate/decision` and the load as `add-on/requested`,
  both with the hash. An add-on that gates `add-on/load` may not import `add-ons`, as with
  `tool/call` and `tools`. *Not yet:* a gate's ask is a denial here, as for an add-on's tool
  call, because the loader's call cannot wait for a person; approving a load waits on the
  general form of waits and signals.
- **The core's own files are out of reach.** The host binary and the compiled-code cache are
  protected from the start. Every add-on loaded through a runtime (children included) is
  refused them by `fs-read` and `fs-write`, whatever its grant says. The rest is the host's
  to add with `WasmRuntime::protect`: the library cannot know where the log or the grant
  files are, so whoever opens them protects them (the `corduroy` command does), and then a
  add-on cannot edit its own grants.
- **Cascades end.** See [Capabilities](#capabilities): an add-on is not called for an event
  more than `Limits::cascade` causes deep, and fuel bounds each call. *Changed from the
  plan:* the stream was to refuse a deep chain; it is the add-on delivery that refuses,
  since a refused commit closes the stream and native listeners are trusted.
- **Agent-written code is never native.** Extensions are trusted, so only WebAssembly
  can be loaded through the `add-ons` capability.
- **Loading from a running add-on.** An add-on's call cannot change the plugin tree, which
  it is part of. A load is checked, gated and compiled during the call, then queued through
  `App::requests` (`Requests`); the child already has its `FiberId`, is a child of the
  loader (disposed with it) and starts when the tree next settles: the harness settles it
  before every step of the loop, so a tool the child registers is offered to the model at
  the next step. *Not yet durable:* a loaded add-on lasts as long as its loader in this
  process; a loader that wants it back after a restart loads it again (from its `state`,
  say). Decided, not built: a package the person approved is loaded again by the host ([How
  people meet it](#how-people-meet-it)).

**Guest languages.** JavaScript/TypeScript and Python come first, since those are what other
harnesses' extensions are written in; the Rust add-ons are the reference, not the expected
norm. Each has an SDK (`sdk/js`, `sdk/python`); see [Guest languages](guest-languages.md#the-sdks-step-8). There are two ways to run them, and they suit different authors:

- *Compiled components* (`componentize-js`, `componentize-py`): each add-on is its own
  component. Best for add-ons people write and ship.
- *A script host*: one interpreter component, instantiated once per automation with that
  automation's script as its configuration and its own grants. Nothing is compiled, so the
  agent can write an automation as a file, and the core still enforces each one's grants
  separately. Best for automations the agent writes.

Both were tried against the current world and both work; [Guest languages](guest-languages.md)
has the measurements. What it settled:

- **No WASI, and no change to the add-on host.** Both toolchains can build a component that
  imports only `corduroy:add-on/*` (`disableFeatures` for JavaScript, `--stub-wasi` for
  Python). A default build imports WASI and is refused at load. Linking WASI interfaces that
  refuse everything is not needed.
- **A stubbed call is a trap.** `print`, `time.time()` and `open()` in Python, `fetch` and
  `performance.now()` in JavaScript take the instance down, and JavaScript's `Date.now()`
  returns the build time. Each language needs an SDK that routes these to `log`, `clock` and
  `random`, and turns an uncaught exception into a tool error.
- **These add-ons import the whole world.** An add-on states what it needs by the world it
  is built against; the SDK generates that world from a list of capabilities. The script
  host imports everything and each automation is granted `Scope::none()` for what it may not
  use.
- **Compiled code is cached (built).** A runtime keeps each component it compiles by the
  SHA-256 of its bytes, so a second load in the process takes milliseconds (the script host
  for many automations compiles once). `WasmRuntime::cached(dir)` adds wasmtime's disk cache,
  and `parallel-compilation` is on. Measured on four cores: the JavaScript and Python
  components compile in 5.7 and 4.3 seconds (from 30 and 25), load again in the same process
  in 11 to 17 ms, and in a new process from the disk cache in 0.14 seconds. Each instance
  still holds 9 to 13 MB.

## Sandboxing

Three different things go by this name, and they land in different places.

| Layer | Question it answers | Where |
| --- | --- | --- |
| Add-on isolation | What can an add-on's code do? | **Core** (`corduroy-wasm`): no WASI, granted interfaces only, scope checks, fuel and memory limits. Built. Decided, not built: the rules are the core's and the isolation is the add-on host's, an extension ([Three tiers](#three-tiers-core-extensions-add-ons)). |
| Execution sandbox | What can a command the model runs do? | **Plugin**: a kernel implementation. A container, bubblewrap or Landlock kernel registers under a name like any other. |
| Policy | Should this call happen at all? | **Plugin**: a gate (approval modes, allow lists, injection scanning). |

The core supplies the choke points, not the sandbox. What it must guarantee:

- **Every side effect of an add-on is a host call checked against a scope.** This
  holds today and must hold for each capability added.
- **Process execution goes through a kernel.** No capability may start a process any other
  way, or an execution sandbox could be bypassed. An extension that needs a subprocess (an
  MCP server over stdio) asks for one through a kernel (`Kernel::spawn`), so the same grant
  and the same sandbox apply.
- **Extensions are trusted.** An extension runs with the host's authority and no check
  applies to it. Anything that comes from a third party, or that the agent writes for
  itself, must be WebAssembly. (Decided since, not built: it must be an add-on, loaded by
  an add-on host that keeps the core's contract, of which WebAssembly is the reference; see
  [Three tiers](#three-tiers-core-extensions-add-ons).)

Which of these a person gets without setting anything up is decided in the next section.

## What is safe by default

Three things are decided here: what 1.0 promises about safety, what a kernel is given of the
machine it runs on, and what a workspace may configure. Three parts are built and say so:
every kernel starts from an empty environment, the default agent's shell is confined on
Linux and macOS, and a shipped add-on's name resolves to the shipped one. The rest is *planned*: the code is as [Sandboxing](#sandboxing) above and the
[security model](explanation/security-model.md) describe it, and
[Order of work](#order-of-work) lists what changes.

**The promise.** What the agent can reach is what you allowed, whatever the model is told
and whatever a workspace holds. Nothing it builds or loads gives it more.

**What is protected first is the harness.** The things that enforce come first: the core,
the grants and the record. If those hold, the agent and the workspace are held by them. A
hostile workspace cannot make the agent do what its grants do not allow, and an agent that
has been turned cannot change more than it was allowed to. Because the agent extends itself,
the weight is on the promise's second sentence: it may build and load more, and it never
ends up with more than the person gave it.

**Who is trusted.**

| | Trusted? | What follows |
| --- | --- | --- |
| The model | no: it may be an adversary, and it makes mistakes | Whatever it can do through its tools, someone who gets text in front of it can do: a web page, a file, a tool's result, a hint file. So the limits are on what its tools can reach, never on what it is told. |
| Add-ons | no, whoever wrote them, the agent included | They do only what their grants allow. |
| What tools return and what a workspace holds | no | It is text the model reads, and a workspace's agent file is a request (below). |
| What a kernel starts: a command, an MCP server over stdio | no | It is confined by the kernel that started it. |
| The core | yes | It is what enforces. |
| Extensions | yes | All of them are ours until after 1.0. How an extension someone else wrote comes to be trusted is a question for then. |
| The person, their machine and their account | yes | The harness cannot defend against the account it runs under. |
| The model's provider | yes, for now | It sees what it is sent. A model served on this machine is the way out. |

**Mistakes are contained, not undone.** What is hard to recover from is made hard or
impossible to do, by what is granted. A mistake then stays inside what was allowed, and the
record shows what was done. Restoring files in the workspace is the person's version
control, and catching a dangerous command before it runs is a gate's work, which is policy.
Snapshots of a kernel come after 1.0.

**Two sandboxes, and one of them is ours.** An outer one wraps the whole harness: a
container, a micro-VM, a sandbox runtime. It is the person's choice, and nothing here
promises it or relies on it. The inner one is the harness's own: capabilities for add-ons,
and for what a kernel runs, the operating system's confinement (Seatbelt on macOS,
bubblewrap or Landlock on Linux) inside a kernel extension. It cannot be an add-on, since no
capability starts a process.

**The default agent's shell is confined.** The confined kernel is built as one of the proofs
[the freeze waits on](#what-the-freeze-waits-on). It then ships in the standard set and is
the default agent's shell.

- *The agent's shell is a subset of the person's.* It can be widened as far as their own,
  and only by them.
- *The plain shell stays*, chosen by name, for when an outer sandbox is the confinement:
  one sandbox inside another often does not work.
- *No silent downgrade.* Where a shell cannot be confined, the kernel does not start. The
  command says why and names the change that opts into the plain shell, which is the
  person's choice alone.
- *Linux and macOS are promised.* What confines a shell on Windows is still to be found
  (H10 in [Open questions](open-questions.md)); until then the shell there is opt-in. The
  file tools work everywhere, since they are add-ons.
- *Landlock first, then Seatbelt* (decided 6 December 2026; built as
  [X29](prototypes.md#x29-the-confined-shell), with Seatbelt tried on CI's macOS runner). The proof is built
  with Landlock on Linux, which needs no program beside the command, and with Seatbelt
  (`sandbox-exec`) on macOS beside it where it can be tested, on CI's macOS runner. Reads
  are listed by folder from the start, as the table below says. On Windows a narrowed
  session is refused a shell. Three things the proof has to answer, found as this was
  written down. Landlock grants a folder with all that is under it, and the workspace holds
  the agent file and `.corduroy/`, the log: a shell that may write the workspace may
  replace both, by removing a file and writing it again. It filters network connections by
  port, from kernel 6.7, and knows no host names, nor UDP, so a list of host names needs
  more than Landlock (a network namespace and a proxy, say). And each kernel offers a
  version of it, so the proof says which version a shell needs to start, and refuses the
  rest by *no silent downgrade*.

  Answered for the prototype (6 December 2026). *The workspace's own files:* the gap is
  accepted at first, and said. `init` writes the shell's entry with the agent file and
  `.corduroy/` named as not to be written, so the person reads in the file what the shell
  is meant to be kept from, and the kernel says at start that Landlock cannot hold that
  line. Closing it takes a mount namespace, which is what bubblewrap does (the files bound
  read-only over themselves), tried after; whether it is bubblewrap itself or the same done
  in the kernel's own code is for that trial, since some distributions let only a program
  they know make a user namespace. *Host names* are in the prototype: the shell's
  connections go through a proxy of the kernel's on loopback, which holds them to the
  list, and Landlock lets the shell connect over TCP to that proxy's port alone. What that
  leaves (any address on that port, and UDP) is for the proof to write down. *The kernel:*
  files need Linux 6.2 (Landlock's third version, which also holds truncating a file), the
  network 6.7 (its fourth). Between the two a shell whose network is to be held does not
  start, unless the agent file says its network goes unconfined there; then the command
  says so at every start, in words the person cannot take for a confined network, and
  `corduroy check` and `doctor` say it too. The line `init` writes for the workspace's own
  files (`read_only`) is the same kind of thing until a mount namespace holds it: shown,
  and said to be unheld. A kernel says what it does not hold through `Kernel::unheld`.

**A kernel is given things as an add-on is granted them.** Nothing by default, and each
thing listed, in the patterns every scope uses:

| | The default agent's shell |
| --- | --- |
| Files it writes | The workspace, apart from its agent file. |
| Files it reads | The workspace, and the system's program and library directories, without which no command runs. Nothing of the home directory, so a toolchain installed there is a line the person adds. |
| Host names it reaches | None to begin with. The list grows by the person's answers. |
| Environment variables | A few plain ones the kernel sets itself (`PATH`, `HOME`). Nothing of the command's own environment. |

Other sandboxes made for agents let a command read everything unless told otherwise. Here a
read is granted like a write, so the person decides which credentials on the disk are
within reach. The default is just enough to start work with and no more. What is refused
is recorded, so the person sees what else was wanted and adds it: a refused host name,
and a refused file as far as the operating system says which one it was, which the proof has
to find out.

**Every kernel starts from an empty environment**, the plain shell included, since that
needs nothing from the operating system (built). The shell used to start with the command's
own environment, which is where the provider's key is. `ShellKernel` now gives its shell,
and each process it starts, the plain variables a process needs (`corduroy_shell::PLAIN`:
`PATH`, `HOME` and their like, each as the command has it) and beyond those only what the
kernel's entry sets (`env`) or hands through by name (`pass`), which is the *passed through*
state below. A provider's key and an MCP server's token are still read from the command's
environment by the extension that uses them, until every credential comes through
`Secrets`.

**The shell reaches only the host names listed for it.** The list is written as an add-on's
`http` grant is. The operating system offers a network that is on or off, so the kernel
passes the shell's traffic through a filter of its own. That filter is a condition of 1.0,
though it is work in the extension and none in the core: with only on and off, people leave
it on and the promise is empty.

- *The person does not write the list by hand.* A connection to a host name not on it is
  refused and recorded with the host name, and the person is offered it. A yes allows it
  from then on.
- *A refused connection fails the command, and the call's result waits.* The command is not
  held while the person decides, and the harness does not run it again. The tool call's
  result waits for the answer, and a yes reaches the model as word that the host name is
  allowed now, so that it runs the command again ([Who asks, who answers and who
  speaks](#who-asks-who-answers-and-who-speaks)). Not built: a call cannot wait for a person
  at this point today, which is the same gap as approving a load (C15), and the two are
  closed together.
- *What 1.0 says* is that the shell reaches only the host names the person allowed. It does
  not say that data cannot leave: the filter tells host names apart and not requests, so an
  allowed host name can be sent anything.

Every host name the agent can reach is then written down: in an add-on's `http` grant, in a
kernel's list, or as the address of a provider or an MCP server in an agent file.

**One path for every credential.** A provider's key and an MCP server's token come through
`Secrets`, as an add-on's secrets do, so a keyring in place of the environment covers all
of them. They come from the operating system's keyring where the machine has one, and
from the person's own environment (`env-secret`) where an entry says so
([How people meet it](#how-people-meet-it)). A
credential is then in one of three states as far as a shell is concerned:

| State | What the shell has | How it gets there |
| --- | --- | --- |
| Absent | Nothing. | The default for everything but the plain variables. |
| Masked | The name, set to a placeholder. The filter puts the value in its place in requests to the host names the secret lists, and nowhere else. | It can be asked for while the agent runs. |
| Passed through | The value. | Only by the person writing it into an agent file, never by an ask. |

- *Masked is in 1.0.* It gives the shell what add-ons already have: a handle and never the
  value. `git push` works, and printing the variable shows the placeholder.
- *A secret says which host names it may go to.* `Secret` is the core's, so this is in the
  core before the freeze (B9). It also keeps a provider's key from following a `base_url`
  that an agent file pointed somewhere else. The form is open, and one is built to be tried,
  as a [prototype](prototypes.md#x1-a-secret-lists-the-host-names-it-may-go-to): it holds a
  secret that lists its host names to them, and does not yet stop one that says nothing.
- *A secret that lists no host name goes nowhere.* The safe reading is the one that needs
  nothing written: a value is written into a request only to a host name its secret lists,
  for an add-on, a shell and a provider alike.
- *A host name is read with its scheme and port understood.* A secret goes over HTTPS, to
  the default port unless its entry names another, and plain HTTP carries one only to this
  machine (built). As built: `Secrets::may_go` takes the request's URL, so no caller can leave
  the scheme or the port out. An entry names a port as a URL does (`example.org:8443`), and
  then that port alone. This machine is `localhost` or a loopback address, whose port need
  not be named. The scheme holds every secret; the port holds one that lists its host names,
  since one that does not has nowhere to name it. A redirect carries a secret to no other
  address. A secret's host names are patterns read label by label, so `*example.org` is
  refused where it is written ([Capabilities](#capabilities)).
- *A secret in the keyring has its host names beside its value.* The person says them when
  they put the value in (`corduroy secrets set`), and they are kept with it, where no
  workspace's agent file can change them. An item is the person's and shared by every
  agent file that names it, a file someone else wrote included, so the file is not where
  its host names can be said. A secret from the environment or a file is named in an agent
  file the person wrote or accepted, and says its host names there.
- *Wanting a secret somewhere new is a question for the person.* An add-on or a provider
  that would send one to a host name it does not list is refused, and the person is offered
  the host name, with the reason given, as for any other [answer](#how-people-meet-it). The
  command records the yes; the agent never gives itself one.
- *The filter reads what it writes into.* It needs a certificate of its own that programs in
  the sandbox trust, and it should read only the traffic to host names a masked secret
  lists, passing the rest through unread.
- *Only a key sent over HTTPS can be masked.* An SSH key or a database password is passed
  through or absent.
- *The agent asks, and the person answers.* The agent asks for a credential by name,
  through a tool. It never gives itself one, and it is not shown what the person's own
  environment holds.
- *Passing a value through is the person's line in an agent file.* The model can then
  print it, and what it prints is in the log.

**Two places.** What a person has and what a project has are kept apart:

| Place | Whose | Holds |
| --- | --- | --- |
| Account level | The person's. Outside every workspace, and out of reach of every shell and add-on. | Their own agent file, their answers, the packages they promoted ([How people meet it](#how-people-meet-it)), and for each workspace its log and its compiled-code cache. |
| Project level | The workspace's: `corduroy.toml` and `.corduroy/`. | The project's agent file, and what the agent builds there: skills, memories, its add-ons. It may be committed and shared. |

- *What enforces is never the agent's to write:* the grants, the log, the command and the
  add-ons shipped with it, the compiled-code cache, the person's answers. Not through an
  add-on (protected paths already cover the agent file, the log, the command and the
  cache), and not through a shell.
- *What the agent builds is.* Writing a skill or an add-on grants nothing: loading one is
  still asked at `add-on/load`, within what its loader holds.
- *A clone brings text and no authority.* A repository someone else wrote can bring hint
  files, skills and memories, which the model reads and the grants bound. It cannot bring
  a log, compiled code or grants. The cost is that the record no longer travels with the
  project's folder.
- *Account-level things are not committed with a project.* A person may keep them in a
  repository of their own.

**A workspace's agent file is a request until the person accepts it.** Today it is read the
moment `corduroy` runs in the directory, so a repository someone else wrote configures the
agent on this machine.

- *The first time,* the command shows what the file asks for (what the shell reaches, the
  host names, the add-ons, the MCP servers, where the model's API is) and the person accepts
  or declines. The yes is remembered by the file's hash, so a changed file asks again.
- *Declined,* the person's own agent runs in its place. *With nobody there to ask,* the run
  stops and says why.
- *A file named with `--agent`* counts as accepted: naming it is the person's act.
- *A shipped add-on's name resolves to the shipped one* (built). The agent file's directory
  is searched last, after the add-ons that ship with the command, so a workspace cannot
  stand in its own `approval.wasm`.

**One file is one whole agent.** There is no merging in 1.0, only a fallback: the file named
with `--agent`, else the workspace's accepted file, else the person's own, else the built-in
default. The first one found is the whole agent. The person's own file is what says "always
this provider" in every workspace.

**The person's answers are theirs.** Accepted files, allowed host names, masked credentials
and add-ons switched off are kept at account level, for each workspace, and never written
into the project's file: that would change its hash, and put one person's answers into a
repository others share. So files do not merge, and answers adjust: the agent that runs is
the accepted file, plus what the person allowed, minus what they switched off. Two people on
one project can then differ, one with the `memory` add-on and one without. A command lists
the answers and, when the person wants, writes them into a file.

The exception is an add-on that guards a decision point (`approval`, `inspect`). Taking a
guard away widens what the agent may do, so it is not switched off in passing, by an answer
to a question about something else. It takes the person's own command, or an agent file of
their own, and never a gate's leave
([Who asks, who answers and who speaks](#who-asks-who-answers-and-who-speaks)).

**Six guarantees, each with a test.** The promise is kept by these, and none is claimed
without a test that would fail if it stopped being true. The [security
model](explanation/security-model.md) becomes the list of them, with the test for each.

| | Guarantee | Today |
| --- | --- | --- |
| 1 | An add-on does only what its grants allow. | Built. |
| 2 | The shell reaches only the files, host names and variables listed for it. A shell that cannot be confined does not start unless the person chose the plain one. | Built on Linux and macOS: the confined shell, which is the default agent's, holds all three, and one that cannot be confined does not start. What it does not hold is said at every start, and on Linux that is paths kept read-only inside a folder it writes, any address on the proxy's port, and UDP ([X29](prototypes.md#x29-the-confined-shell)). Not built: a confined shell on Windows. |
| 3 | What enforces is out of the agent's reach: the grants, the log, the command and its add-ons, the person's answers. | For add-ons, protected paths cover the agent file, the log, the command and the cache. Not built: the shipped add-ons, the answers, and anything for a shell. |
| 4 | Whatever the agent builds or loads holds at most what its loader holds, and a person approved the load. | No amplification and the gate are built. A person cannot answer yet: an ask at `add-on/load` is a denial (C15). Not built: a session with grants of its own, which this guarantee is read as covering ([What an extension can reach](#what-an-extension-can-reach)); and a package given more by the person's own answer, which is the one way past a loader's grants ([How people meet it](#how-people-meet-it)). |
| 5 | A workspace changes nothing about what the agent may do until the person accepts its file. | Not built. |
| 6 | No credential's value reaches an add-on. A shell holds a value only where an agent file the person wrote or accepted says so, and a masked one goes only to the host names its secret lists. | Built for add-ons. For a shell, a value in the command's environment reaches it only through `pass`; masking is not built, and a credential in a file the shell can read is still within reach. |

**What is not promised.**

- *That data cannot leave.* An allowed host name, and the model's provider, can be sent
  anything the agent can read.
- *That a mistake inside the workspace can be undone.* It is contained, as above.
- *Anything about the plain shell, an extension, or the machine and the account.*
- *That a gate catches everything.* Gates are policy: `inspect` is a heuristic, and
  `read-only` is a tool's own claim.

**A fix may break.** After 1.0, a flaw that breaks one of the six may be fixed by a change
that breaks a frozen contract, announced as one. How it is announced and how long a release
is supported are still open (A11).

**The trusted base has a budget; a review from outside comes after 1.0.** That the core is
small, fixed and still enforcing the same rules whatever the plugins become is the offer,
so its size is kept to a budget and not left to chance: lines, dependencies, and the
WebAssembly engine counted with them. The figures are in `scripts/trusted-base.budget`,
`scripts/check.sh` fails when one is passed, and a change that needs more raises the figure
with it, so that growth is said and not found out. The store that keeps the record, the
standard extensions and the provider library are not counted, though each holds something a
person relies on. The six guarantees are tested by us. A
review of them by someone else is wanted and is not a condition of 1.0: it is taken up
afterwards, once it is clear what such a review should cover and who would make it.

## How people meet it

Five things are decided here: what a person reaches the agent through, what the standard set
holds at 1.0, where a credential comes from, which parts of a provider's entry are ours, and
what an add-on is as something kept and passed on. Most of it is *planned*; the keyring is
built, and so is the page: it shows the record, answers a gate's question, takes a prompt
and stops a run. The code is as [Three tiers](#three-tiers-core-extensions-add-ons) and the
[reference](README.md#reference) pages describe it, and [Order of work](#order-of-work)
lists what is built and what changes.

**The terminal is the front end of 1.0.** The command itself speaks no protocol, and what
the page extension speaks is promised to nobody, so no wire format freezes with 1.0.
Driving the harness from another program still means linking it.

- *The first thing beyond the terminal is a page in a browser,* served on this machine by
  the command. A page comes before an editor's protocol because it travels: the same page
  sits inside a desktop shell (Tauri, Electron), and can later be reached from a phone. An
  editor, through a protocol editors and agents share, may follow it.
- *The record can also be looked at as a page of files.* The `viewer` add-on (built) writes
  what it reads through `log-read` into a directory, and a browser opens it as files. It
  shows and cannot be answered through, so it is no front end, promises no format, and
  needs nothing the add-on world does not already give. It is what is there when nothing
  is running.
- *A front end is an extension.* It listens on a socket, which no capability gives an
  add-on, so it is native and compiled into the command, and the core and the loop learn
  nothing of it. What it speaks is its own. That becomes a [stable](#what-is-stable)
  contract only when it is said to be, as any standard extension's configuration is, and
  nothing about it is promised before then. *Built:* the `page` extension
  (`crates/corduroy-page`, `[extensions.<name>] kind = "page"`) serves the viewer's page
  on the loopback interface and takes three things back: an answer to a gate's question,
  a message for a session, and a stop. It is not in the default agent: a person turns it
  on, since a terminal interface may come to stand where it does. Its one promise is its
  entry in the agent file; the scripts it serves and what it is posted are the page's own
  and may change with it.
- *It drives through the handle every extension has.*
  [What an extension can reach](#what-an-extension-can-reach) gives an extension four
  things: start a session, send one a message, raise a signal, and read. A front end also
  has to answer an ask and stop a run, which only the host's `Harness` did. The handle
  gains both, so that a front end can be written without the command changing. *Built:*
  `Outside`, which an extension is handed by name. It reads the questions that wait,
  records an answer to one, records a message said to a session, and asks a run to stop.
  It only records, and the host, which drives, takes the run on (`Harness::take_on`), as
  [the host takes the run on](#what-an-extension-can-reach) says: no loop runs on a front
  end's thread. It is not in the `Services` registry, so no add-on reaches it: a gate's
  question is the person's to answer. Each event says what it was given through (`via`).
  Two limits stand until the rest of the handle is built. A message is taken only for a
  session that is doing nothing, since the queue that would keep one for a busy session is
  not there. And it is taken only from a host that said it takes them
  (`Harness::takes_messages`): the command does in a conversation and does not when it
  runs one prompt and leaves, where a message would be recorded and run by nobody.
  Starting a session, raising a signal and reading as the design has them are still to
  come.
- *The host opens a front end when it is about to drive.* *Built:* a front end registers
  in `Fronts` and does nothing until the host opens it, which the command does before a
  run and not when an agent is put together only to be looked at (`check`, `log`). What
  it says on opening is shown to the person and not recorded.
- *It answers for who reaches it.* Any program on the machine can open a local port, and a
  phone is not on the machine at all. A front end lets nobody in without a token. That is
  asked of the extension when it is built, and not of 1.0. *Built:* the page listens on
  `127.0.0.1` only; its address holds a token made anew each time it opens, without which
  every request is refused alike; a request has to name this machine by its own address
  and an answer has to come from the page itself. The address is never recorded, because
  the record is within reach of the agent's own tools, and an agent that read it there
  could answer its own questions.
- *The terminal comes first and the page is the convenience.* Other agents drive the
  terminal and it is there on every machine, so it is what is finished first. A full-screen
  terminal interface is not planned: the page stands where one would.
- *An editor may come before 1.0 and does not hold it up* (decided 1 December 2026).
  Corduroy speaking the Agent Client Protocol as the agent exists as a
  [prototype](prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol), because
  connecting another harness needed it, and an editor that speaks the protocol can be
  pointed at it to try it. Nothing of it is promised by 1.0, and 1.0 does not wait for it.
- *What two connected harnesses speak is their plugins' own.* The
  [proof](#what-the-freeze-waits-on) that connects another harness has to put something on
  the wire before 1.0. It tests the core, and promises no format: what the two plugins say
  to each other may change with them.

**What the standard set holds at 1.0.** Each part is a promise of the
[stable](#what-is-stable) kind: what its kind does and how it is configured stays. So the
list is short, and what is left out is said.

| Part | At 1.0 |
| --- | --- |
| Kernels | The confined shell, which is the default agent's ([What is safe by default](#what-is-safe-by-default)). The plain shell and PowerShell, chosen by name. |
| Outbound HTTP | The client behind the `http` capability, as today. |
| Secrets | From the operating system's keyring, and from the environment (below). |
| MCP | Servers over standard input and output, and over HTTP. How much of the protocol is still open (H8 in [Open questions](open-questions.md)). |
| Providers | Five kinds (below). |
| The log | The [folder store](#what-the-record-promises), which is the default once its proof has passed. The single file stays, as the simple store. |
| Add-ons | The add-on host, and the add-ons shipped with the command, which keep changing as before. |

Not in it, and not promised by 1.0: a scheduler; a front end other than the terminal (the
page extension ships with the command, and nothing of it is frozen); code mode; snapshots
of a kernel; and any source of secrets but those two.

- *The folder store is the default because sessions multiply.* One file is read whole at
  start and grows with every agent that ever ran. With a file for each session, starting
  does not grow with history and removing a session is deleting a file, which is what a
  workspace where several agents work needs.
- *Which machines 1.0 is held to* (decided 1 December 2026). In tiers. The first is macOS
  and Linux: what does not work there is not 1.0, and the whole suite runs on both. Until
  then a build may go out without macOS where GitHub has no machine to make it on, and says
  so; from 1.0 a release has every platform of the first tier (decided 24 December 2026). The
  second is Windows: it does not hold 1.0 up, and 1.0 says plainly what a person gets
  there and what they do not. The third is anything else the code could be built for
  (a browser, Android), and beyond it what is harder still (iOS, a games console): the
  design allows them, and 1.0 says nothing of them.
- *Code mode may be built before 1.0 and is not among its promises.* What it leans on is
  there already: a kernel does not know who calls it, so add-ons written in different
  languages that serve one session reach the same shell and what it holds. Between sessions
  nothing is shared, [as decided](#what-an-extension-can-reach). Code in a kernel calls
  back into the agent through the kernel, which makes each call as a tool call
  ([What a session runs on](#what-a-session-runs-on)); a spike has still to show it (B27).

**A credential comes from the keyring where there is one.** The safe choice is to be the
easy one. A value in an environment variable, or in a file of variables beside a project,
is plain text that every program the person starts can read, and that is copied or
committed by accident. The operating system's keyring keeps it encrypted behind the
person's own login. It costs one step, once, and that step is accepted.

- *Two kinds, and the entry says which.* A `[secrets.<name>]` entry is built from a keyring
  kind (the macOS Keychain, the Windows Credential Manager, the Secret Service on Linux) or
  from the environment (`env-secret`, as today).
- *The core does not change.* It has the `Secrets` registry and no more. The keyring is an
  extension of the standard set, and a device without an operating system does not have it.
- *`corduroy init` writes keyring entries where the machine has one,* and environment
  entries where it has none: a server with nobody logged in, a container.
- *No silent fallback.* An entry that names the keyring on a machine without one fails,
  and says so. The command never changes a credential's source by itself, as it never
  starts a plain shell in place of a confined one.
- *The person puts a value in with a command* that asks for it without showing it. It goes
  from the person to the keyring, and never through the agent, an agent file or the log.
- *No file of variables.* A `.env` file is not a source. A password manager's secrets
  service, or a tool that describes secrets by a schema, is a kind that can be added after
  1.0, since kinds are added and none is renamed.

As built (`corduroy-keyring`, and the `keyring-secret` kind of the standard set): the
keyring is a part of the `Standard` like the log's store, so a command of one's own swaps
it and the tests hand in one that lives in memory. An item is kept under the service
`corduroy` and the entry's name, so it is the person's and shared by their agents, as a
sign-in is. It is read when first needed and kept for the rest of that run of the command,
since a keyring may ask the person each time it is read. A ChatGPT sign-in is kept there
too; the Windows Credential Manager takes 2560 bytes in an item, less than a sign-in's
tokens, so a long value is kept as numbered pieces there.

The keyring is what an entry gets by saying nothing, and the less safe source is the one
that has to be written. A `[secrets.<name>]` entry with no `kind` is kept in the keyring;
it is read from the environment only by naming the variable (`env`). A sign-in is kept in
the keyring unless its entry says `keep = "file"`. Neither is what a machine without a
keyring gets by itself: the entry fails there until it says so. Only `init`, which the
person runs and which says what it did, writes the environment or the file for such a
machine.

The agent used when there is no agent file reads nothing from the environment. It used to
ask Anthropic or OpenAI if their variable was set, which was a key read with no file saying
so, and could not have gone on once keys were in the keyring: there is no variable left to
tell whose model is wanted. So the built-in default asks a model served on the machine,
which needs no key, says which agent it is before a run, and says `corduroy init` when the
run fails. Looking at the environment to choose a vendor is `init`'s, which the person
runs.

Three things were settled by use. The command that puts a value in is `corduroy secrets
set`: `login` was offered for it as well and felt wrong for a key, since signing in is what
one does to a subscription, so `login` and `logout` are for what is signed in to and say so
when asked about a key. `init`'s default held up on a machine with a keyring: what it
prints was enough to get from a key in a variable to a model that answers. And the command
that tries an agent for real is `doctor`, beside `check`, which only says what the agent
has: commands are named as far apart in meaning as they can be, so that no two are taken
for each other. If `check` turns out to be where others look for it, an alias or a hint
there can be added; none is assumed now. The other names in use (the kind `keyring`,
`keep`, `secret` on an MCP entry) are not final: they are the ones
[H7](open-questions.md#h7-which-names-are-still-to-choose) is to confirm, and
[Trials](trials.md) lists what is still to try.

**A provider's entry is ours.** The agent file is a stable contract, and `[providers.*]`
followed whatever the provider library accepts. What is promised is a named list.

- *Five kinds:* `anthropic`, `openai`, `ollama`, `anthropic-compatible` and
  `openai-compatible`. They name protocols: the two API shapes most services speak, and
  Ollama's own. Anything else that speaks one of the shapes is reached through a
  `-compatible` kind and a `base_url`: llama.cpp's server, OpenRouter, a gateway.
- *Other names are shorthand, outside the promise.* A name the provider library knows
  (`groq`, `mistral` and the rest) works for as long as the library has it. The reference
  says so, and each is reachable through a promised kind.
- *Provider kinds are kinds of the `Standard`,* like every other section's, so a command of
  one's own adds or swaps one.
- *A provider names its secret.* `secret = "<name>"` names a `[secrets.<name>]` entry, and
  `api_key_env` goes, as an MCP server's `bearer_token_env` does
  ([What is safe by default](#what-is-safe-by-default)). A kind that needs no key, as a
  model served on this machine usually does, names none.
- *Nothing reads the environment unasked.* A provider that needs a key and names no secret
  is an error when the agent is put together, and the message says which line to add. There
  is no default variable looked up quietly.
- *`corduroy init` may look.* The person ran it, so it may see which of the well-known
  variables are set and offer them. It writes where the credential comes from, never the
  value.
- *It reads what another harness has set up only when told to* (decided 1 December 2026).
  A person who has models and keys set up in another tool may have `init` take them from
  there, by saying so and naming what to take. `init` by itself searches for nothing; it
  says, in a line, that this can be asked for, so that it is found. What is taken is still
  written as where a credential comes from, never its value.
- *Which keys.* Those that say how a provider is reached are ours, and stay: `kind`,
  `base_url`, `secret`, `headers` and `timeout_seconds`. Those that describe a model
  (`[providers.<name>.models.<model>]`) were decided
  [earlier](#what-the-core-is-made-of). Those that set a request (`max_tokens`,
  `temperature`, `thinking`, `streaming`) stay as written until it is decided what a request
  itself carries (G11, G9).

**1.0 may ship on oi-kit.** It is an alpha with no promise of stability, so the condition is
that nothing of it shows: no key or kind of the agent file and no field of the log is
oi-kit's. That holds once the above is built. It is used in one crate, behind the loop's
`Provider`, for building a provider, converting messages, its catalogue of models and its
retries, and replacing it changes that crate and nothing a person wrote.

- *A key can be handed to it from `Secrets`* (checked against the pinned alpha.15). It asks
  for a key through a trait of its own (`KeyResolver`) when a provider is built, and the
  resolver that reads the environment is only the one `corduroy-providers` passes today.
- *Some of its shorthand reads the environment by itself.* Fourteen of its 58 provider
  definitions name variables of their own, for a part of an address or a switch, and oi-kit
  looks those up directly. So a shorthand name whose definition does that is not offered:
  nothing reads the environment unasked, and each is reachable through a `-compatible` kind
  with the address written out.

**An add-on ships as a package.** A folder holding a manifest and either a component or a
script the script host runs. The manifest is a small file of text: a name, a description, a
version, and what the add-on wants.

- *It is made for its author and its reader.* The [author](#what-it-is-for) 1.0 is built
  around is the agent, and the reader is the person who says yes. A folder of text is
  something the agent writes in one go and a person reads before answering.
- *A bare `.wasm` file with an `[[add-ons]]` entry stays,* for a one-off and for what a
  person wires by hand.
- *Nothing is signed and there is nowhere to fetch one from.* Passing a package on is
  copying its folder. The hash of what a package holds is recorded at every load, and is
  what a signature or a registry would later be built on.
- *The version is a label for people.* It decides nothing.

**What a package wants is a request.** The manifest grants nothing. A package starts with
nothing, and whatever it holds, it asked for and was given.

**The yes attaches to the grants, not to the code.** The person approves
[what a thing may do, not how it works](#what-it-is-for), and that is taken at its word:

| What changed | What happens |
| --- | --- |
| The code, within what was already allowed | Nothing is asked. The agent may rewrite its add-on as often as the work needs. Each load records the new hash. |
| What it wants: a capability it did not have, or more of one it has | The person is asked about the difference, and only that: one more host name, a place to write. |

An add-on that searches the web shows the course of it. It is written first with nothing,
and can sort and list results it cannot yet fetch. It asks for `http`, and the person allows
one search service or any host name. Changing to another service is a question only if the
answer named the first. Later it wants to keep what it fetched, and asks for a directory to
read and write.

- *Why this is safe to allow.* An add-on does only what its grants allow whatever its code
  is (the first [guarantee](#what-is-safe-by-default)), so a file swapped for another gains
  nothing the person did not give.
- *A stricter rule is a gate's.* `add-on/load` is still asked of the gates at every load,
  with the hash, so a policy that asks again whenever the code changes can be written.
- *How wide an answer may be* (this host name, or any) is the person's to say: an answer
  names how far it reaches ([Events, gates and hooks](#events-gates-and-hooks)).

**Only the person's answer gives more than the loader holds.** A load through the `add-ons`
capability is granted within what its loader holds, as now. A package that wants more is
not simply refused: the person is asked, and that ask is no gate's to waive. A yes is the
person's own, kept with their other [answers](#what-is-safe-by-default), and it reaches
the package because the person gave it and not because a loader had it to pass on. The
agent never gives itself anything. The fourth guarantee is read so: whatever the agent
builds or loads holds at most what its loader holds, or what the person's own answer gave
it. With nobody there, the ask waits in the log as any ask does. All of this needs a person
to be able to answer at `add-on/load`, which is a condition of the freeze already (C15).

**An approved package comes back.** The answers are kept at account level for each
workspace: which package, and what it was granted. When the agent starts, the host loads
each package approved for the workspace with those grants. What the agent built yesterday
is there today, and nothing has to load it again.

- *A package that is gone is not loaded,* and its answer stays, harmless.
- *A bare component loaded through `add-ons`* lasts as long as its loader, as today.
- *Who may change what.* What the agent built in the project it may read, change, replace
  and remove. What the person added, as an entry of an agent file or a package they
  promoted, only the person changes. It follows from the
  [two places](#what-is-safe-by-default) and needs no rule of its own: the agent file is
  protected, and the account level is out of the agent's reach. There is one exception: a
  package that guards a decision point. Making its rule mandatory, changing it or
  taking it away requires the person's approval, even where the agent built it
  ([Who asks, who answers and who speaks](#who-asks-who-answers-and-who-speaks)).

**Two places for packages.**

| Place | Holds | Who writes it |
| --- | --- | --- |
| The project (`.corduroy/`) | What the agent builds for this work. It may be committed and shared, and a package that came with a clone is a request like any other. | The agent, and the person. |
| The account level | Packages the person promoted, to be had in every workspace. | The person, through a command. |

- *Promoting is the person's act.* A command copies the package's folder to the account
  level. The two copies are then separate, and the agent cannot change the promoted one.
- *A promoted name comes before a project's.* A name is looked for in
  `CORDUROY_ADD_ON_PATH`, then among the shipped add-ons, then among the promoted ones, and
  in the project last, so a workspace stands in for neither.
- *A project adapts a promoted package by building on it,* not by copying it. A linter
  promoted from a JavaScript project is used in a TypeScript one through a small package
  that strips the types and calls it, as a tool or a service.
- *A promoted package is granted nothing in a workspace until it is asked for there.*
  Grants belong to a workspace and are not carried from one to the next: a package allowed
  a whole tree in one may be allowed a single folder in another. It is asked for once in
  each, and the answer is kept for that workspace
  ([Who asks, who answers and who speaks](#who-asks-who-answers-and-who-speaks)).

**Names chosen for what is not yet built** (1 December 2026). `corduroy answers` lists
the answers a person gave that last, and `corduroy answers forget` takes one back.
`corduroy promote` makes a package, or an answer, hold in every workspace. `corduroy
unguard` takes a guard out, which only the person may. `corduroy call` calls a loaded tool
directly. `corduroy run` drives the session's loop, which may finish without asking a
model. An agent file lists a package under `[[packages]]`. The operating system's
store of secrets is the *keyring*, the word no vendor owns; the macOS Keychain keeps its
own name. An agent file or a command line that still says `keychain` (`kind`, `keep`,
`keychain-secret`, `--secrets`, `--key`) is refused with the word to write: the old word
is not read as a second spelling.

**What is not promised.**

- *A server, a protocol or a page* in 1.0, and any format for what connected harnesses say
  to each other.
- *A registry, signatures, or a version that means something.*
- *A package that wraps a plugin made for another harness,* so that sets of them can be
  passed on together, and *an agent that looks after the promoted packages.* Both may come
  after 1.0, and the manifest and the hash are what they would be built on.
- *That a provider named by the library's shorthand keeps its name.*

## Shipped add-ons: the Goose baseline

Each row is a plugin, with the core primitive it waits on. Nothing here is built into the
harness.

| Goose feature | Plugin here | Kind | Waits on |
| --- | --- | --- | --- |
| Developer: `write`, `edit`, `shell`, `tree`, `read_image` | `pi-tools` (`tree` added) | add-on | `read_image` waits on reading a file as bytes (`fs-read` reads text); tool results already carry images |
| MCP extensions (stdio, streamable HTTP) | `corduroy-mcp` | extension (`rmcp`) | done: stdio servers start through a kernel |
| Providers | `corduroy-providers` (`oi-kit-providers`) | extension | done |
| Permission modes, per-tool permissions | `approval` (exists: `auto`, `smart`, `approve`, `chat`, allow and deny lists) | add-on | done |
| Tool inspection, prompt-injection scan | `inspect` (exists: dangerous commands, credentials, repetition, injected instructions in results) | add-on | done |
| Auto-compaction | `compact` (exists) | add-on | done: the projection knows the `compaction` event |
| Summon: `load`, `delegate` | `subagents` (exists: `delegate`) | add-on | done for `delegate`; `load` (a recipe into the context) is not built |
| Skills | `skills` (exists) | add-on | done; the review fork waits on sessions |
| Context files (`.goosehints`, `AGENTS.md`) | `hints` (exists) | add-on | done |
| Todo | `todo` (exists) | add-on | done |
| Memory | `memory` (exists) | add-on | done |
| Chat Recall | `recall` (exists) | add-on | done |
| Summarize | `summarize` (exists) | add-on | done |
| Extension Manager | `add-on-manager` (exists) | add-on | done |
| Code Mode | `code-mode` | add-on + kernel | a bridge from a kernel back to the harness |
| Recipes and sub-recipes | the agent file of `corduroy` | host configuration | done for one agent; sub-recipes wait on sessions |

**What the default agent turns on.** Having a feature is not offering it. Every tool a
plugin registers is described to the model in every request, and a model with a long list
reaches for what the task does not need ([what the first pass
found](local-model-findings.md)). So the agent `corduroy init` writes lists the shipped
add-ons with their grants, and turns on only what work in a workspace takes: the file tools,
`bash`, search, a web page and the date, with the gates, the context files, compaction and
the viewer, which offer the model no tool. The rest are off, a line each from being on.
`review` is on where another vendor's model would do it.

**Left out of the baseline.** Apps, computer control, the auto-visualiser and the tutorial
are tied to Goose's desktop application. The scheduler and ACP are front ends: they drive a
harness from outside and need nothing from the core beyond sessions and signals.

## Order of work

The core first, in the order its parts depend on each other. No new plugin is started until
the step it waits on is done.

1. *Done.* `Log` trait, atomic commit before delivery, JSONL store, log header with a schema
   version.
2. *Done.* Sessions: ids, parents, a session on every event of a run.
3. *Done for durability:* intent before execution and a result per call (`tool/start`,
   `tool/result`), `replay_safe`, `Harness::continue_run` and the restart limit. *Moved to step 4,* where their first users are: `read-only` (gates),
   and content blocks, progress and cancellation (which change the tool calling convention
   and are better settled together with waits).
4. Gates, waits and signals; the rest of the tool lifecycle. Each export this adds to the
   world is one every guest language must implement, so check a new export against
   JavaScript and Python before it is fixed, async exports included (not yet tried).
   *Done:* the `Gates` registry, the `tool/call` decision point, the `gate` export (checked
   from JavaScript and Python, see [Guest languages](guest-languages.md#the-gate-export)),
   `read-only`, and waiting for a person's answer to an ask, with the `approval` add-on as
   the first gate. *Still to do:* general waits and signals, content blocks, progress and
   cancellation.
5. Services across the WebAssembly boundary; `state`; `tools`. Also `log`, `clock` and
   `random`, brought forward from step 7 because JavaScript and Python add-ons cannot do
   without them, and re-instantiating a trapped add-on under the restart limit. *Done:*
   `log`, `clock`, `random` (checked from JavaScript and Python, see
   [Guest languages](guest-languages.md#host-calls-log-clock-and-random)) and restarting a
   trapped add-on, then services, `state` and `tools`, with re-entry refused and
   gating kept apart from calling tools (all checked from JavaScript and Python, see
   [Guest languages](guest-languages.md#between-add-ons-tools-state-and-service)).
6. *Done.* Loading add-ons safely: `add-ons` with no amplification, the `add-on/load`
   decision point, protected paths, the cascade limit. With it, the compiled-code cache: a
   component compiled once per process, wasmtime's `cache` and `parallel-compilation`
   features switched on, and the cache directory among the protected paths. Checked from
   JavaScript and Python, see [Guest languages](guest-languages.md#loading-add-ons).
7. *Done,* but for `session`. The provider looked up by name (`Models`, the `provider`
   plugin, a loop that looks its provider up on every request); `ShellKernel` out of the
   core into `corduroy-shell`; and `llm`, `secret`, `http` and `log-read`, with the
   `Models`, `Secrets` and `HttpClients` registries behind them. Checked from JavaScript and
   Python, see [Guest
   languages](guest-languages.md#reaching-out-llm-secret-http-and-log-read). *Still to do:*
   `session`, after general waits and signals; an HTTP client extension.
8. *Done.* Guest languages. The spike ran early and settled the WASI question (build
   without it); then, as phase three's first part: `corduroy-guest`, the crate every Rust
   add-on builds on; an SDK for JavaScript and TypeScript (`sdk/js`) and for Python
   (`sdk/python`), each generating a world from a capability list, routing logging, clocks
   and randomness to host calls and mapping exceptions to tool errors; the script host as a
   shipped component (`sdk/js/script-host`); and the same example add-on in both languages,
   built in CI and loaded by the tests. See
   [Guest languages](guest-languages.md#the-sdks-step-8).
9. Shipped add-ons. *Phase three, second part,* aiming at a version that can be tried out
   with a real model:
   - *Done:* the `corduroy` command (`crates/corduroy-cli`) and its agent file, the first
     form of grant files: one TOML file naming the model, the providers, kernels, secrets
     and add-ons with exactly what each is granted. The log and the agent file
     are protected paths, so no add-on can rewrite the record or its own grants. Providers
     come from `oi-kit-providers` (`crates/corduroy-providers`), the `http` capability
     sends through `crates/corduroy-http`. A gate's ask is answered at the terminal, or, with
     nobody there, waits in the log for `corduroy continue`.
   - *Done:* the add-ons that waited on nothing: `hints`, `todo`, `memory`, `recall`,
     `summarize`, `inspect`, `add-on-manager`, and `tree` in `pi-tools`, each a Rust guest
     of under 120 KB.
   - *Done:* MCP. A server over stdio is a long-lived process with pipes, which
     `Kernel::exec` cannot hold, so kernels gained `Kernel::spawn` (refused by default;
     `ShellKernel` starts the process in its directory and process group): the rule that
     processes start only through a kernel stays, and a sandboxed kernel sandboxes MCP
     servers too. `crates/corduroy-mcp` is an extension per server, stdio or streamable
     HTTP, registering its tools as `<server>__<tool>`; `[mcp.<name>]` in the agent file.
   - *Done:* compaction. The projection understands a `compaction` event and hides what it
     summarises from the model (`Session::for_model`), keeping it in the log and the
     conversation. `Compact`, before the prompt step, asks the plugin providing the
     `compaction` service whether a session is due and for a summary of what came before the
     cut (the current turn, or its last step); the `compact` add-on answers with a model of
     its own through `llm`.
   - *Done:* sub-agents. The general form of waits and signals (a tool call that waits
     for a named signal, in the log), child sessions started through the harness's
     `sessions` service, and the `subagents` add-on's `delegate`.

   Left for later: code mode (the bridge from a kernel back to the harness) and `read_image`
   (needs reading a file as bytes; tool results can carry an image).
10. *Done.* A review of the core before calling it stable, which found and fixed: events
    had no time; two plugins could share a name, and with it a state store; decision points
    were a closed list in the core; loop steps could be added only by the host, not by a
    plugin that can be unloaded; tool results were one string. With it, the extension
    tier: `[extensions]` in the agent file, and the command as a library so a binary can
    add kinds. See [Three tiers](#three-tiers-core-extensions-add-ons) and
    [What is stable](#what-is-stable).
11. *Done.* Three things the review left open. The conversation's shape is the core's
    `Message`, and the loop is the harness's own, with oi-kit kept behind the provider
    boundary. An add-on can ask which session it serves (the `session` capability), and
    `todo` keeps a list per session. A run can be stopped, at any point, and Ctrl-C in the
    `corduroy` command does it.
12. What [the record promises](#what-the-record-promises). *Done:* the read side of `Log`
    and paged reads that may fail, which the harness, the add-on host and the command
    read through; removing a session through the command (`corduroy sessions remove`),
    with its marker, and readers that tolerate what is gone (the JSON Lines store reads
    ids with gaps); `process/start`, what each process runs as; and `EventStream::replay`,
    which loads a log and re-executes nothing, renamed `EventStream::load`. *Still to do:*
    the folder store, as the second store the freeze waits on; then the live channel, a
    streaming method on `Provider`, output from a running tool and checkpoints, tried
    against a real provider before their shapes are fixed.
13. What [the core is made of](#what-the-core-is-made-of). *Done:* the one request and
    reply in the core, with usage that counts reasoning and the reason a model stopped;
    `Model` taking them, and a plugin's calls recording their usage and that reason; models
    named `<provider>/<model>` and the `serve` key gone; a model's description, from the
    provider and the agent file, read by the loop and by `compact`. *Still to do:* the
    general typed part; a cost on the usage, once its unit is decided; the `llm` interface
    carrying the whole request and reply and listing the models a grant reaches, once the
    form is (E8); the form of a question a tool puts to the person; a way for an extension
    to raise a signal and to start a session. Then the connected harness, the proof that
    calling and waiting is enough.
14. What is [safe by default](#what-is-safe-by-default). *Done:* every kernel starting from
    an empty environment. *Decided, not built:* a secret that lists the host names it may go
    to, in the core before the freeze (one form of it is a
    [prototype](prototypes.md#x1-a-secret-lists-the-host-names-it-may-go-to)); every
    credential through `Secrets`; masked credentials in the shell; the account-level place, holding the person's own agent
    file, their answers, the log and the compiled-code cache, and a name for it in the agent
    file's strings; a workspace's agent file accepted by its hash, and the fallback order of
    agent files; a test named for each of the six guarantees. *Done:* a shipped add-on's
    name resolved before anything a workspace holds; the confined kernel for Linux and
    macOS, given its files, host names and variables as an add-on is granted them, with its
    filter for host names; the default agent on that kernel, and a shell that cannot be
    confined not starting.
15. How [the add-on world grows](#how-the-add-on-world-grows). *Done:* a check of the
    world's version when an add-on is loaded, with a message naming the version it was
    built for, the add-on host's and what is missing; a
    [reference page](reference/script-host.md) for the script host's `host` object.
    *Decided, not built:* each capability's
    sentence read again before the freeze; the interfaces already known to be wanted (progress from
    a running tool, a tool call that waits for a signal) in the 1.0 world; the cases and
    open tails the shared types need, since none can be added within 1.x; a prefix for the
    service names the harness defines; a built add-on from each released world as a
    fixture every later add-on host loads.
    To check on the way: that an add-on importing no capability still says which world it
    was built for, in each guest language, and that the three toolchains accept a WIT in
    which a function says which version it arrived in.
16. What [an extension can reach](#what-an-extension-can-reach). *Built:* a `service`
    grant naming one method; `write` and `edit` refusing a file that changed since they
    last saw it, for what one instance has seen; `session/start` declared as a decision
    point; a session started with a loop, instructions, grants and a limit of turns, which
    its `session/start` holds and it keeps for life (`Setup`; `tests/setup.rs`); the current
    call carrying the grants, host calls checked against the add-on's and the session's, the
    tools offered being the session's, and a kernel saying whether it can hold a session,
    with one that cannot refused to it. *Decided, not built:* in the core before
    the freeze, a `Kernels` registry that does
    not lock a whole kernel; a session started with a model, and with limits of time, output
    and cost; the marker by which a child's instructions name the agent's own text;
    a shell for each session, confined to both; the `sessions` service raising a signal,
    starting a session and sending a message from anywhere, with signals named
    `<plugin>/<what>` and a message for a busy session queued in the log; the driver, and
    the command's three ways of running it; an instance of an add-on for each session;
    children of one message run together; the session's snapshot readable, a single tool
    call with its trail on `Run`, a context for a layer that is not the whole harness, and `Run` no longer
    handing out the harness; `write` and `edit` telling one session's reading from
    another's, which waits on the instance for each session.
17. How [people meet it](#how-people-meet-it). *Built:* `secret` on a provider entry, its
    value taken from `Secrets` for every request (beside `api_key_env`, which has not gone
    yet), and on an MCP entry, as its bearer token (beside `bearer_token_env`); a
    `[secrets.*]` entry picking its kind with `kind`; the keyring kind for macOS, Windows
    and Linux (`corduroy-keyring`), a part of the `Standard` that can be swapped, with no
    fallback where a machine has none; the command that puts a value into it without
    showing it (`corduroy secrets set`; `login` stays for what is signed in to), and the one
    that lists how every secret stands;
    `init` writing keyring entries where the machine has a keyring and environment entries
    where it has none; the `chatgpt` kind: a ChatGPT plan signed in to through the browser
    (`corduroy login`, `corduroy-chatgpt`), kept in the keyring or, where its entry says
    so, in the person's own directory; the keyring as what a `[secrets.*]` entry gets by
    saying nothing, with the environment only where it names a variable; `corduroy doctor`,
    which tries each credential, kernel and model; the agent with no file reading no key
    (it asks a model served on the machine, says so, and points to `init`). *Decided, not built:* the handle an
    extension drives through gaining an answer to an ask and a stop; provider kinds as
    kinds of the `Standard`, five of them promised and the
    library's other names marked as outside the promise; `api_key_env` going from a
    provider entry and `bearer_token_env` from an MCP entry, so that no agent file reads
    the environment without naming the variable (an `anthropic` or `openai` provider that
    names no secret still reads its own), and a missing key an
    error that names the line to add; oi-kit's shorthand that reads variables no longer
    offered; the
    folder store as the default once its proof has passed; a package (a folder with a
    manifest and a component or a script), its wants a request and the person's yes kept
    for the grants and not the code; an ask that lets the person give a package more than
    its loader holds; approved packages loaded by the host at start; the account-level
    place for promoted packages, the command that promotes one, and the order in which a
    name is looked for. Not in 1.0: the page in a browser, which is the first front end
    after the terminal.
18. [Who asks, who answers and who speaks](#who-asks-who-answers-and-who-speaks). *Decided,
    not built:* a request a gate asked about kept until a person answers, the host call told
    that a person was asked, and the answer applying the request and raising the ask's
    signal, in place of the prototype's ask that is made again; a tool call's result waiting
    where a host name was refused or a credential asked for; a bound an ask may state, which
    ends as a refusal; a `gate/answer` that says how far it reaches and an event that takes
    one back, with gates reading them and keeping no state for it; the account-level record
    of answers, each for one workspace or for every one, and the commands that list them,
    take one back and promote one; operator approval to add, change or remove a guard,
    and a command that takes one out;
    a plugin's and a loop's message recorded under their
    own source, a layer's included; `Role`, `Source` and `Verdict` closed on purpose; a
    loop's own tool call with its trail; every request shaped whichever loop asks (built), a shaper
    handed each message's source, and one that marks who spoke, on in the default agent.
19. [What a session runs on](#what-a-session-runs-on). *Built:* the native loop
    that asks an add-on's service for each step, and the set of actions it may answer with
    (`src/service_loop.rs`, `tests/service_loop.rs`, `tests/pair.rs`), with the loop's own
    calls and messages recorded as its plugin's. *Decided, not built:*
    a sentence from a loop on when it ends, and `session/start`'s request holding
    where a session starts, how it differs from its starter and how it ends; an add-on's
    instance let go when unused, under limits of the add-on host; registrations taken from
    the first `activate`; traps counted for the add-on and forgiven; an add-on's own tool
    calls leaving the whole trail; a host call with no scope refused; `write` and `edit`
    refusing a file they have not seen; a child started without holding its starter;
    `Kernel` taking `&self` and told when a session is over, with `Cell` and `Spawn` able to
    grow and a spawned process given a narrower reach; the add-on host's bound on a cell's
    time; budgets that nest, with depth among them; cost, in millionths of a currency, priced from the agent
    file where a provider states none. To spike: code in a kernel calling the agent's tools
    through the kernel.
20. The rest of this round. *Decided, not built:* in [what the record
    promises](#what-the-record-promises), one read from memory for one session in place of
    five, what a store hands over, and a store that may hand out ids; the connected harness
    as a client of the Agent Client Protocol ([What the freeze waits
    on](#what-the-freeze-waits-on)), and a package that asks for a connection; the
    [demonstration](#what-it-is-for), and the command that calls a loaded tool with no
    model.
21. The round of 2 December 2026. *Decided, not built:* a method on `Tool` with a default,
    by which a call is handed what it is served for; an add-on's call ended by the add-on
    host on a stop; what a guard remembers kept in `state`, so that an add-on may have a
    second instance for a session; a shaped request naming its steps and a hash, and kept
    whole where asked; an answer that was not applied, recorded; names under the plugin's
    name for topics, services and decision points, and a plugin refused a bare one the
    harness has not defined; the topics that are contract marked in the events reference;
    payload keys spelled with underscores; a prompt part that says where it belongs; a
    tool named under its plugin, the bare names written in the agent file and by `init`,
    and `replaces` gone.

## Open questions

What must be decided before 1.0 is gathered in
[Open questions before 1.0](open-questions.md), each as a question with a direction and no
answer. The list below is this record's own, older and broader: an entry that has to be
settled by 1.0 is there as well, and one that can wait is only here.

- **Grant files.** The `corduroy` agent file is the first form: one file naming the plugins
  of an agent and what each may do, as Goose's recipes and Cordis's `cordis.yml` do. Decided,
  not built: an add-on ships as a package whose manifest states what it wants, as a request
  (Zed's `extension.toml`, Tauri's capability files), and the person's answers say what it
  gets ([How people meet it](#how-people-meet-it)).
- **Scrubbing the log.** If the model does write a sensitive value into a tool call, the
  assistant message holding it is committed before any gate is asked, so neither a deny nor a
  rewrite keeps it out of the log. Decided: keeping it out is a store's work, a `Log` that
  wraps another, and the core has no filter of its own
  ([What the record promises](#what-the-record-promises)). Still open, and able to wait,
  since a store is an extension: what a shipped wrapper takes out and how it is told;
  and whether there are two views, the whole record kept where the agent's tools cannot
  read it and a filtered one that they can, which would give `log-read` less than the
  record without losing it.
- **Session tree.** Sessions are linear for now, with a parent link. Pi's sessions are a tree
  of entries, so one session can branch from any earlier point, which gives rewinding and a
  common starting point for several attempts. Because every event names its session and a
  session names its parent, branching can be added as "a new session whose parent is event N
  of another" without changing the log. A [spike](prototypes.md#x8-a-session-that-branches-from-another)
  bears that out, and found where a branch can and cannot begin.
- **Layers from plugins.** What takes part in a step is a native `Layer`, which extensions
  register in `Layers`. An add-on will not get an export for one: the
  exports are closed at six ([How the add-on world grows](#how-the-add-on-world-grows)). It
  says what a run's steps are through a service the harness asks at each step. Decided,
  not built ([What a session runs on](#what-a-session-runs-on)); a description a native
  step carries out was the other form, and is an add-on's to offer if it is wanted.
- **Delivery order across threads.** Commits are stored in one order, and each is
  delivered by the thread that made it, so two threads committing at once may deliver out
  of id order. Decided: one session's commits are heard in order, nothing is promised
  between two sessions', and there is no single delivery queue
  ([Events, gates and hooks](#events-gates-and-hooks)).
- **Progress from a running tool.** A tool can learn that its run is stopping, but cannot
  say how far it has got while it runs; its result comes when it returns. An event it
  emits is the way today. Decided, not built: output reported through the current call goes
  to the live channel and into checkpoints
  ([What the record promises](#what-the-record-promises)). Still open is how an add-on
  reaches it.
- **Providers of our own.** `corduroy-providers` still builds on oi-kit-providers, an
  alpha, for the HTTP side of each model's API. It is confined to that crate, behind the
  harness's `Provider`, so replacing it (with clients of our own for the two or three APIs
  that matter, or with another crate) touches nothing else. 1.0 may ship on it, once nothing
  of it shows in the agent file ([How people meet it](#how-people-meet-it)); when to replace
  it can wait.
- **Scopes below a service.** The `service` capability was scoped by service name, so a
  grant gave all of a service's methods. Decided and built: the resource is
  `service:method`, and a bare service name still means every method
  ([What an extension can reach](#what-an-extension-can-reach)).
- **Listeners and re-entry.** An event a native tool emits while an add-on's
  call is in progress is delivered at once, and a listener in that same add-on cannot be
  called (it is running), so it used to miss the event. Events add-ons raise themselves
  are queued and were unaffected. Decided and built: a per-add-on queue of undelivered
  events closes the gap
  ([Events, gates and hooks](#events-gates-and-hooks)).
- **Exports every guest must write.** Each export of the world is mandatory: the JavaScript
  and Python toolchains refuse to build an add-on without `gate`, and Rust's bindings will
  not compile. For Rust, `corduroy-guest` supplies a default for every export but `activate`
  (a gate that is asked anyway denies); the JavaScript and Python SDKs do the same. Decided:
  it stays so, and no export is added in 1.x. An add-on host that tolerates a missing export
  could come later without breaking a built add-on ([How the add-on world
  grows](#how-the-add-on-world-grows)).
- **Blocking.** Tool calls run on blocking threads, but event listeners run inline on the
  thread that emitted, including inside the async loop. Decided: it stays so, and a
  listener with slow work hands it on ([Events, gates and hooks](#events-gates-and-hooks)).
- **Durable loads.** Add-ons loaded by an add-on are not reloaded after a restart unless
  their loader does it. Decided, not built: the host loads again each package the person
  approved, from their answers ([How people meet it](#how-people-meet-it)). A bare component
  loaded through `add-ons` still lasts only as long as its loader.
- **Approving a load.** `add-on/load` cannot ask a person yet; see Automations. Decided,
  not built: an ask at any declared point waits for a person
  ([Events, gates and hooks](#events-gates-and-hooks)).
- **Shipping precompiled add-ons.** wasmtime's cache removes the cost of every load but the
  first on a machine. Removing that one too means distributing compiled code, which is read
  back with the `unsafe` `Component::deserialize`. Not needed now; if it ever is, that is the
  place for one documented exception in a crate of its own.
