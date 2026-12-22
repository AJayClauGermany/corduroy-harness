// An add-on host on the browser's own WebAssembly engine.
//
// The add-ons are the same `.wasm` files the command loads. The build wraps each in a
// component and has jco transpile it (`scripts/web.sh`): JavaScript that instantiates the
// component's core modules on the web page's `WebAssembly` and calls its exports. Nothing is
// recompiled. What this host adds is what `corduroy-wasm` adds around wasmtime:
//
// * only the capabilities an add-on was granted are linked, and one that imports a
//   capability it was not granted, or one this host does not offer, never starts;
// * every host call is checked against the grant by the core's own rule (`denied`, from
//   the Rust side), and a refusal is recorded as `capability/denied`;
// * an add-on is never called back into while it runs: events it hears wait until its call
//   returns, and what it records (`state/set`, `plugin/log`, its own events) is committed
//   once the call returns, and dropped if it trapped;
// * a trap ends the instance, not the add-on: the next call finds it started again, up to
//   `restarts` times, and then it stays stopped (`add-on/trapped`, `add-on/restarted`,
//   `add-on/stopped`).
//
// Its tools, prompt part and gate are plugged in as a plugin named after the add-on, through
// the same `agent.extension` the web page's own extensions use: an add-on host is an extension.
//
// What it does not offer yet: `kernel` is linked but answers `unavailable` (a cell is a
// synchronous call, and the web page's shell answers with a promise), and `tools`, `service`,
// `add-ons`, `llm`, `secret`, `http` and `log-read` are not offered at all.

import { denied, served } from "../dist/pkg/corduroy_web.js";

/** The capabilities this host offers, and the two interfaces linked with no grant. */
export const OFFERED = [
  "fs-read",
  "fs-write",
  "kernel",
  "events",
  "log",
  "clock",
  "random",
  "state",
  "session",
];
const UNGRANTED = ["names", "returned", "types"];
const MAX_LOG = 4096;
const MAX_HEARD = 256;
const VERSION = "0.1.0";

/** A host error, as the add-on world's `host-error` variant: jco returns it when thrown. */
const hostError = (tag, val) => ({ tag, val });

function errorOf(error) {
  switch (error?.code) {
    case "ENOENT":
      return hostError("not-found", error.message);
    case "EEXIST":
      return hostError("exists", error.message);
    case "EISDIR":
    case "ENOTDIR":
    case "ENOTEMPTY":
      return hostError("invalid", error.message);
    default:
      return hostError("failed", String(error?.message ?? error));
  }
}

function base64(bytes) {
  let text = "";
  for (const byte of bytes) text += String.fromCharCode(byte);
  return btoa(text);
}

/** An event as the add-on world's `event` record. */
function heard(event) {
  return {
    id: BigInt(event.id),
    time: BigInt(event.time),
    session: event.session ?? undefined,
    source: event.source,
    cause: event.cause == null ? undefined : BigInt(event.cause),
    topic: event.topic,
    payload: typeof event.payload === "string" ? event.payload : JSON.stringify(event.payload),
  };
}

class Running {
  constructor(host, load) {
    this.host = host;
    this.agent = host.agent;
    this.workspace = host.workspace;
    this.load = load;
    this.name = load.name;
    this.grants = load.grants;
    this.traps = 0;
    this.busy = false;
    this.heard = [];
    this.state = new Map();
    for (const event of this.agent.events()) {
      if (event.source !== `plugin:${this.name}`) continue;
      if (event.topic === "state/set") this.state.set(event.payload.key, event.payload.value);
      if (event.topic === "state/remove") this.state.delete(event.payload.key);
    }
  }

  toolName(tool) {
    return this.load.bare[tool] ?? `${this.name}__${tool}`;
  }

  // -- One call into the add-on, and what it recorded. --

  call(work) {
    if (this.stopped) throw new Error(`\`${this.name}\` trapped too often and is stopped`);
    if (!this.exports) throw new Error(`\`${this.name}\` is starting again; call it once more`);
    if (this.busy) throw new Error(`\`${this.name}\` is busy, and is never called back into`);
    this.busy = true;
    this.mine = [];
    this.harness = [];
    this.writes = new Map();
    try {
      const value = work(this.exports);
      this.kept();
      return value;
    } catch (error) {
      if (error instanceof WebAssembly.RuntimeError) {
        this.trapped(error);
        throw new Error(`\`${this.name}\` trapped: ${error.message}`);
      }
      // A declared error: the call returned, and what it recorded stands.
      this.kept();
      throw error;
    } finally {
      this.busy = false;
      if (this.heard.length) queueMicrotask(() => this.deliver());
    }
  }

  /** Commit what the call recorded: the add-on's own events, then the harness's. */
  kept() {
    for (const [key, value] of this.writes) {
      if (value === undefined) this.state.delete(key);
      else this.state.set(key, value);
    }
    if (this.mine.length) this.agent.record(`plugin:${this.name}`, this.mine);
    if (this.harness.length) this.agent.record("harness", this.harness);
  }

