# Glossary: sessions, runs and the loop

Part of the [glossary](../../GLOSSARY.md). The words for what happens between a person's
message and the end of the work it started. [Run](../../GLOSSARY.md#run),
[turn](../../GLOSSARY.md#turn), [step](../../GLOSSARY.md#step),
[loop](../../GLOSSARY.md#loop), [operation](../../GLOSSARY.md#operation),
[wait](../../GLOSSARY.md#wait), [signal](../../GLOSSARY.md#signal),
[stop](../../GLOSSARY.md#stop) and [resume](../../GLOSSARY.md#resume) are in the top-level
file.

## Sessions

### child session

A session started from another for a task, through the `sessions` service while a tool
call is being served. The starting call waits, in the log, for the signal of the child's
end (`session/<id>/end`), and the child's answer becomes that call's result. The child is a
run of its own, with the same model, tools and gates and an empty conversation but for the
task. It is named under its starter (`main/2`), and sessions nest at most `MAX_DEPTH`
(3) deep.

- **Not** a [child plugin](plugins.md#child-plugin).
- **Planned:** a child started with a model, a loop, instructions, grants and limits of its
  own, none wider than its starter's.

### sub-agent

A child session, as the model and the person meet it: the `subagents` add-on offers it as
the tool `delegate`. It is the same agent in another session, not a second harness and not
a kernel.

### starter

Whoever starts a session. In prose it is usually the session that started a child. In the
request the gates are asked at `session/start`, `parent` is that session and `starter` is
who asked, written as a source is (`plugin:subagents`).

### sessions service

The service named `sessions`, which the harness provides: `start` starts a child session
for a task and makes the calling tool call wait for its end. An add-on reaches it through
the `service` capability.

- **Not** the `session` capability, which only answers questions about the call being
  served (which session, which tool call, whether the run is stopping).
- **Planned:** raising a signal, starting a session and sending a session a message, from
  outside any tool call.

### branch

**Prototype (X8).** A session that begins with the conversation another held at one of its
events, and goes its own way from there. Its `session/start` names that event as `from`.

### unit of concurrency

The session. Inside one, one thing happens at a time: one run, one step, one tool call.
Sessions may run side by side, so nothing may depend on two of them overlapping, or on
their not doing so.

## A run's life

### unfinished

A run is unfinished from its first `message` until its `turn/end`. A session with an
unfinished run refuses a new prompt.

### interrupted

Two things.

1. An unfinished run that is not [waiting](#waiting): its events stop short of a
   `turn/end` because the process died. `continue_run` picks it up, and each time counts as
   a [restart](#restart-of-a-run). The docs also say *cut short*.
2. `interrupted`: the error result a tool call is given when the log shows it had started
   and not finished at the crash, and its tool is not [replay-safe](#replay-safe).

### waiting

An unfinished run with no `turn/end` because a gate asked about a tool call and nobody has
answered, or because a tool call waits for a signal. The wait is in the log and not in the
process, so it survives any number of restarts and costs nothing. It is not an
[ending](#ending): `continue` asks the question again and counts no restart. The command
exits with 7.

- **Not** `nested_wait` or `outbound_wait`, which are bounded waits inside one host call:
  see [limits](add-ons.md#limits-of-the-webassembly-host).
- **Not** a [pending](plugins.md#pending-active-failed) fiber.

### ending

How a run ended: the `status` of its `turn/end` (`End` in the loop, `Status` in an
`Outcome`).

| Ending | The run ended because |
| --- | --- |
| `finished` | the model answered without asking for anything further |
| `cut-off` | the model answered, and the answer stopped at the most one answer may take |
| `turn-limit` | the model was still working at `max_turns` |
| `time-limit` | the model was still working at `max_seconds` |
| `output-limit` | the model was still working when it had written `max_output_tokens` |
| `failed` | the model could not be asked or gave no answer, or the run was restarted too often |
| `stopped` | a person stopped it |
| `yielded` | the loop had nothing left to do and there was no answer |

The three limits are not failures: what the run did is done, and the next message goes on
in the same conversation. Each ending has an [exit code](command.md#exit-code) of its own.

### failure kind

Why the model gave no answer, as the `kind` of a failed `turn/end` and of a `model/retry`:
`context-overflow`, `rate-limit`, `auth`, `timeout`, `unreachable` or `other`.

### restart (of a run)

A `continue_run` of an interrupted run, recorded as `run/restart`. Past the *restart limit*
(5 by default) the run ends as failed, which turns a crash loop into an error. A waiting
run that is taken on again is not a restart.

- **Not** a [restart of an add-on](add-ons.md#restart-of-an-add-on) after a trap.

### drive

To take a run through its steps until it ends or waits. Only the
[host](../../GLOSSARY.md#host) drives: no plugin and no front end runs a loop. The *driver*
is the host's code that does it.

- **Planned:** one driver that takes on every session the log says is ready, several at
  once if set so.

### take on

For the host to carry a run on after something was recorded for it from outside: a
person's answer, a message, a signal (`Harness::take_on`). The docs say equally that an
answer or a signal "takes the run on".

### outside

`Outside`: what an extension may do to runs from outside them. It reads the questions that
wait, records an answer to one, records a message said to a session that is doing nothing,
and asks a run to stop. It only records and returns, and the host takes the run on. It is
handed to native plugins by name and is not in the `Services` registry, so no add-on
reaches it: a gate's question is the person's to answer.

### front end

Something a person reaches the agent through. The terminal is the front end of 1.0. Beyond
it, a front end is an extension that registers a `Front` in `Fronts` (a *front*), which the
host opens only when it is about to drive runs. The `page` extension is the one that is
built. A front end records and the host drives.

- The `viewer` add-on is not a front end: it shows and cannot be answered through.
- What admits a person to a front end (an address, a token) is shown to them and never
  recorded.

## The loop

### standard loop

`StandardLoop`, registered in `Loops` as `default`: the loop a harness takes its steps with
unless told otherwise. At each step it tries, in order, and the first that does something
is the step: the host's operations, the operations plugins registered, compaction, the
gates, the tool calls the model asked for, waiting for a signal, ending the run if the
model has answered, the turn limit, and asking the model.

### parts of a run

What `Run` offers a loop to build a step from: the session, the standard operations and
`operate`, `call_tools`, the standard `request`, and `ask_model`. Everything those parts do
is recorded, so a run any loop took reads back, resumes and stops the same way.

- `Run` is one step of a run as a loop sees it, not the run as a whole.

### step result

What a step came to. A loop's step returns a `Step`: something was *applied* and the run
goes on, the run *waits*, or the run *ends* with an ending. An operation returns a `Next`:
*pass* (the next is tried), *continue* with effects, or *stop* with effects.

- `Next::Stop` does not end a run as `stopped`. The run ends as finished or yielded, or
  waits. Only a person's [stop](../../GLOSSARY.md#stop) gives the ending `stopped`.

### effect (of a step)

Something a step of the loop wants recorded (`Effect`): a message, what a request cost,
what the gates decided about a call, a compaction. The journal turns the effects of one
step into one commit.

- **Not** a plugin's [effect](../../GLOSSARY.md#effect), which is a registration with the
  function that undoes it. The two are unrelated.

### journal

`Journal`: what records one session's effects on the event stream and rebuilds the session
from it. There is one for each session. Only the harness writes a tool call's trail through
it.

### limits of a run

What bounds one run, each with an ending of its own.

| Agent-file key | Bounds | Default |
| --- | --- | --- |
| `max_turns` | how many times the model may answer without finishing | 25 (the default agent sets 50) |
| `max_seconds` | how long the run is driven for; waiting for a person is not counted | none |
| `max_output_tokens` | the tokens the model writes in the run, thinking included | none |

The docs also call these a run's *budgets*.

- **Not** a provider's `max_tokens`, the most *one answer* may take. Reaching that gives
  the ending `cut-off`.
- **Not** the WebAssembly host's [limits](add-ons.md#limits-of-the-webassembly-host).
- **Planned:** cost as a fourth, limits a session is started with, and a child's nested in
  its starter's.

## Tool calls

### trail

The events one tool call leaves, each its own commit: `tool/call` with the model's message,
`gate/decision` where a gate guards, `tool/start` just before the tool runs, and
`tool/result` as soon as it returns. A call that waits leaves `tool/wait`, and its
`tool/result` comes with its signal. After a crash the trail says whether a call never
started, was running, or finished. Only the harness writes it.

### read-only

A tool's own word that it only looks and changes nothing (`ToolSpec::read_only`,
`read-only` in the world). Gates are told it: `approval` in `smart` mode lets such calls
through. Nothing checks the claim.

### replay-safe

A tool's own word that calling it twice is the same as calling it once
(`ToolSpec::replay_safe`, `replay-safe` in the world). Only then is a call that was running
when the process died made again. Otherwise the model gets an
[interrupted](#interrupted) result and decides.

### call scope

What a thread is being called for: the session it serves, the tool call if there is one,
the signals that call waits for, and whether the run was asked to stop
(`corduroy_core::call`). Whoever calls into plugins for a session sets it, and anything on
that chain of calls can ask it. It is how an event a plugin raises carries its session,
how a tool says its result will come with a signal (`call::wait_for`), and how a long tool
learns of a stop (`call::stopping`).

- **Not** a capability's [scope](../../GLOSSARY.md#scope). Both types are called `Scope`.
- A thread a tool starts has no call scope unless it is carried there (a prototype, X6).

### placeholder (of a waiting call)

What a waiting call's result is until its signal comes. The model never sees it: the
signal's payload takes its place.

- **Not** a `{workspace}` [placeholder](command.md#placeholder) in an agent file, or the
  placeholder a [masked](command.md#absent-masked-passed-through) secret is set to.

### result budget

What a tool says about the size of its results (`ResultBudget`): the most tokens one should
take of the model's context, and which part of a longer one is kept (`Keep`: the start, the
end, or both ends). The harness holds each call to a *bound*: the tool's budget, and at
most an eighth of the model's context. The results of one step are held together to a
quarter of it.

### cut

To shorten a result that is longer than its bound. The cut is made to what the model is
shown, the `message` that carries the results. The `tool/result` holds what the tool
returned, whole, and says `"cut": true`.

- Compaction also *cuts*: the point where the start of a conversation gives way to a
  summary.
- **Not** the ending `cut-off`, and not a run *cut short* (interrupted).

## Asking the model

### model request

The one description of a model call, in the core: a `ModelRequest` (the model, the system
prompt, the conversation as messages, the tools offered) and a `ModelReply` (a message,
what the request cost, why the model stopped). The loop and a plugin fill in the same one.
Only the loop offers tools.

### provider and model (the two traits)

Two ways of asking over the one description.

| Trait | Where | Asked by | How |
| --- | --- | --- | --- |
| `Provider` | the loop, registered in `Providers` | the loop, looked up on every request | asynchronously |
| `Model` | the core, registered in `Models` | a plugin, through the `llm` capability | called and waited for |

A `provider` plugin registers its provider in `Providers` and, with the `tokio` feature, in
`Models` too, where one entry answers for every model of that provider.

### model name

`<provider>/<model>`: the provider's name in the agent file, then the provider's own name
for the model, divided at the first `/`. It is how a plugin and a grant name a model. What
a provider itself receives is its own name for the model alone, as in the agent file's
`model` key.

### completion

One question to a model through the `llm` capability: content goes in, an answer comes
back, and the model is offered no tools. It is recorded as `llm/request` and `llm/response`
with what it cost. Work that needs tools is a [session](../../GLOSSARY.md#session), never
a loop inside a plugin.

- In the world, `completion` is the record that holds the request, and a `turn` there is
  one of its messages.

### usage

What one model request cost, as far as the provider says (`Usage`): tokens read, tokens
written, those read from and written to a cache, those spent on reasoning. A count that is
absent means the provider did not say, and zero means it said none. Recorded as a `usage`
event.

- *Cost* in the code today means these counts. A cost in money is **planned**.

### stop reason

Why a model stopped writing, where its provider says (`StopReason`): `finished`, `limit`
(cut off at the most it may write), `tool_calls` or `refused`. Recorded as `stop` on the
`usage` event.

- **Not** a run being [stopped](../../GLOSSARY.md#stop). `Session::stopped()` returns a
  stop reason.

### model description

What a model says about itself (`ModelInfo`): the kinds of content it takes and returns,
whether it can be offered tools, how much it holds, how much it may write. Every field may
be unknown. A provider fills in what it knows, and the agent file states or corrects it
(`[providers.<name>.models.<model>]`).

### context (of a model)

How many tokens a model holds at once (`context_tokens`). A request that is more than that
fails with the kind `context-overflow`.

- **Not** a plugin's [`Context`](plugins.md#context).

### token (of a model)

The unit a model's context and usage are counted in. Wherever the harness has to estimate a
size it takes three bytes of text for a token, since only the model's own tokenizer knows
the real count.

- **Not** the page's token, a sign-in's access token or an MCP server's bearer token: see
  [token](../../GLOSSARY.md#words-with-more-than-one-meaning).

### retry

A model request made again after an *attempt* at it failed. It is made by one layer only
and told to the harness, which records it as `model/retry` with who retried (`by`):
`client`, the HTTP client beneath the provider, or `provider`.

- **Not** a [restart](#restart-of-a-run).

### piece

A fragment of an answer told while the model is still writing it (`Piece`): more text, more
thinking, more of a tool call, or what the request has cost so far. A provider *tells*
pieces through `Reports::piece`. Pieces are a preview: the reply still comes whole.

- **Not** the numbered pieces a long keychain value is kept as.

### live channel

Where pieces go: to whoever *watches* a session (`Harness::watch`, `Outside::watch`). What
is on it is not an event and is never recorded. Nothing is rebuilt from it and nothing may
act on it. A watcher that reads too slowly loses the oldest pieces and is told so.

### checkpoint

A `model/progress` event: what the model has written since the checkpoint before,
committed at a coarse grain (every five seconds by default) while a reply is under way, so
a log read after a crash shows how far the answer got. A request that ends without an
answer leaves what it had written once, whole, as `model/partial`. Neither is part of the
conversation, and nothing in them is run.

- **Not** *progress* at the terminal, which is every line the command writes that is not
  the agent's answer: see [progress](command.md#answer-and-progress).

### scripted provider

`ScriptedProvider`: a provider that answers with the messages it was given, in order. It is
how tests drive the real loop with no network and no model.

## Keeping a conversation within what the model holds

### compaction

A summary in place of the start of a long conversation. A `compaction` event names the
first message to keep (`keep_from`): the messages before it stay in the log and in the
conversation, and are hidden from the model, which sees the summary. The harness decides
where a conversation may be cut and records the cut. A plugin decides when and writes the
summary.

The word names four things: the event topic `compaction`, the service `compaction` (its
methods are `due` and `summarize`), the step that asks it (`CompactOperation`), and the
shipped add-on `compact` that provides it.

- A session has *overflowed* when its last run ended because the request was more than the
  model holds. It is then due whatever the counts say.
- **Not** the `summarize` add-on, which summarises files for the model.

### shaping

**Prototype (X2).** Changing what the model is sent without changing the record: dropping
old tool results, trimming images, adding a reminder. Each is a *shaper* (`Shape`),
registered by name and run before a request. That shaping is a step of its own is decided.
Its form is not.

- **Not** *shape* in the sense of a data format ("the core's `Message` is the
  conversation's shape").

### nudge

Something said to the model to put it back on course. The `nudges` extension has two, as
steps of the loop: an empty answer is asked for once more, and a call repeated with the
same input and the same result is no longer run. The `skills` add-on's reminder to save a
skill is also called a nudge.
