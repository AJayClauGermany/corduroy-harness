# corduroy 0.1.0: can another harness drive it over the CLI with no docs?

Everything here was learned only from the command itself: usage text, `codes`, `experiments`, error messages, the `corduroy.toml` written by `init`, and the files it writes to disk (`.corduroy/log.jsonl`, `.corduroy/viewer/`). I read no source, README or docs. `corduroy experiments` mentions `docs/prototypes.md`; I did not open it.

Shorthand below: `C=/opt/corduroy/corduroy`. The agent files I derived are in `/tmp/trial/corduroy.*.toml`, captured output is in `/tmp/trial/out/`, and the workspaces are `/tmp/trial/ws*`.

---

## Summary verdict

Yes, with caveats. A harness with no docs can drive corduroy, and faster than most CLIs I'd expect. The `init` template has a comment on nearly every setting. TOML errors list the valid field names. `corduroy codes` documents every exit status. `doctor` tests the model endpoint. The run log is structured JSONL with `turn/end {status, reason, kind, used}`. I had the local model working on my second config edit, and goals 1–7 all worked within about an hour.

These are the weak spots for automation:
1. There is no help system. `--help` and `help` print one long usage line and exit 1, and `run --help` sends `--help` to the model as the prompt.
2. There is no JSON output mode. Machine-readable results come only from parsing `.corduroy/log.jsonl`. Its format (a header line, then one JSON array of events per line) has to be reverse-engineered.
3. A workspace's log is locked for the whole run. While a run is live, `stop`, `report`, `sessions`, `log` and a second `run` in the same workspace all fail. So `corduroy stop` can't stop a running process; only a signal can.
4. **If the approval plugin's config is invalid, it fails open.** `run` prints a one-line warning and goes on with no approval gate, exiting 0.
5. Limits (`max_turns`, `max_seconds`) and approval policy exist only in the TOML. There are no CLI flags for them, so a caller has to write an agent file for each policy.

---

## What worked (goal by goal, with commands)

### 1. Discovery and configuring the local model
```sh
$C --help            # one-line usage, exit 1 (same for `help`, `-h`)
$C --version         # "corduroy 0.1.0", exit 0
$C codes             # table of exit codes and their meaning (very good)
cd ws1 && $C init openai
#   wrote corduroy.toml; warns: no keychain → keys from env; $OPENAI_API_KEY not set
```
The template's provider comment says `kind = "openai" # anthropic, openai, ollama, *-compatible, ...`. I tried `kind = "openai-compatible"` with a guessed field `url = ...`. The error listed the real fields: `unknown field 'url', expected one of 'kind', 'base_url', 'api_key_env', 'secret', 'headers', 'timeout_seconds', 'streaming', 'max_tokens', 'temperature', 'thinking'`.

The working provider block (in `/tmp/trial/corduroy.local.toml`):
```toml
provider = "main"
model = "local"
[providers.main]
kind = "openai-compatible"
base_url = "http://127.0.0.1:8080/v1"
```
I also replaced `main/gpt-5` with `main/local` in the summarize, review and compact plugins, and deleted the now-unused `[secrets.openai]` block. Otherwise `doctor` fails with `✗ secret openai (env): $OPENAI_API_KEY is not set`.

```sh
$C check    # lists agent file, model, log path, gates, all tools; exit 0
$C doctor   # ✓ agent ✓ kernel ✓ model main/local: answered in 1595 ms ... exit 0
```
The agent file can live outside the workspace: `$C --agent /tmp/trial/corduroy.local.toml --workspace DIR ...`.

### 2. A real task (create `hello.txt`)
```sh
cd ws1; $C run "Create a file named hello.txt in the workspace containing exactly: hi there" </dev/null
#   exit 7 (waiting); stderr: "? write {...} approval asks (ID): `write` can change things
#   allow? [y/N, or a reason to refuse]  waiting for 1 answer(s) ... run `corduroy continue`"
echo y | $C continue
#   exit 0; stdout: "Done. I've created `hello.txt` ... `hi there`."
cat -A hello.txt   # → "hi there" (no trailing newline)
```
I verified the file myself.

