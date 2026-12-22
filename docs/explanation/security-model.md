# Security model

What corduroy protects, from whom, and where the protection stops. In short: **add-ons are
sandboxed, extensions and kernels are not, and gates are policy, not a sandbox.** Configure
an agent knowing which of the three you are relying on.

## Who is trusted

| | Trusted? | Why |
| --- | --- | --- |
| The core | yes | it is the thing enforcing the rules; it is small and changes rarely |
| Extensions | yes | native code compiled in by whoever built the command. Nothing checks what it does |
| Add-ons | no | they can do only what their grants allow, whoever wrote them |
| The model | no | everything it does goes through tools, which are plugins under the same rules, and through the gates |
| Kernels | as much as the account running `corduroy`, or what a confined shell is held to | a plain shell kernel runs whatever it is given with your permissions; a confined one only within what its entry lists |

Native code is never loaded at run time. Only WebAssembly can be loaded while an agent runs,
so code a third party or the agent wrote is always an add-on.

## Three layers that are often all called "sandboxing"

| Layer | Question | Where in corduroy |
| --- | --- | --- |
| Add-on isolation | What can an add-on's code do? | the **core**: WebAssembly with no WASI, granted interfaces only, scope checks, fuel and memory limits |
| Execution sandbox | What can a command the model runs do? | a **kernel**. The confined shell (`kind = "confined"`, the default agent's on Linux and macOS) is held by the system; the plain shell is *not* a sandbox; a container kernel would be, and registers under a name like any other |
| Policy | Should this call happen at all? | **gates**: `approval`, `inspect`, or your own |

The default agent relies on all three in different ways. `pi-tools` can only touch the
workspace through `fs-read` and `fs-write`, which the core enforces. `bash` runs in the
shell kernel: on Linux and macOS a confined one, which writes the workspace, reads what is
listed and reaches the host names listed, and nothing else; with the plain shell it can
reach anything you can, and what keeps it in check is the `approval` gate asking you first.
If you switch `approval` to `auto` with a plain shell, `bash` is unconfined.

## Capabilities, grants and gates

| Question | Who answers it? | Example |
| --- | --- | --- |
| What **can** an add-on do through this interface? | The **capability** defines the operations. | `fs-read` provides file reads and directory listings. |
| Which resources can this add-on reach? | The host gives the add-on a **grant** with a **scope**. | The grant covers files under `/work`. |
| **May** this action proceed now? | At a declared decision point, **gates** can allow, deny or ask a person. | A gate at `tool/call` asks before the model's `read` tool runs. |

Suppose the model asks the tool to read `/work/notes.txt`. A gate can stop the call even
though the grant covers the file. If the person approves, the tool runs and the add-on
host checks the path it actually opens. If the tool tries to read `/private/notes.txt`
instead, the host refuses. Approval gives the tool no extra reach.

The gate sees the **tool call**. The host checks **each file read**, including a read
an add-on makes while building a prompt. A direct `fs-read` call has no gate of its own.

An extension can offer a new service, such as a project index, through the existing
`service` capability. A grant can then name just the method `index:search`. Extensions
can also declare new decision points. Adding a new capability to the
[add-on world](../design.md#how-the-add-on-world-grows) changes the shared contract.

## What the core guarantees

- **Every side effect of an add-on is a host call checked against a grant.** An add-on that
  imports an ungranted capability never starts; a call outside its scope is refused and
  logged as `capability/denied`.
- **Paths are resolved before they are checked.** Relative paths are made absolute and
  symbolic links followed, so `{workspace}/link-to-etc/passwd` is checked as `/etc/passwd`.
- **Protected paths stay out of reach.** The host binary, the compiled-code cache, and in the
  `corduroy` command the agent file and the log, are refused to `fs-read` and `fs-write`
  whatever a grant says. An add-on cannot rewrite the record or its own grants. A copy an
  add-on was granted to make is not the log: the [`viewer`](../reference/shipped-add-ons.md#viewer)
  page is ordinary files, as readable and writable as their directory's grants say.
- **A gate's question is the person's to answer.** No capability and no service an add-on
  can reach answers one. The `page` extension, which takes an answer from a browser, lets
  in only who holds an address with a token in it, new at every start, shown at the
  terminal and never written to the log, where the agent's tools could read it.
- **Processes start only through kernels.** No capability starts a process another way, so a
  sandboxed kernel also sandboxes MCP servers started through it.
- **No amplification.** An add-on that loads another grants it at most what it holds itself,
  and every load is asked of the gates at `add-on/load`, with the component's hash.
- **No impersonation.** A name belongs to one plugin at a time, and its state and its place as
  a caller go by name, so a child cannot take over another plugin's identity.
- **Secrets never reach an add-on or the log.** `secret` hands out an opaque handle; the
  add-on host writes the value into an HTTP request and records only the secret's name.
  Response bodies are not recorded, since they may echo it. The HTTP client follows no
  redirects, since the grant was checked against one host name.
- **A key can be kept out of the environment and off the disk.** A `kind = "keyring"` secret
  is in the operating system's keyring, encrypted behind your login, and goes from you to
  the keyring without passing through an agent file, the agent or the log. A machine
  without a keyring says so: nothing is kept anywhere else in its place.
- **Decisions are made before, and logged.** A gate's verdict is stored before the tool can
  start. Gates fail closed: one that traps, or a point nobody declared, denies.
- **Runaway add-ons are bounded.** Fuel per call, memory per instance, a limit on event
  cascades, a bounded wait on nested calls and on outbound requests, and a restart limit for
  an add-on that keeps trapping.

## What it does not guarantee

- **A kernel is not a sandbox, unless it is a confined one.** Granting an add-on `kernel =
  "shell"` gives it that shell: yours, if it is the plain one. Which kernel an add-on may
  use *is* the security decision. On Linux a confined shell can still write the agent file
  and `.corduroy/` inside the workspace (Landlock cannot keep a path inside a folder it
  allows), and reach any address on its proxy's port, and send UDP; `corduroy` says the
  first at every start.
- **The shell reads what you can read.** It starts from an empty environment, so a
  provider's API key in the environment `corduroy` runs in is not there for `bash` to print
  (a kernel gets a few plain variables such as `PATH` and `HOME`, and what its `env` and
  `pass` keys list). A key kept in a file you can read is still within its reach, and so
  is one in a keyring that hands an unlocked item to any program of yours without asking,
  as the Secret Service on Linux does. The macOS Keychain asks before it gives an item to a
  program other than the one that put it there.
- **A workspace's `corduroy.toml` is used as soon as you run `corduroy` there.** It grants
  capabilities, names kernels and starts MCP servers. Read the file of a repository someone
  else wrote before you do.
- **A secret goes wherever the agent file sends it.** The keyring, like a sign-in, is yours
  and shared by every agent file that names a secret alike. A file someone else wrote can
  name your `anthropic` secret and a provider whose `base_url` is theirs, and the key is
  sent there, unless you said where the key may go when you put it in (`corduroy secrets set
  anthropic --hosts api.anthropic.com`): the key is then refused to any other host name.
  That is a [prototype](../prototypes.md#x1-a-secret-lists-the-host-names-it-may-go-to) of a
  decision whose form is still open, and a key put in without `--hosts` goes wherever the
  file sends it, so this is one more reason to read such a file first.
- **A key read through a variable's name is held to nothing.** A secret goes over HTTPS, or to
  this machine; a provider's `api_key_env` and an MCP server's `bearer_token_env` go wherever
  the entry points, in the clear too. Name a `secret` instead.
- **Extensions are not checked.** An extension kind you compile in can do anything.
- **The model's own message is logged before any gate sees it.** If the model writes a
  secret into a tool call, a denial does not keep it out of the log.
- **`read-only` is the tool's own claim.** `approval` in `smart` mode trusts it. Where you do
  not trust an add-on's word, use `approve` mode or put its tools on the `deny` list.
- **`inspect` is a heuristic.** It catches common destructive commands, credentials and
  injected instructions; it is not a guarantee.

## Practical advice

- Grant the narrowest scope that works: a subtree, not `*`; one kernel; named host names.
- Deny what must not change even inside an allowed tree, as the default agent does with
  `{workspace}/.git/**`.
- Keep `approval` at `smart` or stricter whenever an add-on holds a shell kernel, unless the
  workspace is disposable.
- Give an agent that needs no shell an empty kernel grant (`kernel = []` on `pi-tools`): the
  add-on still starts, `bash` is refused, and `tree`, `read`, `write` and `edit` work
  through the filesystem capabilities alone.
- Read `corduroy log` for `capability/denied` and `gate/decision` events when something was
  refused; they say who asked for what.

## What 1.0 will promise

Everything above describes what is built. What 1.0 is to promise is decided, and most of it
is not built yet:

> What the agent can reach is what you allowed, whatever the model is told and whatever a
> workspace holds. Nothing it builds or loads gives it more.

The differences from today that matter most to someone configuring an agent:

- **The default agent's shell is confined** (built), on Linux and macOS, to the files, host
  names and environment variables listed for it. Where a shell cannot be confined it does
  not start unless you chose the plain one.
- **A credential reaches a shell only if you say so**, and by default as a placeholder
  whose value is written in only on its way to the host names it is for.
- **A workspace's agent file is a request** until you accept it, and what you allow is kept
  with your account, not in the project.

[What is safe by default](../design.md#what-is-safe-by-default) has the whole of it: who is
trusted, the six guarantees and the test each is to have, and what is not promised. This
page becomes that list as each part is built.
