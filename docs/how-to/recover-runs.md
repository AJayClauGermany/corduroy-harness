# Stop, resume and recover runs

Every step of a run is in the log before anything else happens, so a run can be stopped,
abandoned, or picked up after a crash without losing its place.

## Stop a run that is going

Press **Ctrl-C** once. The running tool is told to stop (a shell command is interrupted),
calls not yet begun are answered as not run, and the run ends as `stopped` (exit status 130).
The session takes new prompts straight away.

Press Ctrl-C a second time to leave at once; the run is then unfinished (below).

## Pick up a run that was cut short

If the process was killed, the machine rebooted, or you pressed Ctrl-C twice:

```bash
corduroy continue
```

```text
  ↻ picking up a run that was cut short
```

Each tool call of the interrupted step is handled by how far the log says it got:

| The log has | Then |
| --- | --- |
| its result | the result is handed to the model; the tool is not run again |
| no start | it never ran; it runs now |
| a start but no result | it was running. It is run again only if the tool is `replay-safe`; otherwise the model gets an `interrupted` error and decides what to do |

`continue` finds the last session with such a run. Starting `corduroy` or `corduroy run` in
that session (`--last` or `--session`) also finishes it first; in a new session it is left
alone, and said. After five restarts of the same run, it ends as failed, so a crash loop does not
go on for ever.

## Abandon a run

```bash
corduroy stop
```

Ends the session's unfinished or waiting run without finishing it.

## Answer a question you left

A run that is waiting for your answer to a gate is not interrupted, and does not count as a
restart. `corduroy continue` asks the question again. See
[Decide what runs without asking](control-approval.md#answer-later).

## Work in several sessions

A session is one conversation. Each `corduroy` and each `corduroy run` starts a new one, and
says its name, made of the time in UTC and a random end:

```text
session 20261227-035512-7f3a9c
```

To go on in the last one:

```bash
corduroy --last
```

List them, each with what was first said in it, and go on in any:

```bash
corduroy sessions
```

```bash
corduroy --session 20261227-035512-7f3a9c
```

Or give one a name of your own, which starts it the first time:

```bash
corduroy --session refactor run "plan the refactor of src/parser.rs"
```

One `corduroy` at a time writes a workspace's log, whatever the sessions
([why](../design.md#what-the-record-promises)). To run two at once, give each a
directory of its own, with `git worktree` for one: each then has its own files and its own
log. Copy `corduroy.toml` there if it is not committed. To run two in one directory, give the second an agent file with
[`log`](../reference/agent-file.md) set to another file, and start it with `--agent`. The two
then share the files they edit and nothing else: neither sees the other's sessions or what
its add-ons keep.

In a chat, `/session refactor` switches (starting it if new) and `/sessions` lists them.
Sub-agents started with `delegate` are sessions too, listed with the session they came from.

## Remove a session

A session you no longer want kept goes out of the log whole, with the sessions started from
it:

```bash
corduroy sessions remove refactor
```

The log keeps a `session/removed` marker for each, so it still says that something was
there and when it went, though not what. Add-on state and other sessions stay. Nothing
smaller than a session can be removed, and nothing is removed by itself.

## Start over

Sessions, runs, add-on state and the conversation all live in the log. To start from
nothing, rather than [removing one session](#remove-a-session), move it away:

```bash
mv .corduroy/log.jsonl .corduroy/log.old.jsonl
```

Files the agent wrote, and what `skills` and `memory` keep in `.corduroy/`, are not in the
log and stay.
