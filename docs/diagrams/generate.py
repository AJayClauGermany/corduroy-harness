#!/usr/bin/env python3
"""Generate the Mermaid diagrams in docs/diagrams/ from the code and the reference pages.

    python3 docs/diagrams/generate.py           # write the pages
    python3 docs/diagrams/generate.py --check   # fail if a page is stale or the notes are wrong

Standard library only (Python 3.11+, for `tomllib`). Run it from anywhere.

Most of what the diagrams show is read from the sources each time, so a name that is added
or changed there shows up here on the next run:

* the registries and provisions the harness provides: `Harness::open` in `src/harness.rs`,
  and those `Backends` does, in `crates/corduroy-backends/src/lib.rs`
* the plugin contract: `Plugin` and `Context` in `crates/corduroy-core/src/context.rs`
* the core's modules: the bullet list in `crates/corduroy-core/src/lib.rs`
* decision points: `POINTS` in the core and in `corduroy-add-on`, and every `declare` / `declare_point` call
* the add-on world: `wit/corduroy.wit` (imports, exports, each interface's functions)
* capabilities: `CAPABILITIES`, `LENT` and `DECIDED_BY` in `crates/corduroy-add-on/src/lib.rs`,
  and the imports table of `docs/reference/capabilities.md`
* event topics: the tables of `docs/reference/events.md` (which `crates/corduroy-cli/tests/topics.rs`
  keeps in step with the code)
* shipped add-ons: `add-ons/*/src/lib.rs` (what each `AddOnInfo` guards, subscribes to, provides)
* the default agent: the `DEFAULT` agent file in `crates/corduroy-cli/src/agent.rs`
* extension kinds: every `.kind(..)` in `crates/corduroy-std/src` and, the prototypes',
  `crates/corduroy-experimental/src`
* crates: the workspace's `Cargo.toml` files

What the code does not say in a form a script can read (which area of the machine a
capability reaches, the order of the loop's steps, a crate's tier) is in the NOTES section
below. Each note is checked against what was read: a capability, topic, crate or point the
notes name that the code does not have, or one the code has that the notes leave out, fails
the run and says which, so the notes cannot drift quietly.
"""

from __future__ import annotations

import argparse
import re
import sys
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent

# ==========================================================================================
# NOTES: what the code does not say in a form a script can read. Each is checked.
# ==========================================================================================

# The tier of each crate of the root workspace (see "Three tiers" in docs/design.md).
# "core" is the trusted base with the add-on hosts; "extension" is native Rust plugged in by
# the command; "add-on host" is an extension that loads add-ons and keeps the add-on contract;
# "host" puts an agent together; "prototype" is promised to nobody; "support" is for tests.
CRATE_TIERS: dict[str, str] = {
    "corduroy-harness": "core",
    "corduroy-core": "core",
    "corduroy-backends": "core",
    "corduroy-add-on": "core",
    "corduroy-wasm": "add-on host",
    "corduroy-std": "extension",
    "corduroy-jsonl": "extension",
    "corduroy-shell": "extension",
    "corduroy-http": "extension",
    "corduroy-mcp": "extension",
    "corduroy-providers": "extension",
    "corduroy-keyring": "extension",
    "corduroy-chatgpt": "extension",
    "corduroy-page": "extension",
    "corduroy-cli": "host",
    "corduroy-acp": "prototype",
    "corduroy-experimental": "prototype",
    "corduroy-folder": "prototype",
    "corduroy-cabi": "prototype",
    "corduroy-conformance": "support",
    "corduroy-js": "support",
    "corduroy-web": "prototype",
    "corduroy-scripted": "support",
    "corduroy-test-support": "support",
}

# What each capability reaches beyond the add-on: (area, what in that area). Capabilities
# the add-on host lends a registry for (LENT in corduroy-add-on) are drawn through that registry
# whatever is written here; the area says what sits behind it.
CAPABILITY_AREAS: dict[str, tuple[str, str]] = {
    "fs-read": ("Filesystem", "files and folders"),
    "fs-write": ("Filesystem", "files and folders"),
    "kernel": ("Processes", "a persistent shell"),
    "http": ("Network", "an HTTP request, no redirects"),
    "llm": ("Models", "a provider's model"),
    "secret": ("Secrets", "a credential handle, never its value"),
    "events": ("Event stream", "an event of its own"),
    "log": ("Event stream", "a plugin/log line"),
    "log-read": ("Event stream", "events of any session"),
    "state": ("Event stream", "a key-value store kept as events"),
    "tools": ("Other plugins", "other plugins' tools, through the gates"),
    "service": ("Other plugins", "a service another plugin provides"),
    "add-ons": ("Plugin tree", "child add-ons, queued as requests"),
    "clock": ("The instance", "wall and monotonic time"),
    "random": ("The instance", "secure random bytes"),
    "session": ("The instance", "the current call: session, stop, budget"),
}

# The events a capability's host calls record, beyond `capability/denied`, which any refused
# call records.
CAPABILITY_TOPICS: dict[str, list[str]] = {
    "llm": ["llm/request", "llm/response"],
    "http": ["http/request", "http/response", "secret/refused"],
    "state": ["state/set", "state/remove"],
    "log": ["plugin/log"],
    "add-ons": ["add-on/requested"],
}

# The standard loop's step, in the order `Harness::step_once` and `Run::standard` try things:
# (node id, label, topics it records). Checked: every topic is in the events reference.
STEP_ORDER: list[tuple[str, str, list[str]]] = [
    ("requests", "apply plugin requests<br/>(App::apply_requests)",
     ["plugin/activated", "plugin/disposed"]),
    ("stop", "a stop asked?", ["run/end"]),
    ("queue", "a message waiting<br/>(Queueing::NextRequest)?", ["message"]),
    ("gates", "gates on pending calls<br/>(Run::ask_gates)", ["gate/decision"]),
    ("calls", "pending tool calls?", ["tool/start", "tool/result", "tool/wait", "message"]),
    ("wait", "a call waits for a person or a signal?", []),
    ("answered", "last message is the model's?", ["run/end"]),
    ("limit", "max_turns reached?", ["run/end"]),
    ("compact", "compaction<br/>(compaction-layer)", ["compaction"]),
    ("ask", "ask the model<br/>(the layers, the provider)",
     ["model/shown", "model/request", "model/progress", "model/retry", "message",
      "tool/call", "usage"]),
]

# One run of a session, as the log records it: (from, to, what makes it happen). A state is
# the last thing recorded; `[*]` is the start or the end. Every topic named is checked
# against the events reference, and every topic of the reference's run table must be here
# or in RUN_SIDE_TOPICS.
RUN_STATES: list[tuple[str, str, str]] = [
    ("[*]", "session/start", "a session is opened"),
    ("session/start", "message (user)", "a person writes"),
    ("run/end", "message (user)", "a person writes again"),
    ("message (user)", "compaction", "the conversation is past its budget"),
    ("compaction", "model/request", "the loop asks the model"),
    ("message (user)", "model/request", "the loop asks the model"),
    ("message (environment)", "model/request", "results go back to the model"),
    ("model/request", "model/retry", "an attempt fails"),
    ("model/retry", "model/request", "asked again"),
    ("model/request", "model/progress", "the answer streams"),
    ("model/progress", "message (agent)", "the answer is whole"),
    ("model/request", "message (agent)", "the model answers"),
    ("message (agent)", "tool/call", "the answer asks for tools"),
    ("message (agent)", "run/end", "no tool calls: finished"),
    ("tool/call", "gate/decision", "the gates are asked"),
    ("gate/decision", "gate/answer", "verdict ask: a person answers"),
    ("gate/answer", "tool/start", "allowed"),
    ("gate/decision", "tool/start", "verdict allow"),
    ("gate/decision", "message (environment)", "verdict deny: error result"),
    ("tool/call", "tool/start", "no gate has an opinion"),
    ("tool/start", "tool/result", "the tool returns"),
    ("tool/start", "tool/wait", "the call waits for a signal"),
    ("tool/wait", "signal", "a child ends, or a signal is recorded"),
    ("signal", "tool/result", "the signal brings the result"),
    ("tool/result", "message (environment)", "every call of the step has a result"),
    ("model/request", "run/end", "failed, or limit reached"),
    ("run/end", "[*]", ""),
]

