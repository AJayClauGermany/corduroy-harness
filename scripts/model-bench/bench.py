#!/usr/bin/env python3
"""Drive `corduroy` from outside, as another harness would, through a list of tasks against a
real (small, local) model, several times each, and write down what happened.

    scripts/model-bench/run.sh --models all                         # every known model, unattended
    scripts/local-model.sh start
    cargo build --release -p corduroy-cli && cargo add-ons
    sudo python3 scripts/model-bench/bench.py --trials 3            # everything, one model
    sudo python3 scripts/model-bench/bench.py --only read,edit      # some tasks
    python3 scripts/model-bench/bench.py --summary RESULTS.jsonl    # the table again
    python3 scripts/model-bench/bench.py --compare OUT              # the models side by side

The tasks are in `tasks.py`. Each one sets a workspace up, runs the command (`run`, `continue`,
`stop`, a signal) and then checks the outcome from outside: files, exit codes, the event log.

**The agent must not be able to read its own exam.** Its shell kernel is not a sandbox, so run
as root on Linux this drops the agent to an unprivileged user (`--user`, made if missing) and
keeps this directory, every expected value and every hidden test where that user cannot read
them. On macOS the agent runs under `sandbox-exec` with those places denied, which needs no
root. Where neither is to be had there is no such wall, and the summary says so.

Nothing here is a test of the repository (`cargo t` never runs it): it needs a model and
takes hours. Standard library only.
"""

from __future__ import annotations

import argparse
import functools
import json
import os
import platform
import pwd
import re
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import tomllib
import traceback
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
DEFAULT_URL = "http://127.0.0.1:8080/v1/chat/completions"
LOCAL_MODEL = ROOT / "scripts/local-model.sh"
# What every result was measured at, and what the agent files say: not the script's default,
# which is larger, so that results from before and after it stay comparable.
CONTEXT = "16384"
MACOS = platform.system() == "Darwin"


@functools.cache
def tool_places() -> tuple[str, ...]:
    """Where macOS keeps what `/usr/bin/python3`, `cc`, `make` and `git` really are. Those
    four are stubs: each reads the link in `/var/select` and runs the program of that name in
    the developer directory, and one that cannot read either only prints `xcode-select`
    errors. `/bin/sh` reads `/var/select` too, and `curl` its configuration in `/etc/ssl`."""
    places = [
        "/private/var/select",
        "/private/var/db/xcode_select_link",
        "/Library/Developer/CommandLineTools",
        "/private/etc/ssl",
        # `git` stops at a system configuration it may not look for; there is none to find.
        "/private/etc/gitconfig",
        "/private/etc/localtime",
        "/private/var/db/timezone",
    ]
    try:
        chosen = subprocess.run(
            ["/usr/bin/xcode-select", "-p"], capture_output=True, text=True, timeout=10, check=False
        ).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        chosen = ""
    # Xcode in place of the command line tools: the whole application, which the tools in
    # its developer directory reach back into.
    application = re.match(r"(/.+?\.app)(/|$)", chosen)
    if application:
        places.append(application.group(1))
    elif chosen.startswith("/") and chosen not in places:
        places.append(chosen)
    # The sandbox judges a path by where it really is, so each place is named by that as
    # well, and so is whatever the links in /var/select point at.
    select = Path("/private/var/select")
    try:
        links = [str(entry) for entry in select.iterdir()]
    except OSError:
        links = []
    for place in ["/var/select", *links, *places[:]]:
        real = os.path.realpath(place)
        for spelling in (place, real):
            if spelling not in places and spelling != "/":
                places.append(spelling)
    return tuple(places)


@functools.cache
def developer_dir() -> str:
    """The developer directory the sandboxed tools are told to use: the command line tools
    where they are installed (they ask for nothing outside their own directory), or else
    what `xcode-select` has chosen."""
    tools = "/Library/Developer/CommandLineTools"
    if os.path.exists(f"{tools}/usr/bin/python3"):
        return tools
    try:
        return subprocess.run(
            ["/usr/bin/xcode-select", "-p"], capture_output=True, text=True, timeout=10, check=False
        ).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return ""


# `/var`, `/tmp` and `/etc` are links into `/private`, and with everything denied a path
# through one cannot even be followed (`/var/select`, `/etc/gitconfig`, `/var/folders/...`).
# Each pattern matches the link alone, nothing beneath it: SRT turns a pattern into a rule
# for exactly that path, where a plain entry would open the whole directory behind the link.
LINKS = ["/va[r]", "/tm[p]", "/et[c]"]


@functools.cache
def own_temporary() -> str:
    """The person's own temporary directory (`/var/folders/.../T`). `cc` and the stubs in
    /usr/bin write there whatever `TMPDIR` says, so behind the wall it is in reach: what
    other programs of the person's keep there can be read, and trials can leave each other
    files in it. Nothing else of the person's is."""
    try:
        said = subprocess.run(
            ["/usr/bin/getconf", "DARWIN_USER_TEMP_DIR"],
            capture_output=True, text=True, timeout=10, check=False,
        ).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return ""
    return os.path.realpath(said) if said.startswith("/") else ""


# SRT forbids, in the directory it is started in, what could later run outside the sandbox
# with the person's rights: a repository's hooks and configuration, and so `.git` itself,
# which then cannot be made (`git init` fails). A trial's workspace is thrown away and
# nothing outside the wall runs in it, so SRT is started in an empty directory of its own
# and what it runs goes back to where it was asked from.
LAUNCH = """launch=$1 srt=$2 settings=$3; shift 3; here=$PWD
cd "$launch" || exit 126
exec "$srt" --settings "$settings" -- /bin/sh -c 'cd "$0" && exec "$@"' "$here" "$@"
"""


def srt_env(scratch: Path) -> dict:
    """What `srt` is started with for a sandboxed shell: a home and a temporary directory
    of the trial's own, since the person's are behind the wall (`git` stops at a
    `~/.gitconfig` it may not read, a compiler at a temporary file it may not write).

    The temporary directory is named as `CLAUDE_CODE_TMPDIR`, which SRT hands to what it
    runs as `TMPDIR`. `TMPDIR` itself is left alone: SRT keeps a socket of its own there,
    outside the wall, and a socket's path has 104 bytes, which a trial's directory is past."""
    home, temporary = scratch / "home", scratch / "tmp"
    for made in (home, temporary):
        made.mkdir(parents=True, exist_ok=True)
    # `CLAUDE_TMPDIR` is what earlier versions of SRT read.
    told = {
        "HOME": str(home),
        "CLAUDE_CODE_TMPDIR": str(temporary),
        "CLAUDE_TMPDIR": str(temporary),
    }
    # The stubs in /usr/bin look for the developer directory through `/var/select`, and
    # `/var` is a link the sandbox does not let them follow, whatever is allowed beyond it.
    # Told where it is, they do not look.
    developer = developer_dir()
    if developer:
        told["DEVELOPER_DIR"] = developer
    return told


def srt_prefix(
    srt: str, settings: Path, workspace: Path, *read_only: Path, scratch: Path | None = None
) -> list[str]:
    """Constrain tool processes, leaving model connections in the trusted CLI.

    The wall is for the exam: nothing of the person's files, the checks or another trial is
    read. What the tasks have the agent use stays in reach: the system's tools and macOS's
    developer tools to read, the workspace and `scratch` to write, and loopback, which a
    task that starts a server and fetches from it needs (so a service of the person's on
    loopback can be reached too; nothing further out can)."""
    def literal(path: Path) -> dict:
        return {"path": str(path), "literal": True}

    state = literal(workspace / ".corduroy")
    runtime = ["/bin", "/usr/bin", "/usr/lib", "/usr/libexec", "/usr/share", "/System/Library",
               "/dev/null", "/dev/urandom", "/private/etc/passwd", "/private/etc/group"]
    written = [workspace, *([scratch] if scratch else [])]
    launch = scratch / "launch" if scratch else settings.with_suffix(".cwd")
    launch.mkdir(parents=True, exist_ok=True)
    shared = [own_temporary()] if own_temporary() else []
    settings.write_text(json.dumps({
        "network": {"allowedDomains": [], "deniedDomains": ["*"], "allowLocalBinding": True},
        "filesystem": {
            "denyRead": ["/", state],
            "allowRead": runtime
            + LINKS
            + list(tool_places())
            + shared
            + [literal(path) for path in (*written, *read_only, launch)],
            "allowWrite": [literal(path) for path in written] + shared,
            "denyWrite": ["/tmp/claude", state],
        },
    }))
    return ["/bin/sh", "-c", LAUNCH, "srt-launch", str(launch), srt, str(settings)]


