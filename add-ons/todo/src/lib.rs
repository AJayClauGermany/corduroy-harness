//! A todo list the agent keeps for itself, after Goose's todo extension.
//!
//! On a long task the model writes down its plan and ticks it off. The list is kept in the
//! add-on's `state` store, so it survives a restart of the add-on and of the harness, and it
//! is shown in the system prompt while it is not empty, so the plan stays in view as the
//! conversation grows.
//!
//! Each session has a list of its own: a sub-agent planning its task does not overwrite the
//! plan of the session that started it. The session comes from the `session` capability.
//!
//! Tools: `read`, and `write`, which replaces the whole list; the agent `init` writes names
//! them `todo_read` and `todo_write`. Its prompt names `write` as the model knows it, which
//! the `names` interface says. Needs `state` and `session`.

use corduroy_guest::host::{names, session, state};
use corduroy_guest::{AddOn, AddOnInfo, ToolError, ToolSpec, parse};
use serde::Deserialize;

/// The state key of the list when no session is being served, and the start of each
/// session's key.
const KEY: &str = "list";
/// The longest list kept, in bytes (the `state` store holds 64 KiB a value).
const MAX_BYTES: usize = 32 * 1024;

#[derive(Deserialize)]
struct Write {
    content: String,
}

/// The state key of the list of `session`, or of the list kept outside any session.
fn key_for(session: Option<&str>) -> String {
    session.map_or_else(|| KEY.to_owned(), |session| format!("{KEY}/{session}"))
}

/// The state key of the list of the session being served.
fn key() -> Result<String, ToolError> {
    Ok(key_for(session::current()?.as_deref()))
}

fn current() -> Result<String, ToolError> {
    Ok(state::get(&key()?)?.unwrap_or_default())
}

struct Todo;

impl AddOn for Todo {
    fn activate(_config: String) -> Result<AddOnInfo, String> {
        Ok(AddOnInfo::new("todo", env!("CARGO_PKG_VERSION"))
            .tool(
                ToolSpec::new(
                    "read",
                    "Read your todo list.",
                    r#"{"type":"object","properties":{}}"#,
                )
                .read_only()
                .replay_safe(),
            )
            .tool(
                ToolSpec::new(
                    "write",
                    "Replace your todo list with `content`, for example a Markdown checklist. \
                     Use it to plan a task of several steps and to tick steps off as you go; \
                     write an empty list when the task is done.",
                    r#"{"type":"object","properties":{"content":{"type":"string"}},"required":["content"]}"#,
                )
                // Writing the same list twice is writing it once.
                .replay_safe(),
            )
            .with_prompt())
    }

    fn call_tool(name: String, input: String) -> Result<String, ToolError> {
        match name.as_str() {
            "read" => {
                let list = current()?;
                Ok(if list.trim().is_empty() {
                    "(the list is empty)".to_owned()
                } else {
                    list
                })
            }
            "write" => {
                let Write { content } = parse(&input)?;
                if content.len() > MAX_BYTES {
                    return Err(ToolError::InvalidInput(format!(
                        "the list is {} bytes; keep it under {MAX_BYTES}",
                        content.len()
                    )));
                }
                let key = key()?;
                if content.trim().is_empty() {
                    state::remove(&key)?;
                    return Ok("Cleared the todo list.".to_owned());
                }
                state::set(&key, &content)?;
                Ok(format!(
                    "Saved the todo list ({} lines).",
                    content.lines().count()
                ))
            }
            _ => Err(ToolError::UnknownTool(name)),
        }
    }

    fn prompt_part() -> Option<String> {
        let list = current().ok()?;
        (!list.trim().is_empty()).then(|| {
            format!(
                "<todo>\n{}\n</todo>\nThis is your todo list. Keep it current with {}.",
                list.trim_end(),
                names::tool("write")
            )
        })
    }
}

corduroy_guest::export!(Todo);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_session_has_a_key_of_its_own() {
        assert_eq!(key_for(None), "list");
        assert_eq!(key_for(Some("main")), "list/main");
        assert_eq!(key_for(Some("main/1")), "list/main/1");
    }
}
