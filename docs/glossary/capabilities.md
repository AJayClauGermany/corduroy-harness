# Glossary: capabilities and the plugin world

Part of the [glossary](../../GLOSSARY.md). The words for the boundary an add-on sits behind,
and for what a grant reaches. *Capability*, *grant* and *scope* are in the [top-level
file](../../GLOSSARY.md#capabilities). The sixteen capabilities, with what each is scoped
by, are in the [capabilities reference](../reference/capabilities.md).

## The plugin world

### plugin world

The WIT world `corduroy:plugin/plugin` in `wit/corduroy.wit`: the typed boundary between
the host and an add-on. It has sixteen imports, each a capability, and six exports. *The
world* for short. Its version is the WIT package's (`corduroy:plugin@0.1.0`), and a host
checks it when it loads an add-on.

- **Not** "the outside world", which the docs also say in the ordinary sense.

### component

A WebAssembly component: the built form of an add-on, a `.wasm` file. The host also takes a
core module that carries component type information and wraps it, which is what a Rust
add-on builds to.

### guest

The add-on's side of the boundary, as against the host's. A *guest language* is a language
add-ons are written in: Rust is the reference, and JavaScript, TypeScript and Python have
SDKs (`sdk/js`, `sdk/python`). `corduroy-guest` is the crate every Rust add-on builds on.

### import

An interface of the world that an add-on's component uses. Each is one capability, so what
an add-on needs is what it imports, and there is no separate manifest to fall out of step.
A Rust add-on imports only what it calls. A JavaScript or Python one imports every interface
of the world it was built against, so its author declares by choosing a world.

### export

A function the host calls in an add-on. There are six, every add-on has all of them, and
the set is closed for all of 1.x.

| Export | Called |
| --- | --- |
| `activate` | when an instance starts, with the add-on's configuration |
| `call-tool` | for each call of one of its tools |
| `on-event` | for each event matching its subscriptions |
| `prompt-part` | before each model request, if it has prompt text |
| `gate` | at a decision point it guards |
| `handle-call` | for a call to a service it provides |

What the host newly needs to ask an add-on goes through `handle-call`, under a service name
the harness defines.

### activate

The export that starts an add-on's instance. It returns `plugin-info`: the add-on's name
and version, its tools, the topics it subscribes to, whether it has prompt text, the
decision points it gates and the services it provides. It is called again on each fresh
instance after a trap.

- Related to, and not the same as, a fiber being [active](plugins.md#pending-active-failed).

### host call

A call from an add-on into a function of an interface it imports, which the WebAssembly
host implements (a *host function*). Every side effect of an add-on is a host call, and
every host call checks its resource against the grant's scope before it acts.

### WASI

The standard system interface for WebAssembly. It is deliberately not in the linker, so an
add-on has no clock, environment, filesystem or network of its own: no *ambient authority*.
A component that imports WASI is refused at load.

### linked

An interface is linked when the host makes it available to an add-on's instance. Only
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

### pattern

The glob that scopes and event subscriptions are written in (`Pattern`). `*` matches any
run of characters, `/` and `.` included, and there is no other syntax. In a scope, a deny
pattern beats an allow pattern.

- **Decided, not built:** `*` within one segment and `**` across segments, with a host's
  name read label by label ([Capabilities](../design.md#capabilities)).
- **Not** the glob of the `find` tool, which has a syntax of its own.

### empty scope

A scope with no allow pattern (`Scope::none()`, `kernel = []` in an agent file). The
capability is linked, so the add-on starts, and every call to it is refused.

### within

`Scope::within`: a scope narrowed to what another also reaches, so that a resource must be
in both. It is how a loader passes on part of what it holds. *No amplification* is the rule
it keeps: a plugin never grants a plugin it loads more than it holds itself.

### protected path

A path no add-on can read or write through `fs-read` or `fs-write`, whatever its grant
says. The host binary and the compiled-code cache are protected from the start. The host
adds the rest with `WasmRuntime::protect`: the command adds the agent file, the log and the
person's own directory.

- It holds for add-ons only. A shell kernel is not held to it.

## Rules the boundary keeps

### no impersonation

The rule that a plugin cannot take another's identity. A plugin's stored state and its
place as a caller go by [name](plugins.md#name), so the tree never applies a plugin whose
name another loaded plugin holds.

### authority does not travel

A service acts with the grants of the plugin that provides it, never the caller's. So
providing a service is a deliberate grant of some of the provider's power to whoever may
call it, and the `service` scope says who may.
