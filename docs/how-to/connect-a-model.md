# Connect a model

The loop asks the provider named by `provider` for the model named by `model`. Both are set
in the [agent file](../reference/agent-file.md); every provider is a `[providers.<name>]`
entry.

## Anthropic or OpenAI

```toml
provider = "main"
model = "claude-sonnet-5-5"

[providers.main]
kind = "anthropic"        # reads ANTHROPIC_API_KEY; "openai" reads OPENAI_API_KEY
```

To read the key from another variable, add `api_key_env = "MY_KEY"`.

## Keep the key in your keyring

A key in an environment variable is plain text that every program you start can read. Your
operating system's keyring keeps it encrypted behind your login. The provider names a
secret, and the secret says it is kept there:

```toml
[providers.main]
kind = "anthropic"
secret = "anthropic"

[secrets.anthropic]
kind = "keyring"         # may be left out: the keyring is where a secret is kept
```

Put the key in once. It is not shown as you type or paste it:

```bash
corduroy secrets set anthropic
```

Or copy it from the variable it is in now, and then take the variable out of your shell's
start-up file:

```bash
printenv ANTHROPIC_API_KEY | corduroy secrets set anthropic
```

`corduroy init` writes an agent this way wherever the machine has a keyring, and tells you
this command. Then see that it works:

```bash
corduroy secrets          # is each key there?
```

```bash
corduroy doctor           # does the model answer with it?
```

The item is yours, not the workspace's: every agent file of yours with a
`[secrets.anthropic]` of this kind reads it. `corduroy secrets remove anthropic` takes it
out. On a machine without a keyring (a server, a container) there is nothing to fall back
to: use `env` there, below.

On macOS the copy of `corduroy` that put an item in the Keychain reads it without being
asked. Another copy (a build you made again after changing the code) may be asked whether
it may use the item; "Always Allow" then holds for that copy.

## Name a secret read from the environment

A provider can take its key from any `[secrets.<name>]` entry. The value is then read for
every request, not once at the start, so a key that is replaced while the agent runs is the
one sent:

```toml
[providers.main]
kind = "openai"
secret = "openai-key"

[secrets.openai-key]
env = "MY_OPENAI_KEY"
```

## A ChatGPT plan instead of an API key

OpenAI lets a tool use your ChatGPT plan for its requests, once you sign in and allow it.
The provider is the ordinary `openai` one; its secret is a sign-in:

```toml
provider = "main"
model = "gpt-6-luna"      # a model your plan has

[providers.main]
kind = "openai"
secret = "chatgpt"

[secrets.chatgpt]
kind = "chatgpt"          # the sign-in is kept in your keyring
```

`corduroy init chatgpt` writes the whole agent this way. Sign in once, in the browser:

```bash
corduroy login
```

After that the agent runs as with a key. The token is renewed as it runs out; `corduroy
logout` revokes the sign-in. Usage counts against your plan, alongside every other tool you
use it from; see and limit it at <https://chatgpt.com/settings/usage>. A request the plan
does not cover fails the run with OpenAI's reason, followed by what you can do about it
(the usage page, or `corduroy login` again): nothing falls back to another way of paying. Do not set `max_tokens` on this provider: a plan-paid request is refused a limit.

The tokens are in your keyring and no file holds them. `corduroy secrets` says who is
signed in, where the sign-in is kept and how long its token is good for. If you signed in
with an earlier build, the sign-in is still in `~/.config/corduroy/chatgpt/chatgpt.json`:
run `corduroy login` once more, and it is moved into the keyring without the browser.

On a machine without a keyring (a server, a container) the sign-in has to be kept in a
file, and the entry has to say so: add `keep = "file"`. It is then in
`~/.config/corduroy/chatgpt/chatgpt.json`, readable by you alone. For a machine with no
browser either, sign in on one that has, with `keep = "file"`, then copy that file over a
secure channel to the same place there.

`examples/chatgpt-plan/corduroy.toml` is the default agent set up this way.

