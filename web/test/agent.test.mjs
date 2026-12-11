// The harness built for a web page, driven end to end in Node: the same WebAssembly and the
// same JavaScript a web page loads, with a scripted model. Run `scripts/web.sh` first.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { before, describe, test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { Bash } from "just-bash";

import {
  AddOnHost,
  Agent,
  MemoryStorage,
  SessionSecrets,
  Workspace,
  chatEndpoint,
  readText,
  scripted,
  simulatedEndpoint,
  start,
  storedEvents,
  textModel,
  workspaceTools,
} from "../src/index.js";

const dist = new URL("../dist/", import.meta.url);

before(async () => {
  await start(readFileSync(new URL("pkg/corduroy_web_bg.wasm", dist)));
});

const call = (id, name, input) => ({
  role: "assistant",
  content: "",
  tool_calls: [{ id, type: "function", function: { name, arguments: JSON.stringify(input) } }],
});
const say = (content) => ({ role: "assistant", content });
const topics = (agent) => agent.events().map((event) => event.topic);

/** The tool results the model was shown in its last request, in order. */
const shown = (model) =>
  model.asked.at(-1).messages.filter((message) => message.role === "tool").map((m) => m.content);

function withWorkspace(model, files = { "notes.md": "# Notes\n" }) {
  const workspace = new Workspace(files);
  const agent = new Agent({ provider: model, model: "scripted", system: "Be brief." });
  agent.extension("workspace", { tools: workspaceTools({ workspace, bash: new Bash({ fs: workspace }) }) });
  return { agent, workspace };
}

describe("the loop in a web page", () => {
  test("bash answers with a promise, the run waits for it, and goes on", async () => {
    const model = scripted([
      call("c1", "bash", { command: "echo hello > greeting.txt && ls" }),
      call("c2", "read", { path: "greeting.txt" }),
      say("It says hello."),
    ]);
    const { agent, workspace } = withWorkspace(model);

    const outcome = await agent.run("make a greeting");

    assert.equal(outcome.status, "finished");
    assert.equal(outcome.answer, "It says hello.");
    assert.equal(workspace.readText("greeting.txt"), "hello\n");
    const [listed, read] = shown(model);
    assert.match(listed, /^exit 0\ngreeting.txt\nnotes.md/);
    assert.equal(read, "hello\n");
    assert.equal(topics(agent).filter((topic) => topic === "tool/result").length, 2);
    assert.equal(model.asked[0].messages[0].content, "Be brief.");
    assert.deepEqual(
      model.asked[0].tools.map((tool) => tool.function.name).sort(),
      ["bash", "edit", "ls", "read", "write"],
    );
  });

  test("a tool that throws is told to the model, and the run goes on", async () => {
    const model = scripted([call("c1", "read", { path: "missing.md" }), say("No such file.")]);
    const { agent } = withWorkspace(model);

    const outcome = await agent.run("read missing.md");

    assert.equal(outcome.status, "finished");
    assert.match(shown(model)[0], /ENOENT/);
  });

  test("a gate of the web page asks, the person answers, and the call runs", async () => {
    const model = scripted([call("c1", "write", { path: "a.md", content: "A" }), say("Written.")]);
    const { agent, workspace } = withWorkspace(model);
    agent.extension("careful", {
      gate: (point, request) => (point === "tool/call" && request.tool === "write" ? { ask: "writes a file" } : null),
    });

    const waiting = await agent.run("write a.md");

    assert.equal(waiting.status, "waiting");
    assert.equal(waiting.asks[0].reason, "writes a file");
    assert.equal(workspace.existsSync("a.md"), false);

    const outcome = await agent.answer(waiting.session, waiting.asks[0].call, { allow: true });

    assert.equal(outcome.status, "finished");
    assert.equal(workspace.readText("a.md"), "A");
  });

  test("the log kept in storage opens the agent where it was", async () => {
    const storage = new MemoryStorage();
    const first = storedEvents(storage);
    const model = scripted([say("one"), say("two")]);
    const agent = new Agent({ provider: model, events: first.events, store: first });
    await agent.run("first");

    const kept = storedEvents(storage);
    assert.deepEqual(kept.events, agent.events());
    const again = new Agent({ provider: model, events: kept.events, store: kept });
    const outcome = await again.run("second");

    assert.equal(outcome.answer, "two");
    const seen = model.asked.at(-1).messages.map((message) => message.content);
    assert.deepEqual(seen, ["first", "one", "second"]);
    assert.ok(kept.events.length > first.events.length - 1);
  });

  test("events are heard as they are committed", async () => {
    const heard = [];
    const agent = new Agent({ provider: scripted([say("hi")]) });
    const listener = agent.subscribe("run/*", (event) => heard.push(event.topic));

    await agent.run("hello");
    agent.unsubscribe(listener);
    await agent.run("again").catch(() => {});

    // One run heard: the second ran after the listener was taken away.
    assert.deepEqual(heard, ["run/end"]);
  });
});

