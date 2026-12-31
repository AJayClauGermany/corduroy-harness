# Glossary: the project's own words

Part of the [glossary](../../GLOSSARY.md). The words the design record, the open questions
and the code's own comments use for how settled something is, what the project measures
itself by, and what it borrowed. *Built*, *planned*, *prototype*, *frozen* and *stable* are
in the [top-level file](../../GLOSSARY.md#how-settled-something-is).

## How settled something is

### 1.0

The release at which the contracts take their levels: frozen or stable. Before it nothing
is frozen and everything may still change. It is measured against [two uses](#two-uses),
and wide adoption is not one of its goals.

The property it has: were its author to leave it on the day it is released, with no fix
after, the core would still be enough for someone else to build from. So it promises no
time of support, and the core freezes ahead of the command's 1.0.

### freeze

The moment the core is closed: after it, a frozen contract gains no new concept. It *waits
on* four [proofs](#proof). "Before the freeze" marks something that has to be in the core
by then, because it cannot be added after.

- **Not** JavaScript's `Object.freeze`, which the script host's reference means by "frozen".

### contract

Something others write against, which is therefore held still. `CLAUDE.md` names four
*stable contracts* that change only by adding: the add-on world, the core's traits, the log,
and the agent file. *Stable* there is the plain word, for contracts that hold. By the two
levels of [frozen and stable](../../GLOSSARY.md#how-settled-something-is), the core's traits
and the world's exports are frozen, which is stricter, and the rest are stable. An exit code
and a capability's meaning are contracts too.

### marked for growth

A place where a frozen contract may still grow, chosen before 1.0: a `#[non_exhaustive]`
type that may gain a field, a trait that may gain a method with a default, a message that
may gain a kind of part, a record of the world that ends in a list of named values. What is
not marked is closed for good.

### promise

What a release commits to keep. "Promised by 1.0" is a commitment. "Not promised" is not a
refusal: the thing may exist and may change. "Promised to nobody" is said of a prototype
and of what the page extension speaks.

### direction

A recommendation to argue with, attached to an open question. It is not a decision. *A
working answer* is a direction the design is built on for now, which a proof is to confirm
or show wrong.

### changed from the plan

A marker in the design record where what was built differs from what an earlier version of
the record said, with the reason.

### decided against

Considered and turned down, with the reason kept so that it is not proposed again unawares.
"For now" after it means the decision may be revisited. *Left out* is said of a part of a
borrowed mechanism that was not taken.

## Where a question lives

### open question

A decision that has to be made before 1.0, kept in `docs/open-questions.md` as a question
with a direction and no answer. Each has an id: a section letter and a number. A decided
entry is deleted there and its answer written where it belongs, so numbers have gaps and
older text may cite an id that is gone ("G20, decided since").

| Letter | Section |
| --- | --- |
| P | purpose and place |
| A | what the freeze is |
| B | the core's types and traits |
| C | the event stream and the log |
| D | gates, capabilities and scopes |
| E | the add-on world |
| F | the add-on host |
| G | the loop and the extension tier |
| H | the standard set, the command and the agent file |
| I | add-ons and the guest SDKs |
| X | a prototype (`docs/prototypes.md`) |
| T | a trial (`docs/trials.md`) |

### decided since

A paragraph in a prototype's entry saying its question has been decided while the code has
not yet been made to match. The entry stays until it does.

### settled

Said of a question a test decided, in place of the person, because the change can be undone.
Each has a row in `docs/settled.md` with the commit to go back to. *Decided* is the wider
word: by the person or by a test.

### what is missing

The list in `docs/prototypes.md` of what the prototypes found the core and the loop do not
give yet, kept to be worked from.

### as it stands

Said of the surface today. A test named `as_it_stands_…` *holds down* something the surface
does not give: it fails on the day the surface gives it, and is changed with the entry that
describes the gap.

### trial

Two things.

1. An entry of `docs/trials.md` (T-numbered): an open question the code offers both answers
   to, with the commands for each way and a line for what was found. When it is answered,
   the way that lost is removed. From T9 on the two ways are a
   [switch](command.md#switch) of the agent file, on and off.
2. In the model bench, one attempt at a task. A task is tried several times, and *passed*
   counts trials.

### spike

A small experiment made to find one thing out before something is built or fixed: the
guest-language spike, the branching spike. A
[prototype](../../GLOSSARY.md#how-settled-something-is) is more: one form of an answer,
built to be used and argued with.

### proof

One of the four things built before the freeze to show that the surface is enough, each
without changing the core: a confined kernel, another harness connected as a plugin, a
second store for the log, and the test-driven pair end to end. What one of them cannot do
becomes a change to the core, made before 1.0, or an open question. The confined kernel is
built (X29), and so is the test-driven pair, for the tests; the second store (X11) and the
connected harness (X21) exist as prototypes.

### demonstration

The thing that is to show the thesis, that what the agent builds takes the place of model
calls it used to make: this repository keeping its own account of what is open, prototyped,
decided and built. Decided, not begun. It is run before the freeze and is not a proof.

## What the project measures itself by

### two uses

What 1.0 is measured against, and every other answer judged by: an agent at a terminal that
extends itself, and one agent growing into several that cooperate.

### property that leads

Of the three properties the design holds together, the one the others serve: *an add-on can
do only what it was granted*. The other two are that a plugin leaves nothing behind when
unloaded, and that the run is durable.

### six guarantees

What the promise about safety is kept by, each to have a test that fails if it stops being
true: an add-on does only what its grants allow; the shell reaches only what is listed for
it; what enforces is out of the agent's reach; whatever the agent builds or loads holds at
most what its loader holds; a workspace changes nothing until the person accepts its file;
no credential's value reaches an add-on. Most are built in part:
[What is safe by default](../design.md#what-is-safe-by-default) says which.

### trusted base

The code that enforces the rules whatever the plugins become: the core tier
([core](../../GLOSSARY.md#the-whole), second sense) and the add-on hosts. Its size is kept to a *budget* of
lines and dependencies (`scripts/trusted-base.budget`), which `scripts/trusted-base.sh`
measures and `scripts/check.sh` holds it to, with the
[add-on hosts](capabilities.md#add-on-host) a command loads: an add-on host enforces the
sandbox from outside the core tier. The script counts the reference one, `corduroy-wasm`.

### tier

One of the three levels corduroy is made of: the core, extensions, add-ons. They are
told apart by how a thing gets in and what it is trusted with.

- In the model bench a *tier* is a level of task difficulty.

### coding task

A task of the model bench whose outcome rests mostly on the code the model writes (an
algorithm from a description) and little on what the harness gives it. The bench counts
coding tasks apart from the rest, so that a model's skill does not hide what the harness
did, and `--skip-coding` leaves them out. Built.

### Goose baseline

The measure for the shipped add-ons: what a person gets from Goose out of the box should be
reachable here with shipped add-ons alone. It is a yardstick for whether the plugin system
can express enough, and not a goal.

### table stakes

The features at least three in four of the harnesses read for [Table
stakes](../table-stakes.md) document, which someone coming from another harness expects to
find. Matching them earns nothing by itself and lacking them costs. A measure, like the
[Goose baseline](#goose-baseline), and not a promise.

### test-driven pair

The case the design is held to for the second use: two agents doing test-driven
development, one writing tests without seeing the code and the other writing code without
seeing the tests, each with its own loop, tools and view. One of the four proofs, built as
the add-on `pair` (for the tests only) and `tests/pair.rs`.

## Borrowed things

### six inspirations

The six harnesses one mechanism was taken from each: Cordis (effects that revert), Prime
Intellect (long-lived kernels), Hermes (skills the agent writes), Pi (from Pi Durable,
durability in the loop and the log), OpenHands (the event stream as the record) and Goose (a
loop of steps). Pi's tools and Goose's feature list and providers are lineage, not ideas
taken. A crate's doc that says "after Goose" or "after Pi" marks a borrowed design.

### connected harness

Another harness reached as a plugin, behind the same boundary as any plugin. One of the
four proofs, to be built as a client of the
[Agent Client Protocol](front-ends.md#agent-client-protocol) (ACP). Decided, not built.

- **Prototype:** one form of it, an extension that starts the other harness through a
  kernel and offers the model a tool that hands it a task and waits for a signal
  (`[experimental.harnesses.<name>]`). The *other side* is the harness connected; its
  *remote session* is the other side's own session, which a task is done in.

### code mode

The model writing code that calls the agent's tools from inside a kernel, where today it
asks for each tool call in turn. Not built, and not among the promises of 1.0.

## Working on it

### shipped

Distributed with the `corduroy` command: the shipped add-ons, the shipped kinds, the
shipped command. What ships is a [`Standard`](plugins.md#standard), so "shipped" is a
default and not a limit.

### embed

To use the harness as a library in a program of one's own, which is then the
[host](../../GLOSSARY.md#the-whole). Such a program is an *embedder*. `tests/embedder.rs` is a
prototype of one (X10). Embedding works and is not promised at 1.0: what only a host
touches may still move, and the promised way to a different agent is a command built from
a `Standard` with parts swapped.

### web page (a host in a browser)

A web page that embeds the harness, built for `wasm32-unknown-unknown` (`corduroy-web`, and
`web/` for its JavaScript), and is then the [host](../../GLOSSARY.md#the-whole): it hands in
the model, the clock, the log's store, the workspace (in memory) and extensions written in
JavaScript, and runs an add-on host on the browser's own WebAssembly engine. A prototype
(X40). **Not** the [page](front-ends.md#page), the extension that serves an agent's page to
a browser from a command that runs elsewhere.

### eval

A test in which the real command does a small real task against a real small model, checked
by outcome (`cargo eval`). Evals are ignored by default: `cargo t` and CI never run them.
The *model bench* (`scripts/model-bench`) is the long list of such tasks, each tried
several times.

### outcome

Two things. `Outcome` is the result of a completed run: its status and its session. And an
eval or a test of the loop checks *outcomes* (files, exit codes, tool results), never the
model's wording.

### local model

A small model served on this machine behind an OpenAI-compatible endpoint
(`scripts/local-model.sh`, which runs llama.cpp's server on `127.0.0.1:8080`). The agent in
`examples/local-model/` asks it, and the evals run against it. *Lean* names three things
made for one: the `lean-shell` add-on, the agent in `examples/local-model-lean/` with the
fewest tools, and the bench's `--lean`.

- **Not** what the [default agent](command.md#default-agent) asks when there is no agent
  file. That is also a model on this machine, but one served by Ollama.

### conformance

Checks of a log store, an HTTP client, a kernel or an add-on host against the rules of the
trait it implements, each returning the rules found broken (`corduroy-conformance`). Built,
and used by the tests here; whether it is published for others is open
([A12](../open-questions.md#a12-is-there-a-conformance-kit)).

### root workspace

The Cargo workspace at the root of the repository: the core, the loop, the command and the
extension crates, built for the machine they run on. The add-ons are a second workspace,
`add-ons/`, built for WebAssembly, with a lint table of its own. The docs say *the root
workspace* and *the add-ons' workspace*, never "the host workspace".

- **Not** the [workspace](../../GLOSSARY.md#an-agent-on-disk) an agent works in.

### definition of done

`scripts/check.sh` passes: formatting, the strictest clippy, the add-ons built, the tests,
the doctests and the docs, for the root workspace and the add-ons'. It is exactly what CI
runs.
