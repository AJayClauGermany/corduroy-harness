# Events

Everything that happens to an agent is an event on one append-only stream, and the stream is
stored in the log (`.corduroy/log.jsonl` for the `corduroy` command) before anyone sees it.
The conversation the model sees is rebuilt from these events alone.

## An event

| Field | Meaning |
| --- | --- |
| `id` | its place in the stream, from 1 |
| `time` | when its commit was stored, in milliseconds since the Unix epoch; never decreases |
| `session` | the session it belongs to; none for events about the harness itself |
| `source` | `user`, `agent` (the model), `environment` (tool results), `harness` (the harness itself, not a plugin), or `plugin:<name>` (an extension or an add-on). A log written before schema version 4 says `host` for `harness` |
| `cause` | the id of the earlier event it answers, if any |
| `topic` | what kind of event it is (below) |
| `payload` | text, which is JSON for every topic on this page (see [The payload](#the-payload)) |

`corduroy log` prints one per line:

```text
2026-11-23T10:15:33.412Z #53 main [harness] gate/decision (after #51) {"point":"tool/call",…}
     time                id  session source topic       cause         payload
```

A step's events are one **commit**: stored together, or not at all. In the file a commit is
one line, an array of its events. A line that is `[]` is a commit of nothing, which builds
before this one wrote; it reads as nothing.

### The payload

An event's payload is text. For every topic the core and the loop define, which is every
topic on this page, that text is JSON, by contract: an object, to which fields are added and
from which none is taken away. A reader ignores a field it does not know.

An add-on's own topics (`<add-on>/…`, raised through the `events` capability) may hold any
text. JSON is the convention there too, and what other readers expect, but nothing checks
it.

The file holds a payload as the JSON it is, so a line is decoded once:

```text
{"corduroy-log":5}
[{"id":1,"time":1795368645804,"session":"main","source":"user","cause":null,"topic":"message","payload":{"role":"user","parts":[{"type":"text","text":"hi"}]}}]
```

Where `payload` is a JSON **string**, the string is the payload's text, to be read as the
topic says. That is how the file holds a payload it cannot nest without changing it: text
that is not JSON, JSON written with other spacing or key order than the store's own, and
JSON that is itself a string. It is also how every payload was held before schema version
3, so one rule reads every version: *a string is the text; anything else is the payload*.
Version 1 had no `time`. Version 4 changed two names and no line's shape: a log written
before it has the source `host` where a newer one has `harness`, and the topic `turn/end`
where a newer one has `run/end`. Version 5 is the first whose `session/start` may hold
`with`, what the session is held to: a program that knows only older versions refuses the
log, and does not go on with such a session as if nothing held it. A log begun by an older
version is still read, with the names it has, and the first commit made to it marks it as
version 5.

A store other than the file (`corduroy_core::Log`) keeps the text however it likes; what an
add-on reads through `log-read`, and what `corduroy log` prints, is the text in every case.

## The run

Source: the table in [`src/session.rs`](../../src/session.rs).

| Topic | Source | Payload |
| --- | --- | --- |
| `session/start` | harness | `{"parent", "task"}`, each only if there is one; with `"from"`, the id of an event of `parent`, for a session that [branched](../prototypes.md#x8-a-session-that-branches-from-another) from it there (a prototype): it begins with the conversation `parent` held once that event was stored; with `"with"`, what it was started with and runs as for its life (its [setup](../glossary/sessions.md#setup)): `{"loop", "instructions", "grants", "limits": {"turns"}}`, each only where it was said, `grants` holding for each capability the scopes that must all allow a resource, each `{"allow", "deny"}`, its own first and then those of the sessions above it; with `"via"`, the plugin a person started the session through, where it was a front end and not the host ([a prototype](../prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol)) |
| `message` | user, agent, environment, or `plugin:<name>` | the message: `{"role", "parts"}`; one from a plugin is what a [loop of an add-on](../glossary/loop.md#loop-of-an-add-on) told the model; with `"via"`, the plugin a person's message was given through (the page), where it was not typed at the terminal; with `"message_id"`, the id it was given with (`Outside::say_once`, `corduroy run --id`). One caused by a `message/waiting` is that message, said now |
| `message/repeated` | harness | a message given again with a `message_id` the session already holds under the same `via`, which was not recorded a second time: `{"message_id", "recorded"}` and `"via"` where it came through a plugin; `recorded` is the event it was first recorded as, which is also the cause. Nothing acts on it by default |
| `message/waiting` | user | the same payload as a `message`: what a person said to a session whose run was under way, kept until its time comes. It is not part of the conversation. The `message` it becomes names it as its cause, and until one does it waits: for the run to end, or for the model's next request, as the host said. A [prototype](../prototypes.md#x14-a-message-for-a-session-that-is-working) |
| `tool/call` | agent | `{"id", "tool", "input"}`, caused by its `message` |
| `session/typed` | user | `{"plugin", "command", "rest", "came"}`: the person typed a chat command `plugin` offers, with `rest` after its name; `came` is `shown` (it answered with text, which is not recorded), `said` (it gave the message that follows, said as the person's) or `failed`, with `"error"`. [A prototype](../prototypes.md#x47-chat-commands-a-plugin-offers), raised only with `[experimental] chat_commands` |
| `gate/decision` | harness | `{"point", "id", "tool", "verdict", "reason", "gate", "caller"}`, caused by its `tool/call`. For the point `session/start` (whose request is a [prototype](../prototypes.md#x5-the-decision-point-before-a-session-starts)) it holds the request in the place of the call, `{"point", "session", "parent", "starter", "task", "with", "verdict", "reason", "gate"}`, and is recorded in the session that asked to start the other. With `"ask"`, an id: an ask put to a person at a point other than a tool call ([a prototype](../prototypes.md#x9-an-ask-that-reaches-a-person-anywhere)), as `{"point", "ask", "request", "verdict", "reason", "gate"}`, where `request` is what the gates were asked, as JSON text. One with the verdict `ask` is the question; a later one with `allow` or `deny` and `"answer"`, the id of the `gate/answer` it follows, says the answer was used |
| `gate/answer` | user | `{"id", "tool", "allow", "reason"}`: a person's answer to a gate that asked; with `"via"`, the plugin it was given through (the page), where it was not typed at the terminal. For an ask at another point, `{"point", "ask", "allow", "reason"}`, caused by the `gate/decision` that asked ([a prototype](../prototypes.md#x9-an-ask-that-reaches-a-person-anywhere)). Only one from `user` is an answer |
| `tool/named` | harness | `{"name", "tool"}`: the bare name `name` goes to the tool `tool` (by its full name, `<add-on>__<tool>`), with `"was"`, the tool that held it before, where it moved. Recorded where the log has no `tool/named` for the name or names another tool for it, as the add-on taking it starts; of no session. A name that moves to a tool that takes other input than the model was shown under it is asked about at `tool/name` first, and is not recorded where it was refused |
| `tool/start` | harness | `{"id", "tool"}`: the tool is about to run |
| `tool/progress` | harness | `{"id", "text"}`: what the running call `id` has reported of how far it has got since the checkpoint before (a [progress report](../glossary/tools.md#progress-report), such as the lines a shell command has written), at the grain of the model's checkpoints. Only where the switch [`tool_progress`](agent-file.md#experimental) is on (a prototype). Not part of the conversation: the model is shown the call's result |
| `tool/result` | environment | `{"id", "tool", "ok", "output", "bytes", "tokens"}`, plus `"content"` when the result is not one block of text, and `"signal"` where the call waited and this is what that signal brought (with `"budget"` and `"cut"` as below where its `tool/wait` had a budget). What the tool returned, whole: the `message` that carries it to the model holds it cut where it was more than the call or the step [may add](../design.md#keeping-within-what-the-model-holds). `bytes` is the size of its text and `tokens` what that is counted as (three bytes to a token; an image is not counted). Where the call had a bound, `"budget"` is the tokens the model is shown of it at most, and `"cut": true` says the result is longer than that; what a step's results may add together can cut it further, which only the `message` shows. A log from before the sizes has none. A call the harness stopped waiting for ([`tool_seconds`](agent-file.md#experimental), a prototype) is `"ok": false` with an `output` that begins `tool failed: timed out:`; what its tool returned later is not recorded. The call is kept apart from what its work came to ([decided](../design.md#what-the-record-promises)). A failed call says why as `"error"`: `unknown-tool`, `invalid-input`, `failed` or `denied` (the tool's own error), `refused` (a gate or the person said no), `not-run` (a stop came first), `interrupted` (it was running when its process ended), `timed-out` or `lost` (its signal will not come); a reader takes a word it does not know as `failed`, and a log from before it has none. A call whose tool said what its work came to has `"returned"`, `{"code", "success"}` with each where the tool said it: a command that exited 1 is `"ok": true` with `"returned": {"code": 1}`. An add-on says it through the import [`returned`](capabilities.md#the-imports), as the shipped `bash` does with its exit status. The model is shown neither. The core writes this payload for every call, whoever records it (`corduroy_core::tool::result_payload`): an add-on's call through `tools.call` and an extension's through `Reach` have the same fields; a log from before that has no `bytes` or `tokens` on them |
| `tool/wait` | harness | `{"id", "tool", "signal"}`: the call's result comes with that signal. Where the call had a bound, `"budget"` (tokens) and `"keep"` (`head`, `tail` or `ends`): what the signal brings is held to it, as a result the tool returned would have been. A log from before that has neither, and what came was shown whole |
| `signal` | environment | `{"name", "brought", "payload"}`: what a waiting call waited for, and what it brought: `ok`, `failed` (whoever raised it says the work failed) or `lost` (the harness gave the wait up: the run was stopped, or the child session is gone). A failed or lost signal's result is an error, `"ok": false`. A `signal` without `brought`, from before there was one, brought `ok`. `"error"` is there where a failed signal says why in a word `brought` does not (`interrupted`: work begun by a process before the one that answered, and not begun again), as the call's `tool/result` says it. `"returned"` is there where whoever brought it said what the work came to, and `"content"` (the blocks, as on a `tool/result`) where what it brought is anything but one block of text, `payload` then being its text; the call's `tool/result` has each too, and the model is shown the blocks. The `tool/result` of each call that waited for it follows in the same commit, with `"signal"` naming it, so every call has a `tool/result`; a log from before that has the `signal` alone |
| `model/retry` | harness | `{"provider", "model", "attempt", "kind", "reason", "delay_ms", "by"}`: an attempt at the request failed for `reason` (its `kind` as a failed `run/end` names them) and the request is made again after `delay_ms`. `attempt` counts the retries of one request from 1, whoever made them. `by` says who retries: `client`, where the HTTP client beneath the provider made the request again by itself (its `reason` is in that client's words, and its `delay_ms` is the wait the endpoint asked for, or else what the client's policy gives, near enough); `provider`, for the provider's own policy, which covers what the client does not retry (an answer that breaks off while it is read); a loop or anything else that asks again names itself. A request is made again by one of them only: what the client gave up on is not tried again above it |
| `model/progress` | harness | `{"provider", "model", "tokens", "elapsed_ms"}`, with `"text"`, `"thinking"` and `"calls"` (each `{"id", "tool", "input"}`) where there is some: a checkpoint of an answer the model is still writing. It holds what was written since the checkpoint before; `tokens` is what the attempt has written so far, with `"estimated": true` where that is reckoned from the length of the text (three bytes to a token) and not the provider's count; `elapsed_ms` is the time since the request went out. Written at most every five seconds, counted from the first piece, so a short answer has none. Not part of the conversation |
| `model/partial` | harness | the same fields, holding the whole of what the model had written when its request ended without an answer, and `"why"`: `stopped` (a person stopped the run), `time-limit`, or `failed` with the `"kind"` a failed `run/end` names. Written once, and only if something had been written. Evidence for a reader: it is not part of the conversation, the model is never shown it, and a tool call in it is never run |
| `model/aside` | agent | the answer, as a `message` event holds it, with `"by"`, the layer that did not keep it, and `"why"`: an [answer set aside](../glossary/loop.md#answer-set-aside), which a layer looked at and did not keep. Its request is the `model/request` before it, and what it cost is the `usage` in the same commit. Not part of the conversation: the model is never shown it and a tool call in it is never run |
| `model/request` | harness | `{"provider", "model", "messages", "tools", "estimated_tokens"}`: the model is about to be asked, with that many messages and tools. Its own commit, so its time is when the request went out; the model's `message` (or the `run/end` of a request that failed) is when the answer came. `estimated_tokens` is what the request is reckoned to take (its messages, system prompt and tool declarations, at three bytes of text to a token), which is the only size a request that fails ever has. `"system_hash"` and `"tools_hash"` name the system prompt and the tool declarations it carried, where it carried any: the `model/shown` event with that `hash` holds them. What the provider adds on the way is there where the provider says: `"max_tokens"` (the limit on the answer as the request carries it), `"temperature"`, `"thinking"` and `"timeout_ms"` (what one attempt may take in all). A request something [shaped](../glossary/loop.md#shaping) has `"shaped"`, the names of the layers that changed it in the order they ran, and `"messages_hash"`, the hash of the messages it carried as `model/shown` hashes a text: such a request is not the session's conversation as the log projects it. A log from before these has the first four fields alone |
| `model/shown` | harness | `{"hash", "kind"}` with `"text"` for `kind` `system` (a system prompt) or `"tools"` for `kind` `tools` (the tool declarations: each `{"name", "description", "input_schema"}`): something a model was shown, recorded once for a log, the first time a request carries it, in the same commit as that request and before it. It belongs to no session, since any session's request may name it, so removing a session leaves it. `hash` is the 64-bit FNV-1a hash of the text (of the declarations, as the JSON they are recorded as), in sixteen hexadecimal digits: it tells one prompt from another and is no protection against a text made to collide. It holds nothing the provider was not sent |
| `usage` | agent | `{"model", "input_tokens", "output_tokens", "cache_read_tokens", "cache_write_tokens", "reasoning_tokens", "stop"}`, each count only if the provider gave it; `model` is the model that answered, which is the one the `model/request` before it names unless the reply said another did (`<provider>/<model>` where another provider's answered); `stop` is why the model stopped (`finished`, `limit`: cut off at the most it may write, `tool_calls` or `refused`), if the provider said |
| `compaction` | harness | `{"summary", "keep_from", "by"}`: the messages before `keep_from` are summarised. `keep_from` is a message a step begins with: the person's, where the turn began, or the model's, inside a turn |
| `run/restart` | harness | `{"attempt"}`: an unfinished run was picked up again |
| `run/stop` | user | `{}`: a person asked the run to stop; `{"via"}` where they asked through a plugin (the page) |
| `run/end` | harness | `{"status"}`: `finished`, `cut-off` (the model answered, and the answer stopped at the most it may write, so it is not whole), `turn-limit`, `time-limit`, `output-limit` (the model was still working when the run reached its [`max_turns`, `max_seconds` or `max_output_tokens`](agent-file.md#top-level-keys)), `failed` (with `"reason"`, and `"kind"` where the model gave no answer: `context-overflow`, `rate-limit`, `auth`, `timeout`, `unreachable` or `other`; a reader takes a kind it does not know as `other`), `stopped` or `yielded`. A reader takes a status it does not know as a run that is over without an answer. With `"used"`, where a model request of the run answered: `{"requests"}` and each count of a `usage` event that some request gave, added up over the run's own requests and those add-ons made for its session (`llm/response`), not those of a session it started. A [prototype](../prototypes.md#x7-what-a-run-used-on-its-end) |

A run is **unfinished** from its first `message` to its `run/end`. One that has no
`run/end` because a gate asked, or because a call waits for a signal, is **waiting**, not
interrupted; `corduroy continue` asks the question again rather than counting a restart.

Times say how long things took, since every commit carries when it was stored: the model
from `model/request` to its `message`, a tool from `tool/start` to `tool/result`, a person
from the `gate/decision` that asked to their `gate/answer`. `corduroy report` works these
out.

A tool call leaves a trail, one commit at a time: `tool/call`, then `tool/start`, then
`tool/result` (for a call that waits: `tool/wait`, and the `tool/result` when its signal
comes). After a crash this says whether each call never started (it runs), was
running (it runs again only if `replay-safe`, else the model gets an `interrupted` error), or
finished (its result is handed over from the log).

## The log itself

These belong to no session.

| Topic | Source | Payload |
| --- | --- | --- |
| `process/start` | harness | `{"program", "version", "world", "platform", "pid"}`: what the process that opened the log runs as, recorded before anything else it writes; `world` (the add-on world, such as `corduroy:add-on@0.1.0`) only if it hosts add-ons; `pid` is the process's id, which the signal that stops a run it is working on is sent to ([a prototype](../prototypes.md#x23-the-process-that-holds-the-log-is-named)) |
| `session/removed` | user | `{"session"}`: a person removed that session from the log (`corduroy sessions remove`), with the sessions it started, each leaving one of these |

## Plugins

What the plugin tree records of any plugin, an extension or an add-on. Each names the
plugin under `"plugin"`.

| Topic | Source | When |
| --- | --- | --- |
| `plugin/activated` | harness | `{"plugin"}`: a plugin started |
| `plugin/failed` | harness | `{"plugin", "reason"}`: a plugin could not start (an ungranted import, an error from `activate`, a name already taken) |
| `plugin/disposed` | harness | `{"plugin"}`: a plugin was unloaded |
| `plugin/suspended` | harness | `{"plugin"}`: a plugin was stopped because a service it needs went away; it starts again when the service is back |
| `plugin/replaced` | harness | `{"plugin"}`: a new version of a plugin took the old one's place, after the old one's `plugin/suspended` and the new one's `plugin/activated`. Raised only where something replaces a plugin ([`replace_add_ons`](agent-file.md#experimental), a prototype); a new version that did not start leaves a `plugin/failed` and the old one started again in its place |
| `plugin/dropped` | harness | `{"plugin", "reason"}`: a plugin another asked to load was not loaded, because the one that asked was unloaded first |
| `plugin/log` | the plugin | `{"level", "message", "truncated"}`: a line an add-on wrote with the `log` capability, or an extension noted as itself (a front end whose client left, say) |

## Add-ons

What can happen only to an add-on. Those whose source is `harness` are recorded by the
add-on host and name the add-on under `"add-on"`; the rest are the add-on's own, under its
source `plugin:<name>`.

| Topic | Source | When |
| --- | --- | --- |
| `add-on/requested` | harness | `{"loader", "loaders", "name", "hash", "requires", "grants"}`, and `"guards"` where guards are declared: an add-on asked to load another, in the words the gates were asked in before the load ([Decision points](capabilities.md#decision-points)); `hash` is the SHA-256 of the component; `loaders` is every add-on whose load led to this one, top first, ending with `loader`, and `guards` the decision points the new one may guard (prototypes: [X39](../prototypes.md#x39-a-guard-declared-before-it-starts)) |
| `add-on/trapped`, `add-on/restarted`, `add-on/stopped` | harness | an add-on's instance trapped (`{"add-on", "reason", "traps"}`); it was restarted (`{"add-on", "attempt"}`); it trapped too often and is stopped until reloaded (`{"add-on", "traps"}`) |
| `add-on/cascade` | harness | `{"add-on", "event"}`, caused by that event: the add-on was not called for the event, because it was too many causes deep |
| `add-on/missed` | harness | `{"add-on", "event"}`, caused by that event: an add-on did not hear the event, because it was in a call and as many events were already kept for it as the add-on host keeps (1024 unless the host says otherwise). An event that arrives while an add-on is in a call is otherwise kept, and heard when the call returns |
| `capability/denied` | harness | `{"add-on", "capability", "resource"}`, and `"call"`, the id of the tool call the add-on was serving, where it was serving one: a call outside a grant. For `service` the resource is `<service>:<method>` |
| `secret/refused` | harness | `{"add-on", "secret", "host", "reason"}`, and `"call"` as above: a secret was not written into an add-on's request to `host`. `reason` says why: the secret lists the host names it may be sent to and this was not one, or not with that port, or the request was plain HTTP to another machine. A [prototype](../prototypes.md#x1-a-secret-lists-the-host-names-it-may-go-to) |
| `state/set`, `state/remove` | the add-on | a write to its `state` store; the store is rebuilt from these |
| `llm/request`, `llm/response` | the add-on, or an extension | a completion through `llm`, or an extension's through `Reach::complete`: `{"model", "system", "messages"}`, then `{"model", "ok", "output"}` with the counts and `stop` of a `usage` event, as far as the provider gave them. The model is named `<provider>/<model>` |
| `service/call` | the add-on, or an extension | a call through `service`, or an extension's through `Reach::call_service`: `{"service", "method", "ok"}`, and `"error"` when it failed. Neither the payload nor the answer is recorded |
| `http/request`, `http/response` | the add-on | a request through `http`; secrets named, never shown; bodies left out |

Add-ons may emit topics of their own through the `events` capability (`skills/changed`,
`skills/review-due`) and subscribe to any topic by glob in their `add-on-info`.

## A connected harness

Another harness connected as a plugin
([a prototype](../prototypes.md#x21-another-harness-connected-as-a-plugin), turned on with
[`harnesses`](agent-file.md#experimental)) records what the other side does for a task as
events of the session the task is for. Their source is the plugin, `plugin:harness-<name>`.
`harness` is the name it is connected under, `call` the id of the tool call that handed the
task over, and `remote_session` the other side's own session.

| Topic | Payload |
| --- | --- |
| `connected/start` | `{"harness", "call", "remote_session"}`: the other side has a session for the task, and was prompted |
| `connected/update` | `{"harness", "call", "remote_session", "update"}`: something the other side did, as the protocol's update of a session says it (`tool_call`, `tool_call_update`, `plan`), or what it wrote since the last one, joined into one `agent_message_chunk`. An update longer than 4096 bytes keeps what names it and says `"cut": true`. What the other side's model thinks is not recorded |
| `connected/permission` | `{"harness", "call", "remote_session", "tool", "kind", "verdict", "gate", "reason"}`: the other side asked permission for a tool call of its own (`tool` is its title, `kind` the protocol's kind), the gates here were asked at `connected/permission`, and this is what was answered: `allow` or `deny`, the gate that said it, and why. No gate with an opinion is a `deny` with no gate |
| `connected/end` | `{"harness", "call", "remote_session", "stop"}`: the other side's work on the task is over. `stop` is its reason for stopping (`end_turn`, `max_tokens`, `max_turn_requests`, `refusal`, `cancelled`), `failed` (it refused, or did not start a session in time) or `lost` (it could not be started, went away, or belonged to an earlier process). The `signal` that brings the call its result follows |

## Compatibility

The log file starts with a header line carrying its schema version (currently 5); older
versions stay readable, with the names they have. Events gain fields and topics; they do not
lose or repurpose them.

While a program runs the log only grows. Between runs, removing a session takes its events
out, so a reader must expect gaps in the ids (they are never used again), a `cause` naming
an event that is gone, and, in a log edited by hand, a session whose parent is gone.
Readers should ignore topics and fields they do not know.
