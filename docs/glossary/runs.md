# Glossary: runs

Part of the [glossary](../../GLOSSARY.md). The words for a run's life: how it stands, how it
ends, how it waits, and how it is carried on. *Run*, *turn*, *step* and *signal* are in the
[top-level file](../../GLOSSARY.md#sessions-and-runs). What a step does is under [the
loop](loop.md).

## How a run stands and ends

### unfinished

A run is unfinished from its first `message` until its `run/end`. A session with an
unfinished run refuses a new prompt.

### interrupted

Two things.

1. An unfinished run that is not [waiting](#waiting): its events stop short of a
   `run/end` because the process died. `continue_run` picks it up, and each time counts as
   a [restart](#restart-of-a-run). The docs also say *cut short*.
2. `interrupted`: the error result a tool call is given when the log shows it had started
   and not finished at the crash, and its tool is not [replay-safe](tools.md#replay-safe).

### waiting

An unfinished run with no `run/end` because a gate asked about a tool call and nobody has
answered, or because a tool call waits for a signal. The wait is in the log and not in the
process, so it survives any number of restarts and costs nothing. It is not an
[ending](#ending): `continue` asks the question again and counts no restart. The command
exits with 7.

- **Not** `nested_wait` or `outbound_wait`, which are bounded waits inside one host call:
  see [limits](add-ons.md#limits-of-the-add-on-host).
- **Not** a [pending](plugins.md#pending-active-failed) fiber.

### ending

How a run ended: the `status` of its `run/end` (`End` in the loop, `Status` in an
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

Whatever ends a run, a call the model asked for that nothing answered is answered first:
as not run, or as interrupted if it had begun. So the next run's conversation holds a
result for every call, however the last one ended (by a person, a layer, a loop or
the restart limit).

The three limits are not failures: what the run did is done, and the next message goes on in
the same conversation. The command's [exit code](command.md#exit-code) says which ending it
was.

### failure kind

Why the model gave no answer, as the `kind` of a failed `run/end` and of a `model/retry`:
`context-overflow`, `rate-limit`, `auth`, `timeout`, `unreachable` or `other`.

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
- **Not** the add-on host's [limits](add-ons.md#limits-of-the-add-on-host), the
  [restart limit](#restart-of-a-run), or the [stop reason](models.md#stop-reason) `limit`.
- **Planned:** cost as a fourth, limits a session is started with, and a child's nested in
  its starter's.
- Beside them the harness holds every run, whatever its loop, to 1000 steps in a row that ask
  the model nothing, and ends one past that as `failed`: none of the three above ends a run
  that goes round without asking. A host that builds on the loop may say another figure or
  none (`Harness::with_step_limit`); the agent file has no key for it.

## Waits

### wait

A tool call *waits* when whatever served it says its result will come with a signal
(`call::wait_for`). The call gets a placeholder and a `tool/wait`, and the run stops before
the model is asked again. The wait is in the log, so it outlives the process. A run also
waits when a gate asks and a person has not answered: see
[waiting](#waiting).

### placeholder (of a waiting call)

What a waiting call's result is until its signal comes. The model never sees it: the
signal's payload takes its place, held to the call's budget as a result its tool returned
would be.

- **Not** a `{workspace}` [placeholder](command.md#placeholder) in an agent file, or the
  placeholder a [masked](secrets.md#absent-masked-passed-through) secret is set to.

### brought (by a signal)

What a signal brings the calls that wait for it, beside its text (`Brought`, the `signal`
event's `brought`): `ok`, what was waited for came; `failed`, it came and failed; `lost`,
the harness gave the wait up and nothing will answer it (the run was stopped, or the child
session is gone). Whoever raises a signal says `ok` or `failed`; only the harness says
`lost`. A failed or lost signal's result is an error, to the model and in the log. Built.

- **Not** an [outcome](project.md#outcome), which is a run's.

### errand

A tool call whose work the host does, outside the loop: the tool (`errand::tool`) only
waits for the signal `<owner>/<call id>`, and the host lists the calls that wait so
(`Harness::errands`, read from the log), does each one's work however it does work (a web
page's promise, another thread, another process) and brings what it came to
(`Harness::carry_out`). Each errand says whether its tool is `replay_safe`, which decides
whether one found without its work (after a reload or a restart) is made again; one that is
not is answered as interrupted (`errand::Undone::interrupted`). A host with several
plugins does all of theirs in one call, and `Errand::owner` says whose each is. Built and
decided ([G29](../open-questions.md#g29-how-does-a-tool-do-work-that-outlasts-its-call)).

- **Not** a [child session](sessions.md#child-session), which is an agent's work and not the host's.

## Stopping and carrying on

### stop

A person's request that a run end now: Ctrl-C, `corduroy stop`, the page, `Harness::stop`.
It is recorded as `run/stop`, the running tool is told through the current call, calls not
yet begun are answered as not run, and the run ends as `stopped`.

The running tool learns of it by looking (`call::stopping`), or, where it is blocked and
cannot look, by being told (`call::on_stop`). Both come from one thing, the `call::Stop` the
call is served with, which only its `ask` sets.

- **Not** a [stop reason](models.md#stop-reason), which is why a model stopped
  writing.
- **Not** an add-on that was *stopped* after trapping too often, and not a layer that ends a
  run, which does not give the ending `stopped`.

### queue

The messages said to a session while it was working or waiting, kept in the log
(`message/waiting`) until their time comes. **Decided**: such a message starts the next run
when the one under way has ended, unless it is steered: said after a step's tool results and
before the next request, in the same run, its turn counted with the run's. `corduroy run`
for a busy session keeps its prompt in it. **Built**: the command keeps such messages with
no switch. Steering is the **prototype** left (X14, `queue = "steer"`). A run that was
stopped begins nothing: what waits stays waiting until the person speaks to the session
again, and then follows what they said.

- **Not** the queue of events an add-on is handed after a call
  ([missed event](add-ons.md#missed-event)), nor the requests the plugin tree applies when
  it settles.
- What is typed at the terminal during a run is not in it: the terminal reads the next
  line when the run has ended.

### resume

To carry on from the log after the process ended. In prose it means continuing an
unfinished run, with the guarantee that no tool is run twice unless it said that is safe.
In code it is two steps: `Harness::resume` rebuilds the sessions from a loaded stream, and
`Harness::continue_run` (`corduroy continue`) picks the unfinished run up.

- It re-executes nothing: see [replay](log.md#replay).

### restart (of a run)

A `continue_run` of an interrupted run, recorded as `run/restart`. Past the *restart limit*
(5 by default) the run ends as failed, which turns a crash loop into an error. A waiting
run that is taken on again is not a restart.

- **Not** a [restart of an add-on](add-ons.md#restart-of-an-add-on) after a trap.
