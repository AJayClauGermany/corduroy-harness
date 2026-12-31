# Glossary

The words this project uses with a meaning of its own. Many are ordinary words given a
narrow sense, and some mean two things. This page has the few that everything else is said
in: read it after `CLAUDE.md`, and it is enough to follow the code and the docs. Every other
word is in a file for its topic, listed under [Topics](#topics): read the one for what you
are working on.

A word is defined in one place only, here or in its topic's file. An entry describes the
code as it is unless it says **planned**, **decided, not built** or **prototype**. Where
the glossary and the code or the [design record](docs/design.md) disagree, the glossary is
what is wrong.

## The whole

| Word | Means here |
| --- | --- |
| **agent** | One configured whole that a person talks to: a plugin tree, an event stream and a loop around a model, as one agent file describes it (`Harness` in code). Not the event source `agent`, which is the model alone. A *sub-agent* is a child session of the same agent. |
| **person** | The human who uses an agent. The docs say *the person* and not "the user", because `user` is taken: it is an event source and a message role ([user](docs/glossary/log.md#user)). |
| **harness** | What runs one agent and is not a plugin: the core, the loop and the add-on host at work, held by a host as one `Harness` value. "The harness records" and "the harness asks the gates" mean this, and what it records has the source `harness`. Not this project, which is *corduroy*, and not the crate `corduroy-harness`, which is *the loop*. *A harness*, said of any, is the sort of program corduroy is: other projects are harnesses too, and one of them can be a [connected harness](docs/glossary/project.md#connected-harness). |
| **host** | The program that holds a `Harness`: it puts the agent together, opens the log and drives the runs. The `corduroy` command is one, and a program that embeds the harness is another. Said on its own, *the host* means this and nothing else. Three other things carry the word only inside a longer name, and are never called "the host": the [add-on host](docs/glossary/capabilities.md#add-on-host) (`corduroy-wasm`, with its *host calls*, *host functions* and *host interfaces*), a [host name](docs/glossary/capabilities.md#host-name) on a network, and the [script host](docs/glossary/add-ons.md#script-host). What the harness records has the source `harness`, which a log written before schema version 4 spells `host`: see [source](docs/glossary/log.md#source). |
| **core** | (1) The crate `corduroy-core`: the plugin tree, capabilities, the event stream, the registries and their traits. "The core is frozen at 1.0" means this. (2) The core *tier*: what is always there and cannot be unloaded, which is `corduroy-core`, the two crates that hold what some plugins share (`corduroy-backends`, `corduroy-add-on`), the add-on world and the loop (`corduroy-harness`). With the [add-on hosts](docs/glossary/capabilities.md#add-on-host) a command loads, which are extensions, it is the trusted base: the code that enforces the rules whatever the plugins become. Only sense 1 is what freezes. |

## Plugins

| Word | Means here |
| --- | --- |
| **plugin** | Anything plugged into the core through `corduroy_core::Plugin` and unplugged again, leaving nothing behind. There are two sorts, extensions and add-ons, told apart by how they get in and not by what they contribute. The word is for what holds of both: what only an add-on does is said of an *add-on*, and what only an extension does of an *extension*. An identifier follows the same rule, so `plugin/activated` and the source `plugin:<name>` are about either sort, and `[[add-ons]]`, `add-on/load` and `WasmAddOn` about add-ons alone. |
| **extension** | A plugin compiled into the command: native Rust, trusted with the host's authority and checked by nothing. It gets in by rebuilding the command, and the agent file then turns it on by its *kind*, the name it was built in under (`shell-kernel`, `mcp`). |
| **add-on** | A plugin an [add-on host](docs/glossary/capabilities.md#add-on-host) loads: plugged in as a file, at start or while the agent runs, with nothing rebuilt. Its reference form is a WebAssembly component, a `.wasm` file, the only form the command ships. It holds no authority beyond its grants. Anything a third party or the agent itself wrote is one. Written `add-on` in prose, in the agent file and in topics, `add_on` and `AddOn` in code. |
| **effect** | Something a plugin set up through its `Context`, recorded with the function that undoes it: a tool registered, a value provided, a listener. Unloading a plugin runs its effects backwards. The loop's `Effect` is unrelated: see [effect (of a step)](docs/glossary/loop.md#effect-of-a-step). |
| **service** | Something a plugin offers to be called by name, with a method and a JSON payload, and told its caller's name: a `Service` in the `Services` registry. It is how plugins call each other across the WebAssembly boundary. `sessions` and `compaction` are services, and a `service` grant names one. Not a [provision](docs/glossary/plugins.md#provision), which is a typed value extensions share under a name, as the registries are. |

The rest: [plugins](docs/glossary/plugins.md), [add-ons](docs/glossary/add-ons.md).

## Capabilities

**Can** and **may** answer different questions. A capability and its grant define what an
add-on **can** do. At a decision point, gates decide whether a particular action **may**
proceed. See the [file read example](docs/explanation/security-model.md#capabilities-grants-and-gates).

| Word | Means here |
| --- | --- |
| **capability** | One host interface of the add-on world (`wit/corduroy.wit`, the typed boundary between the add-on host and an add-on) that an add-on may import: `fs-read`, `kernel`, `http` and thirteen more. An add-on reaches nothing any other way. Capabilities are for add-ons only: an extension is checked by nothing. |
| **grant** | A capability given to an add-on together with its scope (the `grants` of an `[[add-ons]]` entry). An add-on that imports a capability it was not granted never starts. |
| **scope** | What a grant reaches: allow and deny patterns over a capability's resources, where deny wins (`Scope`). Every host call is checked against it. Not what a thread is being called for, which is the [current call](docs/glossary/tools.md#current-call). |

The rest: [capabilities](docs/glossary/capabilities.md).

## What plugins contribute

| Word | Means here |
| --- | --- |
| **tool** | Something the model can ask the harness to do, registered by a plugin under a name. The harness has none of its own. A tool that fails gives an error result that goes back to the model: it is data, not a failure of the run. |
| **kernel** | A long-lived interpreter that keeps its state between calls: in what ships, a persistent shell. It is also the only way a process is started. Not the operating system's kernel, and not a sandbox: which kernel an add-on may use is the security decision. |
| **gate** | A plugin asked, before something happens, whether it may. It is asked at a *decision point* (`tool/call`, `add-on/load`, `session/start`) and answers with a *verdict*: allow, ask or deny. The strictest verdict wins and is recorded before the thing happens. Gates decide, and events only observe. |
| **model** | Something a loop or plugin can ask for a result, such as a decision, an embedding or a written answer. A [run can finish without one](docs/design.md#what-it-is-for). A plugin or grant names one as `<provider>/<model>`. A model is never trusted. The limits are on what its tools reach. |
| **provider** | A named source of models: a `[providers.<name>]` entry of the agent file, which the loop asks by name on every request. Not the *provider of a service*, which is whichever plugin provides it. |

The rest: [tools](docs/glossary/tools.md), [kernels](docs/glossary/kernels.md),
[gates](docs/glossary/gates.md), [models](docs/glossary/models.md),
[secrets](docs/glossary/secrets.md).

## The log

| Word | Means here |
| --- | --- |
| **event** | One thing that happened, on the event stream. It has an id, a time, a source (who produced it), a topic (what kind of event it is, such as `tool/result`) and a payload (its body), and where they apply a session and a cause (the earlier event it answers). Whoever emits one gets nothing back. |
| **commit** | A batch of events stored whole or not at all, before any listener or the next step sees them. The effects of one step of the loop are one commit, and each tool call adds commits of its own (its trail). Not a git commit. |
| **log** | (1) *The log*: everything committed, as it is kept (`.corduroy/log.jsonl` for the command). The *event stream* is the log in the running process, a *store* is what keeps it durably, and the *record* is the same thing taken as an account of what happened. (2) `Log`, the trait a store implements. (3) The `log` capability: a diagnostic line an add-on writes. The `log-read` capability reads the log in the first sense. |

The rest: [the log](docs/glossary/log.md).

## Sessions and runs

| Word | Means here |
| --- | --- |
| **session** | One conversation among the many a log holds, with an id (`20261227-035512-7f3a9c`, or a name the person gives). Every event of a run names its session. It is the unit of concurrency: inside one there is one run and one step at a time. It outlives any number of processes. |
| **run** | The work one message starts, from that `message` to the `run/end` that says how it ended: a series of steps over one session. A session has at most one run under way, and a run usually spans one turn. |
| **turn** | (1) *The current turn*: the messages from the last one a person wrote on. (2) A *model turn*: one answer of the model's within it, which is what `max_turns` and the ending `turn-limit` count. A run ends with `run/end`, which a log written before schema version 4 calls `turn/end`. |
| **step** | (1) One pass of the loop: it tries what it has in order (the gates, the tool calls, the model, the layers asked at each), the first that does something is the step, and its effects are one commit. (2) In a conversation: one answer of the model's together with the results of the calls it asked for. A model turn is that answer alone. |
| **loop** | (1) The agent loop: steps taken until the run ends or waits. *The loop* is also the crate `corduroy-harness`. (2) A `Loop`: what one step does, registered by name and looked up on every step. An *operation* is one step added to the standard loop. What every run must keep (a stop, a wait, the recorded end) stays in the harness, outside any `Loop`. |
| **signal** | A named event that brings a waiting tool call its result. A child session's end is one. The wait is in the log, so it outlives the process. Not an operating system's signal. |

The rest: [sessions](docs/glossary/sessions.md), [runs](docs/glossary/runs.md),
[the loop](docs/glossary/loop.md).

## An agent on disk

| Word | Means here |
| --- | --- |
| **agent file** | `corduroy.toml`: one TOML file describing everything one agent can do: its model, providers, kernels, secrets and extensions, and its add-ons with what each is granted. One file is one whole agent. |
| **workspace** | The folder an agent works in (`--workspace`, `{workspace}`), where `.corduroy/` is kept. Grants bound the file tools to it. A shell kernel is not bound by it. Not a Cargo workspace. |

The rest: [the command and the agent file](docs/glossary/command.md),
[front ends](docs/glossary/front-ends.md).

## How settled something is

| Word | Means here |
| --- | --- |
| **built, planned** | The design record's marks. *Built*: in the code, as described. *Planned*: where the design is going, not the code. *Decided, not built*: the question is answered and the answer is not yet in the code. A sentence with no mark describes the code. |
| **prototype** | One possible answer to a question that is still open, built to be tried. It decides nothing, is promised to nobody, and is listed in `docs/prototypes.md` (X-numbered). Many can be turned on for one agent by a [switch](docs/glossary/command.md#switch) of its agent file. |
| **frozen, stable** | The two levels a contract holds at from 1.0. *Frozen*: closed, growing only where that was marked beforehand (`corduroy-core`; the add-on world's exports, which are what the add-on host calls in an add-on). *Stable*: changes only by adding (the world's imports, which are the capabilities; the loop's traits; the log; the agent file). Before 1.0 nothing is frozen. |

The rest: [the project's own words](docs/glossary/project.md).

## Topics

Every other word, by the topic it belongs to. Words of one topic are kept together, so
work on a topic reads and changes one file.

| Topic | Its words |
| --- | --- |
| [Plugins](docs/glossary/plugins.md) | plugin tree, fiber, context, emitter, apply, inject, provide, provision, pending, active, failed, suspend, dispose, replace, settle, request (to the tree), name, reserved names, no impersonation, child plugin, registry, authority does not travel, reach, kinds of contribution (harness kinds), capability backend, prompt part, HTTP client, implementation, host configuration, extension kind, standard, command of one's own |
| [Capabilities](docs/glossary/capabilities.md) | add-on world, add-on host, component, guest, import, export, activate, host call, host error, host function, host interface, WASI, linked, resource, host name, pattern, empty scope, within, session grants, protected path |
| [Add-ons](docs/glossary/add-ons.md) | instance, blueprint, trap, restart, memory (of an instance), state, fuel, limits, cascade, re-entry, missed event, script host, automation, package, manifest, promote, shipped add-on, add-on path, skill, hint file, memory (saved) |
| [Kernels](docs/glossary/kernels.md) | cell, spawn, plain variables, plain shell, confined shell, unheld, sandbox |
| [Tools](docs/glossary/tools.md) | core tools, tool belt, tool call, trail, current call, progress report, call failure, returned, read-only, replay-safe, content block, result budget, cut, bare name, move (of a bare name), MCP server |
| [Gates](docs/glossary/gates.md) | hook, decision point, declare, request (to a gate), caller, verdict, strictest wins, decision, fail closed, a gate does not make tool calls, ask, answer, ask at any point, policy, guard, permission mode, unattended run, rewrite |
| [Models](docs/glossary/models.md) | model request, `Provider` and `Model`, model name, provider kind, gateway, completion, scripted provider, oi-kit, usage, stop reason, retry, model description, context, token, shown, piece, live channel, checkpoint |
| [Secrets](docs/glossary/secrets.md) | secret, credential, handle, reveal, stands, hosts, keyring, env secret, sign-in, keep, vault, `secrets set` and `login`, absent, masked, passed through |
| [The log](docs/glossary/log.md) | event stream, store, record, schema version, from memory, topic, payload, source, user, cause, via, event of no session, batch, commit then deliver, listener, replay, removal, process start, read alongside |
| [Sessions](docs/glossary/sessions.md) | session id, parent, unit of concurrency, child session, setup, sub-agent, starter, sessions service, branch, conversation, message, message id, projection, role, part, thinking |
| [Runs](docs/glossary/runs.md) | unfinished, interrupted, waiting, ending, failure kind, limits of a run, wait, placeholder, brought, errand, stop, queue, resume, restart |
| [The loop](docs/glossary/loop.md) | standard loop, loop of an add-on, parts of a run, answer set aside, layer, due, step result, effect (of a step), journal, compaction, shaping, nudge, timer (the host's) |
| [The command and the agent file](docs/glossary/command.md) | command, `check` and `doctor`, `continue` and `stop`, `log` and `report`, `init`, `acp`, chat command, saved prompt, answer and progress, exit code, entry, read again, kind, key, placeholder, default agent, data directory, switch, account level, project level, request (of a workspace) |
| [Front ends](docs/glossary/front-ends.md) | front end, terminal, page, Agent Client Protocol, token, outside, drive, arrival, take on |
| [The project's own words](docs/glossary/project.md) | 1.0, freeze, contract, marked for growth, promise, direction, changed from the plan, decided against, open question, decided since, settled, what is missing, as it stands, trial, spike, proof, demonstration, two uses, property that leads, six guarantees, trusted base, tier, coding task, Goose baseline, table stakes, test-driven pair, six inspirations, connected harness, code mode, shipped, embed, web page, eval, outcome, local model, conformance, root workspace, definition of done |

## Words that are not what they seem

Each of these means more than one thing in this repository, or something else outside it.
Its entry says which meanings there are. Find the word in the tables above or in the Topics
table; where the entry goes by another name, that name is in parentheses.

agent, answer, ask, budget (result budget), call (tool call), check, commit, compaction,
context, core, cut, effect, entry, environment (source), harness, host, instance,
interrupted, keep, kernel, kind, limit (limits of a run), log, loop, memory, model, package,
page, part, piece, placeholder, progress (answer and progress), provider, queue,
replay, request (model request), restart, scope, service, session, settle, shape (shaping),
signal, source, state, step, stop, store, switch, tier, token, trial, turn, user, wait
(waiting),
workspace, world (add-on world).

## Adding a word

A word that is new, or whose meaning has moved, gets its entry in the same change: in its
topic's file, with its name added to that topic's row above. A word that would mean a
second thing is given a longer name instead (*add-on host*, *host name*), so that the
short word keeps one meaning; where a second meaning is already in the code, the entry
says so and which is meant where. A word comes onto this page
only if the rest cannot be read without it. An entry says what the word means here in a
sentence or two, what it is **not**, and what carries it in the code.
