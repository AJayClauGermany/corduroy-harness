# Prototypes: open questions tried in code

Some of the [open questions](open-questions.md) cannot be answered well by thinking about
them: the answer is a form (a trait's signature, a key's name, a field in the log), and what
is wrong with a form shows when something is built against it. A prototype is one form of
an open answer, built so that it can be used and argued with. This page lists each one:
the question it is for, what was built and where, what building it already answered, what
it found that nobody had asked, and what is still a person's to decide.

**A prototype decides nothing.** Its question stays in [Open questions](open-questions.md)
while a choice remains. The four pages have different jobs.

| Page | Holds | An entry leaves when |
| --- | --- | --- |
| [Design](design.md) | what is decided, built or not | never |
| [Open questions](open-questions.md) | what is still to decide, with a direction | it is decided |
| This page | one built form of an open answer, and what it found | the question is settled and the code matches |
| [Trials](trials.md) | a question the code offers both answers to, to be tried by use | a person has said which |

The rules a prototype is held to:

- *It is marked where it lives.* The code's own documentation says "a prototype" and names
  the question, so that nobody reading the code takes it for a contract.
- *It changes a stable contract only by adding,* and only where the decision it serves says
  the addition belongs there. Nothing here changes the add-on world (`wit/corduroy.wit`).
- *It leaves what exists working.* An agent file, a log or a keyring item from before it
  reads and runs as it did.
- *It is promised to nobody.* A name, a key or a field on this page may change or go.
- *It needs no leave.* Whoever works on the code, an agent included, may build a prototype
  of any question on [Open questions](open-questions.md) without asking first, held to
  these rules, and says which it built when it hands the work over. What takes a person is
  the decision, never the trying.
- *When its question is decided,* the answer is written where it belongs, the code is made
  to match it or taken out, and the entry is deleted from this page. Until the code has
  been made to match, the entry stays, with a paragraph marked *Decided since* that says
  what was decided.

## Decisions and remaining work

Some experiments tested several choices at once. The switches under `[experimental]`
remain opt-in even where the underlying mechanism now belongs to the harness.

