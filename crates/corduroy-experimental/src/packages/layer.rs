//! The packages' layer: what a load came to, told where the model reads it, and a package's
//! tool reached through a tool the model already knows.
//!
//! Both are for a small model. A tool that was not offered a moment ago is one it does not
//! call once it has made a few other calls, whatever it is told: it names the tool in its
//! reasoning and hands the name to a tool it has used before. So there is one that was there
//! from the start, `<plugin>__use`, which takes the tool's name and its input. The call is
//! recorded as the call it stands for, before any gate is asked: the gates, a person's
//! approval, the tool's trail and the log see the package's tool and no other.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use corduroy_harness::core::{Failure, Message, ModelReply, Part, ToolCall, ToolOutput, Tools};
use corduroy_harness::{Due, Effect, HarnessError, Layer, Run, Taken};
use serde_json::{Map, Value};

use super::author::MARK;
use super::manifest::Code;
use super::{Keeper, Started, named};

/// The layer, over what the plugin knows of its packages.
pub(super) struct Told(pub(super) Arc<Keeper>);

#[async_trait]
impl Layer for Told {
    async fn take(&self, _run: &Run<'_>, due: &Due) -> Result<Taken, HarnessError> {
        Ok(match due {
            Due::Shape(shaped) => {
                let mut request = shaped.request.clone();
                self.0.tell(&mut request.messages);
                self.0.say_whose_fault(&mut request.messages);
                if request.messages == shaped.request.messages {
                    Taken::Left
                } else {
                    Taken::Changed(request)
                }
            }
            Due::Keep { reply, .. } => self
                .0
                .meant(&reply.message)
                .map_or(Taken::Left, |message| Taken::Record(kept(message, reply))),
            _ => Taken::Left,
        })
    }
}

/// `message` as the answer `reply` is kept: with what it cost, as the standard step does.
fn kept(message: Message, reply: &ModelReply) -> Vec<Effect> {
    let usage = Effect::Usage {
        model: reply.model.clone().unwrap_or_default(),
        usage: reply.usage,
        stop: reply.stop,
    };
    vec![Effect::from(message), usage]
}

impl Keeper {
    /// Say in the result of each package's last load in `messages` what the load came to.
    ///
    /// A load is applied once the call that asked for it has returned, so its result cannot
    /// say. The model's next request can: the plugin tree has settled by then. The record
    /// keeps the result as the call gave it. Without this a small model takes "loading" for
    /// "loaded", or goes looking for what it now has.
    fn tell(&self, messages: &mut [Message]) {
        let load = format!("{}__load", self.name);
        let mut last: BTreeMap<String, (usize, String)> = BTreeMap::new();
        for (at, message) in messages.iter().enumerate() {
            let loads = message.tool_calls().filter(|call| call.name == load);
            last.extend(loads.filter_map(|call| {
                let package = named(&call.input).ok()?;
                Some((package, (at, call.id.clone())))
            }));
        }
        for (name, (at, id)) in last {
            let Some(came_to) = self.came_to(&name) else {
                continue;
            };
            // The first result of that id after the call: a server may give every call the
            // same one, and another call's result is not this one's to change.
            let result = messages
                .iter_mut()
                .skip(at)
                .flat_map(|message| &mut message.parts)
                .find_map(|part| match part {
                    Part::ToolResult(result) if result.id == id => Some(result),
                    _ => None,
                });
            if let Some(result) = result.filter(|result| result.ok) {
                result.output = ToolOutput::text(came_to);
            }
        }
    }

    /// Say in the result of each call in `messages` that failed in a package's own code that
    /// the code is the model's to mend, and with what: it made the same call again and again.
    fn say_whose_fault(&self, messages: &mut [Message]) {
        let mut calls: BTreeMap<String, String> = BTreeMap::new();
        for part in messages.iter_mut().flat_map(|message| &mut message.parts) {
            if let Part::ToolCall(call) = part {
                calls.insert(call.id.clone(), call.name.clone());
            } else if let Part::ToolResult(result) = part
                && result.failure == Some(Failure::Failed)
                && let Some(mend) = calls.get(&result.id).and_then(|tool| self.mend(tool))
            {
                let why = result.output.to_text();
                result.output = ToolOutput::text(format!("{why}\n{mend}"));
            }
        }
    }