## Ollama

```toml
provider = "main"
model = "qwen3"

[providers.main]
kind = "ollama"           # http://localhost:11434 unless base_url says otherwise
```

This is also what `corduroy` asks when a workspace has no agent file: the default agent
reads no key, so a model served on this machine is the one it can ask. It says so before a
run. For any other model, `corduroy init anthropic` (or `openai`, `chatgpt`) writes the
agent file.

## Any OpenAI- or Anthropic-compatible endpoint

```toml
[providers.main]
kind = "openai-compatible"                    # or "anthropic-compatible"
base_url = "https://llm.example.com/v1/chat/completions"
api_key_env = "EXAMPLE_API_KEY"
headers = { "x-team" = "research" }           # sent with every request
```

Other providers oi-kit knows can be named directly as the `kind`.

## A small model on this machine, with no key

```bash
scripts/local-model.sh start
```

This builds llama.cpp's server and downloads LFM3 1.7B (both pinned by SHA-256, about four
minutes the first time) and serves it on `127.0.0.1:8080`. Then:

```toml
[providers.main]
kind = "openai-compatible"
base_url = "http://127.0.0.1:8080/v1/chat/completions"
timeout_seconds = 300
```

The server answers to any model name. `scripts/local-model.sh stop` stops it.

The script knows a few other small models by name (`scripts/local-model.sh models`):
`CORDUROY_LOCAL_MODEL=qwen3-1.7b scripts/local-model.sh start` serves that one instead.

### On a Mac with Apple Silicon: MLX

The script can serve the same models with Apple's MLX in place of llama.cpp (which on a Mac
already uses the GPU, through Metal):

```bash
CORDUROY_LOCAL_MODEL_ENGINE=mlx CORDUROY_LOCAL_MODEL=qwen3-1.7b scripts/local-model.sh start
```

The first start installs mlx-lm into a virtual environment of its own under
`~/.cache/corduroy/local-model` and downloads the model's MLX conversion, at the
quantization of its GGUF. It needs Python 3.10 or later: macOS's own `python3` is 3.9, so
`brew install python@3.12` first, or name one with `CORDUROY_LOCAL_MODEL_PYTHON`. Nothing in
the agent file changes: the address, the model name `local` and `context_tokens` are the
same. `CORDUROY_LOCAL_MODEL_ENGINE=mlx scripts/local-model.sh models` lists what it serves:
every model above but LFM3, which no mlx-lm release loads yet. Without a model named, MLX
serves `minicpm5-2b`. `scripts/local-model.sh serving` says `qwen3-1.7b (mlx)` while it
does; `stop` is the same for both.

Each model samples as its makers recommend on both engines, penalties included, so a
difference between them is the engine's.

### On a Mac: LM Studio

LM Studio also runs MLX models, and serves them the same way. Load the model under the name
`local` with the context the agent file states, then point `base_url` at its port:

```bash
lms server start --port 1234
```

```bash
lms load <model> --identifier local --context-length 16384
```

```toml
base_url = "http://127.0.0.1:1234/v1/chat/completions"
```

LM Studio samples with its own settings for the model, not the script's.

### Compare them

The bench runs the same tasks against each and times them
([model-bench](../../scripts/model-bench/README.md)); give each engine a run of its own:

```bash
scripts/model-bench/local.sh run qwen3-1.7b,minicpm5-2b llama-run tier=1,4
```

```bash
scripts/model-bench/local.sh run qwen3-1.7b,minicpm5-2b mlx-run tier=1,4 engine=mlx
```

