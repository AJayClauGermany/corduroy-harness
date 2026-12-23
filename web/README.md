# corduroy in a web page

**A prototype, promised to nobody** (X40 in [`docs/prototypes.md`](../docs/prototypes.md)).
The harness's own core and loop, compiled to WebAssembly (`crates/corduroy-web`), with
everything an operating system gave them on a desktop handed in by the web page: the model,
the files, a shell, secrets, the log, and an add-on host on the browser's own WebAssembly
engine. Meant for seeing how a harness fits together: every step is an event on the web page.

Once the web page is loaded, and a model is in the browser's cache, it needs no network.

## Build

```bash
scripts/web.sh
```

It needs the `wasm32-unknown-unknown` target, `wasm-bindgen` at the version `Cargo.lock`
holds (the script says which, and how to install it) and Node.js 22. It writes `web/dist/`:
the harness (`pkg/`), each shipped add-on transpiled by jco (`add-ons/<name>/`, with
`add-on.json` listing what it imports), and what a web page imports beside them (`vendor/`:
just-bash bundled for the browser, WebLLM). `scripts/web.sh --pack <dir>` also writes
`<dir>/corduroy-web.tar.gz`, the package as a site embeds it. The `Web` workflow builds
and tests it on every change and keeps that archive as an artifact, and the release of each
commit on main carries it.

```bash
cd web && npm test                 # the WebAssembly and the JavaScript, in Node
node test/browser.mjs shot.png     # the demo in Chromium (needs Playwright)
```

Serve `web/` and open `demo/index.html` for the demo: a scripted tour of the parts with no
download, or a model on WebGPU through WebLLM (Qwen3.5 0.8B, Qwen3 0.6B, LFM2.5 1.2B).

## Embed

```js
import { Bash } from "just-bash"; // an import map: "../dist/vendor/just-bash/browser.js"
import { Agent, AddOnHost, Workspace, loadBuilt, start, webllm, workspaceTools } from "./corduroy-web/src/index.js";

await start(); // fetches dist/pkg/corduroy_web_bg.wasm
const workspace = new Workspace({ "notes.md": "# Notes\n" });
const agent = new Agent({ provider: webllm(engine), system: "Use the tools.", maxTurns: 12, maxSeconds: 300 });
agent.extension("workspace", { tools: workspaceTools({ workspace, bash: new Bash({ fs: workspace }) }) });
await loadBuilt(new AddOnHost({ agent, workspace }), new URL("./corduroy-web/dist/add-ons/", location.href), "search", {
  grants: { "fs-read": ["/work", "/work/**"] },
});
agent.subscribe("*", (event) => console.log(event.topic, event.payload));
agent.watch(null, (shown) => shown.type === "text" && show(shown.text)); // never recorded
const outcome = await agent.run("What do my notes say?");
```

| Part | What the web page hands in |
| --- | --- |
| `Agent` | The harness: `new Agent({provider, model, system, maxTurns, maxSeconds, maxOutputTokens, events, store})`, `run`, `continueRun`, `answer`, `stop`, `events`, `subscribe`, `watch`, `extension`, `secret`, `secretFor`, `record`, `describe`. `maxSeconds` is kept between steps by the web page's clock; `maxOutputTokens` needs the reply's `usage.completion_tokens`. `watch(session, fn)` is handed what the model is writing (`{session, type, text}` and the like), which is never recorded. |
| A provider | `{complete(request, onPiece, onRetry)}`, in the chat-completions shape; `onRetry(why)` when it makes the request again (on another device, say), which is recorded as `model/retry`. A reply's `reasoning_details` (what OpenRouter gives for a model that signs its reasoning) are kept in the log and sent back unchanged. `webllm(engine)` and `transformersJs(generator, TextStreamer)` for a model in the web page (tools in the prompt, `<tool_call>` read back: `textModel`); `chatEndpoint` for an API; `simulatedEndpoint` for an API simulated in the web page; `scripted` for tests. |
| An extension | `agent.extension(name, {tools, prompt, gate})`, in JavaScript. A tool's `run` returns its result or a promise of it; a call that answers with a promise is an errand, so the run waits in the log and nothing blocks the web page. A tool marked `errand: true` has its `run` called only when the agent carries the call out, one call at a time in the order the model asked, so a step's calls do not overlap. A tool may return `{content: [...], returned: {code, success}}` to say what its work came to apart from whether the call succeeded: the web page's `bash` returns its exit status so, and the `tool/result` records it as `returned`, while a call that failed says why as `error`. A shipped add-on says its own through the import `returned`. A tool's `resultTokens` and `keep` (`head`, `tail`, `ends`) hold its result to a budget. After a reload, `continueRun()` takes the run on: a call still waiting is made again if its tool says `replaySafe`, and fails otherwise. |
| `Workspace` | Files in memory, read synchronously (add-ons' `fs-read`, `fs-write`) and through just-bash's `IFileSystem` (`bash`). |
| `workspaceTools` | `bash` (just-bash), `read`, `write`, `edit`, `ls`. |
| `SessionSecrets` | Values in `sessionStorage`, registered in the core's `Secrets` with the host names they may go to: `agent.secretFor(name, url)` hands one out only for those, over HTTPS or to this machine. |
| `storedEvents` | The log in a `Storage`: give its `events` and itself as `store`, and a reload opens the agent where it was. |
| `AddOnHost` | The shipped add-ons, run on the web page's WebAssembly engine, linked only to what they were granted. Offers `fs-read`, `fs-write`, `clock`, `random`, `state`, `session`, `log`, `events`; `kernel` answers `unavailable`; `tools`, `service`, `add-ons`, `llm`, `secret`, `http`, `log-read` are not offered, and an add-on that imports one does not start. |

What the prototype found, and what is missing, is in `docs/prototypes.md` (X40).