  trapped(error) {
    this.traps += 1;
    this.exports = undefined;
    const records = [
      { topic: "add-on/trapped", payload: { "add-on": this.name, reason: error.message, traps: this.traps } },
    ];
    if (this.traps > this.host.restarts) {
      this.stopped = true;
      records.push({ topic: "add-on/stopped", payload: { "add-on": this.name, traps: this.traps } });
    }
    this.agent.record("harness", records);
    if (!this.stopped) {
      this.start()
        .then(() =>
          this.agent.record("harness", [
            { topic: "add-on/restarted", payload: { "add-on": this.name, attempt: this.traps } },
          ]),
        )
        .catch(() => {
          this.stopped = true;
        });
    }
  }

  session() {
    return served()?.session ?? undefined;
  }

  draft(topic, payload) {
    return { topic, payload, session: this.session() };
  }

  check(capability, resource) {
    const why = denied(this.grants, capability, resource);
    if (!why) return;
    const call = served()?.call;
    this.harness.push(
      this.draft("capability/denied", {
        "add-on": this.name,
        capability,
        resource,
        ...(call ? { call } : {}),
      }),
    );
    throw hostError("denied", why);
  }

  path(capability, path) {
    const resolved = this.workspace.resolve(path);
    this.check(capability, resolved);
    return resolved;
  }

  // -- The host interfaces, one for each capability. --

  imports() {
    const interfaces = {
      types: {},
      names: { tool: (tool) => this.toolName(tool) },
      // What the work of the tool call being served came to: kept for the call's result.
      returned: {
        report: (code, success) => {
          if (served()?.call === undefined) return;
          this.returned = {
            ...(code === undefined ? {} : { code: Number(code) }),
            ...(success === undefined ? {} : { success }),
          };
        },
      },
      "fs-read": {
        read: (path) => {
          const at = this.path("fs-read", path);
          try {
            return this.workspace.readText(at);
          } catch (error) {
            throw errorOf(error);
          }
        },
        list: (path) => {
          const at = this.path("fs-read", path);
          try {
            return this.workspace.list(at);
          } catch (error) {
            throw errorOf(error);
          }
        },
      },
      "fs-write": {
        write: (path, contents) => {
          const at = this.path("fs-write", path);
          try {
            this.workspace.writeText(at, contents);
          } catch (error) {
            throw errorOf(error);
          }
        },
        remove: (path) => {
          const at = this.path("fs-write", path);
          try {
            if (this.workspace.statSync(at).isDirectory) throw hostError("invalid", `${at} is a directory`);
            this.workspace.removeSync(at);
          } catch (error) {
            throw error?.tag ? error : errorOf(error);
          }
        },
      },
      kernel: {
        exec: (kernel) => {
          this.check("kernel", kernel);
          throw hostError(
            "unavailable",
            "a kernel cell is a synchronous call, and the web page's shell answers with a promise: use the web page's `bash` tool",
          );
        },
      },
      events: {
        emit: (topic, payload) => {
          if (topic.startsWith("state/")) {
            throw hostError("denied", "`state/*` is written through the `state` capability");
          }
          if (topic === "message") {
            throw hostError("denied", "only the harness writes a `message`");
          }
          this.check("events", topic);
          this.mine.push(this.draft(topic, payload));
        },
      },
      log: {
        write: (level, message) => {
          this.check("log", level);
          const truncated = message.length > MAX_LOG;
          this.mine.push(
            this.draft("plugin/log", { level, message: message.slice(0, MAX_LOG), truncated }),
          );
        },
      },
      clock: {
        now: () => {
          this.check("clock", "wall");
          const millis = Date.now();
          return { seconds: BigInt(Math.floor(millis / 1000)), nanoseconds: (millis % 1000) * 1_000_000 };
        },
        monotonic: () => {
          this.check("clock", "monotonic");
          return BigInt(Math.round(performance.now() * 1_000_000));
        },
      },
      random: {
        getBytes: (length) => {
          this.check("random", "secure");
          const bytes = new Uint8Array(length);
          for (let at = 0; at < length; at += 65_536) {
            crypto.getRandomValues(bytes.subarray(at, Math.min(length, at + 65_536)));
          }
          return bytes;
        },
      },
      state: {
        get: (key) => {
          this.check("state", key);
          return this.writes.has(key) ? this.writes.get(key) : this.state.get(key);
        },
        set: (key, value) => {
          this.check("state", key);
          this.writes.set(key, value);
          this.mine.push(this.draft("state/set", { key, value }));
        },
        remove: (key) => {
          this.check("state", key);
          this.writes.set(key, undefined);
          this.mine.push(this.draft("state/remove", { key }));
        },
        keys: () => {
          const keys = new Set(this.state.keys());
          for (const [key, value] of this.writes) {
            if (value === undefined) keys.delete(key);
            else keys.add(key);
          }
          return [...keys].filter((key) => !denied(this.grants, "state", key)).sort();
        },
      },
      session: {
        current: () => {
          const session = this.session();
          if (session !== undefined) this.check("session", session);
          return session;
        },
        call: () => {
          const now = served();
          if (now?.session !== undefined) this.check("session", now.session);
          return now?.call ?? undefined;
        },
        stopping: () => served()?.stopping ?? false,
        resultBudget: () => undefined,
      },
    };
    const imports = {};
    for (const capability of [...UNGRANTED, ...this.load.requires]) {
      const linked = interfaces[capability];
      if (!linked) continue;
      imports[`corduroy:add-on/${capability}`] = linked;
      imports[`corduroy:add-on/${capability}@${VERSION}`] = linked;
    }
    return imports;
  }

