//! What a plugin gives the person to type: chat commands offered through a service.
//!
//! **A prototype, promised to nobody**: one answer to H21 in `docs/open-questions.md`, with
//! what it found in `docs/prototypes.md` (X47). The switch `chat_commands` of an agent file's
//! `[experimental]` table turns it on.
//!
//! No new kind of thing plugins contribute. A plugin provides the service
//! `chat-commands/<plugin>` ([`SERVICE`]), named after itself (an add-on provides
//! `chat-commands`, and its add-on host names it), with two methods:
//!
//! | Method | Payload | Answer |
//! | --- | --- | --- |
//! | `list` | `{}` | `[{"name", "args"?, "does"}]`: what it offers, `args` saying what follows the name |
//! | `call` | `{"name", "rest", "session"}` | `{"show": "…"}`, text for the person, or `{"say": "…"}`, a message said to the agent as theirs |
//!
//! * **The person is the caller.** The service is called as [`CALLER`], a name no plugin can
//!   have, so a plugin that guards something can tell the person from another plugin that
//!   holds a grant for its service.
//! * **No name is taken from another.** The front end's own commands come first. A name one
//!   plugin offers is typed as `/<name>`; one that two offer, or that the front end has, is
//!   typed as `/<plugin>/<name>`, which always works.
//! * **What was typed is recorded as the person's** ([`TYPED`]), with the plugin that answered
//!   and what came of it, before a message it gave is said. The text shown is not recorded,
//!   as no service's answer is.
//! * **What does not last is said to be over.** A plugin that keeps what the person set in its
//!   memory alone adds `"lapses": "…"` to the text it shows: what they are to be told if it
//!   starts again and has lost it. The front end keeps that, and tells it then ([`Lapses`]).
//! * **No gate is asked**, since the person is the one a gate would ask. What the plugin does
//!   in answer it does with its own grants, and a run its message begins is gated as any run.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use corduroy_harness::core::call::Stop;
use corduroy_harness::core::{
    CallError, Draft, Event, ListenerId, Pattern, Services, SessionId, Source,
};
use corduroy_harness::{Harness, HarnessError};
use serde::Deserialize;
use serde_json::{Value, json};

/// What the name of a service that offers chat commands begins with: the plugin's own name
/// follows.
pub const SERVICE: &str = "chat-commands/";

/// Who the service is called as: the person, whose name no plugin can have.
pub const CALLER: &str = "user";

/// The topic recording a chat command of a plugin's that the person typed.
///
/// `{"plugin", "command", "rest", "came"}`, where `came` is `shown`, `said` or `failed`, with
/// `error` for the last. Its source is the person.
pub const TYPED: &str = "session/typed";

/// How long a plugin has to answer, before the person is given the prompt back.
pub const WAIT: Duration = Duration::from_secs(60);

/// A chat command a plugin offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The plugin that offers it.
    pub plugin: String,
    /// Its name, without the `/`.
    pub name: String,
    /// What follows the name, such as `<file>`, if anything does.
    pub args: Option<String>,
    /// What it does, in a line.
    pub does: String,
}

/// A command as its plugin lists it.
#[derive(Deserialize)]
struct Listed {
    name: String,
    #[serde(default)]
    args: Option<String>,
    does: String,
}

/// What a plugin answers a `call` with.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Answer {
    Show {
        show: String,
        #[serde(default)]
        lapses: Option<String>,
    },
    Say {
        say: String,
    },
}

/// What came of a chat command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Came {
    /// Text to show the person.
    Shown {
        /// The text.
        text: String,
        /// What to tell them if the plugin starts again, where something they set holds only
        /// until then ([`Lapses`]).
        lapses: Option<String>,
    },
    /// A message to say to the agent as the person's.
    Said(String),
}

/// Why what was typed is no command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoSuch {
    /// Nothing offers it.
    Unknown,
    /// Several plugins offer it: the names to type instead.
    Several(Vec<String>),
}

/// Whether `name` can be typed as a command: lowercase letters, digits, `-` and `_`,
/// beginning with a letter or a digit.
fn is_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_lowercase() || first.is_ascii_digit())
        && name.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || "-_".contains(character)
        })
}

/// The chat commands the plugins of an agent offer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offered {
    commands: Vec<Command>,
    unread: Vec<(String, String)>,
    /// The front end's own commands, which no plugin's takes the place of.
    own: Vec<String>,
}