    /// How the code of the package that offers `tool` is mended, if a script does.
    fn mend(&self, tool: &str) -> Option<String> {
        let (package, _) = tool.split_once("__")?;
        let Code::Script(script) = self.find(package).ok()?.code else {
            return None;
        };
        let with = if script.starts_with(MARK) {
            format!("Write it again, mended, with `{}__write`", self.name)
        } else {
            "Mend its script".to_owned()
        };
        Some(format!(
            "The fault is in the code of your package `{package}`. {with}, then call \
             `{}__load`.",
            self.name
        ))
    }

    /// What the last load of the package `name` came to, once it is known.
    fn came_to(&self, name: &str) -> Option<String> {
        let loaded = self.held().loaded.clone();
        match loaded.get(name).map(|(_, started)| started)? {
            Started::Running => Some(format!("The package `{name}` is {}.", self.running(name))),
            Started::Failed(_) => {
                let found = self.find(name);
                let standing = self.standing(name, found.as_ref(), &loaded);
                let place = found.ok().and_then(|package| match package.code {
                    Code::Script(script) => place(&script, &standing),
                    Code::Component(_) => None,
                });
                Some(format!(
                    "The package `{name}` {standing}.{}\nMend that file, then call `{}__load` \
                     again.",
                    place.unwrap_or_default(),
                    self.name
                ))
            }
            Started::Starting => None,
        }
    }

    /// How the running package `name` is said to stand: with its tools, what each takes and
    /// how to use them.
    pub(super) fn running(&self, name: &str) -> String {
        let offered: Vec<String> = self
            .offered(name)
            .into_iter()
            .map(|tool| usage(&self.tools, &tool))
            .collect();
        if offered.is_empty() {
            "running".to_owned()
        } else {
            format!(
                "running. To use it, call `{}__use` with {}",
                self.name,
                offered.join("; or ")
            )
        }
    }

    /// The tools of the running package `name`, by the names they are registered under.
    fn offered(&self, name: &str) -> Vec<String> {
        let own = format!("{name}__");
        let specs = self.tools.specs().into_iter();
        specs
            .map(|tool| tool.name)
            .filter(|tool| tool.starts_with(&own))
            .collect()
    }

    /// The names of the packages that are running.
    fn up(&self) -> Vec<String> {
        let loaded = self.held().loaded.clone();
        loaded
            .into_iter()
            .filter(|(_, (_, started))| matches!(started, Started::Running))
            .map(|(name, _)| name)
            .collect()
    }

    /// `message` with each `<plugin>__use` as the call it stands for. `None` where there is
    /// none that can be told: that call is made as it is, and its result says why.
    fn meant(&self, message: &Message) -> Option<Message> {
        let mut meant = message.clone();
        let mut any = false;
        for part in &mut meant.parts {
            if let Part::ToolCall(call) = part
                && let Some((tool, input)) = self.stands_for(call)
            {
                call.name = tool;
                call.input = input;
                any = true;
            }
        }
        any.then_some(meant)
    }

    /// The package's tool `call` asks for and what it is handed, if `call` is a
    /// `<plugin>__use` of a tool a running package offers.
    fn stands_for(&self, call: &ToolCall) -> Option<(String, String)> {
        if call.name != format!("{}__use", self.name) {
            return None;
        }
        let mut asked: Map<String, Value> = serde_json::from_str(&call.input).ok()?;
        let tool = self.used(asked.remove("tool")?.as_str()?)?;
        let input = match asked.remove("input") {
            // An object written as text, as some models write one inside another.
            Some(Value::String(text)) => serde_json::from_str::<Value>(&text).ok()?,
            Some(input) => input,
            // What the tool takes, given beside its name.
            None => Value::Object(asked),
        };
        // One that leaves out what the tool needs stays as the model wrote it, and is told.
        let given = input.as_object()?;
        let needed = schema(&self.tools, &tool);
        let needed = needed.get("required").and_then(Value::as_array);
        let whole = needed
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .all(|name| given.contains_key(name));
        whole.then(|| (tool, input.to_string()))
    }