### 3. A question about workspace files
```sh
$C --agent corduroy.local.toml --workspace ws2 run "Read people.csv and notes.txt. Who is the oldest ... who owns the project ...? Answer in one line." </dev/null
#   exit 0, ~38 s; stdout: "...the oldest person is **carol** (age 45) ... owner ... is **Dana**."
#   stderr: ▸ find / ▸ read trace lines
```
The answer was correct. Read-only tools (`read`, `find`, `grep`, `tree`) never ask for approval.

### 4. Machine-readable results
- **stdout holds only the final answer** (by default). The trace (`▸ tool {input}`, `✓`/`✗` results, approval prompts) goes to stderr. `--progress stdout` moves the trace onto stdout, mixed in with the answer, so callers should keep the default.
- **Exit codes** (`$C codes`, `$C codes N`): 0 finished, 1 failed (including any command error), 3 turn-limit, 4 time-limit, 5 output-limit, 6 cut-off, 7 waiting for approval, 130 stopped. I observed 0, 1, 3, 4, 7 and 130.
- **Log**: `<workspace>/.corduroy/log.jsonl`. The path is shown by `check`. Line 1 is `{"corduroy-log":3}`. Every later line is a **JSON array** of events `{id,time,session,source,cause,topic,payload}`. Useful topics:
  - `message`: the user prompt and assistant parts (`thinking`, `text`, `tool_call`). The final answer is the last assistant `text` part.
  - `tool/call`, `tool/result` (`ok`, `output`), `gate/decision` (`verdict` allow/ask, `gate`), `gate/answer`, `capability/denied`.
  - `usage` (tokens, `stop`), `model/request`, `model/retry` (attempt, kind, delay), `model/partial` (why=time-limit/stopped).
  - `turn/end {status: finished|failed|turn-limit|time-limit|stopped, reason, kind, used{requests,input_tokens,output_tokens,cache_read_tokens}}`. A failed run carries e.g. `"kind":"unreachable"`.
  - A run parked for approval writes **no** `turn/end`. It ends at `gate/decision {verdict:"ask"}`.
- `$C report [N]`: human-readable timing and usage summary plus an event dump for the last N runs of the session (default `main`). `$C log` prints the whole log, timestamped.
- `.corduroy/viewer/index.html` is a static HTML viewer of the log.

### 5. Multi-turn and resume
```sh
$C ... --workspace ws2 run "What is the age of the person you named as oldest in your previous answer, plus 10? Reply with just the number."
#   → "55" (correct; carol is 45). A second `run` continues session `main` automatically.
$C ... --workspace ws2 --session fresh run "Did I ask you anything before this...?"   # → "No" (new isolated session)
$C ... --workspace ws2 --session main sessions branch alt     # fork a session
$C ... --workspace ws2 --session alt run "which two files did you read earlier...?"  # → "people.csv and notes.txt"
$C ... sessions          # lists: alt (from main), fresh, main
```
After a turn limit (exit 3), `continue` does nothing. A new `run "go on"` resumes the work.

### 6. Approvals with no TTY
- With stdin at EOF (`</dev/null`), a gated tool parks the run and exits **7**. The prompt ID is printed on stderr.
- **Answer later**: `echo y | $C continue`. Any other line is taken as a refusal and passed to the model as the reason: `✗ the person you are working for declined this call: do not create files today` (that run still exits 0).
- **Answer inline**: piping answers into `run` works too (`echo y | $C run "..."`).
- **Abandon**: `$C stop` → `stopped the run of 'main'`.
- **Pre-approve everything**: set `[[plugins]] name="approval"` to `config = { mode = "auto", ... }`. Writes and bash then run without asking (`/tmp/trial/corduroy.auto.toml`).
- **Pre-approve specific tools**: add them to the approval `allow` list, e.g. `allow = ["write", ...]`. Then `write` went through and `bash` still asked (exit 7).
- Valid modes, per an error message: `auto`, `approve`, `smart`, `chat`. Only the `auto` and `smart` behaviour can be inferred; `approve` and `chat` aren't explained anywhere.
- The filesystem sandbox applies even in `auto` mode. A write to `/tmp/ws3/c.txt` was refused with a helpful message ("paths are relative to the working directory ... use that path").

