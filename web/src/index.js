// corduroy in a web page: the core and the loop (WebAssembly, from `crates/corduroy-web`),
// and the parts a web page hands them in place of an operating system.
//
// A prototype, promised to nobody (X40 in docs/prototypes.md).

import init, { Agent, denied, served } from "../dist/pkg/corduroy_web.js";

export { Agent, denied, served };
export { AddOnHost, OFFERED } from "./add-on-host.js";
export {
  asText,
  chatEndpoint,
  readText,
  scripted,
  simulatedEndpoint,
  textModel,
  transformersJs,
  webllm,
} from "./providers.js";
export { MemoryStorage, SessionSecrets } from "./secrets.js";
export { storedEvents } from "./store.js";
export { workspaceTools } from "./tools.js";
export { normalize, Workspace } from "./workspace.js";

/**
 * Make the harness's WebAssembly ready. In a web page it is fetched from beside this package;
 * elsewhere (a worker with no URL to fetch, Node) pass its bytes or a compiled module.
 */
export async function start(wasm) {
  await init(wasm === undefined ? undefined : { module_or_path: wasm });
}

/**
 * Load the add-on `name` built under `base` (a URL, as `scripts/web.sh` lays it out:
 * `<base>/<name>/<name>.js`, its core modules and `add-on.json`) into `host`.
 */
export async function loadBuilt(host, base, name, { grants = {}, config = {}, bare = {} } = {}) {
  const folder = new URL(`${name}/`, base);
  const manifest = await (await fetch(new URL("add-on.json", folder))).json();
  const module = await import(new URL(`${name}.js`, folder).href);
  const getCoreModule = (path) => WebAssembly.compileStreaming(fetch(new URL(path, folder)));
  return host.load({ name, module, getCoreModule, requires: manifest.requires, grants, config, bare });
}
