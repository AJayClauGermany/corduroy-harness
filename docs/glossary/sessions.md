# Glossary: sessions and the conversation

Part of the [glossary](../../GLOSSARY.md). The words for one conversation in the log, for
the sessions it starts, and for what it is made of. *Session* is in the [top-level
file](../../GLOSSARY.md#sessions-and-runs).

## A session

### session id

A session's name in the log (`SessionId`). The session a harness starts with is `main`. The
command names each session it starts for when it was made, with a random end
(`20261227-035512-7f3a9c`), unless the person names it. A child is named under its starter: `main/2`. A session is started only under an id of
lowercase letters, digits and `-`, in segments joined by `/`; one from a log written before
that rule keeps the id it has.

### parent

The session that started this one, recorded in its `session/start`. For a
[branched](#branch) session (a prototype) it is the session it branched from, so the
word means two things there.

### unit of concurrency

The session. Inside one there is one run and one step at a time. The tool calls of one step
may overlap where a loop makes them so, but what is recorded is always in order. Sessions may run side by side, so nothing may depend on two of them overlapping, or on
their not doing so.

## Child sessions

### child session

A session started from another for a task, through the `sessions` service while a tool call
is being served. The starting call waits, in the log, for the signal of the child's end
(`session/<id>/end`), and the child's answer becomes that call's result. The child is a run
of its own, with an empty conversation but for the task, the same model and gates, and
whatever else its [setup](#setup) does not say otherwise.
The harness runs the child while its starter waits for it, so whoever drives the starter's
run drives the child's. It is named under its starter (`main/2`), and sessions nest at most
`MAX_DEPTH` (3) deep.

- **Not** a [child plugin](plugins.md#child-plugin).

### setup

What a session is started with beside its name and its task (`Setup`): the
[loop](loop.md#loop) that takes its steps, its instructions (the text its system prompt
starts with, in place of the agent's), what it is held to (its
[session grants](capabilities.md#session-grants)) and its limits, of which there is one,
turns. It is written into its `session/start` as `with`, holds for the session's life, and
what it leaves out is as the agent is configured. The host gives one with
`Harness::start_session_with`, a plugin with `with` in the `sessions` service's `start`.

- **Not** `instructions` beside `with` in that call, which is text put before the task in
  the child's first message.
- **Planned:** a model, and limits of time, of what the model writes and of cost.

### sub-agent

A child session, as the model and the person meet it: the `subagents` add-on offers it as
the tool `delegate`. It is the same agent in another session, not a second harness and not
a kernel.

### starter

Whoever starts a session. In prose it is usually the session that started a child. In the
request the gates are asked at `session/start` (a prototype, X5, whose fields may change),
`parent` is that session and `starter` is who asked, written as a source is
(`plugin:subagents`).

### sessions service

The service named `sessions`, which the harness provides: the add-on binding of the one
interface to sessions, of which `Outside` is the extension binding, the two done by the
same code. `start` starts a child session for a task and makes the calling tool call wait
for its end; `wait` makes the calling tool call wait for a signal under the caller's name;
`signal` raises one, saying what it [brought](runs.md#brought-by-a-signal); `waits` lists
the waits under the caller's name; `say` says a message to a session, recorded as given
through the caller. An add-on reaches it through the `service` capability, a method at a
time (`sessions:start`) or all of them (`sessions`).

- **Not** the `session` capability, which only answers questions about the call being
  served (which session, which tool call, whether the run is stopping).
- **Not** what only a person does at a front end, answering a gate and stopping a run,
  which stay `Outside`'s.
- **Planned:** starting a session with no parent, which is to hold at most the add-on's
  own grants.

### branch

**Prototype (X8).** A session that begins with the conversation another held at one of its
events, and goes its own way from there. Its `session/start` names that event as `from`.

## The conversation

### conversation

The messages of one session, in order, rebuilt from its `message` events. It is a
[projection](#projection) of the log and is kept nowhere else. What
the *model is sent* is the conversation with a summary in place of whatever a
[compaction](loop.md#compaction) hid, and with a line of the harness's before two kinds of
message: one [steered](runs.md#queue) into a run, and the first one said after a run was
stopped. The conversation itself does not hold those lines, since nobody said them.

### message

One thing said in a conversation (the core's `Message`): said by one of two
[roles](#role) and made of
[parts](#part-of-a-message). It is recorded as a `message` event.

### message id

**Decided and built.** An id a front end may give a message it records, so that one
delivered again is recorded once: the call succeeds and names the message recorded before,
and the repeat is recorded as an event of its own. The front end's, never the harness's,
which names a recorded message by its place in the log. It is held within the front end
that gave it (`via`), and a repeat is recorded as `message/repeated`. `corduroy run --id`
gives one.

- **Not** a [session id](#session-id), nor the id of an ask.

### projection

Something computed from the events and kept nowhere else. A session's conversation is a
projection of its `message` and `compaction` events. Which sessions exist, and whether a
run is unfinished, are projections too.

### role

Who said a message: `user` or `assistant` (`Role`). There are two and the set is closed.
The system prompt is not a role: it is a field of the request. Who really spoke is the
event's [source](log.md#source).

### part (of a message)

One piece of a message (`Part`): text, an image, the model's thinking, a tool call the
model asks for, or a tool's result. The set of kinds can grow.

- **Not** a [prompt part](plugins.md#prompt-part), a part of the
  [standard](plugins.md#standard), or a part of [`Run`](loop.md#parts-of-a-run).

### thinking

A model's reasoning before it answers, kept as a part of its message. Some providers sign
it and need it back unchanged. The agent file's `thinking` key says how hard a model
thinks.
