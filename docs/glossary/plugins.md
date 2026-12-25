# Glossary: plugins and the plugin tree

Part of the [glossary](../../GLOSSARY.md). The words for how a plugin gets in, what it sets
up, and how it leaves. *Plugin*, *extension*, *add-on*, *effect* and *service* are in the
[top-level file](../../GLOSSARY.md#plugins).

## The tree

### plugin tree

Every loaded plugin, what they provide and the event stream, as one value: `App`.
The plugins the host loads are its roots, and a plugin loaded by another is that plugin's
child. The tree is changed only through `&mut App`, or by a
[request](#request-to-the-plugin-tree) it applies when it next [settles](#settle).

*Code:* `corduroy_core::context::App`.

### fiber

One loaded plugin's place in the plugin tree. It owns the plugin's
[effects](../../GLOSSARY.md#plugins) and has a [state](#pending-active-failed). There is one
fiber for each loaded plugin, named by a `FiberId`. The word is Cordis's.

- **Not** a lightweight thread. Nothing runs on a fiber.
- **Not** an add-on's [instance](add-ons.md#instance): an add-on has one fiber and, over
  its life, many instances.

### context

`Context`: the handle a plugin is given in `apply`, and the only way it touches shared
state. Whatever is done through it (`ctx.effect`, `ctx.provide`, `ctx.on`, `ctx.plugin`,
`registry.register(ctx, ..)`) is recorded as an effect.

- **Not** a model's context, which is how many tokens it holds at once: see
  [context (of a model)](models.md#context-of-a-model).

### emitter

`Emitter` (`Context::emitter`): what an extension raises events through once `apply`
has returned. It is bound to the plugin's name, so each event says who raised it, and
gives the event the session a thread serves, or one it is told where the thread serves
nothing. A **prototype**: without it an extension holds the stream and attaches its
source and the session by hand.

- **Not** "the emitter" of an event in general, which is whoever raised it.

### apply

What the tree does to make a plugin active: it calls `Plugin::apply` with a context, and the
plugin registers what it contributes. A plugin may be applied more than once in its life
(after a suspension, on a reload). If `apply` fails, what it registered is rolled back.

- **Not** `Journal::apply`, which stores one step's effects as one commit.

### inject

A plugin's list of the [provisions](#provision) it needs, by name (`Plugin::inject`). The
plugin is applied only while all of them exist, and `Context::injected`, which hands one
over, refuses a name the plugin did not list.

- **Not** prompt injection, and not a value passed to a constructor: it is a list of names.

### provide

To offer a value under a name for plugins to inject: to make a [provision](#provision)
(`ctx.provide`, or `App::provide` for the host).

- A plugin is also said to provide a [service](../../GLOSSARY.md#plugins). That is its
  entry in the `Services` registry (the `provides` of an add-on's description), and not
  `ctx.provide`.

### provision

A value provided under a name, which other plugins list in `inject` and then use as the
type it is (`Context::injected`; `App::provided` for the host). It is typed and native, so
no add-on reaches one. The registries are provisions (`tools`, `gates`, `services`), and so
is anything an extension shares with other extensions. A plugin's provision lasts while the
plugin is active, and the host's is never removed.

- **Not** a [service](../../GLOSSARY.md#plugins), which is called by name with JSON text
  and is what an add-on reaches. The two are separate mechanisms: the `Services` registry
  is itself a provision, named `services`.

### pending, active, failed

The states of a fiber (`FiberState`).

| State | Means |
| --- | --- |
| pending | Waiting for something it injects, or for its parent to become active. |
| active | Applied. Its effects are in place. |
| failed | `apply` returned an error, or the plugin may not go by its name (it is empty, reserved, or held by another). Its effects were rolled back. |

A disposed plugin has no state at all.

- **Not** `pending_calls` (tool calls with no result yet) or a waiting run: see
  [waiting](runs.md#waiting).

### suspend

To revert a plugin's effects and keep the plugin, pending, because something it injects
went away. It is applied again when that returns. Recorded as `plugin/suspended`.

- **Not** an add-on that was [stopped](add-ons.md#restart-of-an-add-on) after trapping too
  often, which the tree does not yet show as suspended.

### dispose

To unload a plugin for good: its dependents are suspended, its children disposed and its
effects reverted, newest first. *Unload* means the same. *Reload* reverts a plugin's effects
and applies it again.

### replace

To put a new version of a plugin in the old one's fiber: the old one is suspended, the new
one applied under the same name and in the same place, and `plugin/replaced` recorded. Where
the new one does not start, the old one is applied again and goes on. A **prototype**
(`App::replace`; F8 in [Open questions](../open-questions.md), X38 in
[Prototypes](../prototypes.md)).

- **Not** a reload, which applies the same plugin again, nor a dispose and a load, which
  are two changes and give the new one a fiber of its own.

### settle

The tree settles when it applies every pending plugin whose needs are now met, and the
requests queued for it. The harness settles the tree before every step of the loop, which is
why a tool a newly loaded add-on registers is offered to the model at the next step.

- **Not** `End::settled` (the ending of a run with nothing left to do: finished, cut-off or
  yielded) or `Gates::settle` (a [prototype](gates.md#ask-at-any-point)).

### request (to the plugin tree)

A change to the tree asked for by code that cannot hold `&mut App` (another thread, or a
plugin that is running), queued through `Requests` and applied the next time the tree
settles. A load through the `add-ons` capability is one. The new plugin has its `FiberId`
at once.

- **Not** a [model request](models.md#model-request), which lists the other things called
  a request.

### name

A plugin's identity. Its events name it as their source, its `state` store is kept under it,
and a service it calls is told it. So a name belongs to one plugin at a time: a second
plugin of a name already held is not applied until the first is disposed.

Extensions take names an add-on would not be given by chance: `kernel-<name>`,
`provider-<name>`, `mcp-<server>`.

### reserved names

`harness`, `agent`, `user` and `environment`, and `host`. The first four are how the other
[sources](log.md#source) of events are written, and `host` is how older logs write
`harness`, so no plugin may take one, nor the empty name.

### no impersonation

The rule that a plugin cannot take another's identity. A plugin's stored state and its place
as a caller go by [name](plugins.md#name), so the tree never applies a plugin whose name
another loaded plugin holds.

### child plugin

A plugin loaded by another plugin, its *loader*, and disposed with it. An add-on loads
children through the `add-ons` capability: each is granted
[within](capabilities.md#within) what the loader holds, and the load is asked of the gates at
`add-on/load`.

- **Not** a [child session](sessions.md#child-session).

## What a plugin contributes

### registry

A named collection plugins contribute entries to (`Registry`). A name has one entry in use,
and an entry is removed when the plugin that registered it is unloaded. The core has
seven, one for each [kind of contribution](#kinds-of-contribution): `Tools`, `Prompts`,
`Gates`, `Services`, `Models`, `Kernels`, `Secrets`; and `HttpClients`, under the add-on
contract. The loop has its own: `Layers`, `Loops` and `Fronts`. The loop's model is in `Models`.

- **Not** a package registry. There is none.

### authority does not travel

A service acts with the grants of the plugin that provides it, never the caller's. So
providing a service is a deliberate grant of some of the provider's power to whoever may
call it, and the `service` scope says who may.

### reach

`Reach`: what an extension calls other plugins through when the call should leave the
record an add-on's would. Provided to extensions by name (`reach`); an extension takes a
handle under its own name (`Reach::for_plugin`), and a tool call made through it is asked
of the gates with the extension as the caller and leaves `tool/call`, `gate/decision` and
`tool/result`, a model call `llm/request` and `llm/response`, and a service call
`service/call`, as the add-on host writes for an add-on. Built.

- **Not** the registries themselves, which an extension may still call directly, and which
  then record nothing.
- **Not** what a [scope](../../GLOSSARY.md#capabilities) reaches: `Reach` checks gates and
  records, and grants an extension nothing it did not already have.

### kinds of contribution

The five kinds of thing a plugin contributes as far as the core is concerned, each with a
registry. The *harness kinds* (tools, prompt parts, gates, services) are what the loop
consumes and an add-on can contribute; *models* are the fifth, and only extensions
contribute them. The set is closed: after the freeze there is no sixth, and a new kind is
a registry some extension provides, as the [backends](#capability-backend) are, which an add-on reaches as a service. An extension also
contributes to the loop's own registries (layers, loops), which may gain more.

- **Not** an [extension kind](#extension-kind), a provider kind or a secret kind: see
  [kind](command.md#kind).

### capability backend

What a plugin uses to reach outside the harness: a kernel, a secret or an HTTP client. The
crate `corduroy-backends` has their traits, their registries (`Kernels`, `Secrets`,
`HttpClients`) and `Backends`, the plugin that provides the three. The harness provides
none of them, so a host that wants them plugs `Backends` in, as the command does. A plugin
that injects one stays pending where nobody has. The capabilities `kernel`, `secret` and
`http` are how an add-on is lent one.

- **Not** `Reach`, which is how an extension [reaches](#reach) other plugins.

### prompt part

Text a plugin contributes to the system prompt (`PromptPart`, the `prompt-part` export). It
is rendered afresh for every model request, so it can describe the plugin's present state.
The system prompt is the agent file's `system`, then the parts, in name order.

A native part may say that it *varies*, that its text may differ from one request to the
next (`PromptPart::varies`, a default of no), and the switch `prompt_order` sends the parts
that vary after the conversation, and not in the system prompt. An add-on's part cannot say so. A prototype
([X30](../prototypes.md#x30-prompt-parts-that-vary-sent-last)).

- **Not** a [part of a message](sessions.md#part-of-a-message).

### HTTP client

What the `http` capability sends a request through (`HttpClient`), registered in
`HttpClients` by URL scheme. The add-on host checks and records the request; the client
sends it. A client must not follow redirects, since the add-on host checked one host name
against the grant. A [capability backend](#capability-backend).

## How an extension gets in

### implementation

A library that implements one of the core's traits: `ShellKernel`, `UreqClient`, `JsonlLog`,
the providers `corduroy-providers` builds. It is not a plugin. The extension is the plugin
that registers one (`shell_kernel`, `http_client`, `provider`).

### host configuration

What the host hands the core while putting an agent together, as against plugging in: the
log's store, layers it puts in `Harness::layers` itself, protected paths. None of it is an
effect and none of it is unloaded.

### extension kind

The name by which an agent file asks for an extension the command was built with. `kind`
under `[extensions.<name>]` names one, and the sections with names of their own build one
too: `[kernels.<name>]` with `kind = "shell"` builds `shell-kernel`.

The shipped kinds are `shell-kernel`, `powershell-kernel`, `mcp`, `env-secret`,
`keyring-secret`, `chatgpt-secret`, `http-client`, `compaction-layer`, `nudges` and `page`. Kinds are compiled
in, so a new one means a [command of one's own](#command-of-ones-own).

- **Not** one of the [seven kinds of contribution](#kinds-of-contribution).

### standard

`corduroy_std::Standard`: what the shipped command carries over the core and the loop, as
one value whose *parts* can each be swapped. The parts are the extension kinds an agent file
can ask for, the extensions every agent gets, the log's store, the keyring, the sign-ins,
and whether add-ons are loaded at all. *The standard set* and *the standard extensions* mean
the same set.

- A *part* here is one swappable piece of the `Standard`. It is not a
  [part of a message](sessions.md#part-of-a-message), which lists the other meanings.

### command of one's own

A binary built from the command's library (`corduroy_cli::command::main_with`, or
`main_standard` over a changed `Standard`) with other kinds or parts. It is how an extension
kind is added. The agent file still decides which are loaded.
