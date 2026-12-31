# corduroy-harness

A plugin-first agent harness in Rust. A small core provides a plugin tree, an event stream and
the registries plugins contribute to; everything else (the model, tools, prompt text,
kernels, reactions to events) is a plugin, either native Rust or a capability-gated WebAssembly component. The agent loop is
the harness's own (`src/harness.rs`), over the core's `Message`; oi-kit is used only behind
the provider boundary, in `corduroy-providers`. `docs/design.md` explains where each idea
comes from and why.

Three tiers: the **core** (the contract; changes rarely), **extensions** (plugins compiled
in: native Rust, trusted, extending what the core can do) and **add-ons** (plugins that are
WebAssembly components: granted capabilities, plugged in without a rebuild). **Plugin**
covers both of the last two: anything plugged in through `corduroy_core::Plugin` and
unplugged again. The line between them is how they get in, not what they contribute: an
extension needs the command rebuilt, an add-on is a `.wasm` file. **A name says which it
means.** *Plugin*, in prose and in an identifier, is for what holds of both (`Plugin`, the
plugin tree, `plugin/activated`, the source `plugin:<name>`). What reaches add-ons only says
*add-on* (`[[add-ons]]`, the `add-ons` capability, `add-on/load`, `add-ons/`, `WasmAddOn`),
spelled `add-on` in prose, keys and topics and `add_on` or `AddOn` in code. `docs/design.md`
says what goes where ("Three tiers") and which contracts must not break ("What is stable").

Read `GLOSSARY.md` after this file. It defines the words the code and the docs are written
in: many are ordinary words with a narrow meaning here (*effect*, *commit*, *step*, *turn*,
*host*, *service*), and several mean two things. It holds the most important words; the
rest are by topic in `docs/glossary/`, so read the file for the topic you are working on.

## Layout