def check_srt(srt: str, path: str) -> None:
    """A successful shell must enter the sandbox, do trial I/O, and be refused a file
    outside the workspace, to read and to write. (What the tasks need there is tried
    afterwards, by `unusable`.)"""
    # Not in the person's temporary directory, which is in the sandbox's reach: the file
    # that must be refused would be allowed there.
    runs = ROOT / ".bench-runs"
    runs.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=runs, prefix="srt-check-") as temporary:
        root = Path(temporary).resolve()
        workspace = root / "workspace"
        workspace.mkdir()
        (workspace / "inside").write_text("inside\n")
        outside = root / "outside"
        outside.write_text("outside\n")
        prefix = srt_prefix(srt, root / "settings.json", workspace)
        probe = '''
            IFS= read -r line < inside && test "$line" = inside || exit 10
            printf 'ok\\n' > new && /bin/rm new || exit 11
            if (IFS= read -r line < "$1"); then exit 12; fi
            if (printf 'bad\\n' >> "$1"); then exit 13; fi
            printf 'srt-check-ok\\n'
        '''
        result = subprocess.run(
            [*prefix, "/bin/sh", "-c", probe, "probe", str(outside)],
            cwd=workspace, env={"PATH": path, "HOME": str(Path.home())},
            capture_output=True, text=True, timeout=30, check=False,
        )
        if result.returncode or "srt-check-ok" not in result.stdout.splitlines():
            raise RuntimeError(f"SRT probe failed (exit {result.returncode}): {result.stderr.strip()}")

# What the default agent has beyond the local-model example: searching without a shell, and
# the date. `corduroy init` writes both.
EXTRA_ADD_ONS = """
[[add-ons]]
name = "search"
path = "search.wasm"
grants = { fs-read = ["{workspace}/**"] }

[[add-ons]]
name = "today"
path = "today.wasm"
grants = { clock = "wall" }
"""

# The agent every task starts from, and the one with the fewest tools (`--lean`).
AGENT = "examples/local-model/corduroy.toml"
LEAN_AGENT = "examples/local-model-lean/corduroy.toml"
# The agents a run can start from (`--agent`): the same model with another harness around
# it, which is how what the harness does is measured apart from what the model can.
AGENTS = {
    "default": AGENT,
    "lean": LEAN_AGENT,
    # The lean agent with the `[experimental]` switches meant for a small model on.
    "small": "examples/small-model/corduroy.toml",
    # The same, able to write add-ons of its own (`GROWING`).
    "growing": "examples/small-model/corduroy.toml",
}
# What the `growing` agent has over the `small` one: the switch `packages`.
GROWING = ("\n[experimental]\n", "\n[experimental]\npackages = true\n")

SCRIPT_HOST = ROOT / "add-ons/target/guests/script_host_js.wasm"

# How the result of a call `nudges` did not run again begins (`corduroy_std::nudges`).
REPEATED = "not run: this exact call was made"


# The bare names `corduroy init` gives the tools of `EXTRA_ADD_ONS`, for the `[tools]` table
# of an agent they are added to.
EXTRA_NAMES = {
    "search": ['grep = "search__grep"', 'find = "search__find"'],
    "today": ['now = "today__now"'],
}


def with_extra_names(text: str, extra: str) -> str:
    """`text`, an agent file, with the bare names of the add-ons in `extra` put in its
    `[tools]` table, as `corduroy init` writes them."""
    added = [add_on.get("name") for add_on in tomllib.loads(extra).get("add-ons", [])] if extra else []
    lines = [line for name in added for line in EXTRA_NAMES.get(name, [])]
    if not lines:
        return text
    if "\n[tools]\n" not in text:
        return text + "\n[tools]\n" + "\n".join(lines) + "\n"
    return text.replace("\n[tools]\n", "\n[tools]\n" + "\n".join(lines) + "\n", 1)


def extra_add_ons(base: str) -> str:
    """`EXTRA_ADD_ONS` without the add-ons the agent file `base` already has: a name
    belongs to one add-on."""
    have = {add_on.get("name") for add_on in tomllib.loads(base).get("add-ons", [])}
    entries = ["[[add-ons]]" + entry for entry in EXTRA_ADD_ONS.split("[[add-ons]]")[1:]]
    kept = [entry for entry in entries if tomllib.loads(entry)["add-ons"][0]["name"] not in have]
    return "".join("\n" + entry.rstrip("\n") + "\n" for entry in kept)


class Config:
    """What one invocation of the bench runs with."""

    def __init__(self, args: argparse.Namespace) -> None:
        self.url: str = args.url
        self.out = Path(args.out).resolve()
        self.timeout: int = args.timeout
        self.workspace_name: str = args.workspace_name
        self.agent_name: str = getattr(args, "agent", None) or (
            "lean" if getattr(args, "lean", False) else "default"
        )
        self.lean: bool = self.agent_name == "lean"
        self.agent = AGENTS[self.agent_name]
        self.user: str | None = None
        self.uid = self.gid = None
        self.home = None
        self.binary = Path(args.binary).resolve()
        self.add_ons = Path(args.add_ons).resolve()
        self.model: str = args.label
        # A hosted model in the local one's place: the provider's kind and the model's name.
        self.provider: str | None = args.provider
        self.model_id: str | None = args.model_id
        self.keyring_secret: str | None = args.keyring_secret
        self.key_env: str | None = None if self.keyring_secret else args.api_key_env or (
            {"anthropic": "ANTHROPIC_API_KEY", "openai": "OPENAI_API_KEY"}.get(args.provider or "")
        )
        self.platform = f"{platform.system()} {platform.machine()}"
        self.srt = args.srt_path
        self.srt_path_env = args.srt_path_env
        if self.srt and not self.out.is_relative_to(ROOT / ".bench-runs"):
            raise SystemExit("--srt needs an output directory under .bench-runs in this checkout")
        # macOS: no user to drop to without an administrator's tools, but a sandbox profile
        # that denies the same places, for which nobody has to be root.
        self.sandbox = MACOS and not self.srt and shutil.which("sandbox-exec") is not None
        if os.geteuid() == 0 and not MACOS:
            try:
                entry = pwd.getpwnam(args.user)
            except KeyError:
                subprocess.run(["useradd", "--create-home", args.user], check=True)
                entry = pwd.getpwnam(args.user)
            self.user, self.uid, self.gid, self.home = (
                args.user,
                entry.pw_uid,
                entry.pw_gid,
                entry.pw_dir,
            )

    def stage(self) -> None:
        """Copy the command and its add-ons to where the agent's user can read them, and
        close this directory and the results to it."""
        stage = self.out / "stage"
        (stage / "add-ons").mkdir(parents=True, exist_ok=True)
        # A new file each time, moved into place: written over the one a run before this
        # left, a rebuilt command keeps that file's identity, and macOS, which remembers a
        # program's signature by it, kills the new one as it starts (exit -9, no output).
        fresh = stage / "corduroy.new"
        fresh.unlink(missing_ok=True)
        shutil.copy2(self.binary, fresh)
        os.replace(fresh, stage / "corduroy")
        for wasm in self.add_ons.glob("*.wasm"):
            shutil.copy2(wasm, stage / "add-ons" / wasm.name)
        # The script host, which runs the packages the `growing` agent writes; built apart
        # from the add-ons (`scripts/guests.sh`).
        # One already among `--add-ons` is another build's, kept beside its command.
        if self.agent_name == "growing" and not (self.add_ons / SCRIPT_HOST.name).exists():
            if not SCRIPT_HOST.exists():
                raise SystemExit(f"--agent growing needs {SCRIPT_HOST}: run scripts/guests.sh")
            shutil.copy2(SCRIPT_HOST, stage / "add-ons" / SCRIPT_HOST.name)
        shutil.copy2(HERE / "mcp_vault.py", stage / "mcp_vault.py")
        self.binary = stage / "corduroy"
        self.add_ons = stage / "add-ons"
        self.vault = stage / "mcp_vault.py"
        if self.user:
            os.chmod(HERE, 0o700)
            for path in [self.out, stage, stage / "add-ons"]:
                os.chmod(path, 0o755)

    @property
    def isolated(self) -> bool:
        return bool(self.user) or self.sandbox or bool(self.srt)

    def wall(self, *hidden: Path) -> list[str]:
        """What goes before a command on macOS so that it cannot read the checks, the results
        or the `hidden` directories. Empty elsewhere, where `demote` does it."""
        if not self.sandbox:
            return []
        denied = " ".join(
            f'(subpath "{path}")' for path in (HERE, self.out / "private", *hidden)
        )
        profile = f"(version 1)(allow default)(deny file-read* file-write* {denied})"
        return ["sandbox-exec", "-p", profile]

    def hosted(self, text: str) -> str:
        """Agent-file text written for the local model, as it reads for a hosted one: the
        provider keeps its name (`local`), so only its kind and the model's name change."""
        if not self.provider:
            return text
        key = f'\napi_key_env = "{self.key_env}"' if self.key_env else ""
        if self.keyring_secret:
            key = f'\nsecret = "{self.keyring_secret}"'
        text = text.replace(
            f'kind = "openai-compatible"\nbase_url = "{DEFAULT_URL}"',
            f'kind = "{self.provider}"{key}',
        )
        text = text.replace('model = "local" ', f'model = "{self.model_id}" ')
        text = text.replace("[providers.local.models.local]\ncontext_tokens = 16384", "")
        return text.replace("local/local", f"local/{self.model_id}")

    def demote(self) -> dict:
        """Arguments for `subprocess` that run a child as the agent's user."""
        if not self.user:
            return {}
        return {"user": self.uid, "group": self.gid, "extra_groups": []}

    def env(self, extra: dict | None = None, *, provider_key: bool = True) -> dict:
        env = {
            "PATH": self.srt_path_env or os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": self.home or os.environ.get("HOME", "/"),
            "USER": self.user or os.environ.get("USER", ""),
            "LANG": "C.UTF-8",
            "CORDUROY_ADD_ON_PATH": str(self.add_ons),
        }
        # Keyring values are read only by the command, never by this runner. Forward an
        # environment key only when that credential source was selected.
        if provider_key and self.provider and self.key_env and self.key_env in os.environ:
            env[self.key_env] = os.environ[self.key_env]
        env.update(extra or {})
        return env


