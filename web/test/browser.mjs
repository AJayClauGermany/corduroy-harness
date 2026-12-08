// The demo page in a real browser (Chromium, through Playwright): what the Node tests cannot
// see, such as a module the web page cannot resolve. Run `scripts/web.sh` first, and have
// Playwright and its Chromium installed (`npx playwright install chromium`).
//
// Usage: node test/browser.mjs [screenshot.png]

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const TYPES = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".json": "application/json",
  ".wasm": "application/wasm",
};

// Playwright may be installed globally (as on a machine prepared for it) rather than here.
const { chromium } = createRequire(import.meta.url)("playwright");

const server = createServer(async (request, response) => {
  const path = normalize(join(root, decodeURIComponent(new URL(request.url, "http://x").pathname)));
  if (!path.startsWith(root)) return response.writeHead(403).end();
  try {
    const body = await readFile(path);
    response.writeHead(200, { "content-type": TYPES[extname(path)] ?? "application/octet-stream" });
    response.end(body);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const browser = await chromium.launch();
const errors = [];
try {
  const page = await browser.newPage({ viewport: { width: 1400, height: 820 } });
  page.on("pageerror", (error) => errors.push(String(error)));
  page.on("console", (message) => message.type() === "error" && errors.push(message.text()));
  const status = (prefix) =>
    page.waitForFunction((p) => document.getElementById("status").textContent.startsWith(p), prefix, {
      timeout: 30_000,
    });

  await page.goto(`${origin}/demo/index.html`);
  await status("ready");
  const plugged = await page.$$eval("#plugins li", (items) => items.map((item) => item.textContent));
  assert.equal(plugged.filter((line) => line.startsWith("add-on") && !line.includes("not loaded")).length, 3);

  // The scripted tour: bash, the search add-on, todo's state, and a gate that asks.
  await page.fill("#text", "Look at the project and summarise it");
  await page.click("#prompt button");
  await page.waitForSelector("#asks .ask", { timeout: 30_000 });
  await page.click("#asks .ask button");
  await status("finished");
  const files = await page.$$eval("#files li", (items) => items.map((item) => item.textContent));
  assert.ok(files.includes("/work/summary.md"), files.join(", "));
  const topics = await page.$$eval("#events li .topic", (items) => items.map((item) => item.textContent));
  for (const topic of ["tool/wait", "signal", "state/set", "gate/decision", "gate/answer", "run/end"]) {
    assert.ok(topics.includes(topic), `no ${topic} in ${topics.join(" ")}`);
  }
  if (process.argv[2]) await page.screenshot({ path: process.argv[2] });

  // A reload opens the agent over the log kept in sessionStorage.
  const kept = topics.length;
  await page.reload();
  await status("ready");
  const reopened = await page.$$eval("#events li", (items) => items.length);
  assert.ok(reopened >= kept, `${reopened} events after the reload, ${kept} before`);
  assert.deepEqual(errors, []);
  console.log(`the web page works: ${kept} events, files ${files.join(", ")}`);
} finally {
  await browser.close();
  server.close();
}
