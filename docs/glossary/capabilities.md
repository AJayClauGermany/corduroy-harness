# Glossary: capabilities and the add-on world

Part of the [glossary](../../GLOSSARY.md). The words for the boundary an add-on sits behind,
and for what a grant reaches. *Capability*, *grant* and *scope* are in the [top-level
file](../../GLOSSARY.md#capabilities). The sixteen capabilities, with what each is scoped
by, are in the [capabilities reference](../reference/capabilities.md).

## The add-on world

### add-on world

The WIT world `corduroy:add-on/add-on` in `wit/corduroy.wit`: the typed boundary between
the add-on host and an add-on. It has sixteen imports, each a capability, and six exports.
*The world* for short. Its version is the WIT package's (`corduroy:add-on@0.1.0`), and an
add-on host checks it when it loads an add-on.

- **Not** "the outside world", which the docs also say in the ordinary sense.

### add-on host

An extension that loads add-ons, holds them to the contract the crate `corduroy-add-on`
writes down for every one, and sandboxes them however it can
([Three tiers](../design.md#three-tiers-core-extensions-add-ons)). In code one is an
`AddOnHost`, and a kind of the `Standard` (`Standard::with_add_on_host`). It is not in the
core tier, and is in the [trusted base](project.md#trusted-base). *The add-on host*, said of
the add-on world, means `corduroy-wasm`, on wasmtime: *the WebAssembly add-on host*, the
reference one and the one the standard set ships. It loads a component, links the
interfaces the add-on was granted, implements every host function, checks each call
against the grant, and calls the add-on's exports. The *host* in *host call*, *host
function*, *host interface* and `host-error` is this, and so is the `host` module a Rust
add-on calls through (`corduroy_guest::host`).

- **Not** [the host](../../GLOSSARY.md#the-whole), which is the program that holds the
  `Harness`. The command is that program and, built with add-ons, has an add-on host
  inside it; the words say which job is meant. The add-on host checks a grant and counts
  fuel. The host hands out the grants and drives the runs.
- It is never shortened to "the host", in the docs or in a doc comment.
- Another (another WebAssembly engine, or QuickJS, V8 or RustPython for one language alone)
  is a part a command of one's own swaps or adds. An `[[add-ons]]` entry names the one it is
  loaded by with the key `runtime` (`"wasm"` when left out), which is not `host` because a
  `host` key holds host names. A prototype that is not WebAssembly, `corduroy-js`
  (JavaScript on QuickJS, the kind `x-js`), is behind a switch
  ([X36](../prototypes.md#x36-an-add-on-host-that-is-not-webassembly)). What does not
  match the decision yet is listed in F7.
- Not a [kernel](../../GLOSSARY.md#what-plugins-contribute), which runs what the model or a
  tool asks for: an add-on host runs an add-on's own code.

### component

A WebAssembly component: the built form of an add-on, a `.wasm` file. The add-on host also
takes a core module that carries component type information and wraps it, which is what a
Rust add-on builds to.

### guest

The add-on's side of the boundary, as against the add-on host's. A *guest language* is a
language add-ons are written in: Rust is the reference, and JavaScript, TypeScript and
Python have SDKs (`sdk/js`, `sdk/python`). `corduroy-guest` is the crate every Rust add-on
builds on.

### import

An interface of the world that an add-on's component uses. Each is one capability, so what
an add-on needs is what it imports, and there is no separate manifest to fall out of step;
the exceptions are `names`, which says nothing of anything but the add-on itself (what its
tools go by), and `returned`, which says what the work of the tool call it serves came to;
both are linked with no grant.
A Rust add-on imports only what it calls. A JavaScript or Python one imports every interface
of the world it was built against, so its author declares by choosing a world.

### export

A function the add-on host calls in an add-on. There are six, every add-on has all of them,
and the set is closed for all of 1.x.

| Export | Called |
| --- | --- |
| `activate` | when an instance starts, with the add-on's configuration |
| `call-tool` | for each call of one of its tools |
| `on-event` | for each event matching its subscriptions |
| `prompt-part` | before each model request, if it has prompt text |
| `gate` | at a decision point it guards |
| `handle-call` | for a call to a service it provides |

What the harness newly needs to ask an add-on goes through `handle-call`, under a service
name the harness defines.

### activate

The export that starts an add-on's instance. It returns `add-on-info`: the add-on's name
and version, its tools, the topics it subscribes to, whether it has prompt text, the
decision points it gates and the services it provides. It is called again on each fresh
instance after a trap.

- Related to, and not the same as, a fiber being [active](plugins.md#pending-active-failed).

### host call

A call from an add-on into a function of an interface it imports, which the
[add-on host](#add-on-host) implements. Every side effect of an add-on is a host call, and
every host call checks its resource against the grant's scope before it acts.

- *Call* alone may also be a tool call, a service call or a model call.

### host error

What a host call that did not succeed returns (`host-error` in the world): one of ten
cases, each with its text. `denied`, `asked` (a person was asked and has not answered,
with the ask's id), `not-found`, `exists`, `invalid`, `timed-out`, `unavailable`,
`limit`, `stopped`, and `failed` for whatever else. **Built.** The set gains no case within
1.x. [Capabilities](../reference/capabilities.md) says which call returns which.

- **Not** a `tool-error` or a `call-error`, which an add-on returns from its own exports.

### host function

One function of a host interface, as the add-on host implements it (`fs-read`'s `read`,
`http`'s `send`). There is no other kind: an extension never adds one, and what an add-on
needs from an extension goes through a [service](../../GLOSSARY.md#plugins).

### host interface

An interface of the world that the add-on host implements and an add-on imports. Each one
that is granted is a [capability](../../GLOSSARY.md#capabilities); `types`, which only
holds the shared types, is the one that is not.

### WASI

The standard system interface for WebAssembly. It is deliberately not in the linker, so an
add-on has no clock, environment, filesystem or network of its own: no *ambient authority*.
A component that imports WASI is refused at load.

### linked

An interface is linked when the add-on host makes it available to an add-on's instance. Only
granted interfaces are linked, so an add-on that imports one it was not granted never
starts. A capability granted with an [empty scope](#empty-scope) is linked and lets nothing
through.

## What a grant reaches

### resource

What a scope's patterns are matched against. It depends on the capability: an absolute
path, a kernel's name, a topic, a tool's name, a `state` key, `<service>:<method>`, a model
as `<provider>/<model>`, a secret's name, a host name, `<session>:<topic>`.

- **Not** a WIT `resource`, which is a handle type. The world has one, `credential`: see
  [handle](secrets.md#handle).

### host name

The name of a machine on a network, as a URL gives it, in lowercase and without its port:
`api.example.com`. An `http` grant is scoped by host names, and a secret's
[`hosts`](secrets.md#hosts-of-a-secret) are patterns over them. Always the two words in
prose, since [the host](../../GLOSSARY.md#the-whole) is something else.

- Keys and fields keep the short spelling: `hosts` on a secret's entry, `--hosts`,
  `Secret::hosts`, `"host"` in a `secret/refused` event. Each holds host names.

### pattern

The glob that scopes and event subscriptions are written in (`Pattern`). `*` matches within
one segment, `**` any number of segments, and a `*` by itself everything; there is no other
syntax. In a scope, a deny pattern beats an allow pattern, and its `*` crosses segments.

- *Segment:* what lies between two `/` of a path, a topic, a model's name or a session's id,
  and one label of a host name, between two `.`.
- **Not** the glob of the `find` tool, which has a syntax of its own.

### empty scope

A scope with no allow pattern (`Scope::none()`, `kernel = []` in an agent file). The
capability is linked, so the add-on starts, and every call to it is refused.

### within

`Scope::within`: a scope narrowed to what another also reaches, so that a resource must be
in both. It is how a loader passes on part of what it holds. *No amplification* is the rule
it keeps: an add-on never grants an add-on it loads more than it holds itself.

### session grants

What a session is held to, whichever plugin works for it (`SessionGrants`): for each
capability it names, a [scope](../../GLOSSARY.md) a resource has to be inside *as well as* the add-on's own
grant. It only takes away. A capability it does not name is not narrowed, where one an
add-on's grants do not name is refused. A child's are held inside its starter's. They are
part of a session's [setup](sessions.md#setup), and a thread finds them in
[the current call](tools.md#current-call) (`call::grants`, `call::permits`).

- **Not** an add-on's [grant](../../GLOSSARY.md), which gives.
- Gates are asked without them: a guard is not to be kept from seeing what it judges.

### protected path

A path no add-on can read or write through `fs-read` or `fs-write`, whatever its grant
says. The host binary and the compiled-code cache are protected from the start. The host
adds the rest with `WasmRuntime::protect`: the command adds the agent file, the log and the
person's own directory.

- It holds for add-ons only. A shell kernel is not held to it.

