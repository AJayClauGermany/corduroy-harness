//! `corduroy help`: what each command does, and how a program drives the command.
//!
//! Written for whoever has nothing else to read: a person who has only the command, or
//! another agent that is to drive it. `corduroy help` prints it all on standard output and
//! exits 0; `corduroy help <command>` and `corduroy <command> --help` print that command's
//! part.

use std::process::ExitCode;

use super::Done;
use crate::terminal::{Out, say};

/// One command: its first word, how it is written, and what it does.
struct Entry {
    /// The word that names it, as `help <word>` takes it.
    word: &'static str,
    /// How it is written, after `corduroy [options]`.
    usage: &'static str,
    /// What it does, in a line.
    does: &'static str,
    /// What more there is to know about it, if anything.
    more: &'static str,
}

const ENTRIES: &[Entry] = &[
    Entry {
        word: "",
        usage: "",
        does: "talk to the agent: a prompt a line, /help for what else may be typed",
        more: "Finishes the session's unfinished run first, then reads prompts from standard \
               input until it ends or /exit.",
    },
    Entry {
        word: "run",
        usage: "run PROMPT",
        does: "run one prompt to its end, then exit",
        more: "The words after `run` are the prompt. A second `run` in the same session goes \
               on in the same conversation; --session NAME runs in another. If the session \
               has a run that waits for an answer, the prompt is not run, and says so: \
               `continue` or `stop` that run first. The exit code says how the run ended \
               (`corduroy codes`). What a session held, refused and stopped calls included, \
               is in its conversation from then on: a program handing over tasks that do \
               not follow from each other gives each a --session of its own.",
    },
    Entry {
        word: "continue",
        usage: "continue",
        does: "finish a run that was cut short, or that waits for an answer",
        more: "A run waiting for a gate's answer asks again, and reads the answers from \
               standard input, a line each: `y` allows, anything else refuses, and words \
               other than `n` are the reason the model is given. `@ID y` answers the \
               question about the tool call ID alone. When the input ends, the run waits \
               again (exit code 7). A run that ended (finished, failed, stopped, or at a \
               limit) is not taken on again: a new `run` goes on in the conversation.",
    },
    Entry {
        word: "stop",
        usage: "stop",
        does: "end a run that was cut short or waits, without finishing it (not one that is \
               working)",
        more: "A run that is working is stopped in the process that drives it: Ctrl-C there \
               (SIGINT) records the stop, and that process exits 130.",
    },
    Entry {
        word: "schema",
        usage: "schema [--add-ons]",
        does: "print JSON Schema for this command's agent files (a prototype)",
        more: "By itself works without an agent file. With --add-ons, include schemas embedded in the agent's WebAssembly files.",
    },
    Entry {
        word: "check-config",
        usage: "check-config",
        does: "check the agent file and typed settings without loading plugins (a prototype)",
        more: "Lists settings without a schema. Run `check` to check startup too.",
    },
    Entry {
        word: "check",
        usage: "check --config NAME",
        does: "load the agent and print one add-on's reported settings as JSON (a prototype)",
        more: "The add-on must publish its settings. This starts plugins and opens the log.",
    },
    Entry {
        word: "check",
        usage: "check",
        does: "load the agent and say what it has (model, tools, gates), without a model",
        more: "Exits 1 if a plugin did not start, saying why. No run is driven while one has \
               not.",
    },
    Entry {
        word: "doctor",
        usage: "doctor",
        does: "try the agent for real: its secrets, kernels and models",
        more: "Each model is asked one short question. Exits 1 if anything failed.",
    },
    Entry {
        word: "init",
        usage: "init [anthropic|openai|chatgpt|ollama] [--secrets keyring|env]",
        does: "write the default agent file, corduroy.toml, in the workspace, to edit",
        more: "Without a vendor, the one whose key the environment holds, else Ollama on this \
               machine. For another server that speaks OpenAI's chat completions (llama.cpp, \
               vLLM, LM Studio): `init ollama`, then in [providers.main] set \
               kind = \"openai-compatible\" and base_url = \"http://HOST:PORT/v1\", and put \
               the name the server answers to in place of `qwen3` everywhere the file has it: \
               `model`, and each `main/qwen3` (the add-ons that ask a model, in their config \
               and their `llm` grant). `check` then says what the agent has, and `doctor` \
               asks each model; a server that answers to any name cannot tell `doctor` that \
               a name is wrong.",
    },
    Entry {
        word: "init",
        usage: "init --url URL --model NAME [--kind KIND] [--key-env VAR | --key keyring]",
        does: "write the default agent for a model served at URL, in one go (a prototype)",
        more: "For whoever already knows where the model is: URL is the provider's \
               base_url (http://HOST:PORT/v1), NAME what the server calls the model, and \
               KIND one of openai-compatible (the default: llama.cpp, vLLM, LM Studio, a \
               gateway), anthropic-compatible, openai, anthropic or ollama. NAME is written \
               everywhere the agent names a model, so nothing is left to change by hand. A \
               key is read from the variable VAR, or from the keyring, where `secrets set \
               main` puts it; with neither, the server is asked without one. `doctor` then \
               tries it.",
    },
    Entry {
        word: "sessions",
        usage: "sessions",
        does: "list the sessions in the log, each with the one it was started from",
        more: "",
    },
    Entry {
        word: "sessions",
        usage: "sessions remove NAME",
        does: "take a session, and those it started, out of the log",
        more: "",
    },
    Entry {
        word: "sessions",
        usage: "sessions branch NAME [EVENT]",
        does: "start a session that begins as --session stood, or at EVENT (a prototype)",
        more: "",
    },
    Entry {
        word: "log",
        usage: "log",
        does: "print the event log, or with --session that session's part",
        more: "The log is .corduroy/log.jsonl in the workspace: a header line, then one line \
               for each commit, a JSON array of the events stored together. An event is \
               {id, time, session, source, cause, topic, payload}. A run begins with the \
               `message` of the prompt (source `user`); the model's answers are `message` \
               events too, with parts of kind text, thinking and tool_call. Each tool call is \
               a `tool/call` and a `tool/result` (`ok`, `output`), and what a gate asked is a \
               `gate/decision` (`verdict`), answered by a `gate/answer`. A run's end is its \
               `run/end`, whose `status` says how it ended, in the names `corduroy codes` \
               lists with their exit codes (and `yielded`); a run that waits has none.",
    },
    Entry {
        word: "report",
        usage: "report [N]",
        does: "what `check` says of the agent, then what the session's last run (or last N) \
               did, with timings",
        more: "",
    },
    Entry {
        word: "experiments",
        usage: "experiments",
        does: "list the [experimental] switches of the agent file, and which are on",
        more: "",
    },
    Entry {
        word: "acp",
        usage: "acp",
        does: "be driven by a program that speaks the Agent Client Protocol (a prototype)",
        more: "For an editor or another agent harness that starts corduroy as its agent. It \
               sends JSON-RPC, a message a line, on standard input and reads standard \
               output; whatever else corduroy says goes to standard error. The client \
               starts a session (`session/new`; they are named acp-1, acp-2 and so on) or \
               takes up one the log holds (`session/load`, `session/list`), prompts it \
               (`session/prompt`, answered when the run ends, with why), is told what the \
               model writes and what each tool call does (`session/update`), is asked what \
               a gate asks (`session/request_permission`) and stops a run \
               (`session/cancel`). A session works in the workspace the command was started \
               for, and one that names another directory is refused: start the command with \
               --workspace DIR there. It stays until its input ends, and exits 0; a run the \
               client had prompted is stopped then, unless it waits for an answer to a \
               gate's question, which stays in the log for whoever comes next.",
    },
    Entry {
        word: "secrets",
        usage: "secrets",
        does: "list the agent's secrets and how each stands",
        more: "",
    },
    Entry {
        word: "secrets",
        usage: "secrets set [NAME] [--hosts A,B]",
        does: "put a secret's value in the keyring, typed without showing",
        more: "",
    },
    Entry {
        word: "secrets",
        usage: "secrets remove [NAME]",
        does: "take it out again",
        more: "",
    },
    Entry {
        word: "login",
        usage: "login [NAME]",
        does: "sign in for a secret of the agent that needs it (a ChatGPT plan)",
        more: "",
    },
    Entry {
        word: "logout",
        usage: "logout [NAME]",
        does: "sign out again: revoke and forget what was kept",
        more: "",
    },
    Entry {
        word: "codes",
        usage: "codes [N]",
        does: "what each exit code means, or what N does",
        more: "",
    },
    Entry {
        word: "help",
        usage: "help [COMMAND]",
        does: "this, or one command's part of it (also COMMAND --help)",
        more: "",
    },
];

const INTRO: &str = "corduroy runs an agent in a workspace: the current directory, or \
                     --workspace. The agent is read from corduroy.toml there, or --agent; \
                     with neither, the default agent asks Ollama on this machine and reads no \
                     key.";

const USAGE: &str = "usage: corduroy [options] [command]";

/// How wide a paragraph is.
const WIDTH: usize = 90;

/// `text` as lines of at most [`WIDTH`] characters, broken between words.
fn wrap(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > WIDTH {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    lines.push(line);
    lines.join("\n")
}

const OPTIONS: &str = "options:
  --agent FILE              the agent file (default: corduroy.toml in the workspace)
  --workspace DIR           where the agent works and .corduroy/ is kept (default: here)
  --session NAME            the session to run in, started if new (default: main)
  --model NAME              ask this model instead of the file's
  --provider NAME           ask this one of the file's [providers.*] instead
  --progress stdout|stderr  where progress goes while runs are driven
  --attach IMAGE            with run: a picture sent with the prompt (a prototype)
  --id ID                   with run: the prompt's id; given again, it is not run again
                            (a prototype)
  -h, --help                this
  -V, --version             the version";

const DRIVEN: &str = "driven by a program:
  When standard output is not a terminal, the agent's answer is all that is written to it;
  the tools called, what a gate asks and how the run ended go to standard error. The exit
  code says how the run ended: 0 finished, 7 waiting for an answer, and the rest are listed
  by `corduroy codes`. A run that waits asks again on `continue`, which reads the answers
  from standard input; with no answer there, nothing is waited for. A run that is working is
  stopped with Ctrl-C (SIGINT) to the process that drives it, which records the stop and
  exits 130; `stop` ends only a run that waits or was cut short. Everything a run does is
  in the log (`corduroy help log`), which `log`, `sessions` and `report` read even while
  another corduroy runs in the workspace. Only one corduroy at a time drives runs in a
  workspace: two at once are two workspaces. A program that speaks the Agent Client
  Protocol drives it through `corduroy acp` instead (a prototype), and parses none of this.";

/// The lines of `entry`: how it is written and what it does.
fn line(entry: &Entry) -> String {
    let usage = if entry.usage.is_empty() {
        "(none)"
    } else {
        entry.usage
    };
    if usage.len() > 24 {
        format!("  {usage}\n  {:24}  {}", "", entry.does)
    } else {
        format!("  {usage:24}  {}", entry.does)
    }
}

/// Everything, as `corduroy help` prints it.
fn all() -> String {
    let commands: Vec<String> = ENTRIES.iter().map(line).collect();
    format!(
        "{}\n\n{USAGE}\n\ncommands:\n{}\n\n{OPTIONS}\n\n{DRIVEN}",
        wrap(INTRO),
        commands.join("\n")
    )
}

/// What `help` says about the command `word`, if there is one.
fn about(word: &str) -> Option<String> {
    let entries: Vec<&Entry> = ENTRIES.iter().filter(|entry| entry.word == word).collect();
    if entries.is_empty() {
        return None;
    }
    let mut lines: Vec<String> = entries.iter().map(|entry| line(entry)).collect();
    for entry in entries.iter().filter(|entry| !entry.more.is_empty()) {
        lines.push(String::new());
        lines.push(wrap(entry.more));
    }
    lines.push(String::new());
    lines.push(OPTIONS.to_owned());
    Some(lines.join("\n"))
}

/// Print the help, or that of the command `topic` names.
pub(super) fn help(topic: Option<&str>, out: &Out) -> Done {
    let text = match topic {
        None => all(),
        Some(word) => about(word)
            .ok_or_else(|| format!("there is no command `{word}`: `corduroy help` lists them"))?,
    };
    say(out, &text);
    Ok(ExitCode::SUCCESS)
}

/// How the command `word` is given: a line for each of its forms.
pub(super) fn forms(word: &str) -> Vec<&'static str> {
    ENTRIES
        .iter()
        .filter(|entry| entry.word == word)
        .map(|entry| entry.usage)
        .collect()
}

