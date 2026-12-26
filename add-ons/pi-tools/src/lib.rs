//! The coding toolset: `read`, `write`, `edit` and `bash`, whose schemas and limits come from
//! Pi's default tools, and `tree` from Goose's developer extension.
//!
//! A few sharp tools are enough for a model to do real work, and each one the model does not
//! have to choose between is prompt space and attention saved. This add-on holds no authority of
//! its own: files are reached through the `fs-read` and `fs-write` capabilities and commands
//! run in a kernel through the `kernel` capability, each within whatever scope it was
//! granted.
//!
//! `bash` runs in a long-lived kernel rather than a fresh process, so the working directory
//! and variables carry over from one call to the next. `tree` shows a directory's layout
//! through `fs-read` alone, so an agent without a shell can still find its way.
//!
//! `write` and `edit` refuse a file that changed since these tools last read or wrote it:
//! the model is working from what the file held then, and would write over whatever a
//! command, another add-on or the person's editor put there since. Reading it again is what
//! lifts the refusal. What was seen is kept in the instance's memory (`seen`).
//!
//! `tools` in the configuration lists the ones to offer, all five when it is absent. It is
//! how a tool is left to another add-on: a name belongs to one add-on, so `bash` from
//! `lean-shell`, say, means this one is configured without it. `bash`'s contract (its input,
//! its result, the call into the kernel) is the `shell-tool` crate's, which both build on.

mod seen;
mod text;

use std::fmt::Write as _;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use corduroy_guest::host::{fs_read, fs_write};
use corduroy_guest::{AddOn, AddOnInfo, HostError, Keep, ToolError, ToolSpec, parse};
use serde::Deserialize;

/// Lines returned by `read` and kept from `bash` output unless the call asks otherwise.
const MAX_LINES: usize = 2000;
/// Bytes returned by `read` and kept from `bash` output.
const MAX_BYTES: usize = 50 * 1024;
/// The tools this add-on has, in the order it offers them.
const TOOLS: [&str; 5] = ["read", "write", "edit", shell_tool::NAME, "tree"];

/// Add-on configuration, from the host.
#[derive(Deserialize)]
#[serde(default)]
struct Config {
    /// Name of the kernel `bash` runs in.
    kernel: String,
    /// The tools to offer, by name; all of them when absent.
    tools: Option<Vec<String>>,
}

impl Config {
    /// Whether the tool `name` is offered.
    fn offers(&self, name: &str) -> bool {
        self.tools
            .as_ref()
            .is_none_or(|tools| tools.iter().any(|tool| tool == name))
    }

    /// The first name in `tools` that is no tool of this add-on's.
    fn unknown(&self) -> Option<&str> {
        self.tools
            .iter()
            .flatten()
            .map(String::as_str)
            .find(|tool| !TOOLS.contains(tool))
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            kernel: "shell".to_owned(),
            tools: None,
        }
    }
}

static CONFIG: OnceLock<Config> = OnceLock::new();

/// What each file held when `read`, `write` or `edit` last saw it.
static SEEN: Mutex<seen::Seen> = Mutex::new(seen::Seen::new());

fn seen() -> MutexGuard<'static, seen::Seen> {
    SEEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The refusal of a write to `path`, which holds something else than when it was last
/// read here.
fn stale(path: &str) -> ToolError {
    ToolError::Failed(format!(
        "{path} has changed since it was last read: something else wrote to it. Read it \
         again, then make the change against what it holds now."
    ))
}

