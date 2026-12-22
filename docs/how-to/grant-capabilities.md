# Grant an add-on what it needs

An add-on can do only what its entry's `grants` allow. This guide covers working out what to
grant, narrowing it, and finding out why an add-on was refused.

## Find out what it needs

Add the entry with no grants and run `check`:

```toml
[[add-ons]]
name = "notes-js"
path = "notes_js.wasm"
```

```bash
corduroy check
```

```text
failed    notes-js: add-on `notes-js` was not granted: log, clock, random, state
```

These are the capabilities its component imports. It will not start until each is granted.
For a JavaScript or Python add-on they are exactly the list it was built with
(`--capabilities`); for a Rust add-on, the host functions its code calls.

## Grant each, as narrowly as works

Each capability is scoped by its own kind of resource (see the
[table](../reference/capabilities.md#the-imports)):

```toml
[add-ons.grants]
fs-read = ["{workspace}/docs/**"]   # a directory and everything below it
fs-write = ["{workspace}/docs/*"]   # what lies directly in it, and nothing deeper
kernel = "shell"                                       # one kernel, by name
http = ["api.github.com", "uploads.github.com"]        # host names
llm = "main/claude-haiku-5-5"                          # a model, as <provider>/<model>
state = "*"                                            # all of its own keys
log = ["warn", "error"]                                # only some levels
```

- `*` stays within one segment, so `{workspace}/*` is what lies directly in the workspace;
  `**` is any number of segments, so `{workspace}/**` is the workspace and everything below it.
  In a host name the segments are its labels: `*.example.org` is one label, and
  `**.example.org` is `example.org` and every name under it.
- `corduroy check` points at each pattern that reaches one level only (`narrow`), in case the
  whole tree was meant.
- A grant of `"*"` reaches everything the capability covers. Prefer something narrower for
  `fs-*`, `kernel`, `http` and `add-ons`.

## Carve out exceptions

Use `allow` and `deny`; a deny always wins, and its `*` crosses
segments, so that it never keeps out less than it looks to:

```toml
fs-write = { allow = ["{workspace}/**"], deny = ["{workspace}/.git/**", "{workspace}/.env"] }
```

## Link a capability without giving it

An add-on that imports a capability you do not want it to use can be given an empty scope.
It starts, and every call to that capability is refused:

```toml
kernel = []     # pi-tools without a shell: read, write, edit and tree still work
```

## Find out why something was refused

A refused call shows in the terminal as:

```text
  ! line-count was refused `fs-read` on /etc/hosts
```

and is recorded as a `capability/denied` event with the add-on, capability and resource.
To list every refusal so far:

```bash
corduroy log | grep capability/denied
```

The resource is shown as checked: absolute, with symbolic links followed. If a path you
thought was granted is refused, compare it with your pattern; a link out of the workspace is
checked where it points.

## Things a grant cannot open

The agent file, the log (`.corduroy/log.jsonl`) and the compiled-code cache are refused to
`fs-read` and `fs-write` whatever the grant says. An add-on loaded by another add-on gets at
most what its loader holds.