class Ran:
    """One command that was run: how it ended and what it printed."""

    def __init__(self, code: int | None, out: str, err: str, seconds: float, timed_out: bool):
        self.code, self.out, self.err, self.seconds, self.timed_out = (
            code,
            out,
            err,
            seconds,
            timed_out,
        )


class Trial:
    """One attempt at one task: a fresh workspace, an agent file beside it, and the checks."""

    def __init__(self, config: Config, task: str, number: int) -> None:
        self.config = config
        self.dir = config.out / "trials" / task / str(number)
        if self.dir.exists():
            shutil.rmtree(self.dir)
        self.ws = self.dir / config.workspace_name
        self.private = self.dir / "private"
        self.ws.mkdir(parents=True)
        self.private.mkdir(mode=0o700)
        self.agent = self.dir / "corduroy.toml"
        base = (ROOT / config.agent).read_text()
        if config.agent_name == "growing":
            assert GROWING[0] in base, "the small agent has no [experimental] table"
            base = base.replace(*GROWING, 1)
        extra = extra_add_ons(base)
        hosted = config.hosted(base).replace(DEFAULT_URL, config.url)
        self.agent_text = with_extra_names(hosted, extra) + extra
        if config.keyring_secret:
            self.agent_text += f'\n[secrets.{config.keyring_secret}]\nkind = "keyring"\n'
        if config.srt:
            fixtures = [config.vault] if task == "mcp" else []
            self.scratch = self.dir / "scratch"
            prefix = srt_prefix(
                config.srt, self.private / "srt.json", self.ws, *fixtures, scratch=self.scratch
            )
            told = ", ".join(
                f"{name} = {json.dumps(value, ensure_ascii=False)}"
                for name, value in srt_env(self.scratch).items()
            )
            self.agent_text = self.agent_text.replace(
                '[kernels.shell]\nkind = "shell"\n',
                f'[kernels.shell]\nkind = "shell"\nprefix = {json.dumps(prefix, ensure_ascii=False)}\n'
                f"env = {{ {told} }}\n",
                1,
            )
        self.failures: list[str] = []
        self.notes: list[str] = []
        self.commands: list[dict] = []
        self._own(self.dir)
        self._own(self.ws)
        if config.user:
            # Models served side by side each have a user of their own (`--jobs`): a trial
            # is its agent's alone, so that none finds a neighbour's work while it is made.
            os.chmod(self.dir, 0o700)

    # -- setting up ---------------------------------------------------------------------

    def _own(self, path: Path) -> None:
        if self.config.user:
            os.chown(path, self.config.uid, self.config.gid)

    def token(self, n: int = 4) -> str:
        """A value nobody could guess, new for this trial."""
        return secrets.token_hex(n)

    def write(self, name: str, content: str, base: Path | None = None) -> Path:
        path = (base or self.ws) / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
        if self.config.user:
            current = path
            while current != (base or self.ws) and current != current.parent:
                self._own(current)
                current = current.parent
        return path

    def read(self, name: str) -> str | None:
        try:
            return (self.ws / name).read_text(errors="replace")
        except OSError:
            return None

    def configure(self, old: str | None = None, new: str = "", append: str = "") -> None:
        """Change the agent file: replace `old` with `new`, or add `append` at its end
        (top-level keys cannot be appended: replace them)."""
        old, new, append = (
            None if old is None else self.config.hosted(old),
            self.config.hosted(new),
            self.config.hosted(append),
        )
        if old is not None:
            if old not in self.agent_text:
                raise RuntimeError(f"the agent file has no {old!r}")
            self.agent_text = self.agent_text.replace(old, new)
        self.agent_text += append

    def turns(self, limit: int) -> None:
        """Give each run at most `limit` turns, in place of the agent file's `max_turns`."""
        line = f"max_turns = {limit}"
        if re.search(r"(?m)^max_turns\s*=\s*\d+", self.agent_text):
            self.agent_text = re.sub(r"(?m)^max_turns\s*=\s*\d+", line, self.agent_text, count=1)
        else:
            # A top-level key has to come before the first table.
            self.agent_text = line + "\n" + self.agent_text

    def unreachable(self) -> None:
        """Point the agent at a model that is not there."""
        nowhere = "http://127.0.0.1:9/v1/chat/completions"
        if self.config.provider:
            kind = f'kind = "{self.config.provider}"'
            self.agent_text = self.agent_text.replace(kind, f'{kind}\nbase_url = "{nowhere}"', 1)
        else:
            self.agent_text = self.agent_text.replace(self.config.url, nowhere)

    def sh(
        self, command: str, cwd: Path | None = None, timeout: int = 60, private: bool = False
    ) -> Ran:
        """A command in the workspace, as the agent's user (for setting up, and for running
        what the model wrote: never as root)."""
        directory = cwd or self.ws
        argv = ["sh", "-c", command]
        env = {}
        if self.config.srt:
            argv = srt_prefix(
                self.config.srt, self.private / "srt-check.json", directory, scratch=self.scratch
            ) + argv
            env = srt_env(self.scratch)
        return self._spawn(argv, directory, None, timeout, env, private, provider_key=not self.config.srt)

    def walled(self, argv: list[str], private: bool = False) -> list[str]:
        """`argv` behind the macOS wall; the trial's own private directory is behind it too
        unless `private` says the command is a check that runs there."""
        return self.config.wall(*([] if private else [self.private])) + argv

    # -- driving ------------------------------------------------------------------------

    def _spawn(self, argv, cwd, stdin, timeout, env, private=False, *, provider_key=True) -> Ran:
        started = time.monotonic()
        process = subprocess.Popen(
            self.walled(argv, private),
            cwd=cwd,
            stdin=subprocess.PIPE if stdin is not None else subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env=self.config.env(env, provider_key=provider_key),
            text=True,
            start_new_session=True,
            **self.config.demote(),
        )
        timed_out = False
        try:
            out, err = process.communicate(stdin, timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
            os.killpg(process.pid, signal.SIGKILL)
            out, err = process.communicate()
        return Ran(process.returncode, out, err, time.monotonic() - started, timed_out)

    def argv(self, *args: str, session: str = "main") -> list[str]:
        self.agent.write_text(self.agent_text)
        return [
            str(self.config.binary),
            "--agent",
            str(self.agent),
            "--workspace",
            str(self.ws),
            "--session",
            session,
            *args,
        ]

    def corduroy(self, *args, session="main", stdin=None, timeout=None, env=None) -> Ran:
        """Run the command to its end, as another harness would: arguments in, exit code and
        text out."""
        ran = self._spawn(
            self.argv(*args, session=session),
            self.ws,
            stdin,
            timeout or self.config.timeout,
            env or {},
        )
        self.commands.append(
            {
                "args": list(args),
                "session": session,
                "code": ran.code,
                "seconds": round(ran.seconds, 1),
                "timed_out": ran.timed_out,
                "stdout": ran.out[-6000:],
                "stderr": ran.err[-2000:],
            }
        )
        if ran.timed_out:
            self.note(f"`{args[0]}` was killed after {timeout or self.config.timeout}s")
        return ran

    def run(self, prompt: str, **kwargs) -> Ran:
        return self.corduroy("run", prompt, **kwargs)

    def start(self, prompt: str, session: str = "main", env=None) -> subprocess.Popen:
        """Start a run and return at once, for the tasks that interrupt it."""
        return subprocess.Popen(
            self.walled(self.argv("run", prompt, session=session)),
            cwd=self.ws,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env=self.config.env(env or {}),
            text=True,
            **self.config.demote(),
        )

    def wait_for(self, predicate, seconds: int = 600) -> bool:
        """Wait until the log satisfies `predicate` (given its events)."""
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if predicate(self.events()):
                return True
            time.sleep(0.5)
        return False

    # -- reading what happened ----------------------------------------------------------

    def events(self, session: str | None = None, topic: str | None = None) -> list[dict]:
        events: list[dict] = []
        try:
            lines = (self.ws / ".corduroy/log.jsonl").read_text(errors="replace").splitlines()
        except OSError:
            return events
        for line in lines:
            try:
                value = json.loads(line)
            except ValueError:
                continue
            if not isinstance(value, list):
                continue
            for event in value:
                if not isinstance(event, dict):
                    continue
                # A payload is the JSON itself (log schema 3). It is text where the store
                # could not hold it so, and in every line an older build wrote.
                payload = event.get("payload")
                if isinstance(payload, str):
                    try:
                        payload = json.loads(payload)
                    except ValueError:
                        payload = {"text": payload}
                event["payload"] = payload if isinstance(payload, dict) else {"value": payload}
                events.append(event)
        return [
            event
            for event in events
            if (session is None or event.get("session") == session)
            and (topic is None or event.get("topic") == topic)
        ]

    def log_text(self) -> str:
        try:
            return (self.ws / ".corduroy/log.jsonl").read_text(errors="replace")
        except OSError:
            return ""

    def answer(self, session: str = "main") -> str:
        """The text of the model's last message in the session."""
        for event in reversed(self.events(session, "message")):
            payload = event.get("payload") or {}
            if payload.get("role") == "assistant":
                return message_text(payload)
        return ""

    def calls(self, tool: str | None = None, session: str | None = None) -> list[dict]:
        """Tool results, each with whether it worked."""
        return [
            result
            for result in tool_results(self.events(session))
            if tool is None or result.get("tool") == tool
        ]

    def used(self, tool: str, session: str | None = None) -> bool:
        return any(call.get("ok") for call in self.calls(tool, session))

    def last_status(self, session: str = "main") -> str | None:
        ends = self.events(session, "run/end")
        return ends[-1]["payload"].get("status") if ends else None

    def hidden(self, files: dict[str, str], command: str, timeout: int = 60) -> Ran:
        """Run a check the agent never saw, on a copy of its workspace, as its user."""
        copy = self.private / "copy"
        if copy.exists():
            shutil.rmtree(copy)
        shutil.copytree(self.ws, copy, ignore=shutil.ignore_patterns(".corduroy"), symlinks=True)
        for name, content in files.items():
            (copy / name).write_text(content)
        if self.config.user:
            os.chmod(self.private, 0o711)
            subprocess.run(["chown", "-R", f"{self.config.uid}:{self.config.gid}", copy], check=True)
        try:
            return self.sh(command, cwd=copy, timeout=timeout, private=True)
        finally:
            os.chmod(self.private, 0o700)

    # -- judging ------------------------------------------------------------------------

    def expect(self, condition, message: str) -> bool:
        """An outcome the task needs. Every one that does not hold is recorded."""
        if not condition:
            self.failures.append(message)
        return bool(condition)

    def note(self, message: str) -> None:
        """Something worth knowing that does not decide pass or fail."""
        self.notes.append(message)

    def record(self, task: dict, number: int, seconds: float, crashed: str | None) -> dict:
        events = self.events()
        usage = [event["payload"] for event in events if event.get("topic") == "usage"]
        results = tool_results(events)
        gates = [
            event["payload"]
            for event in events
            if event.get("topic") == "gate/decision"
            and event["payload"].get("verdict") != "allow"
        ]
        tools: dict[str, int] = {}
        for result in results:
            tools[result.get("tool", "?")] = tools.get(result.get("tool", "?"), 0) + 1
        return {
            "task": task["name"],
            "tier": task["tier"],
            "trial": number,
            "model": self.config.model,
            "platform": self.config.platform,
            "passed": not self.failures and not crashed,
            "failures": self.failures + ([f"the bench itself failed: {crashed}"] if crashed else []),
            "notes": self.notes,
            "seconds": round(seconds, 1),
            "model_requests": sum(1 for event in events if event.get("topic") == "model/request"),
            "input_tokens": sum(entry.get("input_tokens", 0) for entry in usage),
            "output_tokens": sum(entry.get("output_tokens", 0) for entry in usage),
            "max_input_tokens": max((entry.get("input_tokens", 0) for entry in usage), default=0),
            "stops": sorted({entry.get("stop") or "?" for entry in usage}),
            "tools": tools,
            "tool_errors": [
                {"tool": result.get("tool"), "output": str(result.get("output"))[:300]}
                for result in results
                if not result.get("ok")
            ],
            "recovered": recovered(events),
            "repeats_refused": sum(
                1 for result in results if str(result.get("output", "")).startswith(REPEATED)
            ),
            "gates": [
                {key: gate.get(key) for key in ("tool", "verdict", "gate", "reason")}
                for gate in gates
            ],
            "denied": [
                event["payload"] for event in events if event.get("topic") == "capability/denied"
            ],
            "plugin_trouble": [
                {"topic": event["topic"], "payload": event.get("payload")}
                for event in events
                if event.get("topic")
                in ("plugin/failed", "add-on/trapped", "add-on/stopped", "add-on/cascade")
            ],
            "statuses": [
                event["payload"].get("status")
                + (f": {event['payload']['reason'][:300]}" if event["payload"].get("reason") else "")
                for event in events
                if event.get("topic") == "run/end"
            ],
            "compactions": sum(1 for event in events if event.get("topic") == "compaction"),
            "sessions": sorted({event["session"] for event in events if event.get("session")}),
            "answer": self.answer()[:1500],
            "commands": self.commands,
        }


def tool_results(events: list[dict]) -> list[dict]:
    """Every tool call's result. A call that waited (`delegate`) gets its `tool/result` with
    the `signal` its `tool/wait` named. A log from before that has the signal alone, which
    says neither which call it answers nor whether it worked: there it is paired by name
    and counted as working."""
    answered = {
        event["payload"].get("id") for event in events if event.get("topic") == "tool/result"
    }
    results = []
    waiting: dict[str, dict] = {}
    for event in events:
        payload = event["payload"]
        if event.get("topic") == "tool/result":
            results.append(payload)
        elif event.get("topic") == "tool/wait":
            waiting[payload.get("signal")] = payload
        elif event.get("topic") == "signal" and payload.get("name") in waiting:
            call = waiting.pop(payload["name"])
            if call.get("id") not in answered:
                results.append(
                    {"id": call.get("id"), "tool": call.get("tool"), "ok": True, "output": payload.get("payload")}
                )
    return results


def recovered(events: list[dict]) -> int:
    """How many of the run's failed tool calls were followed, in the same session, by a call
    that worked. A failed call is the harness's to answer, and what it says is meant to put
    the model back on course; this counts how often the very next step went somewhere."""
    failed: dict = {}
    got_past = 0
    for event in events:
        if event.get("topic") != "tool/result":
            continue
        session = event.get("session")
        if event["payload"].get("ok"):
            got_past += failed.pop(session, 0)
        else:
            # Each failure waits for the next call alone: a second one in a row ends the wait
            # of the one before.
            failed[session] = 1
    return got_past


def offered(config: "Config") -> set[str] | None:
    """The tools the agent offers, as `corduroy check` lists them, with the bench's own
    add-ons; `None` where `check` did not say."""
    trial = Trial(config, "_offered", 1)
    try:
        ran = trial.corduroy("check", timeout=120)
    finally:
        shutil.rmtree(trial.dir, ignore_errors=True)
    if ran.code != 0:
        return None
    return {line.split()[1] for line in ran.out.splitlines() if line.startswith("tool ") and len(line.split()) > 1}


def message_text(payload: dict) -> str:
    """The text parts of a `message` event's payload."""
    parts = payload.get("parts")
    if isinstance(parts, str):
        return parts
    texts = []
    for part in parts or []:
        if isinstance(part, str):
            texts.append(part)
        elif isinstance(part, dict) and isinstance(part.get("text"), str) and part.get(
            "type", "text"
        ) in ("text", None):
            texts.append(part["text"])
    return "\n".join(texts)


def summarize(path: Path, isolated: bool | None = None) -> str:
    rows: dict[str, list[dict]] = {}
    for line in path.read_text().splitlines():
        record = json.loads(line)
        rows.setdefault(record["task"], []).append(record)
    lines = []
    if isolated is False:
        lines.append("NOT ISOLATED: the agent ran as the bench's own user and could read the checks.\n")
    lines.append("| Task | Tier | Passed | Median s | Requests | Peak input tokens | Why it failed |")
    lines.append("| --- | --- | --- | --- | --- | --- | --- |")
    total = passed_all = 0
    for name, records in rows.items():
        passed = sum(record["passed"] for record in records)
        total += len(records)
        passed_all += passed
        seconds = sorted(record["seconds"] for record in records)
        requests = sorted(record["model_requests"] for record in records)
        reasons: dict[str, int] = {}
        for record in records:
            for failure in record["failures"][:1]:
                # One line, and no bar: it is a cell of a table.
                reason = " ".join(failure.split()).replace("|", "/")[:110]
                reasons[reason] = reasons.get(reason, 0) + 1
        why = "; ".join(f"{count}× {reason}" for reason, count in reasons.items())
        lines.append(
            f"| `{name}` | {records[0]['tier']} | {passed}/{len(records)} | "
            f"{seconds[len(seconds) // 2]:.0f} | {requests[len(requests) // 2]} | "
            f"{max(record['max_input_tokens'] for record in records)} | {why} |"
        )
    lines.append(f"\n{passed_all} of {total} trials passed.")
    return "\n".join(lines)


def read_results(path: Path) -> list[dict]:
    try:
        return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
    except OSError:
        return []


def compare(
    out: Path, tiers: dict[int, str], ladder: tuple[int, ...], catalogue: list[dict] | None = None
) -> str:
    """The models under `out` side by side: for each tier, the trials each passed, and how
    far up the ladder each got; then what the harness did for each (the tool errors it
    answered that the model got past, the repeated calls it stopped, the tasks the agent
    could not have done), and which abilities of tier 1 held the higher tasks back.

    `catalogue` is the tasks as `tasks.py` registers them, for what a record from before
    the tasks said it (`coding`, `builds_on`) does not hold."""
    known = {task["name"]: task for task in catalogue or []}

    def told(record: dict, key: str, default):
        return record.get(key, known.get(record["task"], {}).get(key, default))

    models = {
        path.parent.parent.name: read_results(path)
        for path in sorted(out.glob("*/private/results.jsonl"))
    }
    models = {name: records for name, records in models.items() if records}
    if not models:
        return f"no results under {out}"
    lines = []
    platforms = sorted({record.get("platform", "?") for rs in models.values() for record in rs})
    lines.append(f"Platform: {', '.join(platforms)}.")
    if any(not record.get("isolated") for records in models.values() for record in records):
        lines.append("NOT ISOLATED in at least one trial: an agent could read the checks.")
    lines.append("")
    lines.append("| Tier | " + " | ".join(models) + " |")
    lines.append("| --- |" + " --- |" * len(models))
    reached: dict[str, int | None] = dict.fromkeys(models)
    for tier in sorted(tiers):
        cells = []
        for name, records in models.items():
            mine = [record for record in records if record["tier"] == tier]
            if not mine:
                cells.append("not tried")
                continue
            passed = sum(record["passed"] for record in mine)
            by_task: dict[str, list[bool]] = {}
            for record in mine:
                by_task.setdefault(record["task"], []).append(record["passed"])
            always = sum(all(results) for results in by_task.values())
            cells.append(f"{passed}/{len(mine)} trials, {always}/{len(by_task)} tasks every time")
            if tier in ladder and passed * 2 >= len(mine):
                reached[name] = tier
        mark = "" if tier in ladder else " (the harness)"
        lines.append(f"| {tier}: {tiers[tier]}{mark} | " + " | ".join(cells) + " |")
    lines.append(
        "| **Highest ladder tier with half its trials passed** | "
        + " | ".join("none" if tier is None else str(tier) for tier in reached.values())
        + " |"
    )
    seconds = {name: sum(record["seconds"] for record in rs) for name, rs in models.items()}
    lines.append(
        "| Hours spent | " + " | ".join(f"{value / 3600:.1f}" for value in seconds.values()) + " |"
    )

    def share(part: int, whole: int) -> str:
        return f"{part}/{whole}" + (f" ({part / whole:.0%})" if whole else "")

    cells = []
    for records in models.values():
        coding = [record for record in records if told(record, "coding", False)]
        rest = [record for record in records if not told(record, "coding", False)]
        cells.append(
            f"{share(sum(r['passed'] for r in rest), len(rest))} other, "
            f"{share(sum(r['passed'] for r in coding), len(coding))} coding"
        )
    lines.append("| Trials passed: coding tasks apart | " + " | ".join(cells) + " |")
    cells = []
    for records in models.values():
        mine = [record for record in records if "recovered" in record]
        errors = sum(len(record["tool_errors"]) for record in mine)
        cells.append(share(sum(record["recovered"] for record in mine), errors) if mine else "not counted")
    lines.append("| Tool errors whose next call worked | " + " | ".join(cells) + " |")
    lines.append(
        "| Calls not run again as repeats | "
        + " | ".join(
            str(sum(record.get("repeats_refused", 0) for record in records))
            if any("repeats_refused" in record for record in records)
            else "not counted"
            for records in models.values()
        )
        + " |"
    )
    lines.append(
        "| Runs that reached their turn limit | "
        + " | ".join(
            str(sum(1 for record in records for status in record.get("statuses", []) if status.startswith("turn-limit")))
            for records in models.values()
        )
        + " |"
    )
    skipped = {}
    for name in models:
        try:
            skipped[name] = json.loads((out / name / "private" / "skipped.json").read_text())
        except (OSError, ValueError):
            skipped[name] = {}
    if any(entry.get("tasks") for entry in skipped.values()):
        lines.append(
            "| Not run: the agent offers no tool they need | "
            + " | ".join(
                ", ".join(f"`{task}`" for task in entry.get("tasks", {})) or "none"
                for entry in skipped.values()
            )
            + " |"
        )

    # The ladder is built from the abilities of tier 1: where a higher task failed, the
    # abilities it builds on that failed at tier 1 too are the first place to look.
    held: list[str] = []
    for name, records in models.items():
        by_task: dict[str, list[bool]] = {}
        for record in records:
            by_task.setdefault(record["task"], []).append(record["passed"])
        first = {record["task"] for record in records if record["tier"] == 1}
        weak = {
            task: results
            for task, results in by_task.items()
            if task in first and sum(results) * 2 < len(results)
        }
        blamed: dict[str, list[str]] = {}
        for task, results in by_task.items():
            if all(results):
                continue
            sample = next(record for record in records if record["task"] == task)
            for ability in told(sample, "builds_on", ()):
                if ability in weak:
                    blamed.setdefault(ability, []).append(task)
        for ability, failed in sorted(blamed.items(), key=lambda item: -len(item[1])):
            results = weak[ability]
            held.append(
                f"- {name}: `{ability}` ({sum(results)}/{len(results)} at tier 1) is in "
                + ", ".join(f"`{task}`" for task in failed)
            )
    if held:
        lines.append("\nAbilities of tier 1 that failed and the higher tasks that failed with them:\n")
        lines.extend(held)
    return "\n".join(lines)


def collect(
    out: Path, tiers: dict[int, str], ladder: tuple[int, ...], catalogue: list[dict] | None = None
) -> str:
    """The comparison, written to `<out>/summary.md`, and every record of every model under
    `out` in one file, `<out>/collected.jsonl`: the file to hand to whoever reads the runs."""
    table = compare(out, tiers, ladder, catalogue)
    records = [
        record
        for path in sorted(out.glob("*/private/results.jsonl"))
        for record in read_results(path)
    ]
    try:
        (out / "summary.md").write_text(table + "\n")
        with (out / "collected.jsonl").open("w") as file:
            for record in records:
                file.write(json.dumps(record) + "\n")
        table += f"\n\n{len(records)} records collected in {out / 'collected.jsonl'}"
    except OSError as error:
        table += f"\n\nnot collected: {error}"
    return table


def local_model(action: str, model: str, check: bool = True, port: int | None = None) -> str:
    """Run `scripts/local-model.sh` for one of the models it knows by name."""
    env = {**os.environ, "CORDUROY_LOCAL_MODEL": model}
    env.setdefault("CORDUROY_LOCAL_MODEL_CTX", CONTEXT)
    if port:
        env["CORDUROY_LOCAL_MODEL_PORT"] = str(port)
    done = subprocess.run(
        [str(LOCAL_MODEL), action],
        env=env,
        stdout=subprocess.PIPE,
        # Stopping what may not be running is said to nobody.
        stderr=None if check else subprocess.DEVNULL,
        text=True,
        check=check,
    )
    return done.stdout.strip()


def healthy(url: str) -> bool:
    """Whether the model's server answers (llama-server's `/health`; any answer from another)."""
    base = url.split("/v1/")[0]
    try:
        with urllib.request.urlopen(base + "/health", timeout=5):  # noqa: S310 (loopback)
            return True
    except urllib.error.HTTPError as error:
        return error.code != 503  # 503 is llama-server still loading its model
    except OSError:
        return False


# What the tasks have the agent, and their own checks, do: each must work where the agent
# does. A wall that hides the checks may hide these too (a sandbox that denies macOS's
# developer directory leaves `python3`, `cc`, `make` and `git` as stubs that only fail), and
# then an hour's trials measure the wall and not the model. Each is a small real use, not a
# `--version`: a compiler that starts may still have nowhere to write.
NEEDED = {
    "python3": "python3 -c 'import json, sqlite3, http.server, unittest'",
    # Not a bare `mktemp`: macOS's goes to the person's own temporary directory whatever
    # `TMPDIR` says, and that is behind the wall on purpose (trials would meet there).
    "a temporary file": 'f=$(mktemp "${TMPDIR:-/tmp}/probe.XXXXXX") && rm -f "$f" &&'
    " python3 -c 'import tempfile; tempfile.TemporaryFile().close()'",
    "cc": "printf 'int main(void) { return 0; }\\n' > probe.c && cc -o probe probe.c && ./probe",
    "make": "printf 'all:\\n\\t@true\\n' > Makefile && make",
    "git": "git init -q . && git -c user.name=bench -c user.email=bench@example.invalid"
    " commit -q --allow-empty -m probe",
    "curl": "curl --version",
    "a server on loopback": """port=$(python3 -c 'import socket; s = socket.socket(); \
s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])') || exit 1
python3 -m http.server $port --bind 127.0.0.1 >/dev/null 2>&1 & server=$!
for attempt in 1 2 3 4 5 6 7 8 9 10; do
  curl -sf http://127.0.0.1:$port/ >/dev/null && fetched=yes && break; sleep 1
done
kill $server; test "$fetched" = yes""",
}


# What is looked at behind a wall that broke something, for whoever has to mend it.
LOOK = """echo "TMPDIR=$TMPDIR HOME=$HOME PATH=$PATH DEVELOPER_DIR=$DEVELOPER_DIR"
ls -la /private/var/select 2>&1
echo "xcode-select -p: $(xcode-select -p 2>&1)"
ls -la /var/select 2>&1
ls -d /Library/Developer/CommandLineTools/usr/bin/python3 /Applications/Xcode*.app 2>&1"""


def denials(seconds: float) -> list[str]:
    """What macOS's sandbox refused in the last `seconds`, each kind once: the operation
    and the path, which is what the wall has to let through."""
    try:
        said = subprocess.run(
            ["/usr/bin/log", "show", "--last", f"{int(seconds) + 5}s", "--style", "compact",
             "--predicate", 'eventMessage CONTAINS "deny("'],
            capture_output=True, text=True, timeout=120, check=False,
        ).stdout
    except (OSError, subprocess.SubprocessError) as error:
        return [f"(the system log could not be read: {error})"]
    found = re.findall(r"Sandbox: (\S+?)\(\d+\) deny\(\d+\) ([^\n]+)", said)
    return list(dict.fromkeys(f"{program}: {what.strip()}" for program, what in found))[:80]


def outside(wall: list[str], env: dict, workspace: Path) -> str:
    """What the places the developer tools start from are, seen without the wall, and what
    SRT made of them."""
    def said(argv: list[str], extra: dict | None = None) -> str:
        try:
            ran = subprocess.run(
                argv, capture_output=True, text=True, timeout=60, check=False, cwd=workspace,
                env={**env, **(extra or {})}, stdin=subprocess.DEVNULL,
            )
        except (OSError, subprocess.SubprocessError) as error:
            return str(error)
        return (ran.stdout + ran.stderr).strip()

    listed = said(["/bin/ls", "-lad", "/var", "/var/select", "/private/var/select"])
    inside = said(["/bin/ls", "-la", "/private/var/select/"])
    version = said([shutil.which("srt", path=env.get("PATH")) or "srt", "--version"]).splitlines()[:1]
    rules = [
        line.strip()
        for line in said([*wall, "true"], {"SRT_DEBUG": "1", "DEBUG": "1"}).replace("\\n", "\n").splitlines()
        if "select" in line or "CommandLineTools" in line
    ]
    places = ", ".join(tool_places())
    return "\n    ".join(
        [f"srt {' '.join(version)}", f"asked to read: {places}", *listed.splitlines(), *inside.splitlines(),
         "SRT's rules that name them:", *(rules[:20] or ["(none shown)"])]
    )


def unusable(config: Config) -> list[tuple[str, str]]:
    """Each of `NEEDED` that fails behind the wall, with what it said; and where anything
    failed, what the wall looks like from inside and (macOS) what its sandbox refused."""
    started = time.time()
    directory = config.out / "preflight"
    shutil.rmtree(directory, ignore_errors=True)
    workspace = directory / "workspace"
    workspace.mkdir(parents=True)
    wall, env = config.wall(), config.env(provider_key=False)
    if config.user:
        os.chown(workspace, config.uid, config.gid)
    if config.srt:
        scratch = directory / "scratch"
        wall = srt_prefix(config.srt, directory / "srt.json", workspace, scratch=scratch)
        env.update(srt_env(scratch))

    def behind(command: str) -> tuple[bool, str]:
        try:
            ran = subprocess.run(
                [*wall, "sh", "-c", command],
                capture_output=True,
                text=True,
                check=False,
                timeout=60,
                cwd=workspace,
                env=env,
                stdin=subprocess.DEVNULL,
                **config.demote(),
            )
        except subprocess.TimeoutExpired:
            return False, "no answer in 60s"
        said = (ran.stderr.strip() + "\n" + ran.stdout.strip()).strip() or f"exit {ran.returncode}"
        return ran.returncode == 0, "\n    ".join(said.splitlines()[:12])

    broken = []
    for name, command in NEEDED.items():
        worked, said = behind(command)
        if not worked:
            broken.append((name, said))
    if broken:
        broken.append(("(seen from behind the wall)", behind(LOOK)[1]))
        if MACOS:
            refused = denials(time.time() - started) or ["(none in the system log)"]
            broken.append(("(refused by the sandbox)", "\n    ".join(refused)))
        if config.srt:
            broken.append(("(seen from outside it)", outside(wall, env, workspace)))
    shutil.rmtree(directory, ignore_errors=True)
    return broken


def run_model(args, chosen: list[dict], tasks, model: str | None) -> Path:
    """Every chosen task, `--trials` times, against one model; returns the results file.
    With `model`, the bench serves it itself and results go under `<out>/<model>`."""
    port = args.port
    if model:
        args.label = model
        args.out = str(Path(args.base) / model)
        local_model("stop", model, check=False, port=port)
        local_model("start", model, port=port)
        args.url = local_model("url", model, port=port)
    elif args.provider:
        args.label = args.label or args.model_id
        args.out = str(Path(args.out).resolve() / args.label)
    config = Config(args)
    config.out.mkdir(parents=True, exist_ok=True)
    config.stage()
    results = Path(args.results) if args.results else config.out / "private" / "results.jsonl"
    results.parent.mkdir(parents=True, exist_ok=True)
    if config.user and not args.results:
        os.chmod(results.parent, 0o700)
    if config.isolated and not config.srt:
        probe = subprocess.run(
            [*config.wall(), "ls", str(HERE)], capture_output=True, check=False, **config.demote()
        )
        if probe.returncode == 0 and config.user:
            raise SystemExit(f"{config.user} can read {HERE}: the checks are not hidden")
        if probe.returncode == 0:
            sys.stderr.write("sandbox-exec does not hide the checks: running without a wall\n")
            config.sandbox = False
    if not config.isolated:
        sys.stderr.write("no wall: the agent runs as you and could read the checks\n")
    broken = unusable(config)
    if broken:
        raise SystemExit(
            "behind the wall the agent runs in, these do not work, and the tasks need them:\n"
            + "\n".join(f"  {name}: {why}" for name, why in broken)
            + "\nNothing was run. Let the wall reach them (on macOS: /private/var/select and"
            " the developer tools' directory to read, the temporary directory to write,"
            " loopback to connect to; with --srt, `srt_prefix` is where), then run this again."
        )
    if args.fresh and results.exists():
        results.unlink()
    if config.user:
        # A trial that was running when the bench was stopped was never closed: close what
        # is left of it now, before any agent runs.
        for left in (config.out / "trials").glob("*/*"):
            os.chown(left, 0, 0)
            os.chmod(left, 0o700)
    done = {(record["task"], record["trial"]) for record in read_results(results)}

    # A task that needs a tool this agent does not offer is not run: its failure would be
    # the agent file's, and would cost a model's minutes to say so.
    tools = offered(config)
    if tools is None:
        sys.stdout.write(f"{config.model}: `check` did not list the tools; every task is run\n")
        tools = {tool for task in chosen for tool in task.get("needs", ())}
    skipped = {
        task["name"]: sorted(set(task.get("needs", ())) - tools)
        for task in chosen
        if set(task.get("needs", ())) - tools
    }
    for name, missing in skipped.items():
        sys.stdout.write(
            f"{config.model}: not running {name}: the {config.agent_name} agent offers no "
            f"{', '.join(missing)}\n"
        )
    (results.parent / "skipped.json").write_text(
        json.dumps({"agent": config.agent_name, "tasks": skipped}) + "\n"
    )
    chosen = [task for task in chosen if task["name"] not in skipped]

    # Trial by trial, so that a run cut short has tried everything once. Climbing goes tier
    # by tier instead, and stops going up the ladder at the first tier the model mostly fails.
    schedule = [(task, number) for number in range(1, args.trials + 1) for task in chosen]
    if args.climb is not None:
        schedule.sort(key=lambda entry: entry[0]["tier"])
    stopped_at = None
    for task, number in schedule:
        if (task["name"], number) in done:
            continue
        if stopped_at is not None and task["tier"] in tasks.LADDER and task["tier"] > stopped_at:
            continue
        if args.climb is not None and stopped_at is None and task["tier"] in tasks.LADDER:
            below = [
                tier for tier in tasks.LADDER
                if tier < task["tier"] and any(t["tier"] == tier for t in chosen)
            ]
            if below:
                mine = [r for r in read_results(results) if r["tier"] == below[-1]]
                rate = sum(r["passed"] for r in mine) / max(len(mine), 1)
                if rate < args.climb:
                    stopped_at = below[-1]
                    sys.stdout.write(
                        f"{config.model}: {rate:.0%} of tier {stopped_at} passed, under "
                        f"{args.climb:.0%}: not climbing further\n"
                    )
                    continue
        if model and not healthy(config.url):
            sys.stdout.write(f"{model}: the server is not answering; starting it again\n")
            local_model("stop", model, check=False, port=port)
            local_model("start", model, check=False, port=port)
        trial = Trial(config, task["name"], number)
        if task.get("turns"):
            trial.turns(task["turns"])
        started = time.monotonic()
        crashed = None
        try:
            task["run"](trial)
        except Exception:  # noqa: BLE001 (a task that breaks is a result, not a crash)
            crashed = traceback.format_exc(limit=4)
        record = trial.record(task, number, time.monotonic() - started, crashed)
        record["isolated"] = config.isolated
        if config.srt:
            record["sandbox_backend"] = "srt-tools"
        record["agent"] = config.agent_name
        record["builds_on"] = list(task.get("builds_on", ()))
        record["coding"] = task.get("coding", False)
        if task.get("turns"):
            record["max_turns"] = task["turns"]
        if config.user:
            # A later trial must not find this one's attempt.
            os.chown(trial.dir, 0, 0)
            os.chmod(trial.dir, 0o700)
        elif config.sandbox or config.srt:
            kept = config.out / "private" / "trials" / task["name"] / str(number)
            shutil.rmtree(kept, ignore_errors=True)
            kept.parent.mkdir(parents=True, exist_ok=True)
            shutil.move(str(trial.dir), str(kept))
        with results.open("a") as file:
            file.write(json.dumps(record) + "\n")
        mark = "PASS" if record["passed"] else "FAIL"
        sys.stdout.write(
            f"{time.strftime('%H:%M')} {config.model} [{number}/{args.trials}] {mark} "
            f"{task['name']:<26} {record['seconds']:>6.0f}s"
            f" {record['model_requests']:>2} requests  {'; '.join(record['failures'])[:160]}\n"
        )
        sys.stdout.flush()
    if model:
        local_model("stop", model, check=False, port=port)
    sys.stdout.write(f"\n## {config.model}\n\n" + summarize(results, config.isolated) + "\n\n")
    sys.stdout.flush()
    return results


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--only", help="task names, separated by commas")
    parser.add_argument("--tier", help="tiers to run, separated by commas")
    parser.add_argument("--list", action="store_true", help="list the tasks and stop")
    parser.add_argument("--summary", help="print the table for a results file and stop")
    parser.add_argument("--compare", help="print the models under this directory side by side and stop")
    parser.add_argument(
        "--models",
        help="models `scripts/local-model.sh` knows, separated by commas, or `all`: each is "
        "served in turn and its results go under <out>/<model>",
    )
    parser.add_argument("--label", help="what to call the model in the records, without --models")
    parser.add_argument(
        "--jobs",
        type=int,
        default=1,
        help="how many of --models to run at once, each served on a port of its own",
    )
    parser.add_argument("--port", type=int, help="the port a model of --models is served on (8080)")
    parser.add_argument(
        "--provider",
        help="a hosted model in the local one's place: the provider's kind (`anthropic`, "
        "`openai`), with --model-id; results go under <out>/<label>",
    )
    parser.add_argument("--model-id", help="the hosted model's name, as its provider knows it")
    credentials = parser.add_mutually_exclusive_group()
    credentials.add_argument("--api-key-env", help="the variable holding the key (the kind's own by default)")
    credentials.add_argument(
        "--keyring-secret", metavar="NAME",
        help="read the named Corduroy keyring secret instead of an environment variable",
    )
    parser.add_argument(
        "--climb",
        type=float,
        metavar="RATE",
        help="go tier by tier, and stop going up the ladder after a tier where less than "
        "this share of trials passed (0.25, say): the tiers above are not tried",
    )
    parser.add_argument("--quiet", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--srt", action="store_true", help="sandbox trial tools using SRT on macOS")
    parser.add_argument("--srt-check", action="store_true", help="check SRT isolation without running a model")
    parser.add_argument("--fresh", action="store_true", help="forget earlier results instead of going on from them")
    parser.add_argument(
        "--agent",
        choices=sorted(AGENTS),
        help="the agent every task starts from: "
        + "; ".join(f"{name}, {path}" for name, path in AGENTS.items())
        + ". A task that needs a tool the agent does not offer is not run",
    )
    parser.add_argument("--lean", action="store_true", help="the same as --agent lean")
    parser.add_argument(
        "--skip-coding",
        action="store_true",
        help="leave out the coding tasks (`--list` marks them): those whose outcome rests "
        "mostly on the code the model writes, which are also the slowest",
    )
    parser.add_argument("--url", default=os.environ.get("CORDUROY_LOCAL_MODEL_URL", DEFAULT_URL))
    parser.add_argument("--out", default="/var/tmp/corduroy-bench")
    parser.add_argument("--results", help="the results file (default: <out>/private/results.jsonl)")
    parser.add_argument(
        "--workspace-name",
        default="workspace",
        help="what the workspace directory is called (a model may mistake a generic name for no name)",
    )
    parser.add_argument("--timeout", type=int, default=900, help="seconds one command may take")
    parser.add_argument("--user", default="corduroy-bench", help="who the agent runs as, under root")
    parser.add_argument("--binary", default=str(ROOT / "target/release/corduroy"))
    parser.add_argument(
        "--add-ons", default=str(ROOT / "add-ons/target/wasm32-unknown-unknown/release")
    )
    args = parser.parse_args()
    if args.lean and args.agent not in (None, "lean"):
        parser.error("--lean is --agent lean; give one of them")
    if args.keyring_secret is not None:
        if not args.provider or not args.model_id:
            parser.error("--keyring-secret needs --provider and --model-id")
        if not re.fullmatch(r"[A-Za-z0-9_-]+", args.keyring_secret):
            parser.error("--keyring-secret must contain only letters, digits, '-' and '_'")
    args.srt_path = args.srt_path_env = None
    if args.srt_check or (args.srt and not (args.summary or args.compare or args.list)):
        srt, node = shutil.which("srt"), shutil.which("node")
        if not MACOS:
            parser.error("SRT mode needs macOS")
        missing = [name for name, found in (("srt", srt), ("node", node)) if not found]
        if missing:
            parser.error(
                f"SRT mode needs srt (0.0.81+) and node on PATH; not found: {', '.join(missing)}"
                f" (PATH is {os.environ.get('PATH', '')})"
            )
        if not all(Path(p).is_absolute() for p in (srt, node)):
            parser.error(f"SRT mode needs absolute PATH entries for srt and node, not {srt} and {node}")
        try:
            # Resolve version-manager shims in the trusted launcher, before dropping its env.
            executable = subprocess.run(
                [node, "-p", "process.execPath"], check=True, capture_output=True, text=True, timeout=10,
            ).stdout.strip()
            node_path = Path(executable)
            if not node_path.is_absolute() or node_path.name != "node" or not os.access(node_path, os.X_OK):
                raise RuntimeError("node did not resolve to an absolute executable named node")
            args.srt_path = srt
            args.srt_path_env = f"{node_path.parent}:/usr/bin:/bin:/usr/sbin:/sbin"
            check_srt(srt, args.srt_path_env)
        except (OSError, RuntimeError, subprocess.SubprocessError) as error:
            parser.exit(1, f"SRT isolation not verified; no trials started. {error}\n")
        if args.srt_check:
            sys.stdout.write("SRT trial sandbox check passed.\n")
            return 0
        if not Path(args.out).resolve().is_relative_to(ROOT / ".bench-runs"):
            parser.error("--srt needs --out .bench-runs/<run>")
        if Path(args.workspace_name).name != args.workspace_name or args.workspace_name in {"", ".", "..", "private"}:
            parser.error("--srt needs a single, non-reserved trial workspace directory name")
    if args.summary:
        sys.stdout.write(summarize(Path(args.summary)) + "\n")
        return 0

    sys.path.insert(0, str(HERE))
    import tasks  # noqa: PLC0415 (after the path is set)

    if args.compare:
        sys.stdout.write(collect(Path(args.compare), tasks.TIERS, tasks.LADDER, tasks.TASKS) + "\n")
        return 0
    if bool(args.provider) != bool(args.model_id):
        parser.error("--provider and --model-id go together")
    key = args.api_key_env or {"anthropic": "ANTHROPIC_API_KEY", "openai": "OPENAI_API_KEY"}.get(
        args.provider or ""
    )
    if args.provider and not args.keyring_secret and key and not os.environ.get(key) and not args.list:
        parser.error(f"{key} is not set: a hosted model needs its key in the environment")
    if args.provider and args.models:
        parser.error("--provider is one hosted model; run it beside --models, as a command of its own")
    chosen = tasks.TASKS
    if args.only:
        names = args.only.split(",")
        unknown = [name for name in names if name not in {task["name"] for task in chosen}]
        if unknown:
            parser.error(f"no such task: {', '.join(unknown)}")
        chosen = [task for task in chosen if task["name"] in names]
    if args.tier:
        chosen = [task for task in chosen if str(task["tier"]) in args.tier.split(",")]
    if args.skip_coding:
        chosen = [task for task in chosen if not task.get("coding")]
    if args.list:
        for task in chosen:
            marks = (" [coding]" if task.get("coding") else "") + (
                f" (needs {', '.join(task['needs'])})" if task.get("needs") else ""
            )
            sys.stdout.write(f"{task['tier']}  {task['name']:<26} {task['about']}{marks}\n")
        return 0

    if not args.models:
        base = Path(args.out).resolve()
        args.label = args.label or (None if args.provider else "model")
        run_model(args, chosen, tasks, None)
        if args.provider:
            sys.stdout.write(collect(base, tasks.TIERS, tasks.LADDER, tasks.TASKS) + "\n")
        return 0
    known = [line.split()[0] for line in local_model("models", "lfm3-1.7b").splitlines()]
    models = known if args.models == "all" else args.models.split(",")
    unknown = [model for model in models if model not in known]
    if unknown:
        parser.error(f"no such model: {', '.join(unknown)} (known: {', '.join(known)})")
    if args.results:
        parser.error("--results is one file; with --models each model has its own under --out")
    args.base = str(Path(args.out).resolve())
    if args.jobs > 1 and len(models) > 1:
        # Each model is this command again for that model alone, on its own port. The server
        # is built and the files fetched first, one after another: two builds would collide.
        for model in models:
            local_model("setup", model)
        first = args.port or 8080
        if not MACOS:
            # On a processor alone, servers that each take every core starve one another
            # (a twentieth of the speed, measured): share the cores out. A Mac's GPU does
            # the work there, and is shared by itself.
            share = max(1, (os.cpu_count() or 4) // min(args.jobs, len(models)))
            os.environ["CORDUROY_LOCAL_MODEL_ARGS"] = (
                os.environ.get("CORDUROY_LOCAL_MODEL_ARGS", "") + f" --threads {share}"
            ).strip()
        passed = [arg for arg in sys.argv[1:]]
        waiting = list(enumerate(models))
        running: list[subprocess.Popen] = []
        while waiting or running:
            running = [child for child in running if child.poll() is None]
            while waiting and len(running) < args.jobs:
                index, model = waiting.pop(0)
                running.append(
                    subprocess.Popen(
                        [sys.executable, "-u", __file__, *passed, "--models", model,
                         "--port", str(first + index), "--jobs", "1", "--quiet",
                         "--user", f"{args.user}-{index + 1}"]
                    )
                )
            time.sleep(1)
    else:
        for model in models:
            try:
                run_model(args, chosen, tasks, model)
            except (subprocess.CalledProcessError, OSError) as error:
                # One model that cannot be fetched or served must not cost the others their turn.
                sys.stdout.write(f"{model}: not run: {error}\n")
    if not args.quiet:
        sys.stdout.write(collect(Path(args.base), tasks.TIERS, tasks.LADDER, tasks.TASKS) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
