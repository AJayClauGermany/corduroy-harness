# The `corduroy` command

```text
corduroy [options]                 talk to the agent
corduroy [options] run <prompt>    one prompt, then exit
corduroy [options] continue        finish a run that was cut short or waits for an answer
corduroy [options] stop            end a run that was cut short or waits, without finishing it
corduroy [options] check           load the agent and say what it has, without a model
corduroy [options] sessions        list the sessions in the log
corduroy [options] sessions remove <name>
                                   take a session, and those it started, out of the log
corduroy [options] log             print the event log, or with --session one session's part
corduroy [options] report [N]      what the session's last run (or last N) did, with timings
corduroy [options] doctor          try the agent for real: its secrets, kernels and models
corduroy [options] acp             be driven over the Agent Client Protocol (a prototype)
corduroy init [vendor] [--secrets keyring|env]
                                   write the default agent file to edit
corduroy init --url URL --model NAME [--context N] [--kind KIND] [--key-env VAR | --key keyring]
                                   write it for a model served at URL (a prototype)
corduroy [options] secrets         list the agent's secrets and how each stands
corduroy [options] secrets set [name] [--hosts a,b]
                                   put a secret's value in the keyring, typed without showing
corduroy [options] secrets remove [name]
                                   take it out again
corduroy [options] login [name]    sign in for a secret that needs it (a ChatGPT plan)
corduroy [options] logout [name]   sign out again
corduroy codes [N]                 what each exit code of this command means, or what N does
corduroy help [command]            what each command does, and how a program drives them
corduroy --version                 print the version (and commit) of this build
```

From a checkout, `cargo corduroy <args>` runs the command built from that tree (the alias
already ends in `--`). Source:
[`crates/corduroy-cli/src/command.rs`](../../crates/corduroy-cli/src/command.rs).

## Options

