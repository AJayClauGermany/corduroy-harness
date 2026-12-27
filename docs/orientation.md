# Orientation: ten minutes before the open questions

A short read to get the whole project in your head before answering an entry in
[Open questions](open-questions.md). It replaces nothing: the [glossary](../GLOSSARY.md)
defines the words, [Concepts](explanation/concepts.md) explains the model and the
[design record](design.md) holds the decisions. Where this page and those disagree, this
page is what is wrong.

## The idea in three sentences

corduroy is a small harness you can trust to build and maintain itself. A small fixed
**core** holds the rules (what is logged, what is checked, who may do what) and ships no
tool and no prompt of its own; everything an agent can actually do is a **plugin**. Because
a plugin can be sandboxed and unplugged cleanly, the agent can be allowed to write its own,
and so grow into the helper your work needs.

Three properties make that safe, and the first one leads:

1. **An add-on can do only what it was granted.** You approve *what a thing may do*, not
   how it works.
2. **A plugin leaves nothing behind when unloaded.** That is the undo.
3. **The run is durable.** Everything is in the log first, so a run can be stopped, read
   and picked up again.

## The three tiers

The one distinction to hold on to: the tiers are told apart by **how something gets in**,
not by what it does. Trust follows from that.

| Tier | What it is | Gets in by | Trusted with | Examples |
| --- | --- | --- | --- | --- |
| **Core** | the contract and the rule-keeper | always there | everything | `corduroy-core` (with the contract every add-on host keeps), the add-on world (`wit/corduroy.wit`), the loop |
| **Extension** | a plugin compiled into the command, in Rust | rebuilding the command; the agent file turns it on by *kind* | the host's full authority; checked by nothing | shell kernel, model providers, MCP, HTTP client, keyring secrets, the page; the WebAssembly add-on host (`corduroy-wasm`), which an `[[add-ons]]` entry picks by `runtime` |
| **Add-on** | a plugin an add-on host loads: here, a WebAssembly component | dropping in a `.wasm` file, at start or mid-run | only its grants | `pi-tools` (read, write, edit, bash), `approval`, `skills`, `todo`, `memory`, `compact`, `subagents` |

*Plugin* means either of the last two. Rules of thumb:

- **Add-on by default**, and always for anything a third party or the agent wrote.
- **Extension only** when native code is needed: starting a process, opening a socket,
  holding a secret's value.
- An extension never widens the sandbox. It gives add-ons **something to ask** (a
  service), never more authority.
- A name says which it means: *plugin* where either sort does (`plugin/activated`,
  `plugin:<name>`), *add-on* where only an add-on does (`[[add-ons]]`, `add-on/load`, the
  `add-ons` capability).

Some things are in none of the tiers: the **host** (the `corduroy` command, which
assembles an agent from the agent file and drives its runs), the log's **store**, and data
that plugins manage (skills, memories).

## How the parts connect

```
   the person ── terminal / page (front ends) ──┐
                                                ▼
   agent file ──► HOST (the corduroy command): assembles and drives
   corduroy.toml          │
                          ▼
            ┌──────── the LOOP (corduroy-harness) ────────┐
            │ step: operations → gates → tools → model    │
            │ each step's effects = one commit to the log │
            └──────┬──────────────────────────────┬───────┘
                   ▼                              ▼
        CORE (corduroy-core)                 EVENT STREAM ──► store (log.jsonl)
        plugin tree + registries
        (tools, prompt parts, gates, services,
         models, kernels, secrets; HTTP clients)
              ▲                    ▲
     extensions (native)     add-ons (.wasm), through the
     register directly       add-on host, which links
                             only the granted capabilities
```

Read it as: the core is a set of empty **registries**; plugins fill them; the loop reads
them on every step; everything that happens is written to the log before anyone sees it.

## What one run looks like

1. The person sends a message to a **session** (one conversation; the command starts a new one each time).
   That starts a **run**.
2. The loop takes **steps**. Each step does the first thing that applies: an operation,
   asking the gates about a pending tool call, running the tool calls, or asking the model.
3. Before a tool runs, the **gates** are asked at the decision point `tool/call`. They
   answer allow, ask or deny, and the strictest wins. *Ask* makes the run wait for the
   person, possibly for days.
4. The tool runs. If it is an add-on's, every host call it makes (read a file, run a
   command in a **kernel**) is checked against its **grant**'s **scope**.
5. The step's events go to the log as one **commit**. Then listeners and the next step
   see them.
6. The run ends with `run/end`, or it waits (for a person, or for a **signal** such as a
   child session ending). A wait is in the log, so it survives the process dying.

## The words that trip people up