/// Whether `word` names a command, as the first word after the options.
pub(super) fn is_command(word: &str) -> bool {
    !word.is_empty() && ENTRIES.iter().any(|entry| entry.word == word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_in_the_help_and_has_a_part_of_its_own() {
        let text = all();
        for entry in ENTRIES.iter().filter(|entry| !entry.word.is_empty()) {
            assert!(text.contains(entry.usage), "{} missing", entry.usage);
            let part = about(entry.word).unwrap();
            assert!(part.contains(entry.does), "{part}");
        }
        assert!(about("frobnicate").is_none());
        assert!(text.contains("driven by a program"));
        assert!(about("init").unwrap().contains("openai-compatible"));
    }

    #[test]
    fn a_paragraph_is_broken_between_words() {
        let text = "word ".repeat(40);
        let wrapped = wrap(&text);
        assert!(wrapped.lines().all(|line| line.len() <= WIDTH), "{wrapped}");
        assert_eq!(wrapped.split_whitespace().count(), 40);
        assert_eq!(forms("sessions").len(), 3);
    }

    #[test]
    fn a_long_usage_is_on_a_line_of_its_own() {
        let short = line(&ENTRIES[1]);
        assert!(short.starts_with("  run PROMPT  "), "{short}");
        let long = ENTRIES.iter().find(|entry| entry.word == "init").unwrap();
        assert_eq!(line(long).lines().count(), 2);
    }
}