impl Offered {
    /// Ask every plugin that offers commands which they are. `own` are the names of the front
    /// end's own, without the `/`.
    ///
    /// A plugin that cannot say, or lists something that cannot be typed, offers nothing and
    /// is in [`unread`](Self::unread).
    #[must_use]
    pub fn ask(services: &Services, own: &[&str]) -> Self {
        let mut offered = Self {
            own: own.iter().map(|&name| name.to_owned()).collect(),
            ..Self::default()
        };
        for service in services.names() {
            let Some(plugin) = service.strip_prefix(SERVICE) else {
                continue;
            };
            match listed(services, &service) {
                Ok(commands) => {
                    let commands = commands.into_iter().map(|listed| Command {
                        plugin: plugin.to_owned(),
                        name: listed.name,
                        args: listed.args,
                        does: listed.does,
                    });
                    offered.commands.extend(commands);
                }
                Err(error) => offered.unread.push((plugin.to_owned(), error)),
            }
        }
        offered
    }

    /// The commands, by plugin and in each one's order.
    #[must_use]
    pub fn commands(&self) -> &[Command] {
        &self.commands
    }

    /// The plugins whose commands could not be read, each with why.
    #[must_use]
    pub fn unread(&self) -> &[(String, String)] {
        &self.unread
    }

    /// What is typed for `command`, without the `/`: its name, or the plugin's and its where
    /// the name alone is the front end's or several plugins'.
    #[must_use]
    pub fn typed_as(&self, command: &Command) -> String {
        let alone = !self.own.contains(&command.name)
            && self
                .commands
                .iter()
                .filter(|other| other.name == command.name)
                .count()
                == 1;
        if alone {
            command.name.clone()
        } else {
            format!("{}/{}", command.plugin, command.name)
        }
    }

    /// The command `typed`, without the `/`, stands for.
    ///
    /// # Errors
    ///
    /// Returns [`NoSuch`] if nothing offers it, or if several plugins do.
    pub fn find(&self, typed: &str) -> Result<&Command, NoSuch> {
        let found: Vec<&Command> = match typed.rsplit_once('/') {
            Some((plugin, name)) => self
                .commands
                .iter()
                .filter(|command| command.plugin == plugin && command.name == name)
                .collect(),
            None => self
                .commands
                .iter()
                .filter(|command| command.name == typed)
                .collect(),
        };
        match *found {
            [] => Err(NoSuch::Unknown),
            [command] => Ok(command),
            _ => Err(NoSuch::Several(
                found.iter().map(|command| self.typed_as(command)).collect(),
            )),
        }
    }
}

impl fmt::Display for Offered {
    /// A line for each command, and one for each plugin whose commands could not be read.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let commands = self.commands.iter().map(|command| {
            let args = command
                .args
                .as_ref()
                .map_or_else(String::new, |args| format!(" {args}"));
            let typed = self.typed_as(command);
            format!("/{typed}{args}  {} ({})", command.does, command.plugin)
        });
        let unread = self.unread.iter().map(|(plugin, error)| {
            format!("! the commands of {plugin} could not be read: {error}")
        });
        let lines: Vec<String> = commands.chain(unread).collect();
        f.write_str(&lines.join("\n"))
    }
}

/// What the service `service` lists.
fn listed(services: &Services, service: &str) -> Result<Vec<Listed>, String> {
    let answer = services
        .call(CALLER, service, "list", "{}")
        .map_err(|error| error.to_string())?;
    let listed: Vec<Listed> = serde_json::from_str(&answer).map_err(|error| error.to_string())?;
    let mut seen = BTreeSet::new();
    for command in &listed {
        if !is_name(&command.name) {
            return Err(format!("`{}` cannot be a command's name", command.name));
        }
        if !seen.insert(command.name.as_str()) {
            return Err(format!("`{}` is listed twice", command.name));
        }
    }
    Ok(listed)
}

/// Ask every plugin of `harness` what it offers ([`Offered::ask`]), away from the executor's
/// threads: a plugin may take its time. `None` if none answered within [`WAIT`].
pub async fn offered(harness: &Harness, own: &'static [&'static str]) -> Option<Offered> {
    let services = Arc::clone(harness.services());
    let asked = tokio::task::spawn_blocking(move || Offered::ask(&services, own));
    tokio::time::timeout(WAIT, asked).await.ok()?.ok()
}