### 7. Failure behaviour (all exit non-zero except where noted)
| Scenario | Output | Exit |
|---|---|---|
| Endpoint unreachable (port 9999) | `the run failed: Network error: Could not connect to 127.0.0.1:9999 — check your network connection and try again.` (after 3 retries, logged as `model/retry`) | 1 |
| `doctor` with a bad endpoint | `✗ model main/local: the model failed: Network error ...` / `1 of the 3 parts tried is not working` | 1 |
| Context overflow | `the run failed: Context length exceeded: request (16569 tokens) exceeds the available context size (16384 tokens)` | 1 |
| Bad TOML | `corduroy: ...: agent file: TOML parse error at line 1, column 9 ... string values must be quoted` | 1 |
| Unknown TOML field | lists the valid fields (excellent) | 1 |
| Missing agent file | `corduroy: /nonexistent.toml: No such file or directory (os error 2)` | 1 |
| Missing workspace | `corduroy: No such file or directory (os error 2)` (no path named) | 1 |
| `--bogus` | `corduroy: unknown option --bogus` + usage | 1 |
| `--progress json` | `--progress takes stdout or stderr, not 'json'` | 1 |
| `--provider nosuch` | `'--provider nosuch' names no [providers.nosuch] entry: this agent has main` | 1 |
| Unknown subcommand `frobnicate` | bare usage line only | 1 |
| Bad model name (`model = "nonexistent-model"`, `--model nosuch`) | runs normally (llama.cpp ignores the model name) | 0 |
| Invalid approval mode | `check` reports it; `run` warns and **runs with no approval gate** | check 1 / run **0** |

