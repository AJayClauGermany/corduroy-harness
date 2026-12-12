# Open questions before 1.0

Every decision that has to be made before the core is called stable. At 1.0 the core is
frozen: it gets bug fixes and little else, and extensions and add-ons are written against it
as it stands. A question is here because answering it later would mean changing something
that will by then be frozen, or something extension authors will by then rely on.

**This page holds questions, not answers.** Each entry says what has to be decided, why it
cannot wait, where the code stands today, and a *direction*: a recommendation to argue with,
not a decision. When a question is decided, the answer is written where it belongs
([Design](design.md), the [reference](README.md#reference) pages, the code's own docs) and
the entry is deleted from this page. An empty section is a finished one.

Defects found on the way (things that are simply wrong, with nothing to decide) are not
listed here.

Where one form of an answer has been built to be tried, the entry says so in a paragraph
marked *Prototype*, and [Prototypes](prototypes.md) says what was built and what it found.
A prototype decides nothing: the question stays here until it is answered. Most of them can
be turned on for one agent, a key each in the `[experimental]` table of its agent file, so
that an answer is tried by use before it is chosen:
[Switching them on](prototypes.md#switching-them-on).

| Section | What it settles |
| --- | --- |
| [P. Purpose and place](#p-purpose-and-place) | what this is for, for whom, and what it offers that the others do not |
| [A. What the freeze is](#a-what-the-freeze-is) | which contracts freeze, under which rule, and how that is kept |
| [B. Core: types and traits](#b-core-types-and-traits) | `corduroy-core`'s shapes |
| [C. Core: the event stream and the log](#c-core-the-event-stream-and-the-log) | what an event is and what the record promises |
| [D. Core: gates, capabilities and scopes](#d-core-gates-capabilities-and-scopes) | how decisions and grants are expressed |
| [E. The add-on world](#e-the-add-on-world) | `wit/corduroy.wit` |
| [F. The add-on host](#f-the-add-on-host) | `corduroy-wasm`'s Rust API and limits |
| [G. The loop and the extension tier](#g-the-loop-and-the-extension-tier) | what extensions implement in `corduroy-harness` |
| [H. The standard set, the command and the agent file](#h-the-standard-set-the-command-and-the-agent-file) | `corduroy-std`, `corduroy-cli` |
| [I. Add-ons and the guest SDKs](#i-add-ons-and-the-guest-sdks) | the little that must be fixed there |

Paths are relative to the repository root; `core/` stands for `crates/corduroy-core/src/`.

## What is decided

The questions were not equally weighty. Eight groups of them set the direction, and all
eight are decided. What is left is detail that hangs off one of those answers, or a
mechanical choice (which types may grow, which names are final), best made in one sitting
per section. Every question below is read against the eight.

Why this exists, and the two uses 1.0 is measured against, are in
[What it is for](design.md#what-it-is-for). What freezes, what is only stable and what
"frozen" allows are in [What is stable](design.md#what-is-stable), with the four proofs
[the freeze waits on](design.md#what-the-freeze-waits-on). Running without the standard
library is a direction and not a promise:
[Without the standard library](design.md#without-the-standard-library). What the log is
for, what is promised about resuming, live output, removal and reading are in
[What the record promises](design.md#what-the-record-promises). What a model call is, what
a model says about itself, that the core's traits are called and waited for, and that the
kinds of thing a plugin contributes are closed at seven, in two groups, are in
[What the core is made of](design.md#what-the-core-is-made-of). What 1.0 promises about
safety, what a kernel is given of the machine, and what a workspace may configure are in
[What is safe by default](design.md#what-is-safe-by-default). What is promised to an add-on
already built, how the capabilities grow, that the exports are closed at six, and which
versions of the world an add-on host accepts are in
[How the add-on world grows](design.md#how-the-add-on-world-grows). What a session is
started with and held to, what something outside a run may do, who takes a run on, what
runs at once, and what a step an extension wrote may read and write are in
[What an extension can reach](design.md#what-an-extension-can-reach). What a person reaches
the agent through, what the standard set holds, where a credential comes from, which parts
of a provider's entry are ours, and what an add-on is as something kept and passed on are
in [How people meet it](design.md#how-people-meet-it).

A further round (28 November 2026) took the twelve questions that needed the most thought.
What waits when a person is asked, where an answer that lasts is kept, who may take a guard
away and how the record says who spoke are in
[Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks).
How an add-on says what a loop is, what its memory is worth, what a kernel is to a session
and how budgets nest are in [What a session runs on](design.md#what-a-session-runs-on). What the
stream's reads promise, that one process writes a log and what a session's id may be are in
[What the record promises](design.md#what-the-record-promises); the pattern syntax is in
[Capabilities](design.md#capabilities); the connected harness is in
[What the freeze waits on](design.md#what-the-freeze-waits-on); and the demonstration is in
[What it is for](design.md#what-it-is-for).

A round on 1 December 2026 took questions that are the person's to answer and no trial's.
That a skill is not a rung of its own, and who keeps the project and under which licence,
are in [What it is for](design.md#what-it-is-for). That the pattern syntax is final is in
[Capabilities](design.md#capabilities). That the command line tightens and never loosens,
and how a run is said to be unattended, are in
[Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks).
Which machines 1.0 is held to, that an editor does not hold it up, and that `init` reads
another harness's setup only when told to are in
[How people meet it](design.md#how-people-meet-it). What a stop does, that
steering is built from a queue and an interrupt, and that a guard is known before it
starts are in [What an extension can reach](design.md#what-an-extension-can-reach) and
[Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks).
That a model's thinking is kept in a
checkpoint whole is in [What the record promises](design.md#what-the-record-promises), and
which models the demonstration runs with is in [What it is for](design.md#what-it-is-for).

A round on 2 December 2026 took what was left that no prototype could answer. What 1.0
is, and that it is made for no one model, are in
[What it is for](design.md#what-it-is-for). That call and wait is confirmed with what it
costs, and the one place marked for it, are in
[What the core is made of](design.md#what-the-core-is-made-of). How far a stop reaches,
that an add-on may have more than one instance for a session, and the one rule for names
are in [What an extension can reach](design.md#what-an-extension-can-reach). What is
recorded of a shaped request and of an answer not kept is in
[Keeping within what the model holds](design.md#keeping-within-what-the-model-holds).
That the record's contract is the event and a list of topics, how a key is spelled, who
falls back to another model and what a branch is to the session it began from are in
[What the record promises](design.md#what-the-record-promises); the order gates are asked
in is in [Events, gates and hooks](design.md#events-gates-and-hooks).

A round on 6 December 2026 took five answers that held up work already decided. The bare
names' table and what a line of it holds, the queue in the form the comparison of 4 December
pointed to, and an id a front end may give a message are in
[What an extension can reach](design.md#what-an-extension-can-reach). How the first confined
kernel is built is in [What is safe by default](design.md#what-is-safe-by-default). That
`host-error` gains its cases now is in
[How the add-on world grows](design.md#how-the-add-on-world-grows). None of it is built, so
each entry stays below with a paragraph marked *Decided since*, beside what is still open in
it. The same day, that an add-on host is an extension of the standard set, the contract
every add-on host keeps is written in the core, the capabilities are that contract, an
`[[add-ons]]` entry picks its add-on host by a `runtime` key and a load may cross add-on
hosts was decided too, in [Three tiers](design.md#three-tiers-core-extensions-add-ons),
and is built in large part since; F7 says what is left.

A round on 12 December 2026 took two questions a prototype had answered by use: two web
pages built on the loop (X40's, and a workbench outside this repository) drove their tools
through X41's errands and X42's two levels of a result, and neither wrote its own driver or
read a tool's text for an exit status again. That a call is told apart from what its work
came to, and that the core writes a `tool/result` once for every recorder, are in
[What the record promises](design.md#what-the-record-promises) (G34). That a signal brings
what a tool returns, and that the loop stays with a run that waits for the host's own work,
are in [What an extension can reach](design.md#what-an-extension-can-reach) (G29). Both are
built since, G34 whole (an add-on says what its work came to through the import `returned`,
and the shipped `bash` says its exit status so), so its entry is deleted; G29 keeps its
entry for the kind of wait still open, with a paragraph marked *Decided since*. The
same day the standard set's prototypes were taken out of it into a crate of their own,
`corduroy-experimental`, which the command adds as it reads an agent file's
`[experimental]` table; that and reading the loop module by module wrote G35.

The [prototype status table](prototypes.md#decisions-and-remaining-work) separates
working code from plans. These decisions narrow the questions below.

| Decision | Still open |
| --- | --- |
| [Replaceable standard behaviours](design.md#the-core-boundary) | Which parts need access to private harness state (G35)? |
| [Harness-managed tool deadlines](design.md#what-an-extension-can-reach) | How do limits combine across tools, runs and runtimes (G15, G26)? |
| [The first layer to take an action handles it](design.md#the-loop) | How are layers configured, and can two checks share one reply (G5)? |
| [One harness with or without models](design.md#what-it-is-for) | How do the agent file and session record express an explicit choice of no model (H3, D2)? How are deterministic steps bounded (G33)? |
| [Shared contributions need authority](design.md#capabilities) | How do grants describe hearing, shared prompts and service names (D13, D14)? |
| [Operators approve mandatory rules](design.md#who-asks-who-answers-and-who-speaks) | How does a loader present a proposed guard and its scope for approval (E19, H7)? |

## P. Purpose and place

There are many agent harnesses, and this one is assembled from ideas found in six of them.
These questions ask what it is for, so that the freeze fixes a foundation for something in
particular. They have no code to point at; where they lean on a claim, it is one the
project's own pages make. The first of them are decided, in
[What it is for](design.md#what-it-is-for); the ones left are narrower.

### P5. How is an MCP server held to what it was allowed?

[What it is for](design.md#what-it-is-for) treats a tool from an MCP server and a tool from
an add-on alike, and lets the agent build either. They are not alike in what they can do: an
add-on runs with its grants and nothing else, and a stdio MCP server is a process started
through a kernel, with whatever that kernel can reach. [What is safe by
default](design.md#what-is-safe-by-default) decides what that is: the default agent's kernel
is confined, so a server it starts, one the agent wrote included, is held to the files, host
names and variables that kernel was given. A server reached over HTTP is an address in an
agent file. MCP has authorization and a way for a server to ask the person for input;
whether either can stand where a gate does has not been checked.

A session's grants do not reach inside a server either
([What an extension can reach](design.md#what-an-extension-can-reach)). A session's shell
is confined to what the session is granted, but a server is started for no session and
keeps all the kernel was given, so its tools are offered to a narrowed session or not, by
name, and whoever offers one has decided what that session reaches through it.

The grain is decided ([What a session runs on](design.md#what-a-session-runs-on)): a
process a kernel starts may be given a reach narrower than the kernel's, so a server need
not share all the shell has, and needs no kernel of its own for it.

*Direction.* Read the MCP specification before saying its approvals and the gates are one
thing. Then the traffic the other way: whether this harness's tools are offered to other
agents over MCP. Nothing needs it yet.

### P10. Who writes add-ons: people or the agent?

The design says the purpose of the plugin system is that the agent adapts the harness to its
task. The SDKs, tutorials and reference are written for people. The two authors want
different things: a model wants a script it can write in one go, a tight error when a grant
refuses it, and a person to approve the load; a person wants packaging, versions and
somewhere to publish.

The author is named ([How people meet it](design.md#how-people-meet-it)): the agent writes,
and the person reads and says yes. So a package is a folder of text around a script or a
component, with no registry and a version that decides nothing.

*Direction.* What is left is the order of work: whether the script host and the package are
finished before the SDKs' own packaging, and how much the tutorials turn towards reading
and approving what an agent wrote.

*Prototype.* [X26](prototypes.md#x26-packages-the-agent-writes): the package as the agent
writes it, a manifest and a script, with a page of guidance the model reads before it
writes one (`packages__guide`) and the reason a package did not start in its next request.
It found that what a model needs to mend its own add-on is already there, and that what
a service method is handed differs by guest language.

### P14. How does it reach people?

A new terminal agent asks someone to change a habit. The alternatives are to sit behind
something they already use (an editor, through a protocol editors and agents share), or
inside something someone else ships. The mechanism is decided
([How people meet it](design.md#how-people-meet-it)): the terminal at 1.0, then a page in a
browser served by an extension, which a desktop shell or a phone can show. This asks about
the intent.

*Direction.* The purpose is a harness a person uses, with the command line as its front end
and adoption not a goal of 1.0 ([What it is for](design.md#what-it-is-for)). Leave this
until there is someone other than its author to reach. One thing bears on it meanwhile:
another corduroy is to be connected through the Agent Client Protocol
([What the freeze waits on](design.md#what-the-freeze-waits-on)), which means corduroy
speaking it as the agent, and an editor that speaks the same protocol could then drive it.
That side may be built before 1.0 and does not hold it up
([How people meet it](design.md#how-people-meet-it)).

*Prototype.* [X20](prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol): corduroy speaking the protocol as the agent, as a front end and a
command that stays up for it, `corduroy acp`. Another corduroy has driven it; no editor
has been pointed at it yet.
[X25](prototypes.md#x25-the-pages-reads-as-json-for-another-front-end): the page
showing what only the terminal did, and its reads served as JSON for a front end that is
not the page, with what such a front end (a desktop shell, a phone) would still need.

*Prototype.* [X40](prototypes.md#x40-the-harness-in-a-web-page): the harness running in
a web page, which is then the host: the core and the loop as WebAssembly, the files, a shell
(just-bash), secrets and the log the web page's own, the shipped add-ons on the browser's
engine, and a model on WebGPU, offline once loaded. Built for teaching what a harness is,
not as the way to 1.0's person.

*Found by reading* a comparison of harnesses (4 December 2026: Pi, Tardigrade, OpenCode,
OpenClaw, Hermes). It names three ways to place what extends a harness: plugins in its own
process (Pi), a server that thin clients watch (OpenCode), and a control plane above other
harnesses. Corduroy tries all three: extensions and add-ons in process, a front end that
serves a page ([X25](prototypes.md#x25-the-pages-reads-as-json-for-another-front-end)), and
other harnesses connected over the protocol
([X21](prototypes.md#x21-another-harness-connected-as-a-plugin), the switch `harnesses`).
Read against its three questions about a run (who starts the work, how it ends, what lasts
in between), 1.0 is an agent a person drives, with the children it starts and a command
that calls a loaded tool directly; an agent that stays up and wakes itself comes after.
What the freeze owes that later agent is that nothing closes the way to it:
[H17](#h17-what-reaches-a-run-that-another-process-drives) is where it could. (G30, a
message delivered twice, was decided and built on 6 December 2026: [What an extension can
reach](design.md#what-an-extension-can-reach).)

## A. What the freeze is

[What is stable](design.md#what-is-stable) says which contracts are frozen and which stable,
and that a frozen one grows only where growth was marked before 1.0. Sections B to E are
therefore a list of which places to mark. What is left here is how the freeze is kept.

### A4. What enforces the freeze?

Nothing does today: CI has no check of the public API, the WIT or the log format against a
recorded baseline. One check is decided: a built add-on from each released world is kept as
a fixture and loaded by every later add-on host
([How the add-on world grows](design.md#how-the-add-on-world-grows)).

*Direction.* `cargo-semver-checks` (or a public-API snapshot) on `corduroy-core` and
`corduroy-harness`; a snapshot of `wit/corduroy.wit`'s exports, shared types and each
interface's functions, so that a changed one fails and an added one is seen; a log file of
every schema version from 1.0 on kept as a fixture and read back in a test. The same check
can hold the list of places marked for growth, so that an addition anywhere else fails. The
trusted base is kept to a budget ([What is safe by default](design.md#what-is-safe-by-default)):
set its figures (lines, dependencies, the WebAssembly engine counted with them) and say
which check fails when one is passed. For
the add-on fixtures, decide which guest languages are kept and where: a JavaScript or
Python add-on is 12 to 19 MB, which is a lot to hold in the repository for every release.

*Prototype.* [X4](prototypes.md#x4-the-trusted-base-measured): a script that measures the
trusted base (10 713 lines; 19 crates from outside without the WebAssembly engine and 110
with it) and compares it with a budget file. It only measures: the file holds the day's
figures, and nothing fails on it.

### A5. What carries the version 1.0, and are the versions tied?

The crates are `0.1.0`, the WIT package is `corduroy:add-on@0.1.0`, the log's schema is `4`.
Whether these move together decides what a guest SDK, a store and an extension each pin.
What a version of the world means is decided, and an add-on built against its 1.0 loads on
every add-on host whose world is 1.x
([How the add-on world grows](design.md#how-the-add-on-world-grows)).

The world is ours alone at least until 1.0, and no other add-on host implements it
([How the add-on world grows](design.md#how-the-add-on-world-grows)), so nothing outside
this repository has to follow its version yet.

Decided ([What it is for](design.md#what-it-is-for)): each contract has a version of its
own (the crates, the WIT package, the log's schema), the command's is the one a person
sees, and the core's reaches 1.0 first.

*Direction.* What is left is whether the world may reach a new major version while the
command stays at 1.x, since a person reads "every 1.x" as the command's.

### A6. Is the minimum Rust version part of the contract?

The workspace asks for Rust 1.97 and edition 2024. An extension author has to know whether a
core bug-fix release may raise that.

*Direction.* State a policy before 1.0 (for example: a raise is a minor release, never a
patch).

### A10. What is published, where, and under which names?

Every crate has `publish = false`. Nothing is on crates.io, npm or PyPI, and there is no
built command to download. The licence is `BSL-1.0`, the Boost licence.

The licence is confirmed: the Boost licence is the one meant
([What it is for](design.md#what-it-is-for)).

*Direction.* Decide names and channels before 1.0, since a crate's name is the first thing
to freeze. Adoption is not a goal of 1.0, so nothing need be published for it: the source
and a built command to download may be all there is until someone asks for a crate.

### A11. What may still change after 1.0?

One thing is decided: a flaw that breaks one of the six guarantees may be fixed by a change
that breaks a frozen contract, announced as one
([What is safe by default](design.md#what-is-safe-by-default)).

Who keeps it is decided as well: its author, alone
([What it is for](design.md#what-it-is-for)).

Two more are decided (the same section): nothing but a broken guarantee breaks a frozen
contract, a mistake of design included, and no time of support is promised, since what
1.0 is measured by is that it can be used with none.

*Direction.* What is left is how such a fix is announced.

### A12. Is there a conformance kit?

A store, a kernel, a provider and an HTTP client written by someone else each have rules to
keep (a store keeps a batch whole or not at all; a client follows no redirects; a kernel
ends its cell on a stop) and nothing to test themselves against. `corduroy-test-support`
is internal.

*Direction.* A public test suite per trait an extension implements, in the stable set.

*Prototype.* [X12](prototypes.md#x12-checks-for-what-someone-else-implements): a crate of
checks for a store, an HTTP client and a kernel, which what ships passes and which catches
a client that follows a redirect, a kernel deaf to a stop and a store that forgets where
numbering carries on. It found that the rule that matters most (a batch whole or not at
all) cannot be checked from outside a store, that stores share no way of being opened, and
that a provider's rules are not a kit's to check.

## B. Core: types and traits

### B1. Which public types are closed on purpose?

Nine public types cannot gain a field or a case and have no answer yet. Each needs a
deliberate one: closed for good, or `#[non_exhaustive]` with a constructor. Five more are
answered: `Role`, `Source` and `Verdict` are closed on purpose
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)),
and `Cell` and `Spawn` grow ([What a session runs on](design.md#what-a-session-runs-on)).

| Type | Where | Direction |
| --- | --- | --- |
| `Event` | `core/event.rs:146` | Open. Design says events gain fields; a store builds one when reading a log back, so it also needs a constructor. |
| `ToolError` | `core/tool.rs:241` | Open (a stopped or timed-out call has no case). |
| `CallError` | `core/service.rs:31` | Open. |
| `ContextError` | `core/context.rs:187` | Open. |
| `Decision` | `core/gate.rs:231` | Open (the other gates' verdicts may be wanted). |
| `HttpRequest`, `HttpResponse` | `core/http.rs:24,49` | See [B8](#b8-is-an-http-exchange-always-one-whole-body). |
| `Denied` | `core/capability.rs:158` | Open, or closed on purpose. |
| `Duplicate` | `core/registry.rs:22` | Closed is fine; confirm. |

*Found by use.* [X26](prototypes.md#x26-packages-the-agent-writes): where two gates ask,
`Decision` names the first by name, and the person hears that gate's reason alone. A
package's gate, which knows what the package asks for, was spoken over by `approval`'s
"can change things". It is the case `Decision`'s direction anticipates.

### B2. Can the struct-shaped variants grow?

`Part::Image`, `Part::Thinking` (`core/message.rs:52,60`) and `Content::Image`
(`core/tool.rs:117`) are in `#[non_exhaustive]` enums, but their own fields are fixed: a
provider that returns something more about its thinking, or an image with a name, cannot be
represented without breaking every match.

*Direction.* Mark the variants `#[non_exhaustive]`, or make each a struct with a constructor
as `ToolCall` and `ToolResult` are. The general typed part
[What the core is made of](design.md#what-the-core-is-made-of) adds (what a model that is
not a chat model returns: a vector, a yes or a no) is made the same way. Decide what it
holds: a media type and bytes, or JSON text.

### B6. What does a cell return, and what can a spawned process be given?

A `Cell` is text, a status and a truncation flag (`core/kernel.rs:43`): no image or other
rich output, which a notebook-style kernel produces; no separate error stream; nothing
until the cell ends. A `Process` has no error stream and no exit status.

Part is decided ([What a session runs on](design.md#what-a-session-runs-on)): `Cell` and
`Spawn` are made able to grow, and a `Spawn` gains a working directory and a reach narrower
than the kernel's for that one process. Every kernel starts from an empty environment
([What is safe by default](design.md#what-is-safe-by-default)), so the environment a `Spawn`
names, with the few plain variables the kernel gives every process, is all a process gets.

*Direction.* What is left is whether rich output belongs in 1.0, and whether a `Process`
says how it ended and has an error stream of its own. Each can be a method with a default,
added later.

*Found by use.* [X21](prototypes.md#x21-another-harness-connected-as-a-plugin) starts another harness through `Kernel::spawn`. One that cannot
start says why on its error stream, which a `Process` does not have and the shell kernel
sends nowhere, so this side learns only that its process ended.

### B8. Is an HTTP exchange always one whole body?

`HttpClient::send` returns the whole response or a `String` error
(`core/http.rs:63-71`). There is no stream (server-sent events, a large download) and no
way to tell a timeout from a refused connection. `HttpRequest` and `HttpResponse` cannot
grow.

*Direction.* Make both structs growable and give the error a type. Leave streaming for a
defaulted method later, and confirm that is acceptable for an MCP client written as an
add-on.

### B9. How does a secret say where it may be sent?

`Secret` is `reveal()` and nothing else (`core/secret.rs:20`). An add-on granted a secret
and a broad `http` scope can send that secret to any host name its scope reaches.

What it means is decided ([What is safe by default](design.md#what-is-safe-by-default)): a
secret lists the host names it may go to, in the core before the freeze; one that lists none
goes nowhere; a secret in the keyring has its host names beside its value, said by the
person when they put it in, and one from the environment or a file says them in the agent
file; and a host name a secret does not name is offered to the person, never taken.

How a host name is read is decided as well ([Capabilities](design.md#capabilities) and
[What is safe by default](design.md#what-is-safe-by-default)): a secret's host names are
patterns read label by label, so a wildcard stands for whole labels; a secret goes over
HTTPS, to the default port unless its entry names another; and plain HTTP carries one only
to this machine.

*Direction.* What is left is the form. A defaulted `hosts()` on `Secret`, checked wherever a
value is written into a request: the add-on host for an add-on, a kernel's filter for a
shell, a provider for its key. Then the key by which a `[secrets.*]` entry lists them and
names a port; how `corduroy secrets set` takes them and `corduroy secrets` shows them; and
what becomes of an item put in before it had any, which now goes nowhere until the person
says where.

*Prototype.* [X1](prototypes.md#x1-a-secret-lists-the-host-names-it-may-go-to):
`Secret::hosts` as a scope over host names, checked for an add-on's request, a provider's
key and an MCP server's token; `hosts` in an environment secret's entry; `corduroy secrets
set --hosts`, kept beside a keyring value. A secret that says nothing is still sent as
before, so the part of the decision that stops it is not on yet. It found, among other
things, that `hosts()` cannot fail where a keyring can, and that host names kept as a
second item are a second read of the keyring.

### B10. In what order are prompt parts rendered?

By name (`core/prompt.rs:31-43`), all into the system prompt, afresh on every request. A
part cannot say it belongs first or last, or that it changes on every request, so a
volatile part early in the alphabet defeats a provider's prompt cache for everything after
it.

Decided ([Events, gates and hooks](design.md#events-gates-and-hooks)): name order stays,
and a part may say where it belongs, by a method with a default added before the freeze.

*Direction.* What is left is what a part may say: first or last, or that it changes at
every request, which is what a provider's cache wants to know.

*Found by reading* a comparison of harnesses (4 December 2026). Of the ways to keep a
context within budget, it puts first a prefix that stays the same from one request to the
next, so that a provider's cache holds. That says which of the three a part needs most:
whether it changes at every request. A part that does is sent after every part that does
not, whatever its name; first and last matter less and can be added later. The tool
declarations are part of that prefix too, so a shaper that changes the tools
([G19](#g19-who-decides-what-the-model-sees)) moves it as well
([B11](#b11-are-tools-one-flat-global-set)).

*Prototype.* [X30](prototypes.md#x30-prompt-parts-that-vary-sent-last), behind the switch
`prompt_order`: a native part says it varies (`PromptPart::varies`, a default of no), the
harness also counts a part it saw change, and the parts that vary are sent after the rest.
It found that what a part says is not enough, since an add-on cannot say it and the shipped
parts that vary most (`memory`, `todo`) do not know that they do; and that a part which
comes and goes moves what follows it just as one that changes does.

### B11. Are tools one flat, global set?

`Tools` is one registry for the whole agent, with no record of which plugin registered an
entry.

That it stays one flat set is decided: the tools a session is offered are its `tools` grant,
a scope over the one registry, and not a registry of its own
([What an extension can reach](design.md#what-an-extension-can-reach)).

*Direction.* What is left is ownership: confirm that which plugin registered a tool can be
added later as a new method.

*Found by reading* a comparison of harnesses (4 December 2026). Offering tools only when a
task needs them is the second way it names to keep a context small, and it is a first use
for ownership: a plugin's tools are offered or held back together. Since a shaper may change
the tools ([G19](#g19-who-decides-what-the-model-sees)), such loading would be a shaper, and
it pulls against a prefix that stays the same
([B10](#b10-in-what-order-are-prompt-parts-rendered)): within a session, add tools and never
take one away or swap it. Ownership can still be added later.

### B14. Do the closure implementations stay?

`Gate`, `Service`, `Model`, `Secret`, `HttpClient` and `PromptPart` are each implemented
for every matching closure. That rules out later implementing them for `Arc<T>` or `Box<T>`.

*Direction.* Keep them; record the trade.

### B15. Are text-only errors enough?

`LogError` and `PluginError` are opaque strings, which can gain a `kind()` later. The
errors of `Secret::reveal` and `HttpClient::send` are bare `String`s in a trait signature,
which cannot.

*Direction.* Give the two trait errors a type before 1.0.

### B16. How does an extension emit an event for a session?

`Context::emit` attaches no session (`core/context.rs:834`), and exists only during
`apply`. Afterwards an extension holds the stream itself, names its own `Source` and
attaches the session by hand; an add-on gets both from the add-on host.

A connected harness is the first that needs it: the other side's progress is to be seen
here as events of the session it works for
([What the freeze waits on](design.md#what-the-freeze-waits-on)), and it arrives on the
extension's own thread, outside any call.

*Direction.* An emitter bound to the plugin's name that takes the session from the call
scope, or is told it when there is no call, so there is one convention before extensions
settle on their own.

*Prototype.* [X21](prototypes.md#x21-another-harness-connected-as-a-plugin): `Context::emitter`, an `Emitter` bound to the plugin's name, with
`emit` (the session the thread serves) and `emit_for` (a session it is told). The
connected harness used only the second: everything it records is recorded on a thread of
its own, which serves nothing.

### B17. Does the current call follow work to another thread?

It is thread-local (`core/call.rs:56`). An extension that hands a tool call to another
thread loses the session, the waits and the stop flag, and there is no way to carry them.

It now loses more. The current call is to carry what the session is granted
([What an extension can reach](design.md#what-an-extension-can-reach)), so work done on a
thread without it is done under no session's limits at all.

One part is decided ([What a session runs on](design.md#what-a-session-runs-on)): a host
call made with no current call, from a thread that is not the host's own, is refused.

*Direction.* A handle that captures the current call and enters it elsewhere, in the core
before the freeze. An add-on is to have an instance for each session, so its own host calls
keep their session whatever the thread; what loses it is native code that calls a tool or a
kernel from a thread of its own. What is left is whether the prototype's handle is the one,
and whether a wait said on the other thread reaches the call by itself.

*Prototype.* [X6](prototypes.md#x6-the-current-call-carried-to-another-thread):
`call::carry` and `Carried::enter`, an addition to the core's `call`. It found that a wait
said on the other thread does not reach the call unless the tool says it again, and that
nothing makes a tool carry its call.

*Found by review.* A tool whose work is a future
([G29](#g29-how-does-a-tool-do-work-that-outlasts-its-call)) is polled on whichever thread
its executor chooses, so it has to enter the call around every poll and not once around the
work. That is the case X6 lists as not tried, and the first a native tool on a runtime
meets. Say whether the handle is meant for it.

### B19. Is polling the only way to learn of a stop?

`call::stopping()` is asked "now and then". Nothing wakes work that is blocked. A plugin
whose call has returned, and which waits to raise a signal, hears of a stop as an event
([What an extension can reach](design.md#what-an-extension-can-reach)).

*Direction.* Confirm; a notification can be added.

*Prototype.* [X32](prototypes.md#x32-told-of-a-stop-not-only-asking): `call::on_stop`, a
notification given once, on the thread that asks to stop, to work that registered it
while serving the call, and `call::stop`, which sets a stop flag and gives them. The
harness sets its flags through it, and an MCP server's call that is not answered ends at
a stop instead of at its timeout. It found that the notification can be added without
changing the flag `Serve` is handed, and that whoever sets a flag has to say so.

### B22. Does a plugin, or its stored state, have a version?

`Plugin` has a name and nothing else; the `state` store is keyed by that name. Design lists
"a version on each plugin's stored state" as still to do. An add-on that changes its state's
shape has nowhere to record which shape a log holds.

*Direction.* Decide before the log freezes, since the answer is a field on `state/set` or a
convention inside the value.

### B25. Whose job is a tool's input?

Neither the core nor the loop checks a call's input against the tool's schema. Each tool
does, or does not. The size of a result is decided
([Keeping within what the model holds](design.md#keeping-within-what-the-model-holds)): the
tool says it, and the harness holds each call and each step to a share of the model's
context.

Whose job it is is decided (2 December 2026; [What it is for](design.md#what-it-is-for)):
the tool's. The harness does not know what tools there are and holds no input to a schema
on a tool's behalf; an extension that does so for a model that needs it is one an agent
file may turn on.

*Direction.* What is left is the standing of that extension: whether it becomes a kind of
the standard set, and under which name, or is taken out.

*Prototype.* [X15](prototypes.md#x15-a-tools-input-held-to-its-schema): such an
extension, which registers a step ahead of the gates, switched on with `tool_input`. It
found that each tool already says what is wrong in its own words, that a schema says less
than its tool then asks for, and that refusing an input is not the same as mending one.

### B26. How are tool names kept apart?

There is one flat set of names, and the second plugin to register a name is refused. The
rule is decided, for tools as for every other name
([What an extension can reach](design.md#what-an-extension-can-reach)), and built for
add-ons ([Built from decisions](prototypes.md#built-from-decisions-and-what-that-left-open)):
an add-on's tool is `<add-on>__<tool>`, and holds a bare name only where the agent file's
`[tools]` table gives it one (`todo_write = "todo__write"`), which `init` writes for every
shipped tool. A tool has one name. One tool takes another's place by its line being
changed, and the tool that held the name stays, under its full one. `replaces` and
`Tools::stand_in` are gone, and the shipped tools lost the names they put in by hand
(`memory_save` is `memory__save`, kept bare as `memory_save` by the table).

*Decided since* (6 December), and built ([Built from
decisions](prototypes.md#built-from-decisions-and-what-that-left-open)):

- *The tool that loses a name stays,* under its full name, so the name can be moved back;
  taking it away is the person's (leaving it out of its add-on's `tools`).
- *The person is told when a name moves.* The log records where each bare name goes
  (`tool/named`, with `was` where it moved), and the command says so. The agent file is
  the one place names are given, and the running agent is kept to it: the command reads it
  again before each run it drives while it stays up, and puts in place what changed of its
  add-ons and `[tools]`; anything else is said, and waits for a restart.
- *A name goes only to a tool that takes the same input:* the input schema the model was
  last shown under the name, compared by shape (annotations left out, unordered lists
  sorted). Where they differ, the name moves only if a gate at `tool/name` allows it;
  with none, it is refused. Whether the output's shape is compared too is not decided.
- *An add-on is told what its tools go by,* through `names`, an interface of the world
  that is not a capability and needs no grant. `todo`, `memory` and `skills` ask it.
- *A `deny` that names no tool stops the agent,* and an `allow` that names none is warned
  about.

*Direction.* What is left:

- *How an extension's tools are held to it,* and whether an extension offers tools at all.
  An MCP server's follow `<server>__<tool>` because the extension was written so; the
  core's `Tools::register` does not know which plugin registers
  ([B11](#b11-are-tools-one-flat-global-set)), and the table cannot give an extension's
  tool a bare name. The person leans towards one rule for every plugin, and asked whether
  an extension should offer tools only by way of add-ons (an MCP server and a connected
  harness offer theirs directly today).
- *How a gate says which of its configuration names tools.* The check of `allow` and
  `deny` knows the shipped approval gate by its component (`approval.wasm`); `inspect`'s
  `deny` holds substrings, so a key's name says nothing. The world has no way for a gate
  to say it.
- *Whether a tool that takes more than the one it replaces is a replacement:* one that
  accepts every input the other did, and more. Not now: the shapes are compared as equal.
- *The file kept in step from the other side.* An add-on loaded or unloaded at run time,
  or a name taken away, could be written back into the agent file, so that the running
  agent and the file do not drift; the person is wary of an agent rewriting its own file,
  and suggested it only under a policy that allows exactly that change (a line taken out
  when its add-on is). Reading the file again between steps, and not only between runs,
  is not done either.
- *An ask at `tool/name`* is a refusal in the command, as at `add-on/load`, until asks
  reach a person there.
- *What becomes of a log that names `tree`* when the table no longer gives it.

Then whether a tool may declare its
output's shape. The place for it is there already: a named value in the tail of
`tool-spec` ([E2](#e2-can-what-a-guest-returns-grow)) and a builder method on the core's
`ToolSpec`, so it can be added after 1.0. What is not settled is what it would mean: whether
the harness holds a result to it, and what happens to one that does not fit; whether the
model is told it; or whether it is only what a replacement is compared by. A tool like
`bash` or `read` returns free text and would have nothing to declare.

*Found by use.* [X20](prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol): the Agent Client Protocol tells a client each tool call's kind
(read, edit, delete, move, search, execute, think, fetch), by which an edit is drawn as a
diff and a command as a terminal. A tool here says only whether it reads, so every call is
told as `read` or `other`. A kind is one more thing a tool could declare in that tail.

### B27. Can code in a kernel call back into the agent?

Code mode ("left for later" in the design) needs it: "the bridge from a kernel back to the
harness".

The direction is decided ([What a session runs on](design.md#what-a-session-runs-on)): there
is no method on `Kernel` for it. A kernel offers its code the agent's tools over a pipe
inside the sandbox and makes each call itself through `Tools`, gated, with its trail and
under the session's `tools` grant, so the core does not change.

*Direction.* Spike it before the freeze, to show that it is an addition. The spike has to
say what a call made from running code does when a gate asks: the cell is still running,
and what was asked for waits
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)).
Kernel snapshots (planned as defaulted `snapshot` and `restore`) raise the same kind of
question, and want the same proof.

### B29. Is call and wait confirmed with what it costs?

[What the core is made of](design.md#what-the-core-is-made-of) decides that whatever a
plugin contributes is called and waited for, for good, and that no asynchronous form of a
core trait is marked for growth. One reason given for it is that the core should not depend
on a runtime such as tokio. It does not need that reason: a method that returns a future
needs no runtime (`Future` is in Rust's `core`), and the loop is asynchronous, builds
without `std` and is driven by a dozen lines in `tests/executor.rs`. What does hold it up is
that an add-on is called and returns in every guest language, and that a wait in the log
survives a restart.

So what is confirmed is the cost, which a review of the core and the loop (1 December 2026)
put together:

- A call under way holds a thread for as long as it runs (`src/tools.rs:109`).
- Nothing ends a call that does not look ([G15](#g15-how-does-the-harness-bound-a-tool-call),
  [B19](#b19-is-polling-the-only-way-to-learn-of-a-stop)). Work that is a future can be
  dropped where it waits; a call cannot.
- What a call is served for rides on its thread
  ([B17](#b17-does-the-current-call-follow-work-to-another-thread)).
- On a device with one thread, a tool that waits for a network holds the loop, a stop
  included.

Confirmed, with the four costs (2 December 2026;
[What the core is made of](design.md#what-the-core-is-made-of)), and one place is marked
before the freeze: a method on `Tool` with a default, by which a call is handed what it is
served for and does not read it from its thread. How far a stop reaches is decided with
it ([What an extension can reach](design.md#what-an-extension-can-reach)).

*Direction.* What is left is the method's form: what it is handed (the session, the call,
the stop, what bounds the result), whether the handle
[X6](prototypes.md#x6-the-current-call-carried-to-another-thread) tried is that value, and
that `PluginTools` calls it for every tool, so that the default is the only thing that
reads the thread. Work that outlasts its call says so with a wait
([G29](#g29-how-does-a-tool-do-work-that-outlasts-its-call)), and what a runtime gives is
the loop's to ask the host for
([G26](#g26-where-does-the-loop-get-what-a-runtime-gives)).

### B30. Is a call made inside a call a call of its own?

A tool may call another: an extension through the `Tools` registry (`core/tool.rs:419`), an
add-on through `tools.call` (`crates/corduroy-wasm/src/add_on/host.rs:652`). Either runs
the inner tool on the same thread, inside the outer call. The first tool a call runs is
that call; one it runs while that tool is still running is a *call inside a call*
(`call::nested`, `call::tool`): it serves the same session, stops with the outer call and
reports progress as the outer call's, and it is no tool call of its own. So it cannot
wait: `wait_for` returns `false` and the inner tool answers now, and the `sessions` service
starts no child for it. Before, its wait landed on the outer call, the outer tool's answer
was dropped and the run waited for a signal the outer tool never asked for; the frame with
no id is the narrowest form that ends that, and decides nothing more.

What is left is whether it should be more than that. The current call's shape freezes with
the core, and the method on `Tool` that hands a call what it is served for is marked before
the freeze ([B29](#b29-is-call-and-wait-confirmed-with-what-it-costs)), so what a nested
call is handed is decided with it.

*Direction.* Give a call inside a call an id of its own (the outer's with a suffix), so
that what it raises and is refused names it, and decide with
[G31](#g31-can-a-plugin-make-a-tool-call-that-is-gated-and-recorded) whether it leaves a
trail. Keep the refusal to wait: a tool that wants the inner work's result later starts it
and returns ([G29](#g29-how-does-a-tool-do-work-that-outlasts-its-call)), and does not wait
through another tool.

*Found by* `tests/composition.rs` (6 December 2026):
`a_nested_call_cannot_make_the_outer_call_wait` and
`a_nested_call_starts_no_child_session_it_cannot_wait_for` hold what is built.

## C. Core: the event stream and the log

### C8. Who may emit which topics?

`events.emit` refuses `state/*` and nothing else. The session projection ignores events
whose source is a plugin, which is what stops a forged `message`, but the topic names
themselves are free for anyone.

One topic is decided: `message` is refused to `events.emit`, so that a message's source is
something the harness vouches for
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)).

The rule is decided ([What an extension can reach](design.md#what-an-extension-can-reach)):
a plugin's own topics are `<plugin>/…`, and a topic with no plugin's name before it is the
harness's.

*Direction.* What is left is holding to it: which first segments the core and the loop
use, kept as one list that `events.emit` and an extension's emitter refuse to others;
whether an add-on's topic is put under its name for it or refused when it is not; and
what is done with the topics plugins raise bare today (`connected/…`, and the shipped
add-ons' own), in logs that already hold them.

*Found by use.* [X21](prototypes.md#x21-another-harness-connected-as-a-plugin) is the first extension with topics of its own (`connected/…`). The
prefix is one it chose, nothing reserved it, and the check that holds the events reference
to the code had to be told of it by hand.

### C11. Which topics and payload fields are frozen, and where is the one list?

The table is in `src/session.rs`, the reference is `docs/reference/events.md`, and the core
emits five topics of its own. Nothing but a person kept them in step, and the reference
lacked `plugin/suspended` and `plugin/dropped` until a check was tried.

[What an extension can reach](design.md#what-an-extension-can-reach) decides several things
that are in the log and have no shape yet: what `session/start` holds (a model, a loop,
instructions, grants, limits, and who started the session), a message that waits for a run
to end, a signal kept for a wait not yet recorded, and an answer to an ask about a session.
A message that waits cannot be a `message` event until its run begins, since a run is read
as starting at the last message a person wrote.

Which are contract is decided
([What the record promises](design.md#what-the-record-promises)): the topics a session and
how it stands are rebuilt from, and those a program reads a run by; every other is a
diagnostic and may change. The contract is the event and those topics, and the JSON Lines
file is one store's format.

*Direction.* One list, checked by a test, marked with which topics are contract and which
are diagnostics. Go through the topics that say how a session stands and are not named in
the decision (`signal`, `run/stop`, `run/restart`, `session/removed`, `message/waiting`,
`usage`) and mark each one way. Shape the new ones as they are built, under the rule that old logs still
read: a `session/start` that says nothing runs as the agent is configured.

*Prototype.* [X3](prototypes.md#x3-one-list-of-topics-checked): a test that holds the
reference to the topics the code raises, read from the sources as text. It found the two
topics named above, which are now in the reference. It checks names only: nothing of a
payload, and nothing of which topics are contract.

### C13. What may a session id contain?

A `SessionId` is any string. Children are named `<parent>/<n>`, and `log-read` scopes are
`<session>:<topic>` with `%` and `:` escaped.

The grammar is decided ([What the record promises](design.md#what-the-record-promises)):
lowercase letters, digits and `-`, in segments joined by `/`, a child under its starter,
and the folder store keeps a child's file in its starter's directory. A name is held to it
where a session is named, in the harness, so a store is never the one to refuse an id.

*Direction.* What is left is how long a segment and a whole id may be, since each becomes a
file's name, and what is done with a log that holds an id from before the grammar.

*Prototype.* [X11](prototypes.md#x11-the-log-as-a-folder): the folder store encodes
instead. Any id is then a safe name, capitals and `con` included, and one too long for a
file name refuses the commit that first names it, which closes the stream: a store has no
earlier point to refuse an id at. That finding is why the grammar is the harness's to hold.
The store is not yet made to match.

### C14. Can a session branch from an earlier point?

Sessions are linear with a parent link. Design holds that branching can be added as "a new
session whose parent is event N of another" without changing the log.

It has a first use now: a child that begins from its starter's conversation and runs
another loop ([What a session runs on](design.md#what-a-session-runs-on)).

What a branch is to the session it began from is decided
([What the record promises](design.md#what-the-record-promises)): it refers to those
events and holds no copy, so removing a session removes the branches that begin in it.

*Direction.* What is left: the same spike against the folder store, where a branch is a
new file whose start names an event in another; the two things `parent` then means; and
whether branching is in 1.0 or only shown to be an addition.

*Prototype.* [X8](prototypes.md#x8-a-session-that-branches-from-another): a spike against
the store in memory and the JSON Lines file, not the folder store. The log did not change:
a branch is one `session/start` with `parent` and `from`. It found that a branch can begin
only where the conversation is whole, that `parent` then means two things, and that
removing a session has to remove its branches, since they begin with its events. It has a
command to try it by, `corduroy sessions branch`, as little promised as the rest.

*Found by reading* a comparison of harnesses (4 December 2026). Harnesses that branch a
conversation snapshot the workspace with it: a branch whose files went on changing in the
session it began from is not at that point. A branch here refers to events and leaves the
files as they are. Add to what is left: what a branch does to the workspace, and whether
that waits on kernel snapshots ([B27](#b27-can-code-in-a-kernel-call-back-into-the-agent)),
which want the same proof.

### C15. Can a person answer an ask at `add-on/load`?

Not yet (design, "still to do"). Asks are answered per tool call (`Harness::answer`). One of
the six guarantees waits on its being built: that a person approved what the agent loads
([What is safe by default](design.md#what-is-safe-by-default)).

What happens is decided ([Who asks, who answers and who
speaks](design.md#who-asks-who-answers-and-who-speaks)): what was asked for waits as a
request, the call that asked is told a person was asked, and the answer applies the request
and raises the ask's signal, so nothing is asked for twice. A host name the shell was
refused and a credential the agent asked for wait in the same way, as the result of the tool
call. An ask may state how long it waits, and a bound that passes is a refusal. What a yes
at `add-on/load` attaches to is decided as well ([How people meet
it](design.md#how-people-meet-it)): the grants and not the code, but for a package that
guards a decision point.

*Direction.* What is left is the form: the fields by which `gate/decision`, `gate/answer`
and `Harness::answer` name a load, a session or a refused host name, with old logs' answers,
which name a tool call, still read; how an ask says its bound, and whether a session's
limits may hold one; and how a person meets an ask, since no command, terminal line or
page shows one yet ([H7](#h7-which-names-are-still-to-choose)).

*Prototype.* [X9](prototypes.md#x9-an-ask-that-reaches-a-person-anywhere): the form that
lost, in which the call fails and is made again, for `add-on/load` and `session/start`.
What it found is why the other was chosen. The code stays until the decided form is built.

*Found by use.* [X21](prototypes.md#x21-another-harness-connected-as-a-plugin) asks the gates at a point of its own, for a harness that is waiting
on the answer in another process. An ask there reaches a person only in the form that
lost, and the other side is refused meanwhile; the decided form, in which what was asked
for waits, is what a permission the other side is waiting for wants.

*Found by use.* [X26](prototypes.md#x26-packages-the-agent-writes) asks about a load as a
tool call's ask, which reaches the person at every front end with nothing added. The call
the person allowed is not handed what the gate asked them, so the tool cannot know what
the yes was for unless the same process asked: what was asked, as the gate worded it, has
to travel with the answer.

### C21. What does the stream hold once a store keeps part of the log back?

The read side is built ([What the record promises](design.md#what-the-record-promises)):
`Log::read` with a default, and `EventStream::read` and `read_where`, which are paged, may
fail, and are complete. The reads that cannot fail (`events()`, `session()`, `matching()`,
`after()`, `get()`) answer from memory, so they are complete only while the store hands the
stream everything, which the JSON Lines file does.

What they promise is decided (the same section): the stream holds a session whole or not
at all; one read from memory stays, a session's events or word that the session is not
held; the four that read across the whole log go before the freeze; a store hands over the
workspace's own events and every session with a run unfinished or waiting, and any other is
loaded whole when a read first names it; and the stream may let go of a session with no
run under way.

*Direction.* What is left is how a store finds things without a search. The harness asks
for every session's start, and the add-on host for what each add-on kept, with a query that
names a topic and no session, so a folder store reads every session's file at each
opening. Either a store is told which topics are kept where they are found without a
search (the workspace's file), or `Query` says enough for a store to skip a file, or every
store keeps an index. The same has to be answered for "every session with a run
unfinished", which a store cannot know without reading each session unless the workspace's
file says it. And whether an add-on that reads with `log-read` should know that a read
reached the store, since it is slower and can fail.

*Prototype.* [X11](prototypes.md#x11-the-log-as-a-folder): the folder store, handing over
the workspace file alone. `Log` was enough and the whole command runs over it. It found
that opening still reads every session's file, which is what is left above, and that a
read from memory then loses what was not handed over without an error (a person's words in
refusing a call, after a restart), which is why the four reads go. An agent file can
turn it on for itself, as a prototype: `store = "folder"` in its `[experimental]` table.

## D. Core: gates, capabilities and scopes

### D2. Are the gate requests' JSON shapes contract?

`tool/call` and `add-on/load` requests are described in doc comments
(`core/gate.rs:33-41`).

*Direction.* Yes, under the same rule as events: fields are added, never removed. For
`session/start`, what the request has to hold is decided: where the session starts, what it
can do as the difference from its starter, and how it ends
([What a session runs on](design.md#what-a-session-runs-on)). Its fields' names are not.

*Try with [X5](prototypes.md#x5-the-decision-point-before-a-session-starts).* A child
that inherits its starter's model and one that explicitly runs without a model must be
distinguishable to a gate and after a restart. How should the request and the record
represent that choice while still reading older sessions?

*Prototype.* [X21](prototypes.md#x21-another-harness-connected-as-a-plugin): the first decision point an extension of the standard set declares,
`connected/permission`, asked before a connected harness is given a permission it asked
for. Its request holds the harness, the session here, and the tool call as the other side
describes it. It found that a point belongs to the one plugin that declared it: two
harnesses ask at the same point, and unloading the one that declared it takes it from the
other.

### D10. What form does a tool's question to the person take?

A gate's ask is the only question a run puts to a person today. That a tool can ask
something else (which of these three branches, a value it lacks) is decided, and is in 1.0
([What the core is made of](design.md#what-the-core-is-made-of)): it is not a gate, which
decides whether something may happen, and not a registry, but a tool that asks and waits
for a signal. What no front end knows yet is how to show the question. The agent asking
for a credential by name is one such question
([What is safe by default](design.md#what-is-safe-by-default)).

How it waits is decided: as an ask does, the tool's call waiting for a signal that brings
the reply as its result
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)).

*Direction.* Settle the form before front ends are written: the event's topic and what it
holds (the question, the choices if there are any), what a reply may be (a choice, a
value, a refusal to answer), the signal that carries it, and that a question with nobody
there waits in the log as an ask does. An add-on can provide the tool only if its call can
wait ([E6](#e6-can-an-add-ons-tool-call-wait-for-a-signal)).

### D13. How do session grants narrow event delivery?

[Hearing another session's events requires authority](design.md#capabilities).
The remaining choice is how to combine the add-on's grant with a session's narrower
scope. Without the experimental checks, `add-on-info.subscriptions` is a list of topic globs the
add-on chooses for itself at `activate`, and the WebAssembly add-on host hands each straight
to `ctx.on` (`crates/corduroy-wasm/src/add_on.rs`, `apply`): no grant is looked at, no
session is filtered, and the person never sees the list. So the same events that `log-read`
holds to a `<session>:<topic>` scope can be heard whole, as they commit, by an add-on with
no `log-read` at all, including `message` (the conversation), `tool/call` (every input) and
`tool/result` (every output) of every session. Gating has the same shape: `add-on-info.gates`
asks for every request at a decision point, the `tool/call` request holding the input, and
nothing grants that either.

The world's own sentence, that an add-on which imports nothing "can only compute", is then
true of what it can do and not of what it can learn. And what it learns has ways out that
need no grant: its prompt part goes to the model's provider and into every session's prompt,
its tool results and service answers reach the model and other plugins, a gate's reason is
recorded and shown. With a grant it already holds for another purpose (`fs-write` to its own
directory, `state`, `http`), what it heard is kept or sent. The shipped add-ons show the
spread: `inspect` has no grants and hears every `tool/result`; `skills` hears every
`tool/result` and may write its directory; `viewer` holds `log-read = "*"` and uses its
subscriptions only as a doorbell, reading what changed through `log-read`.

Why it cannot wait: the field and its meaning are part of the world, which freezes, and a
grant table that says nothing of hearing is a promise to the person that the agent file
does not keep. Narrowing what an add-on hears after 1.0 breaks add-ons written against it.

*Direction.* What an add-on may hear is what it may read: deliver `on-event` only for events
its `log-read` scope reaches, the same `<session>:<topic>` check, so that one grant says both
and the agent file shows it. Without `log-read` an add-on hears only what is its own: the
topics under its name and the `tool/*` events of its own tools' calls. That needs no new
interface (the grant exists, and the export stays), is the reading the `viewer` already
follows, and leaves the add-ons that rely on more to ask for it by a line of their entry
(`inspect` and `skills` would ask `log-read = ["*:tool/result", "*:run/end"]`). Gating goes
the same way, as a grant of the points (a `gates` key of the grant table, or the decision
point read as a scope of the capability whose calls it sees), so that a guard is visible
where the person grants.

*Decided since* (7 December 2026), within that direction:

- *Refused at activation.* A subscription or a gate the add-on's grant does not reach
  refuses the add-on at `activate`, and says which, as an import without a grant and a gate
  at an undeclared point already do.
- *`corduroy check` lists what each add-on hears and gates.*
- *An extension's listener is held to nothing.* Extensions are trusted, as with every other
  capability.

What is left is narrowing. An add-on's grant is fixed while it is loaded: narrowing it is a
reload, which runs `activate` again and so meets the check above. A session's own grants
(decided, not built: [What an extension can reach](design.md#what-an-extension-can-reach))
narrow at each host call instead, since sessions come after the add-on starts. *Direction.*
Hearing does the same: an event of a session is delivered only if the session's `log-read`
reaches it too, and one that does not is left out in silence, as `log-read.read` leaves out
what it does not reach.

*Prototype.* [X37](prototypes.md#x37-what-an-add-on-hears-held-to-its-grant), behind the
switch `hearing = "granted"`: what a WebAssembly add-on hears held to its `log-read` grant,
refused at start and filtered at delivery, with the default agent's listeners given the
grant they need. It found that holding hearing to a capability the add-on does not import
is a grant the person cannot tell is used, and that gates are still not held.

*Prototype.* [X39](prototypes.md#x39-a-guard-declared-before-it-starts), behind the switch
`guards = "declared"`: gating held to the points an entry lists in `gates`, and an add-on
loaded by an add-on to what its loader may. It found that a loader cannot narrow what it
passes on without a new function of `add-ons`, that a package has no word for its points,
and that prompt parts and services are still contributions no grant holds.

*As it stands.* `crates/corduroy-wasm/tests/between_add_ons.rs`,
`as_it_stands_an_add_on_hears_what_its_log_read_grant_does_not_reach`: an add-on that may
read nothing hears a person's message in a session it has no part in. And
`tests/plugin_depth.rs`,
`as_it_stands_an_add_on_holding_no_authority_can_load_a_guard_over_every_tool_call`.

### D14. How are shared prompt parts and service names authorized?

*Decided since.* [Contributions that affect other plugins or sessions need explicit
authority](design.md#capabilities). This includes adding to a shared prompt and claiming a
shared service name. Work internal to an add-on needs no extra approval within its
grants. What remains is how the entry declares each contribution and how a loader
can narrow it for a child.

What an add-on *reaches* is granted; what it *contributes* mostly is not. Of the five things
an add-on says it contributes at `activate` (tools, subscriptions, a prompt part, gates and
services), tools go by its name, subscriptions are [D13](#d13-how-do-session-grants-narrow-event-delivery)'s,
and gates are held to its entry by a prototype
([X39](prototypes.md#x39-a-guard-declared-before-it-starts)). The other two are open to any
add-on, however it was loaded:

- *A prompt part* is put in the system prompt of every session. An add-on loaded by one that
  holds nothing but `add-ons` can say whatever it likes to the model, in every session,
  for as long as it is loaded.
- *A service name* is taken by whichever plugin registers it first. The names are decided
  ([E18](#e18-which-service-names-are-the-harnesss): a plugin's own are `<plugin>/…`, a bare
  one the harness's) and not held to, so an add-on can take a name another plugin was about
  to provide, and every caller whose grant names it reaches the add-on instead.

Why it cannot wait: both are fields of `add-on-info`, read by every add-on host, and an agent
file that grants nothing should mean an add-on that changes nothing the model is told.
Holding them later refuses add-ons written against the open form.

*Direction.* Hold both as X39 holds gates, refused at activation: a service name an add-on
provides must be under its own name (E18's rule, held at last), with a bare name only where
its entry says so, as `[tools]` gives a bare tool name; and a prompt part only where the
entry says `prompt = true`, an add-on loaded by an add-on having one only where its loader
may. Then an entry shows all an add-on contributes but its tools, and what an add-on passes
on is never more than it holds.

*Found by* `tests/plugin_depth.rs` (7 December 2026), which built the tree as deep as it goes.

## E. The add-on world

### E2. Can what a guest returns grow?

`tool-spec` and `add-on-info` can: each ends in a list of named values
([How the add-on world grows](design.md#how-the-add-on-world-grows)). `content` is still
text or an image, and gains no case within 1.x, so whatever is to grow there has to be
given its place before 1.0.

*Direction.* A general typed block (`mime-type`, `data`) beside `image`. Say whether the
core's `ToolSpec` keeps the named values it does not know, so that a gate or another
plugin can read what a tool said that this add-on host has no word for.

### E5. Can a header mix text and a secret?

A `header-value` is all text or all secret (`wit/corduroy.wit:333`), so
`Authorization: Bearer <secret>` works only if the stored secret includes `Bearer `.

*Direction.* A value as a list of text and secret parts.

### E6. Can an add-on's tool call wait for a signal?

Natively, yes (`call::wait_for`). The world has no such call; an add-on waits only by
starting a child session.

[What the core is made of](design.md#what-the-core-is-made-of) leans on waiting twice: a
tool that asks the person a question, and an agent that waits for the next message from
another. If an add-on cannot wait, both have to be extensions.

Where it goes is decided: waiting changes how a run proceeds, which no grant of `session`
covers, so it is an interface of its own, in the 1.0 world
([How the add-on world grows](design.md#how-the-add-on-world-grows)).

How a signal is named is decided too: `<plugin>/<what>`, raised only by the plugin whose
name it carries, through the `sessions` service, which an add-on reaches as well
([What an extension can reach](design.md#what-an-extension-can-reach)).

*Direction.* What is left is its shape, before extensions start raising signals: what the
call hands back to the add-on once it has said its result will come with a signal, and what
the grant is scoped by (the part of the name after the plugin's is the natural resource).
Its first users are a tool that waits for a person's answer to an ask
([C15](#c15-can-a-person-answer-an-ask-at-add-onload)) and the tool that asks the person
([D10](#d10-what-form-does-a-tools-question-to-the-person-take)).

*Found by use.* [X21](prototypes.md#x21-another-harness-connected-as-a-plugin) is the first to wait for a signal that is no session's end, natively.
What it met bears on the shape: a signal can come before the step that recorded its wait
is over, which the loop lost and now does not; what a signal brings is text, and the
result it becomes always says it succeeded; and nothing bounds the wait.

*Decided since* (8 December 2026, built). The service form is the `sessions` service's:
an add-on's tool call waits through its method `wait` for a signal under the add-on's own
name, and the add-on raises it later through `signal`, as an extension does through
`Outside`, by the same code; `waits` lists the waits under its name. A signal says what it
brings beside its text: `ok` or `failed`, from whoever raises it, and `lost`, from the
harness alone, when it gives a wait up (a stop, a child that is gone). A failed or lost
signal's result is an error, to the model and in the log, as any tool's that failed. The
grant is the `service` grant (`sessions:wait`, `sessions:signal`); a grant scoped by the
part of the name after the plugin's, and an interface of its own in the world, are still
open, as is a bound on the wait.

*Prototype.* [X27](prototypes.md#x27-a-tool-call-that-waits-for-a-time): the service form
the design says comes first. An add-on's tool call waits through the service `scheduler`,
under a `service` grant, for a signal the scheduler raises; the add-on raises nothing.
What the add-on is handed is the service's answer (`{"signal", "due"}`), and what it
returns after that is dropped, an error included, as is a second wait of the same call.

### E8. How does a model call cross the boundary?

Text in, a string out today (`wit/corduroy.wit:300-318`). What it carries is decided ([What
the core is made of](design.md#what-the-core-is-made-of)): the core's one request without
tools, a reply with a message, usage and the reason the model stopped, models named
`<provider>/<model>`, and a way to list the models a grant reaches with their descriptions.
The add-on host already fills in the core's request from the text it is given, names models
that way and records the usage and the reason; what an add-on is handed back is still only
the text.

*Direction.* What is left is the form. The request, the reply and the description all grow,
and a record in the world does not, so they are JSON text in the shape a `message` event
holds (which an add-on already reads through `log-read`) unless
[E13](#e13-when-is-a-value-json-text-and-when-a-typed-record) says otherwise. Listing models
is a function of `llm`: it shows only what the grant already reaches
([How the add-on world grows](design.md#how-the-add-on-world-grows)).

### E11. Should every host call be able to fail?

`tools.list`, `add-ons.loaded` and `session.stopping` return plain values; they can never
report a refusal.

*Direction.* Decide whether that is deliberate before the signatures freeze.

### E13. When is a value JSON text and when a typed record?

Gate requests, service payloads and configuration are JSON text; events and tool specs are
records.

Two decisions lean on the answer. A record gains no field and a variant no case within 1.x,
and whatever the harness newly asks of an add-on is JSON through `handle-call`
([How the add-on world grows](design.md#how-the-add-on-world-grows)).

*Direction.* State the rule (JSON where the shape is the add-on's or grows; records where
the add-on host must read it).

*Prototype.* [X45](prototypes.md#x45-typed-settings-for-extension-kinds) kept JSON
at the boundary and let the recipient own the type. A native extension can make
the type known before startup. [X46](prototypes.md#x46-webassembly-add-on-settings)
reads a schema directly from a WebAssembly file before running the guest.
WIT checks the activation envelope. The host checks the JSON in both directions.
Would a common WIT type for settings buy enough to justify changing the world?

### E14. Can a running tool report progress?

It can learn it is stopping; it cannot say how far it has got.

[What the record promises](design.md#what-the-record-promises) decides where it goes: to a
live channel in the loop and, at a coarse grain, into checkpoints in the log, reported
through the current call. A native tool reaches the current call; an add-on does not.

How an add-on reaches it is decided: reporting is something new, which no grant of
`session` covers, so it is an interface of its own, in the 1.0 world
([How the add-on world grows](design.md#how-the-add-on-world-grows)). The shipped `bash` is
an add-on, and a long command is the case that wants it most.

*Direction.* What is left is its shape, which waits on the live channel and checkpoints
being tried against a real provider: what a report holds, how often one may be made, and
what the grant is scoped by.

*Prototype.* [X33](prototypes.md#x33-a-tool-call-that-reports-how-far-it-has-got): a
report through the current call (`call::progress`), shown on the live channel and
checkpointed as `tool/progress`, behind the switch `tool_progress`. The shell kernel
reports each line a command writes, which reaches the shipped `bash` with no interface of
its own: the kernel's host call runs inside the call the harness serves.

### E16. Are loads by an add-on durable?

An add-on loaded by an add-on is gone after a restart unless its loader loads it again.

What the host owes is decided ([How people meet it](design.md#how-people-meet-it)): a
package the person approved is loaded again at start, from their answers, and a bare
component loaded through `add-ons` lasts as long as its loader, as today. What the call
returns while the person has not answered is decided too
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)): it
is told that a person was asked, with the ask's id, and the load stays a request until the
answer comes.

*Direction.* What is left is the interface, whose meaning freezes: how an add-on asks for a
package to be loaded (a function of `add-ons`, inside its grant, or the load that exists
given a folder). How "a person was asked" is said in the world is built: `host-error`'s
case `asked`, with the ask's id ([How the add-on world grows](design.md#how-the-add-on-world-grows)).

*Prototype.* [X26](prototypes.md#x26-packages-the-agent-writes): packages loaded again at
start from the person's answers, by an extension of the host's and with no loader; and a
service, `packages`, by which an add-on loads one the person allowed. A load they have not
allowed is refused to an add-on as `denied`, which is all it can be told today.

### E18. Which service names are the harness's?

What the harness newly asks of an add-on goes through `handle-call`, under a service name
it defines, and a prefix is to be set aside for such names, so that a later one cannot
be a name an add-on already answers to
([How the add-on world grows](design.md#how-the-add-on-world-grows)). Today the names are
bare: the loop asks for `compaction`, the harness provides `sessions`, and an add-on may
list any name in `provides`. `sessions` is about to grow: raising a signal, starting a
session and sending one a message from anywhere
([What an extension can reach](design.md#what-an-extension-can-reach)), so its name and its
methods' payloads are the first to settle. Its methods' names are now written in grants: a
`service` grant names `service:method`, and a bare name every method, which is built.
Today `sessions` has one, `start`. A third name is on its way: the service by which an
add-on answers for each step of a loop ([What a session runs on](design.md#what-a-session-runs-on)).

Decided since ([What an extension can reach](design.md#what-an-extension-can-reach)): no
prefix is set aside. A bare name is the harness's, so `sessions` and `compaction` stay as
they are; a plugin's own service is `<plugin>/…`; and a plugin that provides a bare name
the harness has not defined is refused.

*Direction.* What is left is the form, before 1.0, since the names in `provides` are
inside built add-ons: how a plugin's own service is written in `provides` and in a
`service` grant, where `:` already divides a service from its method; and where the one
list of the harness's names and their payloads is kept (with the topics,
[C11](#c11-which-topics-and-payload-fields-are-frozen-and-where-is-the-one-list)).

### E19. How does a loader request approval for a child guard?

*Decided since.* [The operator approves each new guard](design.md#who-asks-who-answers-and-who-speaks).
A loader can propose which points its child guards. Its own list alone cannot authorize
the child. A future grant for approving rules automatically would need a defined scope
and a way to review changes. The current decision leaves that delegation for later.

Where guards are held ([X39](prototypes.md#x39-a-guard-declared-before-it-starts)) an add-on
loaded by an add-on may guard exactly what its loader may: `load-request` has no field for
points, so a loader cannot pass on part of its list, nor a person read in the request which
points the child is meant to guard. A loader that may pass a guard on is itself a guard, and
may not import the capability its point decides (`corduroy_core::add_on::DECIDED_BY`).
The same holds for anything else [D14](#d14-how-are-shared-prompt-parts-and-service-names-authorized) would
hold: a prompt part, a service name.

Why it cannot wait: what `load-request` carries is the world's, and a record does not grow
([How the add-on world grows](design.md#how-the-add-on-world-grows)).

*Direction.* One new function of `add-ons`, taking a request that says what the child
contributes beyond tools (the points it guards, whether it has a prompt part, the services it
provides), each narrowed to the loader's own as grants are. Decide it with the manifest's word
for a package's points ([H7](#h7-which-names-are-still-to-choose)), so that the agent file, a
manifest and a load say it the same way.

## F. The add-on host

### F1. Can the add-on host's limits and errors grow?

`Limits` has public fields and no constructor (`crates/corduroy-wasm/src/runtime.rs:19`),
`WasmError` is closed, and `CAPABILITIES` is typed `[&str; 16]`, so the next capability
changes its type.

*Direction.* Growable `Limits` and `WasmError`; a slice for `CAPABILITIES`.

### F2. Which resources are capped?

Linear memory and fuel. Tables, the number of memories and instances are not set
(`crates/corduroy-wasm/src/add_on/instance.rs:52`).

*Direction.* Decide the full list, since each is a field on `Limits`.

### F4. Does the plugin tree know an add-on has stopped?

Design: "still to do: the same limit in the plugin tree itself". A stopped add-on is still
`Active` in `App`.

*Direction.* Decide whether this needs a new `FiberState` and a way for a plugin to report
it, both of which are the core's.

The same gap from the other side: a loader is not told when what it loaded goes another way.
The host disposing it, or its failing to start, leaves it in the loader's list, and the
loader refuses to load the name again until it unloads what is not there
(`as_it_stands_a_loader_still_lists_a_child_the_host_unloaded`, `tests/plugin_depth.rs`).
Whatever tells the tree an add-on stopped should tell its loader too.

### F5. Does a protected path reach add-ons already loaded?

`WasmRuntime::protect` is a by-value builder: an add-on loaded from an earlier copy does not
see a later protection.

*Direction.* Share the list, or document the order.

### F6. How long does a session's instance of an add-on live?

An add-on is to have an instance for each session that calls it, and one for what belongs
to no session, with no memory shared between them
([What an extension can reach](design.md#what-an-extension-can-reach)). Today there is one
instance, and the restart limit, the queue of events and `activate` all assume it.

How long one lives is decided ([What a session runs on](design.md#what-a-session-runs-on)):
an instance's memory is a cache, the add-on host may let one go whenever none of its calls
is running, and how long and how many are limits of the add-on host. Registrations are taken
from the first `activate`, and traps are counted for the add-on and forgiven after a spell
of calls that did not trap.

*Direction.* What is left is the queue. An event that arrives while an add-on is in a call
waits in a queue of the add-on's own
([Events, gates and hooks](design.md#events-gates-and-hooks)): say whether that queue is
each instance's, how many events it holds, and what becomes of them when the instance
traps, is let go, or the add-on is stopped. And the figures: how long an instance may sit
unused, how many may live at once, and how long a spell of clean calls forgives.

Where the code stands: the queue is built for the one instance there is, and so had to
answer each of these one way, none of them confirmed
([Prototypes](prototypes.md#built-from-decisions-and-what-that-left-open)): it holds 1024
events (`Limits::missed_events`) and drops the oldest with an `add-on/missed`; it outlives a
trap, and the instance started in its place hears what was kept; a stopped add-on's is
dropped.

### F7. Is the contract of every add-on host written in the core?

*Decided since* (6 December 2026, not built; the whole answer is in
[Three tiers](design.md#three-tiers-core-extensions-add-ons)): an add-on host is an
extension of the standard set, and `corduroy-wasm` the reference one; the contract every
add-on host keeps is written in `corduroy-core`, as data and plain functions, and stays
`no_std` and dependency-free; the capabilities are the contract and `wit/corduroy.wit` is
their WebAssembly binding; an `[[add-ons]]` entry picks its add-on host by an optional
`runtime` key, `"wasm"` when it is left out, never guessed from the file's extension and
with no value for "none"; a command may hold several; a load may cross add-on hosts, since
the grant is checked and not the code; every add-on host raises the five add-on events;
`Limits` stays as it is until an add-on host that is not WebAssembly shows which are shared;
checks in `corduroy-conformance` come before a second add-on host; and *add-on host* becomes
the word for any of them. Nothing is left to decide; the entry stays until the code
matches, which is in large part now: see below.

Where the code stands. The order of work is done, as far as building it went:

1. *The contract is in the core*, `corduroy_core::add_on`: the capabilities and which are
   linked with no grant, lent a registry or decided at a point (`CAPABILITIES`,
   `UNGRANTED`, `LENT`, `DECIDED_BY`), the add-on events' topics, naming (`tool_name`),
   narrowing a grant (`narrowed`), a gate that holds what it decides (`gates_its_own`),
   what is not granted (`missing`), paths (`resolve`, `scope_key`, `protects`), bounded
   waits (`bounded`), and the `AddOnHost` trait an add-on host is plugged in by
   (`Load`, `Loaded`). `corduroy-wasm` calls it, and implements `AddOnHost`.
2. *The `Standard` holds add-on hosts by kind* (`Standard::with_add_on_host`,
   `corduroy_std::add_on_host`), and an `[[add-ons]]` entry names one by `runtime`; the
   command builds no add-on host by hand.
3. *`corduroy-conformance` checks an add-on host* (`add_on::check`, with a probe add-on in
   the add-on host's own form): what its code asks for, that one not granted it does not
   start, naming and bare names, a call within the grant, beyond it, and to a protected
   path.
4. *An add-on host that is not WebAssembly* passes those checks, built from the core alone:
   `corduroy-js`, JavaScript on QuickJS, behind the switch `js_add_ons`.

*Prototype.* [X36](prototypes.md#x36-an-add-on-host-that-is-not-webassembly) says what the
second add-on host found. What does not match the decision yet:

- *A load from an add-on stays with its loader's add-on host.* The add-on world's
  `load-request` has no `runtime`, so `add-ons.load` is handed to the loader's own
  `AddOnHost`. Crossing needs the field, which is a change to a record and so a new
  function or interface ([How the add-on world grows](design.md#how-the-add-on-world-grows)),
  and the add-on hosts held where an add-on host can find them.
- *`x-packages` builds a `WasmRuntime` itself* (`x-add-on-runtime`), not an add-on host of
  the `Standard`'s.
- *What is still written once, in `corduroy-wasm`*: a tool handed between a bare name and
  its full one (`tool/named`), the `state` store rebuilt from `state/*` events, secrets as
  handles, and the queue that says `add-on/missed`. A second add-on host that offered those
  capabilities would write them again.
- *Each capability is described once outside WIT* only by name: what each reaches and is
  scoped by is prose in [Sandboxing](design.md#sandboxing).

*Prototype.* [X40](prototypes.md#x40-the-harness-in-a-web-page) is a third add-on host,
on a browser's engine and written in JavaScript, which could not implement `AddOnHost`:
the trait and the path rules are behind `std`, so it plugs its add-ons in as an
extension's parts and asks the core only whether a call is within its grant.

### F8. Can an add-on be replaced while the agent runs?

A fixed bug in an add-on reaches a running agent only by a restart today. That loses
nothing the log holds (sessions, conversations and the add-on's `state` are rebuilt from it,
and `continue_run` takes up an unfinished run), but it loses what a running tool call held,
and it stops every session to change one add-on.

The pieces of a swap are there and do not add up to one:

- *`App::reload` keeps the old code.* It reverts the plugin's effects and applies it again,
  and a `WasmAddOn` holds the component it compiled at load, so a reload runs the same
  bytes. It is for retrying a plugin that failed.
- *Dispose and load is two changes.* The host can dispose the add-on's fiber and load a
  `WasmAddOn` from the new file, through `Harness::app` or `Requests`, which are applied in
  order between steps. Nothing says the new one is the old one's successor: its bare names
  from `[tools]`, its grants and its place in the tree are given again by whoever loads it,
  or lost.
- *`add-on-manager` replaces only its own.* `add_on_unload` and `add_on_load` swap an
  add-on it loaded, and the load is asked of the gates at `add-on/load` with the new hash.
  An add-on the agent file loaded cannot be reached this way, and the command has no way to
  swap one without a restart.
- *What is in flight is not said.* A tool call running on the old instance holds it and
  likely finishes on the old code; events queued for the old instance are dropped with it
  ([F6](#f6-how-long-does-a-sessions-instance-of-an-add-on-live)).

Why it cannot wait: what an add-on may assume across a swap (that `activate` runs again,
that `state` is what the old version left, that no call of the old version overlaps one of
the new) is part of the world's meaning, and add-ons will be written against whatever is
true by accident.

*Direction.* One change in the plugin tree, `replace`: the new component takes the old
one's fiber, name, bare names and grants, applied between steps so no step sees both or
neither. It waits for calls on the old instance to return (bounded, as every wait inside an
add-on's call is), hands the events it kept to the new instance, and records
`plugin/replaced` with both hashes. The new version is held to the old grants: an import,
subscription or gate they do not reach refuses it at activation
([D13](#d13-how-do-session-grants-narrow-event-delivery)), and asking for more is a new request to the
person, as a package whose code changed is asked about again. `state` carries over
unchanged; a version that needs to reshape it does so in `activate`
([B22](#b22-does-a-plugin-or-its-stored-state-have-a-version)). Questions left: whether
the command watches the agent file's add-ons for a changed file or swaps only when asked
(a command, a front end's action); and whether `add-on-manager` may replace what it did not
load, which would need a grant naming it.

*Prototype.* [X38](prototypes.md#x38-an-add-on-replaced-while-the-agent-runs), behind the
switch `replace_add_ons = true`: `App::replace` in the core, and the command replacing an
add-on whose file changed before the next run, from the same entry. It found that a running
call is not waited for, children are lost, and `Requests` has no `replace`.

### F9. Is how deep add-ons load add-ons bounded?

Nothing but the names an `add-ons` grant reaches bounds a chain of loads: an add-on granted
`*` passes on `*`, and `tests/plugin_depth.rs` loads one twelve deep
(`as_it_stands_nothing_but_the_names_granted_bounds_how_deep_loads_go`). Every add-on in the
chain is an instance with its own memory, and an add-on can load as many side by side. A
cascade of events has a bound of the add-on host's (`Limits::cascade`); loads have none.

Every `add-on/load` request names the loads that led to it, as `loaders`
([X39](prototypes.md#x39-a-guard-declared-before-it-starts)), so a gate can bound depth with
a line, and does in `a_gate_can_bound_how_deep_loads_go_from_the_loaders_it_is_shown`.

Why it cannot wait: a bound set after add-ons rely on depth breaks them, and `loaders` is in a
gate request, whose shape is [D2](#d2-are-the-gate-requests-json-shapes-contract)'s.

*Direction.* A limit of the add-on host on depth and on how many add-ons one may have loaded at
once, as `Limits` has for a cascade, refused as `limit`; and `loaders` kept in the gate
request, so a policy tighter than the limit is a gate's.

## G. The loop and the extension tier

### G5. Which harness types are in the stable set?

[What is stable](design.md#what-is-stable) names `Operation`, `Operations`, `Loop`, `Loops`,
`Provider`. An embedder also depends on `Harness`, `Run`, `Journal`, `Session`,
`Status` and `Outcome`.

[What an extension can reach](design.md#what-an-extension-can-reach) changes who uses
which. The journal is the host's: a loop or an operation reads a session's snapshot and
does not write on a journal. `Operation::run` takes a context; `Run` gains a single tool
call and no longer hands out the `Harness`; and extensions get a handle on sessions (start,
signal, message, list, read) and the host a driver.

Who is promised what is decided (2 December 2026;
[What it is for](design.md#what-it-is-for)): what an extension implements, registers in
and is handed is stable at 1.0, and what only a host touches is not promised and may
move. Embedding works and is kept working by the prototype below.

*Direction.* List them, with the new ones, by who may use each: an extension, or only a
program that embeds the harness, and mark the second list as not promised. Make the ones
that will grow growable: `HarnessError`
(`src/harness.rs:55`), `Outcome` (`:185`), `Answer`, `SessionInfo`, `Ask`, `Wait`
(`src/session.rs`), the fields of `Status::Waiting`. List with them the actions an add-on's
loop may answer with, which are `Run`'s parts
([What a session runs on](design.md#what-a-session-runs-on)).

*Prototype.* [X10](prototypes.md#x10-an-agent-built-from-the-core-and-the-loop-alone): an
agent that is not the shipped one, built from the public surface with nothing from
`corduroy-std` and no add-on host. Everything a harness is expected to give could be
built, and it lists the types that took: `Step`, `End`, `StandardLoop`, `Reports`, `Retry`,
`Piece`, `ProviderError`, `Seen` and `Outside` beside those named here. Nine things it could
not do, or could do only by a side route, are held down by tests, a tool call nothing
bounds ([G15](#g15-how-does-the-harness-bound-a-tool-call)) first among them.

*Built.* [The loop](design.md#the-loop) offers pending actions in order through
`Run::take_with` and `Loop::take`. A completed operation bypasses the layers.

*Still open.* [X35](prototypes.md#x35-loops-that-take-one-part-of-the-step) tries a
named loop that combines other loops. Should a host also be able to select a list
directly? Try two checks that need the same reply before it is kept. If one needs
to wrap the other, can that be added after the freeze without breaking existing loops?

### G6. What can a person answer to an ask?

`Answer` is closed: allow, or deny with a reason. "Always allow this tool" has no form.

What an answer may be is decided
([Events, gates and hooks](design.md#events-gates-and-hooks)): allow or deny, once or from
now on, for exactly what was asked or within a pattern the person names; a yes carries no
words and a no carries a reason. Where a lasting answer is kept is decided too
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)):
the host records it, for this workspace or, once promoted, for every one, at account
level; a gate applies it by reading the record and keeps no state for it; a pattern is
matched against a subject the gate names in its ask; and one command lists the answers and
takes any back.

One thing waits on this. A small model refused a `write` by a person does the same thing
with `bash`, and the second question shows a shell command with nothing to say that it
follows a refusal ([what a small model does](local-model-findings.md)). That a question
follows a refusal of the same target is said by the gate that asks, and not worked out by a
front end, so that the terminal, the page and anything else show it alike. It is built
together with the lasting answers, since a remembered refusal is the same mechanism as a
remembered "always allow", pointing the other way.

*Direction.* What is left is the form, built with
[C15](#c15-can-a-person-answer-an-ask-at-add-onload): `Answer` made growable and given its
cases; how `gate/answer` writes an answer's reach and how one is taken back; how a gate's
ask names its subject; how a gate in one workspace reads an answer promoted to every
workspace, which is not in that workspace's log; the field by which a gate flags a question
that repeats what was refused; and the commands' names
([H7](#h7-which-names-are-still-to-choose)).

*Found by use.* [X20](prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol): the Agent Client Protocol puts a gate's question to a client with
four answers, allow or reject, once or always. Only the two that mean once can be offered:
an `Answer` has no way to say that it lasts.

### G7. Is `anyhow` part of the contract?

`Operation::run` and `Journal`'s methods return `anyhow::Result`.

*Direction.* Accept it and say so, or use the harness's own error.

### G8. May the API differ by feature?

`Harness::app()` returns a standard-library guard; `kernels()` and provider `serving()` are
feature-gated.

*Direction.* Decide what an extension that builds for both a desktop and a device may use.

### G9. What of a streamed answer is still to settle?

A provider streams: it tells the pieces of its answer as the model writes them, the loop
shows them to whoever watches a session and checkpoints them in the log, and a request that
never answered leaves what it had written
([What the record promises](design.md#what-the-record-promises)). That was tried against a
streamed response on loopback and not yet against a provider over the network.

That what a model thinks is kept in a checkpoint whole is decided
([What the record promises](design.md#what-the-record-promises)).

*Direction.* Two things are left. Whether a tool call is told as it is written or only
whole: the piece has room for either, and oi-kit gives it whole. And whether the
checkpoint interval is a key of the agent file or stays the host's to set
([H3](#h3-what-of-the-harness-can-the-agent-file-set)).

### G10. Why did the model stop, and why did it fail?

`ModelReply` says why the model stopped, when its provider does (`StopReason`: finished,
cut off at its limit, asked for a tool, refused; the set can grow), and the reason is
recorded. A session says how the model's last answer stopped (`Session::stopped`), and
the terminal tells the person when it was cut off or declined. A run whose answer was cut off
ends as `cut-off`, not `finished`; beyond that the loop acts on none of it: what to do (go
on after a cut-off answer, ask the person after a refusal) is policy, for a step of the
loop an extension adds. `ProviderError` is text, so a loop cannot tell a full
context from a rate limit or a bad key.

*Direction.* What is left is whether those four are the reasons, and a kind on the error.

*Prototype.* [X17](prototypes.md#x17-going-on-after-an-answer-that-was-cut-off): the
policy the text above leaves to an extension, written as one: a cut-off answer is asked to
go on, a few times at most (`go_on`). It found that the run's answer is then its last
piece, and that the request to go on is recorded as the person's and begins the turn's
counts again.

### G11. What can be set per request?

`ModelRequest` carries messages, tools and a system prompt. The token limit, temperature,
thinking, tool choice and a required output shape are fixed per provider entry.

The provider entry's other keys are settled
([How people meet it](design.md#how-people-meet-it)). `max_tokens`, `temperature` and
`thinking` stay as written until this is answered, and are the last of that entry's keys to
confirm.

*Direction.* Decide which belong on the request (it is growable) and which stay
configuration. The request is the core's now, and a plugin's model call fills in the same
one ([What the core is made of](design.md#what-the-core-is-made-of)), so a setting put
there is one an add-on can use too.

### G13. Can a person send more than text?

`run_in` takes `&str` (`src/harness.rs:611`). `Message` and the provider adapter already
carry images both ways; nothing puts one into a user's message.

*Direction.* A way to run a `Message`, and a decision on how the command accepts a file.

*Prototype.* [X19](prototypes.md#x19-prototypes-switched-on-from-the-agent-file):
`Harness::run_message_in`, and `corduroy run --attach <picture>`. It found that a picture
was dropped without a word for any model the provider's library does not know to see,
whatever the agent file stated; that is mended, and what is left is that a part the model
is not sent is said to the model and not to the person.

*Prototype.* [X20](prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol) adds the same for a front end: `Outside::say_message`, since a prompt
of the Agent Client Protocol may hold a picture and `Outside::say` took text alone.

### G15. How does the harness bound a tool call?

*Built.* [The harness owns tool deadlines](design.md#what-an-extension-can-reach).
Rust hosts set `Harness::with_tool_limit`. The default is unlimited. The agent file's
`tool_seconds` setting is still experimental.

*Still open.* How do a tool's budget, the agent file's limit and the run's remaining time
combine? How does a host say which limits it can enforce ([G26](#g26-where-does-the-loop-get-what-a-runtime-gives))?
The [record](reference/events.md) already says `"error": "timed-out"` when the harness
stops waiting. How should it say whether the work itself stopped?

*Prototype.* [X10](prototypes.md#x10-an-agent-built-from-the-core-and-the-loop-alone)
holds down how it stands: a run given 20 ms ends when its tool returns, 200 ms later.
[X13](prototypes.md#x13-a-bound-on-a-tool-call) tries a single limit, switched on with
`tool_seconds`: the harness stops waiting, tells the tool to stop and the model that the
call timed out. It found that the harness can stop waiting and cannot stop the tool, that
the bound cannot be kept where a tool runs on the loop's own thread, and that one bound
for every tool is too coarse.

### G17. Where is usage added up?

Per request, as `usage` events, and for an add-on's `llm` call on its `llm/response`.
`Outcome` has no total.

Who adds up, and what a cost is, are decided ([What a session runs on](design.md#what-a-session-runs-on)): a
run's end says what was spent in its session, its own requests and the model calls add-ons
made for it, and the total over everything a run started is a reader's sum. Cost is in
1.0. It is written as a whole number of millionths of a currency with the currency's code,
priced from the model's description in the agent file where the provider states none, and
a session with a budget of cost on a model that has no price is refused.

*Direction.* What is left is small: the key by which an agent file gives a model its
price; what is done with a cost a provider states in another currency than the budget's;
and whether `Outcome` carries the total.

*Prototype.* [X7](prototypes.md#x7-what-a-run-used-on-its-end): a `run/end` holds `used`,
the run's own requests added up. It does not yet count an add-on's model calls, which the
decision asks for, and holds no cost.

*Found by use.* [X21](prototypes.md#x21-another-harness-connected-as-a-plugin): what a connected harness spent on a task is in its own log and
nowhere in this one, so a reader's sum over everything a run started has nothing to add
for it.

### G19. Who decides what the model sees?

The loop sends the session's projection, which only a `compaction` event changes. Dropping
old tool results, trimming images, marking cache points and adding reminders are other ways
to manage a context, and an extension can do none of them without writing to the log.

That shaping the request is a step of its own is decided
([Keeping within what the model holds](design.md#keeping-within-what-the-model-holds)):
extensions register one as they register an `Operation`, it changes what is sent and not
the record, and it is not a ninth kind of contribution.

What the model was shown can be read back only in part: a request names its system prompt
and its tool declarations by hash, and the log holds each once
([What the record promises](design.md#what-the-record-promises)). The messages it carried
are taken to be the projection, which stops being true once a step may change them.

Two more things are decided
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)):
every request is shaped, whichever loop asks, and a step is handed each message's source,
since marking for the model who spoke is such a step's work.

What a step may change and what is recorded are decided too (2 December 2026;
[Keeping within what the model holds](design.md#keeping-within-what-the-model-holds)): the
messages, the system prompt and the tools, and never the model; a shaped request always
names the steps that changed it and a hash of what was sent, and is kept whole only where
that is asked for; and an add-on may come to be such a step, after 1.0.

*Direction.* What is left is the form, before extensions write such steps: the registry
and the trait, and what a step is handed (the core's `ModelRequest`, and what of the
session); the order several run in, name order as for prompt parts and gates or an order
they state ([B10](#b10-in-what-order-are-prompt-parts-rendered)); and how an agent is set
to keep what was sent whole, and where that is kept.

*Prototype.* [X2](prototypes.md#x2-shaping-a-request): a `Shapers` registry in the loop,
a `Shape` handed the session and the core's `ModelRequest`, run in name order by the
standard loop, free to change the messages, the system prompt and the tools and not the
model, with `shaped` and `messages_hash` on the `model/request` of a request something
changed. An add-on cannot be one. It found that the record says a request was shaped and
not how, and that a loop which does not ask for shaping gets none.
[X16](prototypes.md#x16-two-shapers-to-turn-on) is the registry's first real use: old
tool results sent as stubs (`trim_results`) and tools described in a sentence
(`tool_descriptions`). It found that a shaper which changes its mind at every request
undoes a provider's cache, and that a shaper is handed a result without the tool that
made it.

*Prototype.* [X28](prototypes.md#x28-an-add-on-that-shapes-what-the-model-is-sent): an add-on
as a shaper, through a service the harness names (`shaping`), switched on with `shaping`;
with [X26](prototypes.md#x26-packages-the-agent-writes), one the agent wrote. It found that
a shaper that fails is silent unless it says so, that the whole conversation crosses the
boundary at every request, and that nothing holds an add-on's answer to the
conversation's shape.

*Found by reading* a comparison of harnesses (4 December 2026). With
[B10](#b10-in-what-order-are-prompt-parts-rendered): since a provider's cache holds a
prefix, a shaper keeps it if it changes only what comes after a point that moves forward in
steps. `trim_results`, which X16 found undoes the cache by sending one more result as a stub
at each request, would stub results a block at a time, moving its point only when a block
is full. Say whether that is a rule for every shaper or advice to shaper authors.

### G21. Who retries, and who falls back?

Retries are the provider's, made by one layer and each recorded with who made it
(`model/retry`, `by`): see
[What the record promises](design.md#what-the-record-promises). A model that still fails
ends the run as failed; there is no falling back to another model or provider.

Who falls back is decided
([What the record promises](design.md#what-the-record-promises)): a provider, never the
loop, and only where the agent file names the model to fall back to.

*Direction.* What is left: the key by which an agent file says so; the clause "a request
is made again by one layer" needs for a request the second model is asked; and whose
limits a session then runs under. The client beneath the provider is heard, not told: ask oi-kit for a way to switch its retries off, so that
hearing a log line is not what one layer of retries rests on.

One part is built: a reply may name the model that wrote it (`ModelReply::answered_by`),
and the `usage` event then names that model and not the one asked.

*Prototype.* [X18](prototypes.md#x18-a-second-model-when-the-first-cannot-answer): falling
back as a provider made of two, switched on with `fallback`. It found that it breaks "a
request is made again by one layer" unless that rule gains a clause, and that the
session's limits are still the first model's.

### G22. Is the event stream the only way to observe a run?

A front end, a metrics exporter and a tracer would all be listeners. Events carry a time
and no duration, and a listener runs on the thread that committed, which is decided to
stay so ([Events, gates and hooks](design.md#events-gates-and-hooks)).

*Direction.* Confirm it, and check that a trace exporter can be written as an extension
from what events hold today.

*Prototype.* [X10](prototypes.md#x10-an-agent-built-from-the-core-and-the-loop-alone)
builds one: spans for each model request, each tool call and the run, from a listener
alone. A span is from one commit to another, so what a tool took and what storing its
result took are one figure.

### G23. Can an extension be written in a language other than Rust?

An extension is Rust compiled into the command. Other languages reach the agent as add-ons
(JavaScript and Python, sandboxed) or as MCP servers (tools only), and neither is given what
an extension is: a kernel, a decision point, a step of the loop, the host's authority. A C
interface for extensions would open that tier to anything that can call or be called
through C. Nothing is built, and nothing has been tried; this is to be studied on its own
before any of it is decided.

Where the code stands. The core's types cannot be given a C layout as they are: `String`,
`Vec`, `Result`, `Arc<dyn Tool>` and a borrowed `Context` have none. So the interface would
be a mirror of its own (opaque handles, strings as a pointer and a length, tables of
function pointers) in a crate outside the core, an extension like any other, which
implements `Plugin` and hands the foreign code a handle to its `Context`, so that every
registration is still an effect and unloading reverts it. The core gains no dependency and
stays `no_std`. Most of what an extension contributes already crosses as text: `Tool::call`
takes JSON, `Service::call` a caller, a method and a payload, and gates, prompt parts,
secrets and listeners have the same shape. Three things do not: `Provider`, `Operation` and
`Loop` return futures, which over C become calls that block; `Kernel` and `Process` hold
pipes and state that lasts; and the traits are `Send + Sync`, which a C author can only
promise. The workspace forbids `unsafe`, so the crate would be its one documented
exception, as `corduroy-guest`'s bindings are among the add-ons.

What has to be decided:

1. *Whether it is wanted in the process at all.* A protocol to an extension in a process
   of its own, as MCP is for tools, needs no `unsafe` and outlives the extension's crash,
   and costs speed and a wire format to design and keep. In the process, a fault in foreign
   code takes the command down, where a trap in an add-on ends one instance, and a panic
   has to be caught at the boundary in both directions.
2. *Loaded when the command runs, or linked when it is built.* A library named in the
   agent file is the more extendable, and ends the rule that an extension needs the command
   rebuilt ([Three tiers](design.md#three-tiers-core-extensions-add-ons)): a path would
   carry the host's whole authority, so a workspace's agent file must never be able to name
   one, which waits on a guarantee that is decided and not built
   ([What is safe by default](design.md#what-is-safe-by-default), the fifth). A static
   library and a header keep the rule and need no loader, and each author builds a command
   of their own.
3. *Whether the interface freezes with 1.0.* It would be a fourth contract beside the
   world, the core's traits and the log ([What is stable](design.md#what-is-stable)), and
   one that cannot change by adding unless it was laid out for it from the start.
4. *How much of the tier it covers.* The contributions that cross as text only, or the
   async traits and kernels as well, and in which order.
5. *Whether the other direction is the same work.* A program in another language that
   embeds the harness and drives runs needs a C interface to `Harness`, which is a
   different surface from the one an extension is handed.

A prototype exists to study it with: `crates/corduroy-cabi`, a header, an extension in C
and tests that run it, covering tools, services, gates, prompt parts, secrets, listeners,
effects and a model provider that answers through a completion, linked in or loaded from
a shared library. It decides nothing, ships
in nothing, and [what it found](c-extensions.md) adds to the list:

6. *Who vouches for a loaded library.* The prototype does both: linked, the `unsafe`
   declaration of the entry function is written by whoever builds the command; loaded,
   it is found inside the one crate, but loading is still `unsafe` to call, since a wrong
   file corrupts the process. A command that forbids `unsafe` can load an extension only
   if the crate offers a safe function and so vouches for a file it has not seen. And a
   loaded library is never unloaded, so unplugging it reverts what it registered and
   leaves its code in the process.
7. *Whether a call that blocks is enough.* The aim is systems languages and the
   languages of a platform (C, C++, Zig, Swift, Go, C#), for code against a platform's
   own interfaces, and not scripting languages, which stay add-ons. For those a blocking
   call is enough. What is untried is a platform interface that must be called on one
   thread or answers through its own callback, which may want tools answered through a
   completion, as the prototype's provider is.
8. *Which misuse the host refuses.* A context kept after `apply`, a handle after `drop`, a
   completion completed twice: each is memory corruption today, and each can be made a
   refusal for the price of a check.
9. *Where the text forms live.* A model request and reply had to be given a JSON form for
   the prototype, and a tool's content blocks and a session have none it could use.
10. *How a provision crosses.* What an extension provides to others is an `Arc<T>`
    found by type, so only the registries the mirror has a function for can be reached.

One of these is answered (1 December 2026), the third: the interface does not freeze with
1.0 and is no condition of it. It is wanted as something good to have, for code against a
platform's own interfaces (Swift on macOS, say, where no Rust binding will do), and the
prototype stays a prototype, free to change.

*Direction.* Study it before deciding, with the questions above as the brief. The
recommendation to argue with: in the process, linked at build time, covering tools,
services, gates, prompt parts, secrets and listeners first; the header generated from the
crate and not written by hand; one small extension in C in the tests as the proof that the
mirror types hold; every table carrying a version and its own size, so that it grows by
adding; and the whole of it outside the 1.0 promise until it has been used. That commits
to nothing on loading or on freezing. Whichever way it goes, three things hold: the core
does not change for it, `unsafe` stays in the one crate, and foreign code reaches the
harness only through a `Context`.

### G24. What form does the queue take?

A message for a session that is working or waiting is refused today (`Outside::say`). That
it is to be recorded at once and start the next run when this one ends is decided
([What an extension can reach](design.md#what-an-extension-can-reach)), with steering,
slipping it in before the model's next request, named as something an extension can build
and the harness does not promise. A person who sees the agent going the wrong way can stop
it and cannot say "not that": of what a harness is expected to give, this is the one most
missed in use.

Three more things are decided (the same section). A stop is the panic button: what waits
is kept and begins nothing, and what would have woken the session is silent until the
person speaks to it. A stop goes downwards only, to the sessions a session started.
And steering stays an extension's to build, from two parts 1.0 gives: a step that can take
what waits, and an interrupt, which cuts short what is being done and lets the run go on.

*Direction.* Build the decided form: a topic for a message that waits, and the `message`
it becomes naming it. Then the two parts, tried as a prototype before they are the
loop's: what a step is handed to read the queue and take from it; and the interrupt. A
tool call is cut short at once and its result is an error, decided as well. For the
interrupt, say how it is recorded and what the model is told was cut short; what is done
where a tool does not heed it, since the harness can stop waiting and cannot stop a tool
([G15](#g15-how-does-the-harness-bound-a-tool-call)); and that a turn's counts do not begin
again with it. Say also whether `Harness::run_in` on a busy session queues in
place of failing, and how a stop keeps a timer or an event from starting work: the
session is marked stopped in the log, and whatever starts a run for it is refused until a
`message` of the person's.

*Prototype.* [X14](prototypes.md#x14-a-message-for-a-session-that-is-working): both ways,
switched on with `queue` (`after` or `steer`). The decided form needed one topic,
`message/waiting`, and nothing else. It found that steering cannot be built from what an
`Operation` is handed, that a steered message begins the turn's counts again, and that a
stop and a queue pull opposite ways.

*Found by use.* The command meets the same question: `corduroy run <prompt>` for a session
whose run still waits for an answer. It did not run the prompt and said nothing, so a
program that gave it took the wait for its own; it now says the prompt was not run and
exits 7 ([Driven by another agent](driven-by-another-agent.md)). With the decided queue it
could keep the prompt instead. Say which `run` does.

*Found by reading* a comparison of harnesses (4 December 2026). The harnesses compared
keep a message that comes mid-run until the run ends, by default, and steer by slipping one
in after a step's tool results and before the next request, without cutting a tool short.
Four things follow for the direction. `run` for a busy session keeps the prompt to follow
the run, rather than exiting 7. The steer most wanted needs no interrupt: the interrupt is
the rarer part, and can come after. The point a steered message is taken at is after the
results and before the request, beside where shapers run
([X2](prototypes.md#x2-shaping-a-request)), which is the place to try the step that takes
what waits, since X14 found an `Operation` cannot. And, against what X14 does, a steered
message is the same run going on, so the turn's counts carry on.

*Decided since (6 December 2026).* It is built in that form. `corduroy run` for a session
that is working or waiting keeps the prompt for when the run has ended, in place of
exiting 7. A message waits for the run to end by default. A step can take what waits at one
place of the loop, after a step's tool results and before the next request, beside the
shapers; a message said there is the same run going on, and the turn's counts carry on. The
interrupt comes after. Still open: who says whether a message is steered or waits (the
front end, with each message, is the design's word), and the interrupt's own questions
above.

*Built since (6 December 2026).* The queue is on in the command without a switch, `run`
keeps its prompt, a steered message carries the turn on, and taking a session on after a
stop begins nothing ([X14](prototypes.md#x14-a-message-for-a-session-that-is-working)).
Not built: the part by which an extension takes what waits (steering is still the loop's
own, behind `queue = "steer"`), and the interrupt.

### G25. May a loop run the calls of one step side by side?

[What an extension can reach](design.md#what-an-extension-can-reach) says there are no
parallel tool calls in the loop at 1.0, and that the record lets the trails of different
calls interleave so that a form in the loop can come later. A loop an extension wrote can
do it already. One that calls `Run::call_tools` once for each call and waits for them
together ran three calls of 300, 150 and 150 ms in 0.30 s on tokio, where `StandardLoop`
took 0.60 s, and the run ended as any other. It is the only way `Run` leaves, and it works
by accident:

- Each call's result is recorded as a `message` of its own, in the order the calls
  finished, and not as one message in the order the model asked. The model is still sent
  one, since `Session::for_model` joins them.
- The bound on a step's results together
  ([Keeping within what the model holds](design.md#keeping-within-what-the-model-holds))
  is held for each call alone.
- With no tokio runtime the calls run one after another, where the loop runs
  ([G26](#g26-where-does-the-loop-get-what-a-runtime-gives)).

`Run::call_tool` and `Run::record_results` now exist in X31. They split making one
call with its trail from recording the step's results in order.

Decided ([What an extension can reach](design.md#what-an-extension-can-reach)): whether
calls run in order or together is a loop's choice or a tool's; `StandardLoop` stays in
order, and of a loop that does otherwise nothing is promised beyond each call's trail.

*Try next.* Start child sessions with no provider installed. Each runs only the calls it
was handed. Check that the standard loop can use several such children to do work in
parallel, with each call gated and recorded. [H3](#h3-what-of-the-harness-can-the-agent-file-set)
gives a review task to try. Decide with it:

- whether each `tool/start` stays a commit of its own, or a step's may be one;
- what says that a tool may run beside another: nothing, `read_only`, or a word of its own
  in `ToolSpec`, which can be added later;
- that the gates are asked about every call of a message before any of them runs, as today;
- what two calls of one session do in one kernel, where a shell for each session takes
  them in turn, and in one add-on, which may be given a second instance for a session and
  has none at 1.0 ([What an extension can reach](design.md#what-an-extension-can-reach));
- what a stop or an interrupt does to the calls under way: each is told.

*Found by review* (1 December 2026). The figures are from a loop written for the review and
not kept. No test holds this down.

*Prototype.* [X31](prototypes.md#x31-read-only-calls-side-by-side), behind the switch
`calls`: `Run::call_tool` (one call, its whole trail, no message) and
`Run::record_results` (a step's results as one message in the model's order, held to the
step's bound), and a loop built from them that makes runs of read-only calls side by side.
It found that `read_only` serves as the word for a first form, and that calls to one
add-on still run one at a time, since an add-on has one instance.

### G26. Where does the loop get what a runtime gives?

The loop is plain `async` and chooses no executor. Three things an executor would give it
are each fixed inside the crate all the same:

- *Somewhere for work that blocks.* `tools::blocking` (`src/tools.rs:162`) uses tokio's
  blocking pool on a tokio runtime, and anywhere else runs the work where the loop runs.
  Only tool calls and the `compaction` service go through it: a gate (`src/gates.rs:79`)
  and a prompt part (`src/harness.rs:1503`), an add-on's included, are called on the loop's
  own thread.
- *A timer.* Each limit of time is a thread that sleeps (`src/stop.rs:184`), and without
  `std` a limit of time is not kept.
- *A task of its own.* A model a plugin asks starts a thread and a tokio runtime for each
  request (`src/provider.rs:541`), and is there only with the `tokio` feature
  ([What is missing](prototypes.md#what-is-missing), 10).

So a host on another runtime builds, and gets tools that hold its executor, no bound on a
call ([G15](#g15-how-does-the-harness-bound-a-tool-call)) and no model for a plugin to ask.

*Direction.* One trait in the loop, which the host hands the harness: run this work that
blocks somewhere else, wake me after this long, and perhaps run this future. Tokio is its
default implementation, and a device hands in its own timer and has its limits kept. Decide
what it holds (whether starting a task is in it), whether every call into a plugin goes
through it or only the long ones, and whether the `tokio` feature then changes any public
item ([G8](#g8-may-the-api-differ-by-feature)).

*Prototype.* [X40](prototypes.md#x40-the-harness-in-a-web-page) met it in a browser: the
clock handed in (`EventStream::with_clock`), no timer, so no limit of time is kept, and a
tool that answers later made to wait for a signal rather than block; a tool of the host's
that is slow and synchronous holds the web page's one thread. Since then the clock handed
in is the one a run's time limit is read from without `std` (`EventStream::now`), so the
limit is kept between steps; a timer is still what would cut a model's answer short.

*Prototype.* [X44](prototypes.md#x44-a-timer-the-host-hands-in): the timer half of the
trait, `Timer` ("wake this task after this long"), handed in with `Harness::with_timer`
and used where a model request races the run's time limit, in place of the thread the
harness starts with `std`. It found that a timer needs no clock of its own, since the
harness already has one handed in; that dropping a request at the limit does not stop the
work behind it on a web page, so a provider still has to be told its request was dropped;
and that a timer does not give a tool call its bound without `std`, which needs the other
half, somewhere to run work that blocks.

### G27. Who runs the children of a waiting run together?

That children are run together, and no longer one after another, is decided, with how many
at once a setting ([What an extension can reach](design.md#what-an-extension-can-reach)).
Today `Harness::drive` runs them in turn (`run_children`, `src/harness.rs:1515`), outside
any loop, so no extension can change it: three `delegate` calls in one message take three
times as long as one.

There are two places to do it. The run that waits can wait for its children together, in
its own task, which asks nothing of a runtime and is the same on a device. Or the host's
driver takes each child on as it takes on any session that is ready, which is the one place
that can say how many run at once, and needs the driver, and somewhere to run a task
([G26](#g26-where-does-the-loop-get-what-a-runtime-gives)).

*Direction.* The driver, since "how many at once" has to hold for the person's run, a
session started from outside and a child alike; and the waiting run's own task until the
driver is built. Say what a child's time is counted against while it waits its turn, and
that a stop of the starter still reaches every child.

### G28. Can a loop ask the model and look before the answer is recorded?

`Run::ask_model` records the model's answer as a `message` and says the step applied
(`src/harness.rs:1468`). A loop that checks an answer and asks again, asks two models and
keeps one, or asks a small model first, has no part for it. It can go around, through
`Run::harness` and the `Models` registry, and then nothing records the request, no limit
of time or output holds, a stop does not end it and whoever watches sees nothing written.
Two decided changes close the way round as well: a loop is not handed the whole harness,
and does not write on the journal
([What an extension can reach](design.md#what-an-extension-can-reach)).

That an answer not kept is in the record is decided
([Keeping within what the model holds](design.md#keeping-within-what-the-model-holds)):
it is recorded as not *applied*, outside the conversation, and the one kept is applied.

*Direction.* A part of `Run` that asks and returns the reply. The request and what it cost
are recorded as for any request, under the run's limits and its stop, and the answer joins
the conversation only when the loop says so. Decide the topic an answer that was not
applied is recorded under (`model/partial` holds a like case), how a loop records the one
it keeps without writing on the journal, and whether asking twice for one step is a retry,
to be told as one ([G21](#g21-who-retries-and-who-falls-back)). Add the part before the
write side is closed, not after.

*Prototype.* [X34](prototypes.md#x34-an-answer-looked-at-before-it-is-recorded):
`Run::ask_aside`, which asks under the run's limits and stop and returns the reply
unrecorded, `Run::keep`, and `Run::set_aside`, which records the answer as `model/aside`
with its cost; and a loop (`x-ask-again`, the switch `ask_again`) that sets aside an answer
calling a tool the model was not offered and asks again.

### G29. How does a tool do work that outlasts its call?

Call and wait leaves one way
([B29](#b29-is-call-and-wait-confirmed-with-what-it-costs)): the call says its result will
come with a signal, and returns. A connected harness does it over a connection
([X21](prototypes.md#x21-another-harness-connected-as-a-plugin)). A tool that starts work
on a task of its own in the same process, and raises the signal when the work is done, is
the same thing. It is also how several calls of one step are under way together while each
is made in its turn ([G25](#g25-may-a-loop-run-the-calls-of-one-step-side-by-side)). Three
things stand in its way, of which [What is missing](prototypes.md#what-is-missing) lists
two (a fourth, that a signal's result always said it succeeded, is mended: a signal says
what it brings, `ok`, `failed` or `lost`):

- A signal that comes before its wait is recorded is dropped (decided, not built; 16).
- When the process ends, the work ends and the wait does not. Nothing will bring the
  signal, and the run waits until the plugin says the wait was lost, if it does (17).
- `Harness::run_in` returns with the run waiting, so the host takes it on again when the
  signal comes (`Arrivals`, `take_on`). The command does (`terminal::settle`); a program
  that embeds the harness writes it.

*Direction.* Decide three things. Whether a signal brings what a tool returns: whether it
succeeded, and blocks of content. Whether a wait may say that it ends with the process that
recorded it, so that a run picked up by another process
([X23](prototypes.md#x23-the-process-that-holds-the-log-is-named) names each) treats the
call as one that was started and never finished: made again if its tool says that is safe,
and answered as interrupted otherwise. And whether the loop gives a host "stay with a run
that waits for a signal", or each host writes it. A tool made of an asynchronous function
is then a few lines of an extension, and need not be shipped.

*Prototype.* [X41](prototypes.md#x41-errands-a-tools-work-done-by-the-host): the loop
gives the host's side, for work the host does itself. A tool that only waits
(`errand::tool`), the calls that wait so read from the log with what the model asked
(`Harness::errands`), and `Harness::carry_out`, which does each with the host's function and
brings it as `ok` or `failed` until none is left. Two hosts had each written it. It found
that a signal's payload was shown to the model whole, past its call's budget (mended).
`corduroy-web` now drives its tools that answer with a promise through it, and after a
reload makes a call that still waits again only if its tool is `replay_safe`, as
`continue_run` does for a call that started.

*Decided since* (11 December 2026), the second of the three: a call that waits for work the
host does itself, found waiting by a process that did not record it, is a call that started
and never finished. It is made again if its tool is `replay_safe`, and answered as
interrupted otherwise, with a reason the model is told. `corduroy-web`'s `continueRun`
keeps it; the loop does not yet (`Harness::errands` hands a host every waiting call, and the
errand does not carry its tool's `replay_safe`). Whether a signal brings what a tool
returns, and whether the loop stays with a run that waits, are still open.

*Decided since* (12 December 2026), the other two, from X41 and X42 as two web pages have
used them. A signal brings what a tool returns: whether the work came (`ok`, `failed`, or
`lost` from the harness), its text, and what it came to (`returned`), each recorded on the
`signal` and the call's `tool/result`; and blocks of content as a tool's result has them.
And the loop stays with a run that
waits for the host's own work: errands (`errand::tool`, `Harness::errands`,
`Harness::carry_out`) are the loop's, and a host does not write that driver again
([What an extension can reach](design.md#what-an-extension-can-reach)). Made to match: an
errand carries its tool's `replay_safe` (`Errand::replay_safe`), so a host that finds one
without its work decides by it. Built since: a signal brings blocks (`Harness::signal_done`,
`errand::Done` from a `ToolOutput`), and a host answers an errand it no longer has as
interrupted (`errand::Undone::interrupted`), which the call's `tool/result` records as
`interrupted`. Still short of the decision: a signal that comes before its wait is still
dropped ([What is missing](prototypes.md#what-is-missing), 16), and only the host can bring
blocks or say `interrupted`: `Outside::signal` and the `sessions` service bring text and
`ok` or `failed`. What stays open here is the third kind of wait below, one rebuilt from
the log, and line 25 of that list.

*Prototype.* [X27](prototypes.md#x27-a-tool-call-that-waits-for-a-time): a wait that
outlasts its process because what it waits for can be rebuilt from the log (the time is in
the signal's name), armed again by the next process to drive runs. So a wait that ends
with its process is one of two kinds. It also found that a signal recorded from outside
while the host continues the run reaches the model as its placeholder: `continue_run` does
not wait for the recording, as `take_on` does.

*Found by reading* a comparison of harnesses (4 December 2026). An agent that stays up is
stopped and started again by whatever supervises it as a matter of course. For it, a wait
that ends with its process is the ordinary case and not a failure, and a process that went
away is to be told apart from a person's stop
([H17](#h17-what-reaches-a-run-that-another-process-drives)).

### G31. Can a plugin make a tool call that is gated and recorded?

A loop makes a call through `Run::call_tool`
([X31](prototypes.md#x31-read-only-calls-side-by-side)): the gates are asked at `tool/call`
and the call leaves its whole trail. Outside a loop there is no such call:

- An extension calls through the `Tools` registry, which is a function call. No gate is
  asked and nothing is recorded, so a tool a gate refuses to the model runs when another
  tool calls it.
- An add-on's `tools.call` asks the gates, with the session it serves, and records
  `tool/call` and `tool/result` from the add-on
  (`crates/corduroy-wasm/src/add_on/host.rs:603`), but no `tool/start`: the trail is not
  the one [each tool call has](design.md#what-an-extension-can-reach).

So a gate is the choke point for the model's calls and not for what tools are made of. The
rules that a gate does not make tool calls and that the trail is the harness's to write
both assume that calls are made in one place.

*Direction.* One way for a plugin to call a tool, which the harness provides: the call is
asked of the gates with the session and the caller, recorded with its trail and caused by
the outer call, and runs in a frame of its own
([B30](#b30-is-a-call-made-inside-a-call-a-call-of-its-own)). The add-on host's
`tools.call` goes through it, which changes no import. Decide whether `Tools::call` stays
public as the raw function, for the harness alone, and what an ask means for a call no
person is waiting on: today the add-on host refuses it, and a nested call that waits for a
person is the same question as B30's wait.

*Found by* `tests/composition.rs` (6 December 2026), which holds it down:
`as_it_stands_a_nested_call_is_asked_of_no_gate_and_leaves_no_trail`.

*Decided since* (7 December 2026): a plugin's tool call is gated and recorded, and an
extension makes one through `Reach` (`src/reach.rs`), which asks the gates with the caller
and records `tool/call`, `gate/decision` and `tool/result` as the add-on host does
(`a_call_through_reach_is_gated_and_leaves_a_trail`); an ask is a denial, for both.
`Tools::call` stays public as the raw function, unrecorded, for the host. Still open: that
neither path writes `tool/start`, that the call is not caused by the outer one, and the
frame of its own ([B30](#b30-is-a-call-made-inside-a-call-a-call-of-its-own)), so the add-on
host does not yet go through the same code.

A service hides the caller further. Authority does not travel with a service call, by design,
so an add-on with no `tools` grant can have one that holds it make a tool call; the gates are
told the provider called, and nothing in the request names who asked it
(`a_service_acts_with_its_providers_grants_and_the_gates_see_only_the_provider`,
`tests/plugin_depth.rs`). Whether the request carries the chain of callers, as `add-on/load`
now carries `loaders`, is to be decided with the trail.

### G32. Can a step make a run wait?

An operation answers `Next::Wait`, and a loop `Step::Wait`, but no `Effect` records a wait:
a run waits only where a call already waits for a person or a signal. A step that says it
waits with nothing to wait for is taken as a step that did something, and the run goes on
(`Harness::waited`, `src/harness.rs:1537`). So nothing between steps can hold a run:

- a person's look at a plan before the calls that carry it out;
- a pause until a time or a rate limit has passed
  ([X27](prototypes.md#x27-a-tool-call-that-waits-for-a-time) needs a tool call to hang its
  wait on);
- a person's yes before a model request (no decision point is declared before one).

`Next` is `#[non_exhaustive]` and `Effect` can gain a variant, so the shape can grow after
1.0. What cannot is the meaning of `Next::Wait` once it is frozen as "go on".

*Direction.* Decide whether a run can wait on something that is not a call. If it can, an
`Effect` that records a wait of the session for a signal, answered by `Harness::signal` as
a call's is, and listed in `Status::Waiting` beside the calls (a `Wait` with no call). If it
cannot, say so on `Next::Wait` and `Step::Wait`, and leave the pause to a tool call.

*Found by* `tests/composition.rs` (6 December 2026), which holds it down:
`as_it_stands_an_operation_cannot_make_a_run_wait`.

### G33. What bounds a run's steps?

`max_turns` counts the model's answers, and `max_output_tokens` what it wrote, so a step that
never asks the model is bounded by neither: an operation that does something on every step,
or a loop that never asks, keeps a run going for as long as it chooses. `max_seconds` is
looked at before every step, in the harness, so it ends such a run where it is set; it is
not set by default.

What must hold for every run is the harness's and not a loop's
([The loop](design.md#the-loop)), so a bound that holds whatever the loop is belongs
there.

*Direction.* A bound on steps taken without a model turn, kept by the harness outside any
loop, which ends the run as failed with a reason that names what stepped (the operation or
the loop), with a default large enough that no ordinary step meets it. Decide whether it is
an agent-file key or only the host's.

*Found by* `tests/composition.rs` (6 December 2026), which holds it down:
`as_it_stands_steps_that_never_ask_the_model_are_not_bounded_by_the_turn_limit`.
`the_time_limit_ends_a_run_whose_steps_never_ask_the_model` holds the part that is built.

*Prototype.* [X43](prototypes.md#x43-a-bound-on-steps-that-ask-the-model-nothing):
`Harness::with_step_limit` (the switch `step_limit`) counts consecutive applied steps
without a new model turn. The driver checks after each step, so the first step over the
limit has already taken effect when the run ends as `failed`. Only the reason tells a
reader which limit was reached. [X34](prototypes.md#x34-an-answer-looked-at-before-it-is-recorded)
retries within one step and needs its own retry limit.

*Try next.* Compare a session that formats, tests and finishes without another model
turn with one where formatting keeps triggering itself. How much room does a useful
sequence need, and should a limit stop the next action before it has effects?

### G35. Which of the loop's parts leave it for a plugin?

The core and the loop provide registries and a loop, never a behaviour of their own, and
what must hold for every run is the harness's ([The loop](design.md#the-loop)). The loop
(`corduroy-harness`, some eleven thousand lines) holds more than that. Beside the driver,
the journal, the projection of the log and the trail of each call, it carries parts that one
host wants and another does not:

- *compaction* (`CompactOperation`, `src/compact.rs`), which asks the `compaction` service
  and is the first of the standard operations, though an `Operation` registered by a
  plugin is the same thing;
- *the order prompt parts are sent in* (`PromptOrder`, `src/prompt_order.rs`,
  [X30](prototypes.md#x30-prompt-parts-that-vary-sent-last));
- *checkpoints* of what a model is writing and of what a running tool reports
  (`src/hearing.rs`, `src/tool_progress.rs`), which a host that keeps none does not want,
  while the live channel itself is what a front end watches;
- *asks put to a person outside a tool call* (`src/asks.rs`,
  [X9](prototypes.md#x9-an-ask-that-reaches-a-person-anywhere)), which only the gates at
  `add-on/load` and `session/start` use;
- *a model that replays a script* (`ScriptedProvider`), for tests and demos, in every
  build of the loop.

Moving one out is cheap before 1.0 and a change of the stable set after it
([G5](#g5-which-harness-types-are-in-the-stable-set)).

*Decided since.* The [core boundary](design.md#the-core-boundary) applies to the
standard distribution too. Ship replaceable defaults through the same interfaces
other plugins use. Which of the parts above still needs privileged access, and why?

*Found by reading.* Two proposed moves need more than registering a plugin.
`CompactOperation` uses the journal's private `compactable` and `transcript_before`
methods. The harness knows where a cut keeps a tool call with its result. Can it hand
the operation just those safe choices? X30 orders named parts before `SystemPrompt::compose`
joins them. By the time a shaper sees `request.system` the names are gone. Try ordering
the parts before joining them, preserving the order by name when no plugin intervenes.

*Direction.* Keep in the loop what every run must keep whichever loop takes it: the driver,
the journal and the projection, the trail of each call, waits, signals and errands, a stop,
the limits of a run and the record of how it ended, and the gates asked at `tool/call`.
Offer the rest as plugins of the standard set over the seams there are (`Operations`,
`Shapers`, the live channel), each in a crate of its own that `corduroy-std` bundles, as
the shell kernel and the file log already are. A part that would need a new kind of thing
plugins contribute stays. Decide part by part, and whether a host that wants none of them
gets none by default.

*Found by reading* the loop module by module (12 December 2026), when its prototypes were
taken out of the standard set into a crate of their own (`corduroy-experimental`).

## H. The standard set, the command and the agent file

### H3. What of the harness can the agent file set?

*Decided since.* [A model is optional](design.md#what-it-is-for). `Harness::open` can
already start with no provider. The CLI's `AgentFile` still requires both `provider`
and `model`, and selecting a loop is experimental. How should the file express no
default model? If the chosen loop needs one, can `check` tell the person up front,
or is the need only known when the loop asks?

*Try next.* Run a pull request review with a loop that collects and ranks changes
without a provider. Repeat with a decision model to flag risky changes, then with a
language model to summarize them. Check that the same tool calls pass through the
same gates and leave the same trail, with model usage only where a model was called.

The file is where the person says what a session they start is started with: its model,
loop, instructions and limits, holding everything the file allows
([What an extension can reach](design.md#what-an-extension-can-reach)). So the loop has to
become a key, and the turn limit one entry of a set. How many sessions the driver runs side
by side is a setting with nowhere to be written yet.

What the command line may say is decided
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)):
it tightens and never loosens, it sets no add-on's configuration by name, and that nobody
is there is a setting of the harness's own which a gate reads, under which an ask is a
refusal.

*Direction.* Add the loop and the number of sessions run at once. Decide which of the rest
become keys and which are a `Standard` part. Then the form of what is decided: the flags'
names, how a gate reads that a run is unattended (an add-on's gate through the request it
is handed, most likely), and the agent file's key for the same.

*Found by use.* An agent driving the command with no documentation
([Driven by another agent](driven-by-another-agent.md)) wanted to set, for one run, the
turn limit, the time limit and how much the approval gate asks, and had to write an agent
file for each. The first two are keys the command line could also take. The third is an
add-on's configuration, which the command cannot name without knowing the add-on: it is
either a general way to set an entry's key from the command line, or a setting of the
harness's own (an unattended run, say) that a gate reads.

*Prototype.* [X19](prototypes.md#x19-prototypes-switched-on-from-the-agent-file): an
`[experimental]` table in the agent file, a key to a prototype, with the loop (`loop`),
the bound on a tool call (`tool_seconds`) and the store (`store`) among its keys. It found
that there is no second loop to choose yet, and that the table mixes settings of the
harness, parts of the `Standard` and extensions, which is the sorting this question asks
for.

*Found by use.* [X20](prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol) met two of these again. The command that stays up takes on one
session at a time, for want of anywhere to say how many. And the protocol has modes a
client switches a session between, which here is how much the `approval` add-on asks: an
add-on's configuration, the same for every session.

*Prototype.* [X45](prototypes.md#x45-typed-settings-for-extension-kinds) lets
each extension kind bring its settings into the existing agent file, including
editor hints and a check before startup. The command can describe a new kind
without adding its fields to `AgentFile`. [X46](prototypes.md#x46-webassembly-add-on-settings)
extends this to `[[add-ons]].config` without rebuilding the command. A guest
can report which defaults it used. Which kinds deserve dedicated tables
like `[kernels]`, and which should use only `[extensions]`?

### H5. Can the `Standard`'s own types grow?

`Asked` and `Places` (`crates/corduroy-std/src/`), `Transport` (`corduroy-mcp`),
`ProviderSpec` and `Thinking` (`corduroy-providers`) are built by literal.

*Direction.* Growable, with constructors.

### H6. Where does an installed command find the shipped add-ons?

`Places::new` looks beside the program and then in the source tree the command was built
from (`crates/corduroy-std/src/places.rs:41`), and only then in the agent file's directory:
a shipped add-on's name resolves to the shipped one before anything a workspace holds
([What is safe by default](design.md#what-is-safe-by-default)). `CORDUROY_ADD_ON_PATH`,
which is the person's, still comes first.

The order gains a step ([How people meet it](design.md#how-people-meet-it)): packages the
person promoted are kept at account level and looked for after the shipped add-ons and
before the project's.

*Direction.* Decide the installed layout (beside the binary, a data directory, embedded),
and with it where the account-level place is on each platform and what the agent file's
strings call it, beside `{workspace}`, `{data}` and `{home}`. What a promoted package
is granted in a workspace it has not been used in is decided: nothing, until it is asked
for there, once
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)).

### H7. Which names are still to choose?

The names that said *plugin* and reached add-ons only are settled: they say *add-on* now,
the agent file's `[[add-ons]]` among them
([Three tiers](design.md#three-tiers-core-extensions-add-ons)). What is left is the names
that do not exist yet.

Chosen ([How people meet it](design.md#how-people-meet-it)): `corduroy secrets set`,
with `login` kept for what is signed in to; `corduroy doctor`; `corduroy answers` and
`answers forget`; `corduroy promote`; `corduroy unguard`; `corduroy call`; and
`[[packages]]` in an agent file; `gates` on an entry that guards; and *keyring* for the
operating system's store of secrets, in place of *keychain*, which is one vendor's word.

Not chosen: the manifest's file name and its keys. `add-on.toml` says what the folder is;
`corduroy-add-on.toml` also says whose, should something else come to have add-ons, and
is long. Try both in a folder before choosing.
[X26](prototypes.md#x26-packages-the-agent-writes) reads both, and refuses a folder that
holds both; its keys are `name`, `description`, `version`, `script` or `component`,
`config` and `wants`. In the project's place, `.corduroy/packages/`, the folder already
says whose it is, and `name` said the folder's name a second time. And two that are built under names not yet
confirmed: `secret` on an MCP entry, and `keep` on a `chatgpt` secret.

*Direction.* Choose them in one sitting, saying *add-on* where an add-on is meant and
*plugin* only where an extension is meant as well, and by the rule the two chosen ones
follow: a name is as far in meaning from every other command's as it can be, so that no two
are taken for each other.

### H8. How much of MCP is in 1.0?

Tools, listed once at start. No resources, prompts, sampling, list changes or reconnection.

*Direction.* Decide the scope; all of it is addable in the extension.

### H10. Which platforms does 1.0 promise?

CI runs the whole suite on Linux; on Windows and macOS it builds the command and tests the
core and the PowerShell kernel.

A confined shell is promised on Linux and macOS
([What is safe by default](design.md#what-is-safe-by-default)), and each guarantee has a
test, so those tests run on both. What confines a shell on Windows has not been looked
into; until one exists the shell there is opt-in, and the file tools work as everywhere.

The keyring is in the standard set on all three
([How people meet it](design.md#how-people-meet-it)): the macOS Keychain, the Windows
Credential Manager, and the Secret Service on Linux, which a machine with nobody logged in
does not run.

How the keyring kinds are tested is built one way: everything above the system's own store
runs against a keyring in memory, on every platform; one test keeps, reads and removes a
throwaway item in the real one, and runs only where it is asked for
(`CORDUROY_REQUIRE_KEYRING`): in CI on macOS, on Windows, and on Linux inside a D-Bus
session with a keyring made for it. The
Windows store's pieces (a value longer than one credential holds) are tested everywhere
against a small store, and against the real one only there.

The tiers are decided ([How people meet it](design.md#how-people-meet-it)): macOS and
Linux define 1.0 and run the whole suite; Windows does not hold 1.0 up, and 1.0 has to say
what a person gets there.

*Decided since (6 December 2026).* The first confined kernel is Landlock on Linux, with
Seatbelt (`sandbox-exec`) on macOS beside it where it can be tested, on the macOS runner of
CI. On Windows a narrowed session is refused a shell, as the design says. Linux 6.2 is the
least it starts on, and 6.7 where the network is held as well
([What is safe by default](design.md#what-is-safe-by-default)).

*Built since* ([X29](prototypes.md#x29-the-confined-shell)): the confined shell, `kind =
"confined"`, the default agent's shell on Linux and macOS; on Windows `init` writes the
plain PowerShell.

*Direction.* What is left is what is said of Windows. Find out what it offers for confining
a process, and then either promise a confined shell there or say that 1.0's shell on
Windows is the plain one, chosen by the person. Say how much of the suite runs there. And
whether that one test against the real keyring is enough for the keyring kinds.

*Prototype.* [X40](prototypes.md#x40-the-harness-in-a-web-page): the core and the loop
built for `wasm32-unknown-unknown`, run in Chromium and in Node by the `Web` workflow. A
browser is not a platform anything promises.

### H15. Which outside conventions does 1.0 commit to?

MCP, the hint files (`AGENTS.md`, `.goosehints`, `CLAUDE.md`), skills as folders, and APIs
in OpenAI's and Anthropic's shapes. Each moves on its own schedule.

The API shapes are in the promise ([How people meet it](design.md#how-people-meet-it)):
five provider kinds, two of them for whatever else speaks OpenAI's or Anthropic's shape.

*Direction.* Name the others that are part of the promise, and the version of each, the
two API shapes included: which of OpenAI's (chat completions, responses) a kind speaks.

### H16. What does a program that drives the command read until it speaks ACP?

Another agent drives the command today as it would any: its standard output, its exit code
and the files it writes. The answer alone is on standard output when that is not a
terminal, the exit codes are a contract (`corduroy codes`), and the rest (the tools called,
what a gate asked, the tokens used, why a run failed) is in the log. A program that wants
the rest parses `.corduroy/log.jsonl`, whose shape it has to work out ([Driven by another
agent](driven-by-another-agent.md): it was, from the file alone, and that was the main cost
of driving it). A `--json` of the command's own would be a format of our own, which the
design rules out for connected harnesses: they speak the Agent Client Protocol
([What the freeze waits on](design.md#what-the-freeze-waits-on)), and corduroy speaking it
as the agent is a front end not yet built (P14).

Decided ([What the record promises](design.md#what-the-record-promises)): the command
gains no output format of its own. A program reads the log, whose contract is the event
and the topics marked for it, or it speaks the protocol and is told as things happen.

*Direction.* Name in the events reference the topics a caller may rely on
([C11](#c11-which-topics-and-payload-fields-are-frozen-and-where-is-the-one-list)). Corduroy as an ACP agent may be
built before 1.0 and is not promised by it
([How people meet it](design.md#how-people-meet-it)), so the log is what a program can
count on. `help log` names an event's fields and those topics meanwhile, which a second
driver found enough to read a run's answer, end and tool calls from.

*Prototype.* [X20](prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol): `corduroy acp`, the command driven over the protocol on standard input
and output, by a front end that is an extension. A client is told the tool calls, a gate's
question and how a run ended as messages, and reads neither the output's conventions nor
the log. It found fourteen places where corduroy's shape and the protocol's differ, a
session's directory and an answer that lasts among them, and a fault in the loop that only
a client quicker than a person meets.

*Another direction, not built.* The protocol's own messages, one way: `run` writing the
`session/update`s a client would have been sent, a line each, and the answer to
`session/prompt` last, with nothing read back. It is no format of our own, and a model
that drives the command knows the protocol's shapes already, where it has to learn the
log's. Against it: a gate's question cannot be answered on a stream that goes one way, so
a run that asks ends waiting, as it does now; and what a model reads, it pays for. One run
was measured both ways (a task handed to a connected harness, and its answer): 117 bytes
of answer and some 250 of progress as the command writes them now, 1,225 bytes as the
protocol's messages, with the model's reply in one piece. Told as it is written, every
few words of a reply are a message of their own. The stream can be had today from
`corduroy acp` and a client of some forty lines that sends one prompt and prints what
comes back, which is how it was measured.

### H17. What reaches a run that another process drives?

One process writes a workspace's log (decided), and `log`, `sessions` and `report` read it
alongside. A run that waits can be stopped from another process (`corduroy stop`), because
nothing holds the log meanwhile. A run that is working cannot: the second process may not
write the log, so the stop is a signal to the first (Ctrl-C, SIGINT), which records it and
exits 130. A program that started the run can send that; one that only knows the workspace
cannot, since the log does not say which process holds it. SIGTERM, which most supervisors
send, ends the process without a recorded stop, and the run is unfinished.

*Direction.* Keep the signal as the way for 1.0, and treat SIGTERM as SIGINT. Record which
process holds the log (its id, in `process/start`, a field added) so that the refusal can
name it, as the decision on one writer says it should. A stop from a connected harness is
the protocol's (`session/cancel`); something to stop runs from outside the process,
without one, is a front end.

*Prototype.* [X23](prototypes.md#x23-the-process-that-holds-the-log-is-named): a
`process/start` holds the process's id, and a process refused the log is told which
process last opened it. SIGTERM was not tried.

*Found by reading* a comparison of harnesses (4 December 2026). The direction treats
SIGTERM as SIGINT, which records a stop, and a stop is the panic button
([G24](#g24-what-form-does-the-queue-take), decided): what would have woken the session is
silent until the person speaks. A supervisor sends SIGTERM to start a process again, not to
stop the agent, so for an agent that stays up a stop recorded then silences, at its first
restart, every wake it had set ([X27](prototypes.md#x27-a-tool-call-that-waits-for-a-time)).
Another direction: record that the process went away and leave the run unfinished, so that
the next process continues it (`continue_run`) as after a crash, the call that was running
made again only if its tool says that is safe. One writer for a workspace (decided) also
means that an agent that stays up and the person's own terminal cannot share a workspace:
a cost of the decision to meet then, and no reason to reopen it.

### H18. How does another agent set corduroy up for a person?

A person with agents of their own set up wants one of them to install and configure
corduroy, not to learn its file. From the command alone that works today
([Driven by another agent](driven-by-another-agent.md)): `init` writes a file to edit, and
the errors name the keys. But `init` knows four vendors, a model served behind an
OpenAI-compatible endpoint (llama.cpp, vLLM, LM Studio, the person's own gateway) is
reached only by editing the provider entry by hand, and every agent written has every
add-on, with secrets for vendors that are not used. The model is named in seven places
(`model`, and each add-on that asks a model, in its config and its `llm` grant), so changing
it is seven edits, and `doctor` cannot catch one missed where the server answers to any
name.

*Direction.* Let `init` take what an agent already knows: the provider kind, its address,
the model and where its key comes from, so that one command writes a working agent and
`doctor` proves it. The help is written for an agent that has nothing else to read; keep
it so as commands are added.

Reading what another harness has set up is decided
([How people meet it](design.md#how-people-meet-it)): only when the person says so and
names what to take, with a line from `init` saying that it can be asked for. What is left
is its form: the flag's name, which harnesses' setups can be read, and whether each is a
kind of the `Standard`, so that a command of one's own adds another.

*Prototype.* [X22](prototypes.md#x22-an-agent-written-for-a-model-init-is-told-of):
`corduroy init --url URL --model NAME`, with `--kind` and where a key comes from, writes
an agent that asks that model for everything. It found that the file still names its model
seven times, so the next change is seven edits again, and that reading what another
harness has set up is untouched.

### H19. May a run go on without a part that did not start?

A part of the agent that does not start (an add-on, an extension, a kernel, a secret, an
MCP server) keeps every run from starting: it may have been a gate, and an approval gate
given a mode it does not know otherwise left an agent that wrote files without asking.
A provider the loop does not ask is the one exception. That is safe and strict: an MCP
server that is down, or an add-on that only adds a tool, stops the agent as a missing gate
does.

Part is decided ([Who asks, who answers and who
speaks](design.md#who-asks-who-answers-and-who-speaks)): a guard is known to be one before
it starts; one that does not start keeps every run from starting; any other part is asked
about, and an ask nobody answers is a refusal.

How it is said is decided too: a `gates` key on the entry in the agent file, which the
add-on host holds an add-on to.

*Direction.* What is left is small: how the question is put at start, at the terminal and
at a front end, and whether a yes may last ("go on without it from now on").

*Prototype.* [X39](prototypes.md#x39-a-guard-declared-before-it-starts) reads the `gates` key
and holds an add-on to it, behind `guards = "declared"`; a guard that does not start keeps
every run from starting, as any part does today.

## I. Add-ons and the guest SDKs

Add-ons may keep changing after 1.0. These are the few things about them that others will
depend on.

### I1. Is `corduroy-guest`'s API stable?

Every Rust add-on builds on it. It is neither in the stable list nor declared free to move.
What is promised is the built add-on, not its source
([How the add-on world grows](design.md#how-the-add-on-world-grows)): whether source
written against one release of the crate builds against the next is this question.

*Direction.* Decide which, and version it against the WIT package.

### I2. How do the SDKs find the world, and how are they versioned?

Both read `wit/corduroy.wit` from a path relative to this repository, which a published
package would not have, and their versions are independent of the WIT package's.

*Direction.* Embed the world in each SDK and tie the versions.

### I5. Which guest languages are promised?

Rust is the reference; JavaScript, TypeScript and Python have SDKs; the script host runs
scripts with nothing compiled. A JavaScript or Python add-on is 12 to 19 MB built and
holds 9 to 13 MB for each instance.

The script host is promised already: what a script is handed (the `host` object) and the
add-on object it returns hold for all of 1.x
([How the add-on world grows](design.md#how-the-add-on-world-grows)).

Which are promised is decided (1 December 2026): Rust, JavaScript or TypeScript, and
Python, the three there are SDKs for. No other compiled language is first-class at 1.0,
and one is added when something needs it.

*Direction.* Write the script
host's `host` object down as a reference page before 1.0, since it is now a contract and
is described only in `sdk/js/script-host/host.js`.

### I6. What does "the agent extends itself" need at 1.0?

1.0 claims it, and it is the first thing to be shown
([What it is for](design.md#what-it-is-for)). The pieces exist (`add-on-manager`, off by
default; the script host; the `tools` capability). Three things it leans on do not: loads
that survive a restart ([E16](#e16-are-loads-by-an-add-on-durable)), a person approving a
load ([C15](#c15-can-a-person-answer-an-ask-at-add-onload)), and a scheduler.

The first is decided ([How people meet it](design.md#how-people-meet-it)): what the agent
builds is a package, the person's yes is kept for what it may do and not for its code, and
the host loads an approved package again at start.

The scheduler waits: it is an extension that raises signals and starts sessions, the way
for it to do so is decided, and it is not in 1.0
([What an extension can reach](design.md#what-an-extension-can-reach)). An automation the
agent wrote can start a run when an event fires, holding at most its own grants; what it
cannot do until there is a scheduler is wake at a time. What starts built work without a
model is decided ([What it is for](design.md#what-it-is-for)): a command that calls a
loaded tool directly, gated and with its trail.

*Direction.* The first two are conditions of the freeze: something the agent built must
still be there tomorrow, and the person must be the one who allowed it. Both are decided
and neither is built; the second waits on the form of the answer (C15).

*Prototype.* [X26](prototypes.md#x26-packages-the-agent-writes) is both, in one form, with
nothing changed in the core, the loop or the world: the agent writes a package, the person
is asked about what it wants through a gate, and an allowed package is there at every
start. [X27](prototypes.md#x27-a-tool-call-that-waits-for-a-time) is the scheduler's first
half, a call that waits for a time; starting work at a time with no run waiting needs a
host that stays up, and is not tried.
