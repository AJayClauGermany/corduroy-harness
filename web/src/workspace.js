// The files the agent works on, in the web page's memory.
//
// One store, read and written two ways: synchronously, as an add-on's host calls are
// (`fs-read`, `fs-write` cannot wait on a promise), and through just-bash's `IFileSystem`,
// whose methods return promises. So `bash`, the web page's own file tools and the add-ons see
// the same files. Directories and regular files only: links are refused.

const encoder = new TextEncoder();
const decoder = new TextDecoder();

const MESSAGES = {
  ENOENT: "no such file or directory",
  EEXIST: "file already exists",
  EISDIR: "illegal operation on a directory",
  ENOTDIR: "not a directory",
  ENOTEMPTY: "directory not empty",
  EPERM: "operation not permitted",
};

/** An error as Node's file system gives it, which just-bash reads by `code`. */
function failure(code, operation, path) {
  const error = new Error(`${code}: ${MESSAGES[code]}, ${operation} '${path}'`);
  error.code = code;
  return error;
}

function bytes(content, encoding) {
  if (content instanceof Uint8Array) return content;
  if (encoding === "base64") return Uint8Array.from(atob(content), (c) => c.charCodeAt(0));
  if (encoding === "binary" || encoding === "latin1") {
    return Uint8Array.from(content, (c) => c.charCodeAt(0) & 0xff);
  }
  return encoder.encode(String(content));
}

function encodingOf(options) {
  return typeof options === "string" ? options : options?.encoding;
}

/** `path` made absolute against `base`, with `.` and `..` worked out. */
export function normalize(path, base = "/") {
  const joined = path.startsWith("/") ? path : `${base}/${path}`;
  const parts = [];
  for (const part of joined.split("/")) {
    if (part === "" || part === ".") continue;
    if (part === "..") parts.pop();
    else parts.push(part);
  }
  return `/${parts.join("/")}`;
}

function parentOf(path) {
  const cut = path.lastIndexOf("/");
  return cut <= 0 ? "/" : path.slice(0, cut);
}

export class Workspace {
  /**
   * A workspace rooted at `root` (where relative paths start), holding `files`: an object
   * of path to text.
   */
  constructor(files = {}, { root = "/work" } = {}) {
    this.root = normalize(root);
    this.entries = new Map([["/", { type: "directory", mode: 0o755, mtime: new Date() }]]);
    this.listeners = new Set();
    this.mkdirSync(this.root, { recursive: true });
    for (const [path, text] of Object.entries(files)) this.writeText(path, text);
  }

