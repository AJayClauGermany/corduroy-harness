# Capabilities and the add-on world

An add-on is a WebAssembly component built against the world `corduroy:add-on/add-on` in
[`wit/corduroy.wit`](../../wit/corduroy.wit). The world has sixteen **imports** that are
each a capability an add-on may be granted, two that are not (`names` and `returned`,
below), and six
**exports**, the functions the add-on provides.
There is no WASI: an add-on has no clock, filesystem, network, environment or randomness
except through these imports.

## How a grant is applied

1. **At load.** Only the interfaces the add-on was granted are linked. An add-on that imports
   one it was not granted does not start (`plugin/failed`, and `corduroy check` names it).
2. **At each call.** The add-on host resolves the resource (paths are made absolute and
   symbolic links followed) and checks it against the scope. A refusal comes back to the
   add-on as `denied` and is recorded as `capability/denied`. A refused path says where
   paths are relative to (the add-on's working directory) and nothing of what the grant
   covers: a model that made up an absolute path is told where to start from, and the
   relative path it most likely meant where there is one it may reach: a file there whose
   path ends as the refused one does, or, refused `fs-write`, the place under the working
   directory the new file would go (`compute.py` for `/tmp/compute.py`, `src/new.py` for
   `/workspace/src/new.py` where `src` is there). Calls that list (`tools.list`,
   `state.keys`, `log-read.read`) leave out what the scope does not reach rather than
   refuse.

**What a host call fails with.** Every host function that can fail returns a `host-error`,
whose case says what happened and whose text says it in words. An add-on handles the cases
it can do something about and treats the rest as `failed`:

| Case | When |
| --- | --- |
| `denied` | the grant does not cover the resource, the path is protected, or a gate or a person refused (an `add-ons` load) |
| `asked` | a person was asked whether an `add-ons` load may go ahead and has not answered; it carries the ask's `id` and `why`. Nothing was loaded: ask again once they have |
| `not-found` | a file or folder that is not there, a secret not registered, an add-on this one did not load |
| `exists` | an add-on is loaded under the name already |
| `invalid` | a URL that is not an absolute `http` or `https` one (or carries a user name), a file that is not UTF-8 text, grants that leave out what the loaded add-on imports, a credential already dropped |
| `timed-out` | a model, a request or a kernel's cell took longer than the host waits |
| `unavailable` | no kernel or model by the name, no HTTP client for the scheme, a registry the host does not lend |
| `limit` | a file over the size the host reads, a `state` key or value over its cap, too many credentials open, too many random bytes asked for, a response body over its cap |
| `stopped` | the run the call is for is stopping, so the kernel's cell was ended |
| `failed` | anything else, in words |

A tool written with an SDK that lets a host error through fails as `denied` where the host
said `denied`, and as `failed` with the host's text otherwise.

A scope is a set of allow patterns and deny patterns; deny wins. `*` matches
within one segment and `**` across them (by `/`, or by `.` in a host name), and a `*` by itself
everything. A scope with no allow patterns links the interface but lets nothing
through. See [Grants](agent-file.md#grants) for how to write one in the agent file.

## The imports

| Capability | Lets an add-on | Scope matches | Example grant |
| --- | --- | --- | --- |
| `fs-read` | read text files (`read`), list directories (`list`) | absolute path | `["{workspace}/**"]` |
| `fs-write` | create or replace (`write`, making parent directories) and delete (`remove`) files | absolute path | `{ allow = ["{workspace}/**"], deny = ["{workspace}/.git/**"] }` |
| `kernel` | run code in a long-lived kernel (`exec`, with a timeout); gets output, status and whether output was cut | kernel name | `"shell"` |
| `events` | publish an event (`emit`); `state/*` topics and `message` are refused | topic | `"skills/*"` |
| `log` | write a diagnostic line, recorded as `plugin/log` (16 KiB each) | level: `debug`, `info`, `warn`, `error` | `"*"` |
| `clock` | wall-clock time (`now`), and a monotonic clock starting with the instance | `wall`, `monotonic` | `"*"` |
| `random` | bytes from the add-on host's secure generator (64 KiB per call) | `secure` | `"secure"` |
| `tools` | list and call other plugins' tools, through the gates | tool name | `["read", "tree"]` |
| `state` | a durable key-value store of its own (`get`, `set`, `remove`, `keys`), kept on the log | key | `"*"` |
| `service` | call a service another plugin provides | `<service>:<method>`; a service's name alone is every method of it, and neither name may hold a `:` | `"sessions"`, `"sessions:start"` |
| `add-ons` | load and unload add-ons as its children, granting no more than it holds | the loaded add-on's name | `"*"` |
| `llm` | one completion from a model of a [provider](agent-file.md#providersname), recorded as `llm/request` and `llm/response` with what it cost | model, as `<provider>/<model>` | `"main/claude-haiku-5-5"`, `"main/*"` |
| `secret` | an opaque handle to a named credential, never its value | secret name | `"github"` |
| `http` | an HTTP request through the host's client, which writes credentials in and follows no redirects | host name | `"api.github.com"` |
| `log-read` | read events of any session, by topic, in pages of up to 1000 | `<session>:<topic>` (session percent-encodes `%` and `:`; empty for harness events) | `["*:message", "*:session/start"]` |
| `session` | which session and tool call it is serving, whether the run was asked to stop, and how much the call's result may take | session id | `"*"` |

Two more interfaces are not capabilities, and are linked for every add-on that imports them
with no grant, since they reach nothing outside the add-on and the call it serves.

**`names`** is what the add-on host says of the add-on itself. Its `tool(name)` is
the name the add-on's tool `name` (as `activate` lists it) goes by: the one the model calls
it by and its `tool/*` events and a gate's request say, `<add-on>__<tool>` or the bare name
the agent file's [`[tools]`](agent-file.md#tools) gives it. An add-on that names its own
tools to the model, or looks for its own calls among events, asks it rather than writing a
name down. It holds for the life of the instance: an add-on whose names change is loaded
again.

**`returned`** is where an add-on says what the work of the tool call it is serving came to.
Its `report(code, success)` takes the tool's own `code` (an exit status, an HTTP status)
and, only where the tool can tell, whether that was a `success`, each optional. The call
stays a success, the model is shown the blocks `call-tool` returns and not this, and the
call's `tool/result` records it as [`"returned"`](events.md). The last said during a call
holds; outside a tool call, or when the call returns a `tool-error`, it is dropped. The
shipped `bash` says its exit status so, as a code alone.

Whatever a grant says:

- **The session must allow it too.** A session may be [started](../how-to/share-a-service.md)
  with less than the agent has. Then what an add-on does for it (a call of its tools, its
  prompt part, an event of that session it hears) has to be inside the add-on's grant and
  inside what the session is held to, which is refused as `denied` and recorded as
  `capability/denied`, like any refusal. A session held to less than the agent in anything
  but `tools` and `kernel` is refused a kernel, since no kernel holds a session's cells yet.
  Its model is offered only the tools its `tools` scope reaches. The grants of an add-on
  loaded for it are narrowed to it.
- **Protected paths** (the host binary, the compiled-code cache, and, in the `corduroy`
  command, the agent file and the log) are refused to `fs-read` and `fs-write`.
- **Cascades end.** An add-on is not called for an event more than 16 causes deep.
- **Each call is metered:** a fuel budget per call, and capped memory per instance.
- **Outbound waits are bounded:** `llm` and `http` give up after a limit the add-on host
  sets (two minutes, or the add-on's [`wait_seconds`](agent-file.md#add-ons)).

## The exports

Every add-on exports all six; the SDKs supply a default for each but `activate`.

| Export | Called | Returns |
| --- | --- | --- |
| `activate(config)` | when the add-on starts, and again on a fresh instance after a trap | `add-on-info`: its name and version, tools, event subscriptions, whether it has prompt text, the decision points it gates, the services it provides; or an error, and it does not start |
| `call-tool(name, input)` | for each call of one of its tools; `input` is JSON | a list of content blocks (text, images), or a `tool-error`: `unknown-tool`, `invalid-input`, `failed`, `denied`; either way the model sees it |
| `on-event(event)` | for each event whose topic matches one of its subscriptions, after the event is stored, in every session and with no grant asked; with [`hearing = "granted"`](agent-file.md#experimental) (a prototype), only what its `log-read` grant reaches, its own topics and its own tools' `tool/*` events | nothing: events never return values |
| `prompt-part()` | before each model request, if it said it has prompt text | text for the system prompt, or none |
| `gate(point, request)` | at a decision point it gates; `request` is JSON | `allow`, `ask(reason)` or `deny(reason)`. The strictest answer of all gates wins. A gate that traps denies |
| `handle-call(call)` | for a call to a service it provides, with the caller's name | JSON text, or a `call-error`: `unknown`, `invalid-input`, `failed`, `denied` |

Two rules are checked from the component's imports at activation: an add-on that gates
`tool/call` may not import `tools`, and one that gates `add-on/load` may not import
`add-ons` (each would be asked about its own calls).

## Tool specs

Each tool an add-on lists in `add-on-info` has:

| Field | Meaning |
| --- | --- |
| `name`, `description` | what the model sees |
| `input-schema` | JSON Schema of the input object, as JSON text |
| `read-only` | it only looks and changes nothing. Gates such as `approval` in `smart` mode let these through without asking |
| `replay-safe` | calling it twice is the same as once, so a call that was running when the process died may simply be made again |

## Decision points

A gate is asked only at a declared point. The core declares three, the loop one, and an
extension may declare more (`corduroy check` lists them under `points`).

| Point | Asked | Request |
| --- | --- | --- |
| `tool/call` | before each tool call, the model's or an add-on's | `{"session", "id", "tool", "input", "read-only", "caller"}`; `caller` is `agent` or `plugin:<name>` |
| `add-on/load` | before an add-on loads another | the loader, the child's name, the SHA-256 of its component, the capabilities it imports and the grants requested; `loaders`, every add-on whose load led to this one, top first; and where [`guards = "declared"`](agent-file.md#experimental), `guards`, the points it may guard (prototypes: [X39](../prototypes.md#x39-a-guard-declared-before-it-starts)) |
| `tool/name` | before a bare name goes to a tool other than the one that last held it, where the new tool's input schema is not the same in shape as the one the model was last shown under the name | `{"name", "tool", "was", "input_schema", "shown_schema"}`: the bare name, the tool it would go to and the one that held it, by full names, and the two schemas. Unlike every other point, the name moves only if a gate allows it: with no gate's answer it does not, and the add-on that would take it does not start. Schemas are the same in shape where they are equal once `description`, `title` and `$comment` are left out and `required`, `enum` and `type` lists are sorted |
| `session/start` | before the `sessions` service starts a child session | `{"session", "parent", "starter", "task", "with"}`: the id the session would have, the session whose tool call starts it, who asks (`plugin:<name>`) and what it is for. A [prototype](../prototypes.md#x5-the-decision-point-before-a-session-starts): the request gains what a session is started with as that is built |

An ask from an add-on's own tool call, at `add-on/load`, at `tool/name` or at `session/start` is a denial:
nobody is there to answer it. A host other than the command, a program that embeds the
harness, can take a person's answers at the last two ([a
prototype](../prototypes.md#x9-an-ask-that-reaches-a-person-anywhere)); the `corduroy`
command does not yet.

## Versioning

The package is `corduroy:add-on@0.1.0`. Before 1.0 an add-on host loads only add-ons built
for its own version of the world. It reads the version from what an add-on imports and
refuses one built for another when it is loaded, naming both:

```text
not a valid add-on: it was built for the add-on world corduroy:add-on@0.2.0 and this add-on
host's is corduroy:add-on@0.1.0: before 1.0 an add-on host loads only add-ons built for its
own version. Build it again, against this add-on host's world
```

A patch version (`0.1.1`) changes wording and no shape, so it loads.

From 1.0, an add-on that is already built loads on every 1.x add-on host. A minor version
adds a capability, or a function to one where its grant already covers what the function
does; neither breaks an existing add-on. Changing an export, a shared type or a function
that exists is a new major version. A newer add-on on an older add-on host loads only if
everything it imports is there, and is otherwise refused at load with the version it was
built for, the add-on host's and what is missing. See [How the add-on world
grows](../design.md#how-the-add-on-world-grows).
