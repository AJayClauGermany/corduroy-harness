# The agent file

An agent file is a TOML file describing everything one agent can do: the model it asks, the
providers, kernels, secrets, MCP servers and extensions it has, and the add-ons it loads with
what each is granted. `corduroy` reads `corduroy.toml` in the workspace, or the file given
with `--agent`; with neither, it uses the default agent on a model served on this machine
by Ollama, which needs no key. `corduroy init` writes that agent out for the vendor you
name, with where its key comes from.

Unknown keys are errors, so a misspelt grant is never silently ignored. Keys are only ever
added to this format, never renamed (see [What is stable](../design.md#what-is-stable)).

Source: [`crates/corduroy-cli/src/agent.rs`](../../crates/corduroy-cli/src/agent.rs).

## Placeholders

Every string in the file (paths, grants, configuration) may use:

| Placeholder | Becomes |
| --- | --- |
| `{workspace}` | the workspace: `--workspace`, or the current directory |
| `{data}` | `{workspace}/.corduroy`, where the log, skills and memories are kept |
| `{home}` | `$HOME` (`%USERPROFILE%` on Windows) |

## Top-level keys

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `provider` | string | required | The provider the loop asks: the name of a `[providers.<name>]` entry. `--provider` overrides it. |
| `model` | string | required | The model to ask that provider for. `--model` overrides it. |
| `system` | string | none | The start of every system prompt. Plugins' prompt parts follow it. |
| `max_turns` | integer | 25 (the default agent sets 50) | Model turns a run may take before it ends as `turn-limit`. |
| `max_seconds` | integer | none: no limit | How long a run may go on before it ends as `time-limit`. Looked at before each step of the run, so a run ends at its time whatever is taking its steps, and a request still being answered when the time is up is dropped; a tool call under way is not cut short. Counted from when the command takes the run on, the sub-agents it runs included: time spent waiting for your answer is not counted, and `continue` gives a run its whole time again. |
| `max_output_tokens` | integer | none: no limit | How many tokens the model may write in a run, thinking included, before it ends as `output-limit`. Looked at before each request, so the request that passes it is answered whole and its tools are called. Counted from your last prompt, as the provider reports them, so `continue` goes on from what the run had written. Not the same as a provider's [`max_tokens`](#providersname), which is the most *one answer* may take. |

A run that reaches one of the three is not a failed run: what it did is done and recorded,
and the next prompt of that session (`corduroy --last`) goes on in the same conversation. The command says which it was, and
[exits with a code of its own](cli.md#exit-codes) for each.
| `log` | string | `{data}/log.jsonl` | The event log. A relative path is in the workspace. With [`store = "folder"`](#experimental) it is a folder, `{data}/log` by default. |

## `[providers.<name>]`

A model provider, built from [oi-kit's providers](../../crates/corduroy-providers). The name
is what `provider` refers to.

| Key | Type | Meaning |
| --- | --- | --- |
| `kind` | string | `anthropic`, `openai`, `ollama`, `anthropic-compatible`, `openai-compatible`, or the name of another provider oi-kit knows (`corduroy_providers::known`). |
| `base_url` | string | Where the API is. Each kind has a default; the `-compatible` kinds need one. For the `openai` kinds, a URL ending in a version (`/v1`) has `/chat/completions` added, one ending in `/chat/completions` or `/responses` is used as it is, and any other has `/v1/chat/completions` added. For the `anthropic` kinds, `/v1/messages` is added. [Use a model gateway](../how-to/use-a-model-gateway.md) lists many. |
| `api_key_env` | string | The environment variable holding the key, read once when the agent starts. Defaults: `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`; Ollama needs none. |
| `secret` | string | The name of a [`[secrets.<name>]`](#secretsname) entry holding the key, in place of `api_key_env`. It is read for every request, so a value that changes while the agent runs is the one sent, and nothing is read from the environment unless that entry says so. For `anthropic`, `openai` and their `-compatible` kinds. |
| `headers` | table | Extra headers sent with every request. |
| `session_header` | string | The header each request says its session's id in, for an API that asks which requests belong to one conversation (`x-opencode-session` for [OpenCode Go](../how-to/use-a-model-gateway.md#opencode-go)). The id is sent as it is, a name you gave the session included; a sub-agent's is its own (`<id>/1`). Not sent unless named here. Do not name the header in `headers` too. |
| `timeout_seconds` | integer | How long one attempt at a request may take in all, from sending it to the end of its answer, whether the answer is streamed or not. Default: 600. An attempt that runs out ends the request, and the run, as failed with the kind `timeout`; it is not tried again. A request tried again for another reason (a rate limit, a dropped connection) has the whole time for each attempt. |
| `streaming` | boolean | Whether the provider's API is asked to stream its response. Each kind has a default. Either way the answer is shown as it comes where the API gives it in pieces, checkpointed in the log (`model/progress`), and bounded as a whole by `timeout_seconds`; an API that is not asked to stream gives the answer as one piece. |
| `max_tokens` | integer | The most one answer may take. Default: what the model may write, as [`output_tokens`](#providersnamemodelsmodel) states it or as oi-kit's catalogue has it; for a model neither describes, a quarter of its stated `context_tokens` (at least 1024), or 4096. So a request always carries a limit, and a model served on this machine is not left to write until its context is full. A request to OpenAI's Responses API (the `openai` kinds asked for an o-series, GPT-5 or GPT-6 model, or given a `base_url` ending in `responses`) carries a limit only when this is set. |
| `temperature` | float | Sampling temperature. Default: the model's own. |
| `thinking` | string | `off`, `low`, `medium`, `high` or `max`, for a model that can think before it answers. |

An entry that is wrong (an unknown kind, a missing key) stops the agent from being
assembled, or leaves a spare provider out. A machine whose certificates cannot be loaded
does not: the provider is built without its HTTP client, so `corduroy check` and whatever
else asks no model still work, and the first request fails saying why, naming
`SSL_CERT_FILE` or `SSL_CERT_DIR` where one is set and nothing could be read from it. That
holds for a provider at `http://127.0.0.1` too, whose client is set up the same way.
On macOS and Windows the client uses the system trust store, so a missing file or
directory named by those variables alone does not prevent a request.

A request that fails in a way worth trying again (a rate limit, a server error, a dropped
connection) is made again three times at most, each time recorded as
[`model/retry`](events.md#the-run).

A key the entry does not know is an error. Nothing here lists the models add-ons may ask:
an add-on names a model as `<name>/<model>` (this entry's name, then the provider's own name
for the model), and its [`llm` grant](capabilities.md) says which it may ask.

### `[providers.<name>.models.<model>]`

What the file states or corrects about one model of the provider, by the provider's name for
it. A model describes itself as far as its provider knows (oi-kit's catalogue, for the hosted
ones); a model served on this machine usually reports nothing, so this is where to say what
it holds. Every key is optional, and what is left out stays as the provider reports it.

| Key | Type | Meaning |
| --- | --- | --- |
| `context_tokens` | integer | How many tokens the model holds at once. [`compact`](shipped-add-ons.md#compact) starts from three quarters of it, an answer may take a quarter of it where nothing else says how much the model may write (see `max_tokens`), and the harness holds one tool result to an eighth of it and the results of one step to a quarter ([Design](../design.md#keeping-within-what-the-model-holds)). Without it nothing bounds a step's results but each tool's own cap. |
| `output_tokens` | integer | The most it may write in one answer: the default for the provider's `max_tokens`. |
| `takes` | list of strings | The kinds of content it takes: `text`, `image`, `audio`, `video`, `pdf`, or another kind by name. A list given here replaces the provider's whole. Whether `image` is in it decides whether the model is sent a picture: one for a model that does not take them is replaced by a line of text saying it was left out. Left out, that goes by what the provider's library knows of the model, which for a model served on this machine is nothing, so say it here. |
| `returns` | list of strings | The kinds of content it returns, named the same way. |
| `tools` | boolean | Whether it can be offered tools. |

## `[kernels.<name>]`

A kernel: a long-lived process the agent runs code in, keeping its state between calls. The
name is what a `kernel` grant and an add-on's configuration refer to.

| Key | Type | Meaning |
| --- | --- | --- |
| `kind` | string | `confined` (a persistent POSIX shell the system holds to what is listed: below), `shell` (the same, held to nothing) or `powershell`, or a kernel kind a command of your own adds. `<kind>` builds the extension kind `<kind>-kernel`. |
| `dir` | string | Where it starts. Default `{workspace}`. |
| `program` | string | The shell to run. `shell`: `sh` by default, any POSIX shell such as `bash`. `powershell`: `powershell` on Windows, `pwsh` elsewhere. |
| `prefix` | list of strings | Optional trusted executable and arguments prepended to the shell and to every subprocess started through the kernel (including stdio MCP). The original program and its arguments follow as separate arguments. An empty list uses no launcher. |
| `env` | table | Environment variables to set for the shell and for what the kernel starts, such as `env = { CARGO_TERM_COLOR = "never" }`. |
| `pass` | list of strings | Variables of your own environment to hand through by name, such as `pass = ["CARGO_HOME", "HTTPS_PROXY"]`. One that is not set is left out. |

`confined` takes `dir`, `program`, `env` and `pass` as `shell` does (not `prefix`), and these:

| Key | Type | Meaning |
| --- | --- | --- |
| `read` | list of strings | Folders it reads beneath, and runs programs from, besides the system's own (`/usr`, `/bin`, `/etc` and their like). Nothing of the home folder unless listed: `read = ["{home}/.cargo", "{home}/.rustup"]`. |
| `write` | list of strings | Folders it reads and writes beneath. Default: `dir`, the workspace. |
| `read_only` | list of strings | Paths it reads and does not write, even inside a folder it writes. Default: the agent file and `{data}`. Seatbelt holds this; Landlock cannot, and `corduroy` says so each time it starts. |
| `hosts` | list of strings | Host names it reaches, or patterns over them (`*.crates.io`), through a proxy of its own that `HTTPS_PROXY` and the rest name. Default: none. A program that ignores those variables reaches nothing. |
| `network` | string | `held` (the default) or `unconfined`: start where the system can hold files and not connections (Linux 6.2 to 6.6), with the network unconfined, which `corduroy` says each time it starts. |

A relative path is the workspace's. The shell has a temporary folder of its own, which
`TMPDIR` names and which is removed when `corduroy` exits. On Linux it is held by Landlock
and needs Linux 6.2, and 6.7 for its connections to be held; on macOS by Seatbelt
(`sandbox-exec`). Where what is listed cannot be held, the kernel does not start, and no
run is driven until the entry is changed: to `network = "unconfined"`, or to `kind =
"shell"`, the plain shell, which is your choice alone. On Windows nothing confines a shell
yet.

**The environment.** A kernel's shell, and an MCP server it starts, begin from an empty
environment and not from the one `corduroy` runs in, which is where a provider's API key
is. They are given the plain variables a process needs to run (`PATH`, `HOME`, `USER`,
`LANG`, `TZ`, `TMPDIR`, `TERM` and, on Windows, the system's own such as `SystemRoot`), each
as you have it, and beyond those only what `env` sets and `pass` names. Whatever is given
this way is in the open: a command can print it, and what it prints is in the log. So
`pass` a credential only when a command needs the value itself.

On macOS, a `confined` kernel searches `/bin:/usr/bin:/sbin:/usr/sbin` before the
inherited `PATH` so the shell and its tools can load their libraries under Seatbelt.
Set `env.PATH` to choose a different order or use `pass = ["PATH"]` to keep your own.
For a custom toolchain, include its programs and libraries in `read`.

A `shell` or `powershell` kernel without a sandbox launcher can do whatever the account
running `corduroy` can. `prefix` can put its processes under an OS sandbox; it does not
constrain the host or its provider clients. See [Security model](../explanation/security-model.md).

## `[secrets.<name>]`

A secret: what a provider sends as its key when its entry names it (`secret`), and what an
add-on may use through the `secret` capability without ever seeing its value.

| Key | Type | Meaning |
| --- | --- | --- |
| `kind` | string | Where the value comes from: `keyring`, `env` or `chatgpt`, unless the command brings other kinds. Left out, it is `keyring`, unless the entry has an `env` key: then it is `env`. The entry's other keys are that kind's. |
| `env` | string | For `env`: the environment variable holding the value, read when a request needs it. |
| `hosts` | list of strings | For `env`, and a [prototype](../prototypes.md#x1-a-secret-lists-the-host-names-it-may-go-to): the host names the value may be sent to, each one or a pattern over them as an [`http` grant's](capabilities.md) are (`["api.github.com"]`, `["*.example.org"]`), with a port where it is not HTTPS's own (`["git.example.org:8443"]`). A provider or an MCP server that names the secret, or an add-on's request that carries it, is refused it for any other host. An empty list names none, and the secret goes nowhere. Left out, the secret is sent as before, wherever what uses it sends it. |
| `keep` | string | For `chatgpt`: where the sign-in is kept, `keyring` (the default) or `file`. |

The keyring is where a secret is kept unless the entry says otherwise, so the safer source
is the one that needs nothing written: `[secrets.github]` and no more is a secret kept in
the keyring. Reading the environment is said by naming the variable (`env = "GITHUB_AUTH"`),
and keeping a sign-in in a file by `keep = "file"`. A machine without a keyring is not
given either by itself: the entry fails, saying so, until it says one of them.

The word was `keychain` before it was `keyring`. An entry that still says `kind = "keychain"`,
`keep = "keychain"` or `kind = "keychain-secret"` is refused, with the line to write instead.

A `keyring` secret takes no other key. Its value is kept in the operating system's
keyring (the macOS Keychain, the Windows Credential Manager, the Secret Service on Linux),
encrypted behind your own login, under the service `corduroy` and the entry's name (letters,
digits, `-` and `_`). You put it there with [`corduroy secrets set <name>`](cli.md), which
does not show it; it is never in the agent file, the environment or the log. It is read when
first needed and then kept for the rest of that run of the command, so the keyring asks you
at most once. The keyring is yours and not the workspace's: every agent of yours that names
a secret alike reads the same item. There is no fallback: on a machine without a keyring
(a server nobody is logged in to, a container) revealing it fails and says so, and the
entry has to name another source. [`corduroy secrets`](cli.md) says how each secret stands.

The host names a `keyring` secret may be sent to are not said in the agent file but beside
the value, by whoever puts it in (`corduroy secrets set <name> --hosts api.anthropic.com`),
so that an agent file somebody else wrote cannot name your key and send it elsewhere. This
is a [prototype](../prototypes.md#x1-a-secret-lists-the-host-names-it-may-go-to): they are kept
as a second item, `<name>.hosts`, and a value put in without any is sent as before.

A secret of any kind goes over HTTPS. Plain HTTP carries one only to this machine
(`localhost`, or a loopback address such as `127.0.0.1`), so a provider or an MCP server at
`http://192.168.1.10:8080` is refused it, and so is an add-on's request. A secret that lists
its host names goes to HTTPS's own port, 443, unless the entry names another
(`git.example.org:8443`, `[2001:db8::1]:8443`): that port and no other. On this machine the
port need not be named. A provider follows a redirect with a secret only to the address it
was sent to. A key read through `api_key_env` or `bearer_token_env` is not a secret, and none
of this holds it.

```toml
[providers.main]
kind = "anthropic"
secret = "anthropic"

[secrets.anthropic]
kind = "keyring"         # corduroy secrets set anthropic
```

A `chatgpt` secret takes `keep` and no other key. Its value is the access token of a sign-in
with ChatGPT, made with [`corduroy login`](cli.md) and kept under the entry's name (letters,
digits, `-` and `_`): in the keyring, as the item `chatgpt-sign-in.<name>`, or with
`keep = "file"` in your own configuration directory, readable by you alone. A sign-in made
while a file was where one went is still in its file: `corduroy secrets` says so, and the
next `corduroy login` moves it into the keyring without the browser.
The token is renewed as it runs
out, so the secret always reveals one that is good; if nobody is signed in, or the sign-in
was revoked, revealing it fails and says to run `corduroy login`. Name it as the `secret`
of an `openai` provider to have that provider's requests paid by your ChatGPT plan.

## `[mcp.<name>]`

An MCP server. Its tools are offered to the model as `<name>__<tool>`. Give either `command`
or `url`, not both.

| Key | Type | Meaning |
| --- | --- | --- |
| `command` | string | A program speaking MCP over its standard input and output. It is started through a kernel, never directly. |
| `args` | list of strings | Its arguments. |
| `env` | table | Environment variables to set for it. |
| `kernel` | string | The kernel that starts it. Default `shell`; it must have a `[kernels.<name>]` entry. |
| `url` | string | A server reached over streamable HTTP. |
| `secret` | string | The name of a [`[secrets.<name>]`](#secretsname) entry sent as the bearer token for `url`: a token kept in the keyring, or wherever that entry says. It is read once, when the server is connected to. |
| `bearer_token_env` | string | The environment variable holding a bearer token for `url`, where no `secret` is named. Give one or the other. |
| `timeout_seconds` | integer | How long to wait for it to start, and for each tool call. |

## `[extensions.<name>]`

An extension, of a kind the command was built with. `kind` names the kind;
every other key is the extension's own configuration, and a kind refuses keys it does not
know.

| Kind (shipped) | Configuration | Adds |
| --- | --- | --- |
| `shell-kernel` | `dir`, `program`, `prefix`, `env`, `pass` | a shell kernel named like the entry (what `[kernels.*]` with `kind = "shell"` builds) |
| `powershell-kernel` | `dir`, `program`, `prefix`, `env`, `pass` | a PowerShell kernel named like the entry |
| `nudges` | `empty_answer` (`true`), `repeats` (`3`) | two [layers](../glossary/loop.md#layer) for a model that has lost its way, each said to it in the conversation, where the log shows it. **An empty answer:** a reply with no words and no tool call gets one message asking for the answer; a second empty reply ends the run as it would have, and a reply cut off at the most the model may write is left alone. The message starts a turn, so the run's `max_turns` are counted from it. **A repeated call:** once a call has been made `repeats` times in a row with the same input (as JSON, spacing and the order of keys aside) and the same result, asking for it again is answered with why, and the tool is not run, until the model makes another call or the person writes. The same holds for a short cycle (two or three calls, such as a write and a command that fails, over and over) that has come round `repeats` times with every call's input and result the same each time: the call that would begin it again is answered with why. `repeats = 0` turns that off, `empty_answer = false` the other. Not in the default agent until you take the `#` off its two lines |
| `mcp` | as `[mcp.*]` | one MCP server's tools |
| `env-secret` | `env` | one secret |
| `http-client` | none | the client the `http` capability sends through; every agent gets it already |
| `compaction-layer` | none | the [layer](../glossary/loop.md#layer) that puts a summary in place of the start of a long conversation, when the add-on that provides the service `compaction` ([`compact`](shipped-add-ons.md#compact)) says it is due; every agent gets it already |
| `page` | `port` (any free one by default) | the agent's [page in a browser](../how-to/watch-a-run-in-a-browser.md), served on `127.0.0.1` while `corduroy` runs the agent: what it does as it does it, a gate's question answered there, a prompt typed and a run stopped. The command says its address when it starts. Not in the default agent until you take the `#` off its two lines |

A command of your own can add kinds; see [Add an extension kind](../how-to/add-an-extension-kind.md).

The command has ten more kinds, whose names begin with `x-`: the extensions the
[`[experimental]`](#experimental) table loads, and `x-acp-agent`, which
[`corduroy acp`](cli.md#commands) loads. They are prototypes, named so that nobody takes
them for part of this format, and the table and that command are the way to turn them on.

## `[[add-ons]]`

An add-on: code loaded by an add-on host, with its grants. The shipped command has one
add-on host, `wasm`, which loads a WebAssembly component; a command of one's own may add
others (`Standard::with_add_on_host`). Add-ons are loaded in the order listed, after every
extension above.

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `name` | string | required | The name it is loaded under. It owns its events, its state and its place as a caller under this name; no two plugins can share one. |
| `path` | string | required | The add-on's code (for `wasm`, the `.wasm` file): absolute, or found on the add-on path (below). |
| `runtime` | string | `"wasm"` | The add-on host it is loaded by, by kind. Never guessed from `path`'s extension. One the command does not have is refused, with the kinds it has; a command with none loads no add-ons. |
| `config` | any TOML value | none | Its configuration, handed to its `activate` as JSON. |
| `grants` | table | none | Each capability it is granted, with its scope (below). |
| `replaces` | | | Refused, with the line of [`[tools]`](#tools) to write in its place. |
| `wait_seconds` | integer | `120` | How long each of its `llm` and `http` calls waits for an answer before the call fails. Raise it for an add-on that asks a slow model, such as `summarize` or `compact` asking one served on the same machine: the provider's own `timeout_seconds` does not apply to an add-on's request, and the shorter of the two ends it. 0 is refused. An add-on this one loads waits the usual time. |
| `enabled` | boolean | `true` | `false` keeps the entry without loading it. |
| `gates` | array of strings | none | The decision points the add-on guards, such as `["tool/call"]`. Only [`guards = "declared"`](#experimental) (a prototype) holds it to them: an add-on that gates a point not listed is then refused as it starts, and an add-on it loads may guard only what it may. Without the switch the key changes nothing. ([X39](../prototypes.md#x39-a-guard-declared-before-it-starts)) |

**The add-on path.** A relative `path` is looked for, in order, in each directory in
`CORDUROY_ADD_ON_PATH`, the `add-ons` directory beside the `corduroy` program (symbolic
links followed; where a [ready-made build](../how-to/install-a-build.md) keeps its add-ons),
the `add-ons/target` directories of the source tree the command was built from (where `cargo
add-ons` and `scripts/guests.sh` put the add-ons), and last the agent file's directory. That
is why the default agent can say `path = "pi_tools.wasm"`. The add-ons that ship with the
command come before anything beside the agent file, so a repository's own `approval.wasm`
never stands in for the shipped one; give an add-on of your own another file name, or a path
from `{workspace}`.

### Grants

`grants` maps a [capability](capabilities.md) to a scope, written in one of three ways:

```toml
[add-ons.grants]
kernel = "shell"                                   # one pattern
fs-read = ["{workspace}/**"]         # any of these patterns
fs-write = { allow = ["{workspace}/**"], deny = ["{workspace}/.git/**"] }   # deny wins
```

In a pattern, `*` matches any run of characters within one segment and `**`, a segment by
itself, any number of segments, none included: `{workspace}/*` is what lies directly in the
workspace, and `{workspace}/**` is the workspace and everything below it. Segments are divided
by `/`, and in a host name by `.`: `*.example.org` is one label before `example.org`, and
`**.example.org` is `example.org` and every name under it. Every other character is itself.

- A resource in two parts, `<session>:<topic>` or `<service>:<method>`, is matched part by
  part: `*:message` is that topic in every session.
- In a `deny`, `*` also matches across segments, so `deny = ["{workspace}/.git/*"]` keeps out
  all of `.git`.
- `**` beside other characters (`a**b`) is refused when the file is read, and so is a `*`
  beside other characters in a host name's label (`*example.org`).
- `corduroy check` has a `narrow` line for each `fs-read`, `fs-write`, `http` or `llm` pattern
  whose `*` reaches one level, with what to write for everything below as well. Where the
  folder is listed beside it (`["{workspace}", "{workspace}/*"]`, how a whole tree was written
  while `*` crossed `/`), every start says so.

A grant of `"*"` reaches
everything the capability covers; an empty list (`kernel = []`) links the capability, so the
add-on starts, but lets nothing through. What a pattern is matched against depends on the
capability: an absolute path, a kernel name, a topic and so on (see
[Capabilities](capabilities.md)).

An add-on is linked only to the capabilities its component imports. If it imports one that
is not granted here, it does not start, and `corduroy check` says which. A grant for a
capability it does not import is harmless. A capability name that does not exist is an
error.

Whatever a grant says, the agent file, the log and the compiled-code cache cannot be read or
written through `fs-read` and `fs-write`.

## `[tools]`

The names the model knows the tools by. Each tool of an add-on is named
`<add-on>__<tool>` (`pi-tools__read`), and an MCP server's `<server>__<tool>`. A line here
gives an add-on's tool a bare name, which it goes by in place of its full one: the key is
the bare name, the value the tool's full name.

```toml
[tools]
read = "pi-tools__read"
bash = "pi-tools__bash"
todo_write = "todo__write"
```

- **A tool has one name.** One given a bare name goes by it alone: the model is offered it,
  a gate's list and a grant name it, the log records it. One without a line keeps its full
  name.
- **A bare name belongs to one tool.** It is a key of the table, so it is written once. It
  holds letters, digits, `-` and single `_`, 64 characters at most. The value names an add-on
  this file lists and one of its tools; an add-on that offers no tool of that name does not
  start, and says why.
- **One tool takes another's place by its line.** `bash = "lean-shell__bash"` gives the name
  to `lean-shell`'s `bash`; `pi-tools`' stays, as `pi-tools__bash`, unless `pi-tools`'
  configuration leaves it out, so the name can be moved back. The log records where each
  name goes (`tool/named`), and the command says when one moved. See
  [Replace a shipped tool](../how-to/replace-a-shipped-tool.md).
- **A name goes only to a tool that takes what the model was told.** Where the tool taking
  a name has an input schema not the same in shape as the one the model was last shown
  under it, the name moves only if a gate at [`tool/name`](capabilities.md#decision-points)
  allows it; with no gate's answer, the add-on taking it does not start.
- **The approval gate's lists name tools by what they go by here.** A name on its `deny`
  list that no tool goes by (a line taken out, a tool renamed) stops any run from being
  driven, since it would refuse nothing; one on its `allow` list is warned about, unless
  this table gives it to an add-on that is listed and off (`enabled = false`).
- **What an add-on loads holds no bare name,** nor does a package the agent writes: their
  tools go by their full names.

`corduroy init` writes a line for each tool of the add-ons it lists, each the name the tool
had before tools were named by add-on (`memory_save = "memory__save"`), so the names the
add-ons' own instructions and `approval`'s lists use are the ones the model is offered.
`corduroy check` shows a bare name with the tool it is: `tool      read (read-only) (=
pi-tools__read)`.

**While the agent is up, the file is read again.** Before each run that the command drives
while it stays up (each prompt typed to `corduroy`, each run a front end such as `corduroy
acp` hands it), it reads the agent file again. What changed of its `[[add-ons]]` and
`[tools]` is put in place: an add-on whose entry or bare names changed is loaded again, one
taken out of the file is unloaded, one added is loaded, and one that did not start is tried
again. A change to anything else (`model`, a provider, a kernel, an extension, `[experimental]`
but for its `belts`) is said, and put in place when corduroy starts again. A file that cannot
be read leaves everything as it is. Nothing changes in the middle of a run.

## `[experimental]`

Prototypes switched on, a key each. **Nothing in this table is promised**: where the rest
of this format only gains keys, a key here may change or go from one release to the next.
Each is one form of an answer to a question that is still open, built to be tried by using
an agent with it and without it. [Prototypes](../prototypes.md#switching-them-on) says what
each is for and what it has found, and [Trials](../trials.md) how to try each.

With the table left out, an agent is as the rest of this page describes it. Every key has
a value that turns it off, so a line can stay in the file while it is tried both ways.
`corduroy experiments` lists the switches and says which are on; `corduroy check` has a
line beginning `trying` for each that is.

| Key | Type | Off | With it on |
| --- | --- | --- | --- |
| `tool_seconds` | integer | `0`, or left out | The harness waits this many seconds for a tool call and no longer: the tool is told to stop, as it is when you stop a run, and the call is answered as failed with a result that begins `timed out:`. The run goes on. A tool that does not look for a stop goes on where it runs, and what it returns then is dropped. A call that waits for a sub-agent is not held to it. ([X13](../prototypes.md#x13-a-bound-on-a-tool-call)) |
| `go_on` | integer | `0`, or left out | A model whose answer was cut off at the most it may write is asked to go on from where it stopped, this many times in a row at most; the run then ends as `cut-off`, as it would have. Adds the layer `go-on`. ([X17](../prototypes.md#x17-going-on-after-an-answer-that-was-cut-off)) |
| `fallback` | string | `""`, or left out | A model, as `<provider>/<model>`, of another `[providers.<name>]` entry of the file. When the loop's provider cannot answer (for any reason but a request too large for its model or a key that is refused), and the model named holds the request, that model is asked, a `model/retry` says so, and the `usage` names the model that answered. The loop then asks a provider called `<provider>+fallback`, which `check` lists. ([X18](../prototypes.md#x18-a-second-model-when-the-first-cannot-answer)) |
| `queue` | string | `"off"`, `"after"`, or left out | What becomes of a message for a session that is working or waiting, typed on the [page](#extensionsname): `"steer"` says it before the model's next request, in the run under way, with a line telling the model that it is new, and the run's turn counts carry on. A model in the middle of an answer or a summary reads it when that is done. Without it (or with `"after"` or `"off"`) it is kept in the log and begins the next run when this one has ended, as decided; a run that was stopped begins nothing. ([X14](../prototypes.md#x14-a-message-for-a-session-that-is-working)) |
| `store` | string | `"file"`, or left out | `"folder"`: the log is kept as a folder, `{data}/log` unless `log` names another, with a file for each session. Each store keeps a log of its own, so changing this begins an empty one and changing it back finds the old one. ([X11](../prototypes.md#x11-the-log-as-a-folder)) |
| `loop` | string | `""`, or left out | The loop that takes each step, by the name an extension registered it under. `"default"` is the standard loop. The switches that add a [layer](../glossary/loop.md#layer) take part where the loop is the standard one, or takes its steps with it. A name nothing registered is an error when the agent is put together. ([X19](../prototypes.md#x19-prototypes-switched-on-from-the-agent-file)) |
| `harnesses` | a table for each, `[experimental.harnesses.<name>]` | none, or left out | Another agent harness that speaks the Agent Client Protocol as the agent, connected under `<name>`. The model is offered the tool `<name>__prompt`, which hands it a task (`prompt`, and to go on in an earlier conversation the `session` its answer named) and waits for its answer; the run waits, in the log, and the command stays until the answer comes. The other harness is started when a task is first handed to it. What it does is recorded as [`connected/…` events](events.md#a-connected-harness), and stopping the run stops it. ([X21](../prototypes.md#x21-another-harness-connected-as-a-plugin)) |
| `packages` | boolean | `false`, or left out | The agent writes add-ons of its own as packages: a folder in `{data}/packages` holding a manifest (`add-on.toml`, or `corduroy-add-on.toml`) and a script the script host runs or a component. The model is offered `packages__write` (one tool from its name and its function, which says what the tool takes, in JavaScript with `read`, `write` and Node.js's `fs` for files; it writes the two files, and a tool that reads without saying which files asks for the project's), `packages__use` (a package's tool, by its name and what it is handed: you are asked about it, and the log has it, as a call to that tool), `packages__list`, `packages__load`, `packages__unload` and `packages__guide`, and its instructions name each package and how it stands: the tools it offers, or the file and line that kept it from starting. A load of a package that asks for what you have not allowed it is asked of you, through the gates, naming only what is new; your yes is kept in your own directory (`packages.json` there), for this workspace, and from then on the package is loaded at every start, and again after the agent changes it, while it asks for no more. Add-ons reach the same through the service `packages`, and are refused a load you have not allowed. Packages load after this file's add-ons, and one that does not start keeps nothing else from starting. ([X26](../prototypes.md#x26-packages-the-agent-writes)) |
| `scheduler` | boolean | `false`, or left out | A tool call can wait for a time. The model is offered `scheduler__wait` (`seconds`, an hour at most); an add-on's tool call waits through the service `scheduler`, method `wait`, with `{"seconds"}`. The run waits in the log as for any signal, the command stays with it, and when the time comes the call's result says the wait is over. A wait left by a process that ended is taken up by the next one that drives runs, and is over at once if its time has passed. ([X27](../prototypes.md#x27-a-tool-call-that-waits-for-a-time)) |
| `shaping` | boolean | `false`, or left out | Before each request, the add-on that provides the service `shaping` (method `shape`), a package the agent wrote among them, is handed `{"session", "system", "messages", "tools"}` and may answer with a `system` and `messages` to send in their place and the `tools` to keep, of those it was handed. The log keeps what happened whole, and a `model/request` names the step that shaped it, `add-on-shaping`. An answer that cannot be read, or a call that fails, changes nothing, and a `plugin/log` line says why. ([X28](../prototypes.md#x28-an-add-on-that-shapes-what-the-model-is-sent)) |
| `page_json` | boolean | `false`, or left out | The [page](#extensionsname) serves what it reads as JSON as well, under its address: `agent.json`, `events.json`, `asks.json`, `live.json` and `index.json`, for a front end that is not the page (a desktop shell, a script, a client on another device). [The page's address](page.md) lists them. The page shows the same either way. Without a page in the file it does nothing. ([X25](../prototypes.md#x25-the-pages-reads-as-json-for-another-front-end)) |
| `prompt_order` | string | `"names"`, or left out | `"varying-last"`: the [prompt parts](../glossary/plugins.md#prompt-part) that vary are sent after the conversation, in one message that says it is not from the person, and the rest stay in the system prompt, by name. A part varies if it says so, or once it is seen to change between two requests of a session (its text, or whether it says anything), which is the only way an add-on's part can. A model's cache holds a request up to the first thing that changed, so a change to the to-do list no longer has the whole conversation read again. Adds the layer `prompt-order`. ([X30](../prototypes.md#x30-prompt-parts-that-vary-sent-last)) |
| `tool_progress` | boolean | `false`, or left out | `true`: what a running tool call [reports](../glossary/tools.md#progress-report) of how far it has got is shown as it comes, under the call, and checkpointed in the log as `tool/progress` every five seconds. The shell kernel reports each line a command writes, so the shipped `bash` does. The model is shown the call's result, as without it. ([X33](../prototypes.md#x33-a-tool-call-that-reports-how-far-it-has-got)) |
| `calls` | string | `"in-order"`, or left out | `"together"`: the tool calls of one step whose tools say they are read-only, next to one another in the order the model asked, are made side by side; a call to any other tool is made alone, after those before it. Each call keeps its own trail and the results are sent in the model's order. Calls to one add-on still run one at a time. Adds the layer `together`. ([X31](../prototypes.md#x31-read-only-calls-side-by-side)) |
| `hearing` | string | `"open"`, or left out | `"granted"`: a WebAssembly add-on hears only what its `log-read` grant reaches, as `log-read.read` would return it, in the sessions and topics the grant names. A subscription the grant reaches nothing of refuses the add-on as it starts, saying which. Without a grant an add-on hears its own topics (`<add-on>/…`) and the `tool/*` events of its own tools. The default agent's `inspect` and `skills` hold the grant they need. ([X37](../prototypes.md#x37-what-an-add-on-hears-held-to-its-grant)) |
| `guards` | string | `"open"`, or left out | `"declared"`: a WebAssembly add-on gates only the decision points its [`[[add-ons]]`](#add-ons) entry lists in `gates`; one that answers for another point as it starts is refused, saying which and the line to add. An add-on loaded by an add-on may guard only what its loader may, which is nothing unless the loader's own entry lists it, and a package may guard nothing. The `add-on/load` request shows the gates what the add-on may guard, as `guards`. The default agent's `approval` and `inspect` list `tool/call`. ([X39](../prototypes.md#x39-a-guard-declared-before-it-starts)) |
| `replace_add_ons` | boolean | `false`, or left out | Before each run of a command that stays up, where the agent file is read again, an add-on whose code file changed and whose entry did not is replaced in place: the same name, grants and bare names, its `state` read back from the log, and `plugin/replaced` recorded. Where the new code does not start (it asks for what the entry does not grant, say), the old code goes on and the command says why. Without it, new code behind the same entry waits for a restart. ([X38](../prototypes.md#x38-an-add-on-replaced-while-the-agent-runs)) |
| `chat_commands` | boolean | `false`, or left out | `true`: what a plugin offers through the service `chat-commands/<plugin>` can be typed in a conversation, and [`/help`](cli.md#commands) lists it. [`saved-prompts`](shipped-add-ons.md#saved-prompts) offers prompts kept as files, [`approval`](shipped-add-ons.md#approval) `/mode`, and [`compact`](shipped-add-ons.md#compact) `/compact`. An add-on provides the service as `chat-commands`, and it is registered under the add-on's own name. What was typed is recorded as the person's (`session/typed`). ([X47](../prototypes.md#x47-chat-commands-a-plugin-offers)) |
| `belts` | a table for each, `[experimental.belts.<name>]` | none, or left out | A [tool belt](../glossary/tools.md#tool-belt): add-ons and MCP servers written under one heading and turned together by its `level`. `"none"` loads none of them; `"read-only"` offers those of their tools that say they are read-only; `"full"` offers all of them. A tool held back is not registered, so nothing can call it. A changed level is put in place before the next run, and [`/belts`](cli.md#commands) turns a belt at the prompt. ([X46](../prototypes.md#x46-tools-turned-on-together-as-a-belt)) |

An entry of `harnesses` has these keys, and refuses any other:

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `command` | string | required | The program that speaks the protocol on its standard input and output: `corduroy`, for another corduroy. |
| `args` | list of strings | none | Its arguments: `["--workspace", "/other/work", "acp"]`. |
| `env` | table of strings | none | Variables set for it. It starts from the kernel's empty environment, with the plain variables and these. |
| `kernel` | string | `"shell"` | The kernel that starts it. What that kernel does to what it starts, it does to the other harness. |
| `cwd` | string | `{workspace}` | The directory its sessions are started for. Another corduroy takes a session only for its own workspace, so for one started with `--workspace` this is that directory. |
| `permissions` | string | `"gated"` | What it is answered when it asks permission for a tool call of its own, where no gate here says: `"gated"` refuses, `"allowed"` allows. Either way the gates are asked first, at the decision point `connected/permission`, and the strictest wins. |
| `timeout_seconds` | integer | `60` | How long it has to start, and to start a session. A task has no bound. |
| `purpose` | string | none | What it is for, added to what the model is told of the tool. |

An entry of `belts` has these keys, and refuses any other:

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `level` | string | `"none"` | `"none"`, `"read-only"` or `"full"`. At `"read-only"` an add-on's `fs-write` grant reaches no file, whatever its tools say. |
| `read_only` | list of strings | none | Tools of its members that only look though they do not say so, by the names they go by. For an MCP server that marks none. |
| `tools` | table of strings | none | Bare names for its add-ons' tools, as in [`[tools]`](#tools). |
| `add-ons` | list of tables, `[[experimental.belts.<name>.add-ons]]` | none | Its add-ons, each as an [`[[add-ons]]`](#add-ons) entry. An add-on that gates is refused: list it outside the belt. |
| `mcp` | a table for each, `[experimental.belts.<name>.mcp.<server>]` | none | Its MCP servers, each as an [`[mcp.<name>]`](#mcpname) entry. |

An add-on, a server or a bare name is in one belt, or in the file's own tables, and not both.

```toml
[experimental]
tool_seconds = 300
```

Source: [`crates/corduroy-cli/src/experimental.rs`](../../crates/corduroy-cli/src/experimental.rs).

## A complete example

```toml
system = "You are a careful coding agent working in {workspace}."
provider = "main"
model = "claude-sonnet-5-5"
max_turns = 50

[providers.main]
kind = "anthropic"
thinking = "medium"

[kernels.shell]
kind = "shell"

[secrets.github]
env = "GITHUB_TOKEN"

[mcp.fetch]
command = "uvx"
args = ["mcp-server-fetch"]

[tools]
read = "pi-tools__read"
write = "pi-tools__write"
edit = "pi-tools__edit"
bash = "pi-tools__bash"

[[add-ons]]
name = "pi-tools"
path = "pi_tools.wasm"
config = { kernel = "shell", tools = ["read", "write", "edit", "bash"] }
[add-ons.grants]
fs-read = ["{workspace}/**"]
fs-write = { allow = ["{workspace}/**"], deny = ["{workspace}/.git/**"] }
kernel = "shell"

[[add-ons]]
name = "approval"
path = "approval.wasm"
config = { mode = "smart", allow = ["fetch__fetch"] }
```

`corduroy init` writes the full default agent, with a comment on each entry; it is the best
starting point. [`examples/local-model/corduroy.toml`](../../examples/local-model/corduroy.toml)
is one with a model on this machine and more of the shipped add-ons on.
