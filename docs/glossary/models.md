# Glossary: models and providers

Part of the [glossary](../../GLOSSARY.md). The words for asking a model and for what comes
back. *Model* and *provider* are in the [top-level
file](../../GLOSSARY.md#what-plugins-contribute).

## Asking

### model request

The one description of a model call, in the core: a `ModelRequest` (the model, the system
prompt, the conversation as messages, the tools offered) and a `ModelReply` (a message,
what the request cost, why the model stopped). The loop and a plugin fill in the same one.
Only the loop offers tools.

*Request* alone usually means this. It is also said of five other things:

- a [request to the plugin tree](plugins.md#request-to-the-plugin-tree): a change queued
  for it;
- a [request to a gate](gates.md#request-to-a-gate): the JSON a gate is handed;
- an HTTP request an add-on makes through the `http` capability;
- what a workspace's agent file or a package asks for
  ([request](command.md#request-of-a-workspace-or-a-package));
- what the person asked for in a turn.

### provider and model (the two traits)

Two ways of asking over the one description, and one registry, the core's `Models`.

| Trait | Where | Asked by | How |
| --- | --- | --- | --- |
| `Provider` | the loop's crate; made an entry of `Models` by `as_model` | the loop, looked up on every request | asynchronously, streaming |
| `Model` | the core, registered in `Models` | an add-on through the `llm` capability, an extension, and the loop | called and waited for |

A `provider` plugin registers its provider in `Models`, where one entry answers for every
model of that provider. The loop finds a provider it made an entry of again
(`Model::native`, `provider::asked`) and asks it asynchronously; any other entry it asks on
a thread of its own. So the model the loop asks is one an extension can ask.

### model name

`<provider>/<model>`: the provider's name in the agent file, then the provider's own name
for the model, divided at the first `/`. It is how a plugin and a grant name a model. What
a provider itself receives is its own name for the model alone, as in the agent file's
`model` key.

### provider kind

The protocol a `[providers.<name>]` entry speaks: `anthropic`, `openai`, `ollama`,
`anthropic-compatible` or `openai-compatible`. Any other name the provider library knows
works today as well, as *shorthand*.

- **Decided, not built:** those five are the kinds that are promised, and shorthand is
  marked as outside the promise.

### gateway

A service that serves many vendors' models at one address, with one key: OpenRouter, Kilo,
Vercel's. To the agent file it is one provider, almost always of the kind
`openai-compatible`. Not a [gate](gates.md), which judges what an agent is about to do.

### completion

One question to a model through the `llm` capability: content goes in, an answer comes
back, and the model is offered no tools. It is recorded as `llm/request` and `llm/response`
with what it cost. Work that needs tools is a [session](../../GLOSSARY.md#sessions-and-runs), never
a loop inside a plugin.

- In the world, `completion` is the record that holds the request, and a `turn` there is
  one of its messages.

### scripted provider

`ScriptedProvider`: a provider that answers with the messages it was given, in order. It is
how tests drive the real loop with no network and no model. It is in a crate of its own,
`corduroy-scripted`.

### oi-kit

The set of crates Goose is built from, used here for the HTTP side of model providers and
nowhere else. Its types stop at `corduroy-providers`, the only crate that sees them.

## What comes back

### usage

What one model request cost, as far as the provider says (`Usage`): tokens read, tokens
written, those read from and written to a cache, those spent on reasoning. A count that is
absent means the provider did not say, and zero means it said none. Recorded as a `usage`
event.

- *Cost* in the code today means these counts. A cost in money is **planned**.

### stop reason

Why a model stopped writing, where its provider says (`StopReason`): `finished`, `limit`
(cut off at the most it may write), `tool_calls` or `refused`. Recorded as `stop` on the
`usage` event.

- **Not** a run being [stopped](runs.md#stop). `Session::stopped()` returns a
  stop reason.

### retry

A model request made again after an *attempt* at it failed. It is made by one layer only and
told to the harness, which records it as `model/retry` with who retried (`by`): `client` for
the HTTP client beneath the provider, `provider` for the provider's own policy, and anything
else that asks again names itself.

- **Not** a [restart](runs.md#restart-of-a-run).

## What a model holds and is shown

### model description

What a model says about itself (`ModelInfo`): the kinds of content it takes and returns,
whether it can be offered tools, how much it holds, how much it may write. Every field may
be unknown. A provider fills in what it knows, and the agent file states or corrects it
(`[providers.<name>.models.<model>]`).

### context (of a model)

How many tokens a model holds at once (`context_tokens`). A request that is more than that
fails with the kind `context-overflow`.

- **Not** a plugin's [`Context`](plugins.md#context).

### token (of a model)

The unit a model's context and usage are counted in. Wherever the harness has to estimate a
size it takes three bytes of text for a token, since only the model's own tokenizer knows
the real count.

- **Not** the page's admission [token](front-ends.md#token-the-pages), nor a sign-in's
  access token or an MCP server's bearer token, which are
  [credentials](secrets.md#credential).

### shown

What a model was shown besides the messages: a system prompt, or a set of tool
declarations. Each distinct one is recorded once for a log as `model/shown`, under a hash
that the `model/request` events that carried it name.

## While it answers

### piece

A fragment of an answer told while the model is still writing it (`Piece`): more text, more
thinking, more of a tool call, or what the request has cost so far. A provider *tells*
pieces through `Reports::piece`. Pieces are a preview: the reply still comes whole.

- **Not** the numbered pieces a long keyring value is kept as.

### live channel

Where pieces go: to whoever *watches* a session (`Harness::watch`, `Outside::watch`). What
is on it is not an event and is never recorded. Nothing is rebuilt from it and nothing may
act on it. A watcher that reads too slowly loses the oldest pieces and is told so. A
tool call's [progress reports](tools.md#progress-report) go there too, where the host takes
them (a prototype, X33).

### checkpoint

A `model/progress` event: what the model has written since the checkpoint before,
committed at a coarse grain (every five seconds by default) while a reply is under way, so
a log read after a crash shows how far the answer got. A request that ends without an
answer leaves what it had written once, whole, as `model/partial`. Neither is part of the
conversation, and nothing in them is run. A tool call's reports are checkpointed the same
way, as `tool/progress` (a prototype, X33).

- **Not** *progress* at the terminal, which is every line the command writes that is not
  the agent's answer: see [progress](command.md#answer-and-progress).