`.bench-runs/<run>/summary.md` holds each run's pass rates and hours. For LM Studio, run
`bench.py` by hand with `--url http://127.0.0.1:1234/v1/chat/completions --label <name>`
(see the bench's "One model, by hand").

A model served on this machine reports nothing about itself. State what it holds, under the
name you gave as `model`, so that `compact` condenses a long conversation before the context
fills (it starts at three quarters of it):

```toml
[providers.main.models.local]
context_tokens = 16384
```

[`examples/local-model/corduroy.toml`](../../examples/local-model/corduroy.toml) is a whole
agent set up this way.

A model of a billion parameters or two is led astray by a long list of tools: asked to
change one file, it may list skills or search its own history first.
[`examples/local-model-lean/corduroy.toml`](../../examples/local-model-lean/corduroy.toml)
is the same agent with the file tools and search alone; start there with a small model and
add entries back as it shows it can use them. It also turns on the
[`nudges` extension](../reference/agent-file.md#extensionsname), which asks once more for an
answer that came back empty and stops a tool call being repeated when its result does not
change.

[`examples/small-model/corduroy.toml`](../../examples/small-model/corduroy.toml) is that
lean agent with the prototypes meant for a small model switched on (a tool call given up
on after a time, a wrong input refused with why, old tool results sent as stubs, tools
described in a sentence, a cut-off answer asked to go on), and
[`examples/haiku/corduroy.toml`](../../examples/haiku/corduroy.toml) is the same for a
small hosted model. Each switch is a key of the file's
[`[experimental]`](../reference/agent-file.md#experimental) table and is promised to
nobody: `corduroy experiments` lists them, and [Trials](../trials.md) says how to try each
with and without, and what to look at.

## Tune the answers

```toml
[providers.main]
kind = "anthropic"
max_tokens = 16000        # the most one answer may take
temperature = 0.2
thinking = "medium"       # off, low, medium, high or max, for a model that can think
timeout_seconds = 120
streaming = true
```

## Keep several and switch

Define as many providers as you like and pick one per run without editing the file:

```toml
provider = "cloud"
model = "claude-sonnet-5-5"

[providers.cloud]
kind = "anthropic"

[providers.local]
kind = "ollama"
```

```bash
corduroy --provider local --model qwen3 run "summarise README.md"
```

One file with both is easier to keep right than a file for each: what you turn on (an
add-on, the page) is then turned on whichever model you ask. `provider` and `model` at the
top are what a plain `corduroy` asks; `--provider` and `--model` ask another for that one
command, and the two go together, since each provider has its own names for its models.
A ChatGPT plan beside an API key is two such entries:

```toml
provider = "main"
model = "claude-sonnet-5-5"

[providers.main]
kind = "anthropic"
secret = "anthropic"

[providers.plan]
kind = "openai"
secret = "chatgpt"

[secrets.anthropic]

[secrets.chatgpt]
kind = "chatgpt"
```

```bash
corduroy --provider plan --model gpt-6-luna
```

Two things stay as the file says whichever you ask. Add-ons that ask a model of their own
(`summarize`, `compact`, `review`) ask the one their entry names. And nothing changes over
by itself: when a provider refuses (a plan's limit is reached, say) the run fails and says
so, and asking the other is yours to do. `corduroy check` says which file was read and
which model it asks.

## Let add-ons ask a model

Add-ons such as `summarize` and `compact` ask a model of their own through the `llm`
capability. An add-on names a model as `<provider>/<model>`: the provider's name in the agent
file, then the provider's own name for the model. Its `llm` grant is the one list of the
models it may ask, written the same way:

```toml
[providers.main]
kind = "anthropic"

[[add-ons]]
name = "summarize"
path = "summarize.wasm"
config = { model = "main/claude-haiku-5-5" }
grants = { fs-read = ["{workspace}", "{workspace}/*"], llm = "main/claude-haiku-5-5" }
```

A grant is a pattern, so `llm = "main/*"` is every model of that provider, and
`llm = { allow = "main/*", deny = "main/claude-opus-*" }` all of them but some.

Using a smaller model here than the main one saves the main model's context and cost.

The same way, the `review` add-on can have a model from another provider check the main
model's work: see [Have a second model review the work](review-with-a-second-model.md).

## Check it

```bash
corduroy check
```

The first line names the model and provider. `check` does not call the model; a wrong key
shows up on the first `run`, as `the run failed: …`.
