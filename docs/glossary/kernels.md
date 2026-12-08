# Glossary: kernels and sandboxing

Part of the [glossary](../../GLOSSARY.md). The words for where code runs, and for what holds
it in. *Kernel* is in the [top-level file](../../GLOSSARY.md#what-plugins-contribute). What
a shell holds of a credential is under [secrets](secrets.md#absent-masked-passed-through).

### cell

One piece of code run in a kernel, and what running it produced (`Cell`: its output, its
exit status, whether the output was cut). State carries from one cell to the next. A cell
that times out, is stopped, or calls `exit` costs the kernel its state, and the error says
so.

### spawn

To start a long-lived process with pipes through a kernel (`Kernel::spawn`, which gives a
`Process`). No capability and no extension starts a process any other way, so whatever a
kernel does to the code it runs it does to what it spawns. An MCP server over standard
input and output is started this way.

- The docs say a session is *started*, never spawned.

### plain variables

The environment variables every process a kernel starts is given (`corduroy_shell::PLAIN`:
`PATH`, `HOME`, `USER`, `LANG`, `TZ` and their like), each as the command has it. A kernel
starts from an empty environment and adds these, then what its entry sets (`env`) and what
it hands through by name (`pass`). Nothing else of the command's own environment, which is
where keys are, reaches a shell.

### plain shell

The shell kernel `kind = "shell"` (or `powershell`): a persistent shell with no
confinement, which can do whatever the account running `corduroy` can. Chosen by name, for
when an outer sandbox is the confinement; the default agent's shell on Windows, where
nothing confines one yet.

### confined shell

**Built** (the kernel kind `confined`; [X29](../prototypes.md#x29-the-confined-shell)). A
shell kernel the operating system holds to the folders it reads and writes, the paths it
only reads (`read_only`) and the host names it reaches, as an add-on is held to its grants:
Landlock on Linux (6.2 for files, 6.7 for connections), Seatbelt on macOS. Host names are
held by a proxy of the kernel's, the only place the shell may connect to. The default
agent's shell on Linux and macOS, with the plain shell chosen by name. *No silent
downgrade*: where a shell cannot be confined it does not start. Not the *sandbox* an outer
container is.

### unheld

What a kernel was asked to hold its cells and processes to and does not
(`Kernel::unheld`): a confined shell's network let go unconfined where the system cannot
hold it, a `read_only` path Landlock cannot keep from being written. Said by the command at
every start, and listed by `check`. Not a failure: a kernel that cannot hold what it must
does not start.

### sandbox

Three different things go by the name, and they land in different places.

| Layer | Answers | Where |
| --- | --- | --- |
| Add-on isolation | What can an add-on's code do? | the core tier: no WASI, granted interfaces only, scope checks, fuel and memory limits |
| Execution sandbox | What can a command the model runs do? | a kernel. The shipped shell is not one |
| Policy | Should this call happen at all? | a gate. Policy is not a sandbox |

"Add-ons are sandboxed" means the first. The *outer sandbox* is a container or virtual
machine a person puts round the whole harness, which nothing here promises or relies on.
The *inner* one is the harness's own: capabilities for add-ons, and the
[confined shell](#confined-shell) for what a kernel runs.