# Topics of the run table that are not states of one run: they are recorded beside it.
RUN_SIDE_TOPICS: dict[str, str] = {
    "message/repeated": "a message given again by its id, not recorded twice",
    "message/waiting": "a message for a working session, kept until its turn",
    "session/typed": "a person typed a chat command a plugin offers (a prototype)",
    "tool/named": "a bare tool name goes to a tool (of no session)",
    "tool/progress": "how far a running call has got (a prototype)",
    "model/partial": "what was written when a request ended without an answer",
    "model/aside": "an answer a loop looked at and set aside (a prototype)",
    "model/shown": "a system prompt or tool list, once per log (of no session)",
    "usage": "what a model request cost, with the model's message",
    "run/restart": "an unfinished run picked up again after a crash",
    "run/stop": "a person asked the run to stop; it ends as stopped",
}

# ==========================================================================================
# Reading the sources
# ==========================================================================================


class Stale(Exception):
    """The sources and the notes disagree."""


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def code_of(text: str) -> str:
    """The text without its unit tests and without comment lines."""
    text = text.split("#[cfg(test)]")[0]
    return "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("//"))


def rust_files(*dirs: str) -> list[Path]:
    found = []
    for d in dirs:
        for path in sorted((ROOT / d).rglob("*.rs")):
            parts = set(path.relative_to(ROOT).parts)
            if not parts & {"tests", "target", "examples"}:
                found.append(path)
    return found


CONST_RE = re.compile(r'pub(?:\([a-z]+\))?\s+const\s+([A-Z_][A-Z0-9_]*)\s*:\s*&(?:\'static\s+)?str\s*=\s*"([^"]*)"\s*;')
PRIVATE_CONST_RE = re.compile(r'(?<![\w)])const\s+([A-Z_][A-Z0-9_]*)\s*:\s*&(?:\'static\s+)?str\s*=\s*"([^"]*)"\s*;')


def constants(files: list[Path]) -> dict[str, str]:
    """`pub const NAME: &str = "value";` across `files`; the first of a name wins."""
    found: dict[str, str] = {}
    for path in files:
        for name, value in CONST_RE.findall(path.read_text(encoding="utf-8")):
            found.setdefault(name, value)
    return found


def resolve(token: str, *tables: dict[str, str]) -> str:
    """A string literal's value, or a constant's from the first table that has it."""
    token = token.strip()
    if token.startswith('"'):
        return token.strip('"')
    for table in tables:
        if token in table:
            return table[token]
    raise Stale(f"cannot resolve the constant `{token}`")


def first_sentence(text: str, limit: int = 150) -> str:
    text = " ".join(text.split())
    text = re.sub(r"\[(`[^`\]]+`)\](\([^)]*\))?", r"\1", text)
    match = re.match(r"(.+?[.:;])(\s|$)", text)
    sentence = match.group(1) if match else text
    sentence = sentence.rstrip(".:;")
    if len(sentence) > limit:
        sentence = sentence[: limit - 1].rsplit(" ", 1)[0] + "…"
    return sentence


def docs_before(lines: list[str], index: int) -> str:
    """The `///` doc comment just above line `index`, attributes skipped."""
    docs = []
    i = index - 1
    while i >= 0:
        stripped = lines[i].strip()
        if stripped.startswith("///"):
            docs.append(stripped[3:].strip())
        elif stripped.startswith("#[") or stripped == "":
            if docs and stripped == "":
                break
        else:
            break
        i -= 1
    return " ".join(reversed(docs))


def block_after(text: str, start: int) -> str:
    """The `{ … }` block that opens at or after `start`."""
    open_at = text.index("{", start)
    depth = 0
    for i in range(open_at, len(text)):
        if text[i] == "{":
            depth += 1
        elif text[i] == "}":
            depth -= 1
            if depth == 0:
                return text[open_at + 1 : i]
    raise Stale("an unbalanced block")


@dataclass
class Provision:
    name: str  # the name it is provided under
    type: str  # the Rust type
    crate: str  # "core", "backends" or "loop"
    holds: str  # what the registry holds, if it is one
    doc: str


@dataclass
class Method:
    name: str
    doc: str


@dataclass
class Topic:
    name: str
    section: str
    source: str
    what: str
    prototype: bool


@dataclass
class AddOn:
    name: str
    doc: str
    guards: list[str] = field(default_factory=list)
    subscribes: list[str] = field(default_factory=list)
    prompt: bool = False
    provides: list[str] = field(default_factory=list)


@dataclass
class Capability:
    name: str
    lets: str
    scope: str
    functions: list[str]
    lent: str | None  # the registry the add-on host lends it, if any


@dataclass
class Sources:
    core_modules: list[tuple[list[str], str]]
    core_mods: list[str]
    provisions: list[Provision]
    harness_own: list[tuple[str, str, str]]  # (registry, name, what)
    plugin_methods: list[Method]
    context_methods: list[Method]
    points: list[tuple[str, str]]  # (point, where declared)
    exports: list[tuple[str, str]]  # (name, signature)
    ungranted: list[str]
    capabilities: list[Capability]
    decided_by: dict[str, str]  # point -> capability
    topics: list[Topic]
    add_ons: list[AddOn]
    default_agent: dict
    tool_names: dict[str, str]  # bare name -> full name
    kinds: list[tuple[str, str, bool]]  # (kind, doc, experimental)
    crates: list[tuple[str, str, str]]  # (name, tier, description)


def read_core_modules() -> tuple[list[tuple[list[str], str]], list[str]]:
    text = read("crates/corduroy-core/src/lib.rs")
    bullets = []
    current: list[str] | None = None
    for line in text.splitlines():
        if not line.startswith("//!"):
            continue
        body = line[3:].strip()
        if body.startswith("* "):
            if current:
                bullets.append(current)
            current = [body[2:]]
        elif current is not None and body:
            current.append(body)
        elif current is not None:
            bullets.append(current)
            current = None
    modules = []
    for bullet in bullets:
        joined = " ".join(bullet)
        head, _, desc = joined.partition(": ")
        names = re.findall(r"\[`(\w+)`\]", head)
        if names:
            modules.append((names, first_sentence(desc, 200)))
    mods = re.findall(r"^pub mod (\w+);", text, re.M)
    return modules, mods


def type_info(name: str) -> tuple[str, str, str]:
    """(crate, what it holds, doc) of a type of the core, the backends or the loop."""
    for crate, d in (
        ("core", "crates/corduroy-core/src"),
        ("backends", "crates/corduroy-backends/src"),
        ("loop", "src"),
    ):
        for path in rust_files(d):
            text = path.read_text(encoding="utf-8")
            lines = text.splitlines()
            for i, line in enumerate(lines):
                m = re.match(rf"pub (type|struct) {name}\b(.*)", line)
                if not m:
                    continue
                doc = first_sentence(docs_before(lines, i))
                holds = ""
                alias = re.search(r"Registry<(?:dyn |Mutex<dyn )(\w+)", m.group(2))
                if alias:
                    holds = alias.group(1)
                elif m.group(1) == "struct":
                    body = block_after(text, text.index(line))
                    inner = re.search(r"Registry<dyn (\w+)>", body)
                    holds = inner.group(1) if inner else ""
                return crate, holds, doc
    raise Stale(f"no type `{name}` in the core, the backends or the loop")


