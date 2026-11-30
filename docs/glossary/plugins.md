# Glossary: plugins and the plugin tree

Part of the [glossary](../../GLOSSARY.md). The words for how a plugin gets in, what it sets
up, and how it leaves. *Plugin*, *extension*, *add-on*, *effect* and *service* are in the
[top-level file](../../GLOSSARY.md#plugins).

## The tree

### plugin tree

Every loaded plugin, the services they provide and the event stream, as one value: `App`.
The plugins the host loads are its roots, and a plugin loaded by another is that plugin's
child. The tree is changed only through `&mut App`, or by a
[request](#request-to-the-plugin-tree) it applies when it next [settles](#settle).

*Code:* `corduroy_core::context::App`.

### fiber

One loaded plugin's place in the plugin tree. It owns the plugin's
[effects](../../GLOSSARY.md#plugins) and has a [state](#pending-active-failed). There is one
fiber for each loaded plugin, named by a `FiberId`. The word is Cordis's.

- **Not** a lightweight thread. Nothing runs on a fiber.
- The core's doc comments also say "plugin instance" for a fiber. That is not an add-on's
  [instance](add-ons.md#instance).

### context

`Context`: the handle a plugin is given in `apply`, and the only way it touches shared
state. Whatever is done through it (`ctx.effect`, `ctx.provide`, `ctx.on`, `ctx.plugin`,
`registry.register(ctx, ..)`) is recorded as an effect.

- **Not** a model's context, which is how many tokens it holds at once: see
  [context (of a model)](models.md#context-of-a-model).

### emitter

`Emitter` (`Context::emitter`): what a native plugin raises events through once `apply`
has returned. It is bound to the plugin's name, so each event says who raised it, and
gives the event the session a thread serves, or one it is told where the thread serves
nothing. A **prototype**: without it a native plugin holds the stream and attaches its
source and the session by hand.

- **Not** "the emitter" of an event in general, which is whoever raised it.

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

To offer a [service](../../GLOSSARY.md#plugins) under a name. A plugin's provision
(`ctx.provide`) lasts while the plugin is active. The host's (`App::provide`) is never
removed.

### pending, active, failed

The states of a fiber (`FiberState`).

| State | Means |
| --- | --- |
| pending | Waiting for an injected service, or for its parent to become active. |
| active | Applied. Its effects are in place. |
| failed | `apply` returned an error, or the plugin may not go by its name (it is empty, reserved, or held by another). Its effects were rolled back. |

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
requests queued for it. The harness settles the tree before every step of the loop, which is
why a tool a newly loaded add-on registers is offered to the model at the next step.

- **Not** `End::settled` (the ending of a run with nothing left to do: finished, cut-off or
  yielded) or `Gates::settle` (a [prototype](gates.md#ask-at-any-point)).

### request (to the plugin tree)

A change to the tree asked for by code that cannot hold `&mut App` (another thread, or a
plugin that is running), queued through `Requests` and applied the next time the tree
settles. A load through the `plugins` capability is one. The new plugin has its `FiberId`
at once.

- **Not** a [model request](models.md#model-request), which lists the other things called
  a request.

### name

A plugin's identity. Its events name it as their source, its `state` store is kept under it,
and a service it calls is told it. So a name belongs to one plugin at a time: a second
plugin of a name already held is not applied until the first is disposed.

Native plugins take names an add-on would not be given by chance: `kernel-<name>`,
`provider-<name>`, `mcp-<server>`.

### reserved names

`host`, `agent`, `user` and `environment`. They are how the other
[sources](log.md#source) of events are written, so no plugin may take one, nor the empty
name.

### no impersonation

The rule that a plugin cannot take another's identity. A plugin's stored state and its place
as a caller go by [name](plugins.md#name), so the tree never applies a plugin whose name
another loaded plugin holds.

### child plugin

A plugin loaded by another plugin, its *loader*, and disposed with it. An add-on loads
children through the `plugins` capability: each is granted
[within](capabilities.md#within) what the loader holds, and the load is asked of the gates at
`plugin/load`.

- **Not** a [child session](sessions.md#child-session).

## What a plugin contributes

### registry

A named collection plugins contribute entries to (`Registry`). A name has one entry in use,
and an entry is removed when the plugin that registered it is unloaded. The core has eight,
one for each [kind of contribution](#kinds-of-contribution): `Tools`, `Prompts`, `Kernels`,
`Gates`, `Services`, `Models`, `Secrets`, `HttpClients`. The loop has its own: `Providers`,
`Operations`, `Loops` and `Fronts`, and `Shapers`, which is a prototype.

- **Not** a package registry. There is none.

### authority does not travel

A service acts with the grants of the plugin that provides it, never the caller's. So
providing a service is a deliberate grant of some of the provider's power to whoever may
call it, and the `service` scope says who may.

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

- **Not** a [part of a message](sessions.md#part-of-a-message).

### HTTP client

What the `http` capability sends a request through (`HttpClient`), registered in
`HttpClients` by URL scheme. The core checks and records the request; the client sends it.
A client must not follow redirects, since the host checked one host against the grant.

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

- A *part* here is one swappable piece of the `Standard`. It is not a
  [part of a message](sessions.md#part-of-a-message), which lists the other meanings.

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