describe("what an embedder hands the agent, and what it hands back", () => {
  const tool = (name, run, more = {}) => ({ name, description: name, inputSchema: { type: "object" }, run, ...more });
  const later = (value) => new Promise((resolve) => setTimeout(() => resolve(value), 1));
  const result = (agent, call) =>
    agent.events().find((event) => event.topic === "tool/result" && event.payload.id === call)?.payload;

  test("a promise's result is held to its tool's budget, and a rejection is a failed call", async () => {
    const model = scripted([call("c1", "dump", {}), call("c2", "refuse", {}), say("ok")]);
    const agent = new Agent({ provider: model });
    agent.extension("page", {
      tools: [
        tool("dump", () => later("x".repeat(20_000)), { resultTokens: 100, keep: "tail" }),
        tool("refuse", () => Promise.reject(new Error("not allowed"))),
      ],
    });

    const outcome = await agent.run("go");

    assert.equal(outcome.status, "finished");
    const [dumped, refused] = shown(model);
    assert.ok(dumped.length < 1_000, `cut to the budget: ${dumped.length} bytes`);
    assert.equal(result(agent, "c1").cut, true);
    assert.equal(result(agent, "c2").ok, false);
    assert.match(refused, /not allowed/);
  });

  test("an errand's run is called when it is carried out: a step's calls do not overlap", async () => {
    const both = { role: "assistant", content: "", tool_calls: [
      { id: "c1", type: "function", function: { name: "first", arguments: "{}" } },
      { id: "c2", type: "function", function: { name: "second", arguments: "{}" } },
    ] };
    const order = [];
    const step = (name) => async () => {
      order.push(`${name} begins`);
      await later();
      order.push(`${name} ends`);
      return name;
    };
    const agent = new Agent({ provider: scripted([both, say("ok")]), maxTurns: 3 });
    agent.extension("page", {
      tools: [tool("first", step("first"), { errand: true }), tool("second", step("second"), { errand: true })],
    });

    const outcome = await agent.run("go");

    assert.equal(outcome.status, "finished");
    assert.deepEqual(order, ["first begins", "first ends", "second begins", "second ends"]);
  });

  test("a call that ran is told apart from one that failed and from what its work came to", async () => {
    // A prototype (G34; X42): `grep` finding nothing exits 1, and the call still succeeded.
    const model = scripted([
      call("c1", "bash", { command: "grep nothing notes.md" }),
      call("c2", "read", { path: "missing.md" }),
      say("Nothing there."),
    ]);
    const { agent } = withWorkspace(model);

    const outcome = await agent.run("look for nothing");

    assert.equal(outcome.status, "finished");
    const result = (id) =>
      agent.events().find((event) => event.topic === "tool/result" && event.payload.id === id).payload;
    assert.equal(result("c1").ok, true);
    assert.equal(result("c1").error, undefined);
    assert.deepEqual(result("c1").returned, { code: 1 });
    assert.equal(result("c2").ok, false);
    assert.equal(result("c2").error, "failed");
    assert.equal(result("c2").returned, undefined);
  });

  test("a budget of none is kept: no model request at all", async () => {
    const model = scripted([say("never")]);
    const outcome = await new Agent({ provider: model, maxTurns: 0 }).run("go");

    assert.equal(outcome.status, "turn-limit");
    assert.equal(model.asked.length, 0);
  });

  test("the run's budgets are kept: output by what each reply cost", async () => {
    const costly = {
      asked: [],
      async complete(request) {
        this.asked.push(request);
        const message = call(`c${this.asked.length}`, "noop", {});
        return { choices: [{ message, finish_reason: "tool_calls" }], usage: { completion_tokens: 60 } };
      },
    };
    const agent = new Agent({ provider: costly, maxOutputTokens: 100, maxSeconds: 60 });
    agent.extension("page", { tools: [tool("noop", () => "done")] });

    const outcome = await agent.run("go");

    assert.equal(outcome.status, "output-limit");
    assert.equal(costly.asked.length, 2);
  });

  test("a watcher is shown what the model writes, and a retry is recorded", async () => {
    const retrying = {
      async complete(request, onPiece, onRetry) {
        onPiece({ type: "text", text: "lost" });
        onRetry(new Error("WebGPU failed"));
        onPiece({ type: "text", text: "Hello" });
        await later();
        return { choices: [{ message: say("Hello"), finish_reason: "stop" }] };
      },
    };
    const agent = new Agent({ provider: retrying });
    const seen = [];
    const watcher = agent.watch(null, (shown) => seen.push(shown));

    await agent.run("hi");
    await later();
    agent.unwatch(watcher);

    assert.deepEqual(
      seen.map(({ type, text }) => (text ? `${type}:${text}` : type)),
      ["text:lost", "restarted", "text:Hello"],
    );
    assert.equal(seen[0].session, "main");
    const retry = agent.events().find((event) => event.topic === "model/retry");
    assert.equal(retry.payload.attempt, 1);
    assert.match(retry.payload.reason, /WebGPU failed/);
  });

  /** An agent whose `slow` tools never answer: the web page is loaded again meanwhile. */
  async function reloaded(replaySafe) {
    const storage = new MemoryStorage();
    const first = storedEvents(storage);
    const model = scripted([call("c1", "slow", { n: 1 })]);
    const agent = new Agent({ provider: model, events: first.events, store: first });
    agent.extension("page", { tools: [tool("slow", () => new Promise(() => {}), { replaySafe })] });
    agent.run("go");
    while (!agent.events().some((event) => event.topic === "tool/wait")) await later();

    const kept = storedEvents(storage);
    const model2 = scripted([say("done")]);
    const again = new Agent({ provider: model2, events: kept.events, store: kept });
    const made = [];
    again.extension("page", {
      tools: [tool("slow", (input) => (made.push(input), later("made again")), { replaySafe })],
    });
    return { again, made, outcome: await again.continueRun() };
  }

  test("after the web page is loaded again, a call still waiting is made again if it may be", async () => {
    const { again, made, outcome } = await reloaded(true);

    assert.equal(outcome.status, "finished");
    assert.deepEqual(made, [{ n: 1 }]);
    assert.equal(result(again, "c1").ok, true);
  });

  test("and fails, told to the model, if making it twice is not making it once", async () => {
    const { again, made, outcome } = await reloaded(false);

    assert.equal(outcome.status, "finished");
    assert.deepEqual(made, []);
    assert.equal(result(again, "c1").ok, false);
    assert.match(result(again, "c1").output ?? result(again, "c1").error, /loaded again/);
  });
});