/// Have `command` done for the person, who typed `rest` after it in `session`, and record it.
///
/// Its plugin is given up on when `until` ends or after [`WAIT`]: it is told to stop
/// ([`stopping`](corduroy_harness::core::call::stopping)), and what it answers later goes
/// nowhere. The inner result is what came of it, or why it failed, to be told to the person.
///
/// # Errors
///
/// Returns [`HarnessError`] if `session` is not there or what was typed could not be recorded.
pub async fn typed(
    harness: &Harness,
    session: &SessionId,
    (command, rest): (&Command, &str),
    until: impl Future<Output = ()>,
) -> Result<Result<Came, String>, HarnessError> {
    let stop = Stop::new();
    let serve = harness.journal(session)?.serve().stopped_by(stop.clone());
    let services = Arc::clone(harness.services());
    let service = format!("{SERVICE}{}", command.plugin);
    let payload = json!({
        "name": command.name,
        "rest": rest,
        "session": session.as_str(),
    })
    .to_string();
    let asked = tokio::task::spawn_blocking(move || {
        serve
            .run(|| services.call(CALLER, &service, "call", &payload))
            .0
    });
    let came = tokio::select! {
        answered = asked => answered
            .map_err(|error| error.to_string())
            .and_then(|answer| answer.map_err(refused))
            .and_then(|answer| came_of(&answer)),
        () = until => Err("stopped waiting for it".to_owned()),
        () = tokio::time::sleep(WAIT) => {
            Err(format!("no answer in {} seconds", WAIT.as_secs()))
        }
    };
    stop.ask();

    let mut said = json!({
        "plugin": command.plugin,
        "command": command.name,
        "rest": rest,
        "came": match &came {
            Ok(Came::Shown { .. }) => "shown",
            Ok(Came::Said(_)) => "said",
            Err(_) => "failed",
        },
    });
    if let (Err(error), Some(fields)) = (&came, said.as_object_mut()) {
        fields.insert("error".to_owned(), json!(error));
    }
    harness.events().emit(
        Draft::new(Source::User, TYPED)
            .payload(said.to_string())
            .session(session.clone()),
    )?;
    Ok(came)
}

/// What the person set that holds only until its plugin starts again, by plugin, each with
/// what to tell them when it does.
///
/// A plugin starts again after a trap, and when its entry or its code is read again. It is
/// told of a trap at once, before the plugin is asked for anything more.
#[derive(Debug)]
pub struct Lapses {
    held: Arc<Mutex<BTreeMap<String, String>>>,
    listener: ListenerId,
}

impl Lapses {
    /// Listen to the plugins of `harness`, and `tell` the person, with the plugin's name and
    /// its words, once for each time something they set is lost.
    ///
    /// `tell` is called where the event is committed, so it records nothing.
    pub fn listen(harness: &Harness, tell: impl Fn(&str, &str) + Send + Sync + 'static) -> Self {
        let held = Arc::new(Mutex::new(BTreeMap::<String, String>::new()));
        let kept = Arc::clone(&held);
        let listener = harness.events().subscribe(Pattern::any(), move |event| {
            let Some(plugin) = started_again(event) else {
                return;
            };
            let lost = kept
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&plugin);
            if let Some(lapses) = lost {
                tell(&plugin, &lapses);
            }
        });
        Self { held, listener }
    }

    /// Keep what the last text `plugin` showed says would be lost, in place of what it said
    /// before: `None` where nothing would be.
    pub fn keep(&self, plugin: &str, lapses: Option<String>) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        match lapses {
            Some(lapses) => held.insert(plugin.to_owned(), lapses),
            None => held.remove(plugin),
        };
    }

    /// Stop listening.
    pub fn close(self, harness: &Harness) {
        harness.events().unsubscribe(self.listener);
    }
}

/// The plugin `event` says has lost what was in its memory, if it says so of one.
fn started_again(event: &Event) -> Option<String> {
    let named = match &*event.topic {
        "add-on/trapped" => "add-on",
        "plugin/activated" => "plugin",
        _ => return None,
    };
    if event.source != Source::Harness {
        return None;
    }
    let payload: Value = serde_json::from_str(&event.payload).ok()?;
    Some(payload.get(named)?.as_str()?.to_owned())
}

