# Raw evidence for the trial run of 28 November 2026

What [`../local-model-trial-2026-11-28.md`](../local-model-trial-2026-11-28.md) is written from.

- `progress.log`: the driver's timings and per-test results, in the order the models ran.
- `<model>/eval.log`: nextest's output for that model's four evals.
- `<model>/<test>/log.jsonl`: the event log of that run's workspace (`sum`, `fix`,
  `summarize`, `memory`; `memory` holds both of its sessions), and the workspace's own
  `.py` and `.txt` files as the run left them.

The workspaces were named by process id, not model; the model of each is the one whose
turn it was in the sweep, in this order: lfm3-1.7b, qwen3-0.6b, qwen3-1.7b, qwen3.5-0.8b,
qwen3.5-2b, minicpm5-1b, minicpm5-2b. One run of each test per model; the first sweep, made
before the `--progress stdout` fix, was discarded and is not here.
