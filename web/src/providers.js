// Models for an agent in the web page.
//
// A provider is an object with `complete(request, onPiece)`: `request` is in the
// chat-completions shape (`model`, `messages`, `tools`), the promise it returns resolves to
// the reply in the same shape (`{choices: [{message, finish_reason}], usage}` or one
// choice), and `onPiece({type: "text" | "thinking", text})` is told the answer as it is
// written. The conversion to and from the harness's own messages is the Rust side's
// (`corduroy-web`'s `chat` module).

/**
 * A model that answers from a script: each reply an assistant message (`{content,
 * tool_calls}`) or a function of the request that returns one. For tests and for showing
 * the loop without a model.
 */
export function scripted(replies) {
  const queue = [...replies];
  return {
    asked: [],
    async complete(request, onPiece) {
      this.asked.push(request);
      const next = queue.shift();
      if (next === undefined) throw new Error("the script has nothing left to say");
      const message = typeof next === "function" ? await next(request) : next;
      if (message.content) onPiece?.({ type: "text", text: message.content });
      return {
        choices: [{ message, finish_reason: message.tool_calls?.length ? "tool_calls" : "stop" }],
        usage: { prompt_tokens: 0, completion_tokens: 0 },
      };
    },
  };
}

/**
 * A model API, simulated inside the web page: a `fetch` that answers `POST <url>` in the
 * chat-completions shape from `model` (a provider), only for a request that carries
 * `Authorization: Bearer <key>`. Nothing leaves the web page; it is there to show what a real
 * API asks of a harness: a key, sent only to its host name.
 */
export function simulatedEndpoint({ model, key, url = "https://api.model.test/v1/chat/completions" }) {
  return {
    url,
    async fetch(target, init = {}) {
      if (String(target) !== url) return new Response("not found", { status: 404 });
      const headers = new Headers(init.headers);
      if (headers.get("authorization") !== `Bearer ${key}`) {
        return Response.json({ error: { message: "invalid API key" } }, { status: 401 });
      }
      const reply = await model.complete(JSON.parse(init.body), () => {});
      return Response.json(reply);
    },
  };
}

/**
 * A model behind an API in the chat-completions shape, reached with `fetch`. `key(url)`
 * gives the key for a request to `url`: `(url) => agent.secretFor("model-key", url)` has
 * the core's `Secrets` hand it out only for a host name the secret lists. The agent does not
 * exist yet when its provider is made, so the key is asked for at each request.
 */
export function chatEndpoint({ url, key, fetch = globalThis.fetch, model }) {
  return {
    async complete(request, onPiece) {
      const headers = { "content-type": "application/json" };
      if (key) headers.authorization = `Bearer ${key(url)}`;
      const body = JSON.stringify({ ...request, model: model ?? request.model });
      const response = await fetch(url, { method: "POST", headers, body });
      const reply = await response.json();
      if (!response.ok) {
        throw new Error(`${response.status}: ${reply?.error?.message ?? "the API refused"}`);
      }
      const text = reply.choices?.[0]?.message?.content;
      if (text) onPiece?.({ type: "text", text });
      return reply;
    },
  };
}

// -- Models that write text only: tools in the prompt, calls read back from the text. --

const TOOL_CALL = /<tool_call>\s*([\s\S]*?)\s*<\/tool_call>/g;

/**
 * What a model that writes text wrote, read as a reply: `<think>…</think>` as its
 * reasoning, each `<tool_call>{"name", "arguments"}</tool_call>` as a call, and the rest as
 * its text. The form is the one Qwen's and Hermes' chat templates teach.
 */
export function readText(text) {
  let reasoning = "";
  let rest = text;
  const closed = rest.indexOf("</think>");
  if (closed >= 0) {
    const opened = rest.indexOf("<think>");
    const from = opened >= 0 && opened < closed ? opened + "<think>".length : 0;
    reasoning = rest.slice(from, closed).trim();
    rest = rest.slice(0, opened >= 0 && opened < closed ? opened : 0) + rest.slice(closed + "</think>".length);
  }
  const toolCalls = [];
  rest = rest.replace(TOOL_CALL, (whole, body) => {
    try {
      const call = JSON.parse(body);
      if (typeof call?.name !== "string") return whole;
      toolCalls.push({
        id: `call-${crypto.randomUUID()}`,
        type: "function",
        function: { name: call.name, arguments: JSON.stringify(call.arguments ?? {}) },
      });
      return "";
    } catch {
      return whole;
    }
  });
  const message = { role: "assistant", content: rest.trim() };
  if (reasoning) message.reasoning_content = reasoning;
  if (toolCalls.length) message.tool_calls = toolCalls;
  return message;
}

