# Simplifying the core: atoms, axes and the matrix

A review of what the core and the loop are made of (7 December 2026): which parts must be
in the core, which are built from others, and, for each kind and each thing that happens at
run time, which of the core's guarantees holds. It is kept here beside
[Prototypes](prototypes.md) so that a new part arrives with its row filled in. What it led to
being decided is written where it belongs in [Design](design.md), each marked *decided 7
December 2026*; this page keeps the method, the matrix and what is still to do. The second review,
[What the core constrains](core-constraints.md), follows from it.

## What earns a place in the core

A part belongs in the core when every plugin must speak it to work alongside the others.
Four tests; the first three are [the core boundary](design.md#the-core-boundary), the
fourth is this review's.

| Test | Passes when | Example |
| --- | --- | --- |
| Choke point | The trusted base consumes it on a path every effect passes through | the log, the capability check, `tool/call` |
| Agreement | Two plugins written apart must agree on it to cooperate | `Message`, `SessionId`, event shape, the service calling convention |
| Harness noun | Every harness has it, and every plugin author meets it on day one | tool, model call, session, run, asking the person |
| Not cheaply derived | Building it from the rest is long, or easy to get wrong in a way that breaks a guarantee for everyone | a tool call's trail, which `continue_run` relies on |

Each part gets a verdict: a *primitive* (nothing else can express it), a *shared noun*
(derivable, kept as the common interface), a *plugin* (can leave), or a *merge* (one
concept on two paths).

## The axes

Each of the core's mechanisms is a guarantee, and every kind and every action is a row that
should honour it. A blank cell is either a gap or a promise not made, and either way it is
written down.

| Axis | Given by | Holds when |
| --- | --- | --- |
| Reversible | the plugin tree | Unloading the plugin undoes it, leaving nothing behind |
| Recorded | the event stream | It leaves events in the log before anyone acts on it |
| Session-aware | the current call | It knows which session it serves |
| Session-isolated | the current call, sessions | Two sessions using it cannot see or disturb each other's state |
| Reach granted | capabilities | An add-on's use of it is checked against a scope |
| Contribution granted | capabilities | An add-on registering one is checked against a grant |
| Gated | decision points | A declared point is asked before it happens |
| Stoppable | the current call | A stop reaches it: ends it (exact) or tells it (best effort) |
| Bounded | `call::budget`, the run's `Budget`, `add_on::bounded` | A limit of time, turns, tokens or fuel holds it |
| Durable | the event stream, sessions | A wait or a result survives a restart |
| Parity | the add-on contract, `Reach` | An extension and an add-on reach it the same way, with the same guarantees |

## The matrix

Key: ✓ holds · ◐ partly, or best effort · ✗ does not · \~ only with a prototype switched on ·
– does not apply · *rule* not promised, by a rule written in [Design](design.md). Gap
numbers (#n) are rows of [What is missing](prototypes.md#what-is-missing); letters and
digits are [open questions](open-questions.md).

**What a plugin contributes.** Every kind is reversible: the plugin tree is the one fully
orthogonal mechanism.

| Contribution | Add-on can contribute | Contribution granted | Session-isolated | Gaps |
| --- | --- | --- | --- | --- |
| Tool | ✓ `call-tool` | – named `<add-on>__<tool>`; a bare name only by `[tools]` | ◐ one add-on instance serves all sessions | B26, F6 |
| Prompt part | ✓ `prompt-part` | ✗ | ◐ rendered per session | D14, B10 |
| Gate | ✓ `gate` | ✗ (\~ X39 `guards`) | – told the session | #34, #19, #26 |
| Service | ✓ `handle-call` | ✗ its name is not granted | ◐ | D14, E18 |
| Event listener | ✓ `on-event` | ✗ (\~ X37 `hearing`) | ✗ hears every session | D13 |
| Model | ✗ | – | – | |
| Kernel | ✗ | – | ✗ one state for all sessions | #33 |
| Secret | ✗ | – | – | |
| HTTP client (add-on contract, not a kind) | ✗ | – | – | |
| Loop, operation, shaper | ✗ decided, not built | – | ✓ | E18, G5 |

**What happens at run time.**

| Action | Recorded | Session | Reach granted | Gated | Stoppable | Bounded | Durable | Parity | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| The model's tool call | ✓ | ◐ | ✗ no session grants yet | ✓ | ◐ polled | \~ X13 | ✓ | ✓ | #1, #33 |
| An add-on's tool call (`tools`) | ✓ | ◐ | ✓ | ✓ ask = deny | ◐ | ◐ fuel | ✗ | ✓ `Reach` | G31 |
| An extension's tool call inside a tool | ✓ through `Reach`; ✗ on the registry | ◐ | – | ✓ through `Reach` | ◐ | ✗ | ✗ | ✓ through `Reach` | #30, B30 |
| A service call | ✓ `service/call`, both paths | ◐ | ✓ `service:method` | *rule* | ◐ | ◐ `nested_wait` | ✗ | ✓ through `Reach` | D14, E18 |
| A plugin's model call (`llm`) | ✓ both paths | ◐ | ✓ by model | *rule* | ◐ | ◐ outside the run's budgets | ✗ | ✓ through `Reach` | G17 |
| The loop's model call | ✓ | ✓ | ✗ | *rule* | ✓ | ✓ | ✓ | ✓ one registry | G11 |
| A kernel cell | ✗ | ✗ | ✓ by kernel | *rule* | ✓ exact | ✓ timeout | ✗ | ◐ extensions unscoped | #33, B6 |
| A process spawned | ✗ | – | ◐ the kernel's confinement | *rule* | ✓ kill | ✗ | ✗ | ✗ extensions only | #20, P5 |
| An HTTP request | ✓ no bodies | ◐ | ✓ host names, `may_go` | *rule* | ◐ | ✓ `outbound_wait` | ✗ | ◐ extensions unrecorded | B8, B9 |
| A secret revealed | ◐ name only | – | ✓ `secret`, `may_go` | *rule* | – | – | – | ◐ a handle, or the value | B9, E5 |
| An event emitted | ✓ | ✓ | ◐ add-ons by topic, extensions any | – | – | ✗ | ✓ | ◐ | C8, B16 |
| An event heard | – | ✗ | \~ X37 | – | – | ◐ bounded queue | ✗ | ◐ thread vs queue | D13, F6 |
| An add-on loaded | ✓ | ✗ | ✓ `add-ons`, `within` | ✓ ask = refused (\~ X9) | – | ◐ depth only by a gate | ✗ | ◐ | E16, F9, #34 to #37 |
| A child session started | ✓ | ◐ the child is its parent again | ✓ `sessions:start` | ✓ ask = deny | ✓ downward | ◐ `MAX_DEPTH`, budgets do not nest | ✓ | ◐ | #5, G27 |
| A step (operation or loop) | ✓ one commit | ✓ | – | – | ✓ between steps | ✗ | ✓ | ✗ | #31, #32 |
| A wait for a signal | ✓ with what it brought | ✓ | ✓ own name only | *rule* | ✓ | ✗ by design | ◐ early signal dropped | ✓ `sessions` `wait`, `signal` | #16, #28, E6 |
| A message from outside | ✓ once per id | ✓ | ✓ `sessions:say` | *rule* | ✓ | – | ✓ | ✓ `sessions` `say` | #4, #17 |
| An ask put to the person | ✓ | ✓ | – | – | ✓ | – | ◐ `tool/call` only (\~ X9) | ✗ | #26, #27, C15 |

*rule* in the Gated column is [what gates guard, and what scopes
guard](design.md#events-gates-and-hooks): gates are asked before tool calls, loads, name
moves and session starts, and a fixed scope holds the rest. A point for any of them can be
declared after the freeze, as an addition.

## What derives from what

Six primitives are enough to build the rest: the plugin tree, the event stream, the
capability and its scope, the verdict lattice with its declared points, the service
calling convention, and the current call. The shared nouns (registry, message, tool, prompt
part, session, loop) are typed shapes over them; the capability backends (model, kernel,
secret) are choke points the add-on host's capabilities pass through; and each harness
feature is a composition of two to four of them.

## The verdicts, and where each stands

| Part | Verdict | Where it stands |
| --- | --- | --- |
| Plugin tree, event stream, capability and scope, verdict lattice and gate, service | Primitive | Kept |
| Current call | Primitive, closed | Built: the session, the call, the waits, the stop and the result's bound; anything more is lent (`Serve::lend`); `Tool::call_served` hands it over as a value ([Design](design.md#what-the-core-is-made-of)) |
| Registry, message, tool, prompt part, session, loop | Shared noun | Kept |
| The eight kinds | Split | Built: four harness kinds and three capability backends; the HTTP client under the add-on contract ([Design](design.md#what-the-core-is-made-of)) |
| Model and provider | Merge | Built: one registry, `Models`; the loop asks a provider it made an entry of natively, and any other entry through an adapter (#10 closed) |
| The trusted path and the sandboxed one | One record | Built for tool, model and service calls (`Reach`); the add-on host records `service/call` too. Not yet: HTTP and kernel cells through `Reach` |
| The gate axis | Rule | Written: [Events, gates and hooks](design.md#events-gates-and-hooks) |
| `Outside` and the sessions service | Merge | Built: one interface with two bindings, `Outside` for extensions and the `sessions` service for add-ons (`wait`, `signal`, `waits`, `say` beside `start`), done by the same code; answering a gate and stopping a run stay `Outside`'s ([Design](design.md#what-an-extension-can-reach)) |
| Operation, shaper and `Loop::take` | Merge | A prototype, [X45](prototypes.md#x45-one-layer-in-place-of-three): one layer, asked at each point of the step. `Loop::take` is gone; the other two stay until it is decided |
| `Compact`, compaction's step | Plugin | Nothing private left: a layer the harness registers, which can move to the standard set once the layer is decided |
| `Asks` in `gate.rs` | Leaves the frozen core | Not moved: the WebAssembly add-on host, which depends on the core alone, is one of its callers, so it leaves when the decided form (C15, a request that waits) is built |

## What the matrix found that was not written down

| Finding | Cells | Where it stands |
| --- | --- | --- |
| A service call left no record; only a refusal was logged | Service call × Recorded | Built: `service/call`, from both paths, without payload or answer |
| A kernel cell or spawned process leaves no record of its own | Kernel cell, process × Recorded | Open: record each cell with a hash of its code, not its output |
| Gates see only tool calls and changes to the tree | Gated column | Decided: the rule is written, and a point can be added after the freeze |
| The trusted path recorded less than the sandboxed one | Parity | Built for tools, models and services through `Reach`; HTTP and kernels open |
| No shared type for a session's start, a signal's outcome, a run's limits, or a decision point's request | Child session × Session, Bounded; wait × Durable | Built for the signal: `Brought` (ok, failed, lost), an error result when not ok. Open: a session spec, nesting limits, typed requests per point (D2) |
| Recording from inside a listener waited for itself | Signal, message × Parity | Built: `corduroy_core::listening`, and both bindings refuse there |

## Keeping it current

- Each ✗ cell points at an `as_it_stands_` test or a rule in Design that says it is not
  promised.
- `tests/composition.rs` grows along it: one test per row and axis, so a new part arrives
  with its row filled in.
- A new part goes through the reduction test: if it can be built from the rows above, it is
  a plugin unless it passes the shared-noun test.