def read_provisions(consts: dict[str, str]) -> tuple[list[Provision], list[tuple[str, str, str]]]:
    text = code_of(read("src/harness.rs"))
    types = dict(re.findall(r"let (\w+) = Arc::new\((\w+)::new\(", text))
    provisions = []
    for const, var in re.findall(r"app\.provide\((\w+), Arc::clone\(&(\w+)\)\)", text):
        type_name = types.get(var)
        if not type_name:
            raise Stale(f"`app.provide({const}, …)` provides `{var}`, whose type was not found")
        crate, holds, doc = type_info(type_name)
        provisions.append(Provision(resolve(const, consts), type_name, crate, holds, doc))
    if not provisions:
        raise Stale("no `app.provide` in src/harness.rs")
    # What the plugin `Backends` provides, where a host plugs it in.
    backends = code_of(read("crates/corduroy-backends/src/lib.rs"))
    fields = dict(re.findall(r"^    (\w+): Arc<(\w+)>,", backends, re.M))
    for const, var in re.findall(r"ctx\.provide\((\w+), Arc::clone\(&self\.(\w+)\)\)", backends):
        crate, holds, doc = type_info(fields[var])
        provisions.append(Provision(resolve(const, consts), fields[var], crate, holds, doc))
    # What the harness registers itself (`register_own`).
    own_start = text.index("fn register_own")
    own = block_after(text, own_start)
    harness_own = []
    for reg, const, what in re.findall(r"(\w+)\s*\.insert\(\s*(\w+),\s*Arc::new\((\w+)\)", own):
        harness_own.append((reg, resolve(const, consts), what))
    for reg, const, var in re.findall(r"(\w+)\.insert\((\w+), (\w+)\)", own):
        made = re.search(rf"let {var}[^=]*= Arc::new\((\w+)", own)
        harness_own.append((reg, resolve(const, consts), made.group(1) if made else var))
    for const, desc in re.findall(r'\.declare_point\(\s*(\w+),\s*"([^"]+)"', own):
        harness_own.append(("gates", resolve(const, consts), f"decision point: {desc}"))
    return provisions, harness_own


def read_methods() -> tuple[list[Method], list[Method]]:
    text = read("crates/corduroy-core/src/context.rs")
    lines = text.splitlines()

    def methods_in(start_pattern: str, fn_pattern: str) -> list[Method]:
        start = re.search(start_pattern, text)
        if not start:
            raise Stale(f"`{start_pattern}` not found in context.rs")
        body = block_after(text, start.start())
        body_start = text.index(body)
        found = []
        for m in re.finditer(fn_pattern, body):
            line_no = text.count("\n", 0, body_start + m.start())
            found.append(Method(m.group(1), first_sentence(docs_before(lines, line_no))))
        return found

    plugin = methods_in(r"pub trait Plugin\b", r"^\s*fn (\w+)")
    context = methods_in(r"impl\s*(?:<[^>]*>)?\s*Context<'\w+>\s*\{", r"^\s*pub fn (\w+)")
    # `finditer` with `^` needs MULTILINE.
    if not plugin or not context:
        plugin = methods_in(r"pub trait Plugin\b", r"(?m)^\s*fn (\w+)")
        context = methods_in(r"impl\s*(?:<[^>]*>)?\s*Context<'\w+>\s*\{", r"(?m)^\s*pub fn (\w+)")
    return plugin, context


def read_points(consts: dict[str, str]) -> list[tuple[str, str]]:
    gate = code_of(read("crates/corduroy-core/src/gate.rs"))
    m = re.search(r"pub const POINTS: \[&str; \d+\] = \[([^\]]*)\]", gate)
    if not m:
        raise Stale("`POINTS` not found in crates/corduroy-core/src/gate.rs")
    points = [(resolve(t, consts), "core") for t in m.group(1).split(",") if t.strip()]
    shared = code_of(read("crates/corduroy-add-on/src/lib.rs"))
    m = re.search(r"pub const POINTS: \[[^=]*= \[(.*?)\];", shared, re.S)
    if not m:
        raise Stale("`POINTS` not found in crates/corduroy-add-on/src/lib.rs")
    points += [(resolve(t, consts), "corduroy-add-on") for t in re.findall(r"\((\w+),", m.group(1))]
    for path in rust_files("src", "crates"):
        text = code_of(path.read_text(encoding="utf-8"))
        local = dict(PRIVATE_CONST_RE.findall(text))
        for token in re.findall(r"\.declare(?:_point)?\(\s*(?:ctx,\s*)?(\w+|\"[^\"]+\")", text):
            if token in ("point",):  # the generic declare of a configured point
                continue
            name = resolve(token, local, consts)
            rel = path.relative_to(ROOT)
            where = "loop" if rel.parts[0] == "src" else rel.parts[1]
            if name not in [p for p, _ in points]:
                points.append((name, where))
    return points


def read_wit() -> tuple[list[tuple[str, str]], list[str], dict[str, list[str]], list[str]]:
    text = read("wit/corduroy.wit")
    world = block_after(text, text.index("world add-on"))
    imports = re.findall(r"^\s*import ([\w-]+);", world, re.M)
    exports = [(n, " ".join(s.split())) for n, s in re.findall(r"^\s*export ([\w-]+): (func[^;]*);", world, re.M)]
    functions = {}
    for name in imports:
        body = block_after(text, text.index(f"interface {name} {{"))
        functions[name] = re.findall(r"^\s*([\w-]+): func", body, re.M)
    return exports, imports, functions, re.findall(r"^interface ([\w-]+)", text, re.M)


def read_capabilities(imports: list[str], functions: dict[str, list[str]], consts: dict[str, str]):
    add_on = code_of(read("crates/corduroy-add-on/src/lib.rs"))
    m = re.search(r"pub const CAPABILITIES: &\[&str\] = &\[([^\]]*)\]", add_on)
    if not m:
        raise Stale("`CAPABILITIES` not found in crates/corduroy-add-on/src/lib.rs")
    names = re.findall(r'"([\w-]+)"', m.group(1))
    lent = {}
    lent_m = re.search(r"const LENT: [^=]*= &?\[(.*?)\];", add_on, re.S)
    if lent_m:
        for cap, const in re.findall(r'\("([\w-]+)",\s*("[\w-]+"|[\w:]+)\)', lent_m.group(1)):
            lent[cap] = resolve(const.rsplit("::", 1)[-1], consts)
    decided = {}
    dec_m = re.search(r"const DECIDED_BY: [^=]*= &?\[(.*?)\];", add_on, re.S)
    if dec_m:
        for const, cap in re.findall(r'\((\w+),\s*"([\w-]+)"\)', dec_m.group(1)):
            decided[resolve(const, consts)] = cap
    ung = re.search(r"const UNGRANTED: &\[&str\] = &\[([^\]]*)\]", add_on)
    ungranted = re.findall(r'"([\w-]+)"', ung.group(1)) if ung else []
    # The world's shared types are WebAssembly's alone, and linked with no grant too.
    wasm = code_of(read("crates/corduroy-wasm/src/add_on.rs"))
    types = re.search(r'const TYPES: &str = "([\w-]+)";', wasm)
    if types:
        ungranted = [types.group(1), *ungranted]
    # The reference page's table: what each lets an add-on do, and what its scope matches.
    page = read("docs/reference/capabilities.md")
    rows = {}
    for line in page.split("## The imports", 1)[1].split("\n## ", 1)[0].splitlines():
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) >= 3 and cells[0].startswith("`"):
            rows[cells[0].strip("`")] = (cells[1], cells[2])
    caps = []
    for name in names:
        if name not in imports:
            raise Stale(f"capability `{name}` is not imported by the WIT world")
        lets, scope = rows.get(name, ("", ""))
        if not lets:
            raise Stale(f"capability `{name}` has no row in docs/reference/capabilities.md")
        caps.append(Capability(name, lets, scope, functions.get(name, []), lent.get(name)))
    return caps, decided, ungranted