| Word | Hold on to |
| --- | --- |
| **the person** | The human. Never "the user": `user` is an event source and a message role. |
| **agent** | The whole configured thing one agent file describes. Not just the model. |
| **host** | The program holding the harness (the command), and only that. `corduroy-wasm` is *the add-on host*, a name on a network is a *host name*, and what the harness itself records has the event source `harness`. |
| **core** | Either the crate `corduroy-core` (the thing that *freezes*) or the core tier (crate + add-on world + loop; with the add-on hosts, the trusted base). |
| **capability / grant / scope** | A capability is one host interface an add-on may import (sixteen today). A grant gives one to an add-on. The scope is its allow and deny patterns; deny wins. Add-ons only. |
| **effect** | Something a plugin registered, with its undo. Unloading runs them backwards. |
| **service** | How plugins call each other across the sandbox: a name, a method, JSON in and out. `sessions` and `compaction` are services. |
| **kernel** | A long-lived interpreter (the shell). The only way a process is started. Not a sandbox by itself. |
| **gate vs event** | A gate is *asked* and decides before something happens. An event is *told* afterwards and returns nothing. |
| **session / run / step / turn** | Session: a conversation. Run: the work one message starts. Step: one pass of the loop, one commit. Turn: one answer of the model's (what `max_turns` counts). |
| **commit** | A batch of events stored whole, before anyone sees them. Not a git commit. |
| **frozen / stable** | Frozen: closed for good, growing only where marked beforehand. Stable: changes only by adding. |
| **built / planned / decided, not built** | How far the code is. An unmarked sentence describes the code. |
| **prototype** | One possible answer, built to be tried behind a switch. It decides nothing. |

## What is already decided

These are settled. An open question is answered *inside* them, not against them.

**Purpose**

- It is written first for its author's own use. Wide adoption is not a goal of 1.0.
- 1.0 is measured against two uses: an agent at a terminal that extends itself, and one
  agent growing into several that cooperate (the test-driven pair: one writes tests, one
  writes code, neither sees the other's).
- It should work with any model, small local ones included. A working goal, not a promise.
- It is a harness to use, not a kit. Tools may come over MCP; add-ons are for what a tool
  cannot be (a gate, prompt text, a listener, a service, the shape of the loop).

**The freeze**

- At 1.0 `corduroy-core` and the add-on world's **exports** are **frozen**. The
  capabilities (imports), the loop's traits, the log and the agent file are **stable**.
- The kinds of thing a plugin contributes are **closed at seven**: four harness kinds
  (tools, prompt parts, gates, services) and three capability backends (models, kernels,
  secrets). HTTP clients are part of the add-on contract, not a kind. Anything new is a
  service an extension provides.
- The add-on world's exports are **closed at six** (`activate`, `call-tool`, `on-event`,
  `prompt-part`, `gate`, `handle-call`). New asks of an add-on go through `handle-call`.
- New capabilities can be added after 1.0; an add-on built for 1.0 loads on every 1.x.
- The freeze waits on four proofs: a sandboxed kernel, another harness connected as a
  plugin (over the Agent Client Protocol), a second store for the log, and the test-driven
  pair end to end.

**How it behaves**

- The log is the record. The conversation, the sessions and whether a run is unfinished
  are all rebuilt from it. Commit first, deliver after.
- The core's traits are synchronous: called and waited for.
- A plugin asks a model as a function (no tools). Anything that *acts* is a session the
  harness runs, with its gates, trail, waits and stop.
- A tool failure is data that goes back to the model. Only a model failure or a broken
  pipeline fails a run.
- Secrets never reach an add-on or the log; an add-on holds a handle, never the value.
- The safe choice is the default: a secret is kept in the keyring unless the agent file
  says otherwise, and there is no silent fallback.
- A front end (terminal, page) is an extension. It records what the person did; the host
  drives the run.

## Reading an open question

Each entry in [Open questions](open-questions.md) has a letter for the part it touches
(P purpose, A the freeze, B core types, C the log, D gates and capabilities, E the add-on
world, F the add-on host, G the loop and extensions, H the command and agent file,
I add-ons and SDKs). It says what must be decided, why it cannot wait, where the code
stands, and a *direction*: a recommendation to argue with, not a decision.

Questions worth asking of any entry:

1. **Which tier does it land in?** A core answer is permanent. An extension or add-on
   answer can change later. Prefer the outermost tier that works.
2. **Is it frozen or stable?** If frozen, the choice is for good: is the place marked for
   growth, or should it be?
3. **Can it be made from the five kinds plus sessions and events?** If so it is not a new
   primitive.
4. **Does it serve one of the two uses?** If it only serves adoption, it can wait.
5. **Does it keep the three properties?** Granted-only, clean unload, durable.
6. **Would a small model cope with it?**
7. **Is there a prototype?** Check [Prototypes](prototypes.md) and [Trials](trials.md):
   it may be something to try by use before choosing.

When a question is decided, its entry is deleted there and the answer is written where it
belongs (the design record, a reference page, the code's docs).

## Where to go next

| For | Read |
| --- | --- |
| A word | [GLOSSARY.md](../GLOSSARY.md), then its topic file in [`glossary/`](glossary/) |
| The mental model, a little longer | [Concepts](explanation/concepts.md) |
| What is trusted and what is not | [Security model](explanation/security-model.md) |
| What was decided, and why | [Design](design.md): start at "What it is for" and "What is stable" |
| What was tried | [Prototypes](prototypes.md), [Trials](trials.md) |
