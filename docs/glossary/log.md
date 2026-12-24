# Glossary: events and the log

Part of the [glossary](../../GLOSSARY.md). The words for what is written down, and for how
it is read back. *Event*, *commit* and *log* are in the [top-level
file](../../GLOSSARY.md#the-log). Every topic and its payload is in the [events
reference](../reference/events.md).

## The stream and what is behind it

### event stream

The append-only list of events an agent has, which is also what listeners subscribe to
(`EventStream`). One stream holds every session's events and those of no session. It hands
each commit to its store before anyone sees it. *The stream* for short.

### store

Something that keeps the stream's commits durably: an implementation of the core's `Log`
trait. It lives outside the core. `corduroy-jsonl`'s `JsonlLog` is the one that ships, one
file with one line for each commit. The *folder store* (`corduroy-folder`, a prototype) is
a file for each session.

- **Not** the `state` [store](add-ons.md#state) of an add-on, nor the `Store` that keeps a
  ChatGPT sign-in.

### record

The log taken as an account of what happened: what a person reviews, what a run is
recovered from, and what the agent reads of its own history. "In the record" means
committed as an event. The record is among the things an agent's tools can read
(`log-read`), which is why what admits a person is never recorded.

### schema version

The number in the header line of a JSON Lines log (`{"corduroy-log":5}`). It changes when a
line's shape does, or a name every reader depends on, or when passing over a new field
would do harm, and older versions stay readable. Version 4 writes the source `harness` and
the topic `run/end` where older logs have `host` and `turn/end`, and both spellings are
read. Version 5 is the first in which a session may be held to less than the agent has (its
[setup](sessions.md#setup)): an older program refuses the log, where it would have gone on
with that session unheld.

### from memory

A read answered from what the stream holds in the process, without asking the store. One
read is of this kind, `depth()`, which follows a chain of causes and cannot fail; the others
that were (`events()`, `get()`, `matching()`, `after()`, `session()`) are gone.
`EventStream::read` asks the store for whatever the stream does not hold, so it is complete
and can fail: it is how events are looked for.

- **Not** an add-on instance's [memory](add-ons.md#memory-of-an-instance) or the `memory`
  add-on.

## An event's fields

### topic

What kind of event it is, as a `/`-separated path: `tool/result`, `gate/decision`,
`message`. A listener subscribes by a [pattern](capabilities.md#pattern) over topics. A topic
the code raises is named in the events reference, and a test holds the two together.

- `tool/call`, `add-on/load` and `session/start` are also the names of
  [decision points](gates.md#decision-point). The topic is the record; the point
  is the question asked before.

### payload

An event's body: text, and JSON by contract for every topic the core and the loop define
(an object that gains fields and loses none). An add-on's own topics may hold any text.

### source

Who produced an event. The set is closed.

| Source | Is |
| --- | --- |
| `user` | the person, or a program driving the agent in their place |
| `agent` | the model |
| `environment` | a tool or a kernel reporting what happened: a `tool/result`, a `signal` |
| `harness` | the [harness](../../GLOSSARY.md#the-whole): what the core, the loop and the add-on host record, as against what a plugin raises |
| `plugin:<name>` | the plugin of that name |

- **Not** "source of truth", a secret's source (where its value comes from), or the
  `random` capability's `secure` source.
- `environment` here is not the process environment (environment variables).
- **Not** [the host](../../GLOSSARY.md#the-whole), which is a program and records nothing
  under a name of its own. A log written before schema version 4 says `host` where a newer
  one says `harness`, and is read as saying `harness`.

### user

Two things, which do not line up.

1. The [source](#source) `user`: the person. A `message`, a `gate/answer` or a `run/stop`
   from `user` is the person's own act.
2. The [role](sessions.md#role) `user`: one of the two sides of a conversation. It is the person, or
   whatever speaks for that side: a message that carries tool results has the role `user`
   and the source `environment`.

The docs say [the person](../../GLOSSARY.md#the-whole) for the human.

### cause

The id of the earlier event an event answers, if any: a `tool/call` is caused by its
`message`, a `tool/result` by its `tool/call`. A chain of causes is what a
[cascade](add-ons.md#cascade) measures.

### via

A field of a person's `message`, `gate/answer` or `run/stop` naming the plugin it was given
through (the page), where it was not typed at the terminal. The source is still `user`.

### event of no session

An event about the agent as a whole, which names no session: a plugin loaded or unloaded,
`process/start`, `model/shown`, the marker of a removed session. The docs also say *harness
events*.

## Committing and hearing

### batch

The events handed to one `EventStream::commit`, before they have ids (`Draft`s). Stored, a
batch is a [commit](../../GLOSSARY.md#the-log).

### commit, then deliver

The order every event goes through: the batch is written to the store, only then added to
the stream, and only then are listeners called and the next step allowed to start. So
nothing is observed that a restart would not find again. A commit the store refuses closes
the stream.

### listener

Code subscribed to the stream by topic (`ctx.on`, an add-on's `subscriptions`). It is called
on the thread that committed, before the commit returns to its caller, so a listener does
little and hands on what takes long. The docs say a listener *hears* an event. A thread
can ask whether it is in one (`corduroy_core::listening`): raising a signal or saying a
message there is refused, as it would wait for the commit being heard.

- One session's commits are heard in the order they were stored, and between two sessions
  nothing is promised. That holds today for a run's own commits, and not yet for one
  recorded from outside the run (an answer, a message or a stop at a front end).
- A listener hears from when it subscribes. What was committed before is in the log.
- An add-on hears whatever its subscriptions name, in every session, with no grant asked.
  A **prototype** holds it to its `log-read` grant (`hearing = "granted"`; D13 in
  [Open questions](../open-questions.md), X37 in [Prototypes](../prototypes.md)).

## Reading it back

### replay

A word the project avoids, because it has meant three things. They are kept apart.

| | What it is | At 1.0 |
| --- | --- | --- |
| reading back | walking a session's events in order to see what happened | promised |
| resuming | continuing an unfinished run from the log | promised |
| re-executing | feeding the log back through code to rebuild state or reproduce a run | not promised |

Loading a log (`EventStream::load`) re-executes nothing, and events read from a log are not
delivered to listeners again. The word survives in
[replay-safe](tools.md#replay-safe).

### removal

Taking a whole session out of the log, with the sessions it started, as maintenance a
person asks for between runs (`corduroy sessions remove`). Nothing smaller ever leaves the
log, and while a program runs the log only grows. Each removed session leaves a *marker*, a
`session/removed` event, and ids are never used again.

### process start

`process/start`: what each process that opens a log records first: the program, its
version, the add-on world's version and the platform. It lets a reader tell a resume on the
same build from one on another.

### read alongside

Reading the log while another process writes it, without the lock and without writing
anything: every commit stored whole, a half-written last one left out. One process writes a
workspace's log; `corduroy log`, `sessions` and `report` read alongside it, where the system
allows (not on Windows, where the writer's lock keeps readers out). Built for the JSON Lines
store (`corduroy_jsonl::read`, `Standard::read_log`).