    /// The tool meant by `name`: one a running package offers, or the only one of the
    /// running package of that name.
    fn used(&self, name: &str) -> Option<String> {
        let up = self.up();
        if up.iter().any(|package| package == name) {
            return match self.offered(name).as_slice() {
                [only] => Some(only.clone()),
                _ => None,
            };
        }
        let mut offered = up.iter().flat_map(|package| self.offered(package));
        offered.find(|tool| tool == name)
    }

    /// What a `<plugin>__use` that stands for no call is answered with.
    pub(super) fn cannot_use(&self) -> String {
        let running: Vec<String> = self
            .up()
            .into_iter()
            .flat_map(|package| self.offered(&package))
            .map(|tool| usage(&self.tools, &tool))
            .collect();
        if running.is_empty() {
            format!(
                "no package is running that offers a tool: `{}__list` says how each stands",
                self.name
            )
        } else {
            format!(
                "give `tool`, a tool of a package that is running, and `input`, an object with \
                 all that it takes. There is: {}",
                running.join("; or ")
            )
        }
    }

    /// Why `name` cannot name a package to load or to write, where it is a plugin's tool: the
    /// model has it already. A bare name is left alone: a package may be called `find`.
    pub(super) fn is_a_tool(&self, name: &str) -> Result<(), String> {
        if !name.contains("__") || self.tools.get(name).is_none() {
            return Ok(());
        }
        let how = if self.used(name).is_some() {
            format!(
                "call `{}__use` with {}",
                self.name,
                usage(&self.tools, name)
            )
        } else {
            "call it itself".to_owned()
        };
        Err(format!(
            "`{name}` is a tool, not a package, and you have it: {how}"
        ))
    }
}

/// What the tool `name` takes, as its schema; null where there is no such tool.
fn schema(tools: &Tools, name: &str) -> Value {
    let schema = tools.get(name).map(|tool| tool.spec().input_schema);
    schema
        .and_then(|schema| serde_json::from_str(&schema).ok())
        .unwrap_or(Value::Null)
}

/// What a `<plugin>__use` of the tool `name` is handed:
/// `{"tool": "seal__run", "input": {"text": string}}`.
fn usage(tools: &Tools, name: &str) -> String {
    let schema = schema(tools, name);
    let takes: Vec<String> = schema
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(parameter, about)| {
            let kind = about.get("type").and_then(Value::as_str).unwrap_or("any");
            format!("\"{parameter}\": {kind}")
        })
        .collect();
    format!(
        "{{\"tool\": \"{name}\", \"input\": {{{}}}}}",
        takes.join(", ")
    )
}

/// The lines of `script` about the one `reason` names (`line 7: …`), with their numbers. A
/// small model handed a path and a line goes looking for a file it was told the place of.
fn place(script: &str, reason: &str) -> Option<String> {
    let (_, after) = reason.split_once("line ")?;
    let (line, _) = after.split_once(':')?;
    let line: usize = line.parse().ok()?;
    let shown = line.saturating_sub(3).max(1)..=line.saturating_add(1);
    let lines: Vec<String> = script
        .lines()
        .enumerate()
        .map(|(before, text)| (before.saturating_add(1), text))
        .filter(|(at, _)| shown.contains(at))
        .map(|(at, text)| format!("{at}: {text}"))
        .collect();
    (!lines.is_empty()).then(|| format!(" It says, at that line:\n{}", lines.join("\n")))
}