  async start() {
    this.exports = undefined;
    const exports = await this.load.module.instantiate(this.load.getCoreModule, this.imports());
    this.exports = exports;
    // Activated again after a trap, as the reference host does; its tools stay as they are.
    this.info = this.call((running) => running.activate(JSON.stringify(this.load.config)));
    return this.info;
  }

  // -- Events it hears, never while it runs. --

  hear(event) {
    if (this.heard.length >= MAX_HEARD) {
      // Heard inside a listener, which only tells: recorded once the commit is done.
      queueMicrotask(() =>
        this.agent.record("harness", [
          { topic: "add-on/missed", payload: { "add-on": this.name, topic: event.topic } },
        ]),
      );
      return;
    }
    this.heard.push(event);
    if (!this.busy) queueMicrotask(() => this.deliver());
  }

  deliver() {
    while (this.heard.length && !this.busy && this.exports) {
      const event = this.heard.shift();
      try {
        this.call((running) => running.onEvent(heard(event)));
      } catch {
        // A trap is recorded by `call`; an event has no one to answer.
      }
    }
  }
}

// A tool call's blocks as a web page's tool returns them, with what the add-on said the
// work came to (`returned`), if it said.
function output(content, returned) {
  if (content.length === 1 && content[0].tag === "text" && returned === undefined) return content[0].val;
  return {
    content: content.map((block) =>
      block.tag === "text"
        ? { type: "text", text: block.val }
        : { type: "image", mime_type: block.val.mimeType, data: base64(block.val.data) },
    ),
    ...(returned === undefined ? {} : { returned }),
  };
}

function verdict(answer) {
  switch (answer?.tag) {
    case "allow":
      return "allow";
    case "ask":
      return { ask: answer.val };
    default:
      return { deny: answer?.val ?? "the add-on's gate gave no verdict" };
  }
}

export class AddOnHost {
  /** A host for `agent`'s add-ons, their files in `workspace`. */
  constructor({ agent, workspace, restarts = 3 }) {
    this.agent = agent;
    this.workspace = workspace;
    this.restarts = restarts;
    this.running = new Map();
  }

  /**
   * Load the add-on `name` and plug it in.
   *
   * `module` is what jco transpiled (its `instantiate`), `getCoreModule(path)` compiles one
   * of its core modules, and `requires` lists the capabilities it imports (the build writes
   * them to `add-on.json`). `grants` is by capability, as `denied` reads them; `bare` gives
   * some of its tools a bare name, by the tool's own name.
   */
  async load({ name, module, getCoreModule, requires, grants = {}, config = {}, bare = {} }) {
    for (const capability of requires) {
      if (UNGRANTED.includes(capability)) continue;
      if (!OFFERED.includes(capability)) {
        throw new Error(`\`${name}\` needs \`${capability}\`, which this web page's add-on host does not offer`);
      }
      if (!(capability in grants)) {
        throw new Error(`\`${name}\` needs \`${capability}\`, which it was not granted`);
      }
    }
    const running = new Running(this, { name, module, getCoreModule, requires, grants, config, bare });
    const info = await running.start();
    if (info.gates.length && requires.includes("tools")) {
      throw new Error(`\`${name}\` gates and calls tools: a gate does not make tool calls`);
    }
    this.running.set(name, running);
    const tools = info.tools.map((spec) => ({
      name: running.toolName(spec.name),
      description: spec.description,
      inputSchema: JSON.parse(spec.inputSchema),
      readOnly: spec.readOnly,
      replaySafe: spec.replaySafe,
      run: (input) => {
        try {
          running.returned = undefined;
          const content = running.call((exports) => exports.callTool(spec.name, JSON.stringify(input)));
          return output(content, running.returned);
        } catch (error) {
          throw new Error(error?.payload?.val ?? error?.message ?? String(error));
        }
      },
    }));
    const parts = { tools };
    if (info.prompt) parts.prompt = () => running.call((exports) => exports.promptPart()) ?? null;
    if (info.gates.length) {
      parts.gate = (point, request) =>
        info.gates.includes(point)
          ? verdict(running.call((exports) => exports.gate(point, JSON.stringify(request))))
          : null;
    }
    this.agent.extension(name, parts);
    for (const topics of info.subscriptions) {
      this.agent.subscribe(topics, (event) => running.hear(event));
    }
    return info;
  }
}
