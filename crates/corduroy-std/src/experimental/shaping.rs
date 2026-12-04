//! `x-add-on-shaping`: an add-on shapes what the model is sent.
//!
//! **A prototype** of the part of G19 in `docs/open-questions.md` that is decided for later
//! ("an add-on may come to be such a step, after 1.0"), tried now because the agent writing
//! its own add-ons ([`packages`](super::packages)) is most useful where what it writes can
//! keep its own context in order. Nothing here is promised; `docs/prototypes.md`, X28, says
//! what it found.
//!
//! A shaper is a native step ([`Shape`]); an add-on cannot be one, and the add-on world's
//! exports are closed. So this extension is a shaper that asks, before every request,
//! whichever plugin provides the service [`SERVICE`] (method `shape`), as the loop asks
//! whichever provides `compaction`. The add-on is handed the request as JSON text:
//!
//! ```json
//! {"session": "main", "system": "…", "messages": [<a `message` event's payload>, …], "tools": ["read", "bash", …]}
//! ```
//!
//! and answers with what to change, each key optional: `system` (the text to send in its
//! place), `messages` (the messages to send in place of all of them, in the same form) and
//! `tools` (the names of the tools to offer, of those it was handed: it may leave tools out,
//! never add one). `{}` changes nothing. An answer that cannot be read, or a call that
//! fails, changes nothing either: a request is never held up by its shaper. Why is noted as
//! a `plugin/log` line of this extension, in the session, so that whoever wrote the add-on
//! can find it.

use std::fmt;
use std::sync::Arc;

use corduroy_harness::core::call::Serve;
use corduroy_harness::core::{Emitter, Message, Plugin, SERVICES, Services, plugin_fn};
use corduroy_harness::message::{decode, encode};
use corduroy_harness::{ModelRequest, SHAPERS, Session, Shape, Shapers};
use serde_json::{Value, json};

/// The service a plugin provides to shape requests: the harness's name for it, as
/// `compaction` is.
pub const SERVICE: &str = "shaping";

/// The extension, as the plugin `name`, registering the shaper `name`.
#[must_use]
pub fn add_on_shaping(name: impl Into<String>) -> impl Plugin + 'static {
    let name = name.into();
    plugin_fn(name.clone(), &[SHAPERS, SERVICES], move |ctx| {
        let asking = Asking {
            name: name.clone(),
            services: ctx.injected::<Services>(SERVICES)?,
            emitter: ctx.emitter(),
        };
        ctx.injected::<Shapers>(SHAPERS)?
            .register(ctx, name.clone(), Arc::new(asking))?;
        Ok(())
    })
}

/// The shaper that asks the plugin providing [`SERVICE`].
struct Asking {
    name: String,
    services: Arc<Services>,
    emitter: Emitter,
}

impl fmt::Debug for Asking {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Asking")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl Shape for Asking {
    fn shape(&self, session: &Session, request: ModelRequest) -> ModelRequest {
        if self.services.get(SERVICE).is_none() {
            return request;
        }
        let asked = json!({
            "session": session.id().as_str(),
            "system": request.system,
            "messages": request.messages.iter().map(encode).collect::<Vec<_>>(),
            "tools": request.tools.iter().map(|tool| tool.name.as_str()).collect::<Vec<_>>(),
        });
        // Served for the session, so that the add-on knows which it shapes for.
        let (answer, _) = Serve::session(session.id().clone()).run(|| {
            self.services
                .call(&self.name, SERVICE, "shape", &asked.to_string())
        });
        let changes = answer
            .map_err(|error| format!("the call failed: {error}"))
            .and_then(|answer| read(&answer));
        match changes {
            Ok(changes) => changes.applied(request),
            Err(why) => {
                let said = json!({
                    "level": "warn",
                    "message": format!(
                        "the request was sent as it was, unshaped: the plugin that provides \
                         `{SERVICE}` was asked to shape it, and {why}"
                    ),
                });
                // Nothing waits on a note: a refused one closes the stream, and whoever
                // commits next is told.
                drop(self.emitter.emit("plugin/log", said.to_string()));
                request
            }
        }
    }
}

