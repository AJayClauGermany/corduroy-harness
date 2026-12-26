# Glossary: tools and tool calls

Part of the [glossary](../../GLOSSARY.md). The words for what a tool says of itself and for
what one call of it leaves behind. *Tool* is in the [top-level
file](../../GLOSSARY.md#what-plugins-contribute).

## A tool

### core tools

The seven tools the [default agent](command.md#default-agent) offers: `read`, `write`,
`edit`, `bash`, `grep`, `find` and `web_fetch`. A tool is one of them if most tasks in a
workspace need it, or if none of the others can do its work.

- **Not** tools of the [core](../../GLOSSARY.md#the-whole), which has none: they come from
  the shipped add-ons, and an agent file may offer others.

### read-only

A tool's own word that it only looks and changes nothing (`ToolSpec::read_only`,
`read-only` in the world). Gates are told it: `approval` in `smart` mode lets such calls
through. Nothing checks the claim.

### tool belt

**Prototype** ([X46](../prototypes.md#x46-tools-turned-on-together-as-a-belt)). Add-ons and MCP
servers written under one heading of the agent file (`[experimental.belts.<name>]`) and turned
together by one word, the belt's *level*: `none` (nothing is loaded), `read-only` (their
[read-only](#read-only) tools) or `full` (all of them). A tool a belt has and does not offer at
its level is *held back*: it is not registered, so nothing can call it.

- **Not** a plugin: it is a way of writing the plugins it holds. Each keeps its name, its
  grants and its tools' names.
- **Not** a grant or a gate: it says which tools there are, not who may call them or whether a
  call goes ahead. An add-on that gates does not start in a belt.

### replay-safe

A tool's own word that calling it twice is the same as calling it once
(`ToolSpec::replay_safe`, `replay-safe` in the world). Only then is a call that was running
when the process died made again. Otherwise the model gets an
[interrupted](runs.md#interrupted) result and decides.

### content block

One block of a tool's result (`Content`): text or an image. A tool returns a list of them
(`ToolOutput`), and a string is one text block.

### result budget

What a tool says about the size of its results (`ResultBudget`): the most tokens one should
take of the model's context, and which part of a longer one is kept (`Keep`: the start, the
end, or both ends). The harness holds each call to a *bound*: the tool's budget, and at
most an eighth of the model's context. The results of one step are held together to a
quarter of it.

- *Budget* is also said of a run's [limits](runs.md#limits-of-a-run), of the
  [fuel](add-ons.md#fuel) of one call into an add-on, and of the size the
  [trusted base](project.md#trusted-base) is kept to.

### cut

To shorten a result that is longer than its bound. The cut is made to what the model is
shown, the `message` that carries the results. The `tool/result` event still holds what the
tool returned, whole. Its `"cut": true` says the model was shown less than that.

- Compaction also *cuts*: the point where the start of a conversation gives way to a
  summary.
- **Not** the ending `cut-off`, and not a run *cut short* (interrupted).

### bare name

A tool's name with no plugin's name before it: `read`, where its *full name* is
`pi-tools__read`. **Built** for add-ons: an add-on's tool goes by its full name,
`<add-on>__<tool>`, and holds a bare one only where the agent file's `[tools]` table gives
it, each line a bare name and the tool's full name (`todo_write = "todo__write"`). A tool
has one name, never both, and one takes another's bare name by its line being changed; the
one that held it stays, under its full name. An MCP server's tools have full names
(`<server>__<tool>`), and an extension's are as it registers them. Said of any name, a bare
one is the harness's
([What an extension can reach](../design.md#what-an-extension-can-reach)).

- **Not** the tool's own name, what the add-on calls it (`write`): the full name is that
  with the add-on's name before it, and a bare name may be anything (`todo_write`). An
  add-on asks what its own tools go by (`names.tool`); it does not write a name down.
- The second plugin to register a name is refused, a bare one included.

### move (of a bare name)

A bare name going to another tool than the one the log last recorded it for
(`tool/named`, with `was`). **Built**: the person is told; the tool that had it stays under
its full name; and the name moves only to a tool whose input schema is *the same in shape*
as the one the model was last shown under it (equal once annotations are left out and
unordered lists sorted), unless a gate at `tool/name` allows it.

- **Not** a tool's schema changing under a name it keeps (a new version of the same add-on):
  only a name that changes hands is compared.

### MCP server

A program or an HTTP endpoint that speaks MCP, the Model Context Protocol: the standard by
which other programs offer tools, so a tool is as welcome from a server as from an add-on.
The `mcp` extension registers each of a server's tools as `<server>__<tool>`, as one plugin
for each server, named `mcp-<server>`. A server over standard input and output is
started through a kernel.

- A server is something an extension reaches, outside the harness. Capability grants do not
  reach into it: offering its tools is the decision.

## A call

### tool call

One request to run a tool with an input, made by the model or, through the `tools`
capability, by an add-on. It has an id, passes the gates, and leaves a
[trail](#trail) in the log. A tool that fails gives an error result,
which goes back to the model: it is data, not a failure of the run.

- *Call* alone may also be a service call, a host call or a model call.

### trail

The events one tool call leaves, one commit at a time: `tool/call` with the model's message,
`gate/decision` where a gate guards, `tool/start` just before the tool runs, and
`tool/result` as soon as it returns. A call that waits leaves `tool/wait`, and its
`tool/result` comes with its signal. After a crash the trail says whether a call never
started, was running, or finished. Only the harness writes it.

### current call

What a thread is being called for: the session it serves, the tool call if there is one,
the signals that call waits for, and whether the run was asked to stop
(`corduroy_core::call`, where `call::current` gives a `Current`). Whoever calls into
plugins for a session says so, and anything on that chain of calls can ask. It is how an
event a plugin raises carries its session, how a tool says its result will come with a
signal (`call::wait_for`), and how a long tool learns of a stop (`call::stopping`).

It is closed: the session, the tool call, the waits and the stop, with the bound on a
result ([result budget](#result-budget)), and nothing else is a field of it. Whatever else
a caller hands its work is *lent* (`Serve::lend`, found by type with `call::lent`), which
is how a [progress report](#progress-report) reaches whoever runs the call. The same is
given as a value, `call::Served` (`call::served`), which is what `Tool::call_served` is
handed, so a tool need not read it from its thread.

- **Not** a [scope](../../GLOSSARY.md#capabilities), which is what a grant reaches.
- A thread a tool starts has no current call unless it is carried there (`call::carry`,
  `Carried::enter`). There it is the same call: the session, what the session is held to,
  the stop, and a wait said on either thread. Once the call has returned, a wait said
  through the handle is refused.
- A tool that calls another through `Tools::call` makes a *call inside a call*
  (`call::nested`): the inner tool serves the same session and stops with the outer call,
  but it is no tool call of its own, so it cannot make the outer call wait. Whether it
  should be a call of its own, with an id and a trail, is open (B30, G31).

### progress report

What a running tool call tells of how far it has got, through its current call
(`call::progress`), such as a line a shell command has written. Where the host takes
them, each is shown on the [live channel](models.md#live-channel) and they are kept at a
coarse grain as `tool/progress` [checkpoints](models.md#checkpoint); the model is shown the
call's result and never a report. Where nothing takes them, a report goes nowhere. A
prototype (X33), off unless the switch `tool_progress` is on.

- **Not** *progress* at the terminal, every line the command writes that is not the
  agent's answer ([progress](command.md#answer-and-progress)), though reports are shown
  among it.

### call failure

Why a tool call failed, as a word a reader can match without reading the result's text
(`Failure`, recorded on a failed `tool/result` as `"error"`): the tool's own error
(`unknown-tool`, `invalid-input`, `failed`, `denied`), or the harness's word for a call it
did not run or gave up on (`refused`, `not-run`, `interrupted`, `timed-out`, `lost`). It is
about the call: the tool could not do what it was asked. The list is closed (only the core
adds a word), and a reader takes a word it does not know as `failed`. Built.

- **Not** what the work came to ([returned](#returned)): a command that ran and exited 1 is
  a call that succeeded.
- **Not** a run's [failure kind](runs.md#failure-kind) (`run/end`), which says why the
  model gave no answer.

### returned

What a tool says its result came to, apart from the result itself (`Returned`, recorded on
a `tool/result` as `"returned"`): its own `code` (an exit status, an HTTP status) and, where
the tool can tell, whether that was a `success`. It leaves the call a success, and the model
is not shown it: the result's text says the same in the tool's words. A shell gives the code
alone, since it cannot know what an exit status means for the command it ran. Built: an
extension says it on its `ToolOutput`, a host on the `Done` an errand brings, and an add-on
through the import `returned`, which needs no grant.

- **Not** the [call failure](#call-failure), which is about the call.