def read_topics() -> list[Topic]:
    page = read("docs/reference/events.md")
    topics = []
    for chunk in page.split("\n## ")[1:]:
        section = chunk.splitlines()[0].strip()
        for line in chunk.splitlines():
            cells = [c.strip() for c in line.strip().strip("|").split("|")]
            if len(cells) < 2 or not cells[0].startswith("`"):
                continue
            if cells[0] in ("Topic", "Field"):
                continue
            names = re.findall(r"`([a-z][\w/-]*)`", cells[0])
            if section == "A connected harness":
                source, what = "plugin:harness-<name>", cells[1]
            else:
                if len(cells) < 3:
                    continue
                source, what = cells[1], cells[2]
            what_short = what
            lead = re.match(r"^(?:(?:`[^`]*`|\w+)(?:,\s*|\s+))*?(`\{[^`]*\}`[^:]*:\s*)", what)
            if lead:
                what_short = what[lead.end():] or what
            what_short = re.sub(r"\[([^\]]+)\]\([^)]*\)", r"\1", what_short)
            for name in names:
                topics.append(Topic(name, section, source, first_sentence(what_short, 110),
                                    "prototype" in what))
    if not topics:
        raise Stale("no topics read from docs/reference/events.md")
    return topics


def read_add_ons() -> list[AddOn]:
    guest = read("add-ons/guest/src/lib.rs") + read("add-ons/guest/src/chat_commands.rs")
    guest_consts = dict(CONST_RE.findall(guest))
    found = []
    for lib in sorted((ROOT / "add-ons").glob("*/src/lib.rs")):
        manifest = (lib.parent.parent / "Cargo.toml").read_text(encoding="utf-8")
        if "cdylib" not in manifest:
            continue  # a library, not an add-on (guest, shell-tool)
        name = lib.parent.parent.name
        if name in ("testbed", "probe", "pair"):
            continue  # for the tests only
        text = lib.read_text(encoding="utf-8")
        code = code_of(text)
        local = dict(PRIVATE_CONST_RE.findall(code))
        arrays = {
            n: re.findall(r'"([^"]+)"', body)
            for n, body in re.findall(r"const (\w+): \[&str; \d+\] = \[(.*?)\];", code, re.S)
        }
        doc = " ".join(l[3:].strip() for l in text.splitlines() if l.startswith("//!")).strip()
        add_on = AddOn(name, first_sentence(doc, 120))

        def values(token: str) -> list[str]:
            token = token.strip()
            if token in arrays:
                return arrays[token]
            return [resolve(token, local, guest_consts)]

        for token in re.findall(r"\.guard\(([^)]+)\)", code):
            add_on.guards += values(token)
        for token in re.findall(r"\.subscribe\(([^)]+)\)", code):
            if token.strip() == "topic":
                loop = re.search(r"for topic in (\w+)", code)
                add_on.subscribes += values(loop.group(1)) if loop else []
            else:
                add_on.subscribes += values(token)
        for token in re.findall(r"\.provide\(([^)]+)\)", code):
            add_on.provides += values(token)
        add_on.prompt = ".with_prompt()" in code
        found.append(add_on)
    return found


def read_default_agent() -> dict:
    text = read("crates/corduroy-cli/src/agent.rs")
    m = re.search(r'const DEFAULT: &str = r#"(.*?)"#;', text, re.S)
    if not m:
        raise Stale("the `DEFAULT` agent file was not found in crates/corduroy-cli/src/agent.rs")
    lines = []
    for line in m.group(1).splitlines():
        def fill(match: re.Match[str], line: str = line) -> str:
            before = line[: match.start()]
            return match.group(1) if '"' in before else ""
        lines.append(re.sub(r"\{\{(\w+)\}\}", fill, line))
    return tomllib.loads("\n".join(lines))


def read_kinds(consts: dict[str, str]) -> list[tuple[str, str, bool]]:
    kinds = []
    for path in rust_files("crates/corduroy-std/src", "crates/corduroy-experimental/src"):
        text = path.read_text(encoding="utf-8")
        code = code_of(text)
        lines = text.splitlines()
        local = dict(CONST_RE.findall(text)) | dict(PRIVATE_CONST_RE.findall(text))
        experimental = "corduroy-experimental" in path.parts
        for token in re.findall(r"\.kind\(\s*(kernel_kind\(\"[\w-]+\"\)|(?:crate|corduroy_std)::extension::\w+|\w+|\"[^\"]+\")", code):
            k = re.match(r'kernel_kind\("([\w-]+)"\)', token)
            if k:
                kinds.append((f"{k.group(1)}-kernel", "a kernel", experimental))
                continue
            token = token.split("::")[-1]
            name = resolve(token, local, consts)
            doc = ""
            for i, line in enumerate(lines):
                if re.match(rf"pub const {token}\b", line.strip()):
                    doc = first_sentence(docs_before(lines, i), 90)
            kinds.append((name, doc, experimental and name.startswith("x-")))
    seen, unique = set(), []
    for kind in kinds:
        if kind[0] not in seen:
            seen.add(kind[0])
            unique.append(kind)
    return unique


def read_crates() -> list[tuple[str, str, str]]:
    crates = []
    for manifest in [ROOT / "Cargo.toml", *sorted((ROOT / "crates").glob("*/Cargo.toml"))]:
        package = tomllib.loads(manifest.read_text(encoding="utf-8"))["package"]
        name = package["name"]
        if name not in CRATE_TIERS:
            raise Stale(f"crate `{name}` has no tier in CRATE_TIERS (docs/diagrams/generate.py)")
        crates.append((name, CRATE_TIERS[name], package.get("description", "")))
    gone = set(CRATE_TIERS) - {c[0] for c in crates}
    if gone:
        raise Stale(f"CRATE_TIERS names crates that are not in the workspace: {sorted(gone)}")
    return crates


def read_all() -> Sources:
    consts = constants(
        rust_files(
            "crates/corduroy-core/src", "crates/corduroy-backends/src", "crates/corduroy-add-on/src", "src"
        )
    )
    core_modules, core_mods = read_core_modules()
    provisions, harness_own = read_provisions(consts)
    plugin_methods, context_methods = read_methods()
    exports, imports, functions, _ = read_wit()
    capabilities, decided_by, ungranted = read_capabilities(imports, functions, consts)
    agent = read_default_agent()
    std_consts = constants(
        rust_files("crates/corduroy-std/src", "crates/corduroy-experimental/src")
    )
    return Sources(
        core_modules=core_modules,
        core_mods=core_mods,
        provisions=provisions,
        harness_own=harness_own,
        plugin_methods=plugin_methods,
        context_methods=context_methods,
        points=read_points(consts),
        exports=exports,
        ungranted=ungranted,
        capabilities=capabilities,
        decided_by=decided_by,
        topics=read_topics(),
        add_ons=read_add_ons(),
        default_agent=agent,
        tool_names=agent.get("tools", {}),
        kinds=read_kinds(std_consts),
        crates=read_crates(),
    )


