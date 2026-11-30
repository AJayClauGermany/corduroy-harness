# corduroy trial: can it be driven by another harness?

## Verdict

**Yes, it can be handed work, with two caveats.** In about 14 commands, and learning only from the CLI's
own output, I pointed it at the local llama.cpp model, had it write `hello.txt` (`hi there`, 8 bytes,
checked with `od`), and answered its approval question from a pipe. I also got the answer, how the run
ended and which tools were called, as a program would, and stopped a live run from a second process.

- **What works well:** the driven-by-a-program contract. stdout carries only the answer, exit codes are
  documented (`corduroy codes`), and the JSONL event log can be read while a run is going.
- **Caveat 1, setup:** the setup instructions in `help init` are incomplete. They leave the add-ons still
  naming the old model, and `doctor` does not catch it.
- **Caveat 2, structured output:** there is none on stdout or stderr. A program has to parse the log, and
  the log's format is only partly described.
- **Smaller issue:** `stop` does not stop a run that is under way. Its error message gives the
  right workaround (SIGINT).

## Commands that worked

```sh
C=/opt/corduroy/corduroy
mkdir -p /tmp/trial2/w1 && cd /tmp/trial2/w1
$C init ollama
# edits (the first two are from `help init`; the last is needed but not mentioned):
#   [providers.main]  kind = "openai-compatible"
#                     base_url = "http://127.0.0.1:8080/v1"
#   model = "local"
#   every "main/qwen3" -> "main/local"   (summarize, review, compact: config + llm grant)
$C check                      # lists model, gates, tools; no model call
$C doctor                     # real call to the model: all ✓

# non-interactive run + approval
$C run "Create a file hello.txt containing exactly: hi there" </dev/null >out 2>err   # exit 7, waiting
echo y | $C continue >out 2>err                                                      # exit 0
od -c hello.txt               # "hi there", 8 bytes, no newline
# refusal with a reason, aimed at one call:
echo "@<CALL_ID> no, not allowed today" | $C continue    # logged as gate/answer allow:false + reason

# results as a program would get them
#   answer  = stdout;  how it ended = exit code + payload.status of the last `turn/end`;
#   tools   = `tool/call` events (payload.tool), outcomes = `tool/result` (payload.ok)
python3 -I /tmp/trial2/extract.py .corduroy/log.jsonl
# -> {"answer": "Done. I've created `hello.txt` ...", "end": "finished", "tools": ["write"], "results": [["write", true]]}
$C report                     # human-readable timings and events of the last run

# from a second process while a run is under way
$C sessions ; $C log ; $C report   # all work; report says "unfinished", "nothing in the log answers it"
$C run "..."                       # refused: "cannot lock ... a log has one writer at a time" (exit 1)
$C stop                            # refused (exit 1); its message says to SIGINT the running process
kill -INT <pid of corduroy run>    # run exits 130, stderr "stopped", log turn/end {"status":"stopped"}
$C stop                            # on a run that is *waiting* (exit 7): "stopped the run of `main`", exit 0
```

## Inaccurate (help or messages said X; it did Y)

1. **`init` setup recipe is incomplete.** `help init` says: *"`init ollama`, then in [providers.main] set
   kind = "openai-compatible" and base_url = …, and set model to the name the server answers to."*
   Following that exactly leaves `summarize`, `review` and `compact` set to `main/qwen3`, in both
   `config` and the `llm` grant. The model name appears in 7 places, not 1.
2. **`doctor` reports a model that does not exist as working.** After the recipe above, it printed
   `✓ model main/qwen3: answered in 1621 ms`. No `qwen3` exists. llama.cpp answers to any model name,
   so the add-ons would silently use whatever model is loaded. `check` also does not flag the mismatch
   between the add-on models and `model = "local"`.
3. **`stop` does not do what its one-line help says.** Help: *"stop: end a run that was cut short or
   waits"*, and *"130 stopped: … by Ctrl-C (SIGINT) or `stop`"*. On a run that was under way, `stop` failed:
   `corduroy: … cannot lock … another process holds it` (exit 1). It only works on a run that is waiting
   or was cut short. To be fair, the error message itself gave the right workaround (SIGINT).
