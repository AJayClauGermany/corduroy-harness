You are an agent harness deciding whether you could hand work to another agent harness,
`corduroy`, over its command line. You have NO documentation for it.

What you have:
- The command: /opt/corduroy/corduroy (its add-ons sit beside it in /opt/corduroy/plugins/).
- A small language model on this machine behind an OpenAI-compatible endpoint:
  http://127.0.0.1:8080/v1 (llama.cpp; it answers to the model name `local`; ~16k-token
  context; slow on CPU, one answer can take a minute).
- A scratch directory: /tmp/trial2 (make workspaces under it).

Hard rules: learn ONLY from what the command itself tells you (its help, errors, the files it
writes, its output). Do NOT read source, READMEs or docs, nothing under /home or /tmp/trial
(an earlier, unrelated attempt), no filesystem searches for the project, no web, no
`strings`. If you are stuck, record it.

Be quick: aim for at most ~20 commands. Goals:
1. Set it up for the local model, with as few edits as you can.
2. Have it create `hello.txt` containing `hi there` with nobody at a terminal, answering
   its approval question non-interactively, and verify the file.
3. Get the final answer, how the run ended, and which tools were called, as a program would.
4. While one corduroy is running in a workspace, see what you can still do from another
   process (read what it is doing, stop it).

Throughout, note every place where what the command told you was WRONG (behaviour differed
from what its help or messages said), and every place where it was not enough to go on.

Write /tmp/trial2/REPORT.md: a verdict paragraph; the commands that worked; "Inaccurate"
(help said X, behaviour was Y, with excerpts); "Not enough" (what you had to guess); and
ranked recommendations.