def check_notes(s: Sources) -> None:
    caps = {c.name for c in s.capabilities}
    if set(CAPABILITY_AREAS) != caps:
        raise Stale(
            "CAPABILITY_AREAS and the add-on host's CAPABILITIES differ: "
            f"missing {sorted(caps - set(CAPABILITY_AREAS))}, "
            f"not capabilities {sorted(set(CAPABILITY_AREAS) - caps)}"
        )
    topics = {t.name for t in s.topics}
    named = set()
    for cap, ts in CAPABILITY_TOPICS.items():
        if cap not in caps:
            raise Stale(f"CAPABILITY_TOPICS names `{cap}`, which is not a capability")
        named.update(ts)
    for _, _, ts in STEP_ORDER:
        named.update(ts)
    for a, b, _ in RUN_STATES:
        for state in (a, b):
            if state != "[*]":
                named.add(state.split(" (")[0])
    named.update(RUN_SIDE_TOPICS)
    unknown = named - topics
    if unknown:
        raise Stale(f"the notes name topics docs/reference/events.md does not: {sorted(unknown)}")
    run_table = {t.name for t in s.topics if t.section == "The run"}
    in_states = {state.split(" (")[0] for a, b, _ in RUN_STATES for state in (a, b)}
    left_out = run_table - in_states - set(RUN_SIDE_TOPICS)
    if left_out:
        raise Stale(
            "topics of the run that neither RUN_STATES nor RUN_SIDE_TOPICS place: "
            f"{sorted(left_out)}"
        )


# ==========================================================================================
# Writing the pages
# ==========================================================================================

HEADER = """<!-- Generated by docs/diagrams/generate.py: do not edit by hand. Change the code, or the
NOTES in the script, and run `python3 docs/diagrams/generate.py`. -->
"""


def ident(text: str) -> str:
    return re.sub(r"[^A-Za-z0-9]", "_", text)


def q(text: str) -> str:
    """Text for a quoted Mermaid label: no backticks, no double quotes."""
    return text.replace("`", "").replace('"', "#quot;")


def md(text: str) -> str:
    """Text for a Markdown table cell."""
    return text.replace("|", "\\|")


def page_building_blocks(s: Sources) -> str:
    out = [HEADER, "# Building blocks\n"]
    out.append(
        "What corduroy is made of, and how it is extended. The core holds no tool, prompt or "
        "model of its own: it is a plugin tree, an event stream and registries. Everything else "
        "is a plugin that contributes to those registries, either an **extension** (native Rust, "
        "compiled in, trusted) or an **add-on** (code an add-on host loads, a WebAssembly "
        "component by default, granted capabilities). An add-on host is itself an extension, "
        "held to the contract the core writes down.\n"
    )

    # --- Tiers -------------------------------------------------------------------------
    out.append("## The three tiers\n")
    out.append("Crates of the root workspace by tier, and the shipped add-ons. "
               "Read from each `Cargo.toml` and from `add-ons/`.\n")
    out.append("```mermaid\nflowchart TB")
    tiers = {
        "core": ("Core tier: always there; with the add-on hosts, the trusted base", "core"),
        "extension": ("Extensions: native Rust, compiled into the command", "ext"),
        "add-on host": ("Add-on hosts: extensions that load add-ons, held to the core's contract", "aoh"),
        "host": ("Host: puts an agent together and drives runs", "host"),
        "prototype": ("Prototypes: promised to nobody", "proto"),
    }
    for tier, (label, key) in tiers.items():
        out.append(f'  subgraph {key}["{q(label)}"]')
        out.append("    direction LR")
        for name, t, _ in s.crates:
            if t == tier:
                out.append(f'    {ident(name)}["{name}"]')
        out.append("  end")
    out.append('  subgraph addons["Shipped add-ons: WebAssembly components, granted capabilities"]')
    out.append("    direction LR")
    for a in s.add_ons:
        out.append(f'    ao_{ident(a.name)}["{a.name}"]')
    out.append("  end")
    out.append('  wit[["wit/corduroy.wit<br/>the add-on world"]]')
    out.append("  host --> |assembles| ext")
    out.append("  host --> |loads add-ons through| aoh")
    out.append("  ext --> |plug into| core")
    out.append("  aoh --> |keep the contract of| core")
    out.append("  addons --> |import capabilities of| wit")
    out.append("  wit --> |bound by corduroy-wasm| aoh")
    out.append("  proto -.-> |try answers on| core")
    out.append("```\n")
    out.append("| Crate | Tier | What it is |\n| --- | --- | --- |")
    for name, tier, desc in s.crates:
        out.append(f"| `{name}` | {tier} | {md(desc)} |")
    out.append("")

    # --- Core modules -------------------------------------------------------------------
    out.append("## Inside the core\n")
    out.append("The modules of `corduroy-core`, as its crate documentation groups them.\n")
    out.append("```mermaid\nflowchart LR")
    out.append('  subgraph core["corduroy-core (no_std + alloc)"]')
    listed = set()
    for names, desc in s.core_modules:
        key = ident("_".join(names))
        label = ", ".join(names)
        out.append(f'    {key}["<b>{q(label)}</b><br/>{q(first_sentence(desc, 70))}"]')
        listed.update(names)
    rest = [m for m in s.core_mods if m not in listed]
    if rest:
        out.append(f'    helpers["<b>{", ".join(rest)}</b><br/>helpers"]')
    out.append("  end")
    out.append("```\n")

    # --- Plugin contract -----------------------------------------------------------------
    out.append("## The plugin contract\n")
    out.append(
        "Every plugin, extension or add-on, is a `Plugin`. The plugin tree (`App`) applies it "
        "once everything it `inject`s is provided, and hands it a `Context`. All it sets up "
        "goes through that context as an **effect**, so unloading the plugin reverts it.\n"
    )
    out.append("```mermaid\nclassDiagram")
    out.append("  class Plugin {\n    <<trait>>")
    for m in s.plugin_methods:
        out.append(f"    +{m.name}()")
    out.append("  }")
    out.append("  class Context {")
    for m in s.context_methods:
        out.append(f"    +{m.name}()")
    out.append("  }")
    out.append("  class App {\n    plugin tree\n    +plugin()\n    +provide()\n    +dispose()\n    +apply_requests()\n  }")
    out.append("  class Registry~T~ {\n    +register(ctx, name, T)\n    +insert(name, T)\n    +get(name)\n  }")
    out.append("  App --> Plugin : applies")
    out.append("  Plugin ..> Context : apply(ctx)")
    out.append("  Context ..> Registry~T~ : injected(name), then register")
    out.append("```\n")
    out.append("| `Plugin` | |\n| --- | --- |")
    for m in s.plugin_methods:
        out.append(f"| `{m.name}` | {md(m.doc)} |")
    out.append("\n| `Context` | |\n| --- | --- |")
    for m in s.context_methods:
        out.append(f"| `{m.name}` | {md(m.doc)} |")
    out.append("")

    out.append("### A plugin's life\n")
    out.append("The states of a plugin in the tree (`FiberState`) and the events each change records.\n")
    out.append("```mermaid\nstateDiagram-v2")
    out.append("  [*] --> Pending : App plugin() or a Requests load")
    out.append("  Pending --> Active : every injected provision is there, apply ok / plugin/activated")
    out.append("  Pending --> Failed : apply errs, effects rolled back / plugin/failed")
    out.append("  Active --> Pending : a provision it injects went away / plugin/suspended")
    out.append("  Failed --> Pending : App reload()")
    out.append("  Active --> [*] : dispose, effects run backwards / plugin/disposed")
    out.append("  Pending --> [*] : its loader went first / plugin/dropped")
    out.append("```\n")

    # --- Provisions and registries --------------------------------------------------------
    out.append("## What plugins contribute to\n")
    out.append(
        "The provisions the harness provides when it opens (`Harness::open`), and those the "
        "plugin `Backends` does where a host plugs it in, as the command does, by the name a "
        "plugin `inject`s. Most are registries: a plugin registers into one through its "
        "`Context`, so the entry goes when the plugin does.\n"
    )
    out.append("```mermaid\nflowchart LR")
    out.append('  P(["a plugin"]) -->|"ctx.injected(name)"| reg')
    out.append('  subgraph reg["provided by the harness, and by Backends"]')
    for crate, title in (("core", "core registries (corduroy-core)"), ("backends", "Backends (corduroy-backends)"), ("loop", "loop registries and handles (corduroy-harness)")):
        out.append(f'    subgraph {crate}_regs["{title}"]')
        for p in s.provisions:
            if p.crate == crate:
                holds = f"<br/>holds {p.holds}" if p.holds else ""
                out.append(f'      r_{ident(p.name)}["<b>{p.name}</b><br/>{p.type}{holds}"]')
        out.append("    end")
    out.append("  end")
    for reg, name, what in s.harness_own:
        out.append(f'  H{ident(name)}["{q(what)}"] -->|"harness registers {q(name)}"| r_{ident(reg)}')
    out.append("```\n")
    out.append("| Name | Type | Holds | Crate | What it is |\n| --- | --- | --- | --- | --- |")
    for p in s.provisions:
        out.append(f"| `{p.name}` | `{p.type}` | {('`' + p.holds + '`') if p.holds else ''} | {p.crate} | {md(p.doc)} |")
    out.append("")

    # --- Extensions vs add-ons --------------------------------------------------------------
    out.append("## Two ways in: extensions and add-ons\n")
    out.append(
        "An extension holds a `Context` directly and may register into any registry. An add-on "
        "is wrapped by the add-on host (`WasmAddOn`), which turns each of its **exports** into "
        "a registration and links only the **imports** (capabilities) it was granted.\n"
    )
    export_target = {
        "activate": ("plugin tree", "on start, and again after a trap"),
        "call-tool": ("tools", "a tool per entry of add-on-info"),
        "on-event": ("event stream", "a listener per subscription"),
        "prompt-part": ("prompts", "text before each model request"),
        "gate": ("gates", "a gate at each point it guards"),
        "handle-call": ("services", "a service per name it provides"),
    }
    unknown = [n for n, _ in s.exports if n not in export_target]
    if unknown:
        raise Stale(f"WIT exports with no place in the export diagram (export_target): {unknown}")
    out.append("```mermaid\nflowchart LR")
    out.append('  subgraph ext["Extension: native Rust, trusted"]')
    out.append('    E["impl Plugin<br/>apply(ctx)"]')
    out.append("  end")
    out.append('  subgraph ao["Add-on: a .wasm component"]')
    out.append("    direction TB")
    for name, _ in s.exports:
        why = export_target[name][1]
        out.append(f'    x_{ident(name)}["export <b>{name}</b><br/><small>{q(why)}</small>"]')
    out.append("  end")
    out.append('  W{{"WasmAddOn<br/>the add-on host"}}')
    out.append('  subgraph give["contributed to: registered through the Context"]')
    for target in dict.fromkeys(t for t, _ in export_target.values()):
        out.append(f'    t_{ident(target)}["{target}"]')
    out.append("  end")
    lent = [c for c in s.capabilities if c.lent]
    out.append('  subgraph use["used through: registries lent to a granted import"]')
    for c in lent:
        out.append(f'    u_{ident(c.lent)}[("{c.lent}")]')
    out.append("  end")
    out.append('  E ==>|"registers into any registry"| give')
    out.append('  E ==>|"injects and calls any registry"| use')
    for name, _ in s.exports:
        out.append(f"  x_{ident(name)} --> W")
    for name, _ in s.exports:
        out.append(f"  W --> t_{ident(export_target[name][0])}")
    for c in lent:
        out.append(f'  W -.->|"import {c.name}"| u_{ident(c.lent)}')
    out.append("```\n")
    out.append(
        "Every other import (files, events, state, clock, …) is served by the add-on host "
        "itself; see [capabilities](capabilities.md).\n"
    )

    # --- Extension kinds ---------------------------------------------------------------------
    out.append("## Extension kinds in the Standard\n")
    out.append(
        "What an agent file can turn on by `kind` (`[extensions.<name>] kind = …`, "
        "`[kernels.*]`, `[secrets.*]`, `[mcp.*]`), read from `crates/corduroy-std`. "
        "Kinds that begin with `x-` are prototypes loaded by an `[experimental]` switch.\n"
    )
    out.append("```mermaid\nmindmap\n  root((Standard))")
    out.append("    kinds")
    for kind, _, exp in s.kinds:
        if not exp:
            out.append(f"      {kind}")
    out.append("    experimental")
    for kind, _, exp in s.kinds:
        if exp:
            out.append(f"      {kind}")
    out.append("```\n")
    return "\n".join(out)


def page_log_and_loop(s: Sources) -> str:
    topics = {t.name: t for t in s.topics}
    out = [HEADER, "# The log and the loop\n"]
    out.append(
        "The conversation is not kept anywhere but the log: it is a projection of `message` "
        "events. So the loop is easiest to read as what it records. Three views of the same "
        "thing: the **states** a session's log moves through, the **order** in which the "
        "standard loop tries things at each step, and **who records what** in one run.\n"
    )

    # --- State diagram --------------------------------------------------------------------
    out.append("## A run, as states of the log\n")
    out.append(
        "Each state is the last event recorded in the session (its topic, and for a `message` "
        "its source). Each arrow is what makes the next one be recorded. A run with no "
        "`run/end` that stops at `gate/decision` (verdict *ask*) or `tool/wait` is **waiting**, "
        "not interrupted: `corduroy continue` asks again rather than restarting it.\n"
    )
    out.append("```mermaid\nstateDiagram-v2")
    states = []
    for a, b, _ in RUN_STATES:
        for st in (a, b):
            if st != "[*]" and st not in states:
                states.append(st)
    for st in states:
        out.append(f'  state "{st}" as {ident(st)}')
    for a, b, label in RUN_STATES:
        src = "[*]" if a == "[*]" else ident(a)
        dst = "[*]" if b == "[*]" else ident(b)
        out.append(f"  {src} --> {dst}" + (f" : {label}" if label else ""))
    out.append(f"  note right of {ident('gate/decision')}\n    verdict ask and no answer yet:\n    the run waits in the log\n  end note")
    out.append(f"  note right of {ident('tool/wait')}\n    a child session or signal:\n    the run waits in the log\n  end note")
    out.append("```\n")
    out.append("Recorded beside a run rather than as a step of it:\n")
    out.append("| Topic | Source | When |\n| --- | --- | --- |")
    for name, when in RUN_SIDE_TOPICS.items():
        out.append(f"| `{name}` | {topics[name].source} | {md(when)} |")
    out.append("")

    # --- Step flowchart ----------------------------------------------------------------------
    out.append("## One step of the standard loop\n")
    out.append(
        "The harness drives a run as a series of steps (`Harness::step_once`); the loop named "
        "by `with_loop` (the `StandardLoop` unless a plugin registers another in `loops`) "
        "decides what each step does (`Run::due`, then `Run::perform`). The first thing that "
        "does something is the step, and its effects are **one commit**. Beside each box: what "
        "it records.\n"
    )
    out.append("```mermaid\nflowchart TD")
    out.append('  start(["next step"])')
    for node, label, recs in STEP_ORDER:
        text = q(label)
        if recs:
            text += "<br/><small><i>records " + q(", ".join(recs)) + "</i></small>"
        if label.endswith("?"):
            out.append(f'  {node}{{{{"{text}"}}}}')
        else:
            out.append(f'  {node}["{text}"]')
    out.append("  start --> requests --> stop")
    out.append('  stop -->|"yes"| ended(["run/end: stopped"])')
    out.append('  stop -->|"no"| queue')
    out.append('  queue -->|"yes: said now"| commit')
    out.append('  queue -->|"no"| ops')
    out.append('  ops -->|"one did something"| commit')
    out.append('  ops -->|"all pass"| compact')
    out.append('  compact -->|"compacted"| commit')
    out.append('  compact -->|"pass"| gates')
    out.append('  gates -->|"decided, or denied"| commit')
    out.append('  gates -->|"verdict ask"| waits(["run waits for a person"])')
    out.append('  gates -->|"pass"| calls')
    out.append('  calls -->|"yes: run them"| commit')
    out.append('  calls -->|"no"| wait')
    out.append('  wait -->|"yes"| waits2(["run waits: a child runs,<br/>or a signal comes"])')
    out.append('  wait -->|"no"| answered')
    out.append('  answered -->|"yes"| fin(["run/end: finished"])')
    out.append('  answered -->|"no"| limit')
    out.append('  limit -->|"yes"| tl(["run/end: turn-limit"])')
    out.append('  limit -->|"no"| ask')
    out.append('  ask --> commit')
    out.append('  commit[("commit: stored in the Log,<br/>then listeners hear it")] -->|"next step"| start')
    out.append("```\n")

    # --- Sequence --------------------------------------------------------------------------
    out.append("## Who records what in one run\n")
    out.append(
        "A run with one tool call that a gate allows. Each `Note` is one **commit**: stored in "
        "the log before any listener (an add-on's `on-event`, an extension's `ctx.on`) or the "
        "next step sees it. The tool call's own trail (`tool/start`, `tool/result`) is "
        "committed one event at a time, so after a crash the log says whether the call never "
        "started, was running, or finished.\n"
    )
    out.append("```mermaid\nsequenceDiagram")
    out.append("  autonumber")
    out.append("  actor Person")
    out.append("  participant H as Harness (loop)")
    out.append("  participant L as Log (EventStream)")
    out.append("  participant G as Gates")
    out.append("  participant M as Provider / model")
    out.append("  participant T as Tool (plugin)")
    out.append("  Person->>H: run_in(session, prompt)")
    out.append("  H->>L: session/start (first run of a session)")
    out.append("  H->>L: message [user]")
    out.append("  H->>M: request (system prompt from Prompts, tools from Tools)")
    out.append("  H->>L: model/shown (first time) + model/request")
    out.append("  M-->>H: pieces, shown live (model/progress checkpoints)")
    out.append("  M-->>H: reply with a tool call")
    out.append("  H->>L: message [agent] + tool/call + usage")
    out.append("  H->>G: decide(tool/call, request)")
    out.append("  G-->>H: verdict (strictest wins)")
    out.append("  H->>L: gate/decision")
    out.append("  H->>L: tool/start")
    out.append("  H->>T: call(input)")
    out.append("  T-->>H: ToolOutput, or a ToolError as data")
    out.append("  H->>L: tool/result [environment]")
    out.append("  H->>L: message [environment] (the step's results)")
    out.append("  H->>M: request again")
    out.append("  H->>L: model/request")
    out.append("  M-->>H: final answer")
    out.append("  H->>L: message [agent] + usage")
    out.append("  H->>L: run/end {status: finished}")
    out.append("```\n")
    out.append(
        "When a gate's verdict is *ask*, the run stops after `gate/decision` and the host "
        "returns; a person's `gate/answer` (`Harness::answer`) takes it on from there. When a "
        "tool waits (`call::wait_for`, as a sub-agent's `delegate` does), the run stops after "
        "`tool/wait`; the `signal` that the child's end records brings the `tool/result`.\n"
    )
    return "\n".join(out)


def page_events(s: Sources) -> str:
    out = [HEADER, "# Events\n"]
    out.append(
        "Every topic on the event stream, read from "
        "[`docs/reference/events.md`](../reference/events.md) (which a test keeps in step with "
        "the code). Any plugin can listen: an extension with `ctx.on(pattern, …)`, an add-on "
        "by listing topic globs as `subscriptions` in its `add-on-info` (heard through "
        "`on-event`, after the event is stored). Events never return values: a plugin that "
        "must *decide* is a gate, asked at a decision point.\n"
    )
    sections: dict[str, list[Topic]] = {}
    for t in s.topics:
        sections.setdefault(t.section, []).append(t)

    out.append("## Every topic, by where it comes from\n")
    out.append("```mermaid\nmindmap\n  root((event stream))")
    for section, ts in sections.items():
        out.append(f"    {ident(section)}[{section}]")
        for t in ts:
            out.append(f"      {t.name}")
    out.append("```\n")

    out.append("## Who records each topic\n")
    out.append("```mermaid\nflowchart LR")
    sources: dict[str, list[str]] = {}
    for t in s.topics:
        src = t.source.replace("`", "")
        key = "harness" if src.startswith("harness") else src
        for part in re.split(r",\s*| or ", key):
            part = part.strip()
            if part in ("user", "agent", "environment", "harness"):
                sources.setdefault(part, []).append(t.name)
            elif part:
                sources.setdefault("a plugin", []).append(t.name)
    labels = {
        "user": "user: a person",
        "agent": "agent: the model",
        "environment": "environment: tool results",
        "harness": "harness: the loop and the add-on host",
        "a plugin": "plugin:&lt;name&gt;: an extension or add-on",
    }
    for src, names in sources.items():
        out.append(f'  s_{ident(src)}(["{labels.get(src, src)}"])')
        unique = list(dict.fromkeys(names))
        out.append(f'  s_{ident(src)} --> t_{ident(src)}["{q("<br/>".join(unique))}"]')
    out.append("```\n")

    out.append("## Who listens\n")
    out.append(
        "The shipped add-ons that subscribe to topics, read from each add-on's `add-on-info`. "
        "Extensions listen with `ctx.on` and are not drawn here.\n"
    )
    out.append("```mermaid\nflowchart LR")
    heard = sorted({topic for a in s.add_ons for topic in a.subscribes})
    for topic in heard:
        out.append(f'  t_{ident(topic)}["{topic}"]')
    for a in s.add_ons:
        if a.subscribes:
            out.append(f'  a_{ident(a.name)}(["{a.name}"])')
            for topic in a.subscribes:
                out.append(f"  t_{ident(topic)} --> a_{ident(a.name)}")
    out.append("```\n")

    out.append("## Decision points\n")
    out.append(
        "Where a plugin can say *no* before something happens. A gate is asked only at a "
        "declared point; the strictest verdict wins and is recorded (`gate/decision`) before "
        "the thing happens.\n"
    )
    out.append("```mermaid\nflowchart LR")
    for point, where in s.points:
        out.append(f'  p_{ident(point)}{{"{point}<br/>declared by {where}"}}')
    for a in s.add_ons:
        for point in a.guards:
            out.append(f'  g_{ident(a.name)}(["gate: {a.name}"]) --> p_{ident(point)}')
    for point, cap in s.decided_by.items():
        out.append(f'  p_{ident(point)} -.->|"guards uses of"| c_{ident(cap)}[/"capability {cap}"/]')
    out.append("```\n")

    out.append("## The topics\n")
    for section, ts in sections.items():
        out.append(f"### {section}\n")
        out.append("| Topic | Source | What |\n| --- | --- | --- |")
        for t in ts:
            out.append(f"| `{t.name}` | {md(t.source)} | {md(t.what)} |")
        out.append("")
    return "\n".join(out)


def scope_text(grant) -> str:
    """A grant of the agent file, as text: its allow patterns, and `deny` ones after."""
    if isinstance(grant, str):
        return f"`{grant}`"
    if isinstance(grant, list):
        return ", ".join(f"`{g}`" for g in grant)
    allow = ", ".join(f"`{g}`" for g in grant.get("allow", []))
    deny = ", ".join(f"`{g}`" for g in grant.get("deny", []))
    return allow + (f"; deny {deny}" if deny else "")


