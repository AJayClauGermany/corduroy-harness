# Share a service between plugins

A **service** is how one plugin offers something to others: a name, methods, JSON in and
out, and the caller's name passed along. Native and add-ons can both provide and
call services. Use one when an add-on needs something no capability gives (an extension can
offer it as a service), or when several add-ons should share one piece of logic or state.

## Provide one

In Rust, list the service in `activate` and answer in `handle_call`:

```rust
use corduroy_guest::{AddOn, AddOnInfo, CallError, ServiceCall};

struct Greeter;

impl AddOn for Greeter {
    fn activate(_config: String) -> Result<AddOnInfo, String> {
        Ok(AddOnInfo::new("greeter", env!("CARGO_PKG_VERSION")).provide("greetings"))
    }

    fn handle_call(call: ServiceCall) -> Result<String, CallError> {
        match call.method.as_str() {
            "hello" => Ok(format!(r#"{{"greeting":"hello, {}"}}"#, call.caller)),
            other => Err(CallError::Unknown(format!("method `{other}`"))),
        }
    }
}

corduroy_guest::export!(Greeter);
```

In JavaScript, `services: { greetings: { hello(payload, call) { … } } }`; in Python,
`@add_on.service("greetings", "hello")` on a function taking the payload and the call.

The service acts with *its own* grants, not the caller's. Offering a service is granting
some of your power to whoever may call it, so check `call.caller` if it matters who that is.

## Call one

```rust
use corduroy_guest::ToolError;
use corduroy_guest::host::service;

let answer = service::call("greetings", "hello", "{}")
    .map_err(|error| ToolError::Failed(format!("greetings: {error:?}")))?;
```

The caller needs the `service` capability, scoped by service name:

```toml
grants = { service = "greetings" }
```

A grant can name one method of a service, as `<service>:<method>`; the service's name alone
is every method, so the line above reads as it always did. An add-on that should say hello
and nothing else is granted `service = "greetings:hello"`, and one that may do everything
but one thing is granted the service with that method denied:

```toml
grants = { service = { allow = ["greetings"], deny = ["greetings:forget"] } }
```

A call the grant does not cover is refused with `denied`, and recorded as
`capability/denied` with `greetings:forget` as what was asked for.

A call to a service nobody provides fails with `unknown`. An add-on cannot call itself, or
an add-on further up its own call chain; such a call is refused rather than deadlocking.

## The harness's own: `sessions`

The harness provides `sessions`, which starts a child session for a task and makes the
calling tool wait, in the log, for its answer. The `subagents` add-on's `delegate` is built
on it, with nothing but `service = "sessions"` granted (`"sessions:start"` grants the one
method `delegate` uses, and stays that now the service has others).

Its other methods are what an extension does through `Outside`, by the same code:

| Method | Payload | Answer |
| --- | --- | --- |
| `start` | `{"task", "instructions", "with"}` (the last two optional) | `{"session"}`, the child's id |
| `wait` | `{"name"}`, a signal named `<add-on>/<what>` | `{"name"}`; the tool call waits once it returns |
| `signal` | `{"session", "name", "payload", "brought"}` (`brought` is `ok`, the default, or `failed`) | `{"waited"}`: whether any call waited |
| `waits` | `{}` | `{"waits": [{"session", "call", "tool", "name"}]}`, those under the add-on's name |
| `say` | `{"session", "text", "id"}` (`id` optional) | `{"repeated"}`: whether a message of that id was there already |

`instructions` of `start` is text put before the task. What the child is *started with* is
`with`, each part of it optional:

```json
{"loop": "default",
 "instructions": "You write tests.",
 "grants": {"fs-read": ["/work/tests/**"], "tools": {"deny": ["bash"]}},
 "limits": {"turns": 12}}
```

- `loop` is the name of a registered loop; `instructions` take the place of the agent's own
  system prompt.
- `grants` narrows the child, whichever add-on works for it: a list of patterns, or
  `{"allow", "deny"}` (a `deny` alone is everything but that). A capability left out is held
  as the parent holds it, and nothing named here gives more than that. A path is written
  whole.
- `limits.turns` is how many times its model may answer, at most the agent's own
  `max_turns`.

It holds for the child's life and is written in its `session/start`. A key that is not one
of these, a loop that is not there or a relative path fails the call, and no child is
started. A child narrowed in anything but `tools` or `kernel` cannot use a shell, since no
kernel holds a session's cells yet.

A tool that hands work elsewhere calls `wait`, returns, and its result is what the
`signal` brings: an add-on raises only signals under its own name, and a `failed` one
reaches the model as an error. `say` is refused unless the host takes messages on (the
command does when it stays up), and is recorded as given through the add-on. `signal` and
`say` are refused while the add-on hears an event as it is committed: the call would wait
for that commit, and so for itself.

## A loop of your own

A session's steps can be decided by an add-on: it lists `loop/<its name>` (or
`loop/<its name>/<what>`) in `provides`, and a session started with that loop has the
harness call its `step` before each thing it does. The payload is the session's turn so far:

```json
{"session": "main/1", "turns": 2, "max_turns": 12, "pending": [],
 "turn": [
   {"message": {"role": "user", "parts": []}, "source": "user"},
   {"message": {"role": "assistant", "parts": []}, "source": "agent"},
   {"call": {"id": "loop:pair/red:41", "tool": "run_tests", "input": {}},
    "result": {"ok": true, "output": "1 failed", "returned": {"code": 1}}}]}
```

`pending` holds the calls the model asked for that nothing has answered, and an entry with
`call` is one the loop made itself. The answer is one of these:

| Answer | What the harness does |
| --- | --- |
| `{"do": "ask"}` | asks the model; `"tools": [...]` offers it only those |
| `{"do": "calls"}` | makes the pending calls, which the gates have let through |
| `{"do": "call", "tool", "input"}` | makes a call as the add-on, gated and recorded |
| `{"do": "say", "text"}` | tells the model something, recorded as the add-on's words |
| `{"do": "end"}` | ends the run; `"failed": "why"` ends it as failed |

A call the loop makes itself cannot wait: where a gate asks the person about one, it is
refused, and its result says so. Keep nothing between steps: everything to decide from is in the payload, and after a trap
or a restart the step is asked again. `add-ons/pair` has two such loops, which run the tests
when the model says it is done and send it back until they fail, or pass.

## From an extension

An extension implements `corduroy_core::Service` and registers it in the core's `Services`
registry; WebAssembly callers cannot tell the difference. This is the way to give add-ons a
database, a browser or a queue without adding a capability. See
[Three tiers](../design.md#three-tiers-core-extensions-add-ons) and
[Plugins extending plugins](../design.md#plugins-extending-plugins).
