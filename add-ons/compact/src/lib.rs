//! Auto-compaction, after Goose: the start of a long conversation summarised by a model.
//!
//! The harness asks the service this add-on provides, `compaction`, before each step of the
//! loop: `due` says whether the conversation should be condensed, and `summarize` writes the
//! summary the model will see in place of the messages before the cut. The harness
//! picks where to cut and records the summary; the messages stay in the log.
//!
//! Configuration: `model`, the model that writes summaries, as `<provider>/<model>` (the
//! `llm` grant must reach it); `max_tokens`, the input tokens of a request past which the
//! conversation is due; and `max_messages`, a count of earlier messages past which it is due
//! whatever the tokens (off by default). Without `max_tokens` the conversation is due at
//! three quarters of what the session's model holds, which the harness passes on when the
//! model's description says, and at 100 000 tokens when it does not. A session whose last
//! run ended because its request was more than the model holds is due whatever the counts
//! say. What is sent to the summariser is held to half of what the session's model holds
//! (half of 100 000 tokens when that is not known), counted at three bytes to a token: the
//! start and the end of the transcript are kept and the middle is left out.
//!
//! A prototype (H21 in `docs/open-questions.md`; X47 in `docs/prototypes.md`): where the
//! agent file's switch `chat_commands` is on, the person may type `/compact`, and the session
//! they typed it in is due whatever the counts say, until a summary of it is written.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use corduroy_guest::chat_commands::{self, Asked, CHAT_COMMANDS};
use corduroy_guest::host::llm::{self, Completion, Role, Turn};
use corduroy_guest::{AddOn, AddOnInfo, CallError, ServiceCall};
use serde::Deserialize;
use serde_json::json;

const SERVICE: &str = "compaction";

const INSTRUCTIONS: &str = "You condense the earlier part of a conversation between a user and \
an AI agent that uses tools, so the agent can carry on without it. Keep what the agent needs: \
the user's goals and preferences, decisions made and why, files and commands that matter with \
their exact names, what was tried and failed, and what is left to do. Leave out pleasantries \
and tool output that no longer matters. Write it as notes to the agent, in the second person.";

#[derive(Deserialize)]
struct Config {
    model: String,
    #[serde(default)]
    max_tokens: Option<u64>,
    #[serde(default)]
    max_messages: Option<u64>,
}

/// The input tokens past which a conversation is due when nothing says how much its model
/// holds.
const DEFAULT_MAX_TOKENS: u64 = 100_000;

impl Config {
    /// The input tokens past which a conversation is due, for a model that holds `context`
    /// tokens if that is known: what was configured, else three quarters of the context,
    /// which leaves room for the turn in progress and the answer.
    fn limit(&self, context: Option<u64>) -> u64 {
        self.max_tokens
            .or_else(|| context.map(|context| context / 4 * 3))
            .unwrap_or(DEFAULT_MAX_TOKENS)
    }
}

static CONFIG: OnceLock<Config> = OnceLock::new();

/// The chat command that asks for a summary.
const COMMAND: &str = "compact";

/// The sessions the person asked a summary of, which is not written yet.
static ASKED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn asked() -> MutexGuard<'static, BTreeSet<String>> {
    ASKED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Do what the person typed, or list what they may type.
fn typed(call: &ServiceCall) -> Result<String, CallError> {
    match chat_commands::asked(call)? {
        Asked::List => Ok(chat_commands::list([(
            COMMAND,
            None,
            "summarize the conversation so far",
        )])),
        Asked::Typed(typed) if typed.name != COMMAND => {
            Err(CallError::Unknown(format!("command `{}`", typed.name)))
        }
        Asked::Typed(typed) if !typed.rest.is_empty() => Err(CallError::InvalidInput(
            "nothing is typed after it".to_owned(),
        )),
        Asked::Typed(typed) => {
            asked().insert(typed.session);
            Ok(chat_commands::show(
                "the conversation is summarized before the agent's next request",
            ))
        }
    }
}

#[derive(Deserialize)]
struct Due {
    #[serde(default)]
    session: String,
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    messages: u64,
    /// How much the session's model holds, if its description says.
    #[serde(default)]
    context_tokens: Option<u64>,
    /// Whether the session's last run ended because its request was more than the model
    /// holds.
    #[serde(default)]
    overflowed: bool,
}

#[derive(Deserialize)]
struct Summarize {
    #[serde(default)]
    session: String,
    transcript: String,
    /// How much the session's model holds, if its description says.
    #[serde(default)]
    context_tokens: Option<u64>,
}

/// Bytes of text counted as one token, as the harness counts them.
const BYTES_PER_TOKEN: u64 = 3;

