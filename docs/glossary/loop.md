# Glossary: the loop

Part of the [glossary](../../GLOSSARY.md). The words for what one step of a run does, and
for how a conversation is kept within what the model holds. *Loop* and *step* are in the
[top-level file](../../GLOSSARY.md#sessions-and-runs).

## Steps

### standard loop

`StandardLoop`, registered in `Loops` as `default`: the loop a harness takes its steps with
unless told otherwise. At each step it tries, in order, and the first that does something
is the step: the host's operations, the operations plugins registered, compaction, the
gates, the tool calls the model asked for, waiting for a signal, ending the run if the
model has answered, the turn limit, and asking the model.

### operation

One step added to the standard loop (`Operation`): it looks at the session and says what to
record, and never acts itself. The host adds one with `Harness::with_operation`, and an
extension registers one in `Operations`. Operations are native. A step that calls a tool or
asks the model is a `Loop`, not an operation.

### parts of a run

What `Run` offers a loop to build a step from: the session, the standard operations and
`operate`, `call_tools`, the standard `request`, and `ask_model`. Everything those parts do
is recorded, so a run any loop took reads back, resumes and stops the same way. Prototypes
add finer parts: one call with its trail and a step's results apart (`call_tool`,
`record_results`; X31), and an answer asked for without being recorded, then kept or
[set aside](#answer-set-aside) (`ask_aside`, `keep`, `set_aside`; X34). And what is
[due](#due) and doing it (`due`, `perform`, `take_with`; X35).

- `Run` is one step of a run as a loop sees it, not the run as a whole.

### answer set aside

An answer of the model a loop asked for (`Run::ask_aside`), looked at and did not keep: a
`model/aside` event, with why, outside the conversation. The model is never shown it and
a tool call in it is never run, but its request and its cost are recorded as any request's
are, and what it wrote counts toward what the run's model may write. The answer the loop
keeps (`Run::keep`) is recorded as `ask_model` records one. A prototype (G28; X34).

- **Not** `model/partial`, what a request that ended without an answer had written.

### due

What the standard step would do now, worked out and not yet done (`Due`, from
`Run::due`): an operation's step, done already; the calls the model asked for; waiting;
an end; or asking the model with the shaped request. A loop *takes* what is due
(`Loop::take`) to do it its own way, or *leaves* it, changed or not, to the loop after it
or to the standard step (`Run::perform`). Loops that each take one part are *layered*
(`Run::take_with`; the loop `x-layers`). A prototype (G5; X35).

- **Not** an operation's `Next`, which says what the operation did.

### step result

What a step came to. A loop's step returns a `Step`: something was *applied* and the run
goes on, the run *waits*, or the run *ends* with an ending. An operation returns a `Next`:
*pass* (the next is tried), *continue* with effects, *stop* with effects, or *wait* with
effects.

- `Next::Stop` does not end a run as `stopped`. The run ends as finished, cut-off or
  yielded, according to what the conversation then ends with, or it waits. Only a person's
  [stop](runs.md#stop) gives the ending `stopped`.
- `Next::Wait` never ends a run. It is what a step answers that stops because a call waits
  for a person or a signal, as the gates step does: where what was waited for has come by
  the time the step is recorded, the run goes on.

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
conversation, and are hidden from the model, which sees the summary. The harness decides
where a conversation may be cut and records the cut: where a
[step](../../GLOSSARY.md#sessions-and-runs) begins, in the word's second sense, so that no
tool call is parted from its result. A plugin decides when and writes the summary.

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
Its form is not. An add-on shapes through the service `shaping`, also a prototype (X28):
the same word, for the service the harness asks a plugin for.

- **Not** *shape* in the sense of a data format ("the core's `Message` is the
  conversation's shape").

### nudge

Something said to the model to put it back on course. The `nudges` extension has two, as
steps of the loop: an empty answer is asked for once more, and a call repeated with the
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
