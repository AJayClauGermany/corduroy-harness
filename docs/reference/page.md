# The page's address: what it serves

The [`page` extension](agent-file.md#extensionsname) serves the agent's page on
`127.0.0.1` while `corduroy` drives runs ([how to use it](../how-to/watch-a-run-in-a-browser.md)).
This page lists everything served under its address, for whoever builds another front end
on it: a desktop shell, a script, a client for another device.

**Promised to nobody.** What the page is served and posted is the page's own and may change
with it ([How people meet it](../design.md#how-people-meet-it)). The reads as JSON are a
[prototype](../prototypes.md#x25-the-pages-reads-as-json-for-another-front-end) of what
another front end needs, served only where the agent file turns them on
([`page_json`](agent-file.md#experimental)); no wire format freezes with 1.0.

## Who is let in

Every request is refused with `403` unless

- it is sent to `127.0.0.1:<port>` or `localhost:<port>` by that name (`Host`), so a name
  someone pointed at this machine does not reach it;
- its path begins with the token, `/<token>/`, which `corduroy` prints when it opens the
  page and which is new every time. It is never recorded.

A post must also say it comes from the page, `Origin: http://127.0.0.1:<port>` (or
`localhost`), and be `Content-Type: application/json`. A browser sets `Origin` itself; a
program that is not a browser sends it as the page would. The check keeps other pages out;
the token is what keeps other programs out.

Each request is one connection: no keep-alive, nothing cached (`Cache-Control: no-store`),
a body of at most 64 KB.

## Reads

All are `GET /<token>/<file>`, served only with
[`page_json = true`](agent-file.md#experimental) in the agent file's `[experimental]`
table; without it each is `404`. With it, every other method on them is `405`.

| File | What it holds |
| --- | --- |
| `index.json` | `{"format", "generation", "chunks", "last", "events", "behind", "heard", "queue"}`: `last` is the id of the last event stored, `events` how many there are, `heard` whether a message posted to `say` would be run (a conversation, not `corduroy run`), `queue` how a message for a session that is working is kept (`"after"`, `"steer"`, or `null`: refused) |
| `events.json?after=<id>&limit=<n>` | `{"after", "reached", "last", "more", "events"}`: the events with ids after `after` (0 unless said), oldest first, at most `n` (500 unless said, and never more). Read on from `reached` while `more` is true. Each event is as below |
| `agent.json` | what the agent has now, as its registries hold it (`corduroy check` without the agent file): `tools`, each `{"name", "description", "input_schema", "read_only", "replay_safe"}`; `points`, the declared decision points, each `{"name", "description"}`; and the names in each other registry: `gates`, `models` (the loop's among them), `kernels`, `services`, `steps` (loop steps extensions added), `loops`, `layers` (what takes part in a step, compaction's `compact` among them), `shapers`, `fronts` |
| `asks.json` | `{"asks"}`: every gate's question nobody has answered yet, each `{"session", "call", "tool", "input", "reason", "gate"}`. `session` and `call` are what an answer names |
| `live.json` | `{"sessions"}`: by session, what its model is writing of an answer that is not yet in the log, `{"request", "text", "thinking", "calls", "missed", "restarts"}`. `request` is the id of the `model/request` it answers; `calls` each `{"id", "tool", "input"}`, the input as the text written so far; `missed` says the start of it went by unread; `restarts` how many times the request was made again. A preview, never recorded: the answer is the `message` event once it is whole. A session leaves the list when it is |

An event is `{"id", "time", "session", "source", "cause", "topic", "payload"}`: `time` in
milliseconds since the Unix epoch, `session` `null` for one about the whole agent, `payload`
the JSON it holds (text where it is not JSON). A payload over 256 KB is cut to its first
4000 characters, as text, and the event says `"cut"` with its whole length. What each topic
holds is in [Events](events.md).

The page itself reads as scripts, whatever the switch says, so that the same files open
from a disk: `index.js` calls `corduroyIndex(index)` with what `index.json` holds, and
`events-NNNNNN.js` (six digits) calls `corduroyChunk(N, events)` with the events whose ids
are from `200·N + 1` to `200·(N + 1)`. The [`viewer`](shipped-add-ons.md#viewer) add-on
writes the same two kinds of file. Served, `agent.js` calls `corduroyAgent(agent)` and
`live.js` calls `corduroyLive(live)` with what `agent.json` and `live.json` hold.
`index.html`, `app.js` and `style.css` are the page.

## Posts

All are `POST /<token>/<what>` with a JSON body. Each records and returns; the host takes
the run on. A `200` is `{"ok": true}`; anything else is `{"error"}` in words to show.

| What | Body | Records |
| --- | --- | --- |
| `answer` | `{"session", "call", "allow", "reason"}` | the person's answer to the gate that asked about `call`. `reason`, when `allow` is false, is what the model is told. `409` if nothing waits on that call (it may have been answered at the terminal) |
| `say` | `{"session", "text"}` | a message from the person to the session, which begins a run. `409` while the session works (unless `queue` says it is kept) and where the command takes no prompts (`heard` is false) |
| `stop` | `{"session"}` | a stop of the session's run. `409` if it has none |

Each event these record names the page as `via`.