| Option | Default | Meaning |
| --- | --- | --- |
| `--workspace <dir>` | the current directory | Where the agent works. `{workspace}` in the agent file, and where `.corduroy/` is kept. |
| `--agent <file>` | `<workspace>/corduroy.toml`, else the default agent | The [agent file](agent-file.md) to read. With none, the default agent asks a local Ollama and reads no key: see [`init`](#commands). |
| `--session <name>` | [see below](#which-session) | The session to run in. It is started if the log does not have it. A new name is lowercase letters, digits and `-`, in parts joined by `/`. |
| `--last` | | The session last spoken in, in place of `--session`: `corduroy --last` goes on with your last conversation. |
| `--model <name>` | the file's `model` | Ask this model instead. |
| `--provider <name>` | the file's `provider` | Ask this provider instead; it must be one of the file's `[providers.*]`, and a name that is not is refused with those it has. Give `--model` with it: each provider has its own names for its models. |
| `--progress stdout\|stderr` | `stdout` at a terminal, `stderr` when standard output is piped or a file | Where [progress](#what-is-shown-while-a-run-goes) is written while runs are driven (`run`, `continue`, the conversation). The agent's answers always go to standard output. |
| `--attach <picture>` | none | With `run`: a picture (`.png`, `.jpg`, `.gif` or `.webp`) sent with the prompt. May be given more than once. A model is sent it only if it [takes images](agent-file.md#providersnamemodelsmodel). A [prototype](../prototypes.md#x19-prototypes-switched-on-from-the-agent-file): the option's name and form are not promised. |
| `--id <id>` | none | With `run`: the prompt's message id. A prompt given again with an id the session already holds is not run again (with no `--session`, an id any session of the log holds): the command says which event holds it, records `message/repeated`, and exits 0. For a program that may send the same prompt twice, after a timeout say. |
| `-h`, `--help` | | Print the [help](#commands), or with a command (`run --help`, `--help run`) that command's part of it. |
| `-V`, `--version` | | Print the version, and the commit a [ready-made build](../how-to/install-a-build.md) was made from. |

### Which session

A [session](../../GLOSSARY.md#sessions-and-runs) is one conversation. Where neither
`--session` nor `--last` says which:

| Command | Session |
| --- | --- |
| none (the conversation), `run` | A new one, which knows nothing of the others. Its name is said first: `session 20261227-035512-7f3a9c`. |
| `continue`, `stop` | The last one spoken in that has a run to finish or end. |
| `report`, `sessions branch` | The last one spoken in. |
| `log` | All of them. |

The name says when the session was made, in UTC, and ends in six random hexadecimal digits,
so names sort by age and two made at once differ. If an earlier session has a run that has not
ended, a new one says so and leaves it alone. A sub-agent's session counts as the one that
started it. In a log from before 27 December 2026 the default was one session, `main`: it is
still there (`--session main`).

## Commands

No run is driven (`run`, `continue`, the conversation) while a part of the agent did not
start: an add-on, an extension, a kernel, a secret or an MCP server. Any of them may have
been a [gate](../../GLOSSARY.md), and without it nothing would ask what it was there to ask,
so the command says which did not start and exits 1 without asking the model. A provider
the loop does not ask is the one exception: the agent can do without it, and `check` lists
it. `check` says why each did not start.

Every command that loads the agent says, before anything else, what a kernel was asked to
hold and does not, a line each beginning `! kernel <name> holds less than it was given`:
on Linux, that a [confined shell](agent-file.md#kernelsname) cannot keep its `read_only`
paths from being written, and its network, where `network = "unconfined"` let it start
unconfined.

**(none)** Talk to the agent, in a [new session](#which-session) unless `--last` or `--session`
says another; a run that one was left in is finished first. Then reads prompts until end of input or `/exit`. Typed commands:

| Typed | Does |
| --- | --- |
| `/help` | list these |
| `/tools` | list the tools, with the first line of each description |
| `/belts` | list the [tool belts](../glossary/tools.md#tool-belt) (a prototype), each with its level, what it offers and what it holds back |
| `/belts <name> <level>` | turn a belt to `none`, `read-only` or `full` until the command ends; the agent file is not written, and a level changed there later wins |
| `/sessions` | list the sessions, the current one starred |
| `/session <name>` | switch to a session, starting it (as a child of the current one) if it is new, under a name as `--session` takes |
| `/exit`, `/quit`, Ctrl-D | leave |
| `/<name>`, `/<plugin>/<name>` | with [`chat_commands = true`](agent-file.md#experimental) (a prototype), a command a plugin offers, which `/help` lists; the longer form always works, and is the one needed where two plugins offer a name or the command has it |

Before each run it reads the agent file again (so does `acp`): a changed add-on entry or
`[tools]` line is put in place, other changes are said to wait until the agent starts again,
and a bare name that moved to another tool is shown with a `!` line
([how-to](../how-to/replace-a-shipped-tool.md#what-is-checked)).

**`run <prompt>`** Run one prompt to its end. The words after `run` are the prompt. If the
session has an unfinished run, that is finished first. If that run still waits for an
answer once standard input has given what it has, the prompt is kept: it is recorded as a
`message/waiting`, the command says `! the prompt is kept: …` and exits 7, and the prompt
begins the next run when that one ends (`continue` takes it on). A run that is
[stopped](#commands) begins nothing: the kept prompt then waits until the session is
spoken to again.

A run that waits for a signal a plugin of the agent will bring (a task handed to a
[connected harness](agent-file.md#experimental), a prototype) is stayed with: `run`,
`continue` and the conversation wait for it, since leaving would end the connection it is
to come on. Ctrl-C while a run only waits leaves it waiting, in the log, and the command
exits 7.

**`continue`** Pick up the session's unfinished run: one cut short by a crash or a killed
process (each time counted as a restart; past five the run fails), or one waiting for your
answer to a gate, which is asked again. Answers are read from standard input, a line each;
a program that gives them names the question each is for
([Answering a question by its id](#answering-a-question-by-its-id)).

**`stop`** End the session's unfinished run without finishing it. Says whether there was one.
It cannot reach a run that another `corduroy` is working on, since that process holds the
log: such a run is stopped where it is driven, with Ctrl-C, or SIGINT sent to that process,
which records the stop and exits 130. The error says so.

**`check`** Load the agent, every plugin included, and print the agent file it read, its
model, log, providers, kernels, gates, decision points, front ends, layers and
tools, without calling a model. An agent that has prototypes switched on says so, a line
beginning `trying` for each ([`[experimental]`](agent-file.md#experimental)), with a `belt`
line for each tool belt (its level, what it offers and what it holds back), a
`narrow` line for each
pattern of a grant whose `*` reaches one level ([Grants](agent-file.md#grants)), and an
`unheld` line for each thing a kernel does not hold. Lists plugins that did not start, and
exits non-zero if any did not.

- `agent` is the file that was read, or says that there is none and this is the default
  agent. With more than one agent file about, this is the line that says which one a
  change has to go in.
- `fronts` is what you reach the agent through besides the terminal: `page` where the
  [`page`](agent-file.md#extensionsname) extension is turned on, `none` where it is not.
  `check` serves nothing; the page opens when a run is about to go.
- `layers` is what takes part in the steps of a run
  ([layer](../glossary/loop.md#layer)), in the order it is asked: `compaction-layer`, which
  every agent has, and what extensions add.
- `tool` lists each tool by the name the model is offered, with `(read-only)` for one that
  only looks and, for a bare name the agent file gives, the tool it is
  (`(= pi-tools__read)`; [`[tools]`](agent-file.md#tools)).

**`sessions`** List the sessions in the log, oldest first where you did not name them, each
with the session it was started from and the start of what was first said in it. One with a
made name (or `main`) that nothing was said in is left out. Like
`log` and `report`, it reads the log [alongside](#reading-the-log-alongside-a-run) whatever
process writes it, and writes nothing.

**`sessions branch <name> [event]`** Start the session `<name>` as a branch of `--session`
(the [last one](#which-session) unless said): it begins with the conversation that session held once the event of
that number was stored, or as it stands now where none is given, and goes its own way from
there (`corduroy --session <name>`). The session it came from is not touched. An event can
begin a branch only where the conversation is whole: after an answer of the model's or a
run's end, and not between a tool call and its result. `corduroy log` shows the events'
numbers. A [prototype](../prototypes.md#x8-a-session-that-branches-from-another): the
command, and what a branch is in the log, are not promised.

**`acp`** Be driven by a program that speaks the
[Agent Client Protocol](https://agentclientprotocol.com): an editor, another agent
harness, a script. The command reads JSON-RPC, a message to a line, on standard input and
writes it on standard output, and stays until its input ends; whatever else it says goes
to standard error. A [prototype](../prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol):
the command and what it speaks are not promised.

| The client sends | The agent |
| --- | --- |
| `initialize` | says it speaks version 1, and what it can do |
| `session/new` | starts a session, named `acp-1`, `acp-2` and so on |
| `session/load`, `session/resume` | takes up a session the log holds; `load` first tells the client everything said in it |
| `session/list` | lists the sessions a person started |
| `session/prompt` | runs it: text, pictures and resources as what the person says. Answered when the run ends, with `stopReason` (`end_turn`, `max_tokens`, `max_turn_requests`, `refusal` or `cancelled`) and, beside it under `_meta.corduroy.status`, the ending as a `run/end` has it. A run that failed is answered with an error |
| `session/cancel` | asks the run to stop |

While a run goes the client is sent `session/update`: what the model writes as it writes
it (`agent_message_chunk`, `agent_thought_chunk`), and each tool call as asked for,
running and done (`tool_call`, `tool_call_update`). A gate's question is sent as
`session/request_permission`, with two answers, allow and reject, each for that call
alone; anything but the allow is a no.

- *One workspace.* A session works where the command was started (`--workspace`), and a
  `cwd` that is another directory is refused, with where that is.
- *The agent file's servers.* MCP servers a client hands a session are not connected: the
  answer to `session/new` says so under `_meta.corduroy.mcpServers`.
- *Its own tools.* The client's files and terminals (`fs/*`, `terminal/*`) are not used.
- *One run at a time.* A prompt for a second session runs when the first run has ended or
  waits.
- *When the client leaves,* a run it was waiting for is asked to stop, a run that waits
  for an answer stays waiting in the log, and the command exits 0.

The front end that answers is an extension (the kind `x-acp-agent`), which the command
adds under the name `acp` unless the agent file has one of that kind. What a client does
is in the log with that name as `via`.

**`experiments`** List the switches of the agent file's
[`[experimental]`](agent-file.md#experimental) table: for each, whether this agent has it
on, the open question it is one answer to, what the key takes and what it does. The agent
is not put together for this. Nothing it lists is promised.

**`sessions remove <name>`** Take the session out of the log, with every session started
from it (sub-agents and sessions switched to from it), and say which went. The log is
written again without their events and with a `session/removed` marker for each, then put in
place of the old one in one step, so a crash leaves one or the other. Nothing else in the
log changes: add-ons' state, other sessions and the events about the agent itself stay. The
agent is not put together for this, and no other `corduroy` may have the log open. It cannot
be undone.

**`log`** Print every event in the log, one per line, with the time it was stored (UTC, to
the millisecond). With `--session <name>`, only that session's events and those of the
sessions it started. See [Events](events.md) for how to read a line. The first lines each process writes are its
`process/start`: what program, version and platform wrote what follows.

**`report [N]`** Print what there is to hand to whoever looks into a problem, about the
session's last run, or its last `N`: the version, what `check` prints (or, where the agent
cannot be put together, such as while another `corduroy` holds the log, a line
`agent     not put together here: …` saying why), and for each run

- how it ended and how long it took;
- what wrote it (the `process/start` before it);
- what it waited on, a line each with how long: every request to the model (provider,
  model, how many messages and tools, then the tokens and why it stopped, or the failure),
  every tool call, and every question a gate put to a person;
- every event stored while it went, with the time it was stored, the time since the run
  began and the time since the event before. Payloads are cut at 1000 characters, and a
  model's thinking is shown without the signature it carries; the log has them whole.

Under the run's first lines, `used` adds up what its model requests took: how many answered,
and the tokens in and out over all of them, the sessions it started included.

Nothing is asked of a model, and the keys are not in it: the log never holds a secret's
value. It does hold what you typed and what the tools returned, so read it before you send
it. `corduroy report > report.txt` keeps it as a file. Model requests are timed in runs
made by a build that records `model/request`; older runs show the rest.

**`help [command]`** Print what each command does, the options, and how a program drives
the command (what goes to standard output, the exit codes, answering a gate, the log), on
standard output, exiting 0. With a command, that command's part: its forms and what more
there is to know about it. `corduroy <command> --help` is the same. A word that names no
command is refused with exit 1, as is a command given in a form it does not take, which is
told the forms it does.

**`doctor`** Try the agent for real, part by part, and say what works. The two are kept
apart on purpose: `check` says what the agent *has*, and asks nothing of the outside;
`doctor` says whether it *works*. Beyond loading the agent, `doctor`

- sees whether each credential can be had, as `secrets` does;
- runs one command (`echo`) in each kernel;
- asks each model the agent names one short question, with how long the answer took and the
  tokens it used: the loop's model, and every model an enabled add-on's `llm` grant names
  outright (so a `reviewer` is tried too).

```text
✓ agent    /home/you/project/corduroy.toml: everything it lists started
✓ secret   anthropic (keyring, for provider main): in the macOS Keychain
✓ kernel   shell: ran a command in 9 ms
✗ model    main/claude-sonnet-5-5: the model failed: … Status: 401 Unauthorized. …
1 of the 4 parts tried is not working
```

It exits non-zero if anything failed. The questions cost a few tokens each; nothing of them
is a run, so the log gains only the `process/start` every command writes. A failure that is
a ChatGPT plan's is followed by what to do about it, as after a run.

**`init [vendor] [--secrets keyring|env]`** Write the default agent to
`<workspace>/corduroy.toml`, and say what to do next. Refuses if the file exists.

- *Whose model.* `vendor` is `anthropic`, `openai`, `chatgpt` (OpenAI's models, paid by a
  [ChatGPT plan](../how-to/connect-a-model.md#a-chatgpt-plan-instead-of-an-api-key)) or
  `ollama`. Left out, it is chosen from the environment: Anthropic if `ANTHROPIC_API_KEY` is
  set, else OpenAI if `OPENAI_API_KEY` is set, else a local Ollama. With both keys set, it
  also writes a second provider, `reviewer`, and turns the `review` add-on on, which asks the
  other vendor's model.
- *What it can do.* Nine tools: files, a shell, searching, a web page and the date. The other
  [shipped add-ons](shipped-add-ons.md) are in the file and off, each turned on by taking out
  its `enabled = false`.
- *Where its keys come from.* Each provider names a `[secrets.<name>]` entry (`anthropic`,
  `openai`, `chatgpt`). The entry is of `kind = "keyring"` where this machine has a
  keyring, and reads the environment variable (`env = "ANTHROPIC_API_KEY"`) where it has
  none: a server nobody is logged in to, a container. `--secrets keyring` or `--secrets env`
  says which; the keyring asked for on a machine without one is refused, and nothing is
  written in its place. A ChatGPT sign-in is kept in the keyring, or without one in a file
  of your own, which the entry then says (`keep = "file"`).

`init` writes where a key comes from, never the key. It prints the command that puts it
there (`corduroy secrets set anthropic`, or `corduroy login chatgpt`) and, when the vendor's
variable is set where you ran it, a line that copies it in.

**`init --url URL --model NAME [--context N] [--kind KIND] [--key-env VAR | --key keyring]`** Write the
default agent for a model `init` is told of: one served at `URL` (the provider's
`base_url`, such as `http://127.0.0.1:8080/v1`) under the name `NAME`. `KIND` is the
provider kind, `openai-compatible` unless said, or `anthropic-compatible`, `openai`,
`anthropic` or `ollama`. `NAME` is written everywhere the agent names a model, so nothing
is left to change by hand. `N` is how many tokens the server gives the model at once
(llama.cpp's `--ctx-size`), written as its
[`context_tokens`](agent-file.md#providersnamemodelsmodel): a long conversation is
summarised, and what tools return is cut, to stay within it. Left out, `init` says so and
leaves the line to fill in. A key is read from the variable `VAR` or, with
`--key keyring`, from the keyring as the secret `main` (`corduroy secrets set main` puts
it there); with neither, the server is asked without one. Not together with a vendor's
word. A [prototype](../prototypes.md#x22-an-agent-written-for-a-model-init-is-told-of): the
options are not promised.

The agent used when there is no agent file is the same one for Ollama: it asks a model
served on this machine (`qwen3`), names no secret and reads no key, whatever the environment
holds. A key in a variable is used only by an agent file that says so, and `init` is what
writes one. A run of that agent begins by saying which agent it is, and one that fails (no
Ollama here, or no such model) says to run `corduroy init`.

**`secrets`** List every credential the agent names and how it stands, without reading one
out: each `[secrets.<name>]` entry with its kind and what uses it, then each provider that
names no secret and reads a variable of the environment.

```text
✓ anthropic (keyring, for provider main): in the macOS Keychain
✓ chatgpt (chatgpt, for provider plan): signed in as you@example.com, kept in the macOS Keychain; its token is good for 52 more minutes
✗ github (env, for MCP server github): $GITHUB_TOKEN is not set
✓ provider reviewer (no secret named): reads $OPENAI_API_KEY from the environment, which is set
```

It exits non-zero if one cannot be had, and each such line says what to do. The agent is
not put together for this. On macOS, a copy of `corduroy` other than the one that put an
item there may be asked before it is let to look, as it is before it uses it.

**`secrets set [name]`** Put the value of a [keyring](agent-file.md#secretsname) secret (one
of `kind = "keyring"`, or that says nothing of where it comes from) into the system's
keyring. It asks for the value and does not show it as you type
or paste; the spaces and line end around it are dropped. With the value piped in, it reads
one line and asks nothing, which is how a key is moved out of the environment:

```bash
printenv ANTHROPIC_API_KEY | corduroy secrets set anthropic
```

The value goes from you to the keyring: it is in no agent file, no log, and nothing the
command prints. `name` may be left out where the file has one such secret. A secret of
another kind is refused, with where its value goes instead. The keyring is your own, not
the workspace's: every agent of yours that names a secret alike reads the same item
(service `corduroy`, account the secret's name).

With `--hosts`, the host names the value may be sent to are kept beside it, separated by
commas, each a host name or a pattern over them (`--hosts api.anthropic.com`, `--hosts
"*.example.org,api.example.com"`), with a port where it is not HTTPS's own
(`git.example.org:8443`); `--hosts ""` names none. A provider, an MCP server or an
add-on's request is then refused the secret for any other host name, whatever the agent file
that names it says, and `corduroy secrets` lists where it goes. A value put in without
`--hosts` is sent as before, over HTTPS or to this machine
([Secrets](agent-file.md#secretsname)). This is a
[prototype](../prototypes.md#x1-a-secret-lists-the-host-names-it-may-go-to) of a decision whose
form is still open, and may change.

**`secrets remove [name]`** Take that value out of the keyring, and say whether there was
one.

## What is shown while a run goes

What the agent **answers** (what the model says without asking for a tool) is written to
standard output. Every other line below is **progress**. At a terminal progress is written
to standard output as well, in the order things happen. Where standard output is a pipe or a
file, progress goes to standard error, so a program that reads the command's output reads
the answer and nothing else; `--progress stdout` or `--progress stderr` says which,
whatever the output is. Commands that drive no run (`check`, `log`, `report` and the rest)
write what they were asked for to standard output.

At a terminal, where the answers and the progress are written to the same place, what the
model says appears as it writes it and is not written again when it is finished. Where they
are written apart (a pipe, a file, `--progress stderr`), each thing it says is written
whole, once it is finished.

| Line | Means |
| --- | --- |
| text | what the model said: an answer, or, with a tool call, progress |
| `  … thinking` | at a terminal: the model is thinking before it answers. Said once for an answer; what it thinks is not shown |
| `  ↻ the model is asked again: the answer starts over` | at a terminal: the request failed part-way and is made again, so the text above it is not the answer |
| `▸ tool {input}` | the model called a tool |
| `  ✓ output` / `  ✗ output` | the tool returned / failed (the model sees the full text) |
| `the agent's page is at http://127.0.0.1:<port>/<token>/ …` | before a run, where the agent file has a [`page`](agent-file.md#extensionsname) extension: the address to open in a browser. It is a new one each time, it lets in whoever has it, and it is never written to the log |
| `? tool {input}`, `<gate> asks (<id>): reason`, then `allow? [y/N, or a reason to refuse]` | a gate asks you; `<id>` is the tool call's, by which [a program names the question](#answering-a-question-by-its-id). `y` runs the call; Enter or `n` refuses it; any other text refuses it and is the reason the model is given; Ctrl-D leaves the run waiting. With a page, the question is on it too, and the first answer given, here or there, is the answer |
| `  ✓ allowed on <page>` / `  ✗ refused on <page>: reason` | the question was answered on the page; what you were typing here goes to the next one |
| `› prompt (typed on <page>)` | in a conversation, a prompt was typed on the page; its run is shown as one typed here is |
| `  … kept until its time comes: prompt`, later `› prompt` | with [`queue`](agent-file.md#experimental) on (a prototype): a prompt was typed on the page while a run was under way, and was kept; then its time came and it was said |
| `■ stopping, as asked on <page>` | the run was stopped on the page |
| `  ✗ denied by <gate>: reason` | a gate refused the call |
| `  ! <add-on> was refused <capability> on <resource>` | an add-on asked for something its grant does not reach |
| `  [plugin:<name>] message` | an add-on wrote to its log |
| `  ! plugin <name> failed: reason` | a plugin could not start |
| `  ! add-on <name> stopped: it trapped too often` | an add-on trapped more often than it is restarted, and is stopped until reloaded |
| `  ↻ picking up a run that was cut short` | a restart |
| `! the prompt is kept: …` | `run` was given a prompt for a session whose run still waits for an answer: the prompt is in the log as a `message/waiting`, and begins the next run when that one ends |
| `  [<session>] …` | a line from a sub-agent's session |
| `no corduroy.toml here: this is the default agent, …` | before a run, when there is no agent file: the model is one Ollama serves on this machine, no key is read, and `corduroy init` writes an agent for another |
| `Using ChatGPT plan. Manage usage: <address>` | before a run, when the model's provider is paid by a [ChatGPT sign-in](agent-file.md#secretsname): whose account the run is on, and where to see and limit what it uses |
| `stopped: the turn limit was reached` | the run reached `max_turns`; likewise `the time limit` (`max_seconds`) and `the model had written all it may in one run` (`max_output_tokens`) |
| `  ! the answer was cut off at the most the model may write: …` then `cut off: …` | the model's answer stopped at its `max_tokens`, so the run did not finish: say "go on", or raise the limit |
| `the run failed: …` | the run ended as failed, with why. Where the service's own answer came quoted as JSON, its message and its code are shown in its place; the log has the reason whole |
| a line after `the run failed: …` | when such a run fails for a reason that is the plan's (its usage limit, a sign-in no longer accepted, something a plan does not pay for): what you can do about it. Where OpenAI's reason carries no code, the line is a guess and says "if" |

### Reading the log alongside a run

One process writes a workspace's log. A second `corduroy` that would write it, to drive a
run, `stop` one, or `check` or `doctor` the agent, is refused while the first runs, with
`… another process holds it, and a log has one writer at a time`, and which process last
opened it (its id, which each process records in its `process/start`; a
[prototype](../prototypes.md#x23-the-process-that-holds-the-log-is-named)). Two agents at
once are two workspaces, or two agent files whose [`log`](agent-file.md) differs: a session
of its own does not make room for a second process. `log`, `sessions` and `report` only read: they read every commit stored whole,
whichever process is writing, and change nothing, so a program that started a run can
follow it from another. On Windows the writer's lock keeps other processes from reading the
file too, so there they work only while no other `corduroy` has it open. A log kept as a
[folder](agent-file.md#experimental) (a prototype) is read by putting the agent together, as
before.

### Answering a question by its id

A line typed at a question answers the question being asked. A program that pipes answers
in cannot see which question that will be, so a line may say: `@<id> y`, `@<id> n` or
`@<id> <reason>` answers the question about the tool call `<id>` and no other. If that
question is among those waiting it is answered, whichever is being asked; if it is not,
nothing is answered, the line is said to have matched no question, and the next line is
read. The id is the tool call's, shown in the question (`approval asks (call_1): …`), in the
line that ends a waiting run (`waiting for 1 answer(s),
about call_1`), and in the log as the `id` of the `gate/decision` that asked.

```bash
printf '@call_1 y\n' | corduroy continue
```

A run left with questions unanswered exits 7 and waits in the log.

**Ctrl-C** while a run goes asks it to stop: the running tool is told, calls not yet begun do
not run, and the run ends as stopped. A second Ctrl-C leaves at once, and the run is
unfinished until `continue` or `stop`.

## Exit codes

What `run` and `continue` exit with says how the run ended, so that a program which started
the command (a script, or another agent through its shell tool) can tell the endings apart
without reading the log. Each ending has a number of its own, and a number keeps its
meaning: a new ending takes a new number.

| Code | Ending | When |
| --- | --- | --- |
| 0 | `finished` | the run ended with the model's answer, or with nothing left to do; or the command did what it was asked |
| 1 | `failed` | the run failed (the model could not be asked or gave no answer, or the run was picked up too often); `check` found a plugin that did not start, which also keeps `run`, `continue` and the conversation from starting; any error of the command itself, said on standard error after `corduroy: ` |
| 3 | `turn-limit` | the model was still working at [`max_turns`](agent-file.md#top-level-keys) |
| 4 | `time-limit` | the model was still working at `max_seconds` |
| 5 | `output-limit` | the model was still working when it had written `max_output_tokens` |
| 6 | `cut-off` | the model answered, and the answer stopped at the most it may write in one answer (`max_tokens`), so it is not whole |
| 7 | `waiting` | the run is not over: it waits, in the log, for an answer to a gate's question or for a signal. `continue` takes it on; `stop` ends it |
| 130 | `stopped` | the run was stopped, by Ctrl-C or `stop` (as a program interrupted from the keyboard exits) |

The names are the `status` of the run's [`run/end`](events.md) event, except `waiting`: a
run that waits has no `run/end` yet. Code 2 is left free, since shells and many commands
give it to a mistake in how they were called; so are 126 to 165, which are the shell's and
signals'. After 3, 4 and 5 what the run did is done and recorded, and another `run` in
that session (`--last`) goes on in the same conversation.

**`codes [N]`** Print that table as the command itself has it, one line a code (number,
ending, meaning), or the one line for code `N`. It reads no agent file. It is there for
whatever drives the command: an agent that ran `corduroy` through a shell and got 6 back
can ask `corduroy codes 6` what that was and what to do next.

**`login [name]`** Sign in for a secret of the agent file whose kind is signed in to: a
[`kind = "chatgpt"`](agent-file.md#secretsname) secret, which is a ChatGPT plan. A key is
not signed in to: for a `kind = "keyring"` secret, `login` says to use `secrets set`. It
opens
the browser at OpenAI's sign-in ("Continue with ChatGPT"), prints the address in case it
does not open, and waits up to five minutes for you to come back to it; the answer arrives
on `127.0.0.1` (port 1455, or another if that one is taken). The first sign-in registers
this tool for your account; later ones reuse that registration. What is kept is in your
keyring, or, where the entry says `keep = "file"`, in your own configuration directory
(see [Files](#files)), so every workspace whose agent names a secret of the same name shares
the sign-in. A sign-in still in the file an earlier build kept it in is moved into the
keyring, without the browser. `name` says which secret, where the file has
several. The agent is not put together for this.

**`logout [name]`** Revoke that sign-in with OpenAI and remove what was kept.

## Files

| Path | What |
| --- | --- |
| `<workspace>/corduroy.toml` | the agent file, unless `--agent` names another |
| `<workspace>/.corduroy/log.jsonl` | the event log (the agent file's `log` moves it) |
| `<workspace>/.corduroy/log/` | the event log as a folder, where the agent file says [`store = "folder"`](agent-file.md#experimental) (a prototype) |
| `<workspace>/.corduroy/cache/` | compiled add-ons, so a second start is fast |
| `<workspace>/.corduroy/skills/`, `memory/` | what the `skills` and `memory` add-ons keep, where the agent file turns them on |
| `<workspace>/.corduroy/viewer/` | the [`viewer`](shipped-add-ons.md#viewer) add-on's page of the log, as files, for when `corduroy` is not running: open `index.html` in a browser. A copy of the log, which add-ons granted the workspace can read |
| `~/.config/corduroy/` (`$XDG_CONFIG_HOME/corduroy`; on Windows `%APPDATA%\corduroy`) | what is yours whatever you work on: `chatgpt/<secret>.json`, a ChatGPT sign-in (readable by you alone) where its entry says `keep = "file"`, and `host-id`, a random name for this computer that the sign-in sends |
| your keyring, service `corduroy` | the values of `kind = "keyring"` secrets, each under its secret's name, and the ChatGPT sign-ins kept there, as `chatgpt-sign-in.<secret>`: in the macOS Keychain (Keychain Access shows them), the Windows Credential Manager (as `<name>.corduroy`) or the Secret Service on Linux (`secret-tool search service corduroy`) |

The agent file, the log, the cache and your own configuration directory are out of reach of
every add-on's `fs-read` and `fs-write`, whatever its grants say.

## Environment

| Variable | Used for |
| --- | --- |
| `ANTHROPIC_API_KEY`, `OPENAI_API_KEY` | `init`'s choice of model, and the key of an `anthropic` or `openai` provider in an agent file that names no `secret` for it. Never read without an agent file. |
| `CORDUROY_ADD_ON_PATH` | more directories to find add-ons in, separated as `PATH` is, searched before the `add-ons` directory beside the program |
| whatever `api_key_env`, `[secrets.*] env` and `bearer_token_env` name | keys and secrets the agent file refers to |
