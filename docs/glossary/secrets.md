# Glossary: secrets and sign-ins

Part of the [glossary](../../GLOSSARY.md). The words for a credential an agent uses without
anything it runs seeing it: what a secret is, where its value is kept, and what a shell
holds of it.

## A secret

### secret

A named credential that is used without being shown to what uses it (`Secret`, registered
in `Secrets`). An
agent file's `[secrets.<name>]` entry says where its value comes from. A provider or an
MCP server names one as its key, and an add-on reaches one through the `secret` capability.
A secret's value never enters the event stream: what is recorded is its name.

- **Not** an OAuth "client secret": the ChatGPT sign-in uses none.

### credential

The value itself: an API key, a bearer token, an access token. A secret is what yields a
credential when the host needs one.

### handle

What an add-on is given in place of a credential's value: an opaque `credential` resource
of the world. The add-on hands it to a host function (an HTTP header), and the add-on host
writes the value in and records the secret's name.

- The design also says *the handle an extension drives through* for
  [`Outside`](front-ends.md#outside).

### reveal

To take a secret's value out for the host's own use, at the moment a request needs it. A
secret that cannot be read (a variable not set, nobody signed in, no keyring) says why
when it is revealed.

### stands

How a secret *stands* is what can be said of it without giving its value away: the variable
is set, the item is there, somebody is signed in, or why not and what the person can do.
`corduroy secrets` lists it.

### hosts (of a secret)

**Prototype (X1).** The [host names](capabilities.md#host-name) a secret's value may be sent
to, as patterns, each with a port where it is not HTTPS's own: the `hosts` key of its entry, or `--hosts` where the value is put in.
What writes a secret into a request asks `Secrets::may_go` first, with the request's URL;
it also refuses plain HTTP to another machine, for every secret (built). That a secret lists its
host names, and that one listing none goes nowhere, is decided. The form is not, and today a
secret that says nothing is sent as before.

## Where a value is kept

### keyring

The operating system's own store of credentials, encrypted behind the person's login: the
macOS Keychain, the Windows Credential Manager, the Secret Service on Linux (`Keyring`,
and `Os` for the real one). It is where a `[secrets.<name>]` entry is kept when it says
nothing. Each value is one *item* under the service `corduroy` and the entry's name, so it
is the person's and shared by every agent file of theirs that names the secret alike.

- There is no fallback: on a machine without a keyring the entry fails until it names
  another source.
- A value longer than one Windows credential is kept as numbered *pieces*, which are not
  a model's [pieces](models.md#piece).

### env secret

A secret read from an environment variable the entry names (`env = "GITHUB_TOKEN"`, the
kind `env-secret`). The environment is a source an entry has to write down.

### sign-in

What stands behind a secret that is an account and not a key: a ChatGPT plan, signed in to
through the browser with `corduroy login`. What is kept is a set of tokens, renewed as they
run out, in the keyring or, where the entry says `keep = "file"`, in the person's own
directory.

### keep

Four unrelated things carry the word.

- `keep`, a key of the agent file: where a sign-in is kept (`keyring` or `file`).
- `Keep` in `corduroy-std`: how a person puts a value into one kind of secret, and takes it
  out (what `corduroy secrets set` runs).
- `tool::Keep`: which part of a long tool result is kept ([result
  budget](tools.md#result-budget)).
- `keep_from`: the first message a [compaction](loop.md#compaction) leaves in the model's
  view.

### vault

A place that keeps one sign-in and is not a file (`Vault`): the keyring, in what ships. A
sign-in is kept in a vault or, where its entry says `keep = "file"`, in a file.

### secrets set, login

`secrets set` puts a key's value into the keyring, typed without showing. `login` signs in
to an account (a ChatGPT plan). A key is not signed in to, and each command says so when
asked for the other's work.

## What a shell holds

### absent, masked, passed through

The three states a credential can be in as far as a shell is concerned.

| State | The shell has | Status |
| --- | --- | --- |
| absent | nothing | built: the default, since a kernel starts from an empty environment |
| masked | the name, set to a placeholder; the value is written in only on its way to the host names the secret lists | **planned**; a prototype in the web workbench (X40) |
| passed through | the value, because the kernel's entry lists it (`env`, `pass`) | built |
