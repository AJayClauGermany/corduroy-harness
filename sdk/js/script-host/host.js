// The script host: one component that runs automations written as JavaScript text.
//
// An automation is this component loaded with a configuration such as
//
//   {"name": "tidy", "script": "return { tools: { ... }, subscriptions: [...], onEvent(e) {} }"}
//
// The script is the body of a function called with `host` (every capability, by name, and
// `names`, which is not one),
// `ToolError`, `CallError` and `Content`; it returns an add-on object of the same shape the SDK
// takes.
// Nothing is compiled per automation, so the agent can write one as a file, and each loaded
// instance is granted on its own: the script host imports every capability, so an automation is
// given `Scope::none()` for each it may not use, and a call outside its grant is refused like
// any add-on's.
//
// Because it imports `tools` and `add-ons`, the script host cannot gate `tool/call` or
// `add-on/load`.

import * as clock from 'corduroy:add-on/clock@0.1.0';
import * as events from 'corduroy:add-on/events@0.1.0';
import * as fsRead from 'corduroy:add-on/fs-read@0.1.0';
import * as fsWrite from 'corduroy:add-on/fs-write@0.1.0';
import * as http from 'corduroy:add-on/http@0.1.0';
import * as kernel from 'corduroy:add-on/kernel@0.1.0';
import * as llm from 'corduroy:add-on/llm@0.1.0';
import * as log from 'corduroy:add-on/log@0.1.0';
import * as logRead from 'corduroy:add-on/log-read@0.1.0';
import * as names from 'corduroy:add-on/names@0.1.0';
import * as addOns from 'corduroy:add-on/add-ons@0.1.0';
import * as random from 'corduroy:add-on/random@0.1.0';
import * as secret from 'corduroy:add-on/secret@0.1.0';
import * as service from 'corduroy:add-on/service@0.1.0';
import * as session from 'corduroy:add-on/session@0.1.0';
import * as state from 'corduroy:add-on/state@0.1.0';
import * as tools from 'corduroy:add-on/tools@0.1.0';
import { CallError, Content, ToolError } from 'corduroy-add-on';

const host = Object.freeze({
  clock,
  events,
  fsRead,
  fsWrite,
  http,
  kernel,
  llm,
  log,
  logRead,
  names,
  addOns,
  random,
  secret,
  service,
  session,
  state,
  tools,
});

// How many lines the engine puts before the script when it makes a function of it.
const BEFORE = (() => {
  try {
    new Function('host', 'undeclared')();
  } catch (error) {
    return (error.lineNumber ?? 1) - 1;
  }
  return 0;
})();

// What the engine says of two properties or items with no comma between them: it names the
// bracket it would have taken instead, and whoever believes it adds one.
const COMMA = /^missing [}\])] (after property list|after element list|after argument list|in parenthetical)/;

// Do `work`, which reads or runs the script; an error it throws says the script's line it is
// at. Whoever mends the script, a model often, is otherwise told only what and not where.
function placed(work) {
  try {
    return work();
  } catch (error) {
    const line = (error?.lineNumber ?? 0) - BEFORE;
    if (error instanceof Error && line > 0) {
      const hint = COMMA.test(error.message)
        ? ' (most often a `,` is missing at the end of the line before)'
        : '';
      error.message = `line ${line}: ${error.message}${hint}`;
    }
    throw error;
  }
}

const automation = {
  name: 'script',
  version: '0.1.0',

  activate(config) {
    if (typeof config.script !== 'string') {
      throw new Error('the script host needs `script` in its configuration: the body of a function returning an add-on');
    }
    // A restarted instance is activated again with the same configuration.
    const defined = placed(() => {
      const define = new Function('host', 'ToolError', 'CallError', 'Content', config.script);
      return define(host, ToolError, CallError, Content);
    });
    if (defined === null || typeof defined !== 'object') {
      throw new Error('the script must return an add-on object');
    }
    const { name: _ignored, activate: setup, ...parts } = defined;
    Object.assign(automation, parts, { name: config.name ?? 'script' });
    setup?.(config.config ?? {});
  },
};

export default automation;