  /** Call `listener(path)` whenever a file or directory changes. Returns how to stop. */
  watch(listener) {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  changed(path) {
    for (const listener of this.listeners) listener(path);
  }

  resolve(path) {
    return normalize(path, this.root);
  }

  entry(path, operation) {
    const found = this.entries.get(path);
    if (!found) throw failure("ENOENT", operation, path);
    return found;
  }

  // -- Synchronous: what an add-on's host calls and the web page's own tools use. --

  readText(path) {
    return decoder.decode(this.readBytes(path));
  }

  readBytes(path) {
    const at = this.resolve(path);
    const found = this.entry(at, "open");
    if (found.type !== "file") throw failure("EISDIR", "read", at);
    return found.content;
  }

  writeText(path, content, encoding) {
    const at = this.resolve(path);
    const found = this.entries.get(at);
    if (found?.type === "directory") throw failure("EISDIR", "open", at);
    this.mkdirSync(parentOf(at), { recursive: true });
    this.entries.set(at, {
      type: "file",
      content: bytes(content, encoding),
      mode: found?.mode ?? 0o644,
      mtime: new Date(),
    });
    this.changed(at);
  }

  existsSync(path) {
    return this.entries.has(this.resolve(path));
  }

  statSync(path) {
    const at = this.resolve(path);
    const found = this.entry(at, "stat");
    return {
      isFile: found.type === "file",
      isDirectory: found.type === "directory",
      isSymbolicLink: false,
      mode: found.mode,
      size: found.type === "file" ? found.content.length : 0,
      mtime: found.mtime,
    };
  }

  mkdirSync(path, { recursive = false } = {}) {
    const at = this.resolve(path);
    const found = this.entries.get(at);
    if (found) {
      if (found.type === "directory" && recursive) return;
      throw failure("EEXIST", "mkdir", at);
    }
    const parent = parentOf(at);
    if (!this.entries.has(parent)) {
      if (!recursive) throw failure("ENOENT", "mkdir", at);
      this.mkdirSync(parent, { recursive: true });
    } else if (this.entries.get(parent).type !== "directory") {
      throw failure("ENOTDIR", "mkdir", at);
    }
    this.entries.set(at, { type: "directory", mode: 0o755, mtime: new Date() });
    this.changed(at);
  }

  /** The names in a directory, sorted; a directory's name ends with `/`. */
  list(path = ".") {
    const at = this.resolve(path);
    const found = this.entry(at, "scandir");
    if (found.type !== "directory") throw failure("ENOTDIR", "scandir", at);
    const prefix = at === "/" ? "/" : `${at}/`;
    const names = [];
    for (const [other, entry] of this.entries) {
      if (other === at || !other.startsWith(prefix)) continue;
      const rest = other.slice(prefix.length);
      if (rest.includes("/")) continue;
      names.push(entry.type === "directory" ? `${rest}/` : rest);
    }
    return names.sort();
  }

  removeSync(path, { recursive = false, force = false } = {}) {
    const at = this.resolve(path);
    const found = this.entries.get(at);
    if (!found) {
      if (force) return;
      throw failure("ENOENT", "rm", at);
    }
    if (found.type === "directory") {
      const inside = [...this.entries.keys()].filter((other) => other.startsWith(`${at}/`));
      if (inside.length && !recursive) throw failure("ENOTEMPTY", "rm", at);
      for (const other of inside) this.entries.delete(other);
    }
    this.entries.delete(at);
    this.changed(at);
  }

  /** Every file, as path to text: what a web page keeps to open the workspace again. */
  snapshot() {
    const files = {};
    for (const [path, entry] of this.entries) {
      if (entry.type === "file") files[path] = decoder.decode(entry.content);
    }
    return files;
  }

  // -- just-bash's `IFileSystem`: the same store, behind promises. --

  async readFile(path, options) {
    const content = this.readBytes(path);
    const encoding = encodingOf(options);
    if (encoding === "base64") return btoa(String.fromCharCode(...content));
    if (encoding === "binary" || encoding === "latin1") return String.fromCharCode(...content);
    return decoder.decode(content);
  }

  async readFileBuffer(path) {
    return this.readBytes(path);
  }

  async writeFile(path, content, options) {
    this.writeText(path, content, encodingOf(options));
  }

  async appendFile(path, content, options) {
    const at = this.resolve(path);
    const before = this.entries.get(at)?.type === "file" ? this.readBytes(at) : new Uint8Array();
    const more = bytes(content, encodingOf(options));
    const joined = new Uint8Array(before.length + more.length);
    joined.set(before);
    joined.set(more, before.length);
    this.writeText(at, joined);
  }

  async exists(path) {
    return this.existsSync(path);
  }

  async stat(path) {
    return this.statSync(path);
  }

  async lstat(path) {
    return this.statSync(path);
  }

  async mkdir(path, options) {
    this.mkdirSync(path, options);
  }

  async readdir(path) {
    return this.list(path).map((name) => name.replace(/\/$/, ""));
  }

  async readdirWithFileTypes(path) {
    return this.list(path).map((name) => {
      const directory = name.endsWith("/");
      return {
        name: directory ? name.slice(0, -1) : name,
        isFile: !directory,
        isDirectory: directory,
        isSymbolicLink: false,
      };
    });
  }

  async rm(path, options) {
    this.removeSync(path, options);
  }

  async cp(source, target, { recursive = false } = {}) {
    const from = this.resolve(source);
    const to = this.resolve(target);
    const found = this.entry(from, "cp");
    if (found.type === "file") {
      this.writeText(to, found.content.slice());
      return;
    }
    if (!recursive) throw failure("EISDIR", "cp", from);
    this.mkdirSync(to, { recursive: true });
    for (const name of this.list(from)) {
      await this.cp(`${from}/${name}`, `${to}/${name}`, { recursive });
    }
  }

  async mv(source, target) {
    await this.cp(source, target, { recursive: true });
    this.removeSync(source, { recursive: true });
  }

  resolvePath(base, path) {
    return normalize(path, base);
  }

  getAllPaths() {
    return [...this.entries.keys()];
  }

  async chmod(path, mode) {
    this.entry(this.resolve(path), "chmod").mode = mode;
  }

  async utimes(path, _atime, mtime) {
    this.entry(this.resolve(path), "utimes").mtime = mtime;
  }

  async realpath(path) {
    const at = this.resolve(path);
    this.entry(at, "realpath");
    return at;
  }

  async symlink(_target, path) {
    throw failure("EPERM", "symlink", this.resolve(path));
  }

  async link(_existing, path) {
    throw failure("EPERM", "link", this.resolve(path));
  }

  async readlink(path) {
    throw failure("EPERM", "readlink", this.resolve(path));
  }
}