describe("secrets in sessionStorage, and an API simulated in the web page", () => {
  const key = "sk-test-123";
  const make = (hosts) => {
    const secrets = new SessionSecrets(new MemoryStorage());
    secrets.set("model-key", key);
    const api = simulatedEndpoint({ model: scripted([say("from the API")]), key });
    let agent;
    const provider = chatEndpoint({
      url: api.url,
      fetch: api.fetch,
      key: (url) => agent.secretFor("model-key", url),
    });
    agent = new Agent({ provider });
    secrets.register(agent, "model-key", { hosts });
    return agent;
  };

  test("the key goes to the host name it lists", async () => {
    const outcome = await make(["api.model.test"]).run("hello");

    assert.equal(outcome.status, "finished");
    assert.equal(outcome.answer, "from the API");
  });

  test("and to no other, and never into the log", async () => {
    const agent = make(["elsewhere.test"]);
    const outcome = await agent.run("hello");

    assert.equal(outcome.status, "failed");
    assert.match(outcome.reason, /elsewhere|api\.model\.test/);
    assert.ok(!JSON.stringify(agent.events()).includes(key));
  });
});

describe("a model that writes text", () => {
  test("its calls and its thinking are read back from the text", () => {
    const message = readText(
      '<think>list first</think>Sure.\n<tool_call>\n{"name": "ls", "arguments": {"path": "."}}\n</tool_call>',
    );

    assert.equal(message.reasoning_content, "list first");
    assert.equal(message.content, "Sure.");
    assert.equal(message.tool_calls[0].function.name, "ls");
    assert.equal(message.tool_calls[0].function.arguments, '{"path":"."}');
  });

  test("drives the loop, with tools offered in its prompt", async () => {
    const prompts = [];
    const replies = [
      '<tool_call>{"name": "read", "arguments": {"path": "notes.md"}}</tool_call>',
      "The notes have a heading.",
    ];
    const model = textModel(async (messages, onText) => {
      prompts.push(messages);
      const text = replies.shift();
      onText(text);
      return text;
    });
    const { agent } = withWorkspace(model);

    const outcome = await agent.run("what is in notes.md?");

    assert.equal(outcome.answer, "The notes have a heading.");
    assert.match(prompts[0][0].content, /<tools>[\s\S]*"name":"read"/);
    assert.match(prompts[1].at(-1).content, /<tool_response>\n# Notes/);
  });
});

describe("add-ons on the web page's WebAssembly engine", () => {
  async function load(host, name, options = {}) {
    const folder = new URL(`add-ons/${name}/`, dist);
    const manifest = JSON.parse(readFileSync(new URL("add-on.json", folder)));
    const module = await import(pathToFileURL(fileURLToPath(new URL(`${name}.js`, folder))).href);
    const getCoreModule = (path) => WebAssembly.compile(readFileSync(new URL(path, folder)));
    return host.load({ name, module, getCoreModule, requires: manifest.requires, ...options });
  }

  function hosted(model, files) {
    const { agent, workspace } = withWorkspace(model, files);
    return { agent, workspace, host: new AddOnHost({ agent, workspace }) };
  }

  test("the shipped search add-on reads the workspace within its grant", async () => {
    const model = scripted([
      call("c1", "search__grep", { pattern: "corduroy" }),
      call("c2", "search__grep", { pattern: "x", path: "/etc" }),
      say("done"),
    ]);
    const { agent, host } = hosted(model, { "a.md": "corduroy\n", "b.md": "velvet\n" });
    await load(host, "search", { grants: { "fs-read": ["/work", "/work/**"] } });

    await agent.run("search");

    const [found, refused] = shown(model);
    assert.match(found, /a\.md:1:corduroy/);
    assert.doesNotMatch(found, /velvet/);
    assert.match(refused, /denied|not granted|fs-read/);
    const denied = agent.events().find((event) => event.topic === "capability/denied");
    assert.equal(denied.payload.capability, "fs-read");
    assert.equal(denied.payload.resource, "/etc");
  });

  test("todo keeps its list on the stream, and a new instance reads it back", async () => {
    const model = scripted([
      call("c1", "todo__write", { content: "- [ ] build" }),
      call("c2", "todo__read", {}),
      say("done"),
    ]);
    const { agent, workspace } = hosted(model);
    await load(new AddOnHost({ agent, workspace }), "todo", { grants: { state: true, session: true } });

    await agent.run("plan");

    assert.match(shown(model)[1], /- \[ \] build/);
    const set = agent.events().find((event) => event.topic === "state/set");
    assert.equal(set.source, "plugin:todo");

    // Another page's agent, opened over the same events, with the add-on loaded afresh.
    const next = scripted([call("c3", "todo__read", {}), say("still there")]);
    const reopened = new Agent({ provider: next, events: agent.events() });
    await load(new AddOnHost({ agent: reopened, workspace }), "todo", { grants: { state: true, session: true } });
    await reopened.run("what was the plan?");
    assert.match(shown(next).at(-1), /- \[ \] build/);
  });

  test("pi-tools' file tools work, its bash says the kernel is unavailable", async () => {
    const model = scripted([
      call("c1", "pi_tools__read", { path: "notes.md" }),
      call("c2", "pi_tools__bash", { command: "ls" }),
      say("done"),
    ]);
    const { agent, host } = hosted(model);
    await load(host, "pi_tools", {
      grants: { "fs-read": ["/work/**"], "fs-write": ["/work/**"], kernel: ["*"] },
    });

    await agent.run("read the notes");

    const [read, bash] = shown(model);
    assert.match(read, /# Notes/);
    assert.match(bash, /unavailable|synchronous/);
  });

  test("an add-on that needs what it was not granted never starts", async () => {
    const { host } = hosted(scripted([]));

    await assert.rejects(load(host, "search"), /needs `fs-read`, which it was not granted/);
    await assert.rejects(load(host, "fetch", { grants: { http: ["*"] } }), /needs `http`, which this web page's add-on host does not offer/);
  });

  test("today's prompt part and clock reach the model", async () => {
    const model = scripted([call("c1", "today__now", {}), say("done")]);
    const { agent, host } = hosted(model);
    await load(host, "today", { grants: { clock: true } });

    await agent.run("what time is it?");

    assert.match(model.asked[0].messages[0].content, /\d{4}-\d{2}-\d{2}/);
    assert.match(shown(model)[0], /\d{2}:\d{2}/);
  });
});
