# Trials: things to try, and what to say about them

Some of the [open questions](open-questions.md) are easier to answer after using a thing
than before. Where the code can offer both answers at once, it does, and this page says how
to try each. A trial is a question, the ways to try it with the exact commands, what to
look at, and a line for what you found.

**To give feedback, write on the *Found* line** and commit the page, or just say it by its
number ("T5: every request, I rotate keys while a chat is open"). A trial that has its answer is deleted
from this page: the answer is written where it belongs ([Design](design.md), the
[reference](README.md#reference)), the way that lost is taken out of the code, and the open
question it hangs off is updated or removed.

Nothing here is a promise. The names and defaults on trial are the ones marked as not final
in [How people meet it](design.md#how-people-meet-it). From T9 on, a trial is a
[prototype](prototypes.md#switching-them-on) that a key of the agent file's
`[experimental]` table turns on: the two ways are the key set and the key left out (or set
to the value that turns it off), and `corduroy experiments` says which an agent has. T17
and T19 are commands, tried beside the commands there were. A trial keeps its number, so a gap is
one that was answered: T1 (`init` puts keys in the keyring, and what it prints is enough),
T2 (`secrets set` puts a value in; `login` is for what is signed in to), T3 (a sign-in is
kept in the keyring unless its entry says `keep = "file"`), T6 (`doctor` is a command
of its own, under that name) and T8 (both sums stay: a run's end holds what its own session
spent, and `corduroy report` adds up what a run started).

## Before you start

A scratch folder keeps the trials away from real work:

```bash
mkdir -p ~/corduroy-trials && cd ~/corduroy-trials
```

From a checkout, `corduroy` below is `cargo corduroy --workspace ~/corduroy-trials` (run
`cargo add-ons` once first). To start a trial over, remove `corduroy.toml`.

Two commands answer "is it working" for every trial:

```bash
corduroy secrets          # is each key or sign-in there? nothing is read out
```

```bash
corduroy doctor           # each key, each kernel, one short question to each model
```

Both are safe to paste into feedback: neither prints a secret.

For the trials from T9 on, the thing to compare is what a run did with the key and without
it. Three commands show that, and all three read the log, so they cost nothing:

```bash
corduroy experiments      # every switch, and which this agent has on
```

```bash
corduroy report           # the last run: each request and tool call, how long, how many tokens
```

```bash
corduroy log              # every event, with the numbers `sessions branch` takes
```

A model on this machine makes them cheap to repeat (`scripts/local-model.sh start`, then
`--agent examples/small-model/corduroy.toml`, which has the switches for a small model
on); `examples/haiku/corduroy.toml` is the same for a small hosted model. One run each way
says little about a model that does not answer the same way twice: try a thing a few times
before writing down what it does.

**Where it has been run.** For real against the Secret Service (GNOME Keyring) on Linux
and, by hand, against the macOS Keychain: `init`, `secrets set`, `doctor`, a run, and a
ChatGPT sign-in moved into the keyring. CI keeps, reads and removes an item in the real
keyring on Linux, macOS and Windows. The command itself has not been used on Windows.

---

## T0. Does macOS ask after a rebuild?

*Answers:* how a build from a checkout lives with the Keychain, which decides what the
how-to says and whether reading a secret once for a run is enough
([T5](#t5-read-once-for-a-run-or-for-every-request)). The Keyring lets the program that
put an item in read it back unasked. A build made again after a change should be, to the
Keyring, another program, and be asked: that is the part nobody has seen yet.

Put a key in with one build, change anything in the code, build again, and read it:

```bash
cargo build -p corduroy-cli && corduroy secrets
```

*Look at:* whether macOS asks to let `corduroy` use the item; whether "Always Allow" lasts
until the next rebuild; whether an [installed build](how-to/install-a-build.md) is asked at
all after an update.

> Found (26 November 2026, macOS, one build made on the machine and not rebuilt): no
> prompt at any point, for a key or for a sign-in. Not yet tried across a rebuild.

## T4. Is a secret's name the right name for its item?

*Answers:* how an agent file says which item it means, and part of
[B9](open-questions.md#b9-how-does-a-secret-say-where-it-may-be-sent). An item is kept
under the entry's name and nothing else, so it is yours across every workspace.

```bash
mkdir -p ~/corduroy-trials-2 && cd ~/corduroy-trials-2 && corduroy init anthropic
```

```bash
corduroy secrets          # already there: the first workspace put it in
```

*Look at:* whether sharing is what you want, or a surprise; what you would do for a second
key (a work account): today that is a second name, `[secrets.work-anthropic]`. And the
other side of sharing: any agent file that names `anthropic` gets the key, a file someone
else wrote included, wherever its provider's `base_url` points. That part is answered: the
host names a key may go to are said when it is put in, and kept beside it
([What is safe by default](design.md#what-is-safe-by-default)). One form of it can be
tried, as a [prototype](prototypes.md#x1-a-secret-lists-the-host-names-it-may-go-to):
`corduroy secrets set anthropic --hosts api.anthropic.com`, after which a file that points
the provider elsewhere is refused the key. A key put in without `--hosts` still follows
the file.

> Found:

## T5. Read once for a run, or for every request?

*Answers:* what `secret` promises about a value that changes
([agent file](reference/agent-file.md#secretsname)). A secret from the environment is read
for every request. One from the keyring is read once and kept until the command exits,
because a keyring may ask you each time it is read.

Start a chat (`corduroy`), then in another terminal put a wrong key in
(`echo wrong | corduroy secrets set anthropic`) and send another prompt in the chat.

*Look at:* the chat keeps working on the key it read. Is that what you expect, or should a
changed key be picked up, at the cost of the keyring being read (and perhaps asking) for
every request?

> Found:

## T7. A token for an MCP server

*Answers:* the key's name on an MCP entry
([H7](open-questions.md#h7-which-names-are-still-to-choose)).

**A.** `secret = "docs-mcp"` with a `[secrets.docs-mcp]` entry (`kind = "keyring"`, or
`env`). **B.** `bearer_token_env = "DOCS_MCP_TOKEN"`, as before.

See [Add an MCP server](how-to/add-an-mcp-server.md) for the entry.

*Look at:* the token is read once, when the server is connected to, so a missing one stops
the server from starting (`corduroy check` says why) and does not fail a call later. Right
that way round?

> Found:

---

## T9. When should a tool call time out?

*Answers:* [G15](open-questions.md#g15-how-does-the-harness-bound-a-tool-call), by
[X13](prototypes.md#x13-a-bound-on-a-tool-call). Without the key a call is waited for until
its tool returns, however long.

```toml
[experimental]
tool_seconds = 5
```

```bash
corduroy run "Run the shell command: sleep 30 && echo done. Then tell me what happened."
```

*Look at:* the call ends after five seconds with `timed out:`, and the next `bash` call
works. Then what the model makes of it: does it say the command did not finish, try again
with a longer `timeout` of its own, or report a success that never happened? And the other
way round, with a real figure (300): does a build or a test run you would have waited for
get cut short?

> Seen when it was built (LFM3 1.7B, one run each): told only that the harness "stopped
> waiting", the model reported that `done` had been printed after thirty seconds, having
> run `echo done` itself to "confirm". Told "It did not finish", it reported the timeout
> correctly. The wording of a failure is most of what a small model has to go on.

> Found:

## T10. Whose job is a tool's input?

*Answers:* [B25](open-questions.md#b25-whose-job-is-a-tools-input), by
[X15](prototypes.md#x15-a-tools-input-held-to-its-schema). Without the key each tool says
what is wrong with its input in its own words; with it one step says it for every tool,
before the gates are asked.

Whose job it is has since been answered (2 December 2026): the tool's, and the loop holds
no input to a schema. The trial stays for what is left, whether this extension is worth
keeping as one an agent file turns on for a model that needs it.

```toml
[experimental]
tool_input = true
```

```bash
corduroy run 'Call the read tool on notes.txt and pass the limit parameter as the text "two". If the call is refused, fix it and try again.'
```

*Look at:* the result of the refused call, each way: ``invalid input: `limit` must be
integer, and is the text "two"`` against the tool's own `invalid input: invalid type:
string "two", expected usize`. Which does the model recover from in fewer requests? With `approval` in
`smart` mode: are you still asked about a call that could never have run?

> Seen when it was built (LFM3 1.7B, one run each way): the model sent the number 2 both
> times, whatever it was asked, so nothing was refused either way. A wrong input has to be
> found before this can be tried: a hosted model, or an MCP server's tools, is where to
> look.

> Found:

## T11. Are old tool results worth their room?

*Answers:* [G19](open-questions.md#g19-who-decides-what-the-model-sees), by
[X16](prototypes.md#x16-two-shapers-to-turn-on). With the key, a tool result older than the
last few steps is sent as its first line and a note. The log keeps it whole either way.

```toml
[experimental]
trim_results = 2
```

Give it something that takes many steps: read ten files one at a time and add up a number
from each, or a change across several files.

*Look at:* in `corduroy report`, the tokens each request read (`in`), which without the key
grow with every step; whether the model asks for a file again after its result became a
stub, and whether that costs more than it saved; whether a run that used to end in
`context-overflow`, or in a compaction, now gets through. On a model served on this
machine, the `cache read` figure: it should stay high between the steps where the line
moves.

> Seen when it was built (LFM3 1.7B, ten files of forty lines, one run each way): the
> answer was right both ways and the model asked for nothing again. The last request read
> 4799 tokens with the key and 6499 without, but only 1144 of them from the server's cache
> against 5939: where the line moves, everything after it is read again. The model asked
> for all ten files in one step, so "the last 2 steps" kept twenty results whole.

> Found:

## T12. How much does a model need to be told about a tool?

*Answers:* [G19](open-questions.md#g19-who-decides-what-the-model-sees), by
[X16](prototypes.md#x16-two-shapers-to-turn-on). With the key each tool is described by the
first sentence of its description; its parameters are sent as they are.

```toml
[experimental]
tool_descriptions = "short"
```

*Look at:* the `in` of a run's first request, each way; and then whether the model uses
`edit` (whose second sentence says how its two forms of input differ) and `bash` as well as
it did.

> Seen when it was built (LFM3 1.7B): a first request of 1166 tokens became 996 with the
> seven tools of the lean agent, and 1889 became 1603 with the seventeen of the whole one.
> A sentence saves about a seventh: most of what a tool costs is its parameters, not its
> description. Whether the model used a tool worse for it was not tried.

> Found:

## T13. Should a cut-off answer be asked to go on?

*Answers:* [G10](open-questions.md#g10-why-did-the-model-stop-and-why-did-it-fail), by
[X17](prototypes.md#x17-going-on-after-an-answer-that-was-cut-off). Without the key a run
whose answer was cut off ends as `cut-off`, and the terminal says to say "go on".

```toml
[providers.main]
max_tokens = 120        # small, to see it happen

[experimental]
go_on = 2
```

```bash
corduroy run "Without using any tool, write a numbered list of twelve tips for writing good commit messages."
```

*Look at:* whether the pieces join up or the model starts over; that what `run` prints
last, and the run's answer, is only the last piece; and with a model that thinks, whether
it was cut off while thinking and has nothing to go on from.

> Seen when it was built (LFM3 1.7B): held to 120 tokens, every reply was thinking alone;
> asked to go on twice, it thought twice more and the run ended as cut off. Held to 330,
> it wrote the twelve tips in four replies that joined up, and the run ended as finished.
> Each cut-off reply still printed the line that tells you to say "go on".

> Found:

## T14. Who falls back to another model?

*Answers:* [G21](open-questions.md#g21-who-retries-and-who-falls-back), by
[X18](prototypes.md#x18-a-second-model-when-the-first-cannot-answer). Without the key a
model that cannot answer ends the run as failed.

Who falls back has since been answered (2 December 2026): a provider, and only where the
agent file names the second model, as here. The trial stays for what the prototype found
and has not mended.

```toml
[providers.spare]
kind = "anthropic"
secret = "anthropic"

[experimental]
fallback = "spare/claude-haiku-5-5"
```

With a model on this machine as the loop's, stop its server (`scripts/local-model.sh stop`)
and run a prompt.

*Look at:* the run goes through; `corduroy log` has a `model/retry` whose `by` names the
fallback, and a `usage` that names the model that answered. Then the other side: is it
what you want when the first model's key is wrong, or its account is out of credit? Did
you notice that another model answered?

> Found:

## T15. What becomes of a message for a working session?

*Answers:* [G24](open-questions.md#g24-what-form-does-the-queue-take), by
[X14](prototypes.md#x14-a-message-for-a-session-that-is-working). Without the key it is
kept until the run has ended and begins the next run with it, as decided; `steer` says it
before the model's next request, in the run under way. Only `steer` is still a trial.

```toml
[extensions.page]
kind = "page"

[experimental]
queue = "after"         # or "steer"
```

Start `corduroy`, open the address it prints, give it something long at the terminal, and
type "not that, do this" on the page while it works.

*Look at:* the terminal says the message was kept, and then says it when its time comes.
With `after`: is waiting for the run to end what you wanted, or did you want it to matter
now? With `steer`: does the model take it in, or carry on? And either way, press the
page's stop button after typing: the message waits until something else is said, which is
probably not what you meant.

> Seen when it was built (LFM3 1.7B, the page in a browser, one run each way): with
> `after` the model finished its five reads, answered, and then answered the message in a
> second run; with `steer` it answered both in one reply.

> Found:

## T16. The log as one file, or as a folder?

*Answers:* [C21](open-questions.md#c21-what-does-the-stream-hold-once-a-store-keeps-part-of-the-log-back),
by [X11](prototypes.md#x11-the-log-as-a-folder).

```toml
[experimental]
store = "folder"
```

*Look at:* `.corduroy/log/`, with `workspace.jsonl` and a file for each session under
`sessions/`. Each store keeps a log of its own: the sessions of `.corduroy/log.jsonl` are
not in the folder, and are there again when the key is taken out. Then everything you
usually do (`run`, `continue`, `sessions`, `sessions remove`, `log`, `report`), looking for
what is slower or missing. One thing is known to be: after a restart, the words a person
refused a call with are not told to the model (X11, finding 2).

> Found:

## T17. Driven by a program: over the Agent Client Protocol, or read from its output?

*Answers:* [H16](open-questions.md#h16-what-does-a-program-that-drives-the-command-read-until-it-speaks-acp),
by [X20](prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol). Two ways for
another program to drive the agent. The first is the command as it was: a prompt an
invocation, the answer on standard output, the exit code, and the rest read from the log.
The second is one process that stays up and speaks the protocol.

```bash
corduroy --session task-1 run "say what this folder holds"; corduroy codes $?
```

```bash
corduroy acp
```

`acp` reads a message a line on standard input. The least that does something, typed or
piped in, with the folder you are in as `cwd`:

```
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1}}
{"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":"/home/you/corduroy-trials","mcpServers":[]}}
{"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{"sessionId":"acp-1","prompt":[{"type":"text","text":"say what this folder holds"}]}}
```

Better: point something that already speaks the protocol at it (an editor, or another
agent harness), with `corduroy` as the command and `acp` as its argument, and
`--workspace` where that program does not start it in the folder it works on.

*Look at:* what the other program shows of a run, and what it cannot: a write is told as
a tool call of the kind `other`, not as an edit with a diff; a gate's question offers
allow and reject, once, and no "always"; a second folder is refused; servers the program
hands a session are not connected. Then the same task both ways: is there anything the
log gave the first way that the second does not?

> Seen when it was built: one `corduroy` drove another through it, and a test client the
> approval gate's question. No editor and no other harness has been pointed at it.

> Found:

## T18. A task handed to another harness

*Answers:* the second of the four proofs
[the freeze waits on](design.md#what-the-freeze-waits-on), by
[X21](prototypes.md#x21-another-harness-connected-as-a-plugin). Left out, the agent works
alone, or hands a task to a session of its own (`delegate`). With an entry, it can hand
one to another harness, which works with its own model, tools and log.

Another corduroy is the one other side known to work. Give it a folder and an agent of
its own, then connect it from this one:

```bash
mkdir -p ~/corduroy-other && corduroy --workspace ~/corduroy-other init
```

```toml
[experimental.harnesses.other]
command = "corduroy"
args = ["--workspace", "/home/you/corduroy-other", "acp"]
cwd = "/home/you/corduroy-other"
permissions = "gated"       # "allowed" to give it what it asks permission for
purpose = "It keeps the notes in its own folder."
```

```bash
corduroy run "have the other agent write a note that says hello, and tell me what it answered"
```

*Look at:* `corduroy log` on this side, for the `connected/…` events between the
`tool/wait` and the `signal`; and `corduroy --workspace ~/corduroy-other log` for the
other side's own account. With `gated`, what the other side's gate asks about is refused
here: is that what you want from an agent you connected yourself? Press Ctrl-C while it
works, and look at how the other side's run ended. Stop this side while it waits
(Ctrl-C), run `corduroy continue`, and read what the model is told became of the task.
Then try a harness that is not corduroy, if you have one that speaks the protocol.
OpenCode is one, with a model of its own choosing:

```toml
[experimental.harnesses.opencode]
command = "opencode"
args = ["acp", "--cwd", "/home/you/some-project"]
cwd = "/home/you/some-project"
```

It asks permission only where its own configuration says `ask` (`"permission": { "edit":
"ask", "bash": "ask" }` in its `opencode.json`); read what this side's model is told when
it is refused.

> Seen when it was built (a fake model on each side): the other side wrote its file in
> its own folder, its tool call and answer were in this side's log, and this side's model
> went on with the answer. Tried since with OpenCode 1.19.6, its model a scripted one: a
> task and its answer, a file refused under `gated` and written under `allowed`, and a
> stop that reached it
> ([X21](prototypes.md#x21-another-harness-connected-as-a-plugin), "Tried with OpenCode").

> Found:

## T19. An agent set up in one command

*Answers:* [H18](open-questions.md#h18-how-does-another-agent-set-corduroy-up-for-a-person),
by [X22](prototypes.md#x22-an-agent-written-for-a-model-init-is-told-of). The first way
writes the default agent for a vendor `init` knows, to be edited for anything else. The
second is told where the model is.

```bash
corduroy init ollama
```

```bash
corduroy init --url http://127.0.0.1:8080/v1 --model lfm3-1.7b
```

With `scripts/local-model.sh start` running, the second is a working agent as it stands:
`corduroy doctor` says so. `--key-env VAR` or `--key keyring` says where a key comes
from, and `--kind` which API the server speaks, where it is not OpenAI's.

*Look at:* whether what it wrote is the agent you wanted, or one with too much in it for
the model you named; and what you still had to open the file for.

> Found:

## T21. The page's reads as JSON, for another front end

*Answers:* [P14](open-questions.md#p14-how-does-it-reach-people), by
[X25](prototypes.md#x25-the-pages-reads-as-json-for-another-front-end). Without the key the
page serves what it reads only as the scripts it loads itself. With it, the same is
served as JSON too, for a program that is not the page.

```toml
[extensions.page]
kind = "page"
port = 4747

[experimental]
page_json = true
```

```bash
corduroy
```

```bash
curl -s http://127.0.0.1:4747/<token>/agent.json
```

```bash
curl -s "http://127.0.0.1:4747/<token>/events.json?after=0&limit=20"
```

*Look at:* without the key, each `curl` is answered `the page has no such file`, and the
page in a browser shows the same as with it. With it, is what a front end needs there:
could a desktop shell or a phone client be written against these five reads and the three
posts alone? What did it have to work out from the log that it would rather be told?
## T22. An add-on the agent writes for itself

*Answers:* [I6](open-questions.md#i6-what-does-the-agent-extends-itself-need-at-10) and
[E16](open-questions.md#e16-are-loads-by-an-add-on-durable), by
[X26](prototypes.md#x26-packages-the-agent-writes). Without the key the agent can write a
script but has no way to load it. With it the agent writes a package, you are asked about
what it wants, and an allowed package is there at every start.

Put `packages__load` on `approval`'s `allow` list, so that you are asked by the packages'
own gate, which says what the package wants (finding 1 of X26):

```toml
[[add-ons]]
name = "approval"
path = "approval.wasm"
config = { mode = "smart", allow = ["packages__load"] }

[experimental]
packages = true
```

```bash
corduroy run 'Make yourself a tool that counts the words of a file, as a package, and count the words of README.md with it.'
```

```bash
corduroy run 'Count the words of README.md again.'
```

*Look at:* whether the model reads `packages__guide` before writing, and gets the manifest
right the first time; what you are asked, and whether it is enough to decide on (it names
the folder to read); whether a package that did not start is mended from the reason in
the model's instructions; whether the second run uses the tool without loading it. Then
ask for a change that needs more (say, to write the count to a file), and see that you are
asked about that alone. Your answers are in `packages.json` in your own directory.

> Found:

## T23. A call that waits for a time

*Answers:* [E6](open-questions.md#e6-can-an-add-ons-tool-call-wait-for-a-signal) and
[G29](open-questions.md#g29-how-does-a-tool-do-work-that-outlasts-its-call), by
[X27](prototypes.md#x27-a-tool-call-that-waits-for-a-time). Without the key a model that
has to wait sleeps in the shell, which holds the call and its thread. With it the run
waits in the log, and goes on when the time comes, in this process or a later one.

```toml
[experimental]
scheduler = true
```

```bash
corduroy run 'Wait thirty seconds, then tell me the time.'
```

Run it again, press Ctrl-C while it waits, wait half a minute, then:

```bash
corduroy continue
```

*Look at:* whether the model reaches for `scheduler__wait` over `sleep`; what the command
says while it waits; that after Ctrl-C the run is still waiting (`corduroy sessions`), and
that `continue` takes it on with the wait already over.

> Found:

## T24. An add-on that shapes what the model is sent

*Answers:* [G19](open-questions.md#g19-who-decides-what-the-model-sees), by
[X28](prototypes.md#x28-an-add-on-that-shapes-what-the-model-is-sent). Without the key
only the shapers compiled in can change a request. With it the add-on that provides the
service `shaping`, one the agent wrote among them, changes each request before it is
sent.

```toml
[experimental]
packages = true
shaping = true
```

```bash
corduroy run 'Write yourself a package that provides the service shaping: before each request, replace every tool result older than the last four with a one-line summary of it. Load it, then read three files of this project and tell me what each is for.'
```

*Look at:* the `model/request` events of the log (`corduroy log`), which name the step
that shaped a request; whether the answers stay as good with the package as without it;
any `plugin/log` line of `add-on-shaping`, which says why a request went unshaped.

> Found:

## T25. Prompt parts that vary, sent last

*Answers:* [B10](open-questions.md#b10-in-what-order-are-prompt-parts-rendered), by
[X30](prototypes.md#x30-prompt-parts-that-vary-sent-last). Without the key the prompt parts
are sent by name. With it the parts that stay the same are sent first and those that vary
after them.

```toml
[experimental]
prompt_order = "steady-first"
```

```bash
corduroy run "save a memory that the tests run with cargo t, then write a todo list of three steps and work through it"
```

```bash
corduroy report
```

*Look at:* with a hosted model that reports cached tokens, how many of each request's input
tokens were read from the cache, with the key and without it. Is the difference worth a
method on every part, or is it only the conversation's cache that counts (finding 3)?

> Found:

## T26. Read-only calls side by side

*Answers:* [G25](open-questions.md#g25-may-a-loop-run-the-calls-of-one-step-side-by-side),
by [X31](prototypes.md#x31-read-only-calls-side-by-side). Without the key every tool call
of a step is made after the one before. With it, the read-only calls next to one another
are made together.

```toml
[experimental]
calls = "together"
```

```bash
corduroy run "read Cargo.toml, README.md and docs/design.md, then say in one line what this project is"
```

```bash
corduroy report
```

*Look at:* whether the model asks for several reads in one step at all; how long the
step of calls took each way; and whether any answer differs because the calls were made
together.

> Found:

## T27. A tool call that reports how far it has got

*Answers:* [E14](open-questions.md#e14-can-a-running-tool-report-progress), by
[X33](prototypes.md#x33-a-tool-call-that-reports-how-far-it-has-got). Without the key a
long command shows nothing until it ends. With it, each line it writes is shown under the
call as it comes, and kept in the log every five seconds.

```toml
[experimental]
tool_progress = true
```

```bash
corduroy run "run: for i in 1 2 3 4 5; do echo step \$i; sleep 2; done"
```

```bash
grep tool/progress .corduroy/log.jsonl
```

*Look at:* whether the lines are worth seeing as they come, or only noise above the
answer; how many `tool/progress` a long build leaves, and whether that grain is the one
to keep; and whether anything else (a download, an MCP server's call) has progress worth
reporting.

> Found:

## T28. An answer looked at before it is recorded

*Answers:* [G28](open-questions.md#g28-can-a-loop-ask-the-model-and-look-before-the-answer-is-recorded),
by [X34](prototypes.md#x34-an-answer-looked-at-before-it-is-recorded). Without the key an
answer that calls a tool the model was not offered is recorded, the call fails, and the
model is shown the failure at every later request. With it, the answer is set aside and
the model asked again, once.

```toml
[experimental]
ask_again = 1
```

Try it with a small model, which is the one that calls tools that are not there
(`examples/small-model/corduroy.toml`, with the line added). With `calls = "together"`
added too, the two loops are layered
([X35](prototypes.md#x35-loops-that-take-one-part-of-the-step)): try it both ways.

```bash
corduroy run "list the files here, then say how many there are"
```

```bash
grep -c model/aside .corduroy/log.jsonl
```

```bash
corduroy report
```

*Look at:* how often a small model's answer is set aside at all; whether the answer asked
for again is right, or the same mistake again; what each request set aside cost; and
whether the runs that set an answer aside end better than those, with the key left out,
that carried the failed call in the conversation.

> Found:

## T29. An add-on in JavaScript

*Answers:* [F7](open-questions.md#f7-is-the-contract-of-every-add-on-host-written-in-the-core),
by [X36](prototypes.md#x36-an-add-on-host-that-is-not-webassembly). Without the key an
`[[add-ons]]` entry is a WebAssembly component, and one with `runtime = "x-js"` is an error
that names the add-on host the command has. With it, the entry is a script run on QuickJS.

```toml
[experimental]
js_add_ons = true

[[add-ons]]
name = "notes"
path = "{workspace}/notes.js"
runtime = "x-js"
grants = { fs-read = "{workspace}/*" }
```

with `notes.js` beside it:

```js
var addOn = {
  requires: ["fs-read"],
  activate(config) {
    return { tools: [{ name: "read", description: "Read a file of the workspace.",
                       inputSchema: { type: "object", properties: { path: { type: "string" } } } }] };
  },
  callTool(name, input) { return host.fsRead.read(input.path); },
};
```

```bash
corduroy check
```

```bash
corduroy run "read notes.js with notes__read and say what it requires"
```

*Look at:* whether writing an add-on as a script, with no build, is worth a second add-on
host; what you reach for that is not there (only `fs-read` is built); and whether a call
outside the grant is refused as it is for a component.

> Found:

## T30. What an add-on hears

*Answers:* [D13](open-questions.md#d13-how-do-session-grants-narrow-event-delivery), by
[X37](prototypes.md#x37-what-an-add-on-hears-held-to-its-grant). Without the key an add-on
hears whatever it subscribes to; with it, only what its `log-read` grant reaches.

```toml
[experimental]
hearing = "granted"
```

```bash
corduroy check
```

Then take `grants = { log-read = [...] }` out of `inspect`'s entry and check again: it is
refused, and the reason names the topic and the line that grants it.

*Look at:* whether a grant per listening add-on is a line too many to write; whether the
reason it gives is enough to fix the file; and whether you would rather the add-on started
and heard nothing.

> Found:

## T31. New code for an add-on without a restart

*Answers:* [F8](open-questions.md#f8-can-an-add-on-be-replaced-while-the-agent-runs), by
[X38](prototypes.md#x38-an-add-on-replaced-while-the-agent-runs). Without the key a changed
`.wasm` waits for the command to start again; with it, the next run of a command that stays
up uses the new code.

```toml
[experimental]
replace_add_ons = true
```

```bash
corduroy
```

Say something, rebuild an add-on the agent file loads (`cargo add-ons`, after changing
one), and say something again: the command says `new code in place for …`. Then build one
that imports a capability its entry does not grant, and see the old code go on.

*Look at:* whether replacing between runs is soon enough, or a fix is wanted mid-run;
whether you would want to be asked first; and what you expected of a call that was
running.

> Found:

## T32. A guard declared before it starts

*Answers:* [D13](open-questions.md#d13-how-do-session-grants-narrow-event-delivery) and
[H19](open-questions.md#h19-may-a-run-go-on-without-a-part-that-did-not-start), by
[X39](prototypes.md#x39-a-guard-declared-before-it-starts). Without the key an add-on gates
whatever points it names as it starts; with it, only those its entry lists in `gates`.

```toml
[experimental]
guards = "declared"
```

```bash
corduroy check
```

Then take `gates = ["tool/call"]` out of `approval`'s entry and check again: it is refused,
and the reason names the point and the line to add. With `add-on-manager` on, ask the agent
to load `approval.wasm`: the load is shown to the gates with `"guards": []`, and the add-on
does not start.

*Look at* whether the refusal identifies the add-on, the decision point and the entry
that needs changing. This trial checks declarations. [Operator approval for a new
guard](design.md#who-asks-who-answers-and-who-speaks) still needs to be built.

> Found:

## T33. A bound on steps that ask the model nothing

*Answers:* [G33](open-questions.md#g33-what-bounds-a-runs-steps), by
[X43](prototypes.md#x43-a-bound-on-steps-that-ask-the-model-nothing). Without the key a run
whose steps never ask the model (an operation that always has something to do, a loop
that never asks) can go on until `max_seconds`, or for ever. With the key, the harness
ends the run as failed after the first step over the limit and names what took that step.
The step has already run, so its effects remain.

```toml
[experimental]
step_limit = 20
```

```bash
corduroy run "list the files here, then read the largest"
```

For a repeatable comparison without a model server, run the two cases in
[`tests/composition.rs`](../tests/composition.rs).

```bash
cargo test -p corduroy-harness --test composition a_step_limit_
```

The `busy` operation repeats until it exceeds a limit of 50 without asking the model.
The other run completes three tool calls under a limit of one because each new model
turn resets the count. Retries in [X34](prototypes.md#x34-an-answer-looked-at-before-it-is-recorded)
all happen inside a single step, so increasing `ask_again` cannot simulate a repeating
operation.

*Look at:* whether a step limit is a figure you would ever set, or only the harness's;
whether a run ended so should be `failed` or a status of its own, as `turn-limit` is; and
what figure never stops a run you meant to go on.

> Found:

## T34. Settings declared by a WebAssembly add-on

[H3](open-questions.md#h3-what-of-the-harness-can-the-agent-file-set) and
[E13](open-questions.md#e13-when-is-a-value-json-text-and-when-a-typed-record),
[X46](prototypes.md#x46-webassembly-add-on-settings). How useful is it to see
what an add-on expects before startup and what it actually accepted afterwards?

Build the current add-ons with `cargo add-ons`. In a scratch workspace, use
this `corduroy.toml`. No model call is needed.

```toml
provider = "local"
model = "test"
[providers.local]
kind = "ollama"

[[add-ons]]
name = "outbound"
path = "approval.wasm"
config = { mode = "typo" }

[experimental]
wasm_config = false
```

Run `corduroy check-config` and `corduroy schema --add-ons`. Both inspect the
binary without running it. Compare `corduroy check` with the switch off and
on. With it off the guest rejects the mode during activation. With it on the
host catches the invalid mode before calling the guest.

Replace the config line with `config = { deny = ["delete"] }`. Run
`corduroy check --config outbound`. This starts the agent with checking enabled
just for this command. Look for the guest's default mode and allow list beside
the deny list you supplied. Compare the message about an unmatched tool with
the earlier error about the type of setting.

> Found:
