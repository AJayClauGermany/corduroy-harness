//! The `corduroy` command line.
//!
//! ```text
//! corduroy [options]                 talk to the agent
//! corduroy [options] run <prompt>    one prompt, then exit
//! corduroy [options] continue        finish a run that was cut short or waits for an answer
//! corduroy [options] stop            end a run that was cut short or waits, without finishing it
//! corduroy [options] check           load the agent and say what it has, without a model
//! corduroy [options] sessions        list the sessions in the log
//! corduroy [options] sessions remove <name>
//!                                    take a session, and those it started, out of the log
//! corduroy [options] sessions branch <name> [event]
//!                                    start a session that begins as the last, or --session, stood (a prototype)
//! corduroy [options] experiments     list the [experimental] switches and which are on
//! corduroy [options] acp             be driven over the Agent Client Protocol (a prototype)
//! corduroy [options] log             print the event log, or with --session one session's part
//! corduroy [options] report [N]      what the session's last run (or last N) did, with timings
//! corduroy [options] doctor          try the agent for real: its secrets, kernels and models
//! corduroy init [vendor] [--secrets keyring|env]
//!                                    write the default agent file to edit
//! corduroy init --url URL --model NAME [--context N] [--kind KIND] [--key-env VAR | --key keyring]
//!                                    write it for a model served at URL (a prototype)
//! corduroy [options] secrets         list the agent's secrets and how each stands
//! corduroy [options] secrets set [name] [--hosts a,b]
//!                                    put a secret's value in the keyring, typed without showing
//! corduroy [options] secrets remove [name]
//!                                    take it out again
//! corduroy [options] login [name]    sign in for a secret of the agent that needs it (a ChatGPT plan)
//! corduroy [options] logout [name]   sign out again: revoke and forget what was kept
//! corduroy codes [N]                 what each exit code of this command means, or what N does
//! corduroy help [command]            what each command does, and how a program drives them
//!
//! options: --agent <file>  --workspace <dir>  --session <name>  --last  --model <name>  --provider <name>
//!          --progress stdout|stderr  --attach <image> (with run; a prototype)
//!          --id <id> (with run: a prompt given again is not run again; a prototype)
//! ```
//!
//! While runs are driven (`run`, `continue`, and the conversation), what the agent answers
//! is written to standard output. Everything else said on the way is progress: the tools it
//! calls and what they return, a gate's question, how the run ended. Progress goes to
//! standard output too when that is a terminal, and to standard error when it is not, so
//! that a program reading the command's output reads the answer and nothing else.
//! `--progress` says which, whatever standard output is.
//!
//! The command is a library function, [`main_standard`], so that a binary of your own can be
//! the same command with other [standard extensions](corduroy_std::Standard): more
//! [extension kinds](crate::extension) ([`main_with`]), another kernel, another log, another
//! keyring. [`run_on`] is the same with the arguments, what is typed and where it writes
//! handed over, which is how the tests drive it.

pub mod codes;
mod doctor;
mod help;
mod init;
mod secrets;
mod sessions;

use std::error::Error;
use std::io::{self, BufRead, IsTerminal as _, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use corduroy_harness::core::{
    Event, EventId, EventStream, LogError, Message, Part, Pattern, Query, SessionId,
};
use corduroy_harness::{Arrivals, Front, Harness, HarnessError, Status};
use tokio::sync::Notify;

use corduroy_experimental::chat_commands::{self, Came, Lapses, NoSuch, Offered};
use corduroy_std::{SignIn, Standard};

use crate::agent::{AGENT_FILE, Agent, AgentFile, Places, assemble_from};
use crate::belts::Level;
use crate::extension::Extensions;
use crate::report::{below, report, stamp};
use crate::terminal::{self, Lines, Out, say};

const USAGE: &str = "usage: corduroy [--agent FILE] [--workspace DIR] [--session NAME | --last] \
                     [--model NAME] [--provider NAME] [--progress stdout|stderr] [--attach IMAGE] [--id ID] [--version] [run PROMPT | continue | stop | check | sessions | \
                     sessions remove NAME | sessions branch NAME [EVENT] | experiments | acp | log | report [N] | doctor | \
                     init [anthropic|openai|chatgpt|ollama] [--secrets keyring|env] | \
                     init --url URL --model NAME [--context N] [--kind KIND] [--key-env VAR | --key keyring] | \
                     secrets | secrets set [SECRET] [--hosts HOSTS] | secrets remove [SECRET] | \
                     login [SECRET] | logout [SECRET] | codes [CODE] | help [COMMAND]]\n\
                     `corduroy help` says what each does";

/// `corduroy` and its version, with the commit it was built from when the build said
/// (`CORDUROY_COMMIT`, set by the release workflow).
fn version() -> String {
    let release = env!("CARGO_PKG_VERSION");
    option_env!("CORDUROY_COMMIT").map_or_else(
        || format!("corduroy {release}"),
        |commit| format!("corduroy {release} ({commit})"),
    )
}

/// The command line, read.
#[derive(Debug, Default)]
struct Options {
    agent: Option<PathBuf>,
    workspace: Option<PathBuf>,
    session: Option<String>,
    /// Whether the session is the one last spoken in.
    last: bool,
    model: Option<String>,
    provider: Option<String>,
    /// Where progress is written, if the command line says: `true` for standard error.
    progress_apart: Option<bool>,
    /// Pictures to send with the prompt of `run`. A prototype (G13).
    attach: Vec<PathBuf>,
    /// The message id of the prompt of `run`, so that one given again is not run again.
    id: Option<String>,
    version: bool,
    /// Whether `-h` or `--help` was given.
    help: bool,
    command: Vec<String>,
}

fn options(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--agent" => options.agent = Some(value("--agent")?.into()),
            "--workspace" => options.workspace = Some(value("--workspace")?.into()),
            "--session" => options.session = Some(value("--session")?),
            "--last" => options.last = true,
            "--model" => options.model = Some(value("--model")?),
            "--provider" => options.provider = Some(value("--provider")?),
            "--attach" => options.attach.push(value("--attach")?.into()),
            "--id" => options.id = Some(value("--id")?),
            "--progress" => {
                options.progress_apart = Some(match value("--progress")?.as_str() {
                    "stdout" => false,
                    "stderr" => true,
                    other => {
                        return Err(format!(
                            "--progress takes stdout or stderr, not `{other}`\n{USAGE}"
                        ));
                    }
                });
            }
            "-h" | "--help" => options.help = true,
            "-V" | "--version" => options.version = true,
            // `cargo corduroy -- check` passes one on; it means nothing here.
            "--" => {}
            flag if flag.starts_with("--") => {
                return Err(format!("unknown option {flag}\n{USAGE}"));
            }
            _ => {
                options.command.push(arg);
                options.command.extend(args.by_ref());
            }
        }
    }
    if options.last && options.session.is_some() {
        return Err("--last and --session both say which session: give one".to_owned());
    }
    Ok(options)
}

/// Run the `corduroy` command on this process's arguments, with the standard extensions and
/// the extension kinds in `extensions` available to the agent file. Returns the process's exit
/// code.
pub fn main_with(extensions: &Extensions) -> ExitCode {
    main_standard(&Standard::new().with_kinds(extensions))
}

/// Run the `corduroy` command on this process's arguments, putting agents together from the
/// parts in `standard`. Returns the process's exit code.
pub fn main_standard(standard: &Standard) -> ExitCode {
    #[expect(
        clippy::bufreader_stdin,
        reason = "it is read on a thread of its own, and a locked `Stdin` cannot be sent to one"
    )]
    let input = Box::new(io::BufReader::new(io::stdin()));
    let console = Console {
        input,
        out: Arc::new(Mutex::new(io::stdout())),
        err: Arc::new(Mutex::new(io::stderr())),
        piped: !io::stdout().is_terminal(),
        hidden: io::stdin().is_terminal(),
    };
    match run_on(standard, std::env::args().skip(1), console) {
        Ok(code) => code,
        Err(error) => {
            drop(writeln!(io::stderr(), "corduroy: {error}"));
            ExitCode::FAILURE
        }
    }
}

/// Where the command reads what a person types and writes what it says.
pub struct Console {
    /// What the person types: prompts, answers to a gate, and a secret's value.
    pub input: Box<dyn BufRead + Send>,
    /// Where the command writes: its output, and what the agent answers.
    pub out: Out,
    /// Where progress is written when it is kept apart from the answer: the tools called,
    /// a gate's question, how a run ended.
    pub err: Out,
    /// Whether `out` is something other than a terminal, read by a program: progress is
    /// then kept apart from the answer unless the command line says otherwise.
    pub piped: bool,
    /// Whether a person is typing at a terminal, so that a secret's value is read from it
    /// without being shown. Otherwise the value is a line of `input`.
    pub hidden: bool,
}

impl std::fmt::Debug for Console {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Console")
            .field("hidden", &self.hidden)
            .finish_non_exhaustive()
    }
}

impl Console {
    /// A value the person types after `prompt`, not shown as it is typed at a terminal. The
    /// spaces and the line end around it are dropped.
    fn secret(&mut self, prompt: &str) -> Result<String, Box<dyn Error>> {
        let typed = if self.hidden {
            rpassword::prompt_password(prompt)?
        } else {
            let mut line = String::new();
            self.input.read_line(&mut line)?;
            line
        };
        let value = typed.trim();
        if value.is_empty() {
            return Err("no value was given, so nothing was changed".into());
        }
        Ok(value.to_owned())
    }
}

/// Run the `corduroy` command on `args` (without the program's name), putting agents
/// together from the parts in `standard`, reading and writing through `console`.
///
/// # Errors
///
/// What went wrong, as the command would say it after `corduroy: `. A run that failed is no
/// error: it is the exit code.
pub fn run_on(
    standard: &Standard,
    args: impl Iterator<Item = String>,
    mut console: Console,
) -> Result<ExitCode, String> {
    let options = options(args)?;
    if options.version {
        say(&console.out, &version());
        return Ok(ExitCode::SUCCESS);
    }
    if let Some(asked) = help_asked(&options) {
        let topic = match asked {
            Help::All => None,
            Help::Of(word) => Some(word),
        };
        return help::help(topic, &console.out).map_err(|error| error.to_string());
    }
    let runtime = tokio::runtime::Runtime::new().map_err(|error| error.to_string())?;
    runtime
        .block_on(run(options, standard, &mut console))
        .map_err(|error| error.to_string())
}

/// What help the command line asks for.
enum Help<'a> {
    /// All of it.
    All,
    /// The part about one command.
    Of(&'a str),
}

/// What help the command line asks for, if it asks: `help`, `help <command>`, `-h` or
/// `--help` before a command or none, and `<command> --help` (`run --help` included).
fn help_asked(options: &Options) -> Option<Help<'_>> {
    let command: Vec<&str> = options.command.iter().map(String::as_str).collect();
    match command.as_slice() {
        ["help"] => Some(Help::All),
        ["help", topic, ..] => Some(Help::Of(topic)),
        [word, "--help" | "-h", ..] if help::is_command(word) => Some(Help::Of(word)),
        [] if options.help => Some(Help::All),
        [word, ..] if options.help => Some(Help::Of(word)),
        _ => None,
    }
}

/// What is wrong with `command`, which the command does not carry out.
fn not_carried_out(command: &[&str]) -> Box<dyn Error> {
    match command {
        [word, ..] if help::is_command(word) => format!(
            "`corduroy {}` is not how `{word}` is given, which is: {} (`corduroy help {word}` \
             says more)",
            command.join(" "),
            help::forms(word)
                .iter()
                .map(|form| format!("`corduroy {form}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        [word, ..] => format!("there is no command `{word}`: `corduroy help` lists them"),
        [] => USAGE.to_owned(),
    }
    .into()
}

/// An agent file and the places it is read against.
struct Described {
    file: AgentFile,
    places: Places,
}

/// One `[secrets.<name>]` entry as the function that builds, keeps or signs in to its kind is
/// handed it.
struct SecretAsked {
    /// The extension kind the entry is built from.
    kind: String,
    /// The entry's other keys, with the places filled in.
    config: serde_json::Value,
}

impl Described {
    /// The secret `name` of the file.
    fn secret(&self, name: &str) -> Result<SecretAsked, Box<dyn Error>> {
        let entry = self
            .file
            .secrets
            .get(name)
            .ok_or_else(|| format!("the agent has no [secrets.{name}]"))?;
        let config = self
            .places
            .expand_json(serde_json::to_value(&entry.config)?);
        Ok(SecretAsked {
            kind: entry.extension(),
            config,
        })
    }
}

/// An agent put together, and the places it was put together in.
struct Loaded {
    agent: Agent,
    places: Places,
}

/// The agent file the options name, or the default one, and the places it is read against.
fn agent_file(options: &Options, workspace: PathBuf) -> Result<Described, Box<dyn Error>> {
    let file_path = options
        .agent
        .clone()
        .or_else(|| Some(workspace.join(AGENT_FILE)).filter(|path| path.is_file()));
    let mut file = match &file_path {
        Some(path) => AgentFile::read(path)?,
        None => AgentFile::parse(&AgentFile::default_text())?,
    };
    if let Some(model) = &options.model {
        file.model.clone_from(model);
    }
    if let Some(provider) = &options.provider {
        // Said now, as a provider the file itself names wrongly is, and not by the first
        // request that finds nobody to ask.
        if !file.providers.contains_key(provider) {
            let has: Vec<&str> = file.providers.keys().map(String::as_str).collect();
            return Err(format!(
                "`--provider {provider}` names no [providers.{provider}] entry: this agent \
                 has {}",
                has.join(", ")
            )
            .into());
        }
        file.provider.clone_from(provider);
    }
    // The front end `corduroy acp` answers through is an extension the command adds.
    if options.command == ["acp"] {
        crate::experimental::acp_front(&mut file)?;
    }
    let file_path = file_path.map(|path| path.canonicalize()).transpose()?;
    let places = Places::new(workspace, file_path);
    Ok(Described { file, places })
}

/// The agent the options describe, put together in `workspace`, and the places it was put
/// together in.
fn load(
    options: &Options,
    workspace: PathBuf,
    standard: &Standard,
    out: &Out,
) -> Result<Loaded, Box<dyn Error>> {
    let Described { file, places } = agent_file(options, workspace)?;
    let agent = assemble_from(&file, &places, standard)?;
    for unstarted in &agent.failed {
        let line = format!(
            "! plugin {} did not start: {}",
            unstarted.plugin, unstarted.reason
        );
        say(out, &line);
    }
    // A bare name that went to another tool as the agent was put together.
    let opened = agent
        .harness
        .events()
        .read(&Query::all().topics("process/start"))?
        .last()
        .map(|event| event.id);
    for line in moved(&agent.harness, opened)? {
        say(out, &line);
    }
    for line in unmatched(&agent).0 {
        say(out, &line);
    }
    // A tree granted as it was written while `*` crossed `/`, of which the add-on now
    // reaches the first level alone.
    for narrow in agent.file.narrow().iter().filter(|narrow| narrow.folder) {
        say(out, &format!("! add-on {narrow}"));
    }
    // What a kernel was asked to hold and does not, said every time: the person is not to
    // take an unconfined network, or a file left writable, for one that is held.
    for (kernel, note) in unheld(&agent) {
        say(
            out,
            &format!("! kernel {kernel} holds less than it was given: {note}"),
        );
    }
    Ok(Loaded { agent, places })
}

/// A line for each bare name the log says went to another tool after the event `after`:
/// the person is told, and that the tool that had it is still there under its full name.
///
/// # Errors
///
/// If the log cannot be read.
fn moved(harness: &Harness, after: Option<EventId>) -> Result<Vec<String>, LogError> {
    let query = Query::all()
        .topics("tool/named")
        .after(after.unwrap_or(EventId::new(0)));
    let moved = harness
        .events()
        .read(&query)?
        .into_iter()
        .filter_map(|event| serde_json::from_str::<serde_json::Value>(&event.payload).ok())
        .filter_map(|named| {
            let text = |key: &str| named.get(key)?.as_str().map(str::to_owned);
            let (name, tool, was) = (text("name")?, text("tool")?, text("was")?);
            Some(format!(
                "! `{name}` now goes to `{tool}`, in the place of `{was}`, which keeps its own \
                 name; [tools] in the agent file says which"
            ))
        })
        .collect();
    Ok(moved)
}

/// Read the agent file again between runs and put in place what changed of its add-ons and
/// its `[tools]` table, saying what changed. An error where a part of the agent did not
/// start: no run is driven without it. The agent with no file, or a file that cannot be read
/// now, goes on as it is.
fn read_again(
    agent: &Agent,
    options: &Options,
    places: &Places,
    standard: &Standard,
    out: &Out,
) -> Result<(), Box<dyn Error>> {
    if agent.source.is_none() {
        return Ok(());
    }
    let file = match agent_file(options, places.workspace.clone()) {
        Ok(Described { file, .. }) => file,
        Err(error) => {
            say(
                out,
                &format!("! the agent file could not be read again, so nothing changes: {error}"),
            );
            return Ok(());
        }
    };
    let events = agent.harness.events();
    let last = events
        .read(&Query::all().topics("tool/named"))?
        .last()
        .map(|event| event.id);
    let read = agent.read_again(&file, places, standard)?;
    for line in changed(&read) {
        say(out, &line);
    }
    for line in moved(&agent.harness, last)? {
        say(out, &line);
    }
    // Said as the agent was put together, and again only when something changed or a run
    // is refused for it.
    let (lines, refusal) = unmatched(agent);
    if read.changed() || refusal.is_some() {
        for line in lines {
            say(out, &line);
        }
    }
    if let Some(refusal) = refusal {
        return Err(refusal.into());
    }
    let failed = agent.not_started();
    for unstarted in &failed {
        say(
            out,
            &format!(
                "! plugin {} did not start: {}",
                unstarted.plugin, unstarted.reason
            ),
        );
    }
    if failed.is_empty() {
        return Ok(());
    }
    Err(
        "no run is driven while part of the agent did not start: fix the agent file, and \
         it is read again before the next run"
            .into(),
    )
}

/// A line for each name on the approval gate's lists that no tool goes by, and, where one
/// is on a `deny` list, why no run is driven: a refusal that names nothing refuses nothing.
fn unmatched(agent: &Agent) -> (Vec<String>, Option<String>) {
    let unmatched = agent.unmatched();
    let lines = unmatched
        .iter()
        .map(|name| {
            format!(
                "! `{}` on {}'s {} list is the name of no tool: [tools] in the agent file says \
                 what each tool goes by",
                name.name, name.add_on, name.list
            )
        })
        .collect();
    let denied: Vec<String> = unmatched
        .iter()
        .filter(|name| name.list == "deny")
        .map(|name| format!("`{}`", name.name))
        .collect();
    let refusal = (!denied.is_empty()).then(|| {
        format!(
            "no run is driven while a deny list names no tool ({}): what it was to refuse \
             may go by another name now. Name the tool as [tools] says, or take it off",
            denied.join(", ")
        )
    });
    (lines, refusal)
}

/// A line for each thing reading the agent file again changed, or left for a restart.
fn changed(read: &crate::agent::ReadAgain) -> Vec<String> {
    let mut lines = Vec::new();
    if !read.loaded.is_empty() {
        lines.push(format!(
            "agent file read again: loaded {}",
            read.loaded.join(", ")
        ));
    }
    if !read.removed.is_empty() {
        let removed = read.removed.join(", ");
        lines.push(format!("agent file read again: took out {removed}"));
    }
    if !read.on_restart.is_empty() {
        lines.push(format!(
            "! the agent file's {} changed, which corduroy puts in place when it starts again",
            read.on_restart.join(", ")
        ));
    }
    if !read.replaced.is_empty() {
        lines.push(format!(
            "new code in place for {}",
            read.replaced.join(", ")
        ));
    }
    for (name, reason) in &read.not_replaced {
        lines.push(format!(
            "! the new code of `{name}` did not start, so the old goes on: {reason}"
        ));
    }
    lines
}

/// What each kernel does not hold of what it was asked ([`Kernel::unheld`]), a note each.
///
/// [`Kernel::unheld`]: corduroy_backends::Kernel::unheld
fn unheld(agent: &Agent) -> Vec<(String, String)> {
    let kernels = agent.backends.kernels();
    kernels
        .names()
        .into_iter()
        .flat_map(|kernel| {
            kernels
                .unheld(&kernel)
                .into_iter()
                .map(move |note| (kernel.clone(), note))
        })
        .collect()
}

/// Refuse to drive runs with `agent` if a part it cannot do without did not start
/// ([`Agent::missing`]): that part may have been a gate, and nothing would then ask what it
/// was there to ask.
fn whole(agent: &Agent) -> Result<(), Box<dyn Error>> {
    if let Some(refusal) = unmatched(agent).1 {
        return Err(refusal.into());
    }
    let missing: Vec<String> = agent
        .missing()
        .map(|unstarted| format!("`{}`", unstarted.plugin))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "no run is driven while part of the agent did not start ({}): it may have been a \
         gate, and nothing would then ask what it was there to ask. Fix its entry in the \
         agent file or take it out; `corduroy check` says why each did not start",
        missing.join(", ")
    )
    .into())
}

/// Reading the agent file again before a run, as [`read_again`] does.
type Again<'a> = dyn Fn() -> Result<(), Box<dyn Error>> + Sync + 'a;

/// How a command ended: the process's exit code, or what went wrong.
type Done = Result<ExitCode, Box<dyn Error>>;

/// Carry out `command` if it is one that does not put the agent together: `init`, a
/// secret's value or sign-in, and maintenance of the log. Nothing else is written by these.
fn between_runs(
    command: &[&str],
    options: &Options,
    workspace: &Path,
    standard: &Standard,
    console: &mut Console,
) -> Option<Done> {
    let described = || agent_file(options, workspace.to_owned());
    let out = Arc::clone(&console.out);
    match command {
        ["init", words @ ..] => Some(init::init(words, workspace, standard, &out)),
        ["codes"] => Some(codes::codes(None, &out)),
        ["codes", code] => Some(codes::codes(Some(code), &out)),
        ["secrets"] => {
            Some(described().and_then(|described| secrets::list(&described, standard, &out)))
        }
        ["secrets", action @ ("set" | "remove"), words @ ..] => {
            let said = secrets::words(words)?;
            Some(described().and_then(|described| {
                secrets::change(*action == "set", said, &described, standard, console)
            }))
        }
        [action @ ("login" | "logout"), named @ ..] if named.len() <= 1 => {
            Some(described().and_then(|described| {
                let named = named.first().copied();
                secrets::sign(*action == "login", named, &described, standard, console)
            }))
        }
        ["sessions", "remove", name] => Some(described().and_then(|Described { file, places }| {
            let log = file.log_path(&places);
            // The log is kept as the file's switches say, if they say.
            let standard = &file.experimental.standard(standard);
            remove(&log, &SessionId::new(*name), standard, &out)
        })),
        ["experiments"] => Some(described().map(|Described { file, .. }| {
            for line in file.experimental.listed() {
                say(&out, &line);
            }
            ExitCode::SUCCESS
        })),
        _ => None,
    }
}

/// Carry out `command` if it only reads the log: `log`, `sessions` and `report`. The log is
/// read alongside the process that writes it, if one does, and the agent is not put
/// together for it but for `report`'s description of it. Where the store cannot be read so,
/// nothing is done here, and the command is carried out with the agent put together.
fn alongside(
    command: &[&str],
    options: &Options,
    workspace: &Path,
    standard: &Standard,
    out: &Out,
) -> Option<Done> {
    let reads = matches!(command, ["log" | "sessions" | "report"] | ["report", _]);
    if !reads {
        return None;
    }
    let harness = match read_alongside(options, workspace, standard) {
        Ok(Some(harness)) => harness,
        Ok(None) => return None,
        Err(error) => return Some(Err(error)),
    };
    Some(match command {
        ["sessions"] => list_sessions(&harness, out),
        ["log"] => sessions::named(options, &harness)
            .and_then(|only| print_log(&harness, only.as_ref(), out)),
        [_, count @ ..] => {
            let session = match sessions::meant(command, options, &harness) {
                Ok(session) => session,
                Err(error) => return Some(Err(error)),
            };
            let count = count.first().copied().unwrap_or("1");
            let agent = load(options, workspace.to_owned(), standard, out);
            let described = agent.as_ref().map_or_else(
                |error| vec![format!("agent     not put together here: {error}")],
                |loaded| described(&loaded.agent),
            );
            print_report(&harness, &described, &session, count, out)
        }
        [] => Err(not_carried_out(command)),
    })
}

/// A harness over the events of the log the options name, read alongside the process that
/// writes it, holding nothing and writing nothing; `None` where the store cannot be read so.
fn read_alongside(
    options: &Options,
    workspace: &Path,
    standard: &Standard,
) -> Result<Option<Harness>, Box<dyn Error>> {
    let Described { file, places } = agent_file(options, workspace.to_owned())?;
    let log = file.log_path(&places);
    let events = if log.exists() {
        // The log is kept as the file's switches say, if they say.
        match file.experimental.standard(standard).read_log(&log) {
            Ok(events) => events,
            Err(_) => return Ok(None),
        }
    } else {
        Vec::new()
    };
    Ok(Some(Harness::open(Arc::new(EventStream::load(events)))?))
}

/// Where everything but the agent's answers is written.
///
/// While runs are driven that is progress, kept apart from the answers where a program
/// reads the output, unless the command line says where it goes. Any other command's output
/// is what it was asked for.
fn progress(driving: bool, options: &Options, console: &Console) -> Out {
    if driving && options.progress_apart.unwrap_or(console.piped) {
        Arc::clone(&console.err)
    } else {
        Arc::clone(&console.out)
    }
}

async fn run(
    options: Options,
    standard: &Standard,
    console: &mut Console,
) -> Result<ExitCode, Box<dyn Error>> {
    let workspace = match &options.workspace {
        Some(dir) => dir.clone(),
        None => std::env::current_dir()?,
    }
    .canonicalize()?;
    let command: Vec<&str> = options.command.iter().map(String::as_str).collect();
    // Said before the agent is put together: nothing it has changes what is wrong.
    if command.first().is_some_and(|word| !help::is_command(word)) || command == ["run"] {
        return Err(not_carried_out(&command));
    }
    if let Some(done) = between_runs(&command, &options, &workspace, standard, console) {
        return done;
    }
    let acp = command == ["acp"];
    let driving = acp || matches!(command.as_slice(), [] | ["run" | "continue", ..]);
    let answers = &Arc::clone(&console.out);
    // The protocol has standard output to itself: whatever else is said goes beside it.
    let out = &if acp {
        Arc::clone(&console.err)
    } else {
        progress(driving, &options, console)
    };
    if let Some(done) = alongside(&command, &options, &workspace, standard, out) {
        return done;
    }
    let Loaded { agent, places } = match load(&options, workspace, standard, out) {
        Ok(loaded) => loaded,
        Err(error) if command == ["stop"] => return Err(format!("{error}\n{WORKING}").into()),
        Err(error) => return Err(error),
    };
    if driving {
        whole(&agent)?;
    }
    let harness = &agent.harness;
    let (session, new) = session_for(&command, &options, harness)?;
    let paid = paid_by(&agent.file, standard);
    let unfiled = places.file.is_none();
    // What is typed from here on is prompts and answers, read so that a question put here
    // can be answered somewhere else first.
    let typed = std::mem::replace(&mut console.input, Box::new(io::empty()));
    let input = &mut Lines::new(typed);
    if driving {
        announce(&agent.file, unfiled, paid.as_deref(), out);
        for line in new {
            say(out, &line);
        }
        open_fronts(harness, out);
    }
    let paid = paid.as_deref();
    let shown = Shown {
        out,
        answers,
        paid,
        unfiled,
        live: !console.piped && Arc::ptr_eq(answers, out),
    };
    carry_out(
        &command, &options, &agent, &places, standard, session, input, &shown,
    )
    .await
}

/// A session a command is for, and what to say of it before its first run.
type Begun = (SessionId, Vec<String>);

/// The session `command` is for, started if the log does not have it, and what to say of one
/// started here that nobody named.
fn session_for(
    command: &[&str],
    options: &Options,
    harness: &Harness,
) -> Result<Begun, Box<dyn Error>> {
    let session = sessions::meant(command, options, harness)?;
    if harness.session_list().iter().any(|info| info.id == session) {
        return Ok((session, Vec::new()));
    }
    let mut lines = Vec::new();
    if options.session.is_none() {
        lines.push(format!("session {session}"));
        lines.extend(sessions::left(harness)?);
    }
    harness.start_session(session.clone(), None)?;
    Ok((session, lines))
}

/// How a run that is working is stopped, said where `stop` cannot reach it: another
/// process drives it and holds the log.
const WORKING: &str = "if another corduroy is running in this workspace, a run it is working \
                       on is stopped there: Ctrl-C (SIGINT) to that process records the stop, \
                       and it exits 130";

/// Carry out `command` with `agent`, put together, for `session`.
#[expect(
    clippy::too_many_arguments,
    reason = "the parts of one invocation, which each command takes what it needs of"
)]
async fn carry_out(
    command: &[&str],
    options: &Options,
    agent: &Agent,
    places: &Places,
    standard: &Standard,
    session: SessionId,
    input: &mut Lines,
    shown: &Shown<'_>,
) -> Done {
    let (harness, out, answers) = (&agent.harness, shown.out, shown.answers);
    // Before each run of a command that stays up: the agent file, read again.
    let again = || read_again(agent, options, places, standard, out);
    match command {
        [] => chat(agent, session, input, shown, &again).await,
        ["run", words @ ..] if !words.is_empty() => {
            let _shown = terminal::watch(harness, &session, answers, out, shown.live);
            let said = attached(&words.join(" "), &options.attach)?;
            let Some(id) = &options.id else {
                let outcome = terminal::prompt_with(harness, &session, said, input, out).await?;
                return Ok(finish(&outcome.status, shown));
            };
            match terminal::prompt_once(harness, &session, said, id, input, out).await? {
                Some(outcome) => Ok(finish(&outcome.status, shown)),
                // Given before: what it began is in the log, and this is not a failure.
                None => Ok(ExitCode::SUCCESS),
            }
        }
        ["continue"] => {
            let _shown = terminal::watch(harness, &session, answers, out, shown.live);
            let outcome = terminal::resume(harness, &session, input, out).await?;
            Ok(finish(&outcome.status, shown))
        }
        ["acp"] => {
            stay_up(
                harness,
                &crate::experimental::acp_front_of(&agent.file),
                out,
                &again,
            )
            .await
        }
        ["stop"] => stop(harness, &session, out),
        ["check"] => Ok(check(agent, out)),
        ["doctor"] => Ok(doctor::doctor(agent, places, standard, out)),
        ["sessions"] => list_sessions(harness, out),
        ["sessions", "branch", name] => branch(harness, &session, name, None, out),
        ["sessions", "branch", name, event] => branch(harness, &session, name, Some(event), out),
        // Everything, unless a session was named: then that session and those it started.
        ["log"] => print_log(harness, sessions::named(options, harness)?.as_ref(), out),
        ["report"] => print_report(harness, &described(agent), &session, "1", out),
        ["report", count] => print_report(harness, &described(agent), &session, count, out),
        _ => Err(not_carried_out(command)),
    }
}

/// End the unfinished run of `session` without finishing it, and say whether there was one.
fn stop(harness: &Harness, session: &SessionId, out: &Out) -> Done {
    let said = if harness.stop(session)? {
        format!("stopped the run of `{session}`")
    } else {
        format!("`{session}` has no run to stop")
    };
    say(out, &said);
    Ok(ExitCode::SUCCESS)
}

/// What a person says with `prompt` and the pictures at `paths`: the text, then each
/// picture. A prototype of how the command takes a file (G13 in `docs/open-questions.md`).
fn attached(prompt: &str, paths: &[PathBuf]) -> Result<Message, Box<dyn Error>> {
    let mut said = Message::user().text(prompt);
    for path in paths {
        let kind = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        let mime_type = match kind.as_deref() {
            Some("png") => "image/png",
            Some("jpg" | "jpeg") => "image/jpeg",
            Some("gif") => "image/gif",
            Some("webp") => "image/webp",
            _ => {
                return Err(format!(
                    "--attach {}: a picture is a .png, .jpg, .gif or .webp file",
                    path.display()
                )
                .into());
            }
        };
        let data =
            std::fs::read(path).map_err(|error| format!("--attach {}: {error}", path.display()))?;
        said = said.with(Part::Image {
            mime_type: mime_type.to_owned(),
            data,
        });
    }
    Ok(said)
}