### 8. Other harness concerns
- **Workspace**: `--workspace DIR`, with `--agent FILE` from anywhere. State goes in `DIR/.corduroy/` (log, cache, viewer).
- **Isolation**: separate workspaces run concurrently without trouble. In one workspace only one corduroy process can run at a time, even across different `--session`s. The second fails with `cannot lock .../log.jsonl: lock acquisition failed because the operation would block` (exit 1).
- **Limits** (agent TOML only): `max_turns` → exit 3; `max_seconds` (top-level key, which I guessed and which worked) → exit 4; `max_output_tokens` (named in `codes`, not tested); provider `timeout_seconds` (seen in the error's field list; the log shows a default `timeout_ms: 600000`); `max_tokens` (default request 4096). `[experimental] tool_seconds` sets a per-tool-call timeout.
- **Stopping a live run**: SIGINT gives `■ stopping` / `stopped`, `turn/end {status:"stopped"}`, exit 130 (clean). SIGTERM kills it with no `turn/end`, and `report` then shows the run as `unfinished`. `corduroy stop` from another process fails on the lock (see friction).
- **Live monitoring**: `.corduroy/log.jsonl` can be tailed directly while a run is in progress (it is appended as the run goes).
- **Cleanup**: no corduroy processes lingered after any run, kill or stop.

---

## Friction log

| # | Rating | Command | What happened (excerpt) | Expected |
|---|---|---|---|---|
| F1 | **blocker** (safety) | `--agent corduroy.yolo.toml run "Create f.txt ..."` with approval `mode = "yolo"` | stderr `! plugin approval did not start: ... unknown variant 'yolo'`; then it wrote `f.txt` and ran `bash` without asking; exit 0 | Refuse to run (exit 1) when a gate plugin fails to start. A gate must fail closed. |
| F2 | **major** | `$C --session stp stop` while that run is live (from another shell) | `corduroy: log .../log.jsonl: event log: cannot lock ... operation would block`, exit 1 | `stop` signals the running process. Read-only commands (`report`, `sessions`, `log`) should work during a run. |
| F3 | **major** | `$C --session c2 run ...` while session `c1` runs in the same workspace | same lock error, exit 1 | Per-session concurrency, or at least a clear message ("another corduroy run (pid N) is using this workspace"). |
| F4 | **major** | `$C --session park run "hello"` while `park` waits on an approval | re-prints the old approval question, exit 7; the prompt "hello" is **silently dropped** (not in the log) | An error ("session is waiting for an answer; use continue or stop"), or queue the prompt. |
| F5 | **major** | any automation | no `--json`/`--output-format`; the log format (`{"corduroy-log":3}` header, then a JSON *array* per line) is undocumented, so `json.loads(line).keys()` fails | `run --json` that prints a final `{status, answer, exit_code, tools_called, usage, session}` object, or a `report --json`. |
| F6 | **major** | `$C --help`, `$C help`, `$C -h` | one 600-char usage line on **stderr**, exit **1**; no description of any subcommand | Multi-line help on stdout, exit 0, one line per subcommand; `corduroy help run`. |
| F7 | **major** | `$C run --help` | treated `--help` as the prompt and sent it to the (absent) Ollama: `the run failed: Network error: Could not connect to localhost:11434` | Per-subcommand help. |
| F8 | **major** | policy for a single run | `max_turns`, `max_seconds`, approval mode and allow list exist only in TOML | `--max-turns`, `--max-seconds`, `--approve auto\|none\|TOOL,...` flags. |
| F9 | minor | `init` (no "openai-compatible" option) | `init [anthropic\|openai\|chatgpt\|ollama]`; local/compatible servers have to be guessed from the comment `*-compatible`, and the URL field name from an error | `init openai-compatible --base-url URL --model NAME`. |
| F10 | minor | `$C doctor` after the edits | `✗ secret openai (env): $OPENAI_API_KEY is not set` for a secret no provider references any more | Ignore or warn on unused secrets; `check` already passes. |
| F11 | minor | SIGTERM (`timeout 8 $C run ...`) | no `turn/end`; `report` shows `unfinished` | Handle SIGTERM like SIGINT (clean `stopped`, exit 143 or 130). |
| F12 | minor | `$C run -` (prompt from stdin) | prompt was literally `-`; the model wandered and overflowed the context | Accept `-` (or `--prompt-file`) to read the prompt, since long prompts on argv are awkward. |
| F13 | minor | `continue` after a turn limit (exit 3) | instantly re-prints `stopped: the turn limit was reached`, exit 3, does nothing | Resume, or say "nothing is waiting; use run". `codes` says "another `run` goes on", which is correct but easy to miss. |
| F14 | minor | `$C --session nosuch continue` | no output, exit 0 | "nothing to continue", non-zero. |
| F15 | minor | `$C sessions remove nosuch` | `removed 'nosuch' from the log`, exit 0 | "no session nosuch", non-zero. |
| F16 | minor | `--workspace /nonexistent/dir` | `corduroy: No such file or directory (os error 2)` | Name the path. |
| F17 | minor | `$C frobnicate`, `$C run` (no prompt) | bare usage, no "unknown command" / "run needs a PROMPT" | Say what is wrong, as `--bogus` does. |
| F18 | minor | `$C report` in ws2 (no `--agent`) | header `agent the default agent: no corduroy.toml here / model qwen3`, above a run that actually used `local` | Show the agent and model recorded with the run, not the current invocation's default. |
| F19 | minor | `$C report 0`, `report 99` | 0 acts like 1; 99 silently shows all; no error | Fine, but undocumented: the usage just says `report [N]`. |
| F20 | minor | approval modes | `approve` and `chat` are listed but never explained | One line each in the TOML comment. |
| F21 | minor | `inspect` gate (comment: "Asks you about destructive commands") | in `auto` mode, `bash rm -rf ./a.txt` ran without asking | Possibly by design (inside the workspace). Say what counts as destructive. |
| F22 | minor | `experiments` | refers to `docs/prototypes.md`, which isn't reachable from the CLI | Ship the text in `experiments`. |

---

## Accuracy (help text vs. behaviour)

- **`approval` comment**: "Asks you before any tool that changes something". This holds only while the plugin starts. With a bad config it silently doesn't ask (F1).
- **Usage** lists `stop` as a way to end a run, and `codes 7` says "`stop` ends it". That's true for a run *waiting* on approval. For a run that is *executing*, `stop` fails on the log lock (F2).
- **`codes` 1** says it covers "`check` finding a plugin that did not start". `run` finding the same failed plugin exits 0 (F1). It's consistent with the letter of the text but surprising.
- **`--help`** isn't in the usage, yet it's the conventional flag. It exits 1, and with `run` it becomes a prompt (F6, F7).
- **The `init` template** says the model is `gpt-5` via `secret = "openai"`. The field list from the error message also shows `api_key_env` and `headers`, which the template never mentions. Not wrong, just incomplete.
- **`report` header** describes the current default agent, not the agent that produced the run (F18).
- Everything else I checked did what the text said. `codes` 0/1/3/4/7/130 all matched observed behaviour. The `fs-write` grants and the protected log ("the agent file and the log are out of reach") were enforced: the model's attempt to read `log.jsonl` was refused.

---

## Recommendations (ranked)

1. **Fail closed when a gate plugin doesn't start.** Exit 1 before calling the model.
2. **Add a machine-readable result**: `run --json`, or `--result-file PATH`, writing `{status, exit_code, answer, session, tools:[{name,input,ok}], gates:[{tool,verdict,answer}], usage, log_range}`. Document the log format in `log --help` (or add `log --jsonl` that prints flat events).
3. **Make `stop` work on a live run and let read-only commands run concurrently.** Use a pidfile or signal for `stop` and shared or read-only locking for `report`/`sessions`/`log`. Better still, lock per session so parallel sessions can share a workspace.
4. **Add CLI flags for per-run policy**: `--max-turns`, `--max-seconds`, `--approve auto|smart|none`, `--allow TOOL,...`, `--deny TOOL,...`, and `--non-interactive` (deny or park when no TTY, explicitly).
5. **Add real help**: `corduroy help [CMD]` and `CMD --help`, on stdout, exit 0. Never treat a leading `--flag` after `run` as the prompt.
6. **Add `init openai-compatible --base-url URL --model NAME`**, and leave secret stanzas out when there is no key.
7. **Reject new prompts for a session that is waiting** (F4) instead of dropping them; non-zero exit for `continue`/`sessions remove` on nothing (F14, F15).
8. **Handle SIGTERM gracefully** (write `turn/end` status `stopped`).
9. **Accept the prompt from stdin or a file** (`run -`, `--prompt-file`), with approval answers via a separate fd or file (`--answers FILE`).
10. Small fixes: name the path in "No such file" errors, say "unknown command X", and show the recorded agent and model in `report`.

---

## How the small model behaved (model vs. harness)

The local model served behind llama.cpp's `local` name (the `ps` listing shows a 1.7B Q4 GGUF). Each request took 2–17 s with ~2.7k prompt tokens: the system prompt plus 22 tool schemas cost about 2.7k of the 16k context before the task even starts. Observed behaviour:

- **Mostly competent on small tasks.** It got `hello.txt` right on the first call, answered the CSV/notes question correctly, did the arithmetic follow-up right ("55"), and recalled the earlier conversation correctly in the branched session.
- **Path mistakes (model)**: it used absolute or invented paths (`/tmp/ws3/c.txt`, `/one.txt`, `/two.txt`). The harness refused them with clear corrective messages, and the model retried with relative paths. The harness handled this well.
- **Unrequested side effects (model)**: asked to "write a 300-word story", it wrote `story.txt` into the workspace and ran `wc -w` on it. That was allowed because the session was in `auto` mode.
- **Transcription error (model)**: after running `ls -la` correctly, its summary merged the `..` and `.corduroy` lines into one wrong line.
- **Context overflow (model plus a harness quirk)**: given the prompt `-` (F12), it explored the workspace, read the 948-line viewer `app.js`, and overflowed the 16k context. The harness reported it cleanly (exit 1, `turn/end failed` with reason). The real root cause is the harness taking `-` literally, combined with heavy prompt overhead on a 16k model. The `compact` plugin didn't prevent the overflow, apparently because one oversized tool result crossed the limit within a single step.
- **Tool choice quirks (model)**: it used `find` before `read` on known filenames, `todo_read` on a trivial question, and a case-sensitive `grep "deadline"` that missed `Deadline`. These were harmless and it recovered.
- **Model name ignored (server)**: `model = "nonexistent-model"` still worked because llama.cpp serves whatever model is loaded. That's not a corduroy fault, though `doctor` can't catch a mistyped model name against such servers.

**Attribution:** none of the run failures I saw were caused by the harness misbehaving with the model. The network, context and limit errors were all reported accurately. The problems that matter for a calling harness (F1–F8) are in the CLI and runtime design, not the model.
