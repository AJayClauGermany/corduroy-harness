// Secrets kept in the web page's `sessionStorage`: gone when the tab closes.
//
// The web page is trusted (the prototype assumes so): a value is readable by any script on it.
// What the harness adds is where a value may go. Each secret is registered in the core's
// `Secrets` with the host names it may be sent to, and `agent.secretFor(name, url)` hands
// the value out only for a request to one of them. Nothing here writes a value to the log.

/** A `Storage` in memory, where the web page has none (a worker, Node). */
export class MemoryStorage {
  #items = new Map();
  getItem(key) {
    return this.#items.has(key) ? this.#items.get(key) : null;
  }
  setItem(key, value) {
    this.#items.set(key, String(value));
  }
  removeItem(key) {
    this.#items.delete(key);
  }
  key(index) {
    return [...this.#items.keys()][index] ?? null;
  }
  get length() {
    return this.#items.size;
  }
}

export class SessionSecrets {
  constructor(storage = globalThis.sessionStorage ?? new MemoryStorage(), prefix = "corduroy.secret.") {
    this.storage = storage;
    this.prefix = prefix;
  }

  set(name, value) {
    this.storage.setItem(this.prefix + name, value);
  }

  get(name) {
    return this.storage.getItem(this.prefix + name) ?? "";
  }

  remove(name) {
    this.storage.removeItem(this.prefix + name);
  }

  names() {
    const names = [];
    for (let index = 0; index < this.storage.length; index += 1) {
      const key = this.storage.key(index);
      if (key?.startsWith(this.prefix)) names.push(key.slice(this.prefix.length));
    }
    return names.sort();
  }

  /** Register `name` with `agent`, to be sent only to `hosts`. Its value is read each time. */
  register(agent, name, { hosts } = {}) {
    agent.secret(name, () => this.get(name), hosts);
  }
}