/// Start the session `name` as a branch of `from`: it begins with the conversation `from`
/// held once its event `at` was stored, or as it stands now where no event is named. A
/// prototype (C14 in `docs/open-questions.md`).
fn branch(harness: &Harness, from: &SessionId, name: &str, at: Option<&str>, out: &Out) -> Done {
    let at = match at {
        Some(at) => at
            .trim_start_matches('#')
            .parse()
            .map(EventId::new)
            .map_err(|_| format!("`{at}` is not an event's number: `corduroy log` shows them"))?,
        None => harness
            .events()
            .read(&Query::all().session(from.clone()))?
            .last()
            .map(|last| last.id)
            .ok_or_else(|| format!("session `{from}` has no events to branch after"))?,
    };
    let started = harness.branch_session(SessionId::new(name), from, at)?;
    say(
        out,
        &format!(
            "started `{started}` as a branch of `{from}` after event {at}:              `corduroy --session {started}` goes on from there"
        ),
    );
    Ok(ExitCode::SUCCESS)
}

/// Print the sessions in the log, each with the session it was started from and what was
/// first said in it.
fn list_sessions(harness: &Harness, out: &Out) -> Done {
    for line in sessions::listed(harness, None)? {
        say(out, &line);
    }
    Ok(ExitCode::SUCCESS)
}

/// Every event in the log, read a page at a time, so that what the stream does not hold in
/// memory is read from the store.
fn all_events(harness: &Harness) -> Result<Vec<Event>, Box<dyn Error>> {
    const PAGE: usize = 1000;
    let mut events = Vec::new();
    let mut query = Query::first(PAGE);
    loop {
        let page = harness.events().read(&query)?;
        let last = page.last().map(|last| last.id);
        let full = page.len() == PAGE;
        events.extend(page);
        match last {
            Some(last) if full => query = query.after(last),
            _ => return Ok(events),
        }
    }
}