/// What an answer changes.
#[derive(Debug, Default)]
struct Changes {
    system: Option<String>,
    messages: Option<Vec<Message>>,
    tools: Option<Vec<String>>,
}

impl Changes {
    fn applied(self, mut request: ModelRequest) -> ModelRequest {
        if let Some(system) = self.system {
            request.system = system;
        }
        if let Some(messages) = self.messages {
            request.messages = messages;
        }
        if let Some(names) = self.tools {
            request.tools.retain(|tool| names.contains(&tool.name));
        }
        request
    }
}

/// What `answer` changes, or why it cannot be read whole.
fn read(answer: &str) -> Result<Changes, String> {
    let Ok(Value::Object(answer)) = serde_json::from_str::<Value>(answer) else {
        return Err(format!("its answer is not a JSON object: {answer}"));
    };
    let mut changes = Changes::default();
    match answer.get("system") {
        None => {}
        Some(Value::String(system)) => changes.system = Some(system.clone()),
        Some(_) => return Err("its `system` is not text".to_owned()),
    }
    match answer.get("messages") {
        None => {}
        Some(Value::Array(messages)) => {
            let decoded: Result<Vec<Message>, _> = messages
                .iter()
                .map(|message| decode(&message.to_string()))
                .collect();
            let decoded =
                decoded.map_err(|error| format!("one of its `messages` is not one: {error}"))?;
            changes.messages = Some(decoded);
        }
        Some(_) => return Err("its `messages` is not a list".to_owned()),
    }
    match answer.get("tools") {
        None => {}
        Some(Value::Array(names)) => {
            let names = names.iter().filter_map(Value::as_str).map(str::to_owned);
            changes.tools = Some(names.collect());
        }
        Some(_) => return Err("its `tools` is not a list of names".to_owned()),
    }
    Ok(changes)
}

/// `request` with what `answer` changes, or as it was if `answer` cannot be read whole.
#[cfg(test)]
fn shaped(answer: &str, request: ModelRequest) -> ModelRequest {
    match read(answer) {
        Ok(changes) => changes.applied(request),
        Err(_) => request,
    }
}

#[cfg(test)]
mod tests {
    use corduroy_harness::core::ToolSpec;

    use super::*;

    fn request() -> ModelRequest {
        let tool = |name: &str| ToolSpec::new(name, "", r#"{"type":"object"}"#);
        ModelRequest::new(
            "m",
            "Be brief.",
            vec![
                Message::user().text("one"),
                Message::assistant().text("two"),
                Message::user().text("three"),
            ],
        )
        .with_tools(vec![tool("read"), tool("bash")])
    }

    #[test]
    fn an_answer_changes_what_it_names_and_nothing_else() {
        let same = shaped("{}", request());
        assert_eq!(same, request());

        let answer = json!({
            "system": "Be very brief.",
            "messages": [{"role": "user", "parts": [{"type": "text", "text": "three"}]}],
            "tools": ["read", "write"],
        });
        let changed = shaped(&answer.to_string(), request());
        assert_eq!(changed.system, "Be very brief.");
        assert_eq!(changed.messages, [Message::user().text("three")]);
        // A tool may be left out, and none added.
        let names: Vec<&str> = changed
            .tools
            .iter()
            .map(|tool| tool.name.as_str())
            .collect();
        assert_eq!(names, ["read"]);
    }

    #[test]
    fn an_answer_that_cannot_be_read_whole_changes_nothing() {
        for answer in [
            "not json",
            "[]",
            r#"{"system": 3}"#,
            r#"{"system": "x", "messages": [{"role": "nobody"}]}"#,
            r#"{"tools": "read"}"#,
        ] {
            assert_eq!(shaped(answer, request()), request(), "{answer}");
        }
    }
}
