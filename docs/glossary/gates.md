# Glossary: gates, asks and answers

Part of the [glossary](../../GLOSSARY.md). The words for deciding whether something may
happen, and for a person's part in it. *Gate* is in the [top-level
file](../../GLOSSARY.md#what-plugins-contribute).

## Asking the gates

### hook

What other harnesses call a hook is two different things here, and the word is not used for
either. Reacting to what happened is an [event](../../GLOSSARY.md#the-log) and a
subscription: the emitter gets nothing back. Deciding whether something may happen is a
[gate](../../GLOSSARY.md#what-plugins-contribute). Events never return values.

### decision point

A named place where the gates are asked: `tool/call`, `add-on/load` and `tool/name` (the
core's), `session/start` (the loop's), and any an extension
[declares](#declare). *Point* for short. Asking at a point nobody
declared is denied.

- A point shares its name with the topic of the event that records the thing happening.
  They are different: the point is the question, the event is the record.

### declare

To bring a decision point into being (`Gates::declare`, an effect like any other, with a
description of the request sent there). The core declares `tool/call`, `add-on/load` and
`tool/name`,
the loop declares `session/start`, and an extension declares the points it asks at. A point
nobody declared does not exist: asking at one is denied, and an add-on that lists one is
refused at activation.

### request (to a gate)

The JSON text the gates are handed at a decision point, describing what is about to
happen. At `tool/call` it is `{"session", "id", "tool", "input", "read-only", "caller"}`.

- **Not** a [model request](models.md#model-request), which lists the other things called
  a request.

### caller

Who is making a tool call, as a gate is told and a `gate/decision` records: `agent` for the
model's calls, `plugin:<name>` for a call an add-on makes through the `tools` capability. It
lets a policy treat add-ons differently from the model.

- A service is also told its *caller*: the name of the plugin that called it.

### verdict

A gate's answer: `allow`, `ask` or `deny`. The set is closed. An `ask` and a `deny` carry a
reason. The strictest of all gates' verdicts wins, and it is recorded before the thing
happens.

### strictest wins

How several gates' verdicts become one: deny over ask over allow. Every gate with an
opinion is asked, in name order, and only the first to give the strictest kind is recorded,
so the outcome does not depend on which plugin loaded first and the reason comes from one
gate.

- With no gate's opinion, what is asked about goes ahead, at every point but `tool/name`,
  where a bare name moves only if a gate allows it.

### decision

The outcome of asking the gates at one point (`Decision`): the strictest verdict and the
gate that gave it. It is recorded as `gate/decision` before the thing asked about can
happen.

### fail closed

A gate that cannot answer denies: one that failed, one that trapped, and the registry
itself when the point asked at was never declared.

The command carries this to a part of the agent that did not start (an add-on, an
extension, a kernel, a secret, an MCP server): it may have been a gate, so no run is driven
until it starts or is taken out of the agent file. A provider the loop does not ask is the
one exception.

### a gate does not make tool calls

An add-on that gates `tool/call` and imports `tools` is refused at activation, as is one
that gates `add-on/load` and imports `add-ons`. Each would be asked about its own call
while making it. The rule is checked from the component's imports.

## A person's part

### ask

Three things, close together.

1. The verdict `ask`: let it happen only once a person has agreed.
2. *An ask*: one question that waits for a person, with its reason. For a tool call of the
   model's it makes the whole message wait: none of its calls runs, and the run is
   [waiting](runs.md#waiting).
3. The ordinary verb: the loop *asks the model*, something *asks the gates*.

An ask from an add-on's own tool call, at `add-on/load` or at `session/start` is a denial in
the command today, since nobody is there to answer it.

### answer (a person's)

A person's reply to an ask: allow, or deny with a reason (`Answer`, `Harness::answer`),
recorded as `gate/answer` from the source `user`. A yes carries no words. A no carries a
reason, which goes to the model. Only an answer the host recorded counts: a `gate/answer`
a plugin raised is not a person's.

- **Not** the model's *answer*, which is what it says without asking for a tool: see
  [answer and progress](command.md#answer-and-progress).
- **Planned:** an answer that says how far it reaches (once, from now on, within a
  pattern), kept by the host at the account level.

### ask at any point

**Prototype (X9), and the form that lost.** An ask at `add-on/load` or `session/start` that
reaches a person: it is recorded, the thing asked about is refused for now, and asking
again finds the answer (`Asks`, `Gates::settle`, `src/asks.rs`). What is decided is the
other form: the thing asked for waits as a request, and the person's answer carries it
out. This code stays until that is built.

### policy

A decision about whether a call should happen at all, as against a limit on what code can
reach. Policy is a gate's work and is not a sandbox: `inspect` is a heuristic, and
`read-only` is a tool's own claim. The limits are in grants.

### guard

A plugin that gates a decision point, seen as something that stands in for the person
(`approval`, `inspect`). `AddOnInfo::guard("tool/call")` is how a Rust add-on says it
gates a point.

- **Planned.** The agent can propose a guard. The operator must
  [approve it before it takes effect](../design.md#who-asks-who-answers-and-who-speaks).
  The host asks the person directly about removal or replacement. A guard has no say
  over its own removal.
- **Decided, not built; a prototype:** a guard is known to be one before it starts, by the
  `gates` key of its entry, and one that answers for a point its entry does not list is
  refused. [X39](../prototypes.md#x39-a-guard-declared-before-it-starts) holds an add-on to
  it behind `guards = "declared"`.

### permission mode

The `mode` of the shipped `approval` gate, which says what happens to a tool call that is
on neither of its lists.

| Mode | Read-only tools | Other tools |
| --- | --- | --- |
| `auto` | run | run |
| `smart` (the default) | run | ask |
| `approve` | ask | ask |
| `chat` | refused | refused |

In the table, *run* is the verdict allow and *refused* is the verdict deny.

The person may change it as they go with the [chat command](command.md#chat-command) `/mode`,
where a switch is on (a **prototype**).

Its `allow` and `deny` lists are tool names matched exactly. `deny` wins over `allow`, and
both win over the mode.

- **Not** a grant's `allow` and `deny`, which are [patterns](capabilities.md#pattern) over
  resources. `inspect`'s `ask` and `deny` lists are different again: substrings of a call.

### unattended run

A run nobody is there to answer. An ask then leaves the run waiting in the log, so a run
that must not wait uses `approval` in `auto` mode, in a workspace that is disposable.

## Decided against

### rewrite

A gate changing a call's input and letting it run, as some harnesses' hooks can. Decided
against, for now: the model would believe it ran something it did not, and "strictest wins"
cannot settle two rewrites. A gate denies with a reason and the model corrects the call.
