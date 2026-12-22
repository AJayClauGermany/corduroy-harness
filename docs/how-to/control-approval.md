# Decide what runs without asking

Two shipped gates guard every tool call in the default agent: `approval` (permission modes)
and `inspect` (dangerous commands, credentials, repetition). When several gates answer, the
strictest wins: deny over ask over allow.

## Pick a mode

```toml
[[add-ons]]
name = "approval"
path = "approval.wasm"
config = { mode = "smart" }
```

| `mode` | Read-only tools | Tools that change things |
| --- | --- | --- |
| `auto` | run | run |
| `smart` (default) | run | ask you |
| `approve` | ask you | ask you |
| `chat` | refused | refused: the agent only talks |

What is read-only is each tool's own word (`corduroy check` marks them). In the default
agent `read`, `tree`, `grep` and `find` are, so the agent looks around without asking;
`bash` is not, whatever the command, and neither is `web_fetch`, which changes nothing here
but sends an address out.

## Always allow, or never allow, particular tools

```toml
config = { mode = "smart", allow = ["todo_write", "memory_save"], deny = ["bash"] }
```

Names are exact tool names, the ones the model is offered (`corduroy check` lists them): a
bare name the [`[tools]`](../reference/agent-file.md#tools) table gives, or a full one,
`<add-on>__<tool>` or `<server>__<tool>`. Take a line out of `[tools]` and a list that names
its bare name names nothing. A tool of an add-on you have turned off may stay on `allow`.
`deny` wins over `allow`, and both win over the mode. To have pages fetched without a
question each time, allow `web_fetch`, and consider keeping its `http` grant to the host
names you mean ([fetch](../reference/shipped-add-ons.md#fetch)).

## Run unattended

For a run nobody will answer (CI, a script, a disposable sandbox) use `auto`:

```toml
config = { mode = "auto" }
```

`auto` lets `bash` run anything in the shell kernel, which is not a sandbox. Keep the
add-ons' `fs-*` grants narrow, and run in a workspace you can throw away. `inspect` still
asks about destructive commands; with nobody to answer, the run waits (below).

## Ask about more, or refuse more

`inspect` takes extra substrings to look for in a call's input:

```toml
[[add-ons]]
name = "inspect"
path = "inspect.wasm"
config = { ask = ["kubectl delete", "DROP TABLE"], deny = ["terraform destroy"], max_repeats = 3 }
```

For anything more particular, [write a gate](write-a-gate.md).

## Answer later

A question is put at the terminal and, where the agent has a `page` extension turned on, on
[its page](watch-a-run-in-a-browser.md) with **Allow** and **Refuse**. The
first answer given is the answer.

At the `allow? [y/N, or a reason to refuse]` prompt:

| Type | And |
| --- | --- |
| `y` | the call runs |
| Enter or `n` | it is refused; the model is told you declined |
| any other text | it is refused, and your text is the reason the model is given: as the result of the call and, once the calls beside it are done, as a message from you, word for word, so that an instruction in it ("name the file second.txt instead") is taken as yours |
| Ctrl-D | nothing is decided; the run waits, in the log |

A waiting run survives the process. Answer whenever you like:

```bash
corduroy continue
```

A run that waits with no terminal (`corduroy run … < /dev/null`) exits with status 7 and
`waiting for 1 answer(s), about <id>`.

A program that answers for you should say which question each answer is for. An answer
piped in as `y` goes to whatever question comes next, which may not be the one it was
meant for. A line that begins `@<id>` answers the question about that tool call and no
other, and is given to nobody if that question is not waiting:

```bash
printf '@call_1 y\n' | corduroy continue
```

The id is in the question (`approval asks (call_1): …`), in the line that ends a waiting
run, and in the log as the `id` of the `gate/decision` that asked
([reference](../reference/cli.md#answering-a-question-by-its-id)).

To abandon a waiting run instead:

```bash
corduroy stop
```

## Turn a gate off

Set `enabled = false` on its entry, or remove the entry. With no gate at all, every call
runs and nothing is asked or recorded about it.
