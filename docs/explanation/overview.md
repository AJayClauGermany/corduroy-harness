# What corduroy does, and what it is for

This page is the place to start if you want to know what the harness is before you run it:
what it does, what it is used for, and what is built today as against what is planned. Every
other page fills in a part of what is said here.

## In a paragraph

corduroy is an **agent harness**: the program that sits between a language model and a
computer. It sends the model a conversation, runs the tools the model asks for, puts the
results back in the conversation, and goes round again until the model has an answer. What
sets it apart is where the parts live. The core is small and fixed, and ships no tool and no
prompt of its own. The model, the tools, the prompt text, the shells and the rules about
what may run are all **plugins**, and a plugin dropped in as a WebAssembly file (an
**add-on**) can do only what it was granted. Every step of a run is written to a log before
anyone sees it, so a run can be stopped, killed, read back and picked up again.

## What happens in a run

```
 you ──prompt──► the loop ──request──► the model (a provider plugin)
                    │  ▲                     │
                    │  └──────reply──────────┘
                    │
                    ├─ the model asked for a tool call
                    │     1. the gates are asked: allow, ask a person, or deny
                    │     2. the tool runs (an add-on, within its grants;
                    │        a shell command goes to a kernel, a long-lived shell)
                    │     3. the result goes back into the conversation
                    │
                    └─ every step is one commit to the log (.corduroy/log.jsonl),
                       stored before anything else sees it
```

1. You give a prompt, at the terminal (`corduroy`, `corduroy run <prompt>`) or on the
   [page in a browser](../how-to/watch-a-run-in-a-browser.md).
2. The loop asks the model, with the conversation, the prompt text plugins contributed and
   the tools plugins registered.
3. For each tool call the model makes, the **gates** are asked first. The shipped `approval`
   gate lets reads through and asks you before a write; `inspect` asks before a command that
   looks destructive. If a gate asks, the run waits for your answer, for as long as it
   takes, and the wait is in the log.
4. The tool runs. A tool from an add-on reaches files, a shell, the network or a secret only
   through the capabilities its entry in the agent file grants, each with a scope (which
   paths, which hosts). A call outside the scope is refused and the refusal is recorded.
5. The loop goes round until the model answers without asking for a tool, the turn limit is
   reached, or you stop it.

Everything the agent is made of is written in one file, the
[agent file](../reference/agent-file.md) (`corduroy.toml`): the providers, the kernels, the
secrets, the extensions, and each add-on with exactly what it is granted. `corduroy init`
writes one for you to change, and `corduroy check` says what an agent has without calling a
model.

## Three properties, and why they are together

| Property | What it means | What it is for |
| --- | --- | --- |
| **An add-on can do only what it was granted** | A WebAssembly add-on starts with no files, no network and no clock. Each of the sixteen [capabilities](../reference/capabilities.md) is granted by name with a scope, and checked on every call. | You approve *what a thing may do*, not how it works. That is what lets code from someone else, or code the agent wrote, be plugged in at all. |
| **A plugin leaves nothing behind** | Everything a plugin registers is an effect that is reverted when it is unloaded, so plugins can come and go while the agent runs. | The undo. Something built wrongly is unplugged and tried again from a clean state. |
| **The run is durable** | The log is the record: the conversation, each tool call's start and result, each decision. Nothing about a run is kept anywhere the log cannot rebuild it from. | A crash, a closed terminal or a question left overnight loses nothing, and what the agent did can be read afterwards ([`corduroy log`](../reference/cli.md), [`corduroy report`](../how-to/report-a-problem.md), the viewer). |

## What it is used for

The first of these is what the command does out of the box. The rest build on it.

### An agent at a terminal, working in a folder of yours

The primary use. One person, one machine, one folder (the **workspace**). The default agent
has the Pi tools (`read`, `write`, `edit`, `bash` on a persistent shell, `tree`), `grep`
and `find`, `web_fetch`, skills, context files, today's date, a todo list, memories, search
over earlier sessions, summaries, compaction and sub-agents, behind the approval and
inspection gates. You talk to it, it reads and
changes files and runs commands, and it asks before anything that writes.

Start here: [Your first agent](../tutorials/first-agent.md), then
[Connect a model](../how-to/connect-a-model.md) and
[Decide what runs without asking](../how-to/control-approval.md).

### An agent that grows its own tools