/// Print the events in the log, one per line with its time: those of `only` and the sessions
/// it started, or all of them.
fn print_log(
    harness: &Harness,
    only: Option<&SessionId>,
    out: &Out,
) -> Result<ExitCode, Box<dyn Error>> {
    for event in all_events(harness)? {
        if only.is_none_or(|session| below(&event, session)) {
            say(out, &format!("{} {event}", stamp(event.time)));
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Print what there is to hand over about the last `count` runs of `session` in the log of
/// `harness`: the build, the agent as `described` says (as `check` describes it), then the
/// runs with their timings.
fn print_report(
    harness: &Harness,
    described: &[String],
    session: &SessionId,
    count: &str,
    out: &Out,
) -> Result<ExitCode, Box<dyn Error>> {
    let count = count
        .parse()
        .map_err(|_| format!("`{count}` is not a number of runs\n{USAGE}"))?;
    say(out, &version());
    for line in described {
        say(out, line);
    }
    say(out, &report(&all_events(harness)?, session, count));
    Ok(ExitCode::SUCCESS)
}

/// Take `session`, and every session started from it, out of the log at `log`.
fn remove(
    log: &Path,
    session: &SessionId,
    standard: &Standard,
    out: &Out,
) -> Result<ExitCode, Box<dyn Error>> {
    if !log.exists() {
        return Err(format!("there is no log at {}", log.display()).into());
    }
    let removed = standard.remove_session(log, session)?;
    let started: Vec<String> = removed
        .iter()
        .filter(|id| *id != session)
        .map(|id| format!("`{id}`"))
        .collect();
    let said = if started.is_empty() {
        format!("removed `{session}` from the log")
    } else {
        format!(
            "removed `{session}` from the log, with the sessions it started: {}",
            started.join(", ")
        )
    };
    say(out, &said);
    Ok(ExitCode::SUCCESS)
}

/// How the secret of the provider the loop asks is signed in to, if its kind is.
fn paid_by(file: &AgentFile, standard: &Standard) -> Option<Arc<dyn SignIn>> {
    let secret = file.providers.get(&file.provider)?.spec.secret.as_ref()?;
    let kind = file.secrets.get(secret)?.extension();
    standard.sign_in(&kind).cloned()
}

/// Say what a person should know before a run: which agent this is, if no file says, and
/// whose account its model is on, if it is paid by a sign-in.
fn announce(file: &AgentFile, unfiled: bool, paid: Option<&dyn SignIn>, out: &Out) {
    if unfiled {
        say(out, &default_agent(file));
    }
    if let Some(line) = paid.and_then(SignIn::using) {
        say(out, &line);
    }
}

/// What is said before a run of the agent used when there is no agent file: what it asks,
/// and the command that writes an agent for something else.
fn default_agent(file: &AgentFile) -> String {
    format!(
        "no {AGENT_FILE} here: this is the default agent, which asks Ollama on this machine \
         for `{}` and reads no key. {INIT}",
        file.model
    )
}

/// What writes an agent file, for whoever met the default agent and wanted another.
const INIT: &str = "`corduroy init` writes an agent for Anthropic, OpenAI, a ChatGPT plan or \
                    Ollama, to edit";

/// Where a run's progress and end are said, where its answers are written, what its model
/// is paid through, if that is signed in to, and whether the agent is the default one, used
/// for want of an agent file.
struct Shown<'a> {
    out: &'a Out,
    answers: &'a Out,
    paid: Option<&'a dyn SignIn>,
    unfiled: bool,
    /// Whether what the model writes is shown as it writes it: where a person reads the
    /// answers and the progress in one place, at a terminal.
    live: bool,
}

impl Shown<'_> {
    /// Say how a run ended, if there is something to say, and what the person can do about
    /// a failure that is the account's.
    fn end(&self, status: &Status) {
        if let Some(line) = terminal::ending(status) {
            say(self.out, &line);
        }
        if let (Status::Failed { reason }, Some(paid)) = (status, self.paid)
            && let Some(advice) = paid.advise(reason)
        {
            say(self.out, &advice);
        }
        // The default agent's model is one this machine may not serve.
        if let (Status::Failed { .. }, true) = (status, self.unfiled) {
            say(self.out, INIT);
        }
    }
}

/// Say how a run ended and give the code the command exits with for it
/// ([`codes::CODES`]).
fn finish(status: &Status, shown: &Shown<'_>) -> ExitCode {
    shown.end(status);
    codes::of(status).into()
}

/// What the agent has, a line each: the file it was read from, its model, log, registries,
/// tools and the plugins that did not start.
fn described(agent: &Agent) -> Vec<String> {
    let harness = &agent.harness;
    let file = &agent.file;
    // Which file, since a person may keep several and edit the one that is not read.
    let source = agent.source.as_ref().map_or_else(
        || format!("the default agent: no {AGENT_FILE} here"),
        |source| source.display().to_string(),
    );
    // What a person reaches it through besides this terminal: a page, if one is turned on.
    let fronts = harness.fronts().names();
    let fronts = if fronts.is_empty() {
        "none (the terminal alone)".to_owned()
    } else {
        fronts.join(", ")
    };
    let mut lines = vec![
        format!("agent     {source}"),
        format!("model     {} from {}", file.model, file.provider),
        format!("log       {}", agent.log.display()),
        format!("models    {}", harness.models().names().join(", ")),
        format!("kernels   {}", agent.backends.kernels().names().join(", ")),
        format!("gates     {}", harness.gates().names().join(", ")),
        format!("points    {}", harness.gates().points().join(", ")),
        format!("fronts    {fronts}"),
    ];
    // What extensions added to the loop's steps, if any did.
    let layers = harness.layers().names();
    if !layers.is_empty() {
        lines.push(format!("layers    {}", layers.join(", ")));
    }
    // The prototypes this agent has switched on, which make it another agent than the
    // one its other lines describe.
    for (key, value) in file.experimental.on() {
        lines.push(format!("trying    {key} = {value}"));
    }
    for belt in agent.belts() {
        lines.push(format!("belt      {belt}"));
    }
    for narrow in file.narrow() {
        lines.push(format!("narrow    {narrow}"));
    }
    for (kernel, note) in unheld(agent) {
        lines.push(format!("unheld    {kernel}: {note}"));
    }
    for spec in harness.tools().specs() {
        let flags = if spec.read_only { " (read-only)" } else { "" };
        // A bare name the agent file's `[tools]` gives says whose tool it is.
        let named = file
            .tools
            .get(&spec.name)
            .map_or_else(String::new, |full| format!(" (= {full})"));
        lines.push(format!("tool      {}{flags}{named}", spec.name));
    }
    for unstarted in &agent.failed {
        lines.push(format!(
            "failed    {}: {}",
            unstarted.plugin, unstarted.reason
        ));
    }
    lines
}

/// Say what the agent has: its model, tools, gates and plugins.
fn check(agent: &Agent, out: &Out) -> ExitCode {
    for line in described(agent) {
        say(out, &line);
    }
    if agent.failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

const HELP: &str = "/sessions  list sessions\n/session NAME  switch to a session, starting it \
                    if new\n/tools  list the tools\n/exit  leave";

/// What `/help` says beside [`HELP`] where the agent has tool belts (a prototype: H20).
const BELTS_HELP: &str = "/belts  list the tool belts\n/belts NAME LEVEL  offer none, \
                          read-only or full of one, until you leave";

/// The command's own chat commands, which no plugin's takes the place of (a prototype: H21).
const OWN: [&str; 7] = [
    "help", "tools", "belts", "sessions", "session", "exit", "quit",
];

/// What a line typed at the prompt asks for.
enum Typed<'a> {
    Nothing,
    Exit,
    Switch(&'a str),
    /// Change the level of a tool belt (a prototype: H20).
    Flip(&'a str, Level),
    /// Say what can be typed.
    Help,
    /// A `/command` that is none of the command's own, with what follows it.
    Other(&'a str, &'a str),
    Prompt(&'a str),
}

/// Carry out a `/command` that needs no model, or say what the line asks for.
fn typed<'a>(line: &'a str, agent: &Agent, session: &SessionId, out: &Out) -> Typed<'a> {
    let harness = &agent.harness;
    let (command, rest) = line
        .split_once(' ')
        .map_or((line, ""), |(command, rest)| (command, rest.trim()));
    match command {
        "" => Typed::Nothing,
        "/exit" | "/quit" => Typed::Exit,
        "/session" if !rest.is_empty() => Typed::Switch(rest),
        "/help" => Typed::Help,
        "/belts" => belts_asked(rest, agent, out),
        "/sessions" => {
            let lines = sessions::listed(harness, Some(session))
                .unwrap_or_else(|error| vec![format!("! {error}")]);
            say(out, &lines.join("\n"));
            Typed::Nothing
        }
        "/tools" => {
            let lines: Vec<String> = harness
                .tools()
                .specs()
                .into_iter()
                .map(|spec| {
                    let summary = spec
                        .description
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_owned();
                    format!("{}: {summary}", spec.name)
                })
                .collect();
            say(out, &lines.join("\n"));
            Typed::Nothing
        }
        command if command.starts_with('/') => Typed::Other(command, rest),
        _ => Typed::Prompt(line),
    }
}

/// The chat commands `agent`'s plugins offer; none without the switch (a prototype: H21).
async fn offered(agent: &Agent) -> Offered {
    if !agent.file.experimental.offers_commands() {
        return Offered::default();
    }
    chat_commands::offered(&agent.harness, &OWN)
        .await
        .unwrap_or_default()
}

/// Say what can be typed.
async fn help(agent: &Agent, out: &Out) {
    say(out, HELP);
    if !agent.belts().is_empty() {
        say(out, BELTS_HELP);
    }
    let offered = offered(agent).await.to_string();
    if !offered.is_empty() {
        say(out, &offered);
    }
}

/// Have the plugin that offers `command` do it, `rest` being what was typed after it, and
/// return the message it gives to be said, if it gives one. A prototype (H21 in
/// `docs/open-questions.md`).
async fn other(
    agent: &Agent,
    session: &SessionId,
    (command, rest): (&str, &str),
    (out, lapses): (&Out, &Lapses),
    again: &Again<'_>,
) -> Result<Option<String>, HarnessError> {
    // The plugins are those of the agent file as it is now, as before a run.
    if agent.file.experimental.offers_commands() && !ready(again, out) {
        return Ok(None);
    }
    let offered = offered(agent).await;
    let found = match offered.find(command.trim_start_matches('/')) {
        Ok(found) => found,
        Err(NoSuch::Unknown) => {
            say(out, &format!("unknown command {command}; /help lists them"));
            return Ok(None);
        }
        Err(NoSuch::Several(names)) => {
            let names: Vec<String> = names.iter().map(|name| format!("/{name}")).collect();
            say(
                out,
                &format!("{command} is offered by several: {}", names.join(", ")),
            );
            return Ok(None);
        }
    };
    let pressed = async {
        // Without a way to hear Ctrl-C, the plugin's own time is what ends the wait.
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    let came = chat_commands::typed(&agent.harness, session, (found, rest), pressed).await?;
    match came {
        Ok(Came::Shown { text, lapses: lost }) => {
            lapses.keep(&found.plugin, lost);
            say(out, &text);
        }
        // The person sees what is said in their name before it is.
        Ok(Came::Said(text)) => {
            say(out, &format!("› {text}"));
            return Ok(Some(text));
        }
        Err(error) => say(out, &format!("! {command} ({}): {error}", found.plugin)),
    }
    Ok(None)
}

/// Say so when something the person set with a plugin's chat command is lost because the
/// plugin starts again. A prototype (H21).
fn lapses(harness: &Harness, out: &Out) -> Lapses {
    let out = Arc::clone(out);
    Lapses::listen(harness, move |plugin, lost| {
        say(&out, &format!("! {plugin} starts again: {lost}"));
    })
}

/// List the tool belts, or read `rest` as the one to change and its level. A prototype (H20
/// in `docs/open-questions.md`).
fn belts_asked<'a>(rest: &'a str, agent: &Agent, out: &Out) -> Typed<'a> {
    let belts = agent.belts();
    if belts.is_empty() {
        say(
            out,
            "this agent has no tool belts: [experimental.belts.NAME] in the agent file is one",
        );
        return Typed::Nothing;
    }
    if rest.is_empty() {
        for belt in belts {
            say(out, &belt.to_string());
        }
        return Typed::Nothing;
    }
    let flip = rest
        .split_once(' ')
        .and_then(|(name, level)| Some((name, Level::named(level.trim())?)));
    if let Some((name, level)) = flip {
        return Typed::Flip(name, level);
    }
    say(
        out,
        &format!(
            "a belt is changed with /belts NAME LEVEL, and a level is {}",
            Level::ALL.map(Level::as_str).join(", ")
        ),
    );
    Typed::Nothing
}

/// Change the belt `name` to `level` and put it in place now, so that what it came to can be
/// said. A prototype (H20 in `docs/open-questions.md`).
fn flip(agent: &Agent, (name, level): (&str, Level), out: &Out, again: &Again<'_>) {
    if let Err(error) = agent.flip(name, level) {
        say(out, &error.to_string());
    } else if ready(again, out) {
        let belts = agent.belts();
        if let Some(belt) = belts.iter().find(|belt| belt.name == name) {
            say(out, &belt.to_string());
        }
    }
}

/// Open what a person reaches the agent through besides this terminal, now that runs are
/// about to be driven, and say where each is. What is said is not recorded: an address may
/// be what lets someone in.
fn open_fronts(harness: &Harness, out: &Out) {
    let fronts = harness.fronts();
    for front in fronts.names().iter().filter_map(|name| fronts.get(name)) {
        let (Ok(line) | Err(line)) = front.open();
        say(out, &line);
    }
}

/// What a conversation begins with.
const GREETING: &str = "corduroy: type a prompt, /help for commands, /exit or ctrl-d to leave";

/// Talk to the agent until the input ends or `/exit`.
async fn chat(
    agent: &Agent,
    mut session: SessionId,
    input: &mut Lines,
    ends: &Shown<'_>,
    again: &Again<'_>,
) -> Result<ExitCode, Box<dyn Error>> {
    let (harness, out) = (&agent.harness, ends.out);
    say(out, GREETING);
    let mut shown = terminal::watch(harness, &session, ends.answers, out, ends.live);
    let outcome = terminal::resume(harness, &session, input, out).await?;
    let started = !outcome.session.conversation().is_empty();
    if started {
        ends.end(&outcome.status);
    }
    // What is typed on the agent's page, say, begins a run as what is typed here does.
    let said = terminal::Said::listen(harness);
    let lapses = lapses(harness, out);
    loop {
        say_prompt(out);
        let line = tokio::select! {
            line = input.next() => Ok(line),
            message = said.next() => Err(message),
        };
        let line = match line {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(message) => {
                elsewhere(harness, (&message, &session), input, ends, again).await?;
                continue;
            }
        };
        match typed(line.trim(), agent, &session, out) {
            Typed::Nothing => {}
            Typed::Exit => break,
            Typed::Switch(name) => {
                let next = SessionId::new(name);
                if !entered(harness, &next, &session, out)? {
                    continue;
                }
                harness.events().unsubscribe(shown);
                session = next;
                shown = terminal::watch(harness, &session, ends.answers, out, ends.live);
            }
            Typed::Flip(name, level) => flip(agent, (name, level), out, again),
            Typed::Help => help(agent, out).await,
            Typed::Other(command, rest) => {
                let asked = other(agent, &session, (command, rest), (out, &lapses), again).await?;
                if let Some(prompt) = asked {
                    let run = terminal::prompt(harness, &session, &prompt, input, out);
                    ends.end(&run.await?.status);
                }
            }
            Typed::Prompt(prompt) => {
                if !ready(again, out) {
                    continue;
                }
                let outcome = terminal::prompt(harness, &session, prompt, input, out).await?;
                ends.end(&outcome.status);
            }
        }
    }
    lapses.close(harness);
    said.close(harness);
    Ok(ExitCode::SUCCESS)
}

/// Start `next` as a child of `from` if it is new. `false` if no session may have that name,
/// which is said: a name mistyped does not end the conversation.
fn entered(
    harness: &Harness,
    next: &SessionId,
    from: &SessionId,
    out: &Out,
) -> Result<bool, HarnessError> {
    if harness.session_list().iter().any(|info| info.id == *next) {
        return Ok(true);
    }
    match harness.start_session(next.clone(), Some(from)) {
        Ok(_) => Ok(true),
        Err(refused @ HarnessError::SessionName(_)) => {
            say(out, &refused.to_string());
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// Take on the run of `message`, typed at a front end and not here, once the agent file is
/// read again; `session` is the one typed in here.
async fn elsewhere(
    harness: &Harness,
    (message, session): (&terminal::Message, &SessionId),
    input: &mut Lines,
    ends: &Shown<'_>,
    again: &Again<'_>,
) -> Result<(), Box<dyn Error>> {
    let out = ends.out;
    let within = if message.session == *session {
        String::new()
    } else {
        format!("[{}] ", message.session)
    };
    say(
        out,
        &format!("{within}{} (typed on {})", message.text, message.via),
    );
    if ready(again, out) {
        let outcome = terminal::taken_on(harness, &message.session, input, out).await?;
        ends.end(&outcome.status);
    }
    Ok(())
}

/// Whether a run may be driven once the agent file is read again ([`read_again`]), saying
/// why not where it may not.
fn ready(again: &Again<'_>, out: &Out) -> bool {
    again()
        .map_err(|error| say(out, &format!("! {error}")))
        .is_ok()
}

/// Stay up for the front end `front`: take on whatever is recorded for any session from
/// outside its run, until that front end has closed. A prototype of the mode that stays
/// up (`docs/design.md`, "What an extension can reach"), for the front end `corduroy acp`
/// loads. Nothing is read from standard input or written to standard output here: both
/// are the front end's.
async fn stay_up(harness: &Harness, front: &str, out: &Out, again: &Again<'_>) -> Done {
    let front = harness
        .fronts()
        .get(front)
        .ok_or_else(|| format!("the front end `{front}` did not start"))?;
    let arrivals = harness.arrivals();
    harness.takes_messages(true);
    // A front end that closes records something as it does, so whatever is committed is a
    // reason to look whether it has.
    let committed = Arc::new(Notify::new());
    let told = Arc::clone(&committed);
    let listener = harness
        .events()
        .subscribe(Pattern::any(), move |_| told.notify_one());
    let ended = serve(harness, &*front, (&arrivals, &committed), out, again).await;
    harness.events().unsubscribe(listener);
    harness.takes_messages(false);
    ended
}

/// Take on each session something arrives for, one at a time, until `front` has closed or
/// the person interrupts while nothing runs.
async fn serve(
    harness: &Harness,
    front: &dyn Front,
    (arrivals, committed): (&Arrivals, &Notify),
    out: &Out,
    again: &Again<'_>,
) -> Done {
    // Without a way to hear Ctrl-C, there is nothing to wait for it with.
    let mut interruptible = true;
    while !front.closed() {
        tokio::select! {
            session = arrivals.next() => {
                if !ready(again, out) {
                    continue;
                }
                let run = harness.take_on(&session);
                match terminal::stoppable(harness, &session, run).await {
                    Ok(_) => {}
                    // A log that takes no more ends everything this process can do.
                    Err(error @ HarnessError::Log(_)) => return Err(error.into()),
                    Err(error) => say(out, &format!("! `{session}`: {error}")),
                }
            }
            () = committed.notified() => {}
            pressed = tokio::signal::ctrl_c(), if interruptible => {
                if pressed.is_ok() {
                    return Ok(codes::of(&Status::Stopped).into());
                }
                interruptible = false;
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn say_prompt(out: &Out) {
    let mut out = out
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    drop(write!(out, "› "));
    drop(out.flush());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stray_double_dash_is_ignored() {
        let args = ["--", "--session", "side", "run", "say", "--", "hi"];
        let read = options(args.into_iter().map(str::to_owned)).unwrap();
        assert_eq!(read.session.as_deref(), Some("side"));
        assert_eq!(read.command, ["run", "say", "--", "hi"]);
    }

    #[test]
    fn a_failed_run_of_the_default_agent_says_what_writes_another() {
        let written = Arc::new(Mutex::new(Vec::new()));
        let out: Out = Arc::<Mutex<Vec<u8>>>::clone(&written);
        let failed = Status::Failed {
            reason: "connection refused".to_owned(),
        };
        let said = |unfiled: bool, status: &Status| {
            written.lock().unwrap().clear();
            Shown {
                out: &out,
                answers: &out,
                paid: None,
                unfiled,
                live: false,
            }
            .end(status);
            String::from_utf8(written.lock().unwrap().clone()).unwrap()
        };
        // Only the agent no file describes, and only when its run failed.
        assert!(said(true, &failed).ends_with(&format!("{INIT}\n")));
        assert!(!said(false, &failed).contains("corduroy init"));
        assert!(!said(true, &Status::Stopped).contains("corduroy init"));

        let file = AgentFile::parse(&AgentFile::default_text()).unwrap();
        let line = default_agent(&file);
        assert!(
            line.starts_with("no corduroy.toml here: this is the default agent"),
            "{line}"
        );
        assert!(line.contains("for `qwen3` and reads no key") && line.contains("corduroy init"));
    }

    #[test]
    fn progress_is_sent_where_the_command_line_says() {
        let read = |args: &[&str]| options(args.iter().map(|arg| (*arg).to_owned()));
        assert_eq!(read(&["run", "hi"]).unwrap().progress_apart, None);
        let apart = read(&["--progress", "stderr", "run", "hi"]).unwrap();
        assert_eq!(apart.progress_apart, Some(true));
        let together = read(&["--progress", "stdout", "run", "hi"]).unwrap();
        assert_eq!(together.progress_apart, Some(false));
        let error = read(&["--progress", "nowhere", "run", "hi"]).unwrap_err();
        assert!(error.contains("stdout or stderr"), "{error}");
    }

    #[test]
    fn the_version_names_the_release() {
        let read = options(std::iter::once("--version".to_owned())).unwrap();
        assert!(read.version);
        assert!(version().starts_with(&format!("corduroy {}", env!("CARGO_PKG_VERSION"))));
    }
}