/// `transcript` held to half of what a model of `context` tokens holds, so that the request
/// to summarise it is not itself too much: the start, where the goals are, and twice as
/// much of the end, where the work stands, with the middle left out.
fn held(transcript: &str, context: Option<u64>) -> String {
    let tokens = context.unwrap_or(DEFAULT_MAX_TOKENS) / 2;
    let room = usize::try_from(tokens.saturating_mul(BYTES_PER_TOKEN)).unwrap_or(usize::MAX);
    if transcript.len() <= room {
        return transcript.to_owned();
    }
    let mut head = room / 3;
    while !transcript.is_char_boundary(head) {
        head = head.saturating_sub(1);
    }
    let mut tail = transcript.len().saturating_sub(room.saturating_sub(head));
    while !transcript.is_char_boundary(tail) {
        tail = tail.saturating_add(1);
    }
    let (start, end) = (
        transcript.get(..head).unwrap_or_default(),
        transcript.get(tail..).unwrap_or_default(),
    );
    format!(
        "{start}\n[{} bytes of the conversation are left out here]\n{end}",
        tail.saturating_sub(head)
    )
}

fn config() -> Result<&'static Config, CallError> {
    CONFIG
        .get()
        .ok_or_else(|| CallError::Failed("compact was not configured".to_owned()))
}

fn parse<T: for<'a> Deserialize<'a>>(payload: &str) -> Result<T, CallError> {
    serde_json::from_str(payload).map_err(|error| CallError::InvalidInput(error.to_string()))
}

struct Compact;

impl AddOn for Compact {
    fn activate(config: String) -> Result<AddOnInfo, String> {
        let config: Config = corduroy_guest::config(&config)?;
        CONFIG.get_or_init(|| config);
        Ok(AddOnInfo::new("compact", env!("CARGO_PKG_VERSION"))
            .provide(SERVICE)
            .provide(CHAT_COMMANDS))
    }

    fn handle_call(call: ServiceCall) -> Result<String, CallError> {
        if call.service == CHAT_COMMANDS {
            return typed(&call);
        }
        if call.service != SERVICE {
            return Err(CallError::Unknown(format!("service `{}`", call.service)));
        }
        let config = config()?;
        match call.method.as_str() {
            "due" => {
                let Due {
                    session,
                    input_tokens,
                    messages,
                    context_tokens,
                    overflowed,
                } = parse(&call.payload)?;
                let due = overflowed
                    || asked().contains(&session)
                    || input_tokens >= config.limit(context_tokens)
                    || config.max_messages.is_some_and(|most| messages >= most);
                Ok(json!({ "due": due }).to_string())
            }
            "summarize" => {
                let Summarize {
                    session,
                    transcript,
                    context_tokens,
                } = parse(&call.payload)?;
                let transcript = held(&transcript, context_tokens);
                let request = Completion {
                    system: INSTRUCTIONS.to_owned(),
                    messages: vec![Turn {
                        role: Role::User,
                        text: format!("Condense this conversation:\n\n{transcript}"),
                    }],
                };
                let summary = llm::complete(&config.model, &request)
                    .map_err(|error| CallError::Failed(error.said().to_owned()))?;
                asked().remove(&session);
                Ok(json!({ "summary": summary }).to_string())
            }
            method => Err(CallError::Unknown(format!("method `{method}`"))),
        }
    }
}

corduroy_guest::export!(Compact);

#[cfg(test)]
mod tests {
    use super::*;

    fn config(max_tokens: Option<u64>) -> Config {
        Config {
            model: "main/small".to_owned(),
            max_tokens,
            max_messages: None,
        }
    }

    #[test]
    fn the_limit_is_a_share_of_what_the_model_holds_unless_configured() {
        assert_eq!(config(None).limit(Some(16_384)), 12_288);
        assert_eq!(config(None).limit(None), DEFAULT_MAX_TOKENS);
        assert_eq!(config(Some(5000)).limit(Some(16_384)), 5000);
        assert_eq!(config(Some(5000)).limit(None), 5000);
    }

    #[test]
    fn a_transcript_too_long_for_the_model_keeps_its_start_and_more_of_its_end() {
        let transcript = format!(
            "user: the goal\n{}\ntool: the last result",
            "é".repeat(5000)
        );
        // A model of 1000 tokens: 500 of them, 1500 bytes, for the transcript.
        let held = held(&transcript, Some(1000));
        assert!(held.len() < 1600, "{}", held.len());
        assert!(held.starts_with("user: the goal\n"), "{held}");
        assert!(held.ends_with("tool: the last result"), "{held}");
        assert!(held.contains("bytes of the conversation are left out here"));
        assert_eq!(super::held("short", Some(1000)), "short");
        assert_eq!(super::held(&transcript, None), transcript);
    }
}