| Prototypes | Decided | Built | Planned or still open |
| --- | --- | --- | --- |
| [X13](#x13-a-bound-on-a-tool-call), X32, X44 | The harness owns deadlines and requests cancellation. | A host can set a tool limit on Tokio. The log records a timeout. | Decide how limits combine and how hosts report whether work stopped. The notification and timer interfaces remain experimental. |
| [X35](#x35-loops-that-take-one-part-of-the-step), X31, X34 | The first layer to take a pending action handles it. | The standard step returns completed operations directly. Independent layers can handle calls and model requests. | Try two checks on one reply before adding wrapping. Named layer configuration, parallel reads and retries remain experimental. |
| [X5](#x5-the-decision-point-before-a-session-starts), X10, X19, X43 | The same harness can run with no model. | Rust hosts can open the harness without a provider. | Represent an explicit choice of no model at session start and in the agent file. Test the step limit on a useful deterministic workflow. |
| [X37](#x37-what-an-add-on-hears-held-to-its-grant), X39 | Contributions affecting other plugins or sessions need explicit authority. | Opt-in checks cover event delivery and declared gate points. | Specify shared prompt and service grants and narrow subscriptions per session. |
| [X26](#x26-packages-the-agent-writes), [X39](#x39-a-guard-declared-before-it-starts), X9 | The operator approves each mandatory rule before activation. | Package approval and guard declarations exist separately. | Connect them so the operator sees the proposed rule and scope. Automatic delegation remains a future option. |

## Prototype index

| | Question | What is built | Where |
| --- | --- | --- | --- |
| [X1](#x1-a-secret-lists-the-host-names-it-may-go-to) | [B9](open-questions.md#b9-how-does-a-secret-say-where-it-may-be-sent), with [T4](trials.md#t4-is-a-secrets-name-the-right-name-for-its-item) | A secret lists its host names, and a provider, an MCP server and an add-on's request are refused it for any other | `corduroy-core` (`secret`), `corduroy-wasm`, `corduroy-std`, `corduroy-keyring`, `corduroy-providers`, `corduroy-mcp`, the command |
| [X2](#x2-shaping-a-request) | [G19](open-questions.md#g19-who-decides-what-the-model-sees) | Steps that change what the model is sent, registered by name, with what they did recorded | `src/shape.rs`, `src/loops.rs` |
| [X3](#x3-one-list-of-topics-checked) | [C11](open-questions.md#c11-which-topics-and-payload-fields-are-frozen-and-where-is-the-one-list) | A test that holds the events reference to the topics the code raises | `crates/corduroy-cli/tests/topics.rs` |
| [X4](#x4-the-trusted-base-measured) | [A4](open-questions.md#a4-what-enforces-the-freeze) | A script that measures the trusted base and compares it with a budget | `scripts/trusted-base.sh` |
| [X5](#x5-the-decision-point-before-a-session-starts) | [D2](open-questions.md#d2-are-the-gate-requests-json-shapes-contract) | `session/start` declared by the harness, and the gates asked before a child session starts | `src/children.rs` |
| [X6](#x6-the-current-call-carried-to-another-thread) | [B17](open-questions.md#b17-does-the-current-call-follow-work-to-another-thread) | A handle that takes what a thread serves to another thread | `corduroy-core` (`call`) |
| [X7](#x7-what-a-run-used-on-its-end) | [G17](open-questions.md#g17-where-is-usage-added-up) | A total of what a run's requests used, on its `run/end` | `src/session.rs` |
| [X8](#x8-a-session-that-branches-from-another) | [C14](open-questions.md#c14-can-a-session-branch-from-an-earlier-point) | A session that begins where another stood at an event | `src/session.rs` |
| [X9](#x9-an-ask-that-reaches-a-person-anywhere) | [C15](open-questions.md#c15-can-a-person-answer-an-ask-at-add-onload), [E16](open-questions.md#e16-are-loads-by-an-add-on-durable) | An ask at `add-on/load` or `session/start` that is recorded, answered by a person, and found answered when the same is asked for again | `corduroy-core` (`gate`), `src/asks.rs`, `corduroy-wasm` |
| [X10](#x10-an-agent-built-from-the-core-and-the-loop-alone) | [G5](open-questions.md#g5-which-harness-types-are-in-the-stable-set), [G22](open-questions.md#g22-is-the-event-stream-the-only-way-to-observe-a-run) | A help desk built from the public surface and nothing shipped, with what the surface does not give held down beside it | `tests/embedder.rs` |
| [X11](#x11-the-log-as-a-folder) | [C21](open-questions.md#c21-what-does-the-stream-hold-once-a-store-keeps-part-of-the-log-back), [C13](open-questions.md#c13-what-may-a-session-id-contain) | The second store: a file for each session, read when asked for, and the command run over it | `crates/corduroy-folder`, `corduroy-jsonl` (`line`) |
| [X12](#x12-checks-for-what-someone-else-implements) | [A12](open-questions.md#a12-is-there-a-conformance-kit) | Checks of a log store, an HTTP client and a kernel against their traits' rules | `crates/corduroy-conformance` |
| [X13](#x13-a-bound-on-a-tool-call) | [G15](open-questions.md#g15-how-does-the-harness-bound-a-tool-call) | The harness stops waiting for a tool call that outlasts a bound, and tells the tool and the model | `src/tools.rs`, `src/stop.rs` |
| [X14](#x14-a-message-for-a-session-that-is-working) | [G24](open-questions.md#g24-what-form-does-the-queue-take) | A message for a busy session kept in the log, said after the run or before the model's next request | `src/session.rs`, `src/outside.rs`, `src/harness.rs` |
| [X15](#x15-a-tools-input-held-to-its-schema) | [B25](open-questions.md#b25-whose-job-is-a-tools-input) | A step of the loop that refuses a call whose input does not fit, before the gates are asked | `corduroy-experimental` (`input`) |
| [X16](#x16-two-shapers-to-turn-on) | [G19](open-questions.md#g19-who-decides-what-the-model-sees) | Old tool results sent as stubs, and tools described in a sentence | `corduroy-experimental` (`shapers`) |
| [X17](#x17-going-on-after-an-answer-that-was-cut-off) | [G10](open-questions.md#g10-why-did-the-model-stop-and-why-did-it-fail) | A step of the loop that asks a model to go on after a cut-off answer | `corduroy-experimental` (`go_on`) |
| [X18](#x18-a-second-model-when-the-first-cannot-answer) | [G21](open-questions.md#g21-who-retries-and-who-falls-back) | A provider made of two, and a reply that names the model that wrote it | `corduroy-core` (`model`), `corduroy-experimental` (`fallback`) |
| [X19](#x19-prototypes-switched-on-from-the-agent-file) | [H3](open-questions.md#h3-what-of-the-harness-can-the-agent-file-set), [G13](open-questions.md#g13-can-a-person-send-more-than-text) | The `[experimental]` table, `corduroy experiments`, the loop and the folder store by a key, a branch by a command, a picture by an option | `corduroy-cli` (`experimental`, `command`) |
| [X20](#x20-the-agent-driven-over-the-agent-client-protocol) | [H16](open-questions.md#h16-what-does-a-program-that-drives-the-command-read-until-it-speaks-acp), [P14](open-questions.md#p14-how-does-it-reach-people) | corduroy as the agent of the Agent Client Protocol: a front end, and `corduroy acp`, a command that stays up for it | `crates/corduroy-acp` (`agent`), `src/outside.rs`, `corduroy-cli` (`command`) |
| [X21](#x21-another-harness-connected-as-a-plugin) | The second proof [the freeze waits on](design.md#what-the-freeze-waits-on), [B16](open-questions.md#b16-how-does-an-extension-emit-an-event-for-a-session) | Another harness connected as a plugin, over the same protocol: a tool that hands it a task and waits for a signal | `crates/corduroy-acp` (`connected`), `corduroy-core` (`context`), `src/outside.rs` |
| [X22](#x22-an-agent-written-for-a-model-init-is-told-of) | [H18](open-questions.md#h18-how-does-another-agent-set-corduroy-up-for-a-person) | `corduroy init` told where a model is served, what it is called and where its key comes from | `corduroy-cli` (`agent`, `command/init`) |
| [X23](#x23-the-process-that-holds-the-log-is-named) | [H17](open-questions.md#h17-what-reaches-a-run-that-another-process-drives) | Each process records its id as it opens the log, and one refused the log is told which process holds it | `src/session.rs`, `corduroy-cli` (`agent`) |
| [X25](#x25-the-pages-reads-as-json-for-another-front-end) | [P14](open-questions.md#p14-how-does-it-reach-people) | The page's reads as JSON (what the agent has, the log in pages, the questions that wait, what a model is writing), and the page showing what the terminal alone did | `crates/corduroy-page` (`server/agent`, `server/live`, `server/served`), `add-ons/viewer/page/`, `corduroy-experimental` (`page_json`), `corduroy-cli` (`experimental`) |
| [X26](#x26-packages-the-agent-writes) | [I6](open-questions.md#i6-what-does-the-agent-extends-itself-need-at-10), [E16](open-questions.md#e16-are-loads-by-an-add-on-durable), [P10](open-questions.md#p10-who-writes-add-ons-people-or-the-agent), [H7](open-questions.md#h7-which-names-are-still-to-choose) | Add-ons the agent writes as packages: what each asks for put to the person, their yes kept, an allowed package loaded again at every start | `corduroy-experimental` (`packages`), `corduroy-cli` (`experimental`, `agent`) |
| [X27](#x27-a-tool-call-that-waits-for-a-time) | [I6](open-questions.md#i6-what-does-the-agent-extends-itself-need-at-10), [E6](open-questions.md#e6-can-an-add-ons-tool-call-wait-for-a-signal), [G29](open-questions.md#g29-how-does-a-tool-do-work-that-outlasts-its-call) | A tool call, the model's or an add-on's through a service, that waits for a time, armed again by a later process from the log | `corduroy-experimental` (`scheduler`) |
| [X28](#x28-an-add-on-that-shapes-what-the-model-is-sent) | [G19](open-questions.md#g19-who-decides-what-the-model-sees) | A shaper that asks the plugin providing the service `shaping`, so that an add-on, one the agent wrote among them, shapes each request | `corduroy-experimental` (`shaping`) |
| [X29](#x29-the-confined-shell) | The proof [the freeze waits on](design.md#what-the-freeze-waits-on), [H10](open-questions.md#h10-which-platforms-does-10-promise) | The confined shell: Landlock on Linux, Seatbelt on macOS, host names through a proxy of its own, and what it does not hold said at every start | `corduroy-shell` (`confine`), `corduroy-core` (`Kernel::unheld`), `corduroy-std` (`confined-kernel`), `corduroy-cli` (`agent`, `command`) |
| [X30](#x30-prompt-parts-that-vary-sent-last) | [B10](open-questions.md#b10-in-what-order-are-prompt-parts-rendered), [G35](open-questions.md#g35-which-of-the-loops-parts-leave-it-for-a-plugin) | Keep stable prompt parts first | `src/prompt_order.rs` |
| [X31](#x31-read-only-calls-side-by-side) | [G25](open-questions.md#g25-may-a-loop-run-the-calls-of-one-step-side-by-side) | Schedule adjacent read-only calls together | `corduroy-experimental` (`together`) |
| [X32](#x32-told-of-a-stop-not-only-asking) | [B19](open-questions.md#b19-is-polling-the-only-way-to-learn-of-a-stop) | Notify work of a stop | `corduroy-core` (`call`) |
| [X33](#x33-a-tool-call-that-reports-how-far-it-has-got) | [E14](open-questions.md#e14-can-a-running-tool-report-progress) | Report progress through the live channel and checkpoints | `src/tool_progress.rs` |
| [X34](#x34-an-answer-looked-at-before-it-is-recorded) | [G28](open-questions.md#g28-can-a-loop-ask-the-model-and-look-before-the-answer-is-recorded) | Inspect a reply before keeping it | `corduroy-experimental` (`ask_again`) |
| [X35](#x35-loops-that-take-one-part-of-the-step) | [G5](open-questions.md#g5-which-harness-types-are-in-the-stable-set) | Combine named loops over the standard step | `corduroy-experimental` (`layers`) |
| [X36](#x36-an-add-on-host-that-is-not-webassembly) | [F7](open-questions.md#f7-is-the-contract-of-every-add-on-host-written-in-the-core) | A second add-on host, JavaScript on QuickJS, built from the core's contract alone and held to the same checks as the reference one | `crates/corduroy-js`, `corduroy-conformance` (`add_on`), `corduroy-cli` (`experimental`) |
| [X37](#x37-what-an-add-on-hears-held-to-its-grant) | [D13](open-questions.md#d13-how-do-session-grants-narrow-event-delivery) | What a WebAssembly add-on hears held to its `log-read` grant: refused at start, filtered at delivery | `corduroy-wasm` (`add_on/hearing`, `WasmRuntime::with_granted_hearing`), `corduroy-cli` (`experimental`, the default agent) |
| [X38](#x38-an-add-on-replaced-while-the-agent-runs) | [F8](open-questions.md#f8-can-an-add-on-be-replaced-while-the-agent-runs) | `App::replace`, a plugin put in another's place in the tree, and the command replacing an add-on whose code changed before the next run | `corduroy-core` (`context`), `corduroy-cli` (`agent`, `command`, `experimental`) |
| [X39](#x39-a-guard-declared-before-it-starts) | [D13](open-questions.md#d13-how-do-session-grants-narrow-event-delivery), [H19](open-questions.md#h19-may-a-run-go-on-without-a-part-that-did-not-start) | An add-on gates only the points its entry lists in `gates`, one an add-on loads only what its loader may; and every load shows the gates the loads that led to it | `corduroy-core` (`add_on::undeclared`, `Load`), `corduroy-wasm` (`WasmRuntime::with_declared_guards`), `corduroy-cli` (`experimental`, the default agent) |
| [X40](#x40-the-harness-in-a-web-page) | [P14](open-questions.md#p14-how-does-it-reach-people), [G26](open-questions.md#g26-where-does-the-loop-get-what-a-runtime-gives), [F7](open-questions.md#f7-is-the-contract-of-every-add-on-host-written-in-the-core) | The core and the loop built for `wasm32-unknown-unknown` and bound to JavaScript, a web page as the host, and the shipped add-ons on the browser's own WebAssembly engine | `crates/corduroy-web`, `web/`, `scripts/web.sh`, `.github/workflows/web.yml` |
| [X41](#x41-errands-a-tools-work-done-by-the-host) | [G29](open-questions.md#g29-how-does-a-tool-do-work-that-outlasts-its-call), [G26](open-questions.md#g26-where-does-the-loop-get-what-a-runtime-gives) | A tool whose work the host does: it only waits, the host lists such calls from the log and `carry_out` brings what each came to | `src/errand.rs`, `tests/errands.rs` |
| [X43](#x43-a-bound-on-steps-that-ask-the-model-nothing) | [G33](open-questions.md#g33-what-bounds-a-runs-steps) | The driver ends a run after it exceeds a limit on consecutive applied steps without a model turn | `src/harness.rs` (`Harness::with_step_limit`, `Idle`), `corduroy-cli` (`experimental`), `tests/composition.rs` |
| [X44](#x44-a-timer-the-host-hands-in) | [G26](open-questions.md#g26-where-does-the-loop-get-what-a-runtime-gives) | The host's timer, handed to the harness, wakes a model request at the run's time limit, on any build | `src/timer.rs`, `src/stop.rs` (`within_timed`), `src/harness.rs` (`Harness::with_timer`), `tests/limits.rs` |
| [X45](#x45-typed-settings-for-extension-kinds) | [H3](open-questions.md#h3-what-of-the-harness-can-the-agent-file-set), [E13](open-questions.md#e13-when-is-a-value-json-text-and-when-a-typed-record) | A kind supplies the type used to check its settings and describe them to an editor | `corduroy-std` (`extension`), `corduroy-cli` (`schema`) |
| [X46](#x46-webassembly-add-on-settings) | [H3](open-questions.md#h3-what-of-the-harness-can-the-agent-file-set), [E13](open-questions.md#e13-when-is-a-value-json-text-and-when-a-typed-record) | A WebAssembly file declares settings before startup and reports them at activation | `approval`, `corduroy-guest`, `corduroy-wasm`, `corduroy-cli` |

[What is missing](#what-is-missing) gathers, in one list to work from, what X10 to X12,
X20, X21 and X25 to X27 found the core and the loop do not give yet.

## Switching them on

A prototype that only a test reaches teaches whoever wrote the test. From X13 on, and for
three of the earlier ones, a prototype can be turned on for one agent, so that it is tried
against a real model by using the agent. The `[experimental]` table of the
[agent file](reference/agent-file.md#experimental) has a key for each
([X19](#x19-prototypes-switched-on-from-the-agent-file)):

```toml
[experimental]
tool_seconds = 300            # X13: a tool call is given up on after five minutes
tool_input = true             # X15: a call whose input does not fit its schema is refused
trim_results = 4              # X16: tool results older than the last steps are sent as stubs
tool_descriptions = "short"   # X16: each tool is described to the model in a sentence
go_on = 2                     # X17: a cut-off answer is asked to go on, twice at most
fallback = "other/model"      # X18: another provider's model answers when the loop's cannot
queue = "steer"               # X14: a message for a working session is said before the next request
store = "folder"              # X11: the log as a folder, a file for each session
loop = "default"              # X19: the loop that takes each step, by name

[experimental.harnesses.other]    # X21: another harness, handed tasks as `other__prompt`
command = "corduroy"
args = ["--workspace", "/other/work", "acp"]
cwd = "/other/work"

[experimental]
packages = true               # X26: the agent writes add-ons of its own, which you allow
scheduler = true              # X27: a tool call, the model's or an add-on's, waits for a time
shaping = true                # X28: the add-on that provides `shaping` shapes each request
prompt_order = "steady-first" # X30: prompt parts that vary are sent after those that do not
calls = "together"            # X31: a step's read-only tool calls are made side by side
tool_progress = true          # X33: a running tool's reports are shown and checkpointed
ask_again = 1                 # X34: an answer calling a tool not offered is set aside, once
js_add_ons = true             # X36: an add-on in JavaScript, by `runtime = "x-js"`
hearing = "granted"           # X37: an add-on hears only what its `log-read` grant reaches
replace_add_ons = true        # X38: an add-on whose code changed is replaced before the next run
guards = "declared"           # X39: an add-on gates only the points its entry lists in `gates`
step_limit = 200              # X43: fail after more than 200 applied steps without a model turn
wasm_config = true            # X46 checks declared WebAssembly settings at activation
```

```bash
corduroy experiments
```

lists every switch, says which this agent has on and what each does, and `corduroy check`
has a line beginning `trying` for each that is on. With the table left out an agent is what
it was before any of this, and every key has a value that turns it off, so a line can stay
in the file while it is tried both ways. [Trials](trials.md) has the commands for each and
what to look at. Two agents with the switches for a small model already on are in
`examples/small-model/` (a model served on this machine) and `examples/haiku/` (a small
hosted one).

Five more are commands and not switches: `corduroy sessions branch` (X8),
`corduroy run --attach` (X19), `corduroy secrets set --hosts` (X1), `corduroy acp` (X20)
and `corduroy init --url … --model …` (X22).

[Built from decisions](#built-from-decisions-and-what-that-left-open) lists the things
that were decided and are now built, each of which made a choice an open question still has
to confirm. [What waits on a decision](#what-waits-on-a-decision) says what has to be
chosen before the next question can be tried.

---

## X1. A secret lists the host names it may go to

*For:* [B9](open-questions.md#b9-how-does-a-secret-say-where-it-may-be-sent). Decided ([What
is safe by default](design.md#what-is-safe-by-default)): a secret lists the host names it
may go to; one that lists none goes nowhere; a keyring secret's host names are said by the
person when they put the value in, and kept beside it; one from the environment says them in
the agent file. Open: the form.

*Decided since (28 November 2026).* How a host name is read: a secret's host names are
patterns read label by label, so a wildcard stands for whole labels; a secret goes over
HTTPS, to the default port unless its entry names another; and plain HTTP carries one only
to this machine ([Capabilities](design.md#capabilities), [What is safe by
default](design.md#what-is-safe-by-default)). That answers findings 5 and 6 below. The code
is not yet made to match.

**The form tried.**

- *In the core,* `Secret::hosts()`, a defaulted method that returns a `Scope` over host
  names: the same type, and so the same patterns and the same `deny`, as an `http` grant.
  `Secrets::may_go(name, host)` is the one check, and `secret::to_hosts` holds any secret
  to a scope.
- *Checked wherever a value is written into a request:* an add-on's `http` request (the
  add-on host, per header that carries a credential), a provider's key (against the host
  name of its `base_url`, or of its kind's own address), and an MCP server's bearer token
  (against the host name of its `url`).
- *Said in the agent file* for a secret read from the environment:
  `hosts = ["api.github.com"]` in its `[secrets.<name>]` entry.
- *Said beside the value* for one in the keyring:
  `corduroy secrets set <name> --hosts api.anthropic.com`, kept as a second item,
  `<name>.hosts`, one host name to a line. `corduroy secrets` says where such a value goes.

**Try it.**

```bash
corduroy secrets set anthropic --hosts api.anthropic.com
```

```bash
corduroy secrets
```

Then point the provider somewhere else (`base_url = "https://example.org"` in its entry) and
run: the request is refused before the key is sent, saying which secret and which host name.

**What building it answered.**

- A defaulted method on `Secret` is enough: no registry, no new capability and no change to
  the add-on world. An add-on sees a refusal as `denied`, as it sees any other.
- A `Scope` fits. Nothing about host names needed a type of its own, and a secret's host
  names and an add-on's `http` grant are then read by one rule.
- The gap [T4](trials.md#t4-is-a-secrets-name-the-right-name-for-its-item) describes
  closes: with host names kept beside the value, an agent file somebody else wrote can name
  your key and cannot send it elsewhere (`crates/corduroy-cli/tests/keyring.rs`).

**What it found.**

1. *`hosts()` cannot fail, and a keyring can.* A keyring that cannot be read has to
   answer something. The prototype answers "none" (so nothing is sent) and has every check
   reveal the value first, so that the keyring's own reason is what the person reads and
   not "does not list this host name". Either `hosts()` returns a `Result`, or "value first,
   then host names" is a rule every place that sends a secret has to keep.
2. *A second item is a second read.* A keyring secret was read once for a run. It is now
   read twice, the host names and the value, and on macOS each read of an item may ask the
   person ([T0](trials.md#t0-does-macos-ask-after-a-rebuild) has not seen it yet). One item
   holding both would be one read, and would no longer be the bare key that another
   program reading the same item expects.
3. *"Says nothing" and "names none" had to be told apart.* The decision is that a secret
   listing no host name goes nowhere. Turning that on at once would stop every agent file
   and every keyring item there is, so the prototype keeps three states: host names listed,
   none listed (`hosts = []`, `--hosts ""`), and nothing said, which is sent as before. The
   decided end is one line (`Secrets::may_go` reading "nothing said" as "none"). Before it:
   `corduroy init` has to write host names, a `chatgpt` secret has to know its own (today it
   says nothing), and items already in a keyring need a way to be given theirs.
4. *An item cannot be given host names without typing its value again.* `secrets set
   --hosts` asks for the value, as `secrets set` does. Host names for a value already there
   need a command or a flag of their own.
5. *A host name is a name, and a request has more.* The check sees the host name: not the
   scheme, not the port. A secret named for `api.example.com` also goes to
   `http://api.example.com:81`.
6. *`*` crosses dots.* The pattern is the grant's, so `*.example.org` does not reach
   `example.org`, and `*example.org` reaches `evilexample.org`. That is what the pattern
   syntax, since decided ([Capabilities](design.md#capabilities)), puts right, met again
   with a credential behind it.
7. *The three refusals are recorded three ways.* An add-on's is an event of its own
   (`secret/refused`); a provider's ends the run as failed, with the reason; an MCP
   server's stops the server from starting. None is offered to the person, which the
   decision asks for and which waits on an ask that can wait for an answer (C15).
8. *An environment secret's host names are in the file that uses it.* They hold an add-on
   with a wide `http` grant to the host names listed. They do nothing against the file
   itself, which is as decided: such a file is one the person wrote or accepted.

**Still to decide.** Exact names or patterns. Whether the port
and the scheme are part of what a secret names. One keyring item or two. The names: the key
`hosts`, the flag `--hosts`, the item `<name>.hosts`, the topic `secret/refused`. What
becomes of a value put in before it had host names, and when "nothing said" stops being
sent. Whether a provider's refusal should be an event as an add-on's is.

**Not built.** The shell's side (a kernel's filter and masked credentials wait on the
confined kernel), host names for a `chatgpt` secret, `init` writing host names, and offering
a refused host name to the person.

## X2. Shaping a request

*For:* [G19](open-questions.md#g19-who-decides-what-the-model-sees). Decided
([Keeping within what the model holds](design.md#keeping-within-what-the-model-holds)):
shaping a request is a step, registered as an `Operation` is; it changes what is sent and
not the record; it is not a ninth kind of thing a plugin contributes. Open: the registry
and the trait, the order, what a step may change, what is recorded, and whether an add-on
can be one.

*Decided since (28 November 2026).* Every request is shaped, whichever loop asks, and a
shaper is handed each message's source
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)).
That answers finding 3 below and gives shaping a use that ships: marking for the model who
spoke. The code is not yet made to match.

*Decided since (2 December 2026).* What a step may change is what this form lets it: the
messages, the system prompt and the tools, and never the model. A shaped request always
names the steps that changed it and a hash of what was sent, which `shaped` and
`messages_hash` nearly are (the hash here is of the messages alone), and is kept whole
only where an agent is set to keep it, which nothing here does. An add-on may come to be
a step, after 1.0
([Keeping within what the model holds](design.md#keeping-within-what-the-model-holds)).

**The form tried.**

- *A trait and a registry in the loop:* `Shape::shape(&self, session, request) ->
  request`, called and waited for, never failing; `Shapers`, provided under the name
  `shapers`, so a plugin registers one through its `Context` and unloading takes it away.
- *Name order,* each shaper handed what the one before gave back.
- *A shaper may change* the messages, the system prompt and the tools offered. It may not
  change the model: the harness puts the session's back.
- *The standard loop runs them* before every request (`Run::shape`, then
  `Run::ask_shaped`). `Run::ask_model` is as it was, so a loop of one's own shapes a
  request only if it says so.
- *Recorded on `model/request`,* and only for a request something changed: `shaped`, the
  names of the shapers that changed it in the order they ran, and `messages_hash`, a hash
  of the messages sent. The system prompt and the tools were already named by hash.

**Try it.** `tests/shaping.rs` has three shapers of a few lines each: one that sends the
last message only, one that adds to the system prompt, and one a plugin contributes.

**What building it answered.**

- The decision holds as written. The session's projection, the log and resuming needed no
  change: a request a shaper cut is whole again as soon as the shaper is gone.
- It is not a new kind in the core: the registry is the loop's, as `Operations` and
  `Loops` are.
- The existing hashes cover two of the three parts. `system_hash` and `tools_hash` are
  taken from what is sent, so they were already right for a shaped request; only the
  messages needed something new.

**What it found.**

1. *The record says that a request was shaped, and not how.* `messages_hash` can be
   compared with nothing in the log, since the projection's own hash is not recorded. A
   reviewer learns that the model saw something other than the conversation and has to
   rebuild the projection to learn what. Recording which messages were left out (their
   event ids) would say it; the session's snapshot with ids, which is decided and not
   built, is what a shaper would need to give them.
2. *Knowing which shaper changed the request costs a copy.* The harness compares the
   request before and after each shaper, which copies the whole conversation once for each
   shaper on every request. A shaper that says whether it changed anything would cost
   nothing, and could lie.
3. *A loop that does not ask for shaping gets none.* That follows the decision ("a loop an
   extension wrote may"). It also means a person who loads a trimming plugin and a custom
   loop gets no trimming and no word about it.
4. *A shaper cannot mark where a provider may cache,* which the decision names as one use.
   The core's `ModelRequest` has no place for such a mark: that is
   [G11](open-questions.md#g11-what-can-be-set-per-request).
5. *It was not handed what it is to be handed.* A shaper gets the whole `Session`. An
   operation is to get a context in its place
   ([What an extension can reach](design.md#what-an-extension-can-reach)), and a shaper
   should get the same one when that is built.
6. *Called and waited for is enough for the uses named.* Dropping, trimming and adding a
   reminder need no model and no waiting. Something that asks a model to shorten the
   context is compaction, which is in the record on purpose.

**Still to decide.** Name order, or an order a shaper states (with B10). Whether the system
prompt and the tools are a shaper's to change. Whether every request is shaped, whichever
loop asks. What the record holds of a shaped request. The names `shapers`, `Shape`,
`shaped` and `messages_hash`.

**Not built.** An add-on as a shaper, through `handle-call` under a name the harness
defines ([E18](open-questions.md#e18-which-service-names-are-the-harnesss)): the request
would cross as JSON on every model call, which is the cost to measure first.

*Tried since.* Two shapers a person can turn on, and what using the registry for something
real found, are [X16](#x16-two-shapers-to-turn-on).

## X3. One list of topics, checked

*For:* [C11](open-questions.md#c11-which-topics-and-payload-fields-are-frozen-and-where-is-the-one-list).
Its direction asks for one list of topics, checked by a test.

**The form tried.** The [events reference](reference/events.md) is the list. A test reads
the root workspace's sources for string literals of a topic's form (`<prefix>/<what>`, under
the prefixes the core, the loop and the standard extensions use) and the page for the topics
it names, and fails if either has one the other lacks. It runs with `cargo t`.

**What building it answered.** The check is cheap (a hundred lines, no dependency) and it
found something the first time it ran: `plugin/suspended` and `plugin/dropped` were raised
and not in the reference, which C11 had noted by hand. Both are written down now, as are
the two topics this round added (`add-on/missed`, `secret/refused`).

**What it found.**

1. *Reading sources as text is as far as this form goes.* It finds a topic written as a
   literal. A topic put together at run time, or one of the four of one word (`message`,
   `signal`, `usage`, `compaction`), is not found.
2. *The list that would make it exact is a table in the code:* each topic a constant, with
   its source and whether it is contract, which the code refers to and the page is checked
   against. That table is also where C8's reserved prefixes would be read from.
3. *It says nothing of payloads,* which is the larger half of C11.

**Still to decide.** Which topics are contract and which are diagnostics; the test can hold
a column once somebody fills it in. Whether the list lives in the code or on the page.

## X4. The trusted base, measured

*For:* [A4](open-questions.md#a4-what-enforces-the-freeze). Decided
([What is safe by default](design.md#what-is-safe-by-default)): the trusted base is kept to
a budget of lines and dependencies, the WebAssembly engine counted with them. Open: the
figures, and the check that holds them.

**The form tried.** `scripts/trusted-base.sh` counts lines of code (not blank, not a
comment, not a file's unit tests) in the core, the add-on host, the loop and the
add-on world, and the crates each needs. With `--budget` it compares them with
`scripts/trusted-base.budget` and fails if one is over. It is not part of
`scripts/check.sh`.

```bash
scripts/trusted-base.sh
```

**What it measured** (28 November 2026):

| | Lines | | Crates from outside |
| --- | --- | --- | --- |
| The core | 3040 | The core | 0 |
| The add-on host | 2188 | The loop without add-ons | 19 |
| The loop | 5255 | The loop with add-ons | 110 |
| The add-on world | 230 | | |
| Together | 10 713 | | |

**What it found.**

1. *The engine is the budget.* Of 110 crates, 91 come with the WebAssembly engine. A
   budget of dependencies is in practice a statement about wasmtime's tree, which moves
   with each of its releases and is not ours to hold down.
2. *The loop is the largest part,* at close to half the lines, and `src/session.rs` alone
   is a sixth of the whole. What this page describes added to it: the three decided
   items and the prototypes came to some 840 lines of the trusted base, of 9871 before.
3. *What counts has to be said before a figure means anything.* The measure leaves out the
   store (`corduroy-jsonl`), which keeps the record; the standard extensions, which hold
   the host's authority; and the provider library. Each is arguably trusted.

**Still to decide.** The figures: the budget file holds the day's measurements, which is
not a decision. Whether dependencies are counted with the engine, without it, or both.
Which crates are the trusted base. Whether going over fails the check or is only reported.

## X5. The decision point before a session starts

*For:* [D2](open-questions.md#d2-are-the-gate-requests-json-shapes-contract). Decided
([What an extension can reach](design.md#what-an-extension-can-reach)): the loop declares
`session/start`, and the gates are asked with who is starting the session, its parent and
what it would be started with. Open: the request's JSON.

*Decided since (28 November 2026).* What the request has to hold: where the session
starts, what it can do as the difference from its starter, and how it ends, the loop's own
sentence on that included ([What a session runs on](design.md#what-a-session-runs-on)). What
an ask does there: the start waits as a request, and a refusal reaches the starter as the
signal it already waits for
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)).
And `tool/call`, `add-on/load` and `session/start` are all the points 1.0 has. The fields'
names are what is left.

**The form tried.** The harness declares the point, and the `sessions` service asks the
gates before it starts a child, with `{"session", "parent", "starter", "task"}`: the id the
session would have, the session whose tool call starts it, who asks (`plugin:subagents`)
and what it is for. A denied session is not started, and the call fails with the gate's
reason, which the model reads. The decision is recorded as a `gate/decision` in the session
that asked. A gate that asks is refused, as at `add-on/load`.

**Try it.** `tests/subagents.rs` has a gate of a few lines that lets the session a person
started start sessions and no session started that way: the policy "an orchestrator starts
no orchestrators", which the decision names as a gate's to say.

**What building it answered.**

- It is the loop's point, declared with no change to the core, and a gate written for
  `tool/call` is not asked at it.
- The policy the decision gives as its example can be written from the request as it is:
  the parent's id says how deep the starter is.

**What it found.**

1. *Most of the request does not exist yet.* The decision lists a model, a loop,
   instructions, grants and limits. A child is started with a task and nothing else today,
   so "a reviewer does not run on its starter's model" cannot be written until a session
   is started with one.
2. *The starter is always a plugin.* The person's own session is there before any gate is
   loaded, and a session started from outside is not built, so `starter` has one form.
3. *An ask had nowhere to wait.* It was a denial, with a reason that says so, as at
   `add-on/load`. [X9](#x9-an-ask-that-reaches-a-person-anywhere) gives both points one
   way to reach a person, where the host takes answers.
4. *The decision is recorded without a call.* A `gate/decision` has named a tool call
   until now (`id`, `tool`). This one names a session, and readers that take `id` for
   granted (the report's "waited on" list, for an ask) have to learn the other shape.
5. *The gate is asked outside the tool call,* for the parent session only, so that
   a gate cannot make the call it is asked about wait.
6. *A gate that starts sessions cannot be asked about its own.* It is in a call when the
   question comes, so it cannot answer and the start is denied. That is right, and worth
   a check at activation like the one for `tool/call` and `tools`.

**Still to decide.** The request's fields and their names, including how to distinguish
inheriting a model from choosing none ([D2](open-questions.md#d2-are-the-gate-requests-json-shapes-contract)).

## X6. The current call carried to another thread

*For:* [B17](open-questions.md#b17-does-the-current-call-follow-work-to-another-thread). Its
direction: a handle that captures the current call and enters it elsewhere, in the core
before the freeze.

*Decided since (28 November 2026).* A host call made with no current call, from a thread
that is not the host's own, is refused ([What a session runs
on](design.md#what-a-session-runs-on)). That is the rule finding 2 below asks for. Whether
this is the handle is still open.

**The form tried.** `call::carry()` takes what the thread serves (the session, the tool
call, what stops the run, what bounds the result), and `Carried::enter(work)` serves it on
whichever thread calls it, for as long as `work` runs. `enter` hands back the signals the
work said the call waits for.

**Try it.** `fan` in `tests/subagents.rs` is a tool that does its work on a thread of its
own.

**What building it answered.**

- It is an addition to `call`: two functions and a type, nothing existing changed, and it
  builds without the standard library.
- A stop reaches the other thread, an outer call's included, because the flag is shared
  and not copied.

**What it found.**

1. *Waits do not cross by themselves.* A wait said on the other thread is collected there.
   The tool has to say it again on the thread it was called on, or the run does not wait:
   the call returns at once and the signal, when it comes, answers nothing. The test shows
   both. A handle that carried the waits back would need the two threads to share them,
   which they do not today.
2. *Nothing makes a tool carry its call.* A thread started without it serves no session,
   in silence. Once the current call carries a session's grants, that is work done under no
   limits, which is what B17 warns of. The host could refuse a host call made with no
   current call from a thread that is not the host's own; that is a rule to decide, not a
   mechanism to add.
3. *The handle outlives the call.* It can be kept and entered after the call has returned,
   and work done then is attributed to a call that is over.
4. *Not tried:* an async tool whose work moves between an executor's threads, which is the
   case a native tool on tokio would meet first.

**Still to decide.** Whether this is the handle. Whether a wait said elsewhere reaches the
call by itself. What a host call with no current call is served as. The names `carry`,
`Carried` and `enter`.

## X7. What a run used, on its end

*For:* [G17](open-questions.md#g17-where-is-usage-added-up). It asks whether totals are
the harness's to keep or a reader's to compute. A trial (T8, answered since) offered the
reader's sum, which `corduroy report` makes; this is the other way, so both could be looked
at.

*Decided since (28 November 2026).* Both sums stay, and each says what it counts: a run's
end holds what was spent in its session, the model calls add-ons made for it included, and
the total over everything a run started is the report's
([What a session runs on](design.md#what-a-session-runs-on)). The code here does not yet
count an add-on's calls. Cost is in 1.0, in millionths of a currency, and is not here yet.

**The form tried.** A `run/end` gains `used`: `{"requests"}` and each count a `usage`
event gives (`input_tokens`, `output_tokens` and the rest), added up over the model
requests of the run that answered. It counts the session's own requests.

**What building it answered.**

- The total is the same whether a run went through in one process or was picked up from
  the log by another: it is added up from the `usage` events either way.
- A log line gained a field and nothing that reads the log had to change.

**What it found.**

1. *The two sums differ, on purpose or not.* The report's sum has what the sessions a run
   started used; a `run/end` has its own session's. Neither has what an add-on's own
   model calls used (`summarize`, `review`, `compact`). So "what did this cost" has three
   answers today, and a total the harness keeps has to say which it is. A child's budget
   met the same question, and is decided since: budgets nest.
2. *Five tests compared a `run/end` exactly* and had to be told of the new field, the
   command's own among them. A program outside that does the same will notice. Adding a
   field is the rule; it is not free.
3. *It was first built wrong.* The count was kept where a session is read from the log and
   not where a commit is applied while it runs, so it was right after a restart and empty
   otherwise, and every test passed. Two paths bring a session up to date and have to be
   kept in step by hand; the test that catches it compares a run with the same run picked
   up.
4. *Nothing reads it yet.* `Outcome` has no total, and the report still adds up by
   itself.

**Still to decide.** Which requests a total counts. Whether `Outcome` carries it. The unit
a cost is written in, which no count here settles.

## X8. A session that branches from another

*For:* [C14](open-questions.md#c14-can-a-session-branch-from-an-earlier-point). Design
holds that branching can be added as "a new session whose parent is event N of another"
without changing the log. C14 asks for a spike that shows it.

*Decided since (28 November 2026).* Branching has a first use: a child that begins from its
starter's conversation and runs another loop
([What a session runs on](design.md#what-a-session-runs-on)).

*Decided since (2 December 2026).* A branch refers to the events it began from and holds
no copy, so removing a session removes the branches that begin in it
([What the record promises](design.md#what-the-record-promises)), which is what finding 3 below came to. Nothing else here is
decided.

**The form tried.** `Sessions::branch(id, from, at)` (and `Harness::branch_session`) stores
one event: a `session/start` with `{"parent", "from"}`, where `from` is the id of an event
of the parent. The branch's journal begins with what the parent held once that event was
stored, with nothing under way, and then reads its own events. The parent is not touched.
The command for it came later, and is as little promised:
`corduroy sessions branch <name> [event]` starts `<name>` as a branch of `--session`
(`main` unless said) after that event, or as the session stands now.

**Try it.** `tests/branching.rs`: two answers in a session, a branch after the first, and
each going its own way. Or by hand, where `corduroy log --session main` shows the events'
numbers:

```bash
corduroy sessions branch aside
```

```bash
corduroy --session aside run "and now the other way"
```

**What building it answered.**

- Design is right about the log: no new topic, no change to a store, one field on
  `session/start`. An older reader sees a child session with an empty conversation.
- A branch of a branch works by the same rule, to a depth the code bounds.
- It is read back from the log by another process as it was.

**What it found.**

1. *Not every event is a place to branch.* After what the person said, the model has not
   answered, and the branch would begin with two messages from the person in a row. After
   the model's tool call, the call has no result, and the branch would run it again in its
   own name. The spike refuses both and allows a branch after the model's answer, after a
   run's end, or before anything was said. Rewinding to "just before this tool call" is
   then not a branch at that event but at the answer before it.
2. *`parent` now means two things:* the session that started this one and waits for it,
   and the session this one branched from. They share the field and so its consequences. A
   branch counts as one level deep for nesting, and when its run ends the harness looks
   whether its parent waits for it.
3. *Removing a session removes its branches,* because removal follows `parent`. That is
   forced: the branch's beginning is the parent's events, and without them it has none.
   The other answer, a branch that keeps a copy, is no longer one event.
4. *A branch reads its parent each time it is opened,* up to the event. Cheap in memory.
   With a store that keeps a file per session it is two files for one conversation, and
   more for a branch of a branch.
5. *Ids in a branch come from two sessions.* A compaction's `keep_from` in the parent
   holds for the branch as well, which is right, and means a branch cannot be read without
   its parent's ids.
6. *What the parent was started with is not copied,* because nothing is recorded there
   yet. When a session keeps a model, grants and limits, a branch has to say whether it
   keeps its parent's.

**Still to decide.** The field's name, and whether a branch is a `parent` or a link of its
own. Where a branch may begin. What a branch keeps of what its parent was started with.
The command, if there is to be one.

## X9. An ask that reaches a person, anywhere

*For:* [C15](open-questions.md#c15-can-a-person-answer-an-ask-at-add-onload), with
[E16](open-questions.md#e16-are-loads-by-an-add-on-durable) and
[G6](open-questions.md#g6-what-can-a-person-answer-to-an-ask). Decided
([Events, gates and hooks](design.md#events-gates-and-hooks)): an ask at any declared point
is recorded and waits in the log for a person, and one `gate/answer` names whichever it
was. Open: what the call that led to the ask does meanwhile.

*Decided since (28 November 2026).* The other form: what was asked for waits as a request,
the call is told that a person was asked, and the answer applies the request and raises
the ask's signal
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)).
Findings 1, 2, 3 and 5 below are why. How far an answer reaches and where it is kept are
decided there too. The code here is the form that lost. It stays until the decided one is
built, and the `Asks` trait it added to the core is looked at again then.

**Which form, and why this one first.** There are two: the call waits, as a tool call a
gate asked about does, or it fails and is made again once the person has answered. This is
the second. It was chosen to be tried first (28 November 2026) because it is the smaller,
with the first still wanted if a revised design allows it: other harnesses wait here. So
building it did not answer the question, and what follows is the evidence the answer was
made from.

**The form tried.**

- *In the core,* a trait, `Asks`, and two functions on `Gates`: a host says where asks are
  put (`answered_through`), and whoever got an ask from the gates hands it over
  (`settle`). The core records nothing itself.
- *In the loop,* asks kept in the log (`src/asks.rs`). A gate's ask at `add-on/load` or
  `session/start` is recorded as a `gate/decision` with the verdict `ask` and an `ask` id,
  and what was asked about is refused, with a reason that names the id and says a person
  was asked. `Harness::open_asks` lists the asks that wait, and `Harness::answer_ask`
  records the person's answer as a `gate/answer` naming the id.
- *Asked for again,* the same request finds its answer: allowed, it goes through; refused,
  it fails with the person's reason. Either way a `gate/decision` records that the answer
  was used. An answer is for one asking.
- *An ask's id* is a hash of the point and the request, so "the same" is the same request
  to the letter.
- *Only a host that says so takes answers* (`Harness::answers_asks`). The `corduroy`
  command does not, so for it an ask at these points is still a denial.
- *A tool call of the model's is untouched:* an ask about one still makes the run wait.

**Try it.** `tests/asks.rs`: a gate that asks about every session a sub-agent would start,
and one that asks about every load.

**What building it answered.**

- One mechanism serves both points, and would serve a third. The add-on host and the
  `sessions` service each added a few lines.
- It is all in the log: another process finds the ask, and an answer given there reaches
  the model in this one.
- Only what the host recorded counts. An add-on that raises a `gate/answer` of its own has
  answered nothing, which a test shows.
- The fourth guarantee's missing half, a person approving what the agent loads, can be
  met in this form.

**What it found.**

1. *Allowing something does nothing.* After the person says yes, nothing happens until the
   model asks again, and if its run has ended in the meantime a person has to prompt it
   to. In the tests a second run is needed each time. This is the weight on the other
   side: a call that waits goes on by itself the moment the answer comes.
2. *The retry has to be the same to the letter.* The id is made from the whole request. A
   model that words its task differently the second time is asked again, and so is one
   that starts another child in between, since the request names the child's id. For a
   load the request holds the component's hash, so an add-on rebuilt while the ask waited
   is a new ask; that is the opposite of "the yes is for the grants and not the code",
   which is decided for packages. What an ask's identity is made of has to be said for
   each point.
3. *Nothing stops a model asking again at once.* Each try gets the same refusal, and no
   new record. The refusal tells it to go on with something else; whether a small model
   does has not been tried against one.
4. *`gate/answer` has two shapes now:* `{"id", "tool", …}` for a tool call and
   `{"point", "ask", …}` for the rest. Old logs read as before. What reads answers by a
   call's id (the session's projection, the terminal, the report's "waited on" list) skips
   the new kind, and the report has not been taught to pair an ask with its answer.
5. *The two forms now live side by side.* A tool call the model made waits; a load or a
   session's start fails and is asked for again. A person sees two behaviours for what
   looks like one thing.
6. *The core had to grow for it.* The add-on host and the loop do not know each
   other, and the core reads no JSON, so the meeting point is a trait in `gate`, with the
   log's side in the loop.
7. *Every ask reads every gate event in the log.* Fine for a prototype; an index, or the
   harness keeping the standing asks as it keeps sessions, is what a real one needs.

**Still to decide.** Whether the call waits after all. What an ask's identity is made of.
Whether an answer can be for more than once, and where it is kept (G6). The fields of the
two events. How a person meets an ask: no command, terminal line or page shows one yet,
and their names are H7's.

---

## X10. An agent built from the core and the loop alone

*For:* [G5](open-questions.md#g5-which-harness-types-are-in-the-stable-set) and
[G22](open-questions.md#g22-is-the-event-stream-the-only-way-to-observe-a-run), and, behind
both, the claim the freeze rests on: that the core and the loop are enough to build a
harness on, for work that is not the shipped agent's. G5 asks which types someone who
embeds the harness depends on. The way to know is to embed it.

*Decided since (28 November 2026).* What finding 4 below lacks has a form: what a loop
tells the model is a message recorded under the loop's own source, and a check it runs is a
real tool call with its trail
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)).
A child's budget is decided too: it nests in its starter's
([What a session runs on](design.md#what-a-session-runs-on)). Neither is built, so the
tests that hold them down stand.

*Decided since (2 December 2026).* An embedder is not promised at 1.0
([What it is for](design.md#what-it-is-for)): what only a host touches may still move, and
this file stays as the check that the core and the loop are enough to build an agent
from. So the types it names beyond an extension's are listed and not frozen.

**The form tried.** One test file builds a help desk. It takes nothing from `corduroy-std`,
loads no add-on and uses no shipped extension: its model (a `Provider`), its store for the
log (a `Log`), its kernel (a ledger, not a shell), its tools, its part of the prompt, its
gate and its loop are written there, against what the two crates make public. It builds
without the add-on host (`--no-default-features --features tokio`): 22 crates from outside,
where the harness with add-ons takes 145.

**Try it.**

```bash
cargo nextest run -p corduroy-harness --test embedder --no-default-features --features tokio
```

**What building it answered.** Each line is a test that passes, with the part an embedder
wrote for it.

| Expected of a harness | Given by | Written here |
| --- | --- | --- |
| A model of one's own, asked with the prompt and the tools | `Provider`, `ModelRequest`, `ModelReply` | 45 lines |
| Tools, and state between calls | `Tools`, `tool_fn`, `Kernels`, `Kernel` | a ledger, 40 lines |
| A tool's failure told to the model, the run going on | `ToolError` | nothing |
| A prompt put together from parts | `Prompts` | a closure |
| A person asked before something happens, and the wait outliving the process | `Gates`, `Status::Waiting`, `Harness::answer` | a gate, 7 lines |
| A refusal reaching the model in the person's words | `Answer::Deny` | nothing |
| A run picked up after the process ended, a step at a time | `Log`, `Harness::step`, `continue_run` | a store, 12 lines |
| Work handed to a session of its own | the `sessions` service | a tool, 6 lines |
| A stop from outside, and a limit on turns | `Harness::stop`, `call::stopping`, `with_max_turns` | a tool that looks |
| What the model writes shown while it writes | `Reports::piece`, `Harness::watch` | nothing |
| An extension taken out taking what it gave | `App::dispose` | nothing |
| A loop of one's own | `Loop`, `Run`, `StandardLoop` | 20 lines |
| A second model when the first cannot answer | `Provider`, `Reports::retry` | 30 lines |
| A trace of a run | `EventStream::subscribe` | 40 lines |

Nothing in the core or the loop was changed to make these pass. The surface holds for a
second kind of agent.

- *G5, by use.* Besides the types design names (`Loop`, `Provider`, `Harness`, `Run`,
  `Journal`, `Session`, `Status`, `Outcome`) the desk had to name `Step`, `End`,
  `StandardLoop`, `Answer`, `HarnessError`, `Reports`, `Retry`, `Piece`, `ProviderError`,
  `ProviderErrorKind`, `Seen` (with `Watch` and `Shown`), `Outside`, and the constants
  `MAIN`, `SESSIONS` and `OUTSIDE`. It never names `anyhow`, and depends on it all the
  same: a loop records through `Journal::record`, whose error is `anyhow`'s
  ([G7](open-questions.md#g7-is-anyhow-part-of-the-contract)).
- *It depends on four shapes that are JSON text,* and no type says so: the request a gate
  is asked at `tool/call` ([D2](open-questions.md#d2-are-the-gate-requests-json-shapes-contract)),
  what `sessions` takes and answers
  ([E18](open-questions.md#e18-which-service-names-are-the-harnesss)), a `message` event's
  `role`, and for the trace the topics and fields of five events
  ([C11](open-questions.md#c11-which-topics-and-payload-fields-are-frozen-and-where-is-the-one-list)).
- *G22: a trace can be written from events alone.* A listener builds a span for each model
  request, each tool call and the run, from `model/request` to `usage`, `tool/start` to
  `tool/result`, and the first `message` to `run/end`.

**What it found.** Each is held down by a test named `as_it_stands_…`, or by an assertion
marked "as it stands", which fails on the day the surface changes.

1. *The run's time limit alone cannot interrupt a blocking tool.* A run given 20 ms
   ended when its tool returned 200 ms later. [X13](#x13-a-bound-on-a-tool-call)
   added a separate tool deadline. How to combine the two remains open in
   [G15](open-questions.md#g15-how-does-the-harness-bound-a-tool-call).
2. *A session that is working cannot be told anything.* A person can stop it and cannot
   say "not that": a message for a session with a run under way is refused
   (`Outside::say`), not kept for its next step. Design calls this the queue and says it
   is not built; nothing in the open questions asks for it.
3. *A tool's input is not held to its schema.* The schema is sent to the model and to
   nobody else: text where an integer was declared reaches the tool
   ([B25](open-questions.md#b25-whose-job-is-a-tools-input)).
4. *A loop cannot say something to the model as itself.* The desk's loop sends a vague
   answer back with a message, and it is recorded as the person's: same source, same role,
   nothing to tell them apart (that was B28, decided since: see above). The
   test-driven loop [waited on the same thing](#what-waits-on-a-decision); this shows the
   part of it that works today, and what the record then says.
5. *A fallback can be written, and the record then names the wrong model.* The second
   model answers, the retry is recorded with who made it, and the `usage` event says the
   first model answered, since a reply does not say which model wrote it
   ([G21](open-questions.md#g21-who-retries-and-who-falls-back)). `ModelReply` would need
   the model's name. *Built since:* a reply may name the model that answered
   (`ModelReply::answered_by`), the `usage` event then names that one, and the desk's
   fallback says it ([X18](#x18-a-second-model-when-the-first-cannot-answer)).
6. *A session handed work is its parent again.* The child is asked with the parent's
   prompt, model and tools. A specialist with its own is decided and not built, and it is
   what a help desk, or any pair of agents, wants first.
7. *A picture reaches the model only by the journal.* `run_in` takes text. Recording a
   `Message` on the session's journal and calling `take_on` works, and is the route a
   front end's message takes, not one made for it
   ([G13](open-questions.md#g13-can-a-person-send-more-than-text)).
8. *The loop's model is not one an extension can ask.* A provider handed to
   `Harness::resume` is in `Providers` and not in `Models`, so a tool that wants a
   model's judgement has nothing to ask unless the host also loaded the `provider` plugin.
   Two ways in, and the simpler one gives half. *Built since:* there is one registry of
   models, and the loop's is in it.
9. *A span is from one commit to another.* An event has the time it was stored and no
   duration, so what a tool took and what storing its result took are one figure, and a
   listener's own time is in the next span (G22).

**Still to decide.** Which of the names above are in the stable set, and which the desk
should not have needed. Whether a bound on a tool call is the harness's (1), which the
first embedder to meet it will ask for. Whether the queue (2) is before 1.0. Whether
`ModelReply` names the model that answered (5).

## X11. The log as a folder

*For:* [C21](open-questions.md#c21-what-does-the-stream-hold-once-a-store-keeps-part-of-the-log-back)
and [C13](open-questions.md#c13-what-may-a-session-id-contain). That the second store is
a folder is decided, and it is one of the four proofs
[the freeze waits on](design.md#what-the-freeze-waits-on): that `Log` is enough for a store
that is not the one file. C21 says to decide what the stream holds "with the folder
store", and C13 that its file names need a grammar or an encoding. So this is that store,
in one form.

*Decided since (28 November 2026).* What the reads from memory promise (finding 2 below):
the stream holds a session whole or not at all, one read from memory stays and says when a
session is not held, and the four that read across the whole log go. What a store hands
over: the workspace's own events, and every session with a run unfinished or waiting. That
ids get a grammar, held to where a session is named, so that a store is never the one to
refuse an id (finding 4), with a child's file in its starter's directory. And that one
process writes a workspace's log. All of it is in
[What the record promises](design.md#what-the-record-promises). The store here encodes ids
and hands over the workspace's file alone, and is not yet made to match. Finding 1 is what
is left of C21.

**The form tried.** `crates/corduroy-folder`: a folder with `workspace.jsonl` (events of no
session, and each session's start), a file for each session under `sessions/`, and
`last.jsonl`, the last commit whole.

- *Opening hands the stream the workspace file and nothing else,* and says where
  numbering carries on. Of the forms C21 lists this is the strictest, chosen to show every
  read that answers from memory.
- *A commit is whole* because it is written to `last.jsonl` in one step before any file is
  given its part, and opening the folder gives each file what a crash kept from it.
- *A session's file is its id, encoded:* `s-` and the id, every byte but `a`–`z`, `0`–`9`,
  `-` and `_` as `%XX`.
- *Removing a session* stores the markers, then deletes the file; opening finishes a
  removal a crash interrupted.

It is not in the `Standard`, and an agent file reaches it only as a prototype:
`store = "folder"` in its [`[experimental]` table](#switching-them-on) keeps that agent's
log as a folder (`.corduroy/log/`), for a person to live with the layout and with the two
defects below, which stand. `corduroy-jsonl` gained a public module, `line`, so that each
file is written as the single file is.

**Try it.** The store's own tests, and the whole command over it:

```bash
cargo nextest run -p corduroy-folder
```

```bash
cargo nextest run -p corduroy-cli --test folder_store
```

**What building it answered.**

- *The proof passes for the trait.* `Log::commit`, `Log::read` and
  `EventStream::continuing` were enough; nothing was added to the core. A run stored in a
  folder carries on in a new process, a call that never ran is run by the process that
  finds it, and removal takes the sessions the loop names.
- *The command runs over it unchanged,* handed in through `Standard::with_log` and
  `with_removal`: `run`, a second `run` that is sent what the first said, `log`, `report`,
  `sessions`, `sessions remove`. One line of the command had to change, and was a defect:
  `sessions remove` refused a log that was not a file.
- *Each file is a log the single-file store reads,* so whatever reads one reads a session.
- *Protected paths need nothing new:* a protected path covers what is below it.
- *It keeps every rule [X12](#x12-checks-for-what-someone-else-implements) checks.*

**What it found.**

1. *Opening still grows with history.* The store hands over one file; the harness then asks
   for every session's start with a query that names a topic and no session, and the add-on
   host asks the same way for what each add-on kept. A store cannot tell which files
   hold none of a topic, and the caller's own filter is a closure it cannot read, so it
   reads every session's file: four files for four sessions, once at each opening. The
   layout was meant to stop exactly this. Either a store is told which topics it must keep
   where they are found without a search (the workspace file), or `Query` says enough for
   a store to skip a file (the source, at least), or every store keeps an index.
2. *A read from memory loses what was not handed over, silently.* A person refuses one of
   two calls in their own words, and the process ends before the second is answered. Over
   the single file the next process tells the model what they said. Over the folder it
   tells the model nothing: the words are read with `matching()`, which answers from what
   the stream holds. No error, and a test only sees it by comparing the two stores. Three
   such reads were found: that one (`src/session.rs`), the hashes of what a model was
   shown (the same file; right here only because those events have no session), and the
   page a browser is served (`corduroy-page`).
3. *"Stored" and "in its file" are two moments.* Once a commit is in `last.jsonl` it is
   stored, and a file that then cannot be written does not make it not so. So the store
   says yes to that commit and no to the next. The trait's words ("stored, all of it or
   none") allow it and do not say it.
4. *A store has nowhere to refuse a session id.* An id is any text, and a store learns of
   one in a commit. One too long for a file name refuses the commit, which closes the
   stream for every session. The encoding costs three bytes for one outside the plain
   set, so 60 letters with accents are already too long.
5. *The store had to learn two of the loop's topics,* `session/start` and
   `session/removed`, and the marker's payload, to know what the workspace file holds and
   to finish a removal. The single-file store knows neither. They are then part of what a
   store is written against. Since decided: the contract is the event and the topics
   marked for it, of which `session/start` is one
   ([What the record promises](design.md#what-the-record-promises)).
6. *Who wrote an event had to be checked.* An add-on may emit an event on any topic that
   is not `state/*`. Had the store taken every `session/removed` for a marker, an add-on
   granted `events` could have deleted a session's file. It takes the person's alone, and
   a `session/start` whose source is `harness` alone
   ([C8](open-questions.md#c8-who-may-emit-which-topics)).
7. *It costs three syncs a commit where the single file costs one,* and one more for each
   further file the commit touches. Not measured against a real run.
8. *A read with no session reads every file each time,* a page at a time, so paging through
   a whole log is the number of pages times the number of files. `corduroy log` and
   `report` do that.

**Still to decide.** What the convenient reads promise (2): the leaning C21 records, to
keep them to memory and say so, leaves three defects in waiting; reaching the store makes
them fallible. Which events a store must hand over or find without a search (1). Whether
ids get a grammar or stores encode (4). Whether the folder may become the default while
(1) and (2) stand: as built it is correct for runs and wrong for what reads from memory.

## X12. Checks for what someone else implements

*For:* [A12](open-questions.md#a12-is-there-a-conformance-kit), which asks whether a store,
a kernel, a provider and an HTTP client written by someone else have anything to test
themselves against.

**The form tried.** `crates/corduroy-conformance`: a function for each of three traits,
handed the implementation, returning every rule it found broken. It depends on the core
alone and has no test framework in it, so it runs inside the implementer's own test.

| Trait | Rules checked |
| --- | --- |
| `Log` | what was committed is read back byte for byte by a stream opened afterwards; numbering carries on after the last event stored; times do not run backwards across an opening; a read is complete, in order and paged, for a session, for topics and with a filter; a commit of nothing stores nothing; a second opening is refused |
| `HttpClient` | a redirect is returned and not followed; the request is sent as given; an error status is a response; it stops waiting at the timeout |
| `AddOnHost` | what the probe's code asks for is said when it is loaded; not granted it, the probe does not start; its tool is `<add-on>__<tool>`, or the bare name it is given; a read within the grant is made; one beyond it, or of a protected path, is refused and recorded as `capability/denied` (`add_on::check`, added for [X36](#x36-an-add-on-host-that-is-not-webassembly), with a probe add-on in the add-on host's own form: `add-ons/probe` for the reference one) |
| `Kernel` | what one cell sets is there for the next; a failing cell is a status; `reset` throws the state away; a cell past its timeout ends as timed out and the next cell runs; a cell ends when its run is asked to stop |

**Try it.**

```bash
cargo nextest run -p corduroy-conformance
```

**What building it answered.**

- *What ships keeps every rule:* the single-file store, the folder store, the `ureq`
  client and the POSIX shell.
- *It catches what it should.* A client that follows a redirect, a kernel that does not
  look for a stop, and a store that hands over part of a log without saying where
  numbering carries on are each written in its tests, and each is found to break the one
  rule it breaks.
- *The checks need nothing the core does not make public,* so they could be published
  beside it.

**What it found.**

1. *The rule that matters most cannot be checked from outside.* "A batch is stored whole
   or not at all" is about what a crash leaves, and a check that is handed a store cannot
   crash it. The folder store's own tests do it by writing the files a crash would have
   left, which only its author can. A kit can ask a store for a way to cut a write short,
   or leave the rule to prose.
2. *Stores have no common way of being opened.* `Log` says how a store is written to and
   read; how one is made, and what it hands the stream, is each store's own. The only
   shape they share is the stream they are opened as, which is also what
   `Standard::with_log` takes. So the kit checks "the store and how it is opened"
   together, and cannot hand a store a batch out of order to see it refused.
3. *One writer is a rule only some stores can keep.* A store in memory keeps every rule
   but that one. Whether it is a rule of `Log` or of a file was C18, decided since: one
   process writes a workspace's log
   ([What the record promises](design.md#what-the-record-promises)). Whether the kit holds a
   store in memory to it is the kit's to say.
4. *A kernel's rules are split between its trait and the current call.* That a cell ends on
   a stop is said on `KernelError::Stopped`, and how a kernel learns of one
   (`call::stopping`, on the thread that called it) is said elsewhere. A kernel that runs
   its cell on another thread does not see the stop unless it carries the call there
   ([X6](#x6-the-current-call-carried-to-another-thread)).
5. *What a kernel starts could not be checked.* That a process starts from an empty
   environment is a rule every kernel is held to, and checking it needs a program that
   prints its environment on every platform promised. Nor is the cap on a cell's output
   checked.
6. *A provider has no check.* Its rules (every retry told, nothing retried twice, a reply
   converted without loss) need a fake of each API it speaks, which is the provider's own
   test and not a kit's.
7. *Checking a kernel that breaks the stop rule takes as long as the check will wait,* six
   seconds here. A kit is slow exactly where an implementation is wrong.

**Still to decide.** Whether a kit is published at 1.0 and for which traits. Whether its
rules are the contract, so that passing it is what "implements `Log`" means, or an aid
beside the documentation. How a store offers a crash to be checked against (1).

## X13. A bound on a tool call

*Decided and built.* [The harness owns tool deadlines](design.md#what-an-extension-can-reach).
Rust hosts can set `Harness::with_tool_limit` on Tokio. Without a limit the harness waits
for the tool to return. See [what remains open](open-questions.md#g15-how-does-the-harness-bound-a-tool-call).

**The form still on trial.** The agent file sets one limit for all tools with
`[experimental].tool_seconds`. When the time is up, the following happens.

- *The tool is told to stop,* the way it is told when a person stops the run
  (`call::stopping`). A call held to a time is given a flag of its own, set by a stop of
  the run and by its time being up, so the run itself is not stopped.
- *The call is answered as failed.* The model is told that the tool was asked to stop
  and that what it had done stays done. The record holds `tool/start`, then a
  `tool/result` with `"ok": false` and `"error": "timed-out"`.
- *The run goes on.* The model reads the result and decides, as with any other failure.
- *What the tool returns later is dropped.*

A call that waits for a signal (a sub-agent) has returned, and is not held to this.

**Try it.** `tests/limits.rs`: a tool that sleeps without looking, and one that works until
it is told to stop. Or `tool_seconds` ([T9](trials.md#t9-when-should-a-tool-call-time-out)).

**What building it answered.**

- It is an addition to the loop, some sixty lines, and the core did not change: the current
  call already carries what stops a call, and the harness chooses which flag that is.
- A tool that looks ends when its time is up with nothing else asked of it. The shell
  kernel does, so a `bash` that hangs is ended, and the shell is there for the next call.
- The embedder's test that holds the gap down still passes with no bound set: nothing
  changes for an agent that does not ask.

**What it found.**

1. *The harness can stop waiting and cannot stop the tool.* A tool that does not look goes
   on where it runs. For an add-on that means its instance is still in a call, and the
   next call to the same add-on waits for that one to return (a call from the loop waits
   for a busy instance with no bound of its own), until its own time is up and it is given
   up on too. So one deaf tool call still costs the add-on its other tools for as long as
   it runs: with the bound each of them fails after a wait, where without it the run
   stood still. Read from the code, and not tried with an add-on that does not look.
2. *A bound needs a thread to leave the tool on.* On tokio a tool runs on the blocking
   pool, and the loop can walk away from it. Where a tool runs where the loop does (no
   tokio, a device with one thread) there is nothing to walk away to, and the bound is not
   kept. So "the harness's job" cannot be the whole answer: on a device it is the tool's
   again.
3. *A timeout used to be identifiable only by its wording.* Since then,
   `Failure::TimedOut` gives it a field in [the record](reference/events.md).
   That says when the harness gave up, leaving open whether the work stopped.
4. *One bound for every tool is too coarse.* A `read` that takes five minutes is broken; a
   build that takes ten is not. The tool's own description is where a longer bound would
   be said, as it says how large its result may be (`ToolSpec::result`), with the agent
   file's figure as the most any tool gets.
5. *What the tool did is not undone, and the model is the one told, in words it may
   misread.* A `write` given up on may have written, and the result says so. The first
   wording said the harness "stopped waiting" and that what the tool had done "stays
   done". A model of 1.7 billion parameters, given `sleep 30 && echo done` and five
   seconds, read that as the command having finished: it ran `echo done` itself "to
   confirm" and reported a thirty-second wait that never happened. With "It did not
   finish" in the result it reported the timeout correctly. One run each, so no rate; but
   the wording of a failure is most of what a small model has to go on, and it is in the
   harness's own words here, not the tool's.
6. *The run's own time is still not held against a tool.* The driver checks
   `max_seconds` between steps and during model requests. A tool can still outlast it.

**Still to decide.** How a host reports the limitation in (2). Whether a tool states
its own bound. How to record whether the work stopped. Whether a run's time limit
should end a tool as this does. The agent file's key and default.

## X14. A message for a session that is working

*For:* [G24](open-questions.md#g24-what-form-does-the-queue-take), and line 4 of
[What is missing](#what-is-missing): a working session cannot be told anything. Decided
([What an extension can reach](design.md#what-an-extension-can-reach)): a message for a
session that is working or waiting is recorded at once and starts the next run when this
one ends, and slipping one in before the model's next request "is not promised". Open: the
form, and whether the second is wanted after all.

**The form tried.** Both, chosen by `Harness::queues_messages` (the switch `queue`):

- *Kept in the log.* `Outside::say` for a session that is working or waiting records a
  `message/waiting` event (the message, and `via`) and returns. Unless the host says such
  messages are kept, it is refused as before.
- *`after`: it begins the next run.* When the run under way has ended, the driver that
  has it records the oldest message that waits as a `message`, caused by the event that
  kept it, and goes on: a second run, with a `run/end` of its own.
- *`steer`: it is said before the model's next request.* Between two steps, when every
  call the model asked for has its result, the message is recorded and the model reads it
  with those results. One run.
- *A stop begins nothing.* A run that was stopped leaves its messages waiting, and they
  are said when the session is next taken on (`Harness::take_on`).
- *It is rebuilt from the log,* as everything of a session is: the messages that wait are
  the `message/waiting` events no later `message` names as its cause. Another process
  finds them.

**Try it.** `tests/queue.rs`. By hand it needs something that reaches `Outside`, which the
terminal is not: turn on the page (`[extensions.page]`) and type there while a run is
under way ([T15](trials.md#t15-what-becomes-of-a-message-for-a-working-session)). The page
is told what the host does with such a message, and keeps its box open while the agent
works where one is kept; without the switch the box is shut then, as before. The terminal
says when a message was kept and again when it is said.

Tried that way against a model on this machine, with the page in a browser: with `after`
the model finished reading five files, answered, and then answered the message that had
waited, in a run of its own; with `steer` it answered both in one reply.

**What building it answered.**

- The decided form needs one topic and nothing else: no change to a store, to `message`,
  or to how a run is read. The design said a waiting message "cannot be a `message` event
  until its run begins", and that is exactly the shape that worked.
- "The host takes the run on" holds: nothing but the driver ever says a waiting message,
  so a front end still only records.

**What it found.**

1. *Steering could not be built as an extension's step,* which is where the design leaves
   it. An `Operation` is handed the session, which does not show what waits, and its effects
   can add a message but cannot mark one as said. It is in the loop's crate here. For an
   extension to build it, a step has to be able to read the queue and take from it.
2. *A steered message begins "the current turn" again.* The turn is counted from the last
   thing a person said, so the model's turns and what it has written are counted from the
   steering message: a run that is steered now and then never reaches `max_turns`. The
   same is true of every message a step records as the person's (`nudges`, X17), and is
   one more reason for a message to say who sent it.
3. *A stop and a queue pull opposite ways.* Someone who types "not that" and then stops
   the run wants the message to be next. It waits instead, until the session is taken on,
   and a prompt typed meanwhile runs first: the order is turned round. Stopping could
   begin the next run itself, or drop what waits; neither is obviously right.
4. *The next run inherits the clock.* The same driver takes it, and a run's time is counted
   from when the driver took the session on, so a queued run has what its predecessor left
   of `max_seconds`.
5. *The terminal has a queue of its own, outside the log.* What is typed during a run is
   read only when a gate asks, so it sits in the terminal's buffer and becomes the next
   prompt. It works, it is not recorded until then, and it is lost if the process ends.
   Only the page reaches the log's queue today.
6. *Only a person's message waits.* A plugin that sends a session a message, and its
   source, are decided and not built, so `message/waiting` has one source.
7. *A session that waits for an answer takes the message too,* and it is said when that run
   has ended. Somebody who meant the message as the answer to the question gets neither.

*Built since (6 December 2026).* What the decision below asked of the queue itself: the
command keeps such a message with no switch (`queue = "steer"` is what is left of it), and
`run` keeps its prompt for a session whose run waits; a steered message carries the run's
turn on, as does any message a step records as the person's (`Session::turn`); taking a
session on after a stop begins nothing. Building it found a race this prototype had: a
message kept while the run was ending, after the driver last looked and before it let the
session go, was taken on by nobody. The driver now looks again once nothing is being
recorded. Still to build: the part an extension steers with, and the interrupt.

*Decided since (6 December 2026).* The form the comparison of 4 December pointed to
([G24](open-questions.md#g24-what-form-does-the-queue-take)): a message waits for the run to
end by default; a step takes what waits at a place of the loop after a step's tool results
and before the next request, beside the shapers, which answers (1); a steered message is the
same run going on and the turn's counts carry on, against (2); `corduroy run` for a busy
session keeps its prompt; and the interrupt comes after. What a stop does to what waits (3)
was decided on 1 December: it stays waiting and begins nothing.

**Still to decide.** Whether steering is in, and if so as what an extension builds (1).
What a stop does to what waits (3). The topic's name and the `message`'s `cause`. Whether
`Harness::run_in` on a busy session queues as well, in place of failing.

## X15. A tool's input held to its schema

*For:* [B25](open-questions.md#b25-whose-job-is-a-tools-input), and line 7 of
[What is missing](#what-is-missing). B25's direction: say it is the tool's, or have the
loop refuse an input that does not fit the schema before the gates are asked. As it stands
it is the tool's. This is the other answer.

*Decided since (2 December 2026).* It is the tool's: the harness holds no input to a
schema on a tool's behalf ([What it is for](design.md#what-it-is-for)). An extension that
does so for a model that needs it is one an agent file may turn on, which is what this is.
So the loop is as decided, and what is left is this extension's own standing: a kind of
the standard set under a name of its own, or taken out.

**The form tried.** An extension (`x-tool-input`, the switch `tool_input`) that registers
one `Operation`, tried ahead of the gates. A pending call whose input does not fit its
tool's `input_schema` is answered as failed, with a result that begins `invalid input:`
and names the parameter and what it was: ``` `amount` must be integer, and is the text
"a lot" ```. The tool is not run, the gates are not asked, and the model reads the result
as any other failure.

The check reads the part of JSON Schema the shipped tools use: `type`, `required`,
`properties`, `additionalProperties: false`, `items`, `enum`, `anyOf`, `oneOf`, `allOf`.
A keyword it does not know is not held against an input.

**Try it.** `crates/corduroy-experimental/tests/experimental.rs`, or `tool_input`
([T10](trials.md#t10-whose-job-is-a-tools-input)).

**What building it answered.**

- It is an extension, and needed nothing of the core or the loop: an operation runs
  before the gates already, and reads each tool's schema from `Tools`.
- A person is no longer asked about a call that could never have run.
- A call nobody registered a tool for is left to the tools step, which says so.

**What it found.**

1. *Each tool already says it its own way.* `pi-tools` reads its input with a typed
   decoder and answers `invalid input: invalid type: string "5", expected usize`, with the
   line and column of the input. That is correct and written for a programmer. What the check adds is one wording for
   every tool, in words chosen for a model. Whether that is worth a second check is the
   question a small model answers.
2. *A schema is a promise the tool may not keep.* `edit` says only `path` is required, and
   then needs `edits`, or `oldText` with `newText`. An input that fits the schema is still
   refused by the tool. The check cannot know more than the schema says.
3. *Refusing is not repairing.* A small model sends `"5"` for 5 and `"true"` for true. The
   check could mend those and run the call, and that was left out on purpose: the harness
   would then run a call the model did not write, and the record would hold one input and
   the tool another. If mending is wanted it is a gate's rewrite or the tool's leniency.
4. *It costs a parse of every schema at every step,* while calls are pending. Small, and
   it could be kept by the tools' hash.
5. *An MCP server's tools are checked too,* since they are tools like any other. Their
   schemas are the least trusted and the most varied, so that is where an unknown keyword
   will first be met.
6. *A small model on this machine could not be made to send a wrong input.* Asked outright
   to pass `limit` as the text "two", it sent the number 2, with the switch and without,
   and said it had sent the text. Whether that is the model or its server holding a call
   to the schema was not looked into. Either way the check had nothing to do there: the
   inputs it is for have to be found first, and a hosted model or an MCP server is where
   to look.

**Still to decide.** Whose job it is. If the loop's, whether it is this extension, on in
the default agent, or the harness's own. What subset of JSON Schema is read, since a
keyword read later refuses calls that pass today.

## X16. Two shapers to turn on

*For:* [G19](open-questions.md#g19-who-decides-what-the-model-sees), on the registry
[X2](#x2-shaping-a-request) built, which nothing a person could turn on had used. Both are
for a model that holds little.

**The form tried.**

- *Old results as stubs* (`x-trim-results`, the switch `trim_results = N`). The results of
  the last N steps at least are sent whole. An older result longer than 240 bytes is sent
  as its first line and a note of how many bytes were left out and that the tool can be
  called again. The line between old and new moves N steps at a time and not at every
  step, so between N and 2N−1 steps are whole, and what a request begins with is the same
  for N requests running.
- *Tools in a sentence* (`x-short-tools`, the switch `tool_descriptions = "short"`). Each
  tool is described by the first sentence of its description. Parameters are untouched.

Neither changes the record: the log holds each result whole and each description as its
tool gave it, and the `model/request` of a request one of them changed names it under
`shaped`.

**Try it.** `crates/corduroy-experimental/tests/experimental.rs`, or the two switches
([T11](trials.md#t11-are-old-tool-results-worth-their-room),
[T12](trials.md#t12-how-much-does-a-model-need-to-be-told-about-a-tool)).

**What building it answered.**

- A shaper worth having is a dozen lines, and X2's trait was enough for both.
- The record already says what it should: `tools_hash` names the declarations as they were
  sent, so the short ones are in a `model/shown` of their own, and a review can read what
  the model was told about each tool.

**What it found.**

1. *A shaper that changes what was already sent undoes the cache.* A line that moved at
   every step would make every request differ from the last somewhere near its start, and
   a provider's prompt cache (and a local server's, which is most of its speed on a CPU)
   would read the conversation again each time. So the line moves a block at a time, and
   the cost was measured where it does move, on a model served on four cores: that request
   read 4799 tokens in place of 6499, and only 1144 of them from the server's cache in
   place of 5939. A quarter of the room saved, and three and a half thousand tokens read
   over again. Where the limit is the context that is a good trade, and where it is time
   it is a bad one. What a shaper is owed is then not only the request: it is some notion
   of "what you sent before", which the trait does not carry.
2. *A stub's first line is rarely what mattered.* For `read` it is the first line of the
   file; for `bash` the first line of a build's output, where the error is the last.
   The tool already says which part of a long result is worth keeping (`Keep`: head, tail,
   ends), and the shaper is not handed the tool that made a result, only the result.
3. *It is handed the conversation as the model sees it, without ids.* It cannot tell which
   event a message came from, so the record cannot say which results were stubbed, only
   that some were. That is X2's first finding, met again by the first real use.
4. *Tool calls are as large as results.* A `write` of a whole file is in the model's own
   message, and stays there in full. Trimming what the model said is a different thing
   from trimming what a tool said, and was left alone.
5. *This and compaction now do one job twice.* Compaction summarises the start of the
   conversation once a request passes a share of the context; trimming keeps that from
   happening for longer. They do not know of each other: compaction goes by the tokens of
   the last request, which trimming has already made smaller, so it comes later. Which
   one a small model is better served by is for use to say.
6. *A sentence is too little for some tools.* `edit`'s description says how its two forms
   of input differ, in its second sentence. Whether a model finds that out from the
   parameters alone is exactly what the switch is for.
7. *And it saves less than was thought.* A first request of 1166 tokens became 996 with
   the seven tools of the lean agent, and 1889 became 1603 with the seventeen of the whole
   one: about a seventh. Most of what a tool costs in a request is its parameters and
   their own descriptions, which this leaves alone.
8. *A step is not a call.* "The last N steps" was meant as "the last few results". A model
   that asks for ten files at once puts ten results in one step, so `trim_results = 2`
   kept twenty whole. The count wants to be of results, or of bytes.

**Still to decide.** What X2 lists, and with it: whether a shaper is told what it sent
before (1), and handed the tool that made each result (2).

## X17. Going on after an answer that was cut off

*For:* [G10](open-questions.md#g10-why-did-the-model-stop-and-why-did-it-fail). A run whose
answer was cut off ends as `cut-off`; what to do then "is policy, for a step of the loop
an extension adds". This is that step.

**The form tried.** An extension (`x-go-on`, the switch `go_on = N`) with one `Operation`:
when the model's last reply was cut off at the most it may write and asks for no tool, it
is answered with a request to go on from where it stopped, N times in a row at most. After
that the run ends as cut off, as it would have.

**Try it.** `crates/corduroy-experimental/tests/experimental.rs`, or `go_on` with a small
`max_tokens` on the provider's entry
([T13](trials.md#t13-should-a-cut-off-answer-be-asked-to-go-on)).

**What building it answered.**

- `Session::stopped` is enough to write the policy: the step needed nothing new.
- It is twenty lines, which is the point of G10's "the loop acts on none of it".

**What it found.**

1. *The answer is then in pieces.* The run ends as finished, and its answer is the last
   piece: `Status::Finished` and what the terminal prints last hold the tail. The whole is
   in the conversation, in two or three messages with a request to go on between them.
   Something that reads "the answer" of a run reads less than was written.
2. *The request to go on is recorded as the person's.* As with `nudges`: same source, same
   role. That a step's message says who sent it is decided
   ([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks))
   and not built, and this is one more thing waiting on it.
3. *And so it begins the turn again* ([X14](#x14-a-message-for-a-session-that-is-working),
   finding 2): the model's turns and its output are counted from the request to go on, so
   a run's `max_output_tokens` is not what stops a model that is cut off again and again.
   The step's own count does.
4. *A cut-off tool call is not this step's.* A reply cut off in the middle of a call's
   arguments arrives as a call with broken input, or as none. The step leaves a reply that
   asks for a tool alone.
5. *Thinking is where a small model is cut off.* A model that spends its whole answer
   thinking has written nothing to go on from; asked to go on, it thinks again. Seen with
   a model on this machine held to 120 tokens an answer: three replies of thinking and not
   a word of the list it was asked for, and the run ended as cut off, two requests later
   than it would have. The count is why this does not loop.
6. *Where there is an answer to go on from, the pieces join.* The same model held to 330
   tokens wrote a list of twelve in four replies, each picking up at the item the last
   broke off in, and the run ended as finished.
7. *The terminal tells the person to do what the step is doing.* Each cut-off reply still
   prints "say "go on" for the rest", while the step says it for them. What is shown for a
   reply goes by the reply, and nothing tells the terminal that a step will act on it.

**Still to decide.** Whether this is `nudges`' third nudge, on wherever `nudges` is. What
"the answer" of a run is when it came in pieces (1).

## X18. A second model when the first cannot answer

*For:* [G21](open-questions.md#g21-who-retries-and-who-falls-back), and line 8 of
[What is missing](#what-is-missing). G21 asks whether falling back to another model is the
provider's or the loop's. X10 wrote one as a provider and found that the record then names
the wrong model.

*Decided since (2 December 2026).* It is a provider's, never the loop's, and only where
the agent file names the model to fall back to ([What the record promises](design.md#what-the-record-promises)),
which is the form tried here. Its two findings are still to mend, and the key is still a
switch.

**The form tried.** Two parts.

- *A reply may name the model that wrote it:* `ModelReply::answered_by`, an addition to
  the core. The loop records that model in the `usage` event, and the one asked where the
  reply names none. This part is built to stay; its name is not promised.
- *A provider made of two* (`x-fallback`, the switch `fallback = "<provider>/<model>"`).
  It asks the loop's provider. If that fails for anything but a request too large for the
  model, it tells the harness (a `model/retry` whose `by` names it) and asks the second
  provider for the model named, and the reply says `<provider>/<model>` answered. Both
  providers are looked up by name at every request, as the loop looks its own up.

**Try it.** `crates/corduroy-experimental/tests/experimental.rs`, or `fallback`
([T14](trials.md#t14-who-falls-back-to-another-model)): a model on this machine first and
a hosted one behind it, then stop the local server.

**What building it answered.**

- The record is right now: the retry says who turned to another model and why, and the
  answer is put down to the model that wrote it.
- A provider is enough to build it. The loop did not change.
- Telling it as a retry is what keeps the preview right: whoever watches is told that the
  answer starts over, and what the first model had written is not taken for the second's.

**What it found.**

1. *It breaks "a request is made again by one layer".* The provider beneath has retried
   and given up, and this asks again, elsewhere. It is told (`model/retry`), so the rule's
   second half holds. The first half needs a clause for "another model".
2. *The session's limits are the first model's.* What a result may add, when compaction is
   due and how much an answer may take are worked out from the model the session names.
   The second may hold a quarter of that, and is then sent a request it cannot read, by a
   fallback that was meant to help.
3. *An add-on's model call does not fall back.* `llm` asks the `Models` registry by
   `<provider>/<model>`, and the fallback was in `Providers` under a name of its own.
   *Since:* there is one registry, so an add-on granted `<fallback>/<model>` asks it.
4. *The loop's provider is then a name nobody wrote.* The agent file says `main`, and the
   record says `main+fallback` asked. `corduroy check` shows it among the providers.
5. *Which failures should fall back is a guess.* A bad key falls back as an unreachable
   server does, which hides the bad key until someone reads the log.

**Still to decide.** Whether falling back is a provider's, the loop's, or nobody's. If
anybody's: for which kinds of failure, and what the session's limits are held against (2).
The name `answered_by`.

## X19. Prototypes switched on from the agent file

*For:* [H3](open-questions.md#h3-what-of-the-harness-can-the-agent-file-set) (what of the
harness an agent file can set: the loop first) and
[G13](open-questions.md#g13-can-a-person-send-more-than-text) (a person sending more than
text), and for every prototype above that a person could not reach.

**The form tried.**

- *One table.* `[experimental]` in the agent file, a key to a prototype, read by
  `corduroy-cli` (`experimental`). A key sets something on the harness (`tool_seconds`,
  `queue`, `loop`), swaps a part of the `Standard` (`store`), or loads an extension kind
  whose name begins with `x-` (`tool_input`, `trim_results`, `tool_descriptions`, `go_on`,
  `fallback`). A key the table does not have is an error, as everywhere in the file.
- *One list.* `corduroy experiments` prints every switch with the question it is for,
  what it takes and what it does, and which are on. `corduroy check` and `report` say
  `trying` for each that is on, so a report handed over says which agent it was.
- *The loop by a key:* `loop = "<name>"`, checked when the agent is put together.
- *A picture by an option:* `corduroy run --attach box.png "what is this?"`, over
  `Harness::run_message_in`, a way to run a `Message`.
- *A branch by a command:* `corduroy sessions branch` ([X8](#x8-a-session-that-branches-from-another)).

**Try it.** `crates/corduroy-cli/tests/experimental.rs`; `corduroy experiments`.

**What building it answered.**

- An agent file can carry prototypes without promising them: the table is one key in the
  file's top level, and everything under it is marked.
- The extension kinds were enough to carry five of the nine. "What ships is a `Standard`"
  held: a command built for another machine can take a prototype's kind out, or bring its
  own under the same name.
- H3's first item is a line of code. A loop an extension registers can be chosen.

**What it found.**

1. *There is no loop to choose.* `loop` takes the name of a loop an extension brought, and
   no extension of the standard set brings one. The key works and has nothing to switch
   to until a second loop ships.
2. *A picture was dropped in silence.* The provider's library sends a picture only to a
   model it knows can see, and replaces it with a line of text for any other. What the
   agent file states a model takes was not passed on, so a model served on this machine
   never saw one. That is mended (the adapter now tells the library what the file
   states), and the lesson stands: a part the model is not sent should be said to the
   person, and today it is said to the model.
3. *Each store keeps a log of its own.* Turning `store` to `folder` begins an empty log
   beside the file, and turning it back finds the old one. Nothing moves a log from one
   store to another, and nothing says that a workspace has two.
4. *A switch is not recorded.* The log says what a run did and not which prototypes the
   agent had on. `corduroy report` prints it from the agent file as it is now, which may
   not be as it was. `process/start` is where it would go.
5. *The table mixes three kinds of thing,* and a person cannot tell which from the key: a
   setting of the harness, a part of the standard set, an extension. That is fine for
   trying and is the question H3 asks for good: which of these become keys of the file,
   and which stay a part of the `Standard`.
6. *`--attach` is for `run` alone.* In a conversation there is nowhere to say it, and the
   page has no way to send a file.

**Still to decide.** Everything H3 and G13 ask. Whether a table like this stays after 1.0
as the place where the next prototypes are tried. The names: `[experimental]`,
`corduroy experiments`, `--attach`, the `x-` kinds.

## X20. The agent driven over the Agent Client Protocol

*For:* [H16](open-questions.md#h16-what-does-a-program-that-drives-the-command-read-until-it-speaks-acp)
(what a program that drives the command reads) and
[P14](open-questions.md#p14-how-does-it-reach-people) (an editor that speaks the protocol
could drive it). Decided ([What the freeze waits on](design.md#what-the-freeze-waits-on)):
connected harnesses speak the Agent Client Protocol, and corduroy speaking it as the agent
is "a front end like any other". Open: whether that side is built before 1.0, and its
form. A second Claude Code session drove the command with nothing but its output, its exit
codes and the log ([Driven by another agent](driven-by-another-agent.md)); this is the
same thing done through the protocol.

**The form tried.**

- *A front end, and nothing else.* `corduroy_acp::agent` is an extension that registers a
  `Front`. It reads and writes JSON-RPC, a message to a line, by hand over `serde_json`,
  and speaks the protocol's first version. What the client does is recorded through
  `Outside`; the host drives. The command speaks no protocol.
- *A command that stays up.* `corduroy acp` loads that extension (the kind `x-acp-agent`),
  opens it on the process's standard input and output, and takes on whatever is recorded
  from outside until the client leaves. Whatever else the command says goes to standard
  error. It is the "mode that stays up" of
  [What an extension can reach](design.md#what-an-extension-can-reach), for one front end.
- *What the client asks for:*

  | The client | Here |
  | --- | --- |
  | `initialize` | version 1, and what this agent can do: take up a session, list them, take a picture and an embedded resource in a prompt |
  | `session/new` | a session named `acp-1`, `acp-2` and so on, whose `session/start` says `via` |
  | `session/load`, `session/resume`, `session/list` | a session the log holds is taken up; `load` tells the client everything said in it so far |
  | `session/prompt` | recorded as what the person says; answered when the run ends, with the protocol's reason for stopping and, beside it, the ending as the log has it |
  | `session/cancel` | the run is asked to stop, and the prompt is answered `cancelled` |

- *What the client is told:* what the model writes as it writes it (the live channel, as
  `agent_message_chunk` and `agent_thought_chunk`), each tool call as asked for, running
  and done (`tool/call`, `tool/start`, `tool/result`), a tool call of a session the
  client's session started under an id that names that session, and a gate's question as
  `session/request_permission`, whose answer is recorded as the person's.
- *What the loop gained for it,* each by adding: `Outside::start` (a person begins a
  session at a front end), `Outside::say_message` (what they say holds a picture),
  `Front::closed` (a front end that is one connection says when it has ended), and
  `Arrivals` (`Harness::arrivals`): the sessions something was recorded for from outside,
  which is all a host that stays up reads.

**Try it.** `crates/corduroy-acp/tests/agent.rs` (a client on a pipe, a scripted model);
`crates/corduroy-cli/tests/acp.rs` (the binary, the Pi tools and the approval gate);
[T17](trials.md#t17-driven-by-a-program-over-the-agent-client-protocol-or-read-from-its-output).
By hand, a line each:

```bash
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1}}' | corduroy acp
```

**What building it answered.**

- *H16.* A program that speaks the protocol reads none of what the first driver had to
  work out: the tools called, what a gate asked, how a run ended and why all arrive as
  messages, and the log's shape is no longer its business. No output format of the
  command's own was needed.
- *A front end is an extension, and the host drives,* held for a client that is a
  program. The front end runs no loop and holds no harness; the mode that stays up is
  forty lines over `Arrivals` and `take_on`.
- *Taking a session up again came with the record.* `session/load` is a read of the log,
  told as the protocol's updates. Nothing was kept for it.
- *A gate's ask is the protocol's request for permission,* one for one: the question
  waits in the log whoever is connected, and a client that takes the session up later is
  put the questions that waited.

**What it found.**

1. *An event is heard before the session's own account holds it.* A listener is told of a
   `gate/decision` when it is stored, and the journal takes it in after every listener
   has returned. A person at a page never answers in that moment; a program does, and its
   answer found nothing waiting and was dropped, with the run left waiting for good. The
   same held for a signal raised the moment its `tool/wait` was heard
   ([X21](#x21-another-harness-connected-as-a-plugin)). Mended in the loop: a journal
   says when it has caught up, and what reads or records from outside waits for that
   (`tests/outside.rs` answers at once, forty times). An answer that came quicker still
   met a second fault: the gates step had stopped the run, the loop then found nothing
   waiting, and took the run for one with nothing left to do, ending it as `yielded`
   with the call never run. A step that stops to wait now says so (`Next::Wait`, beside
   `Next::Stop`), and where the answer has come the run goes on.
2. *A workspace is the process's, and a session's directory is the protocol's.* Every
   `session/new` names a `cwd`. An agent here is one workspace, with its log and its
   grants, so a session for another directory is refused, with where this agent works and
   the command that starts one there. A client that works in three folders starts three
   agents, which is what "two agents are two workspaces" already says.
3. *MCP servers handed to a session have nowhere to go.* The protocol lets a client give
   each session its servers. Here a server is an entry of the agent file, started for the
   whole agent, and what a session is started with has five things and servers are none
   of them. They are accepted and not connected, which the answer and a `plugin/log` line
   say.
4. *The protocol asks whether a yes lasts, and an answer here cannot say.* A request for
   permission offers "always" beside "once". `Answer` is allow, or deny with a reason, so
   only the two that mean once are offered
   ([G6](open-questions.md#g6-what-can-a-person-answer-to-an-ask)).
5. *A tool says of itself only whether it reads.* The protocol has kinds (read, edit,
   delete, move, search, execute, think, fetch), by which a client draws an edit as a
   diff and a command as a terminal. A `ToolSpec` has `read_only`, so every call is told
   as `read` or `other`
   ([B26](open-questions.md#b26-how-are-tool-names-kept-apart),
   [E2](open-questions.md#e2-can-what-a-guest-returns-grow)).
6. *Eight endings and five reasons.* A run out of time is told as one out of requests,
   and one that had written all it may as one out of tokens; a failed run is an error.
   The ending as the log has it rides beside the reason, where a client that knows
   corduroy can read it.
7. *What was told as it was written cannot be taken back.* When a request is made again
   the live channel says so, and what was shown of its answer is void. The protocol has
   no word for that: the client keeps the text, and what follows is told as a new message.
8. *The client's files and terminals are not used.* The protocol lets an agent read and
   write through its client. The agent's tools here reach files through their grants, and
   a second way to a file would go around them, so none is taken. What an editor holds
   unsaved is therefore not seen.
9. *One run at a time.* The command takes on one session, then the next, so two prompts
   for two sessions run one after the other. How many the driver runs side by side is the
   setting [H3](open-questions.md#h3-what-of-the-harness-can-the-agent-file-set) says has
   nowhere to be written.
10. *A run an earlier process cut short has no word in the protocol.* A prompt for such a
    session is refused with why, and `session/cancel` ends the run so that it takes one.
    Nothing in the protocol finishes it, as `corduroy continue` does.
11. *The client leaving stops what it was waiting for.* A run it had prompted and not
    heard the end of is asked to stop; one that waits for an answer stays waiting, in the
    log. That is a choice, made so that nothing writes to nobody, and a durable run could
    as well be left to finish.
12. *A front end had to learn that it is one connection.* A page is always there to come
    back to. A pipe ends, and the host that stays up for it has to be told: `Front::closed`,
    which the host looks at whenever something is committed, so the front end records a
    line as it closes.
13. *How much a gate asks cannot be said for a session.* The protocol has modes a client
    switches a session between. Here that is the `approval` add-on's configuration, the
    same for every session, which is the third thing the first driver wanted to set for
    one run and could not (H3).
14. *A picture is promised before any model is known.* What a prompt may hold is said at
    `initialize`, for every session. Whether a model sees a picture is the model's, so
    the promise is made and the model is told what it was not shown, as in
    [X19](#x19-prototypes-switched-on-from-the-agent-file).

**Still to decide.** Whether corduroy as the protocol's agent is in 1.0 (H16, P14).
Whether the mode that stays up is a command of its own, with front ends turned on in the
agent file, or the one command that names its front end. The names: `acp`, `x-acp-agent`,
`acp-<n>`. What of 2 to 5 changes here, since each is corduroy's shape meeting the
protocol's: a session's directory and servers, an answer that lasts, a tool's kind.

## X21. Another harness connected as a plugin

*For:* the second of the four proofs
[the freeze waits on](design.md#what-the-freeze-waits-on), and
[B16](open-questions.md#b16-how-does-an-extension-emit-an-event-for-a-session). Decided:
the proof is an extension that is the Agent Client Protocol's client, to an agent it
starts through `Kernel::spawn`; it has to show a task handed over and its result received
through a wait that survives a restart, the other side's progress seen here as events, a
stop here reaching the other side, and a message the other side sends unasked getting in.
Open: everything about its form, and what it cannot do.

**The form tried.**

- *An extension,* `corduroy_acp::connected` (the kind `x-acp-client`), turned on with a
  table of the agent file for each harness:

  ```toml
  [experimental.harnesses.other]
  command = "corduroy"
  args = ["--workspace", "/other/work", "acp"]
  cwd = "/other/work"          # the directory its sessions are for; {workspace} unless said
  permissions = "gated"        # or "allowed"
  ```

  It is started through a kernel (`shell` unless `kernel` names another) when a task is
  first handed to it, and not when the agent is put together.
- *One tool,* `<name>__prompt`, with a `prompt` and, to go on in an earlier conversation,
  the other side's `session`. The call says its result comes with the signal
  `harness-<name>/<call id>` and returns. Once that wait is in the log, the task is
  handed over (`session/new`, `session/prompt`); the other side's answer is raised as the
  signal (`Outside::signal`), and the run goes on with it as the call's result.
- *Its progress as events* of the session the task is for, under the plugin's own source:
  `connected/start`, `connected/update` (a tool call of the other side's, a change to
  one, and what it wrote, joined), `connected/permission` and `connected/end`
  ([Events](reference/events.md#a-connected-harness)).
- *A stop* is heard as `run/stop`, and passed on as `session/cancel`.
- *What it asks permission for* is put to the gates here at a decision point the
  extension declares, `connected/permission`, with the tool call as the other side
  describes it. A gate's allow is a yes, once; a deny, an ask nobody answers and no gate
  at all are a no. `permissions = "allowed"` registers a gate of the extension's own that
  says yes for that harness, which a stricter gate still overrules.
- *One thread,* the connection's own, owns the process and every task and does everything
  that is recorded. It is told what to do through a channel, by the tool call, by two
  listeners and by the thread that reads the other side.
- *What the core and the loop gained for it,* each by adding: `Emitter`
  (`Context::emitter`), an extension's events bound to its name, for the session a
  thread serves or one it is told; `Outside::signal` and `Outside::waits`.

**Try it.** `crates/corduroy-acp/tests/connected.rs`, in which the other side is another
corduroy, started in the same process behind pipes by a kernel of the test's;
`crates/corduroy-cli/tests/acp.rs`, in which one `corduroy` binary hands a task to another
through the shell kernel;
[T18](trials.md#t18-a-task-handed-to-another-harness).

**What building it answered.**

- *The proof's own question: yes.* A long-lived connection exchanging messages fits over
  a core whose every trait is called and waited for, and no trait changed for it. The
  tool call returns at once, having said it waits; the connection lives on a thread of
  the extension's; what arrives is recorded, and the host takes the run on. Of the four
  things, three are shown whole and one in part:

  | To show | Shown by |
  | --- | --- |
  | A task handed over, its result through a wait | `a_task_is_handed_over_and_its_answer_comes_back_through_a_wait`; the wait across a restart only as far as finding 2 says |
  | Progress seen here as events | the same test: the other side's tool call and answer are events of this side's session |
  | A stop here reaching the other side | `a_stop_here_reaches_the_other_side`: the other side records its run as stopped |
  | A message sent unasked getting in | the two tests of what it asks permission for: the gates here decide |

- *`Kernel::spawn` was enough to start it,* as it is for an MCP server: the other side
  runs under whatever the kernel does to what it starts.
- *B16: the emitter's two methods were what was used, and only one of them.* Everything
  the extension records is recorded on the connection's thread, which serves nothing, so
  every event names its session (`emit_for`). Taking the session from what the thread
  serves (`emit`) was never the case here.
- *An extension declares a decision point and asks at it* with what `Gates` already
  offers. A gate of the extension's own, registered beside it, is a default that the
  strictest verdict still overrules.
- *The command stays with a run that waits for a signal,* as decided: `run`, `continue`
  and the conversation wait for what a plugin of the agent will bring, and Ctrl-C then
  leaves the run waiting in the log.

**What it found.**

1. *A signal can overtake its wait, and the loop lost the run.* Two faults, both mended.
   A signal raised the moment `tool/wait` was heard found nothing waiting, because the
   journal had not taken the wait in (finding 1 of
   [X20](#x20-the-agent-driven-over-the-agent-client-protocol)). And one that came between
   the step that found the run waiting and the report of how it stood left a run that
   neither waited nor had ended, told as `yielded`, which nobody took on. The first shows
   whenever the other side cannot be started, which is the commonest mistake there is.
   What is decided and still not built is the wider thing: a signal that arrives before
   its wait is *recorded* is kept. The extension hands the task over only once it has
   heard the wait, so that none can.
2. *The wait survives a restart; the other side does not.* A kernel starts it as a child
   of this process, and it ends with it. A later process finds the wait in the log and
   answers it with word that the other side was lost, and the model goes on from there
   (tested). Taking the other side's *work* up again would need two things this form
   lacks: an other side that outlives this process, which a kernel's child does not, and
   a way to attach to a run under way, which the protocol's `session/load` is not (it
   gives a conversation back). So the first of the four is shown for the wait and not for
   the work, and what the proof asks there has to be said more exactly.
3. *Nothing tells an extension that runs are about to be driven.* The waits an earlier
   process left have to be answered before the host goes on, and not when the agent is
   merely looked at. The only such moment is a front end's opening, so the extension
   registers a `Front` that is none, and `corduroy check` lists it among the front ends.
4. *By default the other side is refused what it asks for.* No gate of the default agent
   guards the new point, and no opinion is taken as a no: the other side asked for a
   person's word, and nothing here gives one unasked. An ask at this point reaches a
   person only in the form that lost
   ([X9](#x9-an-ask-that-reaches-a-person-anywhere)), and no front end shows one
   ([C15](open-questions.md#c15-can-a-person-answer-an-ask-at-add-onload)).
5. *A decision point belongs to one plugin.* Two connected harnesses ask at the same
   point. The first to load declares it, and unloading that one takes the point from the
   other, whose requests are then refused as asked at a point nobody declared.
6. *Its session's grants do not reach the other side.* The design has work handed to
   another harness act "within the session it acts for". Nothing narrows it here: the
   other side has what the kernel gave it, which for the plain shell is everything this
   person has. The first proof, a confined kernel, is what would hold it.
7. *What the other side says beside the protocol is lost.* A `Process` has no error
   stream ([B6](open-questions.md#b6-what-does-a-cell-return-and-what-can-a-spawned-process-be-given)),
   and the shell kernel sends it nowhere. A harness that cannot start says why there, and
   this side learns only that its process ended.
8. *The directory is said twice, and the other side may refuse it.* Once to start the
   other harness where it works, and once for each session. Another corduroy takes a
   session only for its own workspace (finding 2 of X20), so both have to agree.
9. *A result a signal brings is text, and is never a failure.* The payload of a signal is
   a string, and the `tool/result` it becomes says `ok`. A task the other side did not
   do is told to the model in words, as a result that succeeded.
10. *What it writes, as it writes it, has nowhere to go.* The live channel is the loop's
    own, for the loop's model. The other side's words are recorded joined, at its next
    tool call or its end.
11. *Its topics are its own, and nothing says so.* `connected/…` is a prefix the extension
    chose ([C8](open-questions.md#c8-who-may-emit-which-topics)); the check that holds the
    events reference to the code had to be told of it by hand.
12. *Nothing bounds a task.* The other side may work for as long as a run here may wait,
    which is for ever. Its start and its sessions are bounded; its work ends when it
    ends, or when a person stops the run.
13. *What it used is not counted.* The tokens the other side spent are in its own log. A
    run's total "over everything a run started" is to be a reader's sum
    ([G17](open-questions.md#g17-where-is-usage-added-up)), and a reader of this log has
    nothing to add.
14. *The model carries the conversation.* Each task is a new session over there unless
    the model passes the session an earlier answer named. Whether a connected harness
    should be one conversation for a session here is not said anywhere.

**Tried with OpenCode.** OpenCode 1.19.6 (`opencode acp`) was connected by an entry alone,
with nothing changed here for it, and its model a scripted one on loopback:

```toml
[experimental.harnesses.opencode]
command = "opencode"
args = ["acp", "--cwd", "/the/work"]
cwd = "/the/work"
```

A task was handed over and its answer came back as the call's result. Its tool calls were
events of the session here. What it asked permission for (a file written and a command
run, with `"permission": { "edit": "ask", "bash": "ask" }` in its own configuration) was
refused under `gated` and done under `allowed`. A stop here reached it: it answered
`cancelled` 30 ms after the `run/stop`, and the command it was running had ended. So the
three parts of the proof shown between two corduroys hold for a harness of another make.
It showed four things another corduroy had not:

15. *Refused, it ends its turn without a word.* Its turn ended as `end_turn` with nothing
    written, and the call's result here was an empty answer that had "finished": the
    model here could not know that nothing was done. Mended: the last line of the result
    names what the other side was refused here and why, three at most and the rest
    counted.
16. *What it asks permission for is named by what it touches.* The request's title was the
    file's path, or the command, and the tool's name was nowhere in it;
    `connected/permission` records that title as `tool`. A gate here can go by the `kind`
    (`edit`, `execute`) and the input, and not by a tool's name.
17. *It asks for what this side said it does not offer.* Told at `initialize` that this
    side gives it no files, it still asked this side to write the file
    (`fs/write_text_file`), having written it itself. It was told there is no such method
    here, said so on its error stream (finding 7), and went on.
18. *Which model does the work is its own affair, and the log here does not say.* Its
    answer to `session/new` names the model it will ask, which its own configuration
    chose, among every model it knows. Left to itself it asks a hosted model of its
    maker's.

Not tried with it: a real model, a second task in a session of its it had answered in, and
a wait across a restart.

**Still to decide.** Whether this is the proof, given finding 2, or what the first of the
four has to mean. Of the harnesses the design names to connect first (Claude Code, Codex,
OpenCode, Pi and Hermes), OpenCode was tried, with a scripted model; the others were not.
The names: the tool
(`<name>__prompt`) and its input, the point and its request, the four topics, the keys of
an entry and `permissions`. Whether a harness is connected at start, to be found broken
early, or at first use, as here.

**Seen once, not yet looked into** (1 December 2026). One of its tests,
`a_harness_connected_as_allowed_is_given_what_it_asks_for_by_a_gate_of_its_own`
(`crates/corduroy-acp/tests/connected.rs`), failed once in CI with "nothing was decided":
the run here had ended and no `connected/permission` was in the record. It passed on the
commits before and after, and eighty runs on another machine did not show it again, half
of them with the processors kept busy. The guess, unconfirmed, is that a run can end
before the worker thread has recorded what was decided.

## X22. An agent written for a model `init` is told of

*For:* [H18](open-questions.md#h18-how-does-another-agent-set-corduroy-up-for-a-person).
Open: what `init` should take. An agent that set corduroy up from the command alone had to
write the default agent and then change the provider's entry and the model's name by
hand, in seven places, with `doctor` unable to catch one it missed.

**The form tried.**

```bash
corduroy init --url http://127.0.0.1:8080/v1 --model lfm3-1.7b
```

- *Four things said,* which is what whoever sets it up already knows: where the model is
  served (`--url`, the provider's `base_url`), what it is called there (`--model`), which
  API it speaks (`--kind`, one of the five promised kinds, `openai-compatible` unless
  said) and where its key comes from (`--key-env VAR`, or `--key keyring`; neither, and
  it is asked without one).
- *The default agent, with that model everywhere a model is named:* the loop's, and each
  add-on that asks one, in its configuration and its grant. No reviewer of another
  vendor, and no secret but the one said.
- *Refused before a file is written:* a kind that is none, half of it, a vendor's word
  beside it, and a value that would not stay inside the quotes it is written in.

**Try it.** `a_model_init_is_told_of_…` in `crates/corduroy-cli/src/agent.rs` and
`command/init.rs`; then `corduroy check` and `corduroy doctor`.

**What building it answered.**

- One command writes an agent that `check` loads, with nothing left to change by hand.
  The template already had the model's name as one substitution; what was missing was a
  way to say it.
- A credential's source is still written in the agent file, and only what the person
  said: `init` reads no variable to choose here.

**What it found.**

1. *The file still names its model seven times.* `init` now writes them alike, and
   changing the model afterwards is the same seven edits. What H18 asks underneath is
   whether an add-on names a model at all or says "the agent's".
2. *`doctor` still cannot tell a wrong name from a right one* where a server answers to
   any name. A wrong `--model` writes an agent that looks well.
3. *The key has one name, `main`.* An item of the keyring is shared by every agent that
   names it ([T4](trials.md#t4-is-a-secrets-name-the-right-name-for-its-item)), so two
   agents set up this way for two servers share one item unless one is renamed.
4. *Every add-on is still written,* each asking the one model. A small model served on
   this machine wants fewer (`examples/local-model-lean/`), and `init` has no way to say
   so.
5. *Reading what another harness has set up was not tried.* That half of H18 (the models
   and keys a person has configured elsewhere) is untouched.

**Still to decide.** Everything H18 asks. The options' names, and whether a vendor's word
and these belong to one command.

## X23. The process that holds the log is named

*For:* [H17](open-questions.md#h17-what-reaches-a-run-that-another-process-drives). Open:
what reaches a run that another process is working on. The direction: keep the signal as
the way, record which process holds the log so that the refusal can name it, and treat
SIGTERM as SIGINT.

**The form tried.** The second of the three. A `process/start` holds `pid`, the id of the
process that opened the log (`ProcessInfo::pid`), and a process that is refused the log
says which process last opened it:

```
log …/.corduroy/log.jsonl: another process holds it, and a log has one writer at a time
(the process that last opened it is 4242)
```

**Try it.** `the_log_is_read_while_another_corduroy_holds_it` in
`crates/corduroy-cli/tests/cli.rs`.

**What building it answered.** A program that knows only the workspace can now find the
process to signal, from the refusal or from the log, which it reads alongside.

**What it found.**

1. *The log names the last process to open it, not the one that holds it.* They are the
   same whenever someone is refused, since whoever holds the log wrote that line on
   opening it. Read at any other time, the id is of a process that may be long gone, and
   may by then be another program's.
2. *Not on Windows,* where the log cannot be read while it is held: the refusal there
   names nobody.
3. *An id means something on one machine.* A workspace on a shared disk has a log whose
   last opener is a process somewhere else.
4. *SIGTERM was not tried.* It still ends the command with no stop recorded, and the run
   is left unfinished.

**Still to decide.** Everything H17 asks; whether the id belongs in the log at all, or
beside it.

## X25. The page's reads as JSON, for another front end

*For:* [P14](open-questions.md#p14-how-does-it-reach-people). [How people meet
it](design.md#how-people-meet-it) decides the page comes first because it travels: a
desktop shell, and later a phone. What does a front end that is not the page need, and how
much of what the terminal does can a page do without it? This is the page made to show
what only the terminal showed, read-only, and what it reads served as JSON for any other
program, to find out.

**The form tried.** Five reads under the page's address, besides the scripts the page
already loaded and the three posts it already made ([The page's address](reference/page.md)):

- `agent.json`: the registries as they stand, read by name (tools with their specs,
  decision points with their descriptions, gates, providers, models, kernels, services,
  loop steps, loops, shapers, front ends). The extension injects the registries; it
  renders no prompt part and asks no model.
- `events.json?after=&limit=`: the log in pages, by id.
- `asks.json`: `Outside::asks`, the questions that wait.
- `live.json`: what each session's model is writing, from one `Outside::watch` the page
  holds from its opening, kept per session until the answer is in the log.
- `index.json`: what `index.js` says.

The page uses them for three new things: what the agent has now (`corduroy check`), a run's
time along a bar for each wait (`corduroy report`), and the model's answer as it is
written. And from the log alone, so in the `viewer`'s copy too: the system prompt and tool
declarations each request carried (`model/shown`), and a filter of the log by topic.

The page reads what the agent has and what a model is writing as scripts of its own
(`agent.js`, `live.js`), as it reads the log, so it shows all of this whatever the switch
says. The JSON is what the switch adds: `page_json = true` in the agent file's
`[experimental]` table, with which `corduroy_experimental::page_json` builds the page
in place of the standard kind (`corduroy_page::Config::json`). Off, the five files are not
there. The page's own entry in the agent file gains no key. Nothing in the log or the
add-on world changes.

**Try it.** [T21](trials.md#t21-the-pages-reads-as-json-for-another-front-end). Turn the
page and the switch on and read it from another program:
`curl -s http://127.0.0.1:<port>/<token>/agent.json`. The tests are
`a_front_end_that_is_not_a_browser_reads_the_log_as_json` and the four after it in
`crates/corduroy-page/tests/page.rs`, each of which reads the page as a program that is
not a browser does, and `the_page_serves_its_reads_as_json_only_where_the_switch_says` in
`crates/corduroy-cli/tests/cli.rs`, which runs the command with the switch and without.

**What building it answered.**

- *A switch reaches an extension's settings without a key of its own.* The table swaps
  the `page` kind of the `Standard`, as `store` swaps the log, so no key is added to the
  page's entry for a prototype to hold.
- *The handle an extension has is enough to show.* Every read here comes from what any
  extension is handed: the event stream, `Outside`, and the registries by name. Neither
  the core nor the loop changed, and the page needs no dependency it did not have.
- *What the model was shown needs no new read.* `model/shown` already holds each system
  prompt and set of tool declarations once, by hash, and `model/request` names the ones it
  carried. Rendering the prompt afresh would call into add-ons from a connection's thread,
  and say what the next request would carry, not what one did.
- *The terminal's `report` is a projection a page can make.* Every wait is two events
  apart, so the timings are worked out in the page from the log as `report.rs` does.
- *A program that is not a browser gets in as the page does.* It sends the token in the
  path and `Origin` as the page's own; nothing else is needed, and the tests do it.

**What it found.**

1. *Each front end projects the log itself.* The terminal (`terminal.rs`), `report`
   (`report.rs`), the protocol's agent (`corduroy-acp`'s `updates`) and the page
   (`app.js`'s `derive`) each turn events into sessions, runs, calls and waits, in their
   own code and language. The harness has one projection, the conversation
   (`src/session.rs`), and none of what a person looks at. A desktop or phone client would
   write a fifth. A projection the harness keeps and a front end reads (`runs.json`, say)
   would be one; it is not built here.
2. *Nothing is pushed.* The page asks for the index every second and for `live.json`
   every half second while a model writes, one connection each. For a phone that is the
   battery. The parts for a push are there (`Watch::wait`, `EventStream`'s listeners), and
   a long poll or a stream of server-sent events would use them; neither is built, since
   the server writes a response whole and closes.
3. *Nothing beyond this machine reaches it.* It listens on `127.0.0.1` and refuses a
   `Host` that is not its own address, which is what keeps a page elsewhere out. A phone
   needs another address, a secure connection, and a token that is not in a path a
   browser keeps in its history. Until then a phone reaches it through a tunnel the person
   sets up (`ssh -L`), and that is not tried.
4. *What a front end cannot see is the agent file's.* Which provider the loop asks (until
   its first request names it), the switches, how each secret stands and which plugins
   did not start (save as `plugin/failed` events) are the command's, read from the file,
   and no plugin is handed them. `check`, `secrets`, `experiments` and `doctor` stay
   terminal-only for that reason, not for want of a page.
5. *The reads are from memory.* `events.json` answers from what the stream holds, as the
   page's scripts did: a store that kept part of the log back would serve less without
   saying so ([What is missing](#what-is-missing), 2).
6. *A preview has to be told apart from an answer by the request it answers.* Pieces
   carry a session and nothing else, so the page notes the `model/request` they follow
   and drops what it kept once the answer, or the run's end, is in the log. A `Shown`
   that named its request would make that exact.

**Still a person's to decide.** Whether the JSON becomes something promised, which would
make it a wire format (design says none freezes with 1.0); whether writes beyond the three
posts belong on the page at all (continuing or stopping an unfinished run, removing a
session, branching one); and whether the projection of finding 1 is the harness's.
## X26. Packages the agent writes

*For:* [I6](open-questions.md#i6-what-does-the-agent-extends-itself-need-at-10), with
[E16](open-questions.md#e16-are-loads-by-an-add-on-durable),
[P10](open-questions.md#p10-who-writes-add-ons-people-or-the-agent) and the manifest's
name in [H7](open-questions.md#h7-which-names-are-still-to-choose). Decided and not built
([How people meet it](design.md#how-people-meet-it)): an add-on ships as a package, a
folder with a manifest and a component or a script; what it wants is a request; the
person's yes is kept for the grants and not the code; an approved package comes back at
start. Left open: the manifest's name and keys, how a load asks and is answered, and what
the agent is given to build one. This is all of that in one form, so that the agent
extending itself can be tried end to end before any of it is decided.

**The form tried.** An extension of the standard set, `x-packages`, switched on with
`packages = true` in the `[experimental]` table. Nothing in the core, the loop, the add-on
host or the world changed.

- *A package* is a folder in `{data}/packages/<name>/`, named by the folder, holding a
  manifest and the code it names:

  ```toml
  # .corduroy/packages/shout/add-on.toml   (or corduroy-add-on.toml)
  description = "Says text back in capitals."
  version = "0.1.0"
  script = "main.js"            # run by the script host; or component = "shout.wasm"
  [config]                      # handed to the code
  [wants]                       # as an [[add-ons]] entry's grants
  log = "*"
  ```

- *The model's side* is four tools, named under the plugin's name: `packages__list` (each
  package and how it stands), `packages__load` (load, or load again after a change),
  `packages__unload`, and `packages__guide` (how to write one, in one page). A prompt part
  names each package and how it stands, so the model knows what it built in a session
  that did not build it, and why one did not start.
- *The person's side* is a gate at `tool/call`. A `packages__load` of a package the person
  has never answered about, or that asks for more than they allowed, is an ask, worded
  with only what is new, the folder to read and where the answer will be kept. It reaches
  the person wherever a gate's question does, with nothing added to any front end.
- *The answer* is kept in the person's own directory (`packages.json` beside their other
  things), for the workspace by its path, with what was allowed and the hash of the day.
  While a package asks for no more, it is loaded at every start and loaded again after a
  change without anyone being asked, and it is granted what it asks for: every other
  capability its code imports is linked and reaches nothing.
- *An add-on* reaches the same through the service `packages` (`list`, `load`, `unload`).
  It may load a package the person allowed; one they did not is refused, since an add-on
  cannot ask them.
- *Packages load last,* after the agent file's add-ons, so a package can never take a name
  one of them holds; one that does not start is the model's to mend, and stops nothing
  else from starting.

**Try it.** [T22](trials.md#t22-an-add-on-the-agent-writes-for-itself). The tests are in
`crates/corduroy-cli/tests/packages.rs`: a component package (the testbed) allowed, back at
the next start, then asking for more and the person asked about that alone; a script
package that runs, then is broken and the model is told why; an add-on that reloads a
package and is refused one nobody allowed. The manifest's checks are unit tests in
`crates/corduroy-experimental/src/packages/manifest.rs`.

**What building it answered.**

- *The agent extending itself needs nothing new in the core, the loop or the world.* A
  native extension, the script host and a gate's ask were enough for the whole round:
  write two files, ask, be allowed, use the new tool at the next step, find it there
  tomorrow. The parts I6 waits on (a person approving a load, a load that lasts) can be
  had in this form without C15's decided form being built.
- *The yes attaches to the grants, as decided, and that is cheap to hold to.* A change to
  the code within what was allowed is loaded again unasked, a change that asks for more is
  asked about, and only the difference is shown.
- *A model gets a tight error from what is already there.* A script that does not parse
  reaches the model's next request as one line, with the engine's own words
  (`SyntaxError: missing } after property list`); a host call outside what it was allowed
  comes back from its tool as `denied`, with the capability named.
- *Both manifest names work* (H7), and nothing in the code favours one. In the project's
  own place, `.corduroy/packages/`, the folder already says whose it is.

**What it found.**

1. *When two gates ask, the person hears one, the first by name.* The default agent's
   `approval` asks about any call that can change things, and `Gates::decide` keeps the
   first of two verdicts of the same strictness, in name order. So `approval`'s
   "`packages__load` can change things" is what the person sees, and not what the
   package asks for. The tests and the trial put `packages__load` on `approval`'s `allow`
   list to be heard. `Decision` is one of B1's closed types, with "the other gates'
   verdicts may be wanted" as its direction: this is the case that wants them.
2. *The call a person allowed is not handed what the gate showed them.* The tool has to
   know what the person said yes to, and the gate's request is not given to the call it
   allowed. The extension keeps what it asked about by session and call id in memory, so
   an answer given in another process (`corduroy continue`) finds nothing and is asked
   again. That bears on C15's decided form and on D2: what was asked for, as the gate
   worded it, has to travel with the answer.
3. *Whether one grant is within another can be said only because `*` matches anything.*
   One pattern covers another when it matches the other's text with its `*` as a
   character, and an exception (`deny`) given has to be kept to the letter. With the
   two-star syntax that is decided, where `*` stops at `/`, this has to be worked out
   again, and "only the difference is asked" depends on it.
4. *Two decided rules part on a package that asks for nothing.* "The yes is for the
   grants" would load it unasked; the fourth guarantee says a person approved the load.
   It is asked about once, as new.
5. *The name was said twice.* The folder names a package, and a manifest's `name` that
   differs is refused. `name` could leave the manifest.
6. *A lifecycle event names a plugin and not its fiber,* so a package loaded again cannot
   tell the old one's `plugin/disposed` from the new one's start: the extension counts.
7. *An add-on cannot ask the person, and has no way to say it was asked* (E16). Through the
   service, a load the person has not allowed is a `denied` with words, the same as a
   grant that refuses.
8. *What a service method is handed differs by language.* The JavaScript SDK parses a
   service's payload before the method sees it; a script that parses it again throws, and
   the caller sees only that the call failed. `packages__guide` now says so.
9. *Where the answers are kept is out of every add-on's reach, and not of the shell's.* The
   add-on host already protects the person's directory; the agent's `bash` can still write
   the file, as it can the agent file, until the confined shell is built.
10. *The first load of a script is slow in a workspace that is new.* Compiling the script
    host took about ten seconds in a debug build, since the compiled-code cache is each
    workspace's (`{data}/cache`); a later process took under one. An account-level cache
    (H6) would take this away.
11. *What the agent built is in its instructions every request.* One line per package,
    which changes only when one does.

*Decided since.* A package that proposes a mandatory rule needs the operator's approval
for that rule. [X39](#x39-a-guard-declared-before-it-starts) identifies the points to
show before activation. The package manifest still needs a way to request them.

**Still to decide.** Everything I6, E16 and H7 leave open; whether the model's side is an
extension of the standard set or a shipped add-on over a service; whether the answers sit
in one file at account level or beside the other lasting answers G6 decides; and how a
person lists and takes back an answer (`corduroy answers`, chosen and not built), which
here is editing the file.

## X27. A tool call that waits for a time

*For:* [I6](open-questions.md#i6-what-does-the-agent-extends-itself-need-at-10), which
leaves a scheduler for later ("what it cannot do until there is a scheduler is wake at a
time"); [E6](open-questions.md#e6-can-an-add-ons-tool-call-wait-for-a-signal), whose shape
is open and which [How the add-on world grows](design.md#how-the-add-on-world-grows) says
is tried as a service first; and
[G29](open-questions.md#g29-how-does-a-tool-do-work-that-outlasts-its-call), which asks
whether a wait may say it ends with its process.

**The form tried.** An extension of the standard set, `x-scheduler`, switched on with
`scheduler = true`.

- *The model* is offered `scheduler__wait` (`seconds`, an hour at most).
- *An add-on* makes the tool call it serves wait through the service `scheduler`, method
  `wait`, payload `{"seconds"}`; it is answered `{"signal", "due"}`.
- *A wait* is the signal `scheduler/at/<due>/<call>`, recorded as every wait is. The time
  is in the name, so the plugin keeps nothing of its own: a later process reads its waits
  from the log (`Outside::waits`) when runs are about to be driven, and raises at once
  those whose time has passed.
- *The signal* is raised from a thread of the plugin's own once the `tool/wait` is heard,
  never from a listener, as the connected harness does.

**Try it.** [T23](trials.md#t23-a-call-that-waits-for-a-time). The tests are in
`crates/corduroy-cli/tests/scheduler.rs`: the model and an add-on each wait a second in
one run; a run left waiting by a process that was interrupted is over when the next
process continues it.

**What building it answered.**

- *E6's shape, through a service.* The add-on holds `service = "scheduler"`, and the signal
  it waits for is the scheduler's own, raised by the scheduler: "a signal is raised only by
  the plugin whose name it carries" holds with no new grant, and the add-on never raises
  anything.
- *A wait can outlast its process* (G29). This one does, because what it waits for can be
  rebuilt from the log alone. So "a wait may say it ends with its process" is one of two
  kinds, and the other kind needs no help from the harness.
- *A scheduler is a few dozen lines* of what extensions already have: `call::wait_for`, a
  listener on `tool/wait`, `Outside::signal` from a thread, and the command staying with a
  run that waits for a plugin it has.

**What it found.**

1. *What a call returns once it has said it waits is dropped, an error included,* and only
   the first wait of a call counts; a second is dropped without a word
   (`src/tools.rs`). E6's "what the call hands back to the add-on" is then whatever the
   service says, and nothing the add-on returns afterwards reaches anyone. An interface
   would have to say both.
2. *A signal recorded from outside while the host continues the run reaches the model as
   its placeholder.* The first version raised the signals whose time had passed just after
   telling the host it was open; the command continued the run meanwhile, and the model
   was sent `[waiting for scheduler/at/…]` where the result had just been recorded.
   `Harness::take_on` waits for a recording under way; `continue_run` does not. Raising
   them before answering mended it here; the race is the loop's.
3. *Knowing that runs are about to be driven still means registering as a front end*
   ([What is missing](#what-is-missing), 17), as the connected harness does, and saying a
   line when opened.
4. *Waking at a time with no run waiting is not tried.* Starting a session at a time, which
   I6's automations want, needs a host that stays up for it; the command stays only with a
   run that waits.
5. *A stop of a run that waits ends the wait,* and the timer then raises a signal nothing
   waits for, which records nothing. Not tested.

**Still to decide.** E6's interface, if a service is not enough; whether a wait may carry
its own bound; whether the scheduler is a kind of the standard set or the first package of
its kind.

## X28. An add-on that shapes what the model is sent

*For:* [G19](open-questions.md#g19-who-decides-what-the-model-sees). Decided: what a step
may change, and that "an add-on may come to be such a step, after 1.0". Tried now because
an agent that writes its own add-ons ([X26](#x26-packages-the-agent-writes)) is most
useful where what it writes can keep its own context in order.

**The form tried.** An extension of the standard set, `x-add-on-shaping`, switched on with
`shaping = true`: a shaper ([X2](#x2-shaping-a-request)) that asks, before every request,
whichever plugin provides the service `shaping` (method `shape`), as the loop asks
whichever provides `compaction`. The add-on is handed `{"session", "system", "messages",
"tools"}` (messages as a `message` event holds them, tools by name) and answers with any
of `system`, `messages` and `tools` to change: tools may be left out and never added. A
call that fails, or an answer that cannot be read whole, changes nothing and is noted as a
`plugin/log` line of the extension, in the session.

**Try it.** [T24](trials.md#t24-an-add-on-that-shapes-what-the-model-is-sent). The test is
`a_script_package_shapes_what_the_model_is_sent_from_its_next_step` in
`crates/corduroy-cli/tests/packages.rs`: the model loads a script package of four lines,
and its next request carries the package's system prompt and leaves `bash` out, with the
`model/request` naming the step that shaped it.

**What building it answered.**

- *An add-on can be a shaper without a seventh export,* through a service the harness
  names, as the exports being closed at six requires.
- *With packages, the agent can write its own context policy* and have it in force from the
  next step, under the same ask as any other package.

**What it found.**

1. *A shaper that fails is silent unless it says so itself.* The first version passed
   without a word, and a script that threw went unnoticed: the request was sent as it was.
   A step the agent writes needs its failures where the agent can read them.
2. *The whole conversation crosses the boundary at every request.* What is sent grows with
   the session, and is parsed and written again by the add-on each time; the shaper is
   on the loop's own thread. Not measured.
3. *The add-on can break the conversation's shape.* Nothing holds what it answers to
   "ends with the user, and roles alternate"; a provider refuses what does not.
4. *One provider of `shaping`* at a time, as for `compaction`: a name in `Services` is one
   plugin's. Two policies are one add-on that calls another.

**Still to decide.** Everything G19 leaves; whether the harness names the service, and
under what (E18); what of the session an add-on is handed beyond the request.

## X29. The confined shell

*For:* the proof [the freeze waits on](design.md#what-the-freeze-waits-on) that a kernel can
be held as an add-on is, and [H10](open-questions.md#h10-which-platforms-does-10-promise).
Decided, 6 December 2026: Landlock first, with Seatbelt beside it; reads listed by folder;
Linux 6.2 for files and 6.7 for the network; Windows refused; the workspace's own files
accepted as a gap and said; host names in the prototype
([What is safe by default](design.md#what-is-safe-by-default)). Not a switch: the
decided form, built, and the default agent's shell on Linux and macOS.

**The form built.** A kernel kind of the standard set, `confined` (`[kernels.<name>]` with
`kind = "confined"`), over `corduroy_shell::Confinement`:

- *Files.* `read` and `write` list folders, read beneath and read and written beneath
  (`write` is the workspace by default); the system's program and library folders are read
  as well. `read_only` lists paths read and not written even inside a folder that is
  written: the agent file and `{data}` by default.
- *Host names.* `hosts` lists them, none by default. The shell may connect to one port of
  loopback, where a proxy of the kernel's takes `CONNECT` and plain HTTP and connects on
  only for a host name the list allows, and is told of it by `HTTPS_PROXY` and the rest.
  What it refuses is kept (`Confined::refused_hosts`).
- *A temporary folder of its own*, named by `TMPDIR`, since the system's is not given;
  removed with the kernel.
- *On Linux*, Landlock: the shell is started from a thread of its own that restricts itself
  first (Landlock holds a thread and what it starts), so no code runs between `fork` and
  `exec` and nothing is `unsafe`. Version 3 (6.2) holds files, version 4 (6.7)
  connections. *On macOS*, Seatbelt: `sandbox-exec` with a profile that denies everything
  and then allows what is listed, put before the shell as the kernel's launcher.
  The confined kernel searches the system directories first on macOS unless the agent
  file sets or passes `PATH`. On a Mac with Nix first on `PATH`, `sh` started but could
  not load its copy of `libreadline` under Seatbelt. The launcher's diagnostics now
  reach the first cell even when the shell exits before it can run a command.
- *No silent downgrade.* Where the system cannot hold what is listed, the kernel does not
  start, and the error says why and names the change. Where Landlock holds files and not
  connections, `network = "unconfined"` starts it all the same.
- *What it does not hold is said.* The core's `Kernel` gained `unheld` (a default of
  nothing): what a kernel was asked to hold and does not, a sentence each. The command says
  each one at every start (`! kernel shell holds less than it was given: …`), and `check`
  lists them (`unheld    …`).

`init` writes it as the agent's shell on Linux and macOS, with `read_only` naming the agent
file and `{data}`, and `read`, `hosts` and `network` as lines to take the `#` off. On Windows
it writes the plain PowerShell, as before.

**Try it.** `crates/corduroy-shell/tests/confined.rs` (writes, reads, connections around the
proxy and through it, a process the kernel spawns, the temporary folder) and
`the_confined_shell_writes_the_workspace_and_says_what_it_does_not_hold` in
`crates/corduroy-cli/tests/cli.rs`, the agent's own `bash` refused a write outside the
workspace. CI sets `CORDUROY_REQUIRE_CONFINEMENT` so these tests must run on Linux.
The macOS runner sets it for the shell tests, which exercise the Seatbelt profile.

**What building it answered.**

- *A kernel can be held without `unsafe`*, on Linux, by restricting a thread that does
  nothing but start the process.
- *Host names can be held where the system holds only ports*, for whatever honours a proxy
  variable, and what does not reaches nothing.
- *The kernel can say what it does not hold* through the core, by adding a method with a
  default, and the command says it without knowing which kernel it is.

**What it found.**

1. *Landlock grants a folder with all beneath it, and nothing of a folder alone.* `/`
   cannot be listed without granting everything, so `ls /` fails; so does whatever walks
   up from the workspace to look for a file above it (a `.git` in a parent folder, a
   toolchain's configuration). The agent file and `{data}` inside the workspace stay
   writable on Linux, as decided, and said at every start. A mount namespace closes it.
2. *The port is held, not the address.* Landlock lets the shell connect to the proxy's port
   on any address, not only loopback's; and UDP is not held at all, so a name can be looked
   up and a datagram sent anywhere. Seatbelt holds both. A network namespace closes it on
   Linux.
3. *Not every program honours a proxy variable.* Those that do not reach nothing, which is
   safe and is a confusing failure: the error is the program's own (a refused connection),
   not one that says the shell is confined.
4. *A host refused is kept and not yet asked about.* The design has the list grow by the
   person's answers; that wants a decision point (a gate asked when the proxy refuses) and
   a way to add to the running proxy's list. Neither is built.
5. *The home folder is not read*, so a toolchain installed there (`~/.cargo`,
   `~/.rustup`, `~/.nvm`) is a `read` line the person adds; `init` writes one for Rust,
   commented out. Programs that write their caches there fail, or fall back.
6. *`/tmp` is not the shell's.* Programs that honour `TMPDIR` use the shell's own folder;
   one that names `/tmp` itself is refused. On macOS more are refused than on Linux: the
   system's own programs ask it for the person's temporary folder (`mktemp` with no
   template does), not `TMPDIR`, and Seatbelt refuses that folder. Allowing it would let
   the shell write where every program of the person's keeps its temporary files.
7. *Every kernel built at start starts the proxy*, a thread and a socket, even for `check`.
8. *`keep` was already a word of the agent file* (where a sign-in is kept), so the key for
   paths not to be written is `read_only`.
9. *The `landlock` crate brings a second version of `syn`*, so `corduroy-shell` carries the
   standing `multiple_crate_versions` exception.
10. *The kernel trait alone could not say what is not held*, which the command has to say
    at every start. The core gained `Kernel::unheld`, a method with a default: the one
    change to the core this proof made. Confining what a kernel starts needed none:
    `Kernel::spawn` goes through the same launcher and the same thread as the shell.

**Still to decide.** What H10 leaves for Windows; whether a mount and a network namespace
come next on Linux (and through bubblewrap or the kernel's own code); how a refused host is
put to the person; whether the system's folders read (`SYSTEM` in `confine.rs`) are the
right list on each system.

## X30. Prompt parts that vary, sent last

*For:* [B10](open-questions.md#b10-in-what-order-are-prompt-parts-rendered). Decided: name
order stays, and a part may say where it belongs, by a method with a default. Open: what a
part may say. Tried because the comparison of harnesses put a prefix that stays the same
first among the ways to keep a context within budget, and a provider's cache is the
measure of it.

**The form tried.** A method of the core's `PromptPart`, `varies` (a default of no): its
text may differ from one request to the next. The loop's `PromptOrder` (`src/prompt_order.rs`),
`Names` by default, or `SteadyFirst`, set by `Harness::with_prompt_order` and the switch
`prompt_order = "steady-first"`: after the host's text, the parts that stay the same by
name, then those that vary by name. A part varies if it says so, or once the harness has
seen it change between two requests of one session, its text or whether it says anything;
once seen it is sent last from then on, in every session. What was seen is kept in memory,
not on the stream.

**Try it.** [T25](trials.md#t25-prompt-parts-that-vary-sent-last). The tests are in
`tests/prompt_order.rs`: one agent, with a clock that says it varies early in the
alphabet, a long guide, notes that appear when the model saves one, and skills, run both
ways. The measure is how many characters of each request's system prompt are what the
request before began with.

**What building it answered.**

- *The method can be added with a default,* and the core and every part that exists
  stay as they were; it is one way to settle what B10 leaves.
- *By name, a part that varies early takes everything after it:* 37 characters of about
  1,500 were kept from one request to the next, the host's text and the clock's first
  words. Steady first, 1,461 were, on every request.

**What it found.**

1. *What a part says is not enough.* An add-on cannot say it (the world has no word for
   it, and a prototype does not change the world), and the shipped parts that vary most
   do not know it: `memory` changes when the agent saves something, `todo` when it writes
   its list, `skills` when a skill is saved, `today` once a day. Seeing a part change is
   what moved them, and it costs the cache once, at the move.
2. *A part that comes and goes moves what follows it* as much as one that changes: `todo`
   says nothing until there is a list. The harness counts both as change.
3. *The system prompt is not the end of the prefix.* A provider caches tools, then the
   system prompt, then the messages, so any part that changes loses the whole
   conversation's cache, wherever it is in the system prompt. Steady first keeps the
   steady parts only. What would keep the conversation is sending what varies after it,
   as a note at the end of the request, which is a shaper's work
   ([G19](open-questions.md#g19-who-decides-what-the-model-sees)) and a question of what
   is recorded. Found by reading the providers' rules; not measured against one.
4. *What was seen is the harness's memory, kept per session and never let go.* A host
   that restarts sees each part change again, and a host with many sessions keeps each
   one's last parts. Neither matters to a prototype; a decided form would keep a part's
   word, not the harness's guess.

**Still to decide.** Whether `varies` is the word, or a part says where it belongs
instead (first, last); whether an add-on can say it (a function under its `prompt` grant,
or a field of what it exports, which the world does not have); whether what varies moves
out of the system prompt altogether (3).

## X31. Read-only calls side by side

*For:* [G25](open-questions.md#g25-may-a-loop-run-the-calls-of-one-step-side-by-side).
Decided: whether calls run in order or together is a loop's choice or a tool's, and
`StandardLoop` stays in order; `Run` is to gain a single tool call that leaves its whole
trail. Open: the shape of that part, and what says a tool may run beside another.

**The form tried.** Two parts of `Run`, as G25's direction has them:

- `Run::call_tool` makes one call and leaves its whole trail (`tool/start`, then
  `tool/result`, or `tool/wait`), and returns a `Called`, its result and the bound it is
  held to, which no message carries yet. A call asked once the run is asked to stop is
  answered as not run, as today. `PluginTools` makes every call through it, so the
  standard loop's calls are the same code.
- `Run::record_results` records a step's `Called` as one message, in the order given, held
  to each call's bound and to the step's together: what `call_tools` did at its end.

And a loop built from them, `x-together` (`crates/corduroy-experimental/src/together.rs`),
switched on with `calls = "together"`: the standard step, but each run of calls next to
one another whose tools say they are `read_only` is made together, and any other call
alone, in the model's order; the results go to the model in the order it asked. A
write is never beside anything, so the order of what changes is the model's.

**Try it.** [T26](trials.md#t26-read-only-calls-side-by-side). The tests are in
`crates/corduroy-experimental/tests/together.rs`.

**What building it answered.**

- *The single call is enough to write the loop G25 found by accident,* without the two
  faults it had: the results are one message in the model's order, and the step's bound
  is held over all of them. Three read-only calls of 300, 150 and 150 ms took over 0.6 s
  in order and under 0.5 s together; the model was sent the same message both ways.
- *The trails interleave and the log reads them:* a call's `tool/start` can come between
  another's `tool/start` and `tool/result`, and the session, the bound and the run's end
  are as they would be.
- *`read_only` is enough to say a call may go beside another,* for a first form, and it is
  already in the world: the shipped tools that only look say it (`pi-tools`' `read` and
  `tree`, `search`, `memory`'s reads), and a gate already trusts it.

**What it found.**

1. *Calls to one add-on do not overlap.* An add-on has one instance, and it takes one call
   at a time: the second waits, holding a thread of tokio's blocking pool, for as long as
   the first takes. Two `read`s of `pi-tools` both answer, one after the other. Only calls
   to different add-ons, or to native tools, run together. A second instance for a session
   is decided against at 1.0 ([What an extension can reach](design.md#what-an-extension-can-reach)),
   so a tool's `read_only` says what it does, and not that its add-on can take two calls.
2. *Grouping by the model's order keeps fewer together than it could.* `read, write, read`
   is three steps of one call each, though the two reads might not care about the write.
   Only the model knows whether they do; the order it gave is the only word on it.
3. *A step's calls are no longer one commit each in turn,* but nothing read that they were:
   a crash with two calls started reads as two calls that were running, each told so on
   `continue_run`, which is what a single one gets.
4. *The step repeats the operations when it has no calls of its own:* it asks them, finds
   no calls, and hands the step to `StandardLoop`, which asks them again. An operation
   only reads, so that is waste and not harm; a loop built from parts would want the
   standard step's tail as a part of its own.

**Still to decide.** Whether `read_only` is the word or a tool says more (that it may run
beside others, or beside itself); whether each `tool/start` stays a commit of its own;
what two calls to one kernel do; and whether `Run::call_tool` and `Run::record_results`
are the shape of the single call the decision asks for.

## X32. Told of a stop, not only asking

*For:* [B19](open-questions.md#b19-is-polling-the-only-way-to-learn-of-a-stop). Open:
whether looking now and then (`call::stopping`) is the only way work learns of a stop.
The direction is to confirm it, and that a notification can be added. Tried to show
that it can, and what it costs.

**The form tried.** Two functions of the core's `call` module, beside `stopping`:

- `call::on_stop(notify)`: while serving a call that can be stopped, have `notify` called
  once when the run is asked to stop, on the thread that asks; at once if it was asked
  already. It returns an `OnStop`, which takes the notification back when dropped, so
  work that finished first is not told. A call made for an outer call is told when
  either is asked. `None` where nothing that can be stopped is served.
- `call::stop(flag)`: set a stop flag and give every notification waiting on it.

The notifications are kept in one table of the core's, by the flag's address, so
`Serve::stopped_by` still takes the flag it took. The loop sets its flags through
`call::stop`: a person's stop, and a tool call's time running out
([X13](#x13-a-bound-on-a-tool-call)). No switch: nothing changes for work that does not
ask, as with [B17's handle](open-questions.md#b17-does-the-current-call-follow-work-to-another-thread).

One user: an MCP server's tool call (`corduroy-mcp`) waited for its answer until the
plugin's timeout whatever happened to the run. It now ends as soon as the run is stopped,
answered `stopped: the run was asked to stop before the MCP server answered`.

**Try it.** `tests/on_stop.rs`: a tool blocked on a read with no timeout is told, and the
run ends at once; the same tool not told waits out its read before the run's end is seen.
`a_call_the_server_does_not_answer_ends_when_the_run_is_stopped` in
`crates/corduroy-mcp/tests/stdio.rs`, against the fixture's `hang`, which never answers.
The core's own tests cover a notification taken back, given once for two stops, given at
once after a stop, and given for an outer call's stop.

**What building it answered.**

- *A notification can be added without changing anything that exists:* two functions and
  a type, and the flag `Serve` is handed stays an `AtomicBool`. Work that looks now and
  then is as it was.
- *It reaches work polling cannot:* a read with no timeout ended in under a second where
  the same read not told ran its full two seconds, and an MCP call that would have waited
  ten seconds ended at once.

**What it found.**

1. *Whoever sets a stop flag has to say so.* A flag set with `store` stops the work that
   looks and tells nobody. The loop sets its two through `call::stop`; anything else that
   makes a flag (a host of its own, a test) has to as well. A decided form would hand
   `Serve` a stop of the core's own type, holding the flag and what waits on it, so that
   there is no other way to set it; that changes `stopped_by`, so it is to be decided
   before the freeze.
2. *The notification runs on the thread that stops the run,* which may be the loop's or a
   front end's: it must only tell (a channel, a waker), never wait. The MCP client sends
   on the channel its call already waits on, which is the whole of what it needed.
3. *Ending the wait is not ending the work.* The MCP server is not told: its answer, if it
   comes, goes to nobody. MCP has a cancellation notice, and sending it is the client's
   work, not the core's. The same holds for a shell cell: the shell kernel still looks
   every 100 ms, and could be told instead, but ending the cell is still its own work.
4. *A table by address can outlive its flag* only where an `OnStop` is leaked
   (`mem::forget`): its entry stays, and a later flag at the same address would give it.
   A stop type of its own (1) has no such table.

**Still to decide.** Whether the notification is in 1.0, and as these functions or as a
type `Serve` is handed (1); whether the shell kernel and an add-on's host calls (`http`,
`llm`, which wait up to `Limits::outbound_wait`) are told rather than looking; whether an
add-on can be told at all, which would be an event or a function on an interface it is
granted (E14 has the same shape).

## X33. A tool call that reports how far it has got

*For:* [E14](open-questions.md#e14-can-a-running-tool-report-progress). Open: the shape of
a report (what it holds, how often one may be made, what a grant would scope), which was
waiting on the live channel and checkpoints. Tried, now that both are built, by giving a
report the same path a model's pieces take.

**The form tried.** One function of the core's `call` module, beside `stopping` and
`budget`: `call::progress(text)` tells the current call's taker what the work has got to,
and goes nowhere where nothing takes it. A taker is a `call::Progress` (one method,
`report`), handed to `Serve::progress`; a call served inside another reports to the
innermost that takes it. The loop hands each tool call a taker where the host asked for
it (`Harness::with_tool_progress`), which:

- shows each report to whoever watches the session, as `Seen::Progress { call, text }` on
  the live channel, joined with the call's report before it while nobody has read it;
- keeps what was reported since the last checkpoint and commits it as
  `tool/progress {"id", "text"}` when due, at the grain of the model's checkpoints (every
  five seconds by default, the first report starting the clock; without `std`, every
  8 KiB). The model is shown the call's result and nothing of its reports.

The shell kernel reports each line a cell writes as it reads it. The terminal shows the
reports under the call, `  │ <line>`, where it shows the model's text live. The switch is
`tool_progress = true`.

**Try it.** `tests/tool_progress.rs`: a native tool's reports shown and checkpointed, and
never in what the model is sent; a coarser grain keeping what came since the last
checkpoint; nothing with the switch off. The same file runs the shipped `bash`
(`pi-tools`, an add-on) through the shell kernel and finds its lines as `tool/progress`,
between `tool/start` and `tool/result`. `a_cells_lines_are_reported_while_it_runs` in
`corduroy-shell`, the terminal's `what_a_running_tool_reports_is_shown_under_its_call`, and
`a_commands_lines_are_kept_as_it_runs_where_the_switch_says` in `corduroy-cli`'s
`tests/cli.rs` (the binary, five seconds of `sleep`). [T27](trials.md#t27-a-tool-call-that-reports-how-far-it-has-got).

**What building it answered.**

- *The shipped `bash` reports with no interface of its own.* E14 says an add-on's report
  needs a new import, outside any grant `session` gives. But `bash`'s long work is not
  the add-on's: it is the kernel's, reached by a host call that runs on the thread serving
  the tool call, so the kernel reports to it. The case E14 names as wanting reports most
  is met without touching the world. What still needs an interface is an add-on whose own
  code runs long (a loop of `http` calls, a search over many files).
- *The live channel and checkpoints took a second kind of thing* with one variant and one
  topic: nothing about them was the model's alone. The channel's bound counts reports as
  it counts pieces, so a tool that reports too much loses the oldest, and the watcher is
  told so.

**What it found.**

1. *A report is what the work knows, framing included.* The shell kernel ends a cell with
   a newline of its own before its marker, and reported it as a blank line until the
   kernel held a blank line back until another followed. Only the code that knows the
   framing can report cleanly, which argues for reports where the work is (a kernel, a
   tool), not read off its output by the harness.
2. *The same text is kept twice* for `bash`: once in the checkpoints, once in the result.
   The grain bounds it (one checkpoint each five seconds), but a long build's log is
   up to twice its output. A report that is not the result (a percentage, "file 3 of
   40") has no such cost; the shape could say which a report is.
3. *What came after the last checkpoint is not kept apart.* The result follows at once
   and, for `bash`, holds it. For a tool whose reports are not in its result, the tail is
   only shown. The model's checkpoints have `model/partial` for the case where no answer
   comes; a call that never returns (a crash) has its last checkpoint and nothing after.
4. *A quick call leaves no checkpoint,* as a quick answer does: the first report starts
   the clock. Only a call that runs longer than the interval leaves anything in the log,
   which is what a log read after a crash needs, and no more.
5. *Calls made side by side ([X31](#x31-read-only-calls-side-by-side)) report apart:*
   each report names its call, so a front end can put each under its own.
6. *The page and the Agent Client Protocol do not show them yet.* Both read the live
   channel; ACP has a place for it (a `tool_call_update` with content) and the page has
   the call's row. Neither is built.

**Still to decide.** Whether `call::progress` is in 1.0 as text, or as a type that says
whether a report is part of the result (2); whether the grain is the model's or a
setting of its own; and whether an add-on's own code gets an interface (E14's decided
direction), now that the case it was for is met without one.

## X34. An answer looked at before it is recorded

*For:* [G28](open-questions.md#g28-can-a-loop-ask-the-model-and-look-before-the-answer-is-recorded).
Open: the part of `Run` that asks and returns the reply, the topic an answer not kept is
recorded under, how a loop records the one it keeps, and whether asking again is a retry.
Tried by building the part and one loop that needs it.

**The form tried.** `Run::ask_model` split in two, with a third part beside them:

- `Run::ask_aside(shaped)`: asks as `ask_model` does (the request recorded, the run's time,
  output limit and stop holding, what the model writes shown and checkpointed) and returns
  the reply unrecorded, or the step that ends the run (a stop, a limit, a model that failed),
  recorded already. The reply names the model that answered.
- `Run::keep(reply)`: records it as `ask_model` would, the `message` and its `usage` as one
  commit. `ask_model` is now these two.
- `Run::set_aside(reply, why)`: records it as `model/aside` (the message as a `message`
  event holds it, and `why`), with its `usage`, as one commit (a new `Effect::SetAside`).
  Outside the conversation; what it wrote counts toward the run's output limit and its
  totals.

One loop uses them, `x-ask-again` (the switch `ask_again = <times>`): the standard loop,
but where a step asks the model, an answer that calls a tool the request did not offer, or
with an input that is not a JSON object, is set aside, and the same request is made again
with a note after the conversation that says what was wrong (recorded as shaped by
`ask-again`). The last answer it may ask for is kept whatever it holds.

**Try it.** `crates/corduroy-experimental/tests/ask_again.rs`: a call to a tool not offered is set
aside and the conversation holds only the kept answer, with three requests and three costs
in the log; the last answer is kept when the times are used up; an input that is not an
object is asked for again; two answers set aside use up an output limit and the model is
not asked a third time. Every other test of the loop runs through the split `ask_model`.
[T28](trials.md#t28-an-answer-looked-at-before-it-is-recorded).

**What building it answered.**

- *The part is an addition.* `ask_model` became `ask_aside` then `keep` without a change
  any test saw, and the limits, the stop, the live channel and the checkpoints hold for an
  answer asked for aside because they were already the request's, not the record's.
- *The topic:* `model/aside`, source `agent` (the words are the model's), whole, beside
  `model/partial` (what a request that never answered had written). Its cost goes in the
  ordinary `usage` event of the same commit, so totals and the output limit needed nothing.
- *Asking again is not a retry.* A retry ([G21](open-questions.md#g21-who-retries-and-who-falls-back))
  makes the same request after it failed; this makes another after an answer, and it is
  recorded as its own `model/request`, with `shaped` saying who changed it. Telling it as
  a retry would say the first request failed, which it did not.

**What it found.**

1. *A loop cannot replace only the ask.* To ask its own way, the loop had to say again
   when the standard loop asks (no call pending, nothing waited for, no answer yet, the
   turn limit not reached), because `StandardLoop::step` decides and asks in one. A part
   that says what the standard step would do (`Run::next`: call these, wait, end, or ask
   this request) would let a loop take one of them and leave the rest. The same is why
   `ask_again` and `calls = "together"` cannot both be on: loops do not compose, and each
   prototype of a loop has been a copy of the standard one with one part changed.
   *Since:* [X35](#x35-loops-that-take-one-part-of-the-step) built that part (`Run::due`),
   and the two are now layered.
2. *Why the model stopped is the last answer's, kept or not.* The projection takes it from
   the last `usage`, so a run that ends at a limit just after an answer was set aside says
   that answer's reason. A decided form would keep a set-aside answer's cost out of it.
3. *The turn limit does not count an answer set aside;* the output limit and the time do.
   A loop asking again without a bound of its own is held only by those two.
4. *The note is a second message from the person after the conversation,* which can follow
   another (the prompt, or tool results). The scripted model takes it; a provider that
   wants turns to alternate is not tried.
5. *Nothing yet measures what it is for:* whether a small model's runs end better when a
   bad call never reaches the conversation. The evals can say, with the switch on and off.

**Still to decide.** Whether the three parts are in 1.0 as they are (`ask_aside` returning
the ending as an `Err` is the shape most open to change); whether a set-aside answer is an
`Effect` or a part of `Run` alone; and whether a loop should be able to take one part of
the standard step instead of all of it (1).

## X35. Loops that take one part of the step

*For:* [G5](open-questions.md#g5-which-harness-types-are-in-the-stable-set), whose
direction asks for "the actions an add-on's loop may answer with, which are `Run`'s
parts", and for the finding of [X34](#x34-an-answer-looked-at-before-it-is-recorded) that
a loop cannot replace only one part of the standard step, so that the prototypes of loops
([X31](#x31-read-only-calls-side-by-side), X34) could not be on together.

**Decided and built.** The standard step splits in two, with a defaulted method on `Loop`.

- `Run::due()` works out what the standard step would do now and does nothing else but
  the operations: `Due::Done(step)` (an operation did something, recorded already),
  `Due::Calls(calls)`, `Due::Wait`, `Due::End(end)`, or `Due::Ask(shaped)`.
- `Run::perform(due)` does it as the standard step does. `StandardLoop` is now these two.
- `Loop::take(run, due)` does what is due this loop's own way (`Taken::Step`), or leaves
  it, as it was or changed (`Taken::Left`). Its default leaves everything, so every loop
  that exists is unchanged.
- `Run::take_with(layers)` returns `Due::Done`'s step directly. For pending actions the
  first layer to take the action finishes the step. The standard loop handles what remains.

**The form still on trial.** `x-together` takes `Due::Calls` and `x-ask-again` takes
`Due::Ask`, each leaving the rest. The experimental `x-layers` loop takes each step with the
loops it names, looked up by name at every step. The command layers `calls = "together"`
and `ask_again` with it when both are on, where it refused them before; there is no
switch of its own.

**Try it.** `crates/corduroy-experimental/tests/layers.rs`: both on, an answer set aside and two
calls made side by side in one run; no layers is the standard step; a layer not
registered fails the run and says which; a layer that changes the request and leaves it,
which the standard step then asks (recorded as shaped by it), and another that takes the
end. The tests of `x-together`, `x-ask-again` and every loop test run through the split
step. [T28](trials.md#t28-an-answer-looked-at-before-it-is-recorded) with `calls =
"together"` added.

**What building it answered.**

- *The actions a loop answers with are five,* and `Due` names them: G5's list. A loop that
  does something none of them is (asks two models, runs a step of its own) still writes
  `step`; one that changes how one of them is done writes `take`.
- *It is an addition.* One defaulted method, two types and three parts of `Run`; the
  standard step's behaviour, and every test of it, unchanged.
- *The two loop prototypes needed no change but their entry point:* each had copied the
  standard step and changed one branch, and each became that branch. `x-ask-again` lost
  its copy of "when the standard loop asks", the 15 lines X34 found it had to repeat.

**What it found.**

1. *Operations are done before anything is offered.* `due` runs them, since one that does
   something is the step, so a layer cannot change or skip an operation (the gates among
   them). That keeps the gates out of a loop's reach, which is what they are for; it also
   means compaction, a nudge or a step of an extension cannot be layered this way, only
   ordered in `Operations`.
2. *The first layer to take a part has it alone.* Two layers that both take `Due::Ask`
   (one that sets answers aside, one that asks a smaller model first) cannot both act:
   the second sees nothing. A layer can change what is due and leave it, which composes;
   one that *takes* closes the part. Wrapping (a layer that asks the next to do the part
   and looks at what came of it) would need `take` to be handed the rest of the layers.
3. *Order matters only where two take the same part,* and nothing says which parts a layer
   takes: `x-layers` cannot warn that a second layer will never be reached.
4. *A layer is a loop.* Each layer is registered in `Loops` and can be chosen alone by
   `loop`, so `x-together` and `x-ask-again` keep working as they were. A layer meant only
   to be layered would still be offered as a whole loop.

*Regression check.* The [composition tests](../tests/composition.rs) run a deterministic
operation without a provider, then offer the next action to two layers. The completed
operation bypasses both. Only the first layer takes the pending request and the run
ends without a model call.

*What that covers.* In [the composition tests](../tests/composition.rs),
`an_operation_a_shaper_and_a_layered_loop_each_see_the_step_in_turn` traces three
plugins in order. A shaper can change a request and a layer can see the change.
The harder case is two plugins that both need the reply before it is kept. Try X34
alongside a second check on the same reply. Both should see it, with one decision to
retry and one record of what the request cost. That would test the need for wrapping.

**Still to decide.** Should the host configure a list of layers directly or register
a loop such as `x-layers`? Does the same-reply case require wrapping before the freeze?

## X36. An add-on host that is not WebAssembly

*For:* [F7](open-questions.md#f7-is-the-contract-of-every-add-on-host-written-in-the-core),
whose order of work ends with "a prototype add-on host that is not WebAssembly … built from
the contract in the core alone", as the proof that the contract was moved whole.

**The form tried.** `crates/corduroy-js`: `JsHost`, an `AddOnHost` that loads a JavaScript
file setting a global `addOn` (`requires`, `activate(config)`, `callTool(name, input)`) and
runs it on QuickJS (`rquickjs`). It depends on `corduroy-core` and nothing of ours besides;
every rule it keeps it takes from `corduroy_core::add_on` (naming, `missing`, `resolve`,
`protects`, the topics). One thread owns each instance and takes one call at a time;
what a call raises is committed once it returns, for the session the call served, and the
current call is carried to that thread, so a stop ends a call. A call is bounded by
QuickJS's interrupt and a memory limit (`Limits`: `call`, `memory_bytes`, `restarts`); past
either, the instance is ended and started again at the next call (`add-on/trapped`,
`add-on/restarted`), and stopped after its restarts (`add-on/stopped`). Only `fs-read` is
built, as `host.fsRead.read(path)`. The switch `js_add_ons` adds it to the command's
`Standard` as the kind `x-js`, for an `[[add-ons]]` entry with `runtime = "x-js"`.

The checks it was held to came first: `corduroy-conformance`'s `add_on::check`, which the
reference add-on host keeps with `add-ons/probe`, a component that imports `fs-read` alone.

**Try it.** `cargo nextest run -p corduroy-js -p corduroy-conformance`, and
[T29](trials.md#t29-an-add-on-in-javascript).

**What building it answered.**

- *The contract is whole for what was built.* `JsHost` keeps every rule the check holds an
  add-on host to, with nothing taken from `corduroy-wasm`, in about 800 lines.
- *The `Limits` every add-on host shares are three:* how long a call may run, how much
  memory an instance may hold, and how many times it is started again. Fuel, table sizes,
  instances and the cache are WebAssembly's ways of keeping the first two.
- *A load picks its add-on host by `runtime` and nothing else*, and a command with the
  switch off says which add-on hosts it has.

**What it found.**

1. *An engine's own globals reach outside.* QuickJS's intrinsics have no file, process or
   network, but `Date` reads the clock and `Math.random` is randomness, both capabilities
   (`clock`, `random`). They had to be taken away by hand, and the check cannot see that
   they were: it tries `fs-read` only. What an engine gives for nothing is each add-on
   host's to list, and the kit has no rule for it yet.
2. *A load from an add-on cannot cross to another add-on host.* The world's `load-request`
   has no `runtime`, so `add-ons.load` goes to the loader's own add-on host
   (`AddOnHost::load` on it). The field is a change to a record, which the world allows
   only as a new function or interface.
3. *Several rules are still written once, in `corduroy-wasm`:* handing a tool between a bare
   name and its full one (`tool/named`); this add-on host registers a bare name and records
   no move. The `state` store rebuilt from `state/*` events, secrets as handles and the
   `add-on/missed` queue were not needed for `fs-read` and were not written again; a second
   add-on host that offered `state` would write a JSON reader of its own, since the core
   has none.
4. *The current call has to be carried.* An engine that is not `Send` runs on a thread of
   its own, where `call::stopping` and the session are not seen unless the caller's call is
   carried there (`call::carry`, [X6](#x6-the-current-call-carried-to-another-thread)).
   Nothing makes an add-on host do it, and the check does not try a stop.
5. *A trap is the add-on host's to define.* Here it is a call past its time or out of
   memory, and a stop is not one. The events are the same as the reference add-on host's,
   and their payloads (`reason`, `attempt`, `traps`) were matched by reading its code.

**Still to decide.** Whether the conformance kit holds an add-on host to what its engine
gives for nothing (1), and how: a probe that tries each capability it was not granted;
whether `load-request` gains a `runtime` before the freeze (2); and whether the rules in (3)
move to the core before a second add-on host ships.

## X37. What an add-on hears, held to its grant

*For:* [D13](open-questions.md#d13-how-do-session-grants-narrow-event-delivery), whose direction is that
what an add-on may hear is what it may read, and which decided that a subscription the grant
does not reach refuses the add-on as it starts.

**The form tried.** `WasmRuntime::with_granted_hearing` (`crates/corduroy-wasm`, the module
`add_on/hearing`). When it is on, `WasmAddOn::apply` looks at each topic glob the add-on
subscribes to before anything is registered: one under its own name (`<add-on>/…`) or under
`tool/` is let through, and any other is refused unless a pattern of its `log-read` grant
names a topic that overlaps it (either glob matching the other). Each event is then checked
as it is delivered, against the same `<session>:<topic>` resource `log-read.read` checks, so
a grant of `main:message` hears the messages of `main` and of no other session. The add-on's
own topics, and the `tool/*` events whose `tool` is one of its own tools, are heard without
a grant. The switch `hearing = "granted"` puts the runtime in the place of the reference
add-on host in the command's `Standard`, and in the one packages are loaded by
([X26](#x26-packages-the-agent-writes)); the default agent's `inspect` and `skills` are
given `log-read = ["*:tool/result", "*:run/end"]`, which changes nothing while the switch is
off, since neither imports `log-read`.

**Try it.** `cargo nextest run -p corduroy-wasm hear`,
`cargo nextest run -p corduroy-cli --test read_again listeners`, and
[T30](trials.md#t30-what-an-add-on-hears).

**What building it answered.**

- *No interface was needed.* The grant exists, the export is unchanged, and the check is the
  one `log-read.read` already makes; only the moment differs.
- *The shipped add-ons fit.* Two of the three that listen needed one line each; `viewer`
  already held `log-read = "*"`.
- *Refusing at start is the rule an import already follows*: the add-on is `plugin/failed`
  with a reason that names the topic and the line to add.

**What it found.**

1. *A grant cannot carry a capability the add-on does not import, and still means
   something.* `inspect` and `skills` hold `log-read` only to say what they hear. The
   agent file does not say that a grant of an unimported capability is unused, and the
   person cannot tell this one is read by the add-on host and not by the add-on.
2. *"Reaches nothing of it" is a guess at start.* Two globs overlap or not in ways the
   check only approximates (each matched against the other); delivery is exact. A grant
   of `a*:message` and a subscription to `message` start; whether anything is ever heard
   depends on the sessions.
3. *`tool/` is let through whole at start.* An add-on that hears only its own tools' calls
   needs no grant, so `tool/*` cannot be refused at start: an add-on that wanted every
   call's input starts, and hears only its own.
4. *Gates are not held.* A gate at `tool/call` still sees every call's input with no
   grant; nothing in the grant table names a decision point.
5. *`corduroy check` does not list what an add-on hears.* The subscriptions are handed to
   the stream and kept nowhere a command can read them.

**Still to decide.** Whether hearing takes `log-read` or a capability of its own that
needs no import (1); the grant a gate needs (4); and where what each add-on hears is kept
for `check` to list (5).

## X38. An add-on replaced while the agent runs

*For:* [F8](open-questions.md#f8-can-an-add-on-be-replaced-while-the-agent-runs), whose
direction is one change in the plugin tree that puts new code in the old one's place.

**The form tried.** `App::replace(id, plugin)` in `corduroy-core`: the old plugin is
suspended (its effects reverted, its children disposed, whoever injects what it provides
suspended), the new one is put in the same fiber and applied, and `plugin/replaced` is
recorded. It keeps the name: a plugin of another name is refused before anything changes.
Where the new one does not start, the old one is put back and applied again, and what is
returned says why. In the command, `Agent::read_again` (before each run of a command that
stays up) keeps a fingerprint of each add-on's file; with `replace_add_ons = true`, an
add-on whose file changed and whose entry did not is built again from the same entry, so
with the same grants and bare names, and replaced. Its `state` is read back from the log as
at any start. The command says `new code in place for …`, or why the new code did not
start and that the old goes on.

**Try it.** `cargo nextest run -p corduroy-core replacement`,
`cargo nextest run -p corduroy-cli --test read_again replace`, and
[T31](trials.md#t31-new-code-for-an-add-on-without-a-restart).

**What building it answered.**

- *The tree had nearly all of it.* Suspend, apply and the dependents following were there
  for `reload`; what was missing was putting another plugin in the fiber, and putting the
  old one back.
- *Keeping the grants is keeping the entry.* The command builds the new code from the same
  `[[add-ons]]` entry, so nothing has to carry grants across, and new code that asks for an
  import the entry does not grant is refused at start, as the direction says, with the old
  code still running.
- *The state carries over unchanged*, since it is rebuilt from `state/*` events at every
  start.

**What it found.**

1. *A replacement is not between steps unless its caller makes it so.* The command calls it
   between runs; `App::replace` itself takes the tree when it is called. `Requests` has no
   `replace`, so an extension or an add-on cannot ask for one to be applied at the next
   settle.
2. *A call running on the old instance is not waited for.* It holds the old instance and
   finishes on the old code; events queued for that instance go with it.
3. *Its children go.* An add-on that loaded others (`add-on-manager`) loses them, as on
   any suspend; nothing loads them again.
4. *The old code briefly is not there.* Between the old one's effects reverted and the new
   one applied, its tools and services are not registered; a thread outside the tree's lock
   that looks then finds none.
5. *Nothing says the new version is newer.* The fingerprint tells changed from unchanged,
   and a file put back to an older version is replaced as readily.

**Still to decide.** Whether `Requests` gains `replace` (1); whether a replacement waits,
bounded, for calls on the old instance and hands over what it queued (2); what becomes of
children (3); and whether the command watches files or replaces only when asked.

## X39. A guard declared before it starts

*For:* [D13](open-questions.md#d13-how-do-session-grants-narrow-event-delivery), which decided that a
gate the add-on's grant does not reach refuses it at activation, and
[H19](open-questions.md#h19-may-a-run-go-on-without-a-part-that-did-not-start), which decided
that a guard is said by a `gates` key on its entry. Found by `tests/plugin_depth.rs`: an
add-on that may load one other and pass on nothing loaded `approval` and refused every tool
call of the agent, in every session (*What is missing*, 34).

**The form tried.** `WasmRuntime::with_declared_guards` (`crates/corduroy-wasm`). When it is
on, each add-on carries the points it was declared to guard (`WasmAddOn::guarding`, from
`Load::guards`), and `register_gate` refuses one that answers for any other point as it
starts, with `corduroy_core::add_on::undeclared`, beside the check that a gate does not hold
what it decides. An add-on never declared may guard nothing. One loaded by an add-on is
declared to guard what its loader may and no more, and the `add-on/load` request shows the
gates that list as `guards` before anything is loaded. An `[[add-ons]]` entry says it with
`gates = ["tool/call"]`, the name H7 chose; the switch `guards = "declared"` puts the
runtime in the place of the reference add-on host, and in the one packages are loaded by.
The default agent's `approval` and `inspect` list `tool/call`, which changes nothing while
the switch is off.

Beside it, with no switch, every `add-on/load` request (and `add-on/requested`) names the
loads that led to it, top first, as `loaders` (`Load::loaders`), so that a gate can bound
how deep loads go with nothing kept of its own (*What is missing*, 35).

**Try it.** `cargo nextest run --test plugin_depth guard`,
`cargo nextest run -p corduroy-cli --test read_again guards`, and
[T32](trials.md#t32-a-guard-declared-before-it-starts).

**What building it answered.**

- *No interface was needed.* The world is unchanged: the points an add-on answers with at
  `activate` are checked against what the host was told, at the moment an import without a
  grant and a gate at an undeclared point are already refused.
- *The shipped guards fit.* Two lines in the default agent, one for each.
- *A load an add-on makes is shown for what it may become.* The gates see `guards` before
  the load, so a gate can refuse a load that would guard, which it could not tell before.
- *The chain is the loaders' own.* Each add-on host knows the loads that led to what it
  loads, so `loaders` costs a field, and the gate that bounded depth by keeping each load's
  depth itself now keeps nothing.

**What it found.**

1. *A loader can pass on what it may guard, or nothing, and not a part of it.* The world's
   `load-request` has no field for points, so a child is declared exactly its loader's list.
   Narrowing it needs a field, which is a new function of `add-ons` (a record does not
   grow). And a loader that may pass a guard on is itself a guard, which may not import the
   capability its point decides: one declared for `tool/call` cannot also call tools.
2. *A package may guard nothing.* The manifest of [X26](#x26-packages-the-agent-writes) has
   no word for points, and the design's rule that a package that guards is asked about
   again when its code changes has nowhere to start.
3. *Guarding was one of four contributions no grant holds.* A prompt part reaches every
   session's prompt, a service name is taken by whoever registers it first, and what an
   add-on hears is [X37](#x37-what-an-add-on-hears-held-to-its-grant)'s. An add-on loaded by
   one with no authority can still put text in every session's system prompt.
4. *Without the switch the key says nothing,* and nothing says so. `corduroy check` does not
   list what each add-on guards, which D13 decided it should.
5. *Depth has no bound but a gate's.* `loaders` makes one easy to write; whether the add-on
   host has a limit of its own, as it has for a cascade of events, is not asked anywhere yet.

*Decided since.* [The operator must approve a proposed guard](design.md#who-asks-who-answers-and-who-speaks)
before it takes effect. X39 checks the points declared up front. It does not collect
that approval. Try a package from [X26](#x26-packages-the-agent-writes) that requests
`tool/call` to enforce a test requirement. Check that permission to load the package
alone cannot activate the guard, and that changing the rule requires fresh approval.

**Still to decide.** How a loader names the points a child would guard (1), and whether
`add-ons` gains a function ([E19](open-questions.md#e19-how-does-a-loader-request-approval-for-a-child-guard));
the manifest's word for a package's points (2, [H7](open-questions.md#h7-which-names-are-still-to-choose));
how to declare shared prompt contributions and service names
(3, [D14](open-questions.md#d14-how-are-shared-prompt-parts-and-service-names-authorized)); and a bound on
depth (5, [F9](open-questions.md#f9-is-how-deep-add-ons-load-add-ons-bounded)).

## X40. The harness in a web page

*For:* [P14](open-questions.md#p14-how-does-it-reach-people), where a page in a browser is
the next way to reach people; [G26](open-questions.md#g26-where-does-the-loop-get-what-a-runtime-gives),
since a browser is the runtime that gives the loop least; and
[F7](open-questions.md#f7-is-the-contract-of-every-add-on-host-written-in-the-core), since
wasmtime does not run in a browser and the add-ons need another add-on host there. The use
it was built for is teaching: a web page that runs a whole harness, offline once loaded,
where every step can be watched as an event.

**The form tried.** Three parts, none of them in the command or the `Standard`:

- `crates/corduroy-web`: the core and the loop **without the standard library** (the
  `critical-section` feature, its implementation the one thread a web page has), built for
  `wasm32-unknown-unknown` and bound to JavaScript by wasm-bindgen as `Agent`. The web page
  is the host, and hands in what an operating system gave: the model (an object whose
  `complete` takes the chat-completions shape, converted at the boundary in `chat`), the
  clock (`EventStream::with_clock` over `Date.now`), the log's store (`commit`), and
  extensions written in JavaScript (tools, prompt parts, gates; `Agent::extension`). A tool
  that answers with a promise **waits for a signal** (`call::wait_for`) named
  `<extension>/<call id>`: the run waits in the log, and once the promise settles the agent
  brings the signal and the run goes on, so nothing in the loop blocks the web page.
  Secrets are registered in the core's `Secrets` and handed out by `secretFor(name, url)`
  only after `Secrets::may_go`. JavaScript values stay on the web page's thread, held by
  number (`bridge`), so the harness's `Send + Sync` traits hold no JavaScript value.
- `web/`, the JavaScript side (`@corduroy/web`): a workspace in memory that is read both
  synchronously and through just-bash's `IFileSystem`, so `bash` (just-bash), the web
  page's file tools and the add-ons see one set of files; secrets in `sessionStorage`; the
  log in a `Storage`, which a reload opens the agent over; models (`webllm`,
  `transformersJs` and `textModel`, which offers tools in the prompt and reads
  `<tool_call>` back, `chatEndpoint`, and `simulatedEndpoint`, an API simulated inside the
  web page that wants a key); and `AddOnHost`, an add-on host on the browser's own
  WebAssembly engine. `scripts/web.sh` wraps each shipped add-on's `.wasm` in a component
  and has jco transpile it, so the add-on is the same file the command loads and nothing is
  recompiled. The host links only what was granted, checks every host call by the core's
  rule (`denied`, exported from the Rust side), records `capability/denied`, `state/set`,
  `plugin/log`, `add-on/trapped` and the rest as the reference one does, commits a call's
  writes once it returns, and never calls an add-on back while it runs.
- `web/demo/`, a page to see it: the conversation, the event stream, the workspace, a gate
  that asks before a write, and a model picker (a scripted tour with no download, or a model
  on WebGPU through WebLLM: Qwen3.5 0.8B, Qwen3 0.6B, LFM2.5 1.2B).

**Try it.** `scripts/web.sh`, then `cd web && npm test` (the WebAssembly and the
JavaScript in Node) and `node test/browser.mjs` (the demo in Chromium); serve `web/` and
open `demo/index.html`. The `Web` workflow does the same on every change and keeps
`corduroy-web.tar.gz` as an artifact; each commit's release on main carries it.

**What building it answered.**

- *The core and the loop run in a browser unchanged.* Not one line of either was changed:
  the build without `std` that a microcontroller uses is the one a browser needs, since on
  `wasm32-unknown-unknown` the standard library's clock and threads compile and then panic.
- *A tool that answers later needs nothing new.* The signal a child session's tool waits
  for carries a promise as well: each `bash` command is a `tool/wait` and a `signal` in the
  log, and a reload in the middle of one would leave a run that waits, as a crash does.
- *Grants, gates, secrets held to host names and the record work as on a desktop,* checked
  by the core's own code: the same `capability/denied` for a path outside a grant, the same
  ask and answer, the same refusal of a key for another host name.
- *The shipped add-ons run on the browser's engine as they are.* `search`, `todo`, `today`
  and `pi_tools`' file tools were driven through the loop; `todo`'s list, kept as
  `state/set` events, was read back by an instance started afresh over the same log.

**What it found.**

1. *The contract of an add-on host is behind `std`.* `AddOnHost`, `Load`, `Loaded`,
   `resolve`, `protects` and `scope_key` use `PathBuf` and threads, so a build without the
   standard library cannot implement the trait or call the path rules. The web page's add-on
   host plugs its add-ons in as an extension's parts and writes the rest again in
   JavaScript: naming, the `state` store rebuilt from events, the queue of what an add-on
   hears, traps and restarts. Only the grant check is the core's.
2. *A synchronous host call cannot reach what answers with a promise.* `kernel` is linked
   and answers `unavailable`, so `pi_tools`' `bash` and `lean_shell` do not work, while
   `bash` as a tool of the web page's does, by waiting for a signal. A kernel cell that could
   wait, or the browser's JavaScript Promise Integration (not in every browser), would close
   it. The same holds for `llm` and `http`, not offered here.
3. *Without `std` the loop has no timer.* The bound on a tool call is not kept, and work
   that blocks runs in place, on the web page's one thread; a tool of the web page's that
   is slow and synchronous freezes it. This is G26's trait, met. *Since X41*, a run's time
   limit is kept between steps by the event stream's clock (`maxSeconds`); a model that is
   slow to answer is still the web page's to cut.
4. *Small models in a browser speak tools as text.* WebLLM offers function calling for few
   models, so tools are offered in the system prompt in the form Qwen's and Hermes' chat
   templates teach and read back from `<tool_call>` blocks and `<think>`. That is the
   provider's business, at the boundary, and needed nothing of the loop.
5. *The web page records an add-on's events through the host.* `Agent::record` commits
   events as any plugin the web page names, which a trusted web page may do and an
   untrusted one should not ([C8](open-questions.md#c8-who-may-emit-which-topics)).
6. *What a web page must hold is large.* The harness is 1.3 MB of WebAssembly before
   `wasm-opt`, the shipped add-ons 6 MB transpiled, just-bash 1.2 MB, WebLLM 6.8 MB (fetched
   only for a model on WebGPU), and a model of 0.6 to 1.2 billion parameters about half to
   one gigabyte, kept in the browser's cache after the first load.

**Since: what a second web page needed.** Moving the workbench (the web page of
[X41](#x41-errands-a-tools-work-done-by-the-host)) onto `Agent` asked for what it had
written in its own glue, each added to `Agent` and tested from `web/`:

- *Tools that answer with a promise are errands.* `settled` carries them out with
  `Harness::carry_out`, one extension at a time; `bridge` holds only each call's promise,
  under its signal. A tool that answers at once still does not wait.
- *A step's calls overlapped.* A tool's `run` is called when the model's call is made, and
  the step makes its calls one after another without waiting for a promise, so a `write`, an
  `edit` of the same file and a `bash` that reads it all began at once. A tool marked
  `errand: true` only waits when called, and `run` is called as the agent carries it out,
  one at a time in the order asked: what `errand::tool` gives a host in Rust.
- *A reload no longer leaves a run waiting for ever.* `continueRun()` takes a session on
  where the log left it: a call still waiting on a promise lost with the web page is made
  again if its tool says `replaySafe`, and fails otherwise, with a reason the model is told.
- *The run's budgets and a tool's.* `maxSeconds` and `maxOutputTokens` beside `maxTurns`
  (the second needs the reply's `usage.completion_tokens`; any of them may be 0); `resultTokens` and `keep` on a
  tool, which hold its result, a promise's included, to that budget.
- *The live channel.* `watch(session, fn)` and `unwatch`: what the model is writing
  (`record::shown`), never recorded, so a web page shows a reply as it comes without
  writing every piece into its log. `Shown::new` was added to the loop to test it.
- *A retry is told.* The provider's `complete(request, onPiece, onRetry)`: `onRetry(why)`
  records `model/retry` and voids what the live channel showed, for a web page that makes
  the request again on another device.

**Still to decide.** Whether a browser is a platform 1.0 says anything of
([H10](open-questions.md#h10-which-platforms-does-10-promise)); whether the contract of an
add-on host moves out from behind `std` (1); whether a kernel cell may wait (2); and the
trait G26 asks for (3).

## X41. Errands: a tool's work done by the host

*For:* [G29](open-questions.md#g29-how-does-a-tool-do-work-that-outlasts-its-call), whose
direction asks whether the loop gives a host "stay with a run that waits for a signal" or
each host writes it; and [G26](open-questions.md#g26-where-does-the-loop-get-what-a-runtime-gives),
since a host whose tools answer later (a web page) cannot run them where the loop calls a
tool.

**Found by reading** a second web page built on the loop (the "workbench", outside this
repository), against three logs of a small model (LFM3 1.7B, in the browser) driving it.
Its glue and [X40](#x40-the-harness-in-a-web-page)'s `corduroy-web` had each written the same
driver, about thirty lines apiece: a tool that waits for `<plugin>/<call id>` and notes what
it was asked in memory, then a loop that takes the note, does the work, brings the signal
and does it again until nothing waits. The workbench's copy also cut each result to
`call::budget` by hand, and brought a failure as `ok` with the text `Tool failed: …`, so the
model, and the log, were told that a refused write had worked; the model then told the
person it had deleted `corduroy.toml`, which the web page had refused.

**The form tried.** `corduroy_harness::errand`, in the loop, off unless a host makes a tool
with it:

- `errand::tool(spec, owner)`: a tool that only waits for the signal `<owner>/<call id>`.
- `Harness::errands(owner, &outcome)`: the calls of a waiting outcome that wait so, each an
  `Errand` (session, call, tool, the model's input, signal), in the order the model asked.
  Read from the log, not kept in memory.
- `Harness::carry_out(owner, outcome, work)`: does each errand with the host's `work` (an
  `async` function giving the result as text or why it failed; not held to `Send`), brings
  it as `signal` or `signal_failed`, and goes on until the run waits for none of them.

`tests/errands.rs` holds it.

**What building it answered.**

1. *The driver is the loop's to give.* A host's tool becomes one line and its driver one
   call; the trail, the failure as an error and the result's bound are the harness's.
2. *A result a signal brings was not held to its call's budget.* The bound was applied to
   the placeholder, and the signal's payload then took its place whole, so any call that
   waited (a child session's answer, a connected harness's) could put as much as it liked
   before the model. Mended for every wait, not only errands: `tool/wait` records the
   call's `budget` and `keep`, the conversation rebuilt from the log cuts what the signal
   brought to it, and the `tool/result` says `budget` and `cut`. The share of a step's
   results together is not applied to it.
3. *Read from the log, an errand outlives the process.* A web page reloaded in the middle of
   one opens the log again and finds it still to do, where a note in memory (a promise) is
   lost and the run waits for ever.

**What it found.**

1. *An errand found again after a reload may have been done already.* Nothing says whether
   the work began; `work` decides, as `continue_run` decides for a call that started and
   did not finish (by `replay_safe`). The errand does not carry the tool's `replay_safe`.
2. *A tool that can answer at once still waits.* `corduroy-web`'s tools call the web page's
   function inside the call and wait only when it returns a promise; an errand always waits,
   which costs a `tool/wait` and a `signal` per call in the log.
3. *Errands are done one at a time*, in the order asked. Doing them side by side is
   [G25](open-questions.md#g25-may-a-loop-run-the-calls-of-one-step-side-by-side)'s.

**Since.** `corduroy-web`'s driver (`settled`) is moved onto it, keeping its own tools:
they call the web page's function inside the call and wait, by the errand's signal, only
when it returns a promise, which answers (2) for a host that can tell. It answers (1) by
`replay_safe`: after a reload a waiting call is made again only if its tool says so (X40).
One thing it met: `carry_out` takes one owner, so a host with several (one per extension)
loops over them until none has an errand left.

*Decided since* (11 December 2026): (1) is answered as `corduroy-web` answers it, by the
tool's `replay_safe` (G29). Made to match since: `Errand::replay_safe` is the tool's, as
it is plugged in when the errand is read.

*Decided since* (12 December 2026): the loop gives this, in this form
([What an extension can reach](design.md#what-an-extension-can-reach)), and `errand` is no
longer marked as a prototype. Made to match since: a host answers an errand it no longer
has as interrupted (`errand::Undone::interrupted`), and the call's `tool/result` says
`interrupted`; and a signal brings blocks (`errand::Done` from a `ToolOutput`). The entry
stays until one thing matches: `carry_out` takes one owner, so a host with several loops
over them.

## X43. A bound on steps that ask the model nothing

*For:* [G33](open-questions.md#g33-what-bounds-a-runs-steps), and line 32 of
[What is missing](#what-is-missing): `max_turns` counts the model's answers and
`max_output_tokens` what it wrote, so a step that never asks the model is bounded by
neither, and without `max_seconds` a run of them goes on for ever. G33's direction is a
bound the harness keeps outside any loop. This is that.

**The form tried.** `Harness::with_step_limit(steps)` (the switch `step_limit`), off unless
the host sets it. The harness's driver (`drive_once`, `src/harness.rs`), which takes every
step whichever loop it is, counts the steps in a row after which the session's model turns
are what they were (`Idle`). One past the bound, the step's own result is replaced by the
run's end, `End::Failed`, with a reason that names the bound and what took the last step
(an operation's name, `tools`, or the loop's own word for its part). A model turn starts
the count again, and so does a message that waited beginning the run's next part (`queue`).
Nothing is counted, and no session is read, where the bound is not set.

**Try it.** `tests/composition.rs`: `a_step_limit_ends_a_run_whose_steps_never_ask_the_model`
(an operation that always continues, ended after step 51 with a limit of 50) and
`a_step_limit_counts_again_from_each_model_turn` (three answers that each call a tool, under
a bound of one, run to the end). Or `step_limit`
([T33](trials.md#t33-a-bound-on-steps-that-ask-the-model-nothing)).

**What building it answered.**

- *It is the harness's, and small.* Some fifty lines in the driver, no change to the core,
  to `Loop` or to `Operation`: the driver already sees every step's result, and the run's
  end is a result it already records.
- *An ordinary run is far from any bound.* The standard loop takes one step between model
  turns when nothing asks (the tools), two when a gate asks and is answered, three with a
  compaction: the second test runs a whole run under a bound of one. A default in the
  tens stops nothing meant, and the held-down test, with none set, still passes.

**What it found.**

1. *The driver counts completed steps.* It checks the session's model turns after
   `Step::Applied`. [X34](#x34-an-answer-looked-at-before-it-is-recorded) can make several
   requests inside one step. Its own `ask_again` limit bounds those retries. The driver
   sees the kept answer and resets the count. A loop that returned an applied step after
   each discarded answer would use up its step budget instead.
2. *A run so ended is `failed`,* with a reason in words. A reader tells it from a model's
   failure only by those words, where `turn-limit`, `time-limit` and `output-limit` are
   ends of their own. A `step-limit` end would be a new word in `run/end` (an addition).
3. *The count is a drive's.* A run that waits and is taken on again begins counting again,
   which is right for a wait (something outside came) and means a run that waits on every
   step is bounded by its waits, not by this.

**Still to decide.** G33's questions: whether the bound is on by default, and at what
figure; whether it is an agent-file key or only the host's; and whether its end is a
status of its own.

## X44. A timer the host hands in

*For:* [G26](open-questions.md#g26-where-does-the-loop-get-what-a-runtime-gives), whose
direction is one trait the host hands the harness: run this work that blocks elsewhere,
wake me after this long, perhaps run this future. This is the second of the three alone.

**Found by reading** the workbench (a web page on the loop, outside this repository). It
keeps a run's `max_seconds` with the harness's budget (`maxSeconds`), which is looked at
between steps without `std` ([X40](#x40-the-harness-in-a-web-page), 3), and wrote a
`setTimeout` of its own around each model request (`beforeDeadline`) so that one still
being answered at the deadline was cut there.

**The form tried.** `corduroy_harness::Timer`, one method: `wake_after(after, waker)`,
implemented for any `Fn(Duration, Waker)`. `Harness::with_timer` hands one in; where a
model request races the run's time limit (`Stop::within_timed`), the harness asks the timer
to wake the request's task when the time left has passed, reads its own clock when woken
(the system's, or without `std` the event stream's), drops the request if the time is up,
and asks the timer again if it woke early. A `Bell` (a waker of the harness's own) tells a
wake of the timer's from the request's own, so the timer is asked once per wait, not once
per poll. Without one, nothing changes: the `std` build starts its thread as before. Off
unless a host hands one in; not a switch, since the command has its thread.

**Try it.** `tests/limits.rs`: `a_timer_the_host_hands_in_ends_a_request_at_the_time_limit`
(asked once, for no more than the time left, and the run ends as `time-limit`) and
`a_timer_that_wakes_early_is_asked_again`.

**What building it answered.**

- *A timer needs no clock.* The clock is handed in already (`EventStream::with_clock`), so
  the trait is only "wake me", and a host's timer that runs a little early or late costs
  a second look, not a wrong answer. The two are kept apart: the clock says what time it
  is and the timer wakes.
- *It is the loop's, and small:* a module of some eighty lines and one method on `Stop`,
  no change to the core, and the same code on both builds.

**What it found.**

1. *Dropping a request is not stopping the work behind it.* On a web page the request is a
   promise, and the workbench aborts the model's worker with an `AbortSignal` at the
   deadline; dropping the future the harness holds does neither. So a timer replaces the
   web page's own only where the provider hears that its request was dropped (as a stop
   is heard through `call::on_stop`, [X32](#x32-told-of-a-stop-not-only-asking)). Read
   from the workbench and not tried: `corduroy-web` is left as it is.
2. *A tool call's bound wants the other half.* `with_tool_limit` could race a call against
   the same timer, but without `std` a tool runs where the loop runs, synchronously, and
   is not a future that can be dropped: keeping that bound needs somewhere to run work that
   blocks, the first of G26's three. The timer is not used there yet.
3. *What starts the count is still the harness's.* A run's time counts from when it is
   taken on, read from the clock at that moment (`Stop::begun`); without a clock handed in
   there is no start, and the timer is never asked.

**Still to decide.** G26's: whether the trait is one with three parts or three of one each
(this is the second alone, and stood by itself), whether the `tokio` feature becomes a
default implementation of it, and whether a provider is told that its request was dropped.

## X45. Typed settings for extension kinds

*For* [H3](open-questions.md#h3-what-of-the-harness-can-the-agent-file-set) and
[E13](open-questions.md#e13-when-is-a-value-json-text-and-when-a-typed-record).
Can a command learn the settings of whichever extensions it carries, while each
extension receives a value of its own type?

**The form tried.** The CLI owns the shape of the agent file. Each of the ten
standard kinds [registers a settings type](how-to/add-an-extension-kind.md#typed-settings)
with its builder. Serde reads that type after placeholder expansion. Schemars
describes the same fields, including their documentation and defaults. The
[command](reference/cli.md#commands) can export JSON Schema for a particular build
and check the file without opening the log or starting plugins. The core, the
plugin trait, the add-on world and the file layout stay as they were.

**What the trials showed**

- In the [registry test](../crates/corduroy-cli/src/schema.rs), a new kind
  brings a nested `style.copies` field. Its `u8` limit appears in the schema.
  Both the file check and assembly reject 256 before calling its builder.
  Replacing a kind replaces its settings too. A command can change which kinds
  it registers at runtime. Compiling a new native implementation still takes a rebuild.
- The [command test](../crates/corduroy-cli/tests/schema.rs) reports a bad
  directory, port, repetition count and unknown kind in one pass. Previously a
  number in `dir` silently selected the workspace. Valid files keep the same
  spelling. Incorrectly typed optional strings now fail.
- With `approval.wasm` and `config = { mode = "invalid-mode" }`, `check-config`
  listed the unchecked entry. `check` loaded the component, whose own parser
  named all four accepted modes. A JSON boundary can coexist with typed settings.
  A schema returned by successful activation alone would arrive too late to
  diagnose that mistake.

[X46](#x46-webassembly-add-on-settings) tries publishing settings before activation.

**Still open.** Should every native kind have to supply a type? The old `kind` registration still works, including the experimental kinds.
A shape also cannot tell whether a list of strings names tools or holds
substrings ([B26](open-questions.md#b26-how-are-tool-names-kept-apart)).
Checking references and deciding which settings belong to the harness remain
separate questions.

## X46. WebAssembly add-on settings

*For* [H3](open-questions.md#h3-what-of-the-harness-can-the-agent-file-set) and
[E13](open-questions.md#e13-when-is-a-value-json-text-and-when-a-typed-record).
Can an add-on bring its own settings to the [agent file](reference/agent-file.md#add-ons)
and tell the host what it used?

**Try it.** [T34](trials.md#t34-settings-declared-by-a-webassembly-add-on)
compares ordinary startup with `[experimental] wasm_config = true`.
Embedders opt in with `WasmRuntime::with_checked_config()`.
`check --config NAME` enables checking for one invocation. The file inspection
commands work with the switch off.

**The form tried.** The [approval add-on](../add-ons/approval/src/lib.rs)
uses one [Rust type](../add-ons/approval/src/settings.rs) three ways.

1. Its [build script](../add-ons/approval/build.rs) generates draft 7 JSON
   Schema with inline definitions in `OUT_DIR/config.json`. The guest's
   `corduroy_guest::config_schema!()` embeds it in a custom section named
   `corduroy.config.v1`. A packager must preserve this section on the outer
   module or component. The host ignores declarations in nested modules.
2. The host checks the expanded input against the declaration in the bytes it
   loads, even on a compilation cache hit. The guest deserializes the JSON
   passed to `activate` and applies its defaults. Schema defaults are editor hints.
3. The guest calls `AddOnInfo::effective_config` with the public policy it
   actually installed. This optional report travels as JSON in one named value
   called `corduroy.config.v1` in [`add-on-info.more`](../wit/corduroy.wit).
   WIT checks the record, list and strings. The [host](../crates/corduroy-wasm/src/settings.rs)
   checks the JSON against the same declaration before publishing it through
   `EffectiveConfig::get(app, name)`. The six exports stay unchanged.

Declare a closed object with `type`, `properties`, `additionalProperties: false`
and optionally `required`, `title`, `description` and the draft 7 `$schema`.
Fields can be strings, booleans, integers, arrays of those scalars or a
`oneOf` of distinct string constants. Fields accept descriptions and defaults.
Other assertions, nested tables and references are unsupported. The declaration
and report each have a 64 KiB limit. Without a declaration the guest still
handles its own input and the host publishes no report.

**What the trials showed**

- The [command tests](../crates/corduroy-cli/tests/schema.rs) rename the file
  and the instance. `schema --add-ons` learns the mode choices and
  `check-config` rejects an invalid mode without starting code. Swapping in
  `todo.wasm` at that path removes the choices and leaves the settings unchecked.
- The [host tests](../crates/corduroy-wasm/tests/capabilities.rs) run two
  instances with different policies. Disposing one removes only its report.
  Changing the declaration so the guest reports an unknown field prevents the
  gate from starting even though the input passed.

**Limits and open questions.** Only `approval` opts in so far. A report is an
untrusted snapshot at initial activation. It conveys no authority and does not
track changes or restarts after traps. Only report public fields, never
credentials. How should an add-on with required private inputs describe a
different public output? Should nested settings use a fuller schema validator?
The host can check that a tool name is a string. Whether the tool exists is
still [B26](open-questions.md#b26-how-are-tool-names-kept-apart).

## What is missing

What [X10](#x10-an-agent-built-from-the-core-and-the-loop-alone),
[X11](#x11-the-log-as-a-folder), [X12](#x12-checks-for-what-someone-else-implements),
[X20](#x20-the-agent-driven-over-the-agent-client-protocol),
[X21](#x21-another-harness-connected-as-a-plugin),
[X25](#x25-the-pages-reads-as-json-for-another-front-end), [X26](#x26-packages-the-agent-writes)
[X27](#x27-a-tool-call-that-waits-for-a-time) and [X40](#x40-the-harness-in-a-web-page)
found the core and the loop do not give
yet, gathered to be worked from. The surface was
enough to build a second kind of agent and a second store; these are the gaps that
building them met. Each is still a question or a piece of work, not a decision, and an
entry leaves this list when it is built or decided. Where a test holds a gap down, the
test fails on the day the gap closes, and is changed with the entry.

In the order they would be taken up: first what makes a run wrong or unstoppable, then
what an embedder meets early, then what is only untidy.

| | Missing | Held down by | Hangs off |
| --- | --- | --- | --- |
| 1 | **A run deadline alone cannot interrupt a blocking call.** | `as_it_stands_nothing_ends_a_tool_that_does_not_look` (`tests/embedder.rs`) | [X13](#x13-a-bound-on-a-tool-call) bounds the wait separately on Tokio. [G15](open-questions.md#g15-how-does-the-harness-bound-a-tool-call) tracks how to combine the limits and report what stopped. |
| 2 | **A read from memory loses what a store did not hand over, with no error.** Three reads answer from what the stream holds: a person's words in refusing a call and the hashes of what a model was shown (`src/session.rs`), and the page a browser is served (`corduroy-page`). | `as_it_stands_a_read_from_memory_loses_what_the_folder_did_not_hand_over` (`crates/corduroy-folder/tests/folder.rs`) | Decided, not built: the reads from memory that span the log go ([What the record promises](design.md#what-the-record-promises)) |
| 3 | **Opening a workspace reads every session's file.** The harness and the add-on host ask by topic with no session, and a store cannot tell which files hold none of one. | `as_it_stands_opening_a_harness_reads_every_sessions_file` (same file) | [C21](open-questions.md#c21-what-does-the-stream-hold-once-a-store-keeps-part-of-the-log-back), which is now this |
| 4 | **A working session cannot be told anything.** A message for a session with a run under way is refused, not kept for its next step (the queue). | `as_it_stands_a_working_session_cannot_be_told_anything` (`tests/embedder.rs`) | [G24](open-questions.md#g24-what-form-does-the-queue-take). *Tried:* the queue in the log, both ways ([X14](#x14-a-message-for-a-session-that-is-working)), off unless the host says |
| 5 | **A session handed work is its parent again:** the same prompt, model and tools. A session started with its own is decided and not built. | `a_case_is_handed_to_a_session_of_its_own` | Decided, not built: [What an extension can reach](design.md#what-an-extension-can-reach), [What a session runs on](design.md#what-a-session-runs-on) |
| 6 | **A loop cannot say something to the model as itself.** What it adds is recorded as the person's. Nor can it run a tool call of its own. | `a_loop_of_ones_own_sends_an_answer_back_before_the_run_ends` | Decided, not built: [Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks); [What waits on a decision](#what-waits-on-a-decision) |
| 7 | **A tool's input is not held to its schema.** | `as_it_stands_a_tools_input_is_not_held_to_its_schema` | Decided: it is the tool's, and stays so in the loop ([B25](open-questions.md#b25-whose-job-is-a-tools-input)). An extension that holds it for a model that needs it can be turned on ([X15](#x15-a-tools-input-held-to-its-schema)), so the test stands and is no longer a gap to close |
| 9 | **A person's message is text.** A picture reaches the model only through the journal and `take_on`. | `as_it_stands_a_picture_reaches_the_model_only_by_the_journal` | [G13](open-questions.md#g13-can-a-person-send-more-than-text). *Tried:* `Harness::run_message_in` and `corduroy run --attach` ([X19](#x19-prototypes-switched-on-from-the-agent-file)); the journal's route still works, so the test stands |
| 11 | **A store has nowhere to refuse a session id** but in a commit, which closes the stream. | `a_sessions_file_is_named_so_that_any_id_is_a_safe_name` (`crates/corduroy-folder/tests/folder.rs`) | Decided, not built: an id has a grammar, held to where a session is named ([What the record promises](design.md#what-the-record-promises)); its length is left ([C13](open-questions.md#c13-what-may-a-session-id-contain)) |
| 12 | **A store has to know two of the loop's topics, and check who wrote an event,** to keep the list of sessions and finish a removal. | `removing_a_session_deletes_its_file_and_keeps_one_started_again` | [C8](open-questions.md#c8-who-may-emit-which-topics); decided: the topics a store may be written against are those marked as contract ([What the record promises](design.md#what-the-record-promises)) |
| 13 | **An event has no duration,** so a span of a trace is from one commit to another. | `a_trace_is_built_from_the_events_alone` | [G22](open-questions.md#g22-is-the-event-stream-the-only-way-to-observe-a-run) |
| 14 | **"A batch whole or not at all" cannot be checked from outside a store,** and a provider and what a kernel starts have no check at all. | nothing: it is what the kit lacks | [A12](open-questions.md#a12-is-there-a-conformance-kit) |
| 15 | **The types an embedder names are not all in the stable set,** and four shapes it depends on are JSON text no type describes. | the `use` lines of `tests/embedder.rs` | Decided for the types: what only a host touches is not promised at 1.0 ([G5](open-questions.md#g5-which-harness-types-are-in-the-stable-set)). The shapes are still [D2](open-questions.md#d2-are-the-gate-requests-json-shapes-contract) and [E18](open-questions.md#e18-which-service-names-are-the-harnesss) |
| 16 | **A signal that arrives before its wait is recorded is dropped.** Whoever raises one has to hear the `tool/wait` first. | nothing: the connected harness waits to hear it, so that none can | Decided, not built: such a signal is kept ([What an extension can reach](design.md#what-an-extension-can-reach)). Two narrower forms of it were faults, and are mended ([X21](#x21-another-harness-connected-as-a-plugin), 1) |
| 17 | **Nothing tells an extension that runs are about to be driven** but a front end's opening, so one that is no front end registers as one. | `a_wait_an_earlier_process_left_is_answered_as_lost_when_runs_are_next_driven` (`crates/corduroy-acp/tests/connected.rs`) | no open question yet |
| 19 | **A decision point belongs to the one plugin that declared it,** so two extensions of a kind cannot both stand behind one. | nothing | [D2](open-questions.md#d2-are-the-gate-requests-json-shapes-contract) |
| 20 | **A process a kernel starts has no error stream,** so what it says when it cannot start is lost. | nothing | [B6](open-questions.md#b6-what-does-a-cell-return-and-what-can-a-spawned-process-be-given) |
| 21 | **A tool says of itself only whether it reads,** and an answer to a gate cannot say that it lasts: both are things a protocol other harnesses speak has words for. | `only_the_option_that_allows_is_a_yes`, `a_title_is_one_short_line_…` (`crates/corduroy-acp`) | [B26](open-questions.md#b26-how-are-tool-names-kept-apart), [G6](open-questions.md#g6-what-can-a-person-answer-to-an-ask) |
| 22 | **Each front end projects the log into what a person looks at itself:** sessions, runs, calls and waits, four times so far. | nothing | [P14](open-questions.md#p14-how-does-it-reach-people) ([X25](#x25-the-pages-reads-as-json-for-another-front-end), 1) |
| 23 | **A front end cannot be told when something is recorded** but by asking again: nothing an extension serves is pushed. | nothing | [P14](open-questions.md#p14-how-does-it-reach-people) ([X25](#x25-the-pages-reads-as-json-for-another-front-end), 2) |
| 24 | **A lifecycle event names a plugin and not its fiber,** so a plugin loaded again under its name cannot tell the old one's going from the new one's start. | nothing | [F4](open-questions.md#f4-does-the-plugin-tree-know-an-add-on-has-stopped) ([X26](#x26-packages-the-agent-writes), 6) |
| 25 | **A signal recorded from outside while the host continues the run reaches the model as its placeholder:** `continue_run` does not wait for a recording under way, as `take_on` does. | nothing: the scheduler raises before it answers the host | [G29](open-questions.md#g29-how-does-a-tool-do-work-that-outlasts-its-call) ([X27](#x27-a-tool-call-that-waits-for-a-time), 2) |
| 26 | **When two gates ask, the person hears one,** the first by name, so a gate that knows what is at stake can be spoken over by one that does not. | nothing | [B1](open-questions.md#b1-which-public-types-are-closed-on-purpose) (`Decision`) ([X26](#x26-packages-the-agent-writes), 1) |
| 27 | **The call a person allowed is not handed what the gate asked them,** so a yes given in another process is to a question the call cannot see. | nothing | [C15](open-questions.md#c15-can-a-person-answer-an-ask-at-add-onload), [D2](open-questions.md#d2-are-the-gate-requests-json-shapes-contract) ([X26](#x26-packages-the-agent-writes), 2) |
| 28 | **What a call returns once it has said it waits is dropped, an error included,** and a second wait of one call is dropped without a word. | nothing | [E6](open-questions.md#e6-can-an-add-ons-tool-call-wait-for-a-signal) ([X27](#x27-a-tool-call-that-waits-for-a-time), 1) |
| 30 | **A tool reached through another is asked of no gate and leaves no trail** when an extension makes the call through the `Tools` registry; through `Reach` it is asked and recorded, as an add-on's is (decided, built: [G31](open-questions.md#g31-can-a-plugin-make-a-tool-call-that-is-gated-and-recorded)) (the add-on host's `tools.call` asks the gates, with the session, and records `tool/call` and `tool/result`). So a gate is a choke point for the model's calls, not for what tools are made of. | `as_it_stands_a_nested_call_is_asked_of_no_gate_and_leaves_no_trail` (`tests/composition.rs`) | [G31](open-questions.md#g31-can-a-plugin-make-a-tool-call-that-is-gated-and-recorded) |
| 31 | **An operation cannot make a run wait.** `Next::Wait` waits only where a call already waits, and no `Effect` records a wait, so a step cannot hold a run for a person's look at a plan, a rate limit or a time without a tool call to hang it on. | `as_it_stands_an_operation_cannot_make_a_run_wait` (same file) | [G32](open-questions.md#g32-can-a-step-make-a-run-wait) |
| 32 | **A run's steps have no bound,** only its model turns and its time: an operation that does something on every step keeps a run going under any `max_turns`, and with no `max_seconds` for ever. | `as_it_stands_steps_that_never_ask_the_model_are_not_bounded_by_the_turn_limit` (same file) | [G33](open-questions.md#g33-what-bounds-a-runs-steps). *Tried:* a bound the harness keeps on steps in a row that ask the model nothing ([X43](#x43-a-bound-on-steps-that-ask-the-model-nothing)), off unless asked for |
| 33 | **A kernel is one for the whole agent,** so two sessions that use it share its state, as one shell's working directory. | `as_it_stands_sessions_share_one_kernel_and_its_state` (same file) | Decided, not built: [a kernel serves sessions](design.md#what-an-extension-can-reach) |
| 34 | **Guarding is not granted.** An add-on that may load one other and pass on nothing can load a gate over every tool call of the agent, in every session: what an add-on contributes (gates, prompt parts, services, subscriptions) is not held to its loader's grants, only what it reaches is, and nothing the gates are shown at `add-on/load` says the add-on will guard ([D14](open-questions.md#d14-how-are-shared-prompt-parts-and-service-names-authorized) for prompt parts and services). | `as_it_stands_an_add_on_holding_no_authority_can_load_a_guard_over_every_tool_call` (`tests/plugin_depth.rs`) | Decided, not built: a guard is said up front and one that answers for a point it did not list is refused ([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)); [D13](open-questions.md#d13-how-do-session-grants-narrow-event-delivery) for subscriptions. *Tried:* guards held to the entry's `gates` ([X39](#x39-a-guard-declared-before-it-starts)), off unless switched on; prompt parts and services are still not held |
| 35 | **Nothing bounds how deep add-ons load add-ons** but the names an `add-ons` grant reaches: one granted `*` passes on `*`, and a chain twelve deep loads. A gate can bound it: every `add-on/load` request names the loads that led to it as `loaders` ([X39](#x39-a-guard-declared-before-it-starts)), and `a_gate_can_bound_how_deep_loads_go_from_the_loaders_it_is_shown` does. | `as_it_stands_nothing_but_the_names_granted_bounds_how_deep_loads_go` (same file) | [F9](open-questions.md#f9-is-how-deep-add-ons-load-add-ons-bounded) |
| 36 | **A loader is not told when what it loaded goes** another way (the host disposes it, or it fails to start): it still lists it, and refuses to load the name again until it unloads it. | `as_it_stands_a_loader_still_lists_a_child_the_host_unloaded` (same file) | [F4](open-questions.md#f4-does-the-plugin-tree-know-an-add-on-has-stopped) ([24](#what-is-missing)) |
| 37 | **A running add-on's grants change only by replacing it,** and a replaced or suspended loader loses what it loaded, for good: the add-ons below it are disposed and nothing loads them again, so withdrawing an extension an add-on injects takes its whole subtree. | `as_it_stands_a_loader_replaced_with_narrower_grants_loses_the_add_ons_it_loaded` (same file) | [F8](open-questions.md#f8-can-an-add-on-be-replaced-while-the-agent-runs) ([X38](#x38-an-add-on-replaced-while-the-agent-runs), 3), [E16](open-questions.md#e16-are-loads-by-an-add-on-durable) |
| 38 | **The contract of an add-on host needs the standard library.** `AddOnHost`, `Load` and the path rules (`resolve`, `protects`, `scope_key`) are behind `std`, so an add-on host in a build without it cannot implement the trait, and writes the rules again. | nothing | [F7](open-questions.md#f7-is-the-contract-of-every-add-on-host-written-in-the-core) ([X40](#x40-the-harness-in-a-web-page)) |
| 39 | **A kernel cell cannot wait,** so an add-on's `kernel` cannot reach a shell that answers later (a web page's), and `pi_tools`' `bash` does not work there. A tool of the host's that waits for a signal does. | nothing | [B6](open-questions.md#b6-what-does-a-cell-return-and-what-can-a-spawned-process-be-given), [E6](open-questions.md#e6-can-an-add-ons-tool-call-wait-for-a-signal) ([X40](#x40-the-harness-in-a-web-page)) |
| 40 | **Without the standard library no limit of time is kept but between steps,** by the event stream's clock (the one a host hands in, `EventStream::now`): a model's answer under way is not cut short, a tool call's bound is not kept, and work that blocks runs where the loop runs. | nothing | [G26](open-questions.md#g26-where-does-the-loop-get-what-a-runtime-gives) ([X40](#x40-the-harness-in-a-web-page)) *Tried:* a timer the host hands in, which cuts a model's answer at the run's time ([X44](#x44-a-timer-the-host-hands-in)); a tool call's bound is still not kept |

One of these has no open question of its own (17) and is kept here until one is written
or it is built. Lines 29 to 33 were found by `tests/composition.rs`,
which puts the primitives together two and three at a time with plugins written for the
test; the seams it found to compose are held there too. Lines 34 to 37 were found by
`tests/plugin_depth.rs`, which builds the plugin tree as deep as it goes (extensions on
extensions, one loading an add-on, add-ons loading add-ons four and twelve deep) and
changes it while the agent runs. Lines 38 to 40 were found by
[X40](#x40-the-harness-in-a-web-page), the harness in a web page. A line keeps its number, so a gap is one that was built: 8, a reply that did
not say which model wrote it, which it now may
([X18](#x18-a-second-model-when-the-first-cannot-answer)); 41, a `tool/result` written in
three places, each with its own copy of the payload, which the core now writes once
(`corduroy_core::tool::result_payload`); 10, the loop's model, which was
not one an extension could ask, and is now an entry of the one registry of models
(`the_loops_model_is_one_an_extension_can_ask`); and 29, a tool called by
another, whose wait took over the outer call and dropped its answer: a call inside a call
now cannot wait (`call::nested`), and the question of what more it should be is
[B30](open-questions.md#b30-is-a-call-made-inside-a-call-a-call-of-its-own). Where a line says *Tried*, a
prototype of one answer can be [switched on](#switching-them-on); the gap is still there
for an agent that does not, and the test that holds it down still passes. Not tried by any
of them, and so not on the list: a budget
of cost, settings for one request ([G11](open-questions.md#g11-what-can-be-set-per-request)),
and two of the proofs the freeze waits on: a confined kernel, and the test-driven pair.

## Built from decisions, and what that left open

The mechanisms below are built. The choices left alongside them still need a decision.

**The harness owns tool deadlines.** [X13](#x13-a-bound-on-a-tool-call) records a
timeout and signals cancellation. The host can bound a wait even where it cannot
confirm termination. The agent-file setting and interaction with run limits remain open.

**Layers share the standard step.** [X35](#x35-loops-that-take-one-part-of-the-step)
established ordered dispatch of pending actions. Composition by name and handling
several checks on one reply remain open.

**A grant can name one method of a service** (decided in
[What an extension can reach](design.md#what-an-extension-can-reach)). Built in the core
(`Scope::permits_part`, `Grants::check_part`) and the add-on host. A pattern that
matches a service's name speaks for every method of it, for `deny` as for `allow`.

- `:` is to be refused in a service's name and in a method's
  ([Capabilities](design.md#capabilities)). Nothing refuses one yet, so a service named `a:b` and the
  method `b` of a service `a` are one resource. `sessions`, `sessions:*` and `*` are the
  same grant, and a test says so.

**An add-on does not miss an event because it was busy** (decided in
[Events, gates and hooks](design.md#events-gates-and-hooks)). Built in the add-on host
(`crates/corduroy-wasm/src/add_on/instance.rs`): an event that arrives while the add-on is
in a call is kept and handed over when the call returns, in order.
[F6](open-questions.md#f6-how-long-does-a-sessions-instance-of-an-add-on-live) asks four
things of that queue, and the code answers each one way:

- *How many it holds:* 1024 (`Limits::missed_events`). One more and the oldest goes, with a
  `add-on/missed` event naming it.
- *What becomes of them when the instance traps:* they are kept, and the instance started
  in its place hears them.
- *When the add-on is stopped:* they are dropped.
- *Whose queue it is:* the add-on's, since there is one instance today. With an instance
  for each session it has to be said again.

**`write` and `edit` refuse a file that changed since it was read** (decided in
[What an extension can reach](design.md#what-an-extension-can-reach)). Built in `pi-tools`,
for what one instance has seen.

- The decision says "since the session last read it". An add-on learns its session only
  through the `session` capability, which `pi-tools` does not import, and importing it
  would stop every agent file there is until it granted it. So what was seen is kept in
  the instance's memory, and one instance serves every session: a change made by a shell
  command, another add-on or the person's editor is caught, and a change made by another
  session through these same tools is not. It becomes each session's own when an add-on
  has an instance for each session (F6), with no change to `pi-tools`.
- What was seen is forgotten when the instance is restarted, and then nothing is refused.
- A file is known by the path it was given under, so one file reached by two spellings is
  two files. `./a` and `a` are told to be one; a symbolic link is not.

**The command stays with a run that waits for a signal** (decided in
[What an extension can reach](design.md#what-an-extension-can-reach): leaving would end
the process, and with it the connection the reply would come on). Built in the command
(`terminal::settle`), for `run`, `continue` and the conversation, when
[a connected harness](#x21-another-harness-connected-as-a-plugin) first made such a wait
possible.

- *What it stays for:* a run with no question open that waits for signals, each of them a
  session's end or under the name of a plugin the agent has. A wait for a plugin the
  agent does not have is said, and not stayed for: nothing will ever bring it.
- *Ctrl-C* while it only waits leaves the run waiting in the log and ends the command
  with the code for waiting, as the design says. While a run is working it stops the run,
  as before.
- *It takes on whatever arrives,* for any session, and then looks how its own stands: an
  answer given on the page for another session is taken on by a `run` that was only
  waiting for its own signal.
- *The loop goes on by itself where what a run waited for came meanwhile.* A step that
  finds a run waiting and a driver that then finds nothing waiting takes another step,
  three times at most, so that a loop which says it waits and records nothing is not
  asked for ever. And an operation that stops a run to wait answers `Next::Wait`, which
  never ends the run, where `Next::Stop` ends one that nothing waits in.

**Tools are named by the add-on that offers them** (decided in
[What an extension can reach](design.md#what-an-extension-can-reach); the rest of
[B26](open-questions.md#b26-how-are-tool-names-kept-apart) is open). It was tried first as
the switch `tool_names` (X24, now gone). Built in the add-on host and the command: every
add-on's tool is registered as `<add-on>__<tool>`, and holds a bare name only where the
agent file's `[tools]` table gives it one (`todo_write = "todo__write"`), which `init`
writes for every shipped tool. A tool has one name, the bare one where it is given and its
full one otherwise, and the model, the gates, the grants and the log all see that one.
`replaces`, `WasmAddOn::replacing`, `Tools::stand_in` and the core's `Registry::replace`
went: the table is the one way a tool takes another's name, and the tool that held the
name stays, under its full one. The shipped tools lost the names they put in by hand
(`memory__save`, `todo__write`, `skills__view`, `recall__search`, `add-on-manager__load`),
and the table gives each the bare name it had (`memory_save`), so what a model is offered
and what a gate's list names did not change.

- *A swap offers both tools,* as decided: `bash = "lean-shell__bash"` leaves
  `pi-tools__bash` on offer, so the name can be moved back, unless `pi-tools`' own `tools`
  list leaves `bash` out. `init`'s comment on `lean-shell` says to; nothing checks it.

What was left of it was decided on 6 December and is built:

- *A moved name is recorded and said.* The add-on host records `tool/named` where the log
  has no record of a bare name or names another tool for it, with `was` where it moved,
  as the add-on taking it starts; the command says each move. Found: the record is the
  add-on host's, since it is what gives bare names, so it is written as the add-on applies
  and not by the command; an add-on that a reload takes out and loads again finds its own
  record and writes nothing.
- *The file is read again.* `Agent::read_again` puts in place what changed of `[[add-ons]]`
  and `[tools]`: every add-on whose entry or bare names changed is taken out first, so a
  name can pass from one to another, then loaded in the file's order. The command calls it
  before each run it drives while it stays up (`chat`, and `corduroy acp`'s runs), never
  inside one, and says what else changed and waits for a restart. Found: comparing an
  entry needs the file's types to compare (`PartialEq` on each entry); an add-on that did
  not start is tried again on every reading, which is what brings back one refused at
  `tool/name` once its gate allows.
- *The input is compared.* Where a name moves, the input schema the model was last shown
  under it (the `model/shown` of the latest `model/request` that carried it; else the
  schema of the tool that held it, if it is loaded) is compared by shape with the new
  tool's. Where they differ, the core's new point `tool/name` is asked; unlike every other
  point, no answer is a refusal, so the add-on does not start. Found: a point whose default
  is to refuse does not fit "the strictest verdict wins", which lets gates only take away;
  it is the first, and how a gate's ask there reaches a person in the command is not done.
- *An add-on is told its names* by `names.tool`, a new interface of the world that is not a
  capability: it says nothing of anything but the add-on itself, so it is linked with no
  grant, and agent files that exist need no new grant for the shipped add-ons that use it
  (`todo`, `memory`, `skills`). The JavaScript and Python SDKs accept it in their lists.
  Found: an add-on that an add-on loads gets no bare names, so it now names its tools by
  their full names, which are the ones offered.
- *A list that names nothing is said.* The command checks the shipped approval gate's
  `allow` and `deny` against the tools registered, as the agent is put together and as its
  file is read again; a `deny` entry that names no tool keeps it from driving a run, an
  `allow` one is a warning. Found: the gate is known by its component, `approval.wasm`,
  since nothing in the world says which configuration of a gate names tools.
- *It reaches add-ons only.* An MCP server's and a connected harness's tools follow the
  rule because they were written so; an extension's are bare unless it names them, and the
  table cannot give one a bare name. The core's `Tools::register` does not know which plugin
  registers.
- *A log written before names the tools of its day.* A session whose calls say `tree` is
  continued by an agent where that tool is `tree` only if the table still says so. Not
  tried.
- *Limits the model sets.* A bare name holds letters, digits, `-` and single `_`, 64 at
  most, and so does `<add-on>__<tool>`: an add-on named `my.files`, or one with `__` in its
  name, is refused when it starts, and a line of `[tools]` that breaks it when the file is
  read.

## What waits on a decision

**A call is told apart from what its work came to** (decided in
[What the record promises](design.md#what-the-record-promises), from a prototype two web
pages used). Built in the core (`Failure`, `Returned`, `result_payload`), the loop, the
WebAssembly add-on host and the web page's (`web/src/add-on-host.js`), with the import
`returned` and the shipped `bash` saying its exit status through it. Building the import
chose three things:

- *The last said holds.* An add-on may call `report` more than once during a call; the
  last report is the call's. Nothing records that it said more than one.
- *A report goes with a result.* One made during a call that returns a `tool-error` is
  dropped, as one made outside a tool call is: a failed call says why as `error`, and what
  the work came to is not asked of a call that did no work.
- *`bash` says every status, 0 included,* as a code alone. A reader can then tell a command
  that ran and exited 0 from a call that said nothing, at the cost of `"returned": {"code":
  0}` on every `tool/result` of `bash`.

A signal brings the same now, blocks included, and a host says `interrupted` of an errand it
no longer has, but only the host: `Outside::signal` and the `sessions` service still bring
text and `ok` or `failed`
([G29](open-questions.md#g29-how-does-a-tool-do-work-that-outlasts-its-call)).

**A loop from an add-on** waited on three decisions, and all three are made. It is a
service the harness asks at each step, and not a description
([What a session runs on](design.md#what-a-session-runs-on)). Telling the model what a
check found is a message recorded under the loop's own source, and running the check is a
real tool call with its trail, never a call the model is said to have made
([Who asks, who answers and who speaks](design.md#who-asks-who-answers-and-who-speaks)).
So it is to be built, and not tried: the test-driven loop first, as the service's first
user. The pair itself, two agents that differ in loop, tools and view, still waits on a
session being started with those.

E1 (what a host call can fail with) needed no prototype: it was a decision, and is built
([How the add-on world grows](design.md#how-the-add-on-world-grows)).
