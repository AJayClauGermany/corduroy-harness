# Glossary: plugins and the plugin tree

Part of the [glossary](../../GLOSSARY.md). The words for how a plugin gets in, what it sets
up, and how it leaves. [Plugin](../../GLOSSARY.md#plugin),
[extension](../../GLOSSARY.md#extension), [add-on](../../GLOSSARY.md#add-on),
[effect](../../GLOSSARY.md#effect), [service](../../GLOSSARY.md#service),
[registry](../../GLOSSARY.md#registry) and [kernel](../../GLOSSARY.md#kernel) are in the
top-level file. What is particular to add-ons is in [add-ons](add-ons.md).

## The tree

### plugin tree

Every loaded plugin, the services they provide and the event stream, as one value: `App`.
The plugins the host loads are its roots, and a plugin loaded by another is that plugin's
child. The tree is changed only through `&mut App`, or by a
[request](#request-to-the-plugin-tree) it applies when it next [settles](#settle).

*Code:* `corduroy_core::context::App`.

### fiber

One loaded plugin's place in the plugin tree. It owns the plugin's
[effects](../../GLOSSARY.md#effect) and has a [state](#pending-active-failed). There is one
fiber for each loaded plugin, named by a `FiberId`. The word is Cordis's.

- **Not** a lightweight thread. Nothing runs on a fiber.
- The core's doc comments also say "plugin instance" for a fiber. That is not an add-on's
  [instance](add-ons.md#instance).

### context

`Context`: the handle a plugin is given in `apply`, and the only way it touches shared
state. Whatever is done through it (`ctx.effect`, `ctx.provide`, `ctx.on`, `ctx.plugin`,
`registry.register(ctx, ..)`) is recorded as an effect.

- **Not** a model's context, which is how many tokens it holds at once: see
  [context (of a model)](runs.md#context-of-a-model).

### apply

What the tree does to make a plugin active: it calls `Plugin::apply` with a context, and the
plugin registers what it contributes. A plugin may be applied more than once in its life
(after a suspension, on a reload). If `apply` fails, what it registered is rolled back.

- **Not** `Journal::apply`, which stores one step's effects as one commit.

### inject

A plugin's list of the services it needs (`Plugin::inject`). The plugin is applied only
while all of them exist, and `Context::service` refuses a service it did not list.

- **Not** prompt injection, and not a value passed to a constructor: it is a list of names.

### provide

To offer a [service](../../GLOSSARY.md#service) under a name. A plugin's provision
(`ctx.provide`) lasts while the plugin is active. The host's (`App::provide`) is never
removed.

### pending, active, failed

The states of a fiber (`FiberState`).

| State | Means |
| --- | --- |
| pending | Waiting for an injected service, or for its parent to become active. |
| active | Applied. Its effects are in place. |
| failed | `apply` returned an error, or the plugin's name is held by another. Its effects were rolled back. |

A disposed plugin has no state at all.

- **Not** `pending_calls` (tool calls with no result yet) or a waiting run: see
  [waiting](runs.md#waiting).

### suspend

To revert a plugin's effects and keep the plugin, pending, because a service it injects
went away. It is applied again when the service returns. Recorded as `plugin/suspended`.

- **Not** an add-on that was [stopped](add-ons.md#restart-of-an-add-on) after trapping too
  often, which the tree does not yet show as suspended.

### dispose

To unload a plugin for good: its dependents are suspended, its children disposed and its
effects reverted, newest first. *Unload* means the same. *Reload* reverts a plugin's effects
and applies it again.

### settle

The tree settles when it applies every pending plugin whose needs are now met, and the
requests queued for it. The harness settles the tree before every step of the loop, which
is why a tool a newly loaded add-on registers is offered to the model at the next step.

- **Not** `End::settled` (how a run with nothing left to do ends) or `Gates::settle` (a
  [prototype](gates.md#ask-at-any-point)).

### request (to the plugin tree)

A change to the tree asked for by code that cannot hold `&mut App` (another thread, or a
plugin that is running), queued through `Requests` and applied the next time the tree
settles. A load through the `plugins` capability is one. The new plugin has its `FiberId`
at once.

- **Not** a model request, a gate's request or an HTTP request: see
  [request](../../GLOSSARY.md#words-with-more-than-one-meaning).

### name

A plugin's identity. Its events name it as their source, its `state` store is kept under it,
and a service it calls is told it. So a name belongs to one plugin at a time: a second
plugin of a name already held is not applied until the first is disposed.

Native plugins take names an add-on would not be given by chance: `kernel-<name>`,
`provider-<name>`, `mcp-<server>`.

### reserved names

`host`, `agent`, `user` and `environment`. They are how the other
[sources](record.md#source) of events are written, so no plugin may take one, nor the empty
name.

### child plugin

A plugin loaded by another plugin, its *loader*, and disposed with it. An add-on loads
children through the `plugins` capability: each is granted
[within](add-ons.md#within) what the loader holds, and the load is asked of the gates at
`plugin/load`.

- **Not** a [child session](runs.md#child-session).

## What a plugin contributes

### kinds of contribution

The eight kinds of thing a plugin contributes as far as the core is concerned, each with a
registry: tools, prompt parts, gates, services, models, kernels, secrets and HTTP clients.
The set is closed: after the freeze there is no ninth, and a new kind is a registry some
extension provides, which an add-on reaches as a service. An extension also contributes to
the loop's own registries (providers, operations, loops), which may gain more.

- **Not** an [extension kind](#extension-kind), a provider kind or a secret kind: see
  [kind](command.md#kind).

### prompt part

Text a plugin contributes to the system prompt (`PromptPart`, the `prompt-part` export). It
is rendered afresh for every model request, so it can describe the plugin's present state.
The system prompt is the agent file's `system`, then the parts.

- **Not** a [part of a message](record.md#part-of-a-message).

### cell

One piece of code run in a kernel, and what running it produced (`Cell`: its output, its
exit status, whether the output was cut). State carries from one cell to the next. A cell
that times out, is stopped, or calls `exit` costs the kernel its state, and the error says
so.

### spawn

To start a long-lived process with pipes through a kernel (`Kernel::spawn`, which gives a
`Process`). No capability and no extension starts a process any other way, so whatever a
kernel does to the code it runs it does to what it spawns. An MCP server over standard
input and output is started this way.

- The docs say a session is *started*, never spawned.

### plain variables

The environment variables every process a kernel starts is given (`corduroy_shell::PLAIN`:
`PATH`, `HOME`, `USER`, `LANG`, `TZ` and their like), each as the command has it. A kernel
starts from an empty environment and adds these, then what its entry sets (`env`) and what
it hands through by name (`pass`). Nothing else of the command's own environment, which is
where keys are, reaches a shell.

### plain shell

The shell kernel as it ships today: a persistent shell with no confinement, which can do
whatever the account running `corduroy` can. A kernel is not a sandbox.

### confined shell

**Planned.** A shell kernel the operating system holds to the files, hosts and variables
listed for it, as an add-on is held to its grants. It is to be the default agent's shell
at 1.0, with the plain shell chosen by name. *No silent downgrade*: where a shell cannot be
confined it does not start.

### HTTP client

What the `http` capability sends a request through (`HttpClient`), registered in
`HttpClients` by URL scheme. The core checks and records the request; the client sends it.
A client must not follow redirects, since the host checked one host against the grant.

### stand-in

A tool that takes the name of another plugin's tool, so that a call of that name is a call
of the replacement. It is allowed only where whoever loads it says so (`replaces` on an
add-on's entry, `Tools::stand_in` for an extension), and only for a tool with the same
input schema and the same word on being [replay-safe](runs.md#replay-safe). The replaced
tool stays registered beneath and is called again when the stand-in is unloaded. *Drop-in
replacement* means an add-on that does this.

- Without it, the second plugin to register a tool's name is refused.

### MCP server

A program or an HTTP endpoint that speaks the Model Context Protocol. The `mcp` extension
registers each of its tools as `<server>__<tool>`, as one native plugin for each server,
named `mcp-<server>`. A server over standard input and output is started through a kernel.

- A server is something an extension reaches, outside the harness. Capability grants do not
  reach into it: offering its tools is the decision.

## How an extension gets in

### implementation

A library that implements one of the core's traits: `ShellKernel`, `UreqClient`, `JsonlLog`,
the providers `corduroy-providers` builds. It is not a plugin. The extension is the plugin
that registers one (`shell_kernel`, `http_client`, `provider`).

### host configuration

What the host hands the core while putting an agent together, as against plugging in: the
log's store, steps added with `Harness::with_operation`, protected paths. None of it is an
effect and none of it is unloaded.

### extension kind

The name by which an agent file asks for an extension the command was built with. `kind`
under `[extensions.<name>]` names one, and the sections with names of their own build one
too: `[kernels.<name>]` with `kind = "shell"` builds `shell-kernel`.

The shipped kinds are `shell-kernel`, `powershell-kernel`, `mcp`, `env-secret`,
`keychain-secret`, `chatgpt-secret`, `http-client`, `nudges` and `page`. Kinds are compiled
in, so a new one means a [command of one's own](#command-of-ones-own).

- **Not** one of the [eight kinds of contribution](#kinds-of-contribution).

### standard

`corduroy_std::Standard`: what the shipped command carries over the core and the loop, as
one value whose *parts* can each be swapped. The parts are the extension kinds an agent file
can ask for, the extensions every agent gets, the log's store, the keychain, the sign-ins,
and whether add-ons are loaded at all. *The standard set* and *the standard extensions* mean
the same set.

- A *part* here is one swappable piece of the `Standard`. See
  [part](../../GLOSSARY.md#words-with-more-than-one-meaning) for its other meanings.

### command of one's own

A binary built from the command's library (`corduroy_cli::command::main_with`, or
`main_standard` over a changed `Standard`) with other kinds or parts. It is how an extension
kind is added. The agent file still decides which are loaded.

## Older words

### native plugin, WebAssembly plugin

Older wording, still in the design record and the code's doc comments. A *native plugin* is
an extension and a *WebAssembly plugin* is an add-on.

### names older than the terms

Identifiers that say *plugin* and reach add-ons only: the `[[plugins]]` key, the `plugins`
capability, the `plugin/load` decision point, the `plugin/trapped`, `plugin/restarted` and
`plugin/stopped` events, `WasmPlugin`, the `plugins/` workspace, `plugin-manager`, and the
WIT package `corduroy:plugin`. They stay, most being stable contracts. Read each as
"plugins, of which only add-ons get here".