/// Why a plugin did not do a command, as the person is told it: in the plugin's words where
/// it gave any.
fn refused(error: CallError) -> String {
    match error {
        CallError::InvalidInput(why) | CallError::Failed(why) | CallError::Denied(why) => why,
        unknown @ CallError::Unknown(_) => unknown.to_string(),
    }
}

/// What `answer`, a plugin's to a `call`, comes to.
fn came_of(answer: &str) -> Result<Came, String> {
    match serde_json::from_str(answer) {
        Ok(Answer::Show { show, lapses }) => Ok(Came::Shown { text: show, lapses }),
        Ok(Answer::Say { say }) if say.trim().is_empty() => {
            Err("it gave an empty message to say".to_owned())
        }
        Ok(Answer::Say { say }) => Ok(Came::Said(say)),
        Err(error) => Err(format!(
            "its answer is neither text to show nor a message to say: {error}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use corduroy_harness::core::Service;

    use super::*;

    /// A registry in which each plugin of `plugins` lists what is beside it.
    fn services(plugins: &[(&str, &'static str)]) -> Services {
        let services = Services::new();
        for &(plugin, list) in plugins {
            let service: Arc<dyn Service> = Arc::new(move |caller: &str, method: &str, _: &str| {
                assert_eq!((caller, method), ("user", "list"));
                Ok::<_, CallError>(list.to_owned())
            });
            services
                .insert(format!("{SERVICE}{plugin}"), service)
                .unwrap();
        }
        services
    }

    #[test]
    fn a_name_is_typed_alone_only_where_it_is_one_plugins_and_not_the_front_ends() {
        let services = services(&[
            (
                "a",
                r#"[{"name": "tidy", "does": "tidies"}, {"name": "help", "does": "helps"}]"#,
            ),
            (
                "b",
                r#"[{"name": "tidy", "does": "tidies"}, {"name": "go", "args": "WHERE", "does": "goes"}]"#,
            ),
        ]);
        let offered = Offered::ask(&services, &["help"]);

        assert_eq!(
            offered.to_string(),
            "/a/tidy  tidies (a)\n/a/help  helps (a)\n/b/tidy  tidies (b)\n/go WHERE  goes (b)"
        );
        assert_eq!(offered.find("go").unwrap().plugin, "b");
        assert_eq!(offered.find("b/go").unwrap().plugin, "b");
        assert_eq!(offered.find("a/help").unwrap().name, "help");
        assert_eq!(
            offered.find("tidy"),
            Err(NoSuch::Several(vec!["a/tidy".into(), "b/tidy".into()]))
        );
        assert_eq!(offered.find("a/go"), Err(NoSuch::Unknown));
        assert_eq!(offered.find("usr/bin/env"), Err(NoSuch::Unknown));
    }

    #[test]
    fn a_plugin_that_lists_what_cannot_be_typed_offers_nothing_and_says_why() {
        let services = services(&[
            ("words", "not json"),
            ("spaced", r#"[{"name": "two words", "does": "x"}]"#),
            (
                "twice",
                r#"[{"name": "x", "does": "x"}, {"name": "x", "does": "y"}]"#,
            ),
            ("well", r#"[{"name": "x", "does": "x"}]"#),
        ]);
        let offered = Offered::ask(&services, &[]);

        assert_eq!(offered.commands().len(), 1);
        let unread: Vec<&str> = offered
            .unread()
            .iter()
            .map(|(plugin, _)| plugin.as_str())
            .collect();
        assert_eq!(unread, ["spaced", "twice", "words"]);
        assert!(offered.to_string().contains("`two words` cannot be"));
    }

    #[test]
    fn an_answer_is_text_to_show_or_a_message_to_say() {
        assert_eq!(
            came_of(r#"{"show": "done"}"#),
            Ok(Came::Shown {
                text: "done".into(),
                lapses: None
            })
        );
        assert_eq!(
            came_of(r#"{"show": "shut", "lapses": "it is open"}"#),
            Ok(Came::Shown {
                text: "shut".into(),
                lapses: Some("it is open".into())
            })
        );
        assert_eq!(came_of(r#"{"say": "go"}"#), Ok(Came::Said("go".into())));
        for wrong in [
            r#"{"say": " "}"#,
            r#"{"say": "go", "show": "x"}"#,
            r#"{"say": "go", "lapses": "x"}"#,
            r#"{"do": "x"}"#,
            "{}",
            "done",
        ] {
            assert!(came_of(wrong).is_err(), "{wrong}");
        }
    }
}
