# What the core constrains, and what leaves it

The second review of the core (20 December 2026), after [Simplifying the
core](core-axes.md). The first pass sorted the core's parts into primitives, shared nouns
and plugins. This one asks a narrower question: **which guarantees does the core make that
no plugin could make for itself?** Those guarantees are what make corduroy a harness rather
than a framework. Anything that only *uses* them can leave the core, and most of it can
leave the loop as well.

It is a proposal. Nothing here is decided but move 5, which builds what was already
decided. [To decide](#to-decide) lists the choices, and each move says what it would change.

**Where it stands** (21 December 2026):

| Move | State |
| --- | --- |
| 1. The add-on contract to `corduroy-add-on` | proposed, not started |
| 2. The capability backends out of the core | proposed, not started; its home is to choose |
| 3. The current call's prototypes into the loop | dropped on trying: they stay in the core |
| 4. Asking a person leaves `Gates` | proposed; C15 is decided, not built |
| 5. One way to read the stream | built: `read` and `read_where` only, and `depth` |
| The eight constraints, the step-layer merge, kinds only, background calls | proposed, not started |

## The core is a constitution, not a toolbox

The core should be the smallest set of rules that two plugins, written apart, can count on
when they meet in one harness. It should not be where abilities come from. An ability (a
shell, a model API, the WebAssembly sandbox, compaction) is something a plugin brings. The
core's job is to see that whatever a plugin brings stays reversible, recorded, attributed,
decided, granted, stoppable and resumable.

That gives a test sharper than the four in [Simplifying the core](core-axes.md#what-earns-a-place-in-the-core):

> A part belongs in the core only if removing it would let some plugin break a guarantee
> below for every other plugin. A part that is only a common shape, where no guarantee
> depends on it, belongs in the crate of whoever consumes it.

The shared nouns (`Message`, `ToolSpec`, `ModelRequest`) still pass. Every guarantee about
a tool call or a model call is written in their terms. The capability backends and the
add-on contract do not pass. They are agreements between *some* plugins, and a harness
with no add-on host never meets them.

## The eight constraints

These are what the core and the loop promise together, whichever loop, store, model or
add-on host is plugged in. Each is held by one mechanism, and that mechanism is the reason
its part stays in the core.

| # | Constraint | Held by | Holds when |
| --- | --- | --- | --- |
| 1 | **Reversible.** Whatever a plugin contributes is an effect of that plugin, and unloading the plugin undoes it. A name has one owner. | the plugin tree, `Registry` | nothing a plugin did outlives it, and no second plugin takes a name already held |
| 2 | **Recorded before seen.** Whatever happens is committed to the log, as one atomic batch per step, before any listener, plugin or model sees it. The record is the state. | `EventStream`, `Log` | the session, the conversation, waits and how a run ended are all projections of the log |
| 3 | **Attributed.** Every event names its source, a plugin or the harness. Events of a run name the run's session, and whatever serves a session knows which session it serves. | `Source`, `SessionId`, `call::Current` | there is no anonymous effect, and no effect leaks into another session |
| 4 | **Decided before done.** At a declared point the gates are asked before the thing happens. The strictest verdict wins and is recorded first. An undeclared point is denied, and so is a gate that cannot answer. | `Gates`, `Verdict` | nothing at a point happens unasked, and the record shows who allowed it |
| 5 | **Granted reach.** Code the host did not compile in reaches only what it was granted. A grant passed on can only narrow. | `Scope`, `Grants` | a load, a child session or a secret's host names stay `within` what granted them |
| 6 | **Call and wait, and a long wait lives in the log.** Everything a plugin contributes is called and returns. Work that outlasts the call is a named wait in the log, and a signal ends it, so the wait survives a restart. | `call::wait_for`, signals | no plugin needs its own executor to take part, and a crash loses no wait |
| 7 | **Stoppable and bounded.** A run can always be stopped, and whatever serves it can see the stop. The run's limits (turns, time, tokens) are the harness's, outside any loop. | `call::stopping`, the driver | no loop, tool or model holds a run past a stop or a limit |
| 8 | **Ordered per session.** A session's commits are totally ordered. Each tool call's trail (`tool/call`, `tool/start`, `tool/result`) is ordered, and a step's results reach the model in the order the model asked. | the journal, `PluginTools` | a session can be read back, resumed and replayed the same way whatever ran |

Constraints 1 to 6 are the core crate's. Constraints 7 and 8 are the loop's (`Harness`,
`Run`, the journal). The loop's side is the small part of `corduroy-harness` that
[G35](open-questions.md#g35-which-of-the-loops-parts-leave-it-for-a-plugin) means to keep:
the driver, the journal and its projection, each call's trail, waits, the stop, the limits
and the record of how a run ended.

Everything else is a plugin that uses these eight.

### Constraint 8 replaces "one thing at a time"

`CLAUDE.md` says that inside a session one thing happens at a time: "one run, one step,
one tool call". G25 decided otherwise for tool calls: "whether calls run in order or
together is a loop's choice or a tool's", and `x-together` runs a step's read-only calls
side by side. The two disagree. The rule worth keeping is about the **record**, not about
the work: one run and one step at a time, commits totally ordered, and each call's trail
whole and in order. Calls inside one step may overlap. Constraint 8 says exactly this. If it
is adopted, the line in `CLAUDE.md` and in [Design](design.md#what-an-extension-can-reach)
changes to match it.

## Tool calls: serial, parallel, deferred, background

The core needs no asynchronous tool trait for any of these four. Each is a choice of the
loop, or of the tool, over constraints 6 and 8.

| Form | What happens | Where it stands | Built from |
| --- | --- | --- | --- |
| **Serial** | the step's calls run one after another, in the model's order | built: `StandardLoop` | `Run::call_tools` |
| **Parallel in a step** | the calls of one step overlap; the step ends when all have returned; results go to the model in its order | prototype: `x-together` (X31), read-only calls only | `Run::call_tool`, `Run::record_results` |
| **Deferred** | the call says that a signal will bring its result. The run waits in the log until the signal comes, then the model sees the result. | built: `call::wait_for`, errands (`Harness::carry_out`, `signal_done`) | constraint 6 |
| **Background** | the call returns at once with a handle ("started job 7"). The model goes on, and the job's end reaches it later as a message. | not built | an errand that is ended by `Outside::say` / the `sessions` service's `say` (with `Queueing`) instead of a signal |

"Asynchronous" in the sense of starting and finishing at different times is the
**background** form. It needs no change to the core. A provider requires every tool call
to have its result before the next assistant message, so the call must return something at
once. What finishes later is a new message to the session, and messages from outside are
already decided (`Outside::say_once`, `message/waiting`, `Queueing`). What is missing is a
small plugin of the standard set that runs the job, keeps its handle per session, and says
its end. A `jobs` tool pair (`start`, `status`) on top of errands would do it.

Two things should be decided with it. Neither changes the core:

- `Run::call_tool` and `Run::record_results` move from prototype to decided, since the
  parallel form needs them and they are only `call_tools` split in two.
- A tool says it may run beside another (`ToolSpec::read_only`, or a word of its own).
  This is the G25 item still open, and it is an addition to `ToolSpec` whenever it comes.

## What leaves the core

Ordered by how much each move shrinks the contract that will be frozen, and how little it
breaks. "Lines" counts non-test code.

### 1. The add-on contract becomes `corduroy-add-on` (about 570 lines)

`corduroy_core::add_on` holds what every add-on host keeps: the sixteen capability names,
`UNGRANTED`, `LENT`, `DECIDED_BY`, tool naming (`__`, `full_name`, `tool_name`),
`narrowed`, the add-on and `state/*` topics, the protected paths, `bounded`, and
`AddOnHost`, `Load` and `Loaded`. Design kept it in the core because none of it needs a
dependency, and so that "a build with no add-on host carries it as it carries the
`add-on/load` point".

That reason no longer holds up:

- A harness built from scratch with no add-on host (X10, `corduroy-web` without its
  `AddOnHost`) never meets the contract, yet it is in the core it builds on.
- Two of the core's three decision points are asked only by the WebAssembly add-on host.
  `add-on/load` is asked in `corduroy-wasm/src/add_on/host.rs`, and `tool/name` in
  `corduroy-wasm/src/add_on/naming.rs`. Nothing in the loop asks either of them. Only
  `tool/call` is the core's own.
- The capability list is the part of the core most likely to grow, and growth is what a
  frozen contract resists most.

The move: a new crate, `no_std`, with no dependency but `corduroy-core`. Every add-on host
(`corduroy-wasm`, `corduroy-js`) and `corduroy-conformance` depend on it, and `web/`'s
add-on host keeps the same contract in JavaScript.
The add-on host declares `add-on/load` and `tool/name` when it is applied, as any extension
declares its points (`Gates::declare`). `corduroy_core::POINTS` becomes `[TOOL_CALL]`. The
WIT world, the agent file and the log do not change. Topic names stay the same, so old logs
read as before.

What the core keeps of it: `Scope`, `Grants` and `Pattern`. Constraint 5 is wider than
add-ons. It already holds child sessions (`sessions:start`), secrets' host names
(`secret::to_hosts`) and the `within` rule.

### 2. The capability backends leave the core (about 440 lines)

The kinds were closed at seven, in two groups. The **harness kinds** (tools, prompt parts,
gates, services) are consumed by the loop. The **capability backends** (kernels, secrets,
HTTP clients) are consumed by the add-on host's capabilities and by a few extensions:
`corduroy-mcp` spawns through `Kernels`, and the providers read `Secrets`. The loop itself
consumes none of the three. `Harness` only creates their registries and provides them
(`src/harness.rs`: the `kernels`, `secrets` and `http` fields and accessors).

They pass the old *agreement* test, because extensions do have to agree on them. They fail
the new one: no guarantee for every plugin depends on them. Two homes are possible:

- **(a)** with the add-on contract in `corduroy-add-on`, since `LENT` is the list of exactly
  these. But then `corduroy-providers` would depend on an add-on crate for `Secrets`, which
  reads wrong.
- **(b)** a crate of their own, `corduroy-reach` (kernels, secrets, HTTP clients:
  what a plugin uses to reach outside the harness). The rules that come with them go there
  too: no redirects, `may_go`, an empty environment for a kernel. `corduroy-add-on` depends
  on it for `LENT`. *Recommended.*

Either way the harness stops making these registries. A plugin of the standard set provides
them, one plugin per registry, so a harness that does not want kernels has none. The loop
then has no `std`-only field left in `Harness`.

`Model` stays in the core. The loop asks it on every request (constraint 7 bounds it), so it
is a harness noun, not only a backend.

### 3. The current call's prototypes stay (found on trying, 20 December 2026)

The current call was closed on 7 December: the session, the call, the waits, the stop and
the bound, with everything more lent through `Serve::lend`, "whose contents the core gives
no meaning". Two prototypes still sit in `call.rs` as named functions: `Progress`,
`call::progress` and `Serve::progress` (X33), and `call::on_stop`, `call::stop` and `OnStop`
(X32). The proposal was to move both into the loop.

That does not hold. On each side of these two there is a crate written against the core
alone. The side that reports is `corduroy-shell`, which tells progress line by line, and
`corduroy-mcp`, which is told of a stop while it waits on a server. The side that runs the
call is the loop. A value lent through `lend` is found by its type, so the type has to live
in a crate both sides depend on, and that crate is the core. They pass the *agreement* test
for the same reason `Message` does.

What `lend` was meant to buy, they already have. Progress is a lent value, and no frame of
the current call holds a field for it. What is left in the core is the agreement itself:
one trait and one function for progress, and one function and one guard for a stop. One
thing could still be made smaller. `on_stop` keeps a table for the whole process, keyed by
the address of the stop flag, and anything that sets a flag must call `call::stop`, or the
work waiting on the stop is never told. If the flag were a type of the core that holds its
own notifications, the table would go, and a stop that tells nobody could not be written.
That changes `Serve::stopped_by` and is a decision for X32, not a move.

### 4. Asking a person leaves `Gates` (C15, already decided; about 60 lines in the core)

`Gates` holds a third thing besides gates and points: `Asks`, `Asked`,
`answered_through` and `settle`. That is where an ask is put to a person outside a tool
call. Its only callers are the add-on host's two points, and core-axes.md already says it
"leaves when the decided form (C15, a request that waits) is built".

The form follows from constraint 6. **An ask is a wait for a signal.** A verdict of `ask`
at any point makes the caller wait for the signal `ask/<id>`, a name of the harness's own. Answering it (`Harness::answer`,
`Outside::answer`) raises that signal, with `Brought::Ok` for allowed and `Brought::Failed`
for refused. A tool call already waits this way. A load or a name move waits the same way
in the add-on host, which is a wait inside an add-on's call and therefore bounded
(`nested_wait`). After that, `Gates` is two registries and `decide`. Asks, signals, errands
and a child's end are then one mechanism.

### 5. Reading the stream: one way (built, 20 and 21 December 2026)

`EventStream` had eight ways to read. `read` and `read_where` were complete: they asked the
store for whatever the stream did not hold. `after`, `matching` and `session` answered from
memory alone and could not fail. With a store that hands the stream only part of the log,
as the folder store does (X11), those three gave a short answer and said nothing about it.
The loop read the gate's answers that way (`Journal::refused_saying`), so the words a person
gave in refusing a call were lost when the run was taken on by another process.
`tests/gates.rs` now holds that case down
(`what_a_person_said_in_refusing_reaches_the_model_after_a_restart`).

This builds part of what was decided on 28 November ([What the record
promises](design.md#what-the-record-promises)), which this review had missed: the reads
from memory that span the log go, and one read of a session's events stays, saying when the
session is not held.

- *Built:* `after`, `matching`, `session`, `events`, `get`, `len` and `is_empty` are gone.
  Looking for events is `read(&Query)`, or `read_where` with a filter, with `Query::all()`
  for no limit. Both read the store as well as memory, and both can fail. The one read
  that cannot fail is `depth` (an event's causes, which are recent).
- *What moved with it:* `events` had some two hundred callers among the log's writers, the
  conformance checks and the tests; they read through `read(&Query::all())`, and a test
  that looked at what the stream holds in memory says what a read returns instead. The
  command's own reads (`moved`, `branch`) and the page's return an error, or show that the
  log cannot be read, where they used to show less. `corduroy-web`'s `Agent.events` can
  fail with an error.
- *Not built:* what the decision asks besides, memory by whole session, and `session` back
  once the stream holds a session whole or not at all.

### What stays, and why

| Part | Constraint | Why it cannot leave |
| --- | --- | --- |
| `App`, `Context`, `Plugin`, `Requests`, `Registry` | 1 | the only way an effect is reverted, and a name kept to one owner |
| `EventStream`, `Log`, `Event`, `Draft`, `Source`, `SessionId` | 2, 3 | commit-then-deliver is enforced where every effect passes |
| `call` (`Current`, `Serve`, `wait_for`, `stopping`, `budget`, `lend`) | 3, 6, 7 | how a plugin learns its session, waits in the log and sees a stop, without a runtime |
| `Gates`, `Gate`, `Verdict`, `Decision`, `TOOL_CALL` | 4 | strictest-wins, recorded first, undeclared is denied |
| `Scope`, `Grants`, `Pattern` | 5 | `within` is how authority narrows anywhere |
| `Message`, `Part`, `ToolCall`, `ToolResult` | 2, 8 | the conversation is a projection of these |
| `Tool`, `ToolSpec`, `ToolOutput`, `Content`, `Failure`, `Returned`, `result_payload` | 4, 6, 8 | the gated, trailed, resumable call; `replay_safe` is what resuming trusts |
| `Model`, `Models`, `ModelRequest`, `ModelReply`, `Usage`, `ModelInfo` | 7 | one model call, asked by name, bounded by the run |
| `PromptPart`, `Prompts` | (shared noun) | an add-on export; see [the shaper merge](#what-the-loop-should-merge) |
| `Service`, `Services`, `SERVICE_CALL` | 3 | the one calling convention between plugins, recorded with its caller |
| `sync::Lock`, `json` | none | plumbing for `no_std`; not a contract |

After moves 1, 2 and 4 the core is about 4,850 lines of code instead of 5,900. More to the
point, its frozen surface loses one module of sixteen capability names, three backend
traits, two decision points and an ask mechanism. What is left is the eight
constraints and the nouns they are written in.

### Considered and kept apart

- **Tool and service.** Both are a call by name with JSON in and something back. But a tool
  call is gated, trailed and resumable (constraints 4, 6 and 8), and a service call is only
  recorded. Merging them would either weaken the tool or burden every service. They stay
  two kinds.
- **Prompt part and shaper.** A shaper is the general form: it changes the whole request,
  and a prompt part only adds to the system prompt. But a prompt part is an add-on export,
  and the exports close at six. The prompt part stays in the core as the narrow form an
  add-on can give. The shaper stays in the loop.
- **Kernel and tool.** A kernel keeps state between calls and starts every process. A tool
  is what the model sees. The shell tool is built over a kernel. They stay apart, with the
  kernel in `corduroy-reach`.

## What the loop should merge

The loop is where most of the surface is: `corduroy-harness` has about 11,800 lines. G35
lists the parts that can leave it. Three merges make those moves cheap. Each is a case of
two names for one thing.

| Merge | Today | One concept |
| --- | --- | --- |
| **Step layers** | `Operation` (returns effects), `Shaper` (returns a changed request), `Loop::take` (takes part of what is `Due`) | One read-only layer that looks at the session and what is `Due`, and returns what to record, a changed `Due`, or nothing. `CompactOperation`, `PromptOrder` and `GateOperation` are then layers of the standard set, and G35's privileged access becomes what `Due` hands a layer (a safe cut point, the named prompt parts). Listed in core-axes.md as not built. |
| **Waits** | gate asks (`LogAsks`, `Harness::answer`), signals (`Harness::signal`), errands (`carry_out`, `signal_done`), a child's end | One wait in the log for a named signal, with `Brought` as its outcome. `answer` is `signal` with an allow or a refusal (move 4). |
| **Driving from outside** | `Outside` (extensions) and the `sessions` service (add-ons) | Already merged: one interface with two bindings. It stays the model for the other two. |

Once the step-layer merge is built, these leave the loop for plugins of the standard set
(G35's direction): compaction, the prompt order, the checkpoints of what a model writes and
what a tool reports (`hearing`, `tool_progress`), and `ScriptedProvider`, which goes to a
test-support crate.

## A standard set that is only kinds

The `Standard` swaps parts today, but its parts have ten different shapes. There are kinds
(`Extensions`), the defaults, three closures for the log, and maps of `SignIn`, `Keep` and
`State`. Then there is a keyring and a map of add-on host makers. Providers are not a kind
at all ("provider kinds are to join them"). Swapping a part means knowing which of the ten
it is.

The proposal is that **every part of the standard set is a kind, and a `Standard` is a set
of kinds and the names every agent gets.**

| Today | As a kind |
| --- | --- |
| `[providers.*]`, built in `agent.rs` | `provider-<kind>` (`anthropic`, `openai`, `ollama`, ...) |
| the log as three closures (`with_log`, `with_reading`, `with_removal`) | `store-jsonl`, `store-folder` (the folder store's switch becomes a kind) |
| `SignIn`, `Keep` and `State` maps beside the secret kinds | carried by the secret kind that needs them: a kind is a build function plus optional `sign_in`, `keep`, `state` |
| `add_on_hosts` map | `add-on-host-wasm`, `add-on-host-js` |
| the three backend registries the harness makes | `registry-kernels`, `registry-secrets`, `registry-http`, in the defaults |
| loop parts in `corduroy-harness` (after the merge) | `compaction`, `prompt-order`, `checkpoints`, all in the defaults |

`Standard::new()` is then `Kinds::builtin()` with a list of defaults, and a command for
another kind of machine swaps any part with one call, `with_kind` or `without_kind`. A
harness from scratch (bring your own everything) is
`Standard::none().with_kind(...)`, or no `Standard` at all, only the core and the loop.
`corduroy-experimental`'s `x-` kinds are already of this shape, which shows that it works.

## To decide

1. **Adopt the eight constraints** as the core's stated contract: a section in
   [Design](design.md#the-core-boundary) replacing the three-point list, and constraint 8 in
   place of "one tool call at a time" in `CLAUDE.md`.
2. **Move 1**: the add-on contract to `corduroy-add-on`, with `add-on/load` and `tool/name`
   declared by the add-on host. This reverses "Not a crate of its own" in Design.
3. **Move 2**: the backends to (b) `corduroy-reach` or (a) `corduroy-add-on`, and the harness
   stops making their registries.
4. **Move 3**: none, since both prototypes are agreements between crates written against the core
   alone. Whether the stop flag becomes a type of the core that tells its own listeners is
   for X32.
5. **Move 4**: build C15 as a wait for a signal, and delete `Asks` from `Gates`.
6. **Move 5**: one `read(&Query)`. Built; memory by whole session is what is left of the
   decision it builds.
7. **The step-layer merge**, then G35's moves out of the loop.
8. **The standard set as kinds only**, providers and the log store first.
9. **Background tool calls** as a plugin over errands and `say`, and `Run::call_tool` /
   `record_results` as decided.

Move 5 is built (above). Move 1 touches the least of the rest and says the most. Move 2 waits on the
choice of its home. Move 4 and the step-layer merge are the real design work.