#[derive(Deserialize)]
struct Read {
    path: String,
    /// First line to return, counting from 1.
    offset: Option<usize>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct Write {
    path: String,
    content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Edit {
    path: String,
    /// The replacements, as a list.
    edits: Option<Vec<text::Replacement>>,
    /// One replacement, written flat: what a model that loses the list's shape sends.
    old_text: Option<String>,
    new_text: Option<String>,
}

#[derive(Deserialize)]
struct Tree {
    /// The directory to show, `.` by default.
    path: Option<String>,
    /// How many levels deep to go.
    depth: Option<usize>,
}

/// Entries `tree` shows at most.
const MAX_ENTRIES: usize = 1000;
/// Directories `tree` names but does not open.
const UNOPENED: [&str; 5] = [".git/", "node_modules/", "target/", ".corduroy/", ".venv/"];

struct PiTools;

impl AddOn for PiTools {
    fn activate(config: String) -> Result<AddOnInfo, String> {
        let config: Config = corduroy_guest::config(&config)?;
        if let Some(unknown) = config.unknown() {
            return Err(format!(
                "bad config: `tools` names `{unknown}`, and the tools are {}",
                TOOLS.join(", ")
            ));
        }
        // A second activation in the same instance keeps the first configuration.
        let config = CONFIG.get_or_init(|| config);
        let offered: Vec<ToolSpec> = specs()
            .into_iter()
            .filter(|spec| config.offers(&spec.name))
            .collect();
        Ok(AddOnInfo::new("pi-tools", env!("CARGO_PKG_VERSION")).tools(offered))
    }

    fn call_tool(name: String, input: String) -> Result<String, ToolError> {
        // A tool left to another add-on is not this one's to run.
        if CONFIG.get().is_some_and(|config| !config.offers(&name)) {
            return Err(ToolError::UnknownTool(name));
        }
        match name.as_str() {
            "read" => read(&parse(&input)?),
            "write" => write(&parse(&input)?),
            "edit" => edit(parse(&input)?),
            "bash" => bash(&parse(&input)?),
            "tree" => tree(&parse(&input)?),
            _ => Err(ToolError::UnknownTool(name)),
        }
    }
}

corduroy_guest::export!(PiTools);

/// Names of a directory's entries a `read` of it shows at most.
const LISTED: usize = 30;

fn read(args: &Read) -> Result<String, ToolError> {
    let contents = fs_read::read(&args.path).map_err(|error| directory(&args.path, error))?;
    seen().note(&args.path, &contents);
    if let Some(binary) = shell_tool::binary(&contents) {
        return Ok(format!(
            "[{}: {binary}, not text, so it is not shown.]",
            args.path
        ));
    }
    let offset = args.offset.unwrap_or(1).max(1);
    let limit = args.limit.unwrap_or(MAX_LINES).min(MAX_LINES);
    let page = text::page(&contents, offset, limit, MAX_BYTES);
    if page.shown == 0 && page.total > 0 {
        return Err(ToolError::InvalidInput(format!(
            "offset {offset} is past the end of the file ({} lines)",
            page.total
        )));
    }
    let mut output = page.text;
    let last = offset + page.shown.saturating_sub(1);
    if last < page.total {
        // Writing to a `String` cannot fail.
        let _ = write!(
            output,
            "\n\n[Showing lines {offset}-{last} of {}. Use offset={} to continue.]",
            page.total,
            last + 1
        );
    }
    Ok(output)
}

/// What a `read` of `path` that failed with `error` is answered with: for a directory,
/// what is in it, which is what the model was looking for, and the tools for it. A path
/// the grant does not reach is not listed: asking again would be refused, and recorded, a
/// second time.
fn directory(path: &str, error: HostError) -> ToolError {
    if matches!(error, HostError::Denied(_)) {
        return error.into();
    }
    let Ok(entries) = fs_read::list(path) else {
        return error.into();
    };
    let shown: Vec<&str> = entries.iter().take(LISTED).map(String::as_str).collect();
    let more = entries.len().saturating_sub(shown.len());
    let rest = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    ToolError::Failed(if shown.is_empty() {
        format!("`{path}` is a directory, not a file, and it is empty.")
    } else {
        // `tree` is named only where it is offered: a model told of a tool that is not there
        // calls it.
        let further = if CONFIG.get().is_none_or(|config| config.offers("tree")) {
            ", or use `tree` to see further down"
        } else {
            ""
        };
        format!(
            "`{path}` is a directory, not a file. It holds {}{rest}. Read one of those{further}.",
            shown.join(", ")
        )
    })
}

fn write(args: &Write) -> Result<String, ToolError> {
    // Only a file seen before is read first: one that cannot be read now (it is gone, or
    // out of the grant's reach) is written as it would have been.
    if seen().knows(&args.path)
        && fs_read::read(&args.path).is_ok_and(|now| seen().changed(&args.path, &now))
    {
        return Err(stale(&args.path));
    }
    fs_write::write(&args.path, &args.content)?;
    seen().note(&args.path, &args.content);
    Ok(format!(
        "Wrote {} bytes to {}",
        args.content.len(),
        args.path
    ))
}

fn edit(args: Edit) -> Result<String, ToolError> {
    let edits = text::replacements(args.edits, args.old_text, args.new_text)
        .map_err(ToolError::InvalidInput)?;
    let original = fs_read::read(&args.path)?;
    if seen().changed(&args.path, &original) {
        return Err(stale(&args.path));
    }
    let edited = text::replace(&original, &edits).map_err(ToolError::InvalidInput)?;
    fs_write::write(&args.path, &edited)?;
    seen().note(&args.path, &edited);
    Ok(format!("Applied {} edit(s) to {}", edits.len(), args.path))
}

fn bash(args: &shell_tool::Call) -> Result<String, ToolError> {
    let kernel = CONFIG
        .get()
        .map_or("shell", |config| config.kernel.as_str());
    let limits = shell_tool::Limits {
        lines: MAX_LINES,
        bytes: MAX_BYTES,
    };
    shell_tool::run(kernel, &args.command, args.timeout, limits)
}

fn tree(args: &Tree) -> Result<String, ToolError> {
    let root = args.path.clone().unwrap_or_else(|| ".".to_owned());
    let depth = args.depth.unwrap_or(3).clamp(1, 10);
    let mut lines = vec![root.clone()];
    let entries = fs_read::list(&root)?;
    walk(&root, &entries, "", depth, &mut lines);
    Ok(lines.join("\n"))
}

/// Add `entries` of `dir`, and below them their own, `depth` levels down.
fn walk(dir: &str, entries: &[String], prefix: &str, depth: usize, lines: &mut Vec<String>) {
    for (index, name) in entries.iter().enumerate() {
        if lines.len() > MAX_ENTRIES {
            lines.push(format!("{prefix}… stopped at {MAX_ENTRIES} entries"));
            return;
        }
        let last = index + 1 == entries.len();
        lines.push(format!(
            "{prefix}{}{name}",
            if last { "└── " } else { "├── " }
        ));
        if !name.ends_with('/') || depth <= 1 || UNOPENED.contains(&name.as_str()) {
            continue;
        }
        let child = format!(
            "{}/{}",
            dir.trim_end_matches('/'),
            name.trim_end_matches('/')
        );
        let inner = format!("{prefix}{}", if last { "    " } else { "│   " });
        match fs_read::list(&child) {
            Ok(children) => walk(&child, &children, &inner, depth - 1, lines),
            Err(_) => lines.push(format!("{inner}(not readable)")),
        }
    }
}

/// The most one result should take of the model's context, in tokens of three bytes: what
/// [`MAX_BYTES`] comes to. The harness holds a call to less for a model that holds little.
const RESULT_TOKENS: u32 = 16_384;

fn specs() -> Vec<ToolSpec> {
    // `(replay_safe, read_only)`. Reading twice, or writing the same content twice, is the
    // same as once; an edit that already happened no longer finds its old text, and a command
    // can do anything. Only `read` changes nothing.
    let spec = |name: &str,
                (replay_safe, read_only): (bool, bool),
                description: &str,
                input_schema: &str| ToolSpec {
        replay_safe,
        read_only,
        ..ToolSpec::new(name, description, input_schema)
    };
    // Which part of a result too long for the model is kept: the start of a file or a
    // listing, the end of a command's output, where the error is. `write` and `edit`
    // answer in a line.
    let kept = |spec: ToolSpec| {
        let keep = match spec.name.as_str() {
            "read" | "tree" => Keep::Head,
            // `bash` says its own, with the rest of its contract.
            _ => return spec,
        };
        spec.result(RESULT_TOKENS, keep)
    };
    [
        spec(
            "read",
            (true, true),
            "Read a text file. Returns at most 2000 lines or 50KB; use offset and limit to \
             page through larger files. A binary file is named by its kind and size.",
            r#"{"type":"object","properties":{"path":{"type":"string","description":"The path of the file, relative to the working directory; an absolute path is rarely needed"},"offset":{"type":"integer","description":"First line to return, counting from 1"},"limit":{"type":"integer","description":"Maximum number of lines"}},"required":["path"]}"#,
        ),
        spec(
            "write",
            (true, false),
            "Create or overwrite a file with the given content. Parent directories are \
             created as needed.",
            r#"{"type":"object","properties":{"path":{"type":"string","description":"The path of the file, relative to the working directory; an absolute path is rarely needed"},"content":{"type":"string"}},"required":["path","content"]}"#,
        ),
        spec(
            "edit",
            (false, false),
            "Replace exact text in a file. Each oldText must occur exactly once in the file \
             as it is now; edits must not overlap. For one replacement, oldText and newText \
             may be given beside path in place of edits.",
            r#"{"type":"object","properties":{"path":{"type":"string","description":"The path of the file, relative to the working directory; an absolute path is rarely needed"},"edits":{"type":"array","items":{"type":"object","properties":{"oldText":{"type":"string"},"newText":{"type":"string"}},"required":["oldText","newText"]}},"oldText":{"type":"string","description":"With newText, one replacement in place of edits"},"newText":{"type":"string"}},"required":["path"]}"#,
        ),
        shell_tool::spec(
            "Run a shell command. The shell is persistent: the working directory and \
             variables carry over between calls. Returns the last 2000 lines or 50KB of \
             output; binary output is named by its kind and size.",
            RESULT_TOKENS,
        ),
        spec(
            "tree",
            (true, true),
            "Show the files and directories below a path as a tree, a few levels deep. \
             .git, node_modules, target and .venv are named but not opened.",
            r#"{"type":"object","properties":{"path":{"type":"string","description":"The directory, relative to the working directory (default .)"},"depth":{"type":"integer","description":"Levels to show (default 3, at most 10)"}}}"#,
        ),
    ]
    .map(kept)
    .to_vec()
}