4. **`continue` on a stopped run.** Help: *"continue: finish a run that was cut short"*. After a SIGINT stop,
   `continue` printed `stopped` and exited 130; it did not resume. A stopped run may not count as "cut
   short", but the help does not say which ends can be resumed.
5. **`report` prints more than its help says.** Help: *"what the session's last run did, with timings"*.
   It first prints the whole `check` output (agent, model and all 22 tools), then the report. A program has
   to skip down to the line `run N of M …`.

## Not enough (what I had to guess or find out by trying)

- **Log schema.** `help log` names only `turn/end`. I had to find out by reading the log that events are
  `{id,time,session,source,cause,topic,payload}`, and that the fields are `topic`, not `type`. Other topics
  I found: `message` (parts: `text`, `thinking`, `tool_call`, `tool_result`), `tool/call`, `tool/result`
  (`ok`), `gate/decision`, `gate/answer`, `model/partial`, `usage`. The values `turn/end.status` can take
  are not listed; I saw `finished` and `stopped`.
- **Where a "run" starts in the log.** I guessed: the last user-text `message` in the session. A run spans
  several processes (`run`, then `continue`), and `process/start` and `plugin/activated` events are mixed
  in between.
- **No machine-readable stdout/stderr.** stderr is decorated human text (`▸`, `?`, `✓`, `✗`). There is no
  `--json` and no "run summary" output. `--progress` exists, but nothing says what format it uses.
- **Getting the call ID for `@ID`.** I had to grep it out of the human stderr (`about <ID>`) or the log.
- **Which tools ask for approval.** `check` lists the gates, but not which tools each gate will ask about.
  `write` and `bash` both asked under `mode = "smart"`, and the help does not explain the modes
  (`auto, smart, approve, chat`). I did not test `auto` for skipping the questions.
- **Stopped and refused calls stay in the conversation.** In the next `run` in the same session, the model
  first re-issued the bash call from the run I had stopped, so my refusal applied to that old call and
  not to the new prompt's call. Nothing warns about this. A driver should probably use a new `--session`
  for each task. That flag exists, but its help does not mention this reason.
- **Finding the PID to SIGINT.** `stop` says to SIGINT "that process", but neither it nor the log gives
  the PID. I used `pgrep`. Note `process/start` has no `pid` field.
- **Reading a run from outside.** `log` and `report` work while a run is going. But `report` only says
  "nothing in the log answers it", and there is no `log --follow`. (The `viewer` add-on writes HTML, which
  I did not try.)

## Recommendations (ranked)

1. **Fix the setup path for OpenAI-compatible servers.** Add `init openai-compatible --base-url URL
   --model NAME` that fills in every `main/<model>`. Or let the add-ons default to `main/{model}`. At the
   very least, the `help init` recipe should say to change the add-on model references too.
2. **Make `doctor` and `check` catch model mismatches.** Flag add-on models that differ from the agent's
   model. For OpenAI-compatible servers, check `/v1/models` instead of trusting that a reply means the
   model exists.
3. **Add machine-readable output.** For example `--json` (or `--progress json`): one JSON summary at the
   end with `{status, exit_code, answer, tool_calls:[{id,tool,ok}], pending_gates:[{id,tool,reason}]}`.
   That would remove the need to parse the log or grep stderr.
4. **Make `stop` work on a run that is under way.** Signal the process holding the lock, for example
   using a PID written in the log or lock file. Or correct the help for `stop` and for exit code 130.
5. **Document the log schema** in `help log`: the event envelope, the topics, the `turn/end` statuses, and
   how to find where a run begins.
6. **Say what happens to the conversation after a stop or refusal**, and whether `continue` can resume
   a stopped run.
7. **Give `report` an option to print only the report**, without the `check` header, and list the
   approval modes in `check` or in `help`.