| Path | What it is |
| --- | --- |
| `crates/corduroy-core` | **`no_std` + `alloc`, synchronous.** The shape of a harness, and the common language plugins speak to each other in; what fills it is elsewhere. Zero dependencies with the default `std` feature; without it, its lock comes from the `critical-section` feature (the device supplies the implementation; see "Without the standard library" in `docs/design.md`). Plugin contexts (`App`, `Context`, `Plugin`), capabilities (`Grants`, `Scope`), the current call (`call`: which session and tool call a thread serves, waiting for a signal, carrying the call to another thread (`call::carry`), being told of a stop (`call::Stop`, `call::on_stop`), and, a prototype, telling how far the work has got (X33: `call::progress`)), the plugin tree (and, a prototype, `App::replace`, a new version of a plugin in the old one's place: F8; X38), the `EventStream` (commits, one way to read, `read(&Query)`, `SessionId`, the `Log` trait), and the `Tools` / `Prompts` / `Gates` / `Services` / `Models` registries. The registries hold traits only: stores and models are implemented elsewhere. **A part belongs here only if removing it would let some plugin break a guarantee for every other plugin** ("The core boundary" in `docs/design.md`). |
| `crates/corduroy-backends` | **`no_std` + `alloc`, on the core alone.** What a plugin uses to reach outside the harness: the `Kernels` (with `std`), `Secrets` and `HttpClients` registries with their traits, and `Backends`, the plugin that provides all three. The harness makes none of them: a host that wants them plugs `Backends` in before what injects them (the command does), and a plugin that needs one stays `Pending` where nobody has. |
| `crates/corduroy-add-on` | **`no_std` + `alloc`, on the core and the backends.** The contract every add-on host keeps: the capabilities, naming, narrowing a grant, protected paths, bounded waits, the add-on events' topics, the `AddOnHost` trait, and the two decision points add-on hosts ask at (`add-on/load`, `tool/name`), which each host shares when it is applied (`share_points`). |
| `crates/corduroy-jsonl` | A store for the event stream: `JsonlLog`, one line per commit under a versioned header, and `remove`, which takes whole sessions out between runs. Stores implement `corduroy_core::Log` and live outside the core. |
| `crates/corduroy-cli` | The `corduroy` binary (`cargo corduroy`), a thin `main` over the library: `agent` reads the agent file (TOML: providers, kernels, secrets, extensions, add-ons with grants) and assembles the harness from a `corduroy_std::Standard` (`assemble_from`), protecting the log and the agent file; `extension` re-exports the extension kinds; `command` is the command line (`main_standard`, `main_with`, and `run_on`, the same with its arguments, input and output handed over), with `secrets`, `init`, `doctor` and `sessions` (which session a command is for: a new one, named for when it was made, for a conversation or a `run`, the last one for the rest) in modules under it; `terminal` shows events as they commit and answers gate asks, racing what is typed (`Lines`, read on a thread of its own) against an answer recorded at a front end. `report` reads what a run did and how long each part took off the log (`corduroy report`). `experimental` is the agent file's `[experimental]` table: the switches that turn prototypes on for one agent (`SWITCHES` is the one list, which `corduroy experiments` prints), promised to nobody; `belts` is its `[experimental.belts.<name>]` tables (H20; X46), put with the file's own add-ons as it is parsed and turned by `/belts`; `command` asks the plugins for a `/command` it does not have, where the switch `chat_commands` is on (H21; X47). Two commands are prototypes too: `acp` (the command driven over the Agent Client Protocol: it adds the `x-acp-agent` front end and stays up, `stay_up` in `command`) and `init --url … --model …` (`Served` in `agent`). End-to-end tests drive the binary against a fake OpenAI-compatible server on loopback; `tests/keyring.rs` runs the command in the test's own process (`run_on`) with a keyring in memory, never the system's; `tests/acp.rs` drives the binary over the protocol, and one binary with another; `tests/local_model.rs` holds the evals (ignored by default), which drive it against a real small model. |
| `crates/corduroy-mcp` | `mcp_server`: one MCP server as an extension, its tools as `<server>__<tool>`. A stdio server is started through `Kernel::spawn`, never directly. Tests use a Python fixture server (`tests/fixtures/server.py`). |
| `crates/corduroy-providers` | Real model providers built from `oi-kit-providers` (`ProviderSpec` → `Arc<dyn corduroy_harness::Provider>`), converting messages, tools and usage at the boundary (`adapter`). The only crate that sees oi-kit's types. |
| `crates/corduroy-http` | `UreqClient`, the `HttpClient` behind the `http` capability (no redirects), and the `http_client` extension. |
| `crates/corduroy-chatgpt` | Sign in with ChatGPT (OpenAI's open-source token-sharing flow): `ChatGpt::sign_in` (dynamic registration, PKCE, loopback callback, ID token verified against the issuer's keys), `Store` (the sign-in, in a `Vault` such as the keyring, or in the person's own directory, mode 0600), `ChatGpt::token` (renewal under a file lock), `chatgpt_secret`, the token as a `Secret`, and `advice` (what to tell the person when the plan refuses). Tests run against a fake issuer on loopback. Tokens never go in an error, a log or `Debug`. |
| `crates/corduroy-keyring` | The operating system's keyring: `Keyring` (reachable, get, set, remove one item under the service `corduroy`), `Os` (the macOS Keychain, the Windows Credential Manager, the Secret Service over D-Bus; a value longer than one Windows credential is kept as numbered pieces), `Memory` and `Missing` (for tests: one that forgets, one that is not there), and `keyring_secret`, an item as a `Secret`, read once for a run. No fallback where a machine has none. Its one test of the real keyring runs only where `CORDUROY_REQUIRE_KEYRING` is set (CI, on all three systems), so a test run never touches a person's own. A value never goes in an error, a log or `Debug`. |
| `crates/corduroy-page` | `page`: the agent's page in a browser, served on `127.0.0.1` while the host drives runs, as an extension (`[extensions.<name>] kind = "page"`). It serves the page in `add-ons/viewer/page/` and the events as the scripts that page loads, and takes back an answer to a gate's question, a message for a session and a stop, each of which it records through `Outside`. A prototype (P14; X25), off unless the switch `page_json` is on (`Config::json`, built by `corduroy_experimental::page_json` in place of the `page` kind): what it reads is served as JSON too (`agent.json` from the registries, `events.json`, `asks.json`, `live.json` from the live channel), for another front end; `docs/reference/page.md` lists it. The page itself reads the same as scripts (`agent.js`, `live.js`) either way. Opt-in: the default agent has its entry commented out. It registers a `Front`; its address holds a token, new at each opening and never recorded. Tests drive it over a loopback socket. |
| `crates/corduroy-shell` | `ShellKernel`, a persistent shell (POSIX, or PowerShell: `ShellKernel::powershell`) as a `Kernel` that can also `spawn` processes, and the `shell_kernel` extension. `confine`: the confined shell (`Confinement`, made ready as `Confined` and given by `ShellKernel::confined`), held by Landlock on Linux (`confine/landlock`, from a thread of its own that restricts itself before it starts the process) and by Seatbelt on macOS (`confine/seatbelt`, `sandbox-exec` as the launcher), its host names held by a proxy on loopback (`confine/proxy`); what it does not hold is `Kernel::unheld`. `corduroy-std`'s kind `confined-kernel` builds it, and it is the default agent's shell on Linux and macOS. Its tests (`tests/confined.rs`) skip where the system cannot confine a shell unless `CORDUROY_REQUIRE_CONFINEMENT` is set (CI, on Linux and macOS). Its PowerShell tests skip without PowerShell unless `CORDUROY_REQUIRE_POWERSHELL` is set (CI, on Linux and Windows). |
| `crates/corduroy-wasm` | The WebAssembly add-on host, on wasmtime: the reference one, which the `Standard` ships as the kind `wasm` (`corduroy_std::add_on_host`; an `[[add-ons]]` entry names its add-on host by `runtime`). Implements `corduroy_add_on::AddOnHost` and keeps the contract written there. Loads components built against `wit/corduroy.wit` as `Plugin`s (`WasmAddOn`); links only granted interfaces. A prototype (D13; X37), off unless the switch `hearing = "granted"` is on: `WasmRuntime::with_granted_hearing` holds what an add-on hears to its `log-read` grant (`add_on/hearing`). Another (D13 and H19; X39), off unless the switch `guards = "declared"` is on: `WasmRuntime::with_declared_guards` lets an add-on gate only the points its entry lists in `gates`, and one an add-on loads only what its loader may. A third (H21; X47), off unless the switch `chat_commands` is on: `WasmRuntime::with_chat_commands` registers the service `chat-commands` an add-on provides as `chat-commands/<add-on>`, and without it registers nothing. An add-on's tools are registered as `<add-on>__<tool>`, but for those `WasmAddOn::bare` gives a bare name (the agent file's `[tools]`). |
| `src/` (`corduroy-harness`) | **`no_std` + `alloc`, any executor**, like the core: features `std`, `tokio` (default; tool calls on tokio's blocking pool), `critical-section`. It carries no extensions: the shell kernel, the file log, providers, the WebAssembly add-on host and the rest are `corduroy-std`'s, and it never depends on one. The loop and its parts: the `Loop` trait, the `Loops` registry and `StandardLoop` (`src/loops.rs`; what each step does, swappable by name), `ServiceLoop` (`src/service_loop.rs`: a loop an add-on defines, by answering for each step as the service `loop/<name>`; `tests/service_loop.rs`), `Harness` (sessions, `run_in`, `continue_run`, `answer`, `signal`, `stop`, `step`, and the loop itself), `Layer`, `Layers`, `Due` and `Taken` (`src/layer.rs`: the one way to take part in a step, asked at each point of the standard step about what is due; decided), shaping a request (`src/shape.rs`: `Shaped`, `shape_fn`), what a session is started with (`Setup`, `src/setup.rs`: its loop, instructions, grants and turns, in its `session/start` as `with`; `tests/setup.rs`), `Outside` and the `Fronts` registry (`src/outside.rs`: what an extension may do to runs from outside them, and what the host opens before it drives), the live channel (`src/live.rs`: what a model is writing, shown to whoever watches a session, never recorded) and what is kept of it (`src/hearing.rs`: `model/progress` checkpoints and `model/partial`), `Journal` (one step's effects to one commit), `message` (the `message` event's JSON, and the oi-kit shape old logs hold), asking the gates (`src/gates.rs`, `Run::ask_gates`), the `sessions` service (`src/children.rs`: child sessions, and the add-on binding of what `Outside` gives an extension, `wait`, `signal`, `waits` and `say`, by the same code; a signal says what it brought, `Brought`: `ok`, `failed`, or `lost` from the harness alone), `PluginTools`, the `provider` plugin and `asked`, which asks an entry of the core's `Models` as the loop does (`src/provider.rs`). Async (tokio). The harness owns tool deadlines (`Harness::with_tool_limit` on Tokio, X13). The agent-file limit remains experimental. Other experiments include a message kept for a session that is working (`Queueing`, `Journal::queue`, the topic `message/waiting`; decided, and on in the command, with steering, `Queueing::NextRequest`, the part still tried), a way to run a whole `Message` (`Harness::run_message_in`), one tool call that leaves its trail with the step's results recorded apart (`Run::call_tool`, `Run::record_results`, `Called`; X31), an answer looked at before it is recorded and set aside as `model/aside` (`Due::Keep`, `Effect::aside`, `Session::asides`; X34) and what a running tool call reports of how far it has got, shown live and checkpointed as `tool/progress` (`Harness::with_tool_progress`, `src/tool_progress.rs`; X33). Every run is held to `STEP_LIMIT` steps in a row that ask the model nothing, by the driver and outside any loop (`Harness::with_step_limit`; decided). Another is the host's timer (`Timer`, `src/timer.rs`, `Harness::with_timer`; X44), which wakes a model request at the run's time limit on any build. Decided and no longer prototypes (G29 and G34): errands, for a host whose tools answer later (`src/errand.rs`): a tool that only waits for `<owner>/<call id>` (`errand::tool`), the calls that wait so read from the log with their tool's `replay_safe` (`Harness::errands`), and `Harness::carry_out`, which does each with the host's function and brings what it came to (a `Done`, text or blocks, or an `Undone`, `failed` or `interrupted`; `Harness::signal_done`, `signal_undone`); and a call kept apart from what its work came to: a failed call says why as a word (`Failure`, `ToolResult::failed_as`, `"error"` on `tool/result`), and a tool may say what its result came to, its own code and whether that was a success (`Returned`, `ToolOutput::with_returned`, `errand::Done`, `"returned"`; an add-on through the import `returned`), which leaves the call a success. The core writes every `tool/result`'s payload (`corduroy_core::tool::result_payload`), for the loop, `Reach` and the add-on hosts alike. A message given with an id is recorded once (`Outside::say_once`, `Harness::run_message_with_id`, the topic `message/repeated`; decided, G30). Four more are additions something outside a run uses (`src/outside.rs`; X20 and X21): `Outside::start`, `say_message`, `signal` and `waits`; `Arrivals` (`Harness::arrivals`: the sessions something was recorded for from outside, which a host that stays up takes on); and `Front::closed`. `tests/outside.rs` holds them. |
| `wit/corduroy.wit` | The add-on world: the typed boundary between the add-on host and an add-on. Each imported interface is one capability, but `names` (what the add-on's own tools go by) and `returned` (what the work of the tool call it serves came to), which need no grant. |
| `add-ons/` | The add-ons. **Separate workspace**, built for `wasm32-unknown-unknown`: `guest` (the `corduroy-guest` crate every Rust add-on builds on: bindings generated once, an `AddOn` trait with default exports, `export!`), `pi-tools` (read, write, edit, bash, tree), `shell-tool` (a library, not an add-on: `bash`'s contract, which `pi-tools` and `lean-shell` build on), `lean-shell` (`bash` in `pi-tools`' place, each command through `rtk`; the drop-in replacement `tests/replacement.rs` proves, given the bare name `bash` by `[tools]`), `skills`, `approval` (a gate: permission modes), the Goose-baseline add-ons `hints`, `todo`, `memory`, `recall`, `summarize`, `compact` (the `compaction` service), `subagents` (`delegate`), `inspect` (a gate) and `add-on-manager`; `review` (a second model reviews the change); `search` (`grep` and `find` through `fs-read` alone), `fetch` (`web_fetch`), `today` (the date in the prompt), `saved-prompts` (a prototype, X47: prompts kept as files, typed as chat commands) and `viewer` (the log as a page of files, in `add-ons/viewer/page/`); and, for the tests only, `testbed` (host calls, loads, echoes and traps on demand), `pair` (the test-driven pair, two agents with loops, tools and views of their own: `tests/pair.rs`) and `probe` (`fs-read` alone, the probe `corduroy-conformance` checks the WebAssembly add-on host with). |
| `sdk/js`, `sdk/python` | Guest SDKs: write an add-on in JavaScript/TypeScript or Python; `corduroy-js build` / `corduroy-py build` make a component importing only the listed capabilities. `sdk/js/script-host` is the script host (automations as scripts). |
| `docs/` | User documentation, organised by [Diátaxis](https://diataxis.fr) from `docs/README.md`: `tutorials/`, `how-to/`, `reference/` (command, agent file, capabilities, shipped add-ons, events, the script host), `explanation/`; plus `design.md` (the design record), `guest-languages.md`, `open-questions.md` (the decisions still to make before 1.0: questions and directions, never answers; a decided entry is deleted there and its answer written where it belongs) and `prototypes.md` (one built form of an open answer, with what it found; its question stays open; its "What is missing" lists the gaps the prototypes met in the core and the loop, to be worked from) and `settled.md` (what a test decided, with the commit to go back to) and `table-stakes.md` (what 40 other harnesses document, which tier each feature belongs in and what is missing here; its counts are in `table-stakes/matrix.csv`). **Update the matching reference page when you change a command, an agent-file key, a capability, a shipped add-on's tools or configuration, or an event topic.** |
| `GLOSSARY.md`, `docs/glossary/` | The project's vocabulary, each word defined in one place. `GLOSSARY.md` is kept small: the most important words, and for each topic the list of words its file holds. `docs/glossary/` has a file for each topic, with all of that topic's other words together (`plugins`, `capabilities`, `add-ons`, `kernels`, `tools`, `gates`, `models`, `secrets`, `log`, `sessions`, `runs`, `loop`, `command`, `front-ends`, `project`). An entry says what the word means here, what it is not, and whether the thing is built, planned or a prototype. |
| `examples/` | `demo.rs` (`cargo demo`: a scripted model through the shell kernel and two add-ons); the same `notes` add-on in each guest language, built by `scripts/guests.sh`; `local-model/corduroy.toml`, an agent with most of the shipped add-ons on and its model served on this machine (the agent `cargo eval` runs; the default agent turns on fewer); `local-model-lean/corduroy.toml`, the same with the file tools and search alone, for a small model; `chatgpt-plan/corduroy.toml`, the same agent paid by a ChatGPT plan; `gateways/corduroy.toml`, the lean agent with an entry for each model gateway in `docs/how-to/use-a-model-gateway.md`; `small-model/corduroy.toml` and `haiku/corduroy.toml`, the lean agent on a model served on this machine and on a small hosted one, with the `[experimental]` switches meant for a small model on. `local-model/` and `local-model-lean/` have no switch on, so that what is measured against them stays what it was. |
| `crates/corduroy-std` | The standard extensions for an ordinary computer (macOS, Windows, Linux): `Standard`, the set as swappable parts (extension kinds: kernels as `<kind>-kernel`, `[mcp.*]` as `mcp`, `[secrets.*]` as `env-secret` or `<kind>-secret`, `http-client`, `nudges`: an empty answer asked for once more and a call repeated with one result no longer run; `compaction-layer` (`compaction`), which every agent gets: a summary in place of the start of a long conversation, where a plugin provides the `compaction` service; sign-ins by kind, which `corduroy login` runs; the keyring, with how a value is put into it (`Keep`, which `corduroy secrets set` runs) and how each kind of secret says it stands; extensions every agent gets; the log store; add-ons on or off), `Extensions`/`Asked`/`Places` (the CLI re-exports them), and re-exports of the std extension crates. It holds no prototype: those are `corduroy-experimental`'s. |
| `crates/corduroy-experimental` | **Prototypes, promised to nobody**: what a switch of the `[experimental]` table loads, each an extension kind whose name begins with `x-` (`kinds`) (`x-go-on`, `x-fallback`; `x-packages`, add-ons the agent writes as packages the person allows, which the command loads after the agent file's add-ons with its runtime as the provision `x-add-on-runtime`; `x-scheduler`, a tool call that waits for a time; `x-add-on-shaping`, a layer that asks the add-on that provides `shaping`; `x-together`, a layer that makes a step's read-only calls side by side; `x-prompt-order`, a layer that sends the prompt parts that vary after the conversation; `chat_commands` (X47), which is no kind: the chat commands plugins offer through the service `chat-commands/<plugin>`, which the terminal asks; `belts` (X46), which is no kind: `Belted`, a plugin around an add-on or an MCP server that takes back the tools its tool belt's level does not offer; and the two of `corduroy-acp`: `x-acp-agent`, which `corduroy acp` loads, and `x-acp-client`, which the switch `harnesses` loads). The command adds these kinds to its `Standard` as it reads the table (`Experimental::standard` in `corduroy-cli`), so the standard set holds only what ships promised. |
| `crates/corduroy-cabi` | **A prototype, promised to nobody** (G23 in `docs/open-questions.md`; findings in `docs/c-extensions.md`): an extension written against a C header (`include/corduroy.h`, mirrored by hand in `src/abi.rs`) as a `Plugin`, `CExtension`. Not in the command or the `Standard`. The one crate of the root workspace with `unsafe`, all of it in `src/raw.rs` and below; it carries a copy of the workspace lint table with `unsafe_code = "deny"`, to be kept in step. Features: `harness` (a provider answered through a completion), `load` (`CExtension::open`: an extension from a shared library at run time, never unloaded). Its tests run `examples/c/notes.c`, which the build script compiles where there is a C compiler; without one they are left out, unless `CORDUROY_REQUIRE_C` is set (CI). |
| `crates/corduroy-folder` | **A prototype, promised to nobody** (C21 and C13 in `docs/open-questions.md`; findings in `docs/prototypes.md`, X11): the log as a folder, `FolderLog`, with a file for each session read when asked for, `last.jsonl` keeping a commit whole across files, and `remove`. Each file is written with `corduroy_jsonl::line`. Not in the `Standard`: an agent file reaches it only by the switch `store = "folder"` of its `[experimental]` table. `crates/corduroy-cli/tests/folder_store.rs` runs the command over it. |
| `crates/corduroy-acp` | **A prototype, promised to nobody** (H16 in `docs/open-questions.md` and the second proof the freeze waits on; findings in `docs/prototypes.md`, X20 and X21): the Agent Client Protocol, both ways, written by hand over `serde_json` (`protocol/wire`: JSON-RPC, a message to a line). `agent` is corduroy as the protocol's agent, a `Front` that records through `Outside` and never drives (`protocol/agent/serving` is one connection; `updates` and `content` are the mapping, as pure functions). `connected` is another harness connected as a plugin: started through `Kernel::spawn` at first use, a tool `<name>__prompt` that waits for the signal `harness-<name>/<call>`, the `connected/…` events, and the decision point `connected/permission`; one thread (`protocol/connected/worker`) owns the connection and does all the recording. Its tests connect one corduroy to another in process, through a kernel of the test's. |
| `crates/corduroy-conformance` | For the tests, in no command (whether it is published is A12): checks of a `Log` store, an `HttpClient`, a `Kernel` and an `AddOnHost` against their traits' rules (`log::check`, `http::check`, `kernel::check`, `add_on::check` with a probe add-on in the add-on host's own form: `add-ons/probe` for the WebAssembly one), each returning the rules found `Broken`. Its tests hold what ships to them, and implementations that break one rule each. |
| `crates/corduroy-js` | For the tests, in no command: `JsHost`, an add-on host that is not WebAssembly (JavaScript on QuickJS), built from `corduroy_add_on` alone and held to `add_on::check`, so that the contract stays whole outside `corduroy-wasm` (F7). Only `fs-read` is built. |
| `crates/corduroy-web` | **A prototype, promised to nobody** (P14, G26 and F7 in `docs/open-questions.md`; findings in `docs/prototypes.md`, X40): the core and the loop in a web page. Built for `wasm32-unknown-unknown` **without `std`** (the `critical-section` feature; on that target `std`'s clock and threads panic) and bound to JavaScript by wasm-bindgen as `Agent`. The web page is the host and hands in the model (`bridge::PageModel`, a request in the chat-completions shape: `chat`), the clock, the log's store, extensions (tools, prompt parts, gates) and secrets. A tool that answers with a promise is an errand (`<extension>/<call id>`) that the agent carries out once it settles, and one marked `errand: true` has its `run` called only then, in order; a tool may return `{content, returned}` to say what its work came to (decided); `continueRun` takes a session on after a reload. Budgets (`maxSeconds`, `maxOutputTokens`, a tool's `resultTokens`), the live channel (`watch`) and a provider's retries (`onRetry`) are handed through `Agent`. JavaScript values stay on the web page's thread, held by number (`bridge`). Its tests are of the pure parts (`chat`, `record`); the rest is tested from `web/`. |
| `web/` | **A prototype** (X40): the JavaScript side of `corduroy-web`, `@corduroy/web`, with its own `package.json`. `src/`: a workspace in memory read synchronously and as just-bash's `IFileSystem`, the web page's tools (`bash` through just-bash), secrets in `sessionStorage`, the log in a `Storage`, models (`webllm`, `transformersJs`, `textModel`, `chatEndpoint`, `simulatedEndpoint`, `scripted`) and `AddOnHost`, an add-on host on the browser's WebAssembly engine that loads the shipped add-ons as jco transpiled them. `demo/` is a page to see it; `test/` drives it in Node (`npm test`) and in Chromium (`test/browser.mjs`). `dist/` is built, not kept. |
| `tests/embedder.rs` | **A prototype** (G5 and G22; X10): an agent that is not the shipped one, built from the core and the loop alone, with no add-on host. A test named `as_it_stands_…` holds down something the surface does not give; when one fails because the surface now gives it, change the entry in `docs/prototypes.md` with the test. |
| `flake.nix`, `flake.lock` | The command and its add-ons as a Nix package, laid out as a downloaded build (`libexec/corduroy/` with `add-ons/` beside the command, `bin/corduroy` a link), a check that runs `init` and `check` on it, and a shell with the toolchain. `Cargo.lock` and `add-ons/Cargo.lock` are read as they are; nothing to update by hand when they change. `.github/workflows/nix.yml` runs `nix flake check` on every change. |
| `crates/corduroy-scripted` | `ScriptedProvider`: a model that replays a script, for tests and demos, and `say` and `call`, which write its replies. `no_std`, on the loop alone; nothing that ships depends on it. |
| `crates/corduroy-test-support` | Test-only helpers: finds built add-ons, makes scratch directories. |

## Commands

| Command | What it does |
| --- | --- |
| `cargo add-ons` | Build the add-ons (`add-ons/`) to WebAssembly. **Run after changing `add-ons/` or `wit/`**; the tests and the demo load the result. |
| `scripts/guests.sh` | Build the JavaScript and Python add-ons (needs Node.js 20+ and Python 3.11+; installs the toolchains on first use). **Run after changing `sdk/`, `examples/` or `wit/`**; their tests skip when they are not built, unless `CORDUROY_REQUIRE_GUESTS` is set (CI). |
| `cargo t` | Fast tests for the whole root workspace (`cargo nextest run --all-features`). **Does not run doctests.** Fails with instructions if the add-ons are missing or stale. |
| `cargo test --doc` | Doctests (nextest skips them) |
| `cargo test --manifest-path add-ons/Cargo.toml` | Unit tests of the add-ons' pure logic, run natively |
| `cargo lint` | Strictest clippy on the root workspace, `-D warnings`. Must be clean before finishing. |
| `cargo fmt --all` | Format. `cargo fmtc` checks without writing. |
| `cargo corduroy` | Run the `corduroy` command from this tree (`cargo corduroy check`, `cargo corduroy run <prompt>`; the alias already ends in `--`). Needs `cargo add-ons` first. |
| `scripts/local-model.sh start` | Serve a small model (LFM3 1.7B, 4-bit; `CORDUROY_LOCAL_MODEL` names another, `models` lists them) on `127.0.0.1:8080` as an OpenAI-compatible endpoint: builds llama.cpp's `llama-server` and fetches the model on first use (~4 min), both pinned by SHA-256. `stop` stops it. |
| `cargo eval` | The evals: the agent in `examples/local-model/` doing small real tasks against that model, checked by outcome. Minutes, not seconds; needs `cargo add-ons` and the server. |
| `cargo demo` | Run a scripted agent through two add-ons and print the event stream |
| `python3 docs/diagrams/generate.py` | Write the Mermaid diagrams in `docs/diagrams/` from the code (`--check` fails if one is stale). **Run after changing a name the diagrams show**: a capability, topic, registry, decision point, shipped add-on or extension kind |
| `scripts/check.sh` | fmt + diagrams + the trusted base's budget + clippy + add-ons + nextest + doctests + docs, for the root workspace and the add-ons': exactly what CI runs |
| `scripts/web.sh` | Build the harness for a web page into `web/dist/` (X40, a prototype): `corduroy-web` through wasm-bindgen (the version `Cargo.lock` holds), the add-ons transpiled by jco, just-bash and WebLLM beside them; `--pack <dir>` writes `corduroy-web.tar.gz`. Then `cd web && npm test`. **Run after changing `crates/corduroy-web`, `web/`, `add-ons/` or `wit/`** when the web build matters; the `Web` workflow runs it on every change. |
| `scripts/trusted-base.sh` | Measure the trusted base (lines and outside crates of the core, the add-on host, the loop and the world); `--budget` compares with `scripts/trusted-base.budget` and is part of the check. A change that needs more raises the figure with it and says why; one that takes code out lowers it. |

If `cargo nextest` is missing: `cargo install cargo-nextest --locked` (slow, ~3 min).

## Definition of done

`scripts/check.sh` passes. Fix lint findings; do not silence them.

## Automation (Claude Code hooks)

Configured in `.claude/settings.json`, scripts in `.claude/hooks/`.

- **After every Edit/Write/MultiEdit** of a `*.rs`, `*.wit`, `Cargo.toml` or `clippy.toml`
  file, `lint-after-edit.sh` runs clippy on the workspace the file belongs to (the root one,
  the add-ons', or both for the WIT world) and returns the findings as feedback on that
  edit. Treat them as instructions to fix, not noise. A failure partway through a multi-file
  change is expected; finish the change, then fix what remains.
- **On cloud session start**, `session-start.sh` makes sure clippy, rustfmt, the wasm32 target
  and cargo-nextest are installed, then builds the add-ons. The first start in a fresh
  container builds nextest from crates.io (~4 min, the prebuilt binaries at `get.nexte.st` are
  blocked by the egress policy); later starts skip it.

## Lint policy

Clippy runs with `all`, `pedantic`, `nursery`, `cargo` plus a curated set of `restriction`
lints (see `[workspace.lints]` in `Cargo.toml`, thresholds in `clippy.toml`). Treat its output
as design guidance, not noise.

- Never add a crate- or module-wide `#![allow(...)]`, and never loosen `[workspace.lints]` to
  get green.
- If one exception is genuinely right, use `#[expect(lint, reason = "...")]` on the narrowest
  item. `allow_attributes` is on, so plain `#[allow]` is flagged; `expect` self-removes when stale.
- The one standing exception: crates that depend on wasmtime, oi-kit, rmcp (whose version
  oi-kit fixes), the Secret Service client behind the keyring or (on Linux) landlock, directly or through
  another of ours, carry `#![expect(clippy::multiple_crate_versions)]`, because the
  duplicates are in those dependencies' own trees. `corduroy-core` has no such exception and must stay dependency-free with `std` (its one
  dependency, `critical-section`, is optional and only for builds without it).
- `unwrap`, `expect`, `panic!`, `todo!`, indexing and slicing are denied in non-test code. Return
  errors instead. They are permitted inside `#[cfg(test)]` and `#[test]` functions, but **not in
  helper functions of integration tests**: make those return `Result` and unwrap in the test.
- No `println!`/`eprintln!`/`dbg!`. Write to an `io::Write` you were given (see `examples/demo.rs`).
- `unsafe` is forbidden in the root workspace, but for `corduroy-cabi`'s `mod raw` (a
  prototype; see the layout table).
- Public items need docs (`missing_docs`), fallible public fns need `# Errors`.
- `redundant_pub_crate` and `unreachable_pub` pull in opposite directions for private modules.
  Keep crate-internal items either in a public module as `pub(crate)`, or in a private child
  module as `pub(super)` (see `crates/corduroy-wasm/src/add_on/`).
- `add-ons/` has its own, lighter lint table: the bindings `wit-bindgen` generates need
  `unsafe` and are confined to `corduroy-guest`'s `mod bindings` with a documented `#[allow]`.
  A Rust add-on implements `corduroy_guest::AddOn` and calls `corduroy_guest::export!`; it
  does not generate bindings of its own. Add-on code must not panic: a panic is a trap that
  takes the instance down.

## Architecture rules

- **The core builds without `std`.** `corduroy-core` is `#![no_std]`: use `core::`/`alloc::`
  paths, `crate::sync::Lock` for shared state (never a `std::sync` lock outside
  `#[cfg(feature = "std")]`), and no 64-bit atomics (32-bit microcontrollers lack them).
  Anything that needs an operating system (a thread, the clock, a file, a process) goes
  behind the `std` feature, as an addition. `scripts/check.sh` lints the core for
  `thumbv7em-none-eabihf` without `std`, and the harness without its default features.
- **The loop builds without `std` and on any executor.** `corduroy-harness` follows the same
  rules as the core: no tokio outside `#[cfg(feature = "tokio")]`, no blocking on a runtime;
  wait through wakers (see `src/stop.rs`), and run blocking work through `tools::blocking`.
  `scripts/check.sh` lints it for `thumbv7em-none-eabihf`, and `tests/executor.rs` drives it
  with no runtime.
- **The loop is swapped, not special-cased.** What a step does is a `Loop` in the `Loops`
  registry; what every run must keep (plugin requests applied, stop, waits, children, the
  recorded end) stays in the harness, outside any loop.
- **An add-on's loop decides, and the harness acts.** The service `loop/<name>` is asked for
  one thing at a time, from a closed set, and keeps nothing. Never let it do more than
  answer; what it says and calls is recorded as its plugin's, never as the person's or the
  model's.
- **What ships is a `Standard`, not wiring.** The CLI takes its parts from
  `corduroy_std::Standard`; a new part a platform may want to swap goes there, not as a
  hard-wired call in `agent.rs`.
- **Everything is a plugin.** The core and the loop provide registries and a loop, never a
  tool or a prompt of their own. New behaviour goes in a plugin unless it is a new *kind* of
  thing plugins contribute.
- **Before 1.0 the Rust API may change, within fixed limits.** Rename, merge, move or
  delete whatever makes the core, the loop or a crate over them simpler; the person decides
  by merging. Never by it: old logs stay readable; an agent file keeps working or is
  converted; the guarantees of "The core boundary" in `docs/design.md` hold; and
  `wit/corduroy.wit` keeps every add-on that is built loading.
- **What is within those limits changes by adding.** The WIT world, the log and the agent
  file now, and at 1.0 the core's traits (see "What is stable" in `docs/design.md`). A new
  ability of the add-on host is a new import interface, never a changed export, or a function on an existing
  interface only where its grant already covers what the function does (see "How the add-on
  world grows" there); a new trait method has a default; a struct that may grow is
  `#[non_exhaustive]` with a constructor; a log line gains fields and a new schema version,
  and old versions stay readable.
- **An extension is a plugin, not a second mechanism.** It contributes through the
  same `Context`: core-trait implementations, provisions, services, decision points
  (`Gates::declare`) and layers (the harness's `Layers` registry). It never adds a
  host function to the WebAssembly linker; what an add-on needs from it goes through a
  `Service`.
- **What a session is held to is checked beside the add-on's grant.** A session may be started
  with less than the agent has (`Setup`), and the current call carries it (`Serve::held_to`,
  `call::permits`). Whatever acts for a session serves it with `Journal::serve`, or with
  `held_to` and `EventStream::held`, and whatever checks a grant checks the session's too: in
  the WebAssembly add-on host both go through `HostState::reaches`. The gates alone are asked
  with nothing narrowed, since a guard has to see what it judges.
- **A name belongs to one plugin.** Events, the `state` store and service calls identify a
  plugin by name, so `App` does not apply a second plugin of a name already held, nor one
  named `harness`, `host`, `agent`, `user` or `environment`. Give extensions names that cannot
  collide with an add-on's (`kernel-<name>`).
- **What a plugin makes is named under the plugin's name.** A new topic, service, signal
  or decision point of a plugin's own is `<plugin>/…`; a name with no plugin's name before
  it is the harness's, and is given only to what the harness defines (`sessions`,
  `compaction`). Decided, and not yet held to by the code: names that are bare today stay
  until they are moved together, so do not add another. A tool follows it as
  `<plugin>__<tool>`: an add-on's always does, and holds a bare name only where the agent
  file's `[tools]` table gives it one (`todo_write = "todo__write"`); `init` writes the
  table for every shipped tool, and `corduroy_test_support::SHIPPED_NAMES` is the same
  list for the tests. An extension's tools are as it registers them; give a new one's the
  extension's name.
- **A tool takes another's name only by a line of `[tools]`.** The second plugin to
  register a name is refused, and there is no other way to replace a tool: one takes a
  bare name by its line being changed, and the tool that held it stays under its full
  name. Never take a name over by removing what holds it, and never add a second way.
- **Decision points are declared.** Ask the gates only at a point declared in `Gates`
  (the core's `tool/call`, the loop's `session/start`, or one an extension declared:
  `add-on/load` and `tool/name` are the add-on hosts'); an undeclared point is denied. A
  point several plugins ask at is shared (`Gates::share`), and lasts while one of them does.
- **Every registration is an effect.** Plugins set things up only through their `Context`
  (`ctx.effect`, `ctx.provide`, `ctx.on`, `registry.register(ctx, ..)`), so unloading reverts
  it. Never reach around the context to mutate shared state from `apply`.
- **Plugins declare what they need.** A provision used in `apply` (`ctx.injected`) must be
  listed in `inject`; the plugin is then activated, suspended and re-applied as that
  provision comes and goes.
- **No ambient authority for add-ons.** A host function is reachable only through
  a WIT interface, each interface is one capability (but `names` and `returned`, which say
  only what the add-on's own tools go by and what the work of the call it serves came to,
  and need no grant: never add to them what reaches beyond the add-on and that call), and
  every host function checks its
  resource against the grant's scope before acting. Do not add WASI to the linker. A new
  ability of the add-on host means a new interface in `wit/corduroy.wit`, a `Host` impl in
  `crates/corduroy-wasm/src/add_on/host.rs` and an entry in `CAPABILITIES`
  (`corduroy_add_on`, the contract every add-on host keeps).
- **A trap kills an instance, not the add-on.** The next call re-instantiates it from its
  `Blueprint` and activates it again, up to `Limits::restarts`; then it is stopped until
  reloaded. An add-on must not rely on memory surviving a trap: durable state goes through
  the `state` capability.
- **Never call back into an add-on while it is running.** Events an add-on raises are queued
  and delivered after its call returns (`Instance::call`), and an event that arrives for it
  meanwhile is kept and handed over then (`Instance::hear`), never dropped in silence: a
  full queue says so with `add-on/missed`. A call that would re-enter an add-on on the same
  call chain is refused, and a nested call waits at most `Limits::nested_wait` for an add-on
  busy elsewhere; never add a wait without a bound inside an add-on's call.
- **A gate does not make tool calls.** An add-on that gates `tool/call` and
  imports `tools` is refused at activation; keep the check if either side changes.
- **Add-ons load add-ons only through `Requests`.** A host call cannot change the plugin
  tree; it queues the change (`App::requests`) and the tree applies it when it next settles
  (the harness settles it before every loop step). A child's grants are always
  `Scope::within` its loader's, and every load is asked of the gates at `add-on/load`.
- **Protected paths stay out of reach.** `WasmRuntime::protect` paths (the host binary and
  the disk cache from the start) are refused to `fs-read` and `fs-write` before any scope
  check; any new path-taking host function must go through `HostState::path`.
- **A request is made again by one layer, and each time is recorded.** A provider tells
  the harness of every retry (`Reports::retry`), its client's included, and does not retry
  what the layer beneath it already gave up on. Never add a retry that is not told.
- **The model is looked up, never held.** There is one registry of models, the core's
  `Models`. The loop asks the entry registered under its name on every request
  (`provider::asked`); never hold a provider elsewhere. `Harness::new` registers its
  argument there (`provider::as_model`). Plugins ask the same registry (the `llm`
  capability), and the model the loop asks is one of its entries.
- **One model call.** The loop and a plugin fill in the same `corduroy_core::ModelRequest`
  and read the same `ModelReply`; what a request or a reply gains is added there once. A
  model a plugin asks is named `<provider>/<model>` and offered no tools, and an add-on's
  `llm` grant is the only list of the models it may ask: never add a second one.
- **A kernel starts from an empty environment.** A shell, and any process a kernel starts,
  gets the plain variables (`corduroy_shell::PLAIN`) and what its entry sets or passes by
  name, never the command's own environment, which is where keys are. A new kernel does
  the same: clear the environment first, then add what was listed.
- **A front end is an extension.** The core, the loop and the command speak no wire
  protocol. Something that serves a page or an editor is an extension with a format of its
  own, driving through the handle every extension has (see "How people meet it" in
  `docs/design.md`). It registers a `Front` in `Fronts` and starts nothing until the host
  opens it, which the command does only when it is about to drive runs.
- **A front end records; the host drives.** What a person does at a front end (an answer,
  a message, a stop) goes through `Outside`, which records and returns; the host then
  takes the run on (`Harness::take_on`). A host that will do that for messages says so
  (`Harness::takes_messages`), and `Outside::say` refuses until one has. Never run a loop, or call `Harness::answer`, from a front end's
  own thread. An event is heard before the call that records it has returned, so a host
  takes a run on from whatever its listener woke, never inside the listener; `take_on`
  waits for the recording to be whole. `Outside` and `Fronts` are provided to extensions by name and are not in
  the `Services` registry: do not put there anything that answers a gate's question, which
  is the person's to answer.
- **An extension acts on what it hears from a thread of its own.** An event is heard
  before the session's journal holds it, and on the thread that committed it. So a
  listener only tells something (a channel, a waker), and what records in answer
  (`Outside::answer`, `signal`, `say`) does so from a thread that is nobody's listener;
  those calls wait for the journal to catch up, and would wait for themselves in a
  listener. `corduroy-acp`'s two sides are the pattern.
- **What lets a person in is never recorded.** A front end's address, token or anything
  else that admits someone is shown to the person (`Front::open`'s line) and kept out of
  the log, a `plugin/log` line included: the agent's own tools can read the log.
- **A credential's source is written in the agent file.** New code takes a key through
  `Secrets` and never looks one up in the environment by itself; `api_key_env` and
  `bearer_token_env` are to give way to naming a secret. Never fall back from one source
  to another without the file saying so: a keyring that is not there is an error, never a
  file or a variable in its place. The agent used when there is no agent file reads no key
  and no variable (it asks a local model); only `init`, which the person runs, looks at the
  environment to choose.
- **The safer source is the one that needs nothing written.** A `[secrets.*]` entry that
  says nothing is kept in the keyring, and a sign-in is kept there; the environment
  (`env`) and a file (`keep = "file"`) are what an entry has to say. Give a new kind of
  secret, or a new setting of one, the same shape: the default is the safe one.
- **The keyring is a part of the `Standard`.** Code reaches it through
  `Standard::keyring` (or the `Keyring` it was handed), never by making an `Os` of its
  own, so that a command can swap it and no test touches a person's real keyring: tests
  hand in `Memory` or `Missing`.
- **What can be undone may be settled by a test, one commit to a decision.** The person has
  left these to whoever works here (24 December 2026): the Rust API before 1.0, the
  `[experimental]` switches, whether a prototype is kept or deleted, a text a model reads, a
  figure that is a default. Write what would pass and what would fail first, run it, then
  commit the decision by itself (code, tests and pages together), with a row in
  `docs/settled.md` that names the commit's subject and how to go back. Bring to the person
  the add-on world, the log's format, the agent file's promised keys, the six guarantees,
  what a person sees or is asked, and what cannot be undone.
- **A prototype is marked and listed, and decides nothing by itself.** One form of an open answer
  may be built to be tried, and needs no leave: build one for any entry of
  `docs/open-questions.md` where trying would say more than arguing, hold it to the rules
  here, and say which you built and what it found when you hand the work over. What
  decides is the test that ends it, or the person (see the rule above). Its code says it is a prototype and names the question, it is
  listed in `docs/prototypes.md` with what it found, and the question stays in
  `docs/open-questions.md` with a pointer. It never changes the WIT world, and leaves every
  agent file, log and keyring item that exists working. When the question is decided the code is made to match or taken out, and the
  entry deleted; until the code matches, the entry stays, with a paragraph marked *Decided
  since*. Do not write a prototype's form into `docs/design.md` as decided.
- **A prototype is given the test that ends it.** Its entry in `docs/prototypes.md` says,
  before it is built, what would make it pass and what would make it fail. One that passes
  becomes standard: its code moves where it belongs, its mark and its switch go, and what
  it replaces is deleted. One that fails is deleted, with what it found kept. None stays a
  prototype because nobody looked. A prototype from before this rule is given its test
  when it is next worked on.
- **A prototype a person can turn on has a switch, and is off without it.** A key of the
  agent file's `[experimental]` table (`crates/corduroy-cli/src/experimental.rs`), listed
  in `SWITCHES`, with a value that turns it off, a row in the table of
  `docs/reference/agent-file.md` and a trial in `docs/trials.md`. With the table left out
  an agent is what it was: never make a prototype the default, and never give a switch a
  key outside that table. An extension a switch loads is a kind of the `Standard` whose
  name begins with `x-`. The test that holds a gap down (`as_it_stands_…`) stays while the
  answer is only a switch.
- **A trial is offered both ways and written down.** Where an open question is easier to
  answer by use, the code may offer both answers; each such pair is listed in
  `docs/trials.md` with the commands for each way. When it is answered, the way that lost
  is removed and the entry deleted.
- **The agent file's keys and kinds are ours.** Do not add one because a dependency accepts
  it. oi-kit's names for providers beyond the five promised kinds are shorthand, outside
  the promise, and one whose definition reads the environment is not to be offered.
- **What an add-on wants is a request.** A manifest grants nothing, a person's yes is kept
  for the grants and not the code, and only the person's own answer gives an add-on more
  than its loader holds. A package that guards a decision point is the exception: its code
  is its policy, so it is asked about again when the code changes, and only the person
  takes a guard away (decided, not built).
- **A secret is sent only where it says.** Whatever writes a secret's value into a request
  asks `Secrets::may_go` with the request's whole URL, after the value is revealed (so a
  secret that cannot be read says why itself): it holds the secret to HTTPS (plain HTTP to
  this machine alone), to its host names and to their port. A new place that sends a secret
  does the same, and follows no redirect to another address.
- **Secrets never reach an add-on or the log.** `secret` hands out a `credential` handle;
  host functions that take one write the value into what they send and record only the
  secret's name. Do not record response bodies, which may echo it. An `HttpClient` must not
  follow redirects: the add-on host checked one host name against the grant.
- **Host calls that wait on the outside world are bounded.** `llm` and `http` pass
  `Limits::outbound_wait` to the model or client and stop waiting shortly after it
  themselves (`host::bounded`), whether or not the implementation honours it.
- **An add-on's state lives on the stream.** `state` writes are `state/set` / `state/remove`
  events from the add-on, kept only if the call returns; the store is rebuilt from them, so
  `events.emit` refuses `state/*` topics. It refuses `message` too, which only the harness
  writes (`corduroy_add_on::kept_topic`).
- **What a model is writing is a preview.** A provider tells pieces through `Reports::piece`;
  the harness shows them on the live channel (`Harness::watch`, `Outside::watch`) and
  checkpoints them (`model/progress`, `model/partial`). Telling a piece never waits, a
  watcher reads from its own task or thread, and nothing is rebuilt from pieces or acts on
  them: the reply is the `message` event. Neither topic is part of the conversation.
- **A new topic goes in the events reference.** `crates/corduroy-cli/tests/topics.rs`
  fails when the code raises a topic `docs/reference/events.md` does not name, or the page
  names one nothing raises.
- **A key in a payload is spelled with underscores.** `input_tokens`, not `input-tokens`,
  in an event and in a gate's request. Hyphens are for what is not a key: a topic, a
  capability, a name in the add-on world.
- **The event stream is the record.** The conversation is a projection of `message` events
  (`src/session.rs`), and of `compaction` events, which hide what they summarise from the
  model without removing it; do not keep conversation state that cannot be rebuilt from the
  stream.
  The same goes for sessions (`session/start`) and for whether a run is unfinished.
- **Commit, then deliver.** A step's events go to the stream as one `EventStream::commit`,
  which stores the batch in the `Log` before any listener or the next step sees it. Events of
  a run carry its `SessionId`. A refused commit closes the stream and is the one event failure
  that must reach the caller: propagate the `LogError` where there is a caller to give it to.
- **A read of the log is complete, and can fail.** Events are read one way:
  `EventStream::read(&Query)`, or `read_where` with a filter (`Query::all()` for no limit),
  which asks the store for whatever the stream does not hold. Never add a read that answers
  across the log from memory alone: under a store that keeps part of the log back it gives
  a short answer and does not say so. `depth()`, a chain of causes, is the one read from
  memory.
- **Each tool call has its own trail.** `PluginTools` commits `tool/start` before a tool runs
  and `tool/result` when it returns; `continue_run` reads them to tell a call that never
  started, one that was running and one that finished. The trail is the harness's to write:
  a loop runs calls through `Run`, and nothing outside the harness records half of one by
  hand (see "What an extension can reach" in `docs/design.md`).
- **A layer is the one way to take part in a step.** At each point of the standard step a
  `Layer` is asked what becomes of what is `Due`: it leaves it, changes the request (at
  `Due::Shape` alone), says what to record, or does it with `Run`'s parts. It makes a tool
  call only at `Due::Calls`, since at any other point no gate has been asked, and keeps
  nothing the log does not hold. The gates are no layer: the step asks them itself
  (`Run::ask_gates`), and a loop of one's own does before it makes a call. Never add a second
  way in. What needs another order altogether is a `Loop`; a tool that needs an agent's work
  starts a session.
- **The session is the unit of concurrency.** Inside a session one thing happens at a time:
  one run, one step. The calls of one step may overlap where a layer makes them so; the
  record may not: commits are totally ordered, each call's trail is whole and in order, and
  a step's results reach the model in the order it asked. Sessions may run side by side, so
  nothing may depend on two of them overlapping, or on their not doing so; do not add state
  that is shared between sessions without a lock, or a wait on another session's run.
- **A tool is repeated after a crash only if it says so.** `ToolSpec::replay_safe` (and
  `replay-safe` in the WIT) is true only when calling twice equals calling once.
- **Decisions go through gates, observations through events.** A step that needs an answer
  before something happens asks the `Gates` registry at a declared decision point; the
  strictest verdict wins and is recorded before the thing
  happens. A gate that cannot answer denies. Do not give events return values.
- **Waiting is in the log.** A run waiting for a person (a gate asked) or for a signal (a
  tool call that waits, such as one that started a child session) has no `run/end`;
  `Harness::answer` and `Harness::signal` resume it and `continue_run` must not count it as a
  restart. A tool waits only through `corduroy_core::call::wait_for`, inside the call
  `PluginTools` serves; never block a tool call on another run.
- **Every world export is mandatory for every guest.** Adding one means a stub in each
  add-on under `add-ons/`, and a check that JavaScript and Python can implement it. The
  exports are meant to close at six: what the harness newly asks of an add-on goes through
  `handle-call`, under a service name the harness defines, not through a seventh export.
- **A tool returns content blocks.** `Tool::call` gives a `ToolOutput` (text and images);
  text converts into one (`Ok(text.into())`, or return a `String` from `tool_fn`). Build a
  `ToolSpec` with `ToolSpec::new(..)` and its builder methods, never as a literal. Whatever
  records a `tool/result` writes the text as `output` and the blocks as `content` when the
  result is not exactly one text block (`src/session.rs` and the add-on host's
  `tools.call`).
- **Tool failures are data, not control flow.** A `ToolError` becomes an error tool result and
  goes back to the model so it can recover. A model failure ends the run as `Status::Failed`,
  also recorded in the conversation. Only a broken pipeline returns `Err` from `Harness::run`.
- Hitting the turn limit is a normal `Status::TurnLimitReached`, not an `Err`.
- **The conversation is the core's `Message`.** Steps, providers, the log and plugins all
  speak it; a provider converts to and from its API's shape itself (`corduroy-providers`'
  `adapter`). Never let oi-kit's (or any API's) types into the harness or the log.
- **A run can be stopped.** `Harness::stop` sets the run's `Stop`, which tools see through
  `corduroy_core::call::stopping`. Anything that can run long on a run's behalf (a kernel
  cell, a tool loop) looks now and then and returns early; never block a run in a way a
  stop cannot end.
- Keep the loop ignorant of any specific model, tool or plugin. Extend it with a
  `Layer` (`Harness::layers` for the host, the `Layers` registry for an extension), not with
  special cases. A layer says what it lets
  others take part in with a decision point, a service or an event of its own, never a hook of
  another kind.
- Tests must not need network or an LLM. Drive the loop with `corduroy-scripted`'s `ScriptedProvider`. The one
  exception is the evals (`cargo eval`), which are `#[ignore]`d so `cargo t` and CI never run
  them, and which reach a model only on loopback through ordinary configuration. An eval checks
  outcomes (files, exit codes, tool results, a fact in the answer), never phrasing; a local model needs no
  change to the core or the loop, so never add one to make an eval pass.
- Unit tests live in a `#[cfg(test)] mod tests` beside the code; behaviour through the public API
  goes in `tests/`. nextest kills tests after 15s (`.config/nextest.toml`), so a non-terminating
  loop shows up as a failure rather than a hang.

## Style

- A word means what `GLOSSARY.md` says it means. Use the word that is there in place of a
  near-synonym (*the person*, not "the user"), and never give a word a second meaning where
  another word would do: what would be a second meaning gets a longer name. When a change
  brings in a word, or moves the meaning of one, its entry is written or corrected in the
  same change: in its topic's file under `docs/glossary/`, with its name in that topic's
  row of `GLOSSARY.md`. A word is defined in one place, and a topic's words stay in one
  file. `GLOSSARY.md` itself takes a word only if the rest cannot be read without it. Where
  the glossary and the code disagree, the glossary is what is wrong.
- These words are held to one meaning each, in prose, in doc comments and in new names.
  *Plugin* is for what holds of extensions and add-ons alike; say *add-on* or *extension*
  where only one is meant, never "WebAssembly plugin" or "native plugin". *The host* is the
  program that holds a `Harness`, and nothing else: an extension that loads add-ons is an
  *add-on host*, and `corduroy-wasm` is *the WebAssembly add-on host*, the reference one
  (its *host calls*, *host functions* and *host interfaces* keep the short word), a name on
  a network is a *host name*, and the Cargo workspace at the root is *the root workspace*.
  A key or field that holds host names may be spelled `hosts` or `host`. *The harness* is
  what runs one agent and is not a plugin (the core, the loop and the add-on host at work,
  held as a `Harness`): the project is *corduroy* and the crate `corduroy-harness` is *the
  loop*, so two crates are "the core and the loop", never "the core and the harness". A
  *service* is what the `Services` registry holds and an add-on can call; a typed value one
  plugin provides and another injects is a *provision* (`ctx.provide`, `ctx.injected`). A
  *scope* is a capability's; what a thread is being called for is *the current call*
  (`call::Current`).
- A run ends with `run/end`, and what the harness records has the source `harness`. Logs
  from before schema version 4 say `turn/end` and `host`: both are read (`ends_run`,
  `Source::from_str`) and neither is written.
- A command's name is as far in meaning from every other command's as it can be, so that no
  two are taken for each other: `check` says what an agent has, `doctor` whether it works,
  `secrets set` puts a key in, `login` signs in to a subscription. Do not add an alias for
  one because another word might be reached for; that is decided when someone does.
- `rustfmt.toml` sets width 100. Run `cargo fmt --all` before committing.
- Prefer `.to_owned()`/`String::from` over `.to_string()` on `&str` (`str_to_string` is on).
- Use `foo.rs` + `foo/` for modules, never `foo/mod.rs` (`mod_module_files` is on).
- Inline format args: `format!("{name}")`, not `format!("{}", name)`.
- oi-kit is pinned to an exact alpha version, and `rmcp` must match the version oi-kit builds
  against. Bump them together.
