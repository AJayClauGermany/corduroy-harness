// The demo page: an agent in the web page, to see how a harness fits together.
//
// Everything here is the web page's: the model, the files, the shell, the secrets, the log. The
// harness (WebAssembly) runs the loop, records each step and asks the gates. Switching the
// model opens a new agent over the same log, which is all a restart is.

import { Bash } from "just-bash";
import {
  AddOnHost,
  Agent,
  SessionSecrets,
  Workspace,
  chatEndpoint,
  loadBuilt,
  simulatedEndpoint,
  start,
  storedEvents,
  webllm,
  workspaceTools,
} from "../src/index.js";

const $ = (id) => document.getElementById(id);
const ADD_ONS = new URL("../dist/add-ons/", import.meta.url);
const API_KEY = "demo-key";
const STARTER = {
  "README.md": "# A project\n\nA small project to try the agent on.\n",
  "notes.md": "# Notes\n\nTODO: write a summary of the project.\nTODO: list the files.\n",
  "src/main.js": 'console.log("hello from the workspace");\n',
};

const storage = globalThis.sessionStorage;
const secrets = new SessionSecrets(storage);
const store = storedEvents(storage);
const saved = storage.getItem("corduroy.workspace");
const workspace = new Workspace(saved ? JSON.parse(saved) : STARTER);
workspace.watch(() => {
  storage.setItem("corduroy.workspace", JSON.stringify(workspace.snapshot()));
  showFiles();
});
const bash = new Bash({ fs: workspace, cwd: workspace.root });

let agent;
let engine;
let running = false;

// -- The model. --

const call = (name, input) => ({
  role: "assistant",
  content: "",
  tool_calls: [{ id: `tour-${crypto.randomUUID()}`, type: "function", function: { name, arguments: JSON.stringify(input) } }],
});

/** A scripted model that walks through the parts: a shell, an add-on, state, a gate. */
function tour() {
  const steps = [
    () => call("bash", { command: "ls -R && grep -c TODO notes.md" }),
    () => call("search__grep", { pattern: "TODO" }),
    () => call("todo__write", { content: "- [ ] write summary.md\n- [ ] list the files" }),
    () => call("write", { path: "summary.md", content: "# Summary\n\nA README, notes and one script.\n" }),
    (request) => ({
      role: "assistant",
      content: `Done. I listed the files with bash, found the TODOs with the search add-on, kept a plan with the todo add-on and wrote summary.md (${request.messages.filter((m) => m.role === "tool").length} tool results so far).`,
    }),
  ];
  return {
    async complete(request, onPiece) {
      const lastUser = request.messages.findLastIndex((message) => message.role === "user");
      const step = request.messages.slice(lastUser).filter((message) => message.role === "assistant").length;
      const message = steps[Math.min(step, steps.length - 1)](request);
      for (const word of (message.content || "").split(/(?<= )/)) {
        await new Promise((resolve) => setTimeout(resolve, 25));
        onPiece({ type: "text", text: word });
      }
      return { choices: [{ message }] };
    },
  };
}

async function model(choice) {
  if (choice === "tour") return tour();
  if (!navigator.gpu) throw new Error("WebLLM needs WebGPU, which this browser does not offer");
  const { CreateMLCEngine } = await import("../dist/vendor/web-llm/index.js");
  engine?.unload?.();
  engine = await CreateMLCEngine(choice, {
    initProgressCallback: (progress) => {
      $("status").textContent = progress.text;
    },
  });
  return webllm(engine);
}

/** The model as it is reached: directly, or through an API simulated in the web page. */
function reached(underlying) {
  if (!$("through-api").checked) return underlying;
  const api = simulatedEndpoint({ model: underlying, key: API_KEY });
  return chatEndpoint({ url: api.url, fetch: api.fetch, key: (url) => agent.secretFor("model-key", url) });
}

/** Tell the web page the pieces of the answer as they come, as well as the harness. */
function shown(provider) {
  return {
    complete(request, onPiece) {
      let line;
      return provider.complete(request, (piece) => {
        if (!piece.text) return onPiece(piece);
        line ??= message("assistant", "");
        line.textContent += piece.text;
        if (piece.type === "thinking") line.className = "thinking";
        onPiece(piece);
      });
    },
  };
}

// -- The agent: opened over the log kept in sessionStorage. --

