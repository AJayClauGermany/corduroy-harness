# Glossary: the loop

Part of the [glossary](../../GLOSSARY.md). The words for what one step of a run does, and
for how a conversation is kept within what the model holds. *Loop* and *step* are in the
[top-level file](../../GLOSSARY.md#sessions-and-runs).

## Steps

### standard loop

`StandardLoop`, registered in `Loops` as `default`: the loop a harness takes its steps with
unless told otherwise. At each step it tries, in order, and the first that does something
is the step: the gates, the tool calls the model asked for, waiting for a signal, ending the
run if the model has answered, the turn limit, and asking the model. At each
[point](#due) it asks the [layers](#layer) first.

### loop of an add-on

A loop whose every step a service decides (`ServiceLoop`): the add-on provides
`loop/<name>`, the harness asks its method `step` what to do next, one of a closed set
(ask the model, make the model's calls, make a call of the loop's own, say something to the
model, end), and does it. `<name>` is the add-on's own, or `<add-on>/<what>`. A session is
started with that name as its [setup](sessions.md#setup)'s loop.

- What it says to the model has the add-on as its [source](log.md#source), and its own calls
  are recorded as the add-on's: neither is ever put in the person's or the model's mouth.
- **Not** a [layer](#layer), which takes part in the standard loop's step.

### parts of a run

What `Run` offers a loop to build a step from: the session, `ask_gates`,
`call_tools`, the standard `request`, and `ask_model`, and what a [layer](#layer) needs beside
them (`cut`, `transcript`, `call_service`). Everything those parts do
is recorded, so a run any loop took reads back, resumes and stops the same way.
Prototypes add finer parts: one call with its trail and a step's results apart (`call_tool`,
`record_results`; X31).

- `Run` is one step of a run as a loop sees it, not the run as a whole.

### answer set aside

An answer of the model a [layer](#layer) looked at and did not keep (`Effect::aside`): a
`model/aside` event, with which layer and why, outside the conversation. The model is never
shown it and a tool call in it is never run, but its request and its cost are recorded as any
request's are, and what it wrote counts toward what the run's model may write. The next step
asks again. `Session::asides` holds those since the last message. A prototype (G28; X34).

- **Not** `model/partial`, what a request that ended without an answer had written.

### layer

Something that takes part in the steps of the [standard loop](#standard-loop) (`Layer`,
registered by name in `Layers`), and the one way to. At each [point](#due) it is asked, in name
order, about what the step is about to do, and leaves it, changes the request, says what to
record, or does it. An extension registers one through its context, and a host puts one in
`Harness::layers`; layers are native. What lets other plugins take part in what a layer does is
what any plugin has: a decision point of its own, a service it calls, an event it raises. See
[One way to take part in a step](../design.md#one-way-to-take-part-in-a-step).

- **Not** a `Loop`, which decides the order of a step. A layer is asked where the order says.

### due

What the standard step is about to do (`Due`), as a [layer](#layer) is asked about it. Each is a
*point* of the step: calls about to be put to the gates, calls about to be made, a wait, the
run's end, the request about to be settled, the request about to be sent, and the answer about
to be kept.

- **Not** a layer's `Taken`, which says what the layer made of it.
- **Not** a [decision point](gates.md), where gates are asked for a verdict.

### step result

What a step came to (`Step`): something was *applied* and the run goes on, the run *waits*, or
the run *ends* with an ending.

- A layer that ends a run does not end it as `stopped`: only a person's
  [stop](runs.md#stop) gives that ending.
- `Step::Wait` waits only where a call of the run waits for a person or a signal. Where what
  was waited for has come by the time the step is recorded, the run goes on.

### effect (of a step)

Something a step of the loop wants recorded (`Effect`): a message, what a request cost,
what the gates decided about a call, a compaction. The journal turns the effects of one
step into one commit.

- **Not** a plugin's [effect](../../GLOSSARY.md#plugins), which is a registration with the
  function that undoes it. The two are unrelated.

### journal

`Journal`: what records one session's effects on the event stream and rebuilds the session
from it. There is one for each session. Only the harness writes a tool call's trail through
it.

## Keeping a conversation within what the model holds

### compaction

A summary in place of the start of a long conversation. A `compaction` event names the first
message to keep (`keep_from`): the messages before it stay in the log and in the
conversation, and are hidden from the model, which sees the summary. A layer of the standard
set decides where a conversation may be cut and records the cut: where a
[step](../../GLOSSARY.md#sessions-and-runs) begins, in the word's second sense, so that no
tool call is parted from its result. A plugin decides when and writes the summary.

The word names four things: the event topic `compaction`, the service `compaction` (its
methods are `due` and `summarize`), the [layer](#layer) that asks it (the extension kind
`compaction-layer`, which every agent of the command gets), and the
shipped add-on `compact` that provides it.

- A session has *overflowed* when its last run ended because the request was more than the
  model holds. It is then due whatever the counts say.
- **Not** the `summarize` add-on, which summarises files for the model.

### shaping

Changing what the model is sent without changing the record: dropping
old tool results, trimming images, adding a reminder. Each is done by a *shaper*: a
[layer](#layer) that changes the request where it is settled, and a function where it does
nothing else (`shape_fn`). An add-on shapes through the service `shaping`, a prototype (X28):
the same word, for the service an extension asks a plugin for.

- **Not** *shape* in the sense of a data format ("the core's `Message` is the
  conversation's shape").

### nudge

Something said to the model to put it back on course. The `nudges` extension has two, as
[layers](#layer): an empty answer is asked for once more, and a call repeated with the
same input and the same result (alone, or in a short cycle with others) is no longer
run. The `skills` add-on's reminder to save a
skill is also called a nudge.

### timer (the host's)

What the host hands the harness to be woken after a while (`Timer`, `Harness::with_timer`):
"wake this task once that long has passed". The harness still reads the time from its own
clock (the system's, or without `std` the event stream's), so a timer only wakes, and one
that wakes early is asked again. With it, a model request still being answered at the
run's time limit is dropped there on any build, and not only where the harness can start a
thread to sleep. A prototype
([X44](../prototypes.md#x44-a-timer-the-host-hands-in)).

- **Not** the event stream's clock (`EventStream::with_clock`), which says what time it is
  and wakes nobody.
- **Not** a [limit of a run](runs.md#limits-of-a-run), which the timer helps keep.
