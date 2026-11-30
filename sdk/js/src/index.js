// Write corduroy add-ons in JavaScript or TypeScript.
//
// An add-on module's default export is a plain object describing the add-on; `corduroy-js
// build` turns it into a component. Capabilities are imported directly, for example
// `import { read } from 'corduroy:add-on/fs-read@0.1.0'`, and the add-on must be built with
// each one it imports (`--capabilities fs-read,...`).

export { CallError, Content, ToolError } from './runtime.js';

/** Returns `addOn` unchanged; it exists so editors can check the shape of an add-on. */
export function defineAddOn(addOn) {
  return addOn;
}