async function open() {
  $("status").textContent = "opening…";
  const provider = shown(reached(await model($("model").value)));
  agent?.free();
  agent = new Agent({
    provider,
    model: $("model").value,
    system: "You work on the files in /work. Use the tools. Be brief.",
    events: store.events,
    store,
    maxTurns: 12,
  });
  secrets.register(agent, "model-key", { hosts: ["api.model.test"] });
  agent.extension("workspace", {
    tools: workspaceTools({ workspace, bash }),
    gate: (point, request) =>
      $("careful").checked && point === "tool/call" && ["write", "edit"].includes(request.tool)
        ? { ask: `${request.tool} changes ${request.input?.path}` }
        : null,
  });
  const host = new AddOnHost({ agent, workspace });
  const plugins = [];
  for (const [name, grants] of [
    ["search", { "fs-read": ["/work", "/work/**"] }],
    ["todo", { state: true, session: true }],
    ["today", { clock: true }],
  ]) {
    try {
      const info = await loadBuilt(host, ADD_ONS, name, { grants });
      plugins.push(`add-on ${name}: ${info.tools.map((tool) => tool.name).join(", ")} · grants ${JSON.stringify(grants)}`);
    } catch (error) {
      plugins.push(`add-on ${name}: not loaded (${error.message})`);
    }
  }
  const described = agent.describe();
  $("plugins").replaceChildren(
    ...[`extension workspace: ${described.tools.filter((t) => !t.includes("__")).join(", ")}`, ...plugins].map(item),
  );
  agent.subscribe("*", (event) => queueMicrotask(() => showEvent(event)));
  $("events").replaceChildren();
  for (const event of agent.events()) showEvent(event);
  $("status").textContent = `ready · ${store.events.length} events in the log`;
}

// -- What the web page shows. --

function item(text) {
  const li = document.createElement("li");
  li.textContent = text;
  return li;
}

function message(kind, text) {
  const li = item(text);
  li.className = kind;
  $("messages").append(li);
  li.scrollIntoView({ block: "end" });
  return li;
}

function showEvent(event) {
  const li = document.createElement("li");
  li.innerHTML = `<span class="id"></span> <span class="topic"></span> <span class="source"></span><pre></pre>`;
  li.querySelector(".id").textContent = event.id;
  li.querySelector(".topic").textContent = event.topic;
  li.querySelector(".source").textContent = `${event.source}${event.session ? ` · ${event.session}` : ""}`;
  li.querySelector("pre").textContent = JSON.stringify(event.payload, null, 2);
  li.onclick = () => li.classList.toggle("open");
  $("events").append(li);
  li.scrollIntoView({ block: "end" });
  if (event.topic === "tool/result") {
    const output = event.payload.output ?? JSON.stringify(event.payload);
    message("tool", `${event.payload.tool ?? "tool"} → ${String(output).slice(0, 400)}`);
  }
}

function showFiles() {
  const files = Object.keys(workspace.snapshot()).sort();
  $("files").replaceChildren(
    ...files.map((path) => {
      const li = item(path);
      li.onclick = () => {
        $("file").textContent = workspace.readText(path);
      };
      return li;
    }),
  );
}

async function settle(outcome) {
  $("asks").replaceChildren();
  if (outcome.status !== "waiting" || !outcome.asks?.length) {
    $("status").textContent = `${outcome.status}${outcome.reason ? `: ${outcome.reason}` : ""}`;
    return;
  }
  for (const ask of outcome.asks) {
    const box = document.createElement("div");
    box.className = "ask";
    box.textContent = `${ask.gate} asks: ${ask.reason} `;
    for (const [label, answer] of [["Allow", { allow: true }], ["Deny", { deny: "not now" }]]) {
      const button = document.createElement("button");
      button.textContent = label;
      button.onclick = async () => settle(await agent.answer(ask.session, ask.call, answer));
      box.append(button);
    }
    $("asks").append(box);
  }
  $("status").textContent = "waiting for your answer";
}

$("prompt").onsubmit = async (submitted) => {
  submitted.preventDefault();
  const text = $("text").value.trim();
  if (!text || running) return;
  $("text").value = "";
  message("user", text);
  running = true;
  $("stop").disabled = false;
  $("status").textContent = "working…";
  try {
    await settle(await agent.run(text));
  } catch (error) {
    $("status").textContent = error.message;
  } finally {
    running = false;
    $("stop").disabled = true;
  }
};

$("stop").onclick = () => agent.stop();
$("key").value = secrets.get("model-key");
$("key").onchange = () => secrets.set("model-key", $("key").value);
$("model").onchange = () => open().catch((error) => ($("status").textContent = error.message));
$("through-api").onchange = $("model").onchange;
$("reset").onclick = () => {
  store.clear();
  storage.removeItem("corduroy.workspace");
  location.reload();
};

await start();
showFiles();
await open();
