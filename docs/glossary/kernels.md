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

The shell kernel as it ships today: a persistent shell with no confinement, which can do
whatever the account running `corduroy` can. A kernel is not a sandbox.

### confined shell

**Planned.** A shell kernel the operating system holds to the files, host names and
variables listed for it, as an add-on is held to its grants. It is to be the default agent's
shell at 1.0, with the plain shell chosen by name. Built first with Landlock on Linux and
Seatbelt on macOS. *No silent downgrade*: where a shell
cannot be confined it does not start.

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
