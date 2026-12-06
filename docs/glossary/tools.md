# Glossary: tools and tool calls

Part of the [glossary](../../GLOSSARY.md). The words for what a tool says of itself and for
what one call of it leaves behind. *Tool* is in the [top-level
file](../../GLOSSARY.md#what-plugins-contribute).

## A tool

### read-only

A tool's own word that it only looks and changes nothing (`ToolSpec::read_only`,
`read-only` in the world). Gates are told it: `approval` in `smart` mode lets such calls
through. Nothing checks the claim.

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

### stand-in

A tool that takes the name of another plugin's tool, so that a call of that name is a call
of the replacement. It is allowed only where whoever loads it says so (`replaces` on an
add-on's entry, `Tools::stand_in` for an extension), and only for a tool with the same
input schema and the same word on being [replay-safe](#replay-safe). The replaced
tool stays registered beneath and is called again when the stand-in is unloaded. *Drop-in
replacement* means an add-on that does this. **Built, and to go** (decided 6 December 2026):
the agent file's `[tools]` table is to be the one way a tool takes another's name, and
`replaces` and `Tools::stand_in` go when it is built.

### bare name

A tool's name with no plugin's name before it: `read`, where the *full name* would be
`pi-tools__read`. Every add-on's tool has a bare name today, and an MCP server's has a
full one (`<server>__<tool>`). Said of any name, a bare one is the harness's
([What an extension can reach](../design.md#what-an-extension-can-reach)). **Decided, not
built**: a plugin's tool goes by its full name and holds a bare one only where the agent
file gives it; a tool has one name, never both. The agent file gives them in one table,
`[tools]`, each line a bare name and the tool's full name (`todo_write = "todo__write"`). A
**prototype** does the add-on host's part (X24, the switch `tool_names`).

- Without it, the second plugin to register a tool's name is refused.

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

- **Not** a [scope](../../GLOSSARY.md#capabilities), which is what a grant reaches.
- A thread a tool starts has no current call unless it is carried there (a prototype, X6).
