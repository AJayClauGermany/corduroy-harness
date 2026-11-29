# Glossary: events, the log and the conversation

Part of the [glossary](../../GLOSSARY.md). The words for what is written down, and for how
it is read back. [Event](../../GLOSSARY.md#event), [commit](../../GLOSSARY.md#commit),
[log](../../GLOSSARY.md#log), [session](../../GLOSSARY.md#session),
[conversation](../../GLOSSARY.md#conversation) and [message](../../GLOSSARY.md#message) are
in the top-level file. Every topic and its payload is in the
[events reference](../reference/events.md).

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

The number in the header line of a JSON Lines log (`{"corduroy-log":3}`). It changes when a
line's shape does, and older versions stay readable.

### from memory

A read answered from what the stream holds in the process, without asking the store. The
reads that cannot fail (`events()`, `session()`, `matching()`, `after()`, `get()`) are of
this kind. `EventStream::read` asks the store for whatever the stream does not hold, so it
is complete and can fail.

- **Not** an add-on instance's [memory](add-ons.md#memory-of-an-instance) or the `memory`
  add-on.

## An event's fields

### topic

What kind of event it is, as a `/`-separated path: `tool/result`, `gate/decision`,
`message`. A listener subscribes by a [pattern](add-ons.md#pattern) over topics. A topic
the code raises is named in the events reference, and a test holds the two together.

- `tool/call`, `plugin/load` and `session/start` are also the names of
  [decision points](../../GLOSSARY.md#decision-point). The topic is the record; the point
  is the question asked before.

### payload

An event's body: text, and JSON by contract for every topic the core and the loop define
(an object that gains fields and loses none). An add-on's own topics may hold any text.

### source

Who produced an event. The set is closed.

| Source | Is |
| --- | --- |
| `user` | the person |
| `agent` | the model |
| `environment` | a tool or a kernel reporting what happened: a `tool/result`, a `signal` |
| `host` | the harness itself |
| `plugin:<name>` | the plugin of that name |

- **Not** "source of truth", a secret's source (where its value comes from), or the
  `random` capability's `secure` source.
- `environment` here is not the process environment (environment variables).

### user

Two things, which do not line up.

1. The [source](#source) `user`: the person. A `message`, a `gate/answer` or a `run/stop`
   from `user` is the person's own act.
2. The [role](#role) `user`: one of the two sides of a conversation. It is the person, or
   whatever speaks for that side: a message that carries tool results has the role `user`
   and the source `environment`.

The docs say [the person](../../GLOSSARY.md#person) for the human.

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
batch is a [commit](../../GLOSSARY.md#commit).

### commit, then deliver

The order every event goes through: the batch is written to the store, only then added to
the stream, and only then are listeners called and the next step allowed to start. So
nothing is observed that a restart would not find again. A commit the store refuses closes
the stream.

### listener

Code subscribed to the stream by topic (`ctx.on`, an add-on's `subscriptions`). It is
called on the thread that committed, before the commit returns to its caller, so a listener
does little and hands on what takes long. The docs say a listener *hears* an event.

- One session's commits are heard in order. Between two sessions nothing is promised.
- A listener hears from when it subscribes. What was committed before is in the log.

## Sessions in the log

### session id

A session's name in the log (`SessionId`). The session a harness starts with is `main`. A
child is named under its starter: `main/2`.

- **Decided, not built:** a grammar of lowercase letters, digits and `-`, in segments
  joined by `/`.

### parent

The session that started this one, recorded in its `session/start`. For a
[branched](runs.md#branch) session (a prototype) it is the session it branched from, so the
word means two things there.

### removal

Taking a whole session out of the log, with the sessions it started, as maintenance a
person asks for between runs (`corduroy sessions remove`). Nothing smaller ever leaves the
log, and while a program runs the log only grows. Each removed session leaves a *marker*, a
`session/removed` event, and ids are never used again.

## The conversation

### projection

Something computed from the events and kept nowhere else. A session's conversation is a
projection of its `message` and `compaction` events. Which sessions exist, and whether a
run is unfinished, are projections too.

### role

Who said a message: `user` or `assistant` (`Role`). There are two and the set is closed.
The system prompt is not a role: it is a field of the request. Who really spoke is the
event's [source](#source).

### part (of a message)

One piece of a message (`Part`): text, an image, the model's thinking, a tool call the
model asks for, or a tool's result. The set of kinds can grow.

- **Not** a [prompt part](plugins.md#prompt-part), a part of the
  [standard](plugins.md#standard), or a part of [`Run`](runs.md#parts-of-a-run).

### content block

One block of a tool's result (`Content`): text or an image. A tool returns a list of them
(`ToolOutput`), and a string is one text block.

### thinking

A model's reasoning before it answers, kept as a part of its message. Some providers sign
it and need it back unchanged. The agent file's `thinking` key says how hard a model
thinks.

### shown

What a model was shown besides the messages: a system prompt, or a set of tool
declarations. Each distinct one is recorded once for a log as `model/shown`, under a hash
that the `model/request` events that carried it name.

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
[replay-safe](runs.md#replay-safe).

### process start

`process/start`: what each process that opens a log records first: the program, its
version, the plugin world's version and the platform. It lets a reader tell a resume on the
same build from one on another.