The purpose the design is measured against
([What it is for](../design.md#what-it-is-for)): having done something by hand, the agent
writes it down as a skill, or builds it as an add-on or a script, and from then on it is
run and not reasoned through again. The grants are what make that safe to allow: an add-on
the agent loads gets at most what its loader holds, and every load is asked of the gates.

What is built today: [skills](../reference/shipped-add-ons.md) the agent writes and repairs,
the `plugin-manager` add-on (loads and unloads add-ons while the agent runs; off by
default), the [script host](../reference/script-host.md) (an automation written as a
script), and add-ons that react to events and call other tools. What is not built yet: a
load made while running does not survive a restart, the command cannot yet put a load to a
person for approval, and nothing wakes an automation at a time. These are tracked in
[Open questions](../open-questions.md).

Start here: [Your first add-on](../tutorials/first-add-on.md),
[Write an add-on in JavaScript, TypeScript or Python](../how-to/write-add-ons-in-js-and-python.md),
[Grant an add-on what it needs](../how-to/grant-capabilities.md).

### Work you can leave and come back to

Because the run is in the log, the agent does not need you there. Ctrl-C stops a run
cleanly; a killed process is picked up with `corduroy continue`, repeating a tool call only
if the tool says that is safe; a gate's question waits until you answer it, in the terminal
or on the page. Each conversation is a **session**, and one log holds many.

Start here: [Stop, resume and recover runs](../how-to/recover-runs.md),
[Watch a run in a browser, and answer it there](../how-to/watch-a-run-in-a-browser.md).

### More than one agent, and more than one model

A tool call can start a **child session** and wait for it: `delegate` hands a task to a
sub-agent with the same tools and takes its answer as the result. An add-on can ask a model
of its own through the `llm` capability, which is how `summarize` and `compact` work and how
[a second model reviews the first one's change](../how-to/review-with-a-second-model.md).
Agents with different loops, tools and views working on one task (the design's second
measured use) is not built end to end yet.

### Any model, small and local ones included

A provider is a plugin, so the same agent runs on Anthropic, OpenAI, a ChatGPT plan, Ollama
or any OpenAI-compatible endpoint. With no agent file it asks a model served on this
machine and reads no key. Making a small model go further is a working goal: the harness is
meant to make up for what a small model lacks (a refusal that says what would have worked,
a bound on what a tool returns) instead of leaving it to work things out. Two agents for a
model on this machine are in `examples/` (`local-model`, and `local-model-lean` with fewer
tools and the `nudges` extension), and changes are weighed against local models with
[`cargo eval`](../how-to/develop-corduroy.md) and
[`scripts/model-bench`](../../scripts/model-bench/README.md).

Start here: [Connect a model](../how-to/connect-a-model.md),
[what a small local model does in the harness](../local-model-findings.md) and
[a trial run of every local model](../local-model-trial-2026-11-28.md).

### A harness inside a program of yours

The command is a thin `main` over libraries, so the same loop can be linked into a Rust
program, driven with a scripted model in tests, or rebuilt as a command of your own with
extension kinds added (a kernel in a container, a database behind a service, a decision
point). This is how the harness is made more than what it is for: the primary thing is the
agent a person sits at.

Start here: [Embed the harness in a Rust program](../how-to/embed-the-harness.md),
[Add an extension kind](../how-to/add-an-extension-kind.md),
[Add an MCP server](../how-to/add-an-mcp-server.md).

## What it is not, yet

- **Not 1.0.** The contracts meant to hold (the plugin world, the core's traits, the log,
  the agent file) are listed in [What is stable](../design.md#what-is-stable) and change
  only by adding, but the decisions still to make before the freeze are in
  [Open questions](../open-questions.md).
- **Not a sandbox for the shell by default.** An add-on is confined; a command the agent
  runs through `bash` is an ordinary process with your user's reach, held back by the gates
  and by what you approve. A shell kernel can be started behind a launcher of your choosing
  (`prefix` in the [agent file](../reference/agent-file.md)); a default agent whose shell
  is confined is decided for 1.0 and not built. The [security model](security-model.md)
  says what is and is not protected.
- **Not a service or a scheduler.** An agent unattended for days and woken by events, many
  people's sessions in one long-lived process, and a device without an operating system all
  follow from the design and none is promised by 1.0.
- **Prototypes and trials decide nothing.** Some open questions have one form of an answer
  built to be tried ([Prototypes](../prototypes.md)) or both forms offered
  ([Trials](../trials.md)). Neither is a promise.

## Where to go from here

| If you want to | Read |
| --- | --- |
| run it | [Your first agent](../tutorials/first-agent.md) |
| learn the words used everywhere else | [Concepts](concepts.md) |
| know what is trusted and what is confined | [Security model](security-model.md) |
| know why it is built this way | [Where the ideas come from](inspirations.md), then the [design record](../design.md) |
| look up a command, a key, a capability or an event | the [reference](../README.md#reference) |
