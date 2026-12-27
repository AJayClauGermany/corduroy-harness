# Use a model gateway

A gateway (OpenRouter, Kilo, OpenCode Zen, Vercel, Cloudflare and others) serves many
vendors' models at one address, with one key. Nearly all of them speak OpenAI's chat
completions, so the ordinary `openai-compatible` kind reaches them: an address, a key and a
model's name are enough. A few want one thing more, which the tables below say.

## Set one up

```bash
corduroy init --url https://openrouter.ai/api/v1 --model z-ai/glm-5.3 --context 200000 --key keyring
```

This writes `corduroy.toml` with the model named everywhere the agent asks one. Put the key
in your keyring, then see that the model answers:

```bash
corduroy secrets set main
```

```bash
corduroy doctor
```

Then add a [`max_tokens`](#before-you-spend-anything) to `[providers.main]`. To have several
gateways in one file and pick one for each run, start from
[`examples/gateways/corduroy.toml`](../../examples/gateways/corduroy.toml), which has an
entry for each of the first table.

## Gateways

| Gateway | `base_url` | A model's name | Beyond the address and the key |
| --- | --- | --- | --- |
| [OpenRouter](https://openrouter.ai/docs) | `https://openrouter.ai/api/v1` | `z-ai/glm-5.3` | Nothing. Set `max_tokens` on a small balance. |
| [Kilo](https://kilo.ai/docs/gateway) | `https://ai-gateway.kilo.ai/api/v1` | `kilo-auto/efficient` | Nothing. `kilo-auto/free` answers without a key: leave `secret` out. |
| [Ollama Cloud](https://docs.ollama.com/api/openai-compatibility) | `https://ollama.com/v1` | `gpt-oss:120b` | Nothing. |
| [OpenCode Go](https://opencode.ai/docs/console/go/) | `https://opencode.ai/inference/go/openai/v1` | `glm-5.3` | **Two headers**: [below](#opencode-go). |
| [OpenCode Zen](https://opencode.ai/docs/zen) | `https://opencode.ai/inference/openai/v1` | `glm-5.3` | **An entry for each protocol**: [below](#opencode-zen). |
| [Vercel AI Gateway](https://vercel.com/docs/ai-gateway) | `https://ai-gateway.vercel.sh/v1` | `zai/glm-5.3` | A `system` prompt in the agent file, which `init` writes: without one the request is refused. |
| [Cloudflare AI Gateway](https://developers.cloudflare.com/ai-gateway/usage/rest-api/) | `https://api.cloudflare.com/client/v4/accounts/<account id>/ai/v1` | `openai/gpt-6.2-sol` | **A header** for Workers AI models: [below](#cloudflare). |

## Vendors with an endpoint of their own

The same kind, with that vendor's key:

| Vendor | `base_url` |
| --- | --- |
| Cerebras | `https://api.cerebras.ai/v1` |
| DeepSeek | `https://api.deepseek.com/v1` |
| Fireworks | `https://api.fireworks.ai/inference/v1` |
| Gemini | `https://generativelanguage.googleapis.com/v1beta/openai/chat/completions` (the whole path: see [the address](#the-address)) |
| Groq | `https://api.groq.com/openai/v1` |
| Hugging Face | `https://router.huggingface.co/v1` |
| Mistral | `https://api.mistral.ai/v1` |
| Moonshot (Kimi) | `https://api.moonshot.ai/v1` |
| Together | `https://api.together.xyz/v1` |
| xAI | `https://api.x.ai/v1` |
| Z.ai (GLM) | `https://api.z.ai/api/paas/v4` |

**How far this was tried** (27 December 2026): a request from `corduroy` reached every address
on this page and was refused only for its made-up key (Cloudflare's with a made-up account).
Kilo's free model also did a task with a tool call. No paid model was asked. `corduroy doctor`
tells you about yours.

## What each one needs

### OpenCode Go

Go refuses a request that has no `x-opencode-session`, and [asks
clients](https://opencode.ai/docs/console/go/#where-can-i-use-it) to send one that stays the
same through a conversation, and to name themselves:

```toml
[providers.go]
kind = "openai-compatible"
base_url = "https://opencode.ai/inference/go/openai/v1"
secret = "opencode"
max_tokens = 16000
session_header = "x-opencode-session"
headers = { "user-agent" = "corduroy/0.1" }
```

[`session_header`](../reference/agent-file.md#providersname) sends the id of the session each
request is made for, so each conversation has its own. A session you do not name gets an id
that is unique; one you name (`--session refactor`) is sent under that name, which another
workspace may use too. `corduroy init` does not write these two lines; add them after it.

### OpenCode Zen

Zen lists [one protocol for each model](https://opencode.ai/docs/zen#endpoints), so use the
entry that fits the model. All three take the same key:

| Models | `kind` | `base_url` |
| --- | --- | --- |
| Open models (GLM, Kimi, DeepSeek, MiniMax) | `openai-compatible` | `https://opencode.ai/inference/openai/v1` |
| GPT, Grok | `openai-compatible` | `https://opencode.ai/inference/openai/v1/responses` |
| Claude, some Qwen | `anthropic-compatible` | `https://opencode.ai/inference/anthropic` |

Gemini models are served there in Google's own protocol, which corduroy does not speak.
Zen's free models answer only OpenCode itself.

### Cloudflare

The key is a Cloudflare API token with the *Workers AI Read* permission, or *AI Gateway Run*
when the request names a gateway. A Workers AI model (`@cf/…`) needs the gateway named too:

```toml
[providers.cloudflare]
kind = "openai-compatible"
base_url = "https://api.cloudflare.com/client/v4/accounts/YOUR_ACCOUNT_ID/ai/v1"
secret = "cloudflare"
headers = { "cf-aig-gateway-id" = "default" }
```

Other vendors' models are paid from credits loaded into the Cloudflare account. The older
address, `gateway.ai.cloudflare.com/…/compat`, is deprecated for this.

## Before you spend anything

- **Set `max_tokens`.** Left out, it is what the model may write if its name is known (over
  100,000 for some), else a quarter of its `context_tokens`, else 4096. OpenRouter works out
  a request's cost from it beforehand and [refuses one your balance would not
  cover](https://openrouter.ai/docs/api-reference/limits) (402); 4096 may cut off a model
  that thinks first. 8000 to 16000 suits most work.
- **State `context_tokens`** for the model, under
  [`[providers.<name>.models."<model>"]`](../reference/agent-file.md#providersnamemodelsmodel).
  A long conversation is then summarised in time, and a figure below the model's own keeps
  each request cheaper.
- **Mind the add-ons.** `compact`, `summarize` and `review` ask the model their own entry
  names, whatever `--provider` says, and spend there.
- **Compare prices.** Two gateways may charge differently for one model.
- **Free models may learn from what you send.** Keep private code away from them unless the
  gateway says otherwise.

## Where they differ from OpenAI

### The address

A `base_url` that ends in a version (`/v1`, `/v4`) has `/chat/completions` added; one that
ends in `/chat/completions` or `/responses` is used as it is; any other has
`/v1/chat/completions` added. So give the whole path where the version is not last, as with
Gemini.

Where the address is exactly `https://<host>/v1`, as Vercel's is, o-series, GPT-5 and GPT-6 models are
asked through the Responses API at `/v1/responses`.

### Thinking

Leave `thinking` out at first: the model then does as it does by default. Setting `low` or
more changes three things in a chat-completions request: it adds `reasoning_effort`, sends
the limit as `max_completion_tokens`, and sends the system prompt with the role `developer`.
OpenAI's models take all three. An endpoint that refuses one, or a model that begins to
ignore its instructions, is a reason to take the setting out. `max` may be sent as `high`,
and `off` sends nothing, so a model that thinks by default still does.

### Thinking kept between tool calls

What a model thought goes back to it with the results of its tools, as `reasoning_content`.
The signed or encrypted form some gateways give beside it (`reasoning_details`) does not. A
model that insists on its signature, as Gemini 3 has been [reported
to](https://discuss.ai.google.dev/t/gemini-3-thought-signature-is-not-valid-cant-do-multi-turn-tool-calling/119360),
may refuse the request after its first tool call. Use another model there.

### Names oi-kit knows

Some of these also work as a `kind` of their own (`groq`, `ollama_cloud`,
`vercel_ai_gateway`). Prefer `openai-compatible`: those names take no `secret`, so the key
has to be in the environment, and they are [outside what is
promised](../glossary/models.md#provider-kind).
