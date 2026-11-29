# Glossary: the command, the agent file and secrets

Part of the [glossary](../../GLOSSARY.md). The words a person meets at the terminal and in
`corduroy.toml`. [Command](../../GLOSSARY.md#command),
[agent file](../../GLOSSARY.md#agent-file) and [workspace](../../GLOSSARY.md#workspace) are
in the top-level file. Every command and key is in the
[command reference](../reference/cli.md) and the
[agent file reference](../reference/agent-file.md).

## The command's words

A command's name is kept as far in meaning from every other's as it can be, so the pairs
below are never interchangeable.

### check, doctor

`check` says what an agent *has*: it loads the agent and prints its model, tools, gates and
plugins, and asks nothing of the outside. `doctor` says whether it *works*: it tries each
credential, runs one command in each kernel and asks each model one short question.

- `check` is also the ordinary verb for a host function checking a resource against a
  scope, and the name of the conformance prototype's functions.

### continue, stop

`continue` picks up the session's unfinished run: one cut short, or one waiting for an
answer, which is asked again. `stop` ends an unfinished run without finishing it. Ctrl-C
while a run goes asks it to stop, as `stop` does.

### log, report

`log` prints the events of the log, one to a line. `report` reads off the log what a run
did and how long each part took, as one piece to hand to whoever looks into a problem.
Neither asks a model.

- *Report* is also what a provider does while it answers (`Reports`: retries and pieces).

### secrets set, login

`secrets set` puts a key's value into the keychain, typed without showing. `login` signs in
to an account (a ChatGPT plan). A key is not signed in to, and each command says so when
asked for the other's work.

### init

Writes the default agent to `corduroy.toml`, saying where its keys come from. It is the one
command that looks at the environment to choose a vendor, because the person runs it.

### chat command

A line typed in a conversation that begins with `/` and is the command's, not the model's:
`/help`, `/tools`, `/sessions`, `/session <name>`, `/exit`.

### answer and progress

What the command writes while it drives a run is one of two things. The agent's *answer*
is what the model says without asking for a tool, and always goes to standard output.
Everything else said on the way is *progress*: tool calls and their results, a gate's
question, how the run ended. Progress goes to standard error when standard output is not a
terminal.

- **Not** a person's [answer](gates.md#answer-a-persons) to an ask.
- **Not** a `model/progress` [checkpoint](runs.md#checkpoint).

### exit code

What `run` and `continue` exit with, one number for each [ending](runs.md#ending): 0
finished, 1 failed, 3 turn-limit, 4 time-limit, 5 output-limit, 6 cut-off, 7 waiting, 130
stopped. A number keeps its meaning, and a new ending takes a new number. `corduroy codes`
prints the table.

## The agent file's words

### entry

One named table of the agent file: `[providers.main]`, `[kernels.shell]`,
`[secrets.github]`, `[mcp.fetch]`, `[extensions.<name>]`, or one `[[plugins]]` item. Every
entry but a provider is built from an [extension kind](plugins.md#extension-kind), and a
`[[plugins]]` entry is an add-on with its grants.

- A registry also has *entries*: what is registered under each name.

### kind

A word with several uses, each a closed or growing list of names.

| Kind of | Says | Examples |
| --- | --- | --- |
| extension | which compiled-in extension an entry is built from | `shell-kernel`, `mcp`, `page` |
| kernel entry | which kernel; `<kind>` builds `<kind>-kernel` | `shell`, `powershell` |
| secret entry | where the value comes from; `<kind>` builds `<kind>-secret` | `keychain`, `env`, `chatgpt` |
| provider entry | which protocol the provider speaks | `anthropic`, `openai-compatible` |
| content | what a model takes or returns | `text`, `image`, `pdf` |
| failure | why a model gave no answer | `rate-limit`, `timeout` |

- **Not** the [eight kinds of contribution](plugins.md#kinds-of-contribution), which are
  what "the kinds are closed at eight" refers to.

### provider kind

The protocol a `[providers.<name>]` entry speaks. Five are to be promised: `anthropic`,
`openai`, `ollama`, `anthropic-compatible` and `openai-compatible`. Any other name the
provider library knows is *shorthand*, outside the promise.

### key

Two things: a key of an entry in the agent file (`kind`, `base_url`), which is only ever
added and never renamed, and an API key, which is a [credential](#credential). An unknown
key of the first sort is an error, so a misspelt grant is never silently ignored.

### placeholder

`{workspace}`, `{data}` or `{home}` in any string of an agent file, filled in when the file
is read. `{data}` is `{workspace}/.corduroy`.

- **Not** a waiting call's [placeholder](runs.md#placeholder-of-a-waiting-call).

### default agent

The agent `corduroy init` writes, and the one used when there is no agent file. With no
file it asks a model served on this machine by Ollama, names no secret and reads no key,
whatever the environment holds. It carries most of the shipped add-ons, with `approval` in
`smart` mode.

- The files under `examples/` call themselves the default agent with a difference: they
  leave some add-ons out and set their own modes.

### data directory

`.corduroy/` in the workspace, `{data}` in an agent file: where the log, the compiled-code
cache and what the default agent's add-ons keep (skills, memories, the viewer's page) live.

### plugin path

Where an add-on given by a relative `path` is looked for, in order: each directory in
`CORDUROY_PLUGIN_PATH`, the `plugins` directory beside the program, the source tree's
`plugins/target`, and last the agent file's directory. What ships comes before what a
workspace holds, so a repository cannot stand its own `approval.wasm` in for the shipped
one.

### account level, project level

**Planned.** The two places things are kept. The *account level* is the person's, outside
every workspace and out of reach of every shell and add-on: their own agent file, their
answers, the packages they promoted, and for each workspace its log and its cache. The
*project level* is the workspace's: `corduroy.toml` and `.corduroy/`, with what the agent
builds there.

- Built today: the person's own directory (`~/.config/corduroy/`), which holds a sign-in
  kept as a file and is a protected path.

### request (of a workspace or a package)

**Planned.** Something that asks for authority and has none until a person says yes. A
workspace's agent file is a request until the person accepts it, and what a package's
manifest wants is a request.

## Secrets and sign-ins

### secret

A named credential a plugin may use without seeing (`Secret`, registered in `Secrets`). An
agent file's `[secrets.<name>]` entry says where its value comes from. A provider or an
MCP server names one as its key, and an add-on reaches one through the `secret` capability.
A secret's value never enters the event stream: what is recorded is its name.

- **Not** an OAuth "client secret": the ChatGPT sign-in uses none.

### credential

The value itself: an API key, a bearer token, an access token. A secret is what yields a
credential when the host needs one.

### handle

What an add-on is given in place of a credential's value: an opaque `credential` resource
of the world. The add-on hands it to a host function (an HTTP header), and the host writes
the value in and records the secret's name.

- The design also says *the handle an extension drives through* for
  [`Outside`](runs.md#outside).

### reveal

To take a secret's value out for the host's own use, at the moment a request needs it. A
secret that cannot be read (a variable not set, nobody signed in, no keychain) says why
when it is revealed.

### stands

How a secret *stands* is what can be said of it without giving its value away: the variable
is set, the item is there, somebody is signed in, or why not and what the person can do.
`corduroy secrets` lists it.

### keychain

The operating system's own store of credentials, encrypted behind the person's login: the
macOS Keychain, the Windows Credential Manager, the Secret Service on Linux (`Keychain`,
and `Os` for the real one). It is where a `[secrets.<name>]` entry is kept when it says
nothing. Each value is one *item* under the service `corduroy` and the entry's name, so it
is the person's and shared by every agent file of theirs that names the secret alike.

- There is no fallback: on a machine without a keychain the entry fails until it names
  another source.
- A value longer than one Windows credential is kept as numbered *pieces*, which are not
  a model's [pieces](runs.md#piece).

### env secret

A secret read from an environment variable the entry names (`env = "GITHUB_TOKEN"`, the
kind `env-secret`). The environment is a source an entry has to write down.

### sign-in

What stands behind a secret that is an account and not a key: a ChatGPT plan, signed in to
through the browser with `corduroy login`. What is kept is a set of tokens, renewed as they
run out, in the keychain or, where the entry says `keep = "file"`, in the person's own
directory.

### keep

Two unrelated things. In the agent file, `keep` says where a sign-in is kept (`keychain`
or `file`). In the code, `Keep` is how a person puts a value into, and takes it out of, one
kind of secret (what `corduroy secrets set` runs), and `tool::Keep` is which part of a
long tool result is kept.

### vault

Somewhere other than a file that keeps one sign-in (`Vault`): the keychain, in what ships.

### hosts (of a secret)

**Prototype (X1).** The hosts a secret's value may be sent to, as patterns over host names.
What writes a secret into a request asks `Secrets::may_go` first. That a secret names its
hosts, and that one naming none goes nowhere, is decided. The form is not, and today a
secret that says nothing is sent as before.

### absent, masked, passed through

The three states a credential can be in as far as a shell is concerned.

| State | The shell has | Status |
| --- | --- | --- |
| absent | nothing | built: the default, since a kernel starts from an empty environment |
| masked | the name, set to a placeholder; the value is written in only on its way to the hosts the secret names | **planned** |
| passed through | the value, because the kernel's entry lists it (`env`, `pass`) | built |

## What a person looks at

### terminal

The command's own front end, and the front end of 1.0: it shows events as they commit and
answers a gate's ask.

### page

Three things. The `page` extension is the agent's page in a browser, served on `127.0.0.1`
while the host drives runs: a [front end](runs.md#front-end) on which a gate's question
can be answered, a prompt typed and a run stopped. The `viewer` add-on writes the same page
as files, which shows and cannot be answered through. And a read of the log comes in
*pages*.

### token (the page's)

The random part of the page's address, new each time it opens, without which every request
is refused. It is shown to the person and never recorded, since the agent's own tools can
read the log.

- **Not** a model's [token](runs.md#token-of-a-model).
