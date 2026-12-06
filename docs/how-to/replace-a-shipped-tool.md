# Replace a shipped tool with your own

A tool is known by its name. The model calls `bash`, a gate's rule says `bash`, the log
records `bash`, and none of them knows which add-on answers. So an add-on of yours can take
the name of a shipped one's tool, and everything written against the name keeps working.

The shipped `lean-shell` is the worked example: `bash` in place of `pi-tools`' own, with
each command put through [`rtk`](https://github.com/rtk-ai/rtk), which shortens what a
command prints before the model reads it.

## Give it the name

Every add-on's tool is named `<add-on>__<tool>`, and holds a shorter name only where the
agent file's [`[tools]`](../reference/agent-file.md#tools) table gives it one. The table
`corduroy init` writes gives `bash` to `pi-tools`:

```toml
[tools]
bash = "pi-tools__bash"
```

Point the line at the other add-on's tool, and list that add-on:

```toml
[tools]
bash = "lean-shell__bash"

[[add-ons]]
name = "lean-shell"
path = "lean_shell.wasm"
config = { kernel = "shell" }
grants = { kernel = "shell" }
```

From then on a call of `bash` is a call of `lean-shell`'s. A bare name is a key of the
table, so it is written once and belongs to one tool.

`pi-tools`' own `bash` is still there, as `pi-tools__bash`, and still offered to the model.
To offer one shell, leave it out of `pi-tools`' configuration:

```toml
config = { kernel = "shell", tools = ["read", "write", "edit", "tree"] }
```

`rtk` has to be installed where the shell finds commands. If it is not, a call fails and
says so; the command is not run without it.

```bash
corduroy check
```

`check` lists `bash (= lean-shell__bash)` among the tools, and no add-on under `failed`.
Nothing else in the agent file changes: `approval` still asks about `bash` in `smart` mode,
and an `allow` or `deny` list that names it still applies.

To put commands through another program, or the same one another way, set `prefix` and
`run` ([reference](../reference/shipped-add-ons.md#lean-shell)):

```toml
config = { kernel = "shell", prefix = "rtk", run = "{prefix} {command}" }
```

## What is checked

Only that the line names a tool of an add-on the file lists, and that the bare name is one
a model can be sent: letters, digits, `-` and single `_`, 64 at most. A line naming an
add-on the file does not list is refused when the file is read; one naming a tool the
add-on does not offer stops that add-on from starting, and `check` says which.

The input it takes is compared with what the model was last told under the name: the
schema in the tool declarations of the latest request that carried it (`model/shown`), or,
where no request has, the input of the tool that held the name. The two must be the same in
shape: what only describes a value (`description`, `title`, `$comment`) is left out, and
neither the order of keys nor that of `required`, `enum` or `type` counts. Where they
differ, the add-on that would take the name does not start, unless a gate at the decision
point `tool/name` allows it ([reference](../reference/events.md)); with no gate's answer,
it does not. A gate that asks a person is a refusal in the command for now, and the person
is asked again when the file is next read.

Where the name goes to another tool than it last went to, the log records it
(`tool/named`, with `was` naming the tool that had it) and `check`, `run` and `chat` say so:

```
! `bash` now goes to `lean-shell__bash`, in the place of `pi-tools__bash`, which keeps its own name; [tools] in the agent file says which
```

The tool that had the name stays, under its full name, until the file stops offering it.

`chat` and `acp` read the agent file again before each run: a changed `[tools]` line or
add-on entry is put in place there and then, and any other change is said to wait until the
agent starts again. An `allow` list of `approval` that names a tool the agent does not have
is a warning; a `deny` list that does is a refusal, and no run is driven until it is fixed.

What is not compared is whether a call may be made again after a crash (replay-safe) and
what the result looks like: a replacement that differs in either is yours to answer for.

## Write a replacement that really is one

What others rely on is more than the name:

- **The input schema**, which the model was told and a gate reads.
- **What the tool says of itself**: safe to repeat after a crash or not, and read-only or
  not, which a gate decides by.
- **The form of the result**, where the model or a later step reads it: for `bash`, the
  exit status line and the line that says output was dropped.

The surest way to match is to share the code. `pi-tools` and `lean-shell` both build on
`add-ons/shell-tool`, a library that holds `bash`'s schema, its declaration and the call
into the kernel; each adds only what it does differently. `tests/replacement.rs` runs one
conversation against each and compares the whole trail (each call's start and result, what
the gates were asked and answered), which is the test to copy for a replacement of your
own. What the log shows apart is what the model was told: a request names its tool
declarations by hash (`tools_hash`) and counts them (`tools`), and a replacement that
words its description differently, or leaves the other's tool on offer, has another.

What may differ is what the replacement is for: here, how much a command's output takes of
the model's context, which `lean-shell` declares as a quarter of `pi-tools`'.
