# Glossary: the command and the agent file

Part of the [glossary](../../GLOSSARY.md). The words a person meets at the terminal and in
`corduroy.toml`. *Agent file* and *workspace* are in the [top-level
file](../../GLOSSARY.md#an-agent-on-disk). Every command and key is in the [command
reference](../reference/cli.md) and the [agent file reference](../reference/agent-file.md).
`secrets set` and `login` are under [secrets](secrets.md#secrets-set-login), and
`sessions remove` under [removal](log.md#removal).

## The command

### command

The `corduroy` binary (`crates/corduroy-cli`): the shipped host. "The command" in the docs
is always this program. Its subcommands are *commands* too (`check`, `doctor`).

- **Not** a shell command the model runs in a kernel, and not a
  [chat command](#chat-command).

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

### init

Writes the default agent to `corduroy.toml`, saying where its keys come from. It is the one
command that looks at the environment to choose a vendor, because the person runs it.

- **Prototype:** told where a model is served and what it is called (`--url`, `--model`),
  it writes the agent for that model and looks at nothing.

### acp

The command that is driven by a program in place of a person: it loads the front end
that speaks the [Agent Client Protocol](front-ends.md#agent-client-protocol) and stays up
until its client leaves. A **prototype**. It is the only command whose standard output is
not the command's own.

### chat command

A line typed in a conversation that begins with `/` and is the command's, not the model's:
`/help`, `/tools`, `/sessions`, `/session <name>`, and `/exit` or `/quit`. With a switch on, a
plugin may offer some too (a **prototype**,
[X47](../prototypes.md#x47-chat-commands-a-plugin-offers)): it answers with text to show, or
with a message that is said as the person's.

- **Not** a tool: the person types it, the model is not told of it, and no gate is asked.

### saved prompt

A **prototype**. A prompt kept as a file, which the add-on `saved-prompts` offers as a
[chat command](#chat-command) of the file's name.

- **Not** a [prompt part](plugins.md#prompt-part): it is said once, as a message, when it is typed.

### answer and progress

What the command writes while it drives a run is one of two things. The agent's *answer*
is what the model says without asking for a tool, and always goes to standard output.
Everything else said on the way is *progress*: tool calls and their results, a gate's
question, how the run ended. Progress goes to standard error when standard output is not a
terminal.

- **Not** a person's [answer](gates.md#answer-a-persons) to an ask.
- **Not** a `model/progress` [checkpoint](models.md#checkpoint).

### exit code

What `run` and `continue` exit with, so that a program which started the command can tell
how the run stands without reading the log: 0 finished (and yielded), 1 failed, 3
turn-limit, 4 time-limit, 5 output-limit, 6 cut-off, 7 waiting, 130 stopped. Each is an
[ending](runs.md#ending) except 7: a waiting run is not over. A number keeps its meaning,
and a new ending takes a new number. `corduroy codes` prints the table.

## The agent file

### entry

One named table of the agent file: `[providers.main]`, `[kernels.shell]`,
`[secrets.github]`, `[mcp.fetch]`, `[extensions.<name>]`, or one `[[add-ons]]` item. Every
entry but a provider is built from an [extension kind](plugins.md#extension-kind), and a
`[[add-ons]]` entry is an add-on with its grants.

- A registry also has *entries*: what is registered under each name.

### read again (the agent file)

What the command does before each run it drives while it stays up: it reads the agent file
and puts in place what changed of its `[[add-ons]]` and `[tools]` (`Agent::read_again`),
and says what else changed, which waits until it starts again. **Built.** Never inside a
run.

### kind

A word with several uses, each a closed or growing list of names.

| Kind of | Says | Examples |
| --- | --- | --- |
| extension | which compiled-in extension an entry is built from | `shell-kernel`, `mcp`, `page` |
| kernel entry | which kernel; `<kind>` builds `<kind>-kernel` | `shell`, `powershell` |
| secret entry | where the value comes from; `<kind>` builds `<kind>-secret` | `keyring`, `env`, `chatgpt` |
| provider entry | which protocol the provider speaks | `anthropic`, `openai-compatible` |
| content | what a model takes or returns | `text`, `image`, `pdf` |
| failure | why a model gave no answer | `rate-limit`, `timeout` |

- **Not** the [five kinds of contribution](plugins.md#kinds-of-contribution), which are
  what "the kinds are closed at five" refers to.

### key

Two things: a key of an entry in the agent file (`kind`, `base_url`), which from 1.0 is only
ever added and never renamed, and an API key, which is a
[credential](secrets.md#credential). An unknown key of the first sort is an error, so a
misspelt grant is never silently ignored.

### placeholder

`{workspace}`, `{data}` or `{home}` in any string of an agent file, filled in when the file
is read. `{data}` is `{workspace}/.corduroy`.

- **Not** a waiting call's [placeholder](runs.md#placeholder-of-a-waiting-call).

### default agent

The agent `corduroy init` writes, and the one used when there is no agent file. With no
file it asks a model served on this machine by Ollama, names no secret and reads no key,
whatever the environment holds. It lists the shipped add-ons and turns on those an agent
needs to work in a workspace (the [core tools](tools.md#core-tools), seven), with `approval` in `smart` mode; the rest are off,
a line each from being on.

- **Not** the agents under `examples/`: they turn on more of the shipped add-ons, or fewer,
  and set their own modes.

### data directory

`.corduroy/` in the workspace, `{data}` in an agent file: where the log, the compiled-code
cache and what the default agent's add-ons keep (skills, memories, the viewer's page) live.

### switch

A key of the agent file's `[experimental]` table: it turns one
[prototype](../../GLOSSARY.md#how-settled-something-is) on for that agent, so that an
answer still open is tried by use (`tool_seconds`, `queue`, `store`). Every switch has a
value that turns it off, and with the table left out none is on. `corduroy experiments`
lists them, and `corduroy check` says `trying` for each that is on. **Prototype**: the
table and every key in it are promised to nobody, where every other key of the file is
only ever added.

- **Not** a `--option` of the command line, and not a session switched to with `/session`.
- A switch is how a [trial](project.md#trial) from T9 on is tried: the two ways are the
  key set and the key left out.

## Whose it is

### account level, project level

**Planned.** The two places things are kept. The *account level* is the person's, outside
every workspace and out of reach of every shell and add-on: their own agent file, their
answers, the packages they promoted, and for each workspace its log and its cache. The
*project level* is the workspace's: `corduroy.toml` and `.corduroy/`, with what the agent
builds there.

- Built today: the person's own directory (`$XDG_CONFIG_HOME/corduroy` or
  `~/.config/corduroy`, and `%APPDATA%\corduroy` on Windows), which holds a sign-in kept as
  a file and is a protected path.

### request (of a workspace or a package)

**Planned.** Something that asks for authority and has none until a person says yes. A
workspace's agent file is a request until the person accepts it, and what a package's
manifest wants is a request.