/** The tools `request` offers, as a part of the system prompt in the form `readText` reads. */
function toolsPrompt(tools) {
  const listed = tools.map((tool) => JSON.stringify(tool)).join("\n");
  return [
    "# Tools",
    "",
    "You may call one or more functions to assist with the user query.",
    "",
    "You are provided with function signatures within <tools></tools> XML tags:",
    "<tools>",
    listed,
    "</tools>",
    "",
    "For each function call, return a json object with function name and arguments within <tool_call></tool_call> XML tags:",
    "<tool_call>",
    '{"name": <function-name>, "arguments": <args-json-object>}',
    "</tool_call>",
  ].join("\n");
}

/**
 * `request`'s messages for a model that writes text: the tools in the system prompt, calls
 * and results as the text the model writes and reads, and one role at a time.
 */
export function asText(request) {
  const messages = [];
  const say = (role, content) => {
    const last = messages.at(-1);
    if (last?.role === role) last.content += `\n${content}`;
    else messages.push({ role, content });
  };
  for (const message of request.messages) {
    if (message.role === "system") {
      const tools = request.tools?.length ? `\n\n${toolsPrompt(request.tools)}` : "";
      say("system", message.content + tools);
    } else if (message.role === "tool") {
      say("user", `<tool_response>\n${message.content}\n</tool_response>`);
    } else if (message.role === "assistant") {
      const calls = (message.tool_calls ?? []).map(
        (call) =>
          `<tool_call>\n${JSON.stringify({ name: call.function.name, arguments: JSON.parse(call.function.arguments || "{}") })}\n</tool_call>`,
      );
      say("assistant", [message.content, ...calls].filter(Boolean).join("\n"));
    } else {
      const content = Array.isArray(message.content)
        ? message.content.map((part) => part.text ?? "[image]").join("")
        : message.content;
      say("user", content);
    }
  }
  if (messages[0]?.role !== "system" && request.tools?.length) {
    messages.unshift({ role: "system", content: toolsPrompt(request.tools) });
  }
  return messages;
}

/**
 * A model that writes text, from `generate(messages, onText)`, which resolves to all it
 * wrote and calls `onText(more)` as it writes. Tools are offered in the prompt and read back
 * from the text, so any model that follows the form works, whatever its runtime offers.
 */
export function textModel(generate) {
  return {
    async complete(request, onPiece) {
      let thinking = false;
      const tell = (more) => {
        if (more.includes("<think>")) thinking = true;
        const type = thinking ? "thinking" : "text";
        if (more.includes("</think>")) thinking = false;
        onPiece?.({ type, text: more });
      };
      const text = await generate(asText(request), tell);
      const message = readText(text);
      return {
        choices: [{ message, finish_reason: message.tool_calls ? "tool_calls" : "stop" }],
      };
    },
  };
}

/**
 * A model running in the web page on WebGPU through WebLLM: `engine` is what
 * `CreateMLCEngine(model)` gave. Untried in this prototype's tests, which have no GPU.
 */
export function webllm(engine, { temperature = 0.2, maxTokens = 1024 } = {}) {
  return textModel(async (messages, onText) => {
    const chunks = await engine.chat.completions.create({
      messages,
      stream: true,
      temperature,
      max_tokens: maxTokens,
    });
    let text = "";
    for await (const chunk of chunks) {
      const more = chunk.choices?.[0]?.delta?.content ?? "";
      text += more;
      if (more) onText(more);
    }
    return text;
  });
}

/**
 * A model running in the web page through transformers.js: `generator` is a `text-generation`
 * pipeline and `TextStreamer` the library's class of that name. Untried in this
 * prototype's tests, which download no model.
 */
export function transformersJs(generator, TextStreamer, { maxNewTokens = 1024 } = {}) {
  return textModel(async (messages, onText) => {
    const streamer = new TextStreamer(generator.tokenizer, {
      skip_prompt: true,
      callback_function: onText,
    });
    const output = await generator(messages, {
      max_new_tokens: maxNewTokens,
      do_sample: false,
      streamer,
    });
    return output[0].generated_text.at(-1).content;
  });
}
