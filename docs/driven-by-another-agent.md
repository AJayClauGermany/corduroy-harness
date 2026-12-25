# Driven by another agent

Whether another agent, with the command and nothing else, can drive corduroy over its
command line: set it up, run tasks, read what happened, answer its gates and get out of
its failures. The trial is the nearest thing yet to one harness handing work to another
before the Agent Client Protocol connects them
([What the freeze waits on](design.md#what-the-freeze-waits-on)). Like
[What a small local model does in the harness](local-model-findings.md), it is evidence for
some [open questions](open-questions.md) and a list of defects, which that page leaves out.

## How it was done

On 30 November 2026, against the tree at `d4e32e4`. The command and its add-ons were laid
out as a downloaded build (`/opt/corduroy/corduroy`, with the add-ons beside it in
`plugins/`, as that directory was then called), away from the checkout. The model was the
local one (`scripts/local-model.sh start`: LFM3 1.7B, 4-bit, 16k context as it then was, on CPU).

The driver was a second Claude Code session, started in an empty directory with no project
instructions (`claude -p … --setting-sources user`). It could not read under `/home`, where
the checkout is, or use the web, and it was told to learn only from the command: its usage,
its errors, the files `init` writes, its output and what it writes to disk. Its transcript
was checked afterwards: it read no source and no documentation. It was given eight goals:
set the agent up for the local model; run a task that writes a file; ask about files in a
workspace; get the results in a form a program reads; go on in a session; answer the gates
with nobody at a terminal; see the failures; and whatever else a caller needs (limits,
stopping, workspaces). It made 38 calls in about an hour.

To repeat it, start the model, put a build where the driver can reach it, and hand an agent
those goals with the same rule: nothing but the command. The briefs each driver was given
and the reports each wrote are kept as they were, in the driver's own words (which are not
this project's): [first brief](driven-by-another-agent/first-brief.md) and
[report](driven-by-another-agent/first-report.md), against `d4e32e4`;
[second brief](driven-by-another-agent/second-brief.md) and
[report](driven-by-another-agent/second-report.md), against `b8f534b`. Paths in them
(`/opt/corduroy`, `/tmp/trial`) are the trial machine's.

## What it found

**Yes, with caveats.** All eight goals were met from the command alone. What made that
possible: the template `init` writes has a comment on nearly every key; an unknown key in
the agent file is refused with the keys there are; `corduroy codes` says what each exit
code means; `doctor` asks the model; and the log is plain, structured JSON. The local model
was answering on the second edit of the agent file.

What a calling program missed most was a result in a form it reads: everything past the
answer and the exit code had to come from the log, whose shape it worked out from the file.

## What was done

| Finding | Rated | What was done | Where |
| --- | --- | --- | --- |
| An approval gate given a mode it does not know did not start, and runs went on without it, writing files unasked and exiting 0 | blocker | No run is driven while a part of the agent did not start, but a provider the loop does not ask | [Command](reference/cli.md#commands), [H19](open-questions.md#h19-may-a-run-go-on-without-a-part-that-did-not-start) |
| `run <prompt>` for a session whose run waits did not run the prompt, and said nothing | major | It says `! the prompt is kept: …`, keeps it for the next run, and exits 7 | [Command](reference/cli.md#commands), [G24](open-questions.md#g24-what-form-does-the-queue-take) |
| `--help`, `-h` and `help` printed one line on standard error and exited 1; `run --help` sent `--help` to the model | major | `help [command]` and `<command> --help` print what each command does and how a program drives it, on standard output, exiting 0. A word that is no command is refused before the agent is put together, as is a command in a form it does not take | [Command](reference/cli.md#commands) |
| `log`, `sessions` and `report` were refused while another `corduroy` ran, though the design allows reading alongside | major | They read the log alongside the writer and write nothing (not on Windows, where the lock keeps readers out) | [Reading the log alongside a run](reference/cli.md#reading-the-log-alongside-a-run) |
| A second writer was told `lock acquisition failed because the operation would block` | major | It is told another process holds the log; `stop` also says how a working run is stopped | [Reading the log alongside a run](reference/cli.md#reading-the-log-alongside-a-run) |
| `stop` cannot reach a run another process is working on | major | Said in the error; the question of what should reach it is open. Tried since: the refusal names the process that holds the log | [H17](open-questions.md#h17-what-reaches-a-run-that-another-process-drives), [X23](prototypes.md#x23-the-process-that-holds-the-log-is-named) |
| No form of the result a program reads (`--json`) | major | Open: the design says no format of our own. Tried since: `corduroy acp`, the command driven over the Agent Client Protocol | [H16](open-questions.md#h16-what-does-a-program-that-drives-the-command-read-until-it-speaks-acp), [X20](prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol) |
| Limits and how much the gate asks are set only in the agent file | major | Open | [H3](open-questions.md#h3-what-of-the-harness-can-the-agent-file-set) |
| Two sessions of one workspace cannot run at once | major | Decided: one process writes a workspace's log, and two agents are two workspaces | [What the record promises](design.md#what-the-record-promises) |
| `init` knows no OpenAI-compatible server; the key's name had to be guessed from an error | minor | `help init` says how; what `init` should take is open. Tried since: `init --url … --model …` | [H18](open-questions.md#h18-how-does-another-agent-set-corduroy-up-for-a-person), [X22](prototypes.md#x22-an-agent-written-for-a-model-init-is-told-of) |

## A second trial, on the fixes

A fresh agent, under the same rule and with a shorter list (set up, a file task answered
from a pipe, the results as a program reads them, and what another process can do while a
run goes), was handed the build with the fixes. It met all four in about fourteen commands,
and stopped a working run from a second process with SIGINT, as the error told it to. It
also checked the new help against what the command did, and found it wrong in four places,
corrected since:

- `help init` said to change `model` alone; the add-ons that ask a model name it too
  (`main/qwen3`, in their config and their `llm` grant), so it now says to change each.
- `continue` did not say that a run that ended (stopped, say) is not taken on again.
- `report` did not say it begins with what `check` prints.
- `stop` did not say, where it is listed, that a run that is working is beyond it.

It also found `help log` too thin to parse the log from, which now names an event's fields
and the topics a caller reads, and that a stopped or refused call stays in the session's
conversation, where the model may make it again on the next prompt, so `help run` says to
give unrelated tasks a session each. Two findings are design, and are in the open
questions: an agent file names its model in seven places, and `doctor` cannot tell a model
name is wrong when the server answers to any
([H18](open-questions.md#h18-how-does-another-agent-set-corduroy-up-for-a-person)); and
the process that holds the log is not recorded, so a program that did not start the run has
to look for it ([H17](open-questions.md#h17-what-reaches-a-run-that-another-process-drives)).

## Left for later

Found, rated minor, and not done here:

- `doctor` fails on a `[secrets.*]` entry no provider names any more.
- SIGTERM ends a run with no recorded stop, so it is left unfinished
  ([H17](open-questions.md#h17-what-reaches-a-run-that-another-process-drives)).
- `run -` takes `-` as the prompt; there is no way to give a long prompt but on the command
  line.
- `continue` after a turn limit, and `continue` on a session with nothing to finish, say
  nothing useful and exit as before; `sessions remove` of a session that is not there says
  it removed it.
- `--workspace` naming a directory that does not exist says `No such file or directory`
  without the path.
- `report` describes the agent of this invocation, not the one that made the runs.
- `report 0` is taken as `report 1`, and `report 99` as all, without a word.
- The approval modes `approve` and `chat` are named in the template and not explained.
- `inspect` does not say what it counts as destructive.
- `experiments` points at a page of the repository that a downloaded build does not have.

## How the model did

Separate from the harness: the small model got the file task, the question about two files
and a follow-up that needed the first answer right. It reached for absolute and invented
paths, which the harness refused with a message the model then followed; wrote a file it
was not asked for when the gate let it; merged two lines of a listing it summarised; and
once filled its context by reading a large file. Every failure of a run was reported as
what it was (unreachable, context exceeded, a limit), and none came from the harness
mishandling the model.