def page_capabilities(s: Sources) -> str:
    out = [HEADER, "# Capabilities\n"]
    out.append(
        "An add-on has no authority of its own: no WASI, no clock, files or network except "
        "through the **imports** of the add-on world, each one a capability. Only the ones it "
        "was granted are linked, and every host call is checked against the grant's **scope** "
        "(allow and deny patterns, deny wins) before it acts. Extensions are native and checked "
        "by nothing: capabilities are for add-ons only.\n"
    )

    # --- Overview -------------------------------------------------------------------------
    out.append("## What each capability reaches\n")
    out.append(
        "Grouped by the part of the system behind it. A capability the add-on host serves "
        "through a registry is drawn through that registry (read from "
        "`LENT` in `crates/corduroy-add-on/src/lib.rs`).\n"
    )
    out.append("```mermaid\nflowchart LR")
    out.append('  A(["add-on"]) --> check{"linked only if granted<br/>scope checked at every call<br/>protected paths refused"}')
    areas: dict[str, list[Capability]] = {}
    for c in s.capabilities:
        areas.setdefault(CAPABILITY_AREAS[c.name][0], []).append(c)
    for area, caps in areas.items():
        out.append(f'  subgraph {ident(area)}["{area}"]')
        for c in caps:
            out.append(f'    c_{ident(c.name)}["<b>{c.name}</b><br/>{q(CAPABILITY_AREAS[c.name][1])}"]')
        out.append("  end")
        for c in caps:
            out.append(f"  check --> c_{ident(c.name)}")
    lent_drawn = set()
    for c in s.capabilities:
        if c.lent:
            if c.lent not in lent_drawn:
                out.append(f'  r_{ident(c.lent)}[("{c.lent} registry")]')
                lent_drawn.add(c.lent)
            out.append(f"  c_{ident(c.name)} --> r_{ident(c.lent)}")
    out.append('  r_kernels --> proc["shell-kernel, confined-kernel, …<br/>(an extension)"]') if "kernels" in lent_drawn else None
    out.append('  r_http --> net["UreqClient<br/>(corduroy-http)"]') if "http" in lent_drawn else None
    out.append('  r_models --> prov["providers<br/>(corduroy-providers)"]') if "models" in lent_drawn else None
    out.append('  r_secrets --> vault["keyring, env, sign-in<br/>(extensions)"]') if "secrets" in lent_drawn else None
    out.append("```\n")
    out.append(f"Not capabilities, linked with no grant: {', '.join('`' + u + '`' for u in s.ungranted)}.\n")

    # --- A host call ------------------------------------------------------------------------
    out.append("## One host call\n")
    out.append("What happens when an add-on calls a capability's function, e.g. `fs-read.read(path)`.\n")
    out.append("```mermaid\nsequenceDiagram")
    out.append("  participant A as Add-on")
    out.append("  participant H as Add-on host (HostState)")
    out.append("  participant R as Resource (file, kernel, client…)")
    out.append("  participant L as Log")
    out.append("  A->>H: fs-read.read(\"src/main.rs\")")
    out.append("  H->>H: resolve: absolute path, links followed")
    out.append("  H->>H: protected path? (host binary, cache, agent file, log)")
    out.append("  H->>H: scope: allow patterns, then deny wins")
    out.append("  alt outside the grant")
    out.append("    H->>L: capability/denied {add-on, capability, resource, call}")
    out.append("    H-->>A: host-error denied")
    out.append("  else within it")
    out.append("    H->>R: act (bounded wait for llm and http)")
    out.append("    R-->>H: result")
    out.append("    H-->>A: ok")
    out.append("  end")
    out.append("```\n")

    # --- Events per capability --------------------------------------------------------------
    out.append("## What a capability records\n")
    out.append("Any refused call records `capability/denied`. Beyond that:\n")
    out.append("```mermaid\nflowchart LR")
    for cap, topics in CAPABILITY_TOPICS.items():
        out.append(f'  c_{ident(cap)}["{cap}"]')
        for topic in topics:
            out.append(f'  c_{ident(cap)} --> e_{ident(topic)}(["{topic}"])')
    out.append("```\n")

    # --- Default agent grants ---------------------------------------------------------------
    out.append("## What the default agent grants\n")
    out.append(
        "Each add-on of the agent `corduroy init` writes, and the capabilities its entry grants "
        "(read from the `DEFAULT` agent file in `crates/corduroy-cli/src/agent.rs`). Dashed: "
        "off by default. The table below gives each grant's scope.\n"
    )
    out.append("```mermaid\nflowchart LR")
    entries = s.default_agent.get("add-ons", [])
    used = []
    for entry in entries:
        for cap in entry.get("grants", {}):
            if cap not in used:
                used.append(cap)
    by_area: dict[str, list[str]] = {}
    for cap in used:
        by_area.setdefault(CAPABILITY_AREAS[cap][0], []).append(cap)
    for area, caps in by_area.items():
        out.append(f'  subgraph g_{ident(area)}["{area}"]')
        for cap in caps:
            out.append(f'    c_{ident(cap)}[/"{cap}"/]')
        out.append("  end")
    for entry in entries:
        name = entry["name"]
        node = f"a_{ident(name)}"
        out.append(f'  {node}(["{name}"])')
        arrow = "-.->" if entry.get("enabled") is False else "-->"
        for cap in entry.get("grants", {}):
            out.append(f"  {node} {arrow} c_{ident(cap)}")
    out.append("```\n")
    out.append("| Add-on | Grants | Guards | Hears | Prompt | Provides |\n| --- | --- | --- | --- | --- | --- |")
    info = {a.name: a for a in s.add_ons}
    for entry in entries:
        a = info.get(entry["name"])
        grants = "<br/>".join(
            f"`{c}`: {md(scope_text(g))}" for c, g in entry.get("grants", {}).items()
        ) or "none"
        out.append(
            f"| `{entry['name']}`{' (off)' if entry.get('enabled') is False else ''} | {grants} | "
            f"{', '.join(f'`{g}`' for g in a.guards) if a else ''} | "
            f"{', '.join(f'`{t}`' for t in a.subscribes) if a else ''} | "
            f"{'yes' if a and a.prompt else ''} | "
            f"{', '.join(f'`{p}`' for p in a.provides) if a else ''} |"
        )
    out.append("")

    # --- The table ------------------------------------------------------------------------
    out.append("## The capabilities\n")
    out.append("From the WIT world and [`docs/reference/capabilities.md`](../reference/capabilities.md).\n")
    out.append("| Capability | Area | Functions | Lets an add-on | Scope matches |\n| --- | --- | --- | --- | --- |")
    for c in s.capabilities:
        funcs = ", ".join(f"`{f}`" for f in c.functions)
        out.append(f"| `{c.name}` | {CAPABILITY_AREAS[c.name][0]} | {funcs} | {md(c.lets)} | {md(c.scope)} |")
    out.append("")
    return "\n".join(out)


PAGES = {
    "building-blocks.md": page_building_blocks,
    "log-and-loop.md": page_log_and_loop,
    "events.md": page_events,
    "capabilities.md": page_capabilities,
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true", help="fail if a page is stale")
    args = parser.parse_args()
    try:
        sources = read_all()
        check_notes(sources)
        pages = {name: render(sources).rstrip() + "\n" for name, render in PAGES.items()}
    except Stale as stale:
        print(f"docs/diagrams: {stale}", file=sys.stderr)
        return 1
    stale = []
    for name, text in pages.items():
        path = HERE / name
        if path.exists() and path.read_text(encoding="utf-8") == text:
            continue
        if args.check:
            stale.append(name)
        else:
            path.write_text(text, encoding="utf-8")
            print(f"wrote docs/diagrams/{name}")
    if stale:
        print(
            f"docs/diagrams: stale: {', '.join(stale)}. Run `python3 docs/diagrams/generate.py`.",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
