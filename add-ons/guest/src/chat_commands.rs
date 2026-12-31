//! What an add-on gives the person to type.
//!
//! **A prototype, promised to nobody** (H21 in `docs/open-questions.md`; X47 in
//! `docs/prototypes.md`): asked of an add-on only where the agent file's switch
//! `chat_commands` is on, and offered to nobody otherwise. An add-on that offers commands
//! provides [`CHAT_COMMANDS`], which the add-on host names after the add-on, reads each call with
//! [`asked`], and answers with [`list`], [`show`], [`show_until_restart`] or [`say`].

use serde::Deserialize;
use serde_json::json;

use crate::{CallError, ServiceCall};

/// The service an add-on that offers chat commands provides.
pub const CHAT_COMMANDS: &str = "chat-commands";

/// Who it is called as: the person, whose name no plugin can have.
const PERSON: &str = "user";

/// What a call of [`CHAT_COMMANDS`] asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// Which commands there are.
    List,
    /// To do one, which the person typed.
    Typed(Typed),
}

/// A command the person typed.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Typed {
    /// The command's name.
    pub name: String,
    /// What was typed after it.
    #[serde(default)]
    pub rest: String,
    /// The session it was typed in.
    #[serde(default)]
    pub session: String,
}

/// What `call` asks, refused unless the person is who asks it: a command is theirs to type,
/// and no other plugin's to give.
///
/// # Errors
///
/// [`CallError::Denied`] to another plugin, and the error of a call that cannot be read.
pub fn asked(call: &ServiceCall) -> Result<Asked, CallError> {
    if call.caller != PERSON {
        return Err(CallError::Denied(
            "a chat command is the person's to type".to_owned(),
        ));
    }
    match call.method.as_str() {
        "list" => Ok(Asked::List),
        "call" => serde_json::from_str(&call.payload)
            .map(Asked::Typed)
            .map_err(|error| CallError::InvalidInput(error.to_string())),
        method => Err(CallError::Unknown(format!("method `{method}`"))),
    }
}

/// The answer to [`Asked::List`]: each command's name, what follows it, if anything does,
/// and what it does.
#[must_use]
pub fn list<'a>(commands: impl IntoIterator<Item = (&'a str, Option<&'a str>, &'a str)>) -> String {
    let commands: Vec<_> = commands
        .into_iter()
        .map(|(name, args, does)| json!({"name": name, "args": args, "does": does}))
        .collect();
    json!(commands).to_string()
}

/// The answer that shows the person `text`.
#[must_use]
pub fn show(text: &str) -> String {
    json!({"show": text}).to_string()
}

/// The answer that shows the person `text`, for what is kept in the instance's memory alone.
/// `lapses` is what they are told if the add-on starts again and has lost what they set;
/// `None` where it would lose nothing.
#[must_use]
pub fn show_until_restart(text: &str, lapses: Option<&str>) -> String {
    json!({"show": text, "lapses": lapses}).to_string()
}

/// The answer that says `text` to the agent as the person's message.
#[must_use]
pub fn say(text: &str) -> String {
    json!({"say": text}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(caller: &str, method: &str, payload: &str) -> ServiceCall {
        ServiceCall {
            caller: caller.to_owned(),
            service: CHAT_COMMANDS.to_owned(),
            method: method.to_owned(),
            payload: payload.to_owned(),
        }
    }

    #[test]
    fn only_the_person_is_answered() {
        assert!(matches!(
            asked(&call("user", "list", "{}")),
            Ok(Asked::List)
        ));
        for caller in ["bed", "", "User"] {
            assert!(matches!(
                asked(&call(caller, "call", r#"{"name": "mode"}"#)),
                Err(CallError::Denied(_))
            ));
        }
        let Ok(Asked::Typed(typed)) =
            asked(&call("user", "call", r#"{"name": "mode", "rest": "auto"}"#))
        else {
            panic!("the person's command was not read");
        };
        assert_eq!((typed.name.as_str(), typed.rest.as_str()), ("mode", "auto"));
        assert!(asked(&call("user", "call", "mode")).is_err());
        assert!(asked(&call("user", "do", "{}")).is_err());
    }
}
