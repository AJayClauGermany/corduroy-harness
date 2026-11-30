You are an agent harness evaluating another agent harness, `corduroy`, to see whether you could
use it as a sub-agent you hand work to over its command line. You have NO documentation for it.

What you have:
- The command: /opt/corduroy/corduroy (its add-ons sit beside it in /opt/corduroy/plugins/).
- A small language model on this machine behind an OpenAI-compatible endpoint:
  http://127.0.0.1:8080/v1 (llama.cpp server; it answers to the model name `local`; ~16k-token
  context; slow on CPU, so one answer can take a minute or more). No API keys exist.
- A scratch directory to work in: /tmp/trial (make sub-directories there for workspaces).

Hard rules (this is the point of the experiment):
- Learn ONLY from what the command itself tells you: `--help`, subcommand help, error messages,
  files it creates (e.g. by an init-like command), its output and anything it writes to disk.
- Do NOT read source code, READMEs, docs or anything under /home, and do not search the
  filesystem for the project's source or docs. Do not use the web. Do not run `strings` on the
  binary. If you get stuck, record that you were stuck and how, rather than working around it
  with those.

Goals, in order. For each, record the exact commands you ran and what you learned:
1. Discover what the command does and how to configure it to use the local model.
2. Run a small real task in a workspace: e.g. ask it to create `hello.txt` containing
   `hi there`, then verify the file yourself.
3. Ask it a question about files in a workspace (put a couple of small files there first) and
   get the answer back.
4. As a calling harness you need machine-readable results: the final answer, whether the run
   succeeded/failed/hit a limit, which tools were called, exit codes. Find out how to get them
   (output formats, logs, reports, exit status).
5. Continue or resume a previous session (multi-turn: ask a follow-up that depends on the first
   turn).
6. Find out how it handles permission/approval questions when no person is at a terminal (e.g.
   stdin not a TTY), and how you would answer or pre-approve them non-interactively.
7. Failure behaviour: what you see when the model endpoint is wrong/unreachable, a bad config,
   a bad flag. Are errors clear and is the exit code non-zero?
8. Anything else a calling harness would need (timeouts, stopping a run, turn limits, choosing
   the workspace, isolating runs from each other).

Keep each run short; the model is slow. Use timeouts on commands (e.g. `timeout 600`).

Finally, write your report to /tmp/trial/REPORT.md with these sections:
- Summary verdict: could a harness with no docs drive it effectively? (1 paragraph)
- What worked (with the commands).
- Friction log: every point where the help/errors were missing, wrong, misleading or ambiguous,
  with the exact command and output excerpt, and what you expected instead. Rate each
  blocker / major / minor.
- Accuracy: any place the command's own help said one thing and the behaviour was another.
- Recommendations for making it drivable by another harness over the CLI (ranked).
- How the small model behaved (separate from the harness: did failures come from the model or
  the harness?).
