//! What a person does about a secret besides naming it: put its value in, and see how it
//! stands.
//!
//! A secret read from the environment is set wherever the person sets their variables. One
//! kept in the system's keyring has to be put there, by the person, with a command that
//! does not show it: a [`Keep`] is how the command does that for one kind of secret.
//! Whatever its kind, a secret can say how it stands without giving its value away (the
//! variable is set, the item is there, somebody is signed in), which is what the command
//! lists. The [`Standard`] holds both by kind, so a command of one's own can bring others.
//!
//! [`Standard`]: crate::Standard

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use corduroy_keyring::{Keyring, hosts_item};

use crate::extension::{Asked, chatgpt_in, env_variable, keyring_item, not_an_address};

/// How a person puts in, and takes out, the value of one kind of secret.
pub trait Keep: Send + Sync {
    /// Keep `value` as the value of the entry `asked`. Returns where it is kept now, as a
    /// person would call the place.
    ///
    /// # Errors
    ///
    /// Says why it is not kept, without the value.
    fn put(&self, asked: &Asked<'_>, value: &str) -> Result<String, String>;

    /// Forget the value of the entry `asked`. Returns whether there was one.
    ///
    /// # Errors
    ///
    /// Says why it is still there.
    fn remove(&self, asked: &Asked<'_>) -> Result<bool, String>;

    /// Keep `hosts` beside the value of the entry `asked`, as the host names it may be sent to:
    /// each a host name or a pattern over them, as an `http` grant's are. None at all means
    /// the value goes nowhere.
    ///
    /// A prototype of where a secret's host names are said when they are not in the agent file
    /// (B9 in `docs/open-questions.md`). A kind that keeps none says so, which is the
    /// default.
    ///
    /// # Errors
    ///
    /// Says why they are not kept.
    fn bind(&self, asked: &Asked<'_>, hosts: &[String]) -> Result<(), String> {
        Err(format!(
            "`{}` is of a kind that keeps no host names beside its value ({} named)",
            asked.name,
            hosts.len()
        ))
    }
}

/// Keeping the value of a `[secrets.<name>]` entry of the kind
/// [`KEYRING_SECRET`](crate::KEYRING_SECRET) in a keyring.
#[derive(Clone)]
pub struct InKeyring {
    keyring: Arc<dyn Keyring>,
}

impl std::fmt::Debug for InKeyring {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InKeyring")
            .field("keyring", &self.keyring.name())
            .finish()
    }
}

impl InKeyring {
    /// Keeping in `keyring`.
    #[must_use]
    pub const fn new(keyring: Arc<dyn Keyring>) -> Self {
        Self { keyring }
    }
}

impl Keep for InKeyring {
    fn put(&self, asked: &Asked<'_>, value: &str) -> Result<String, String> {
        self.keyring.set(keyring_item(asked)?, value)?;
        Ok(self.keyring.name())
    }

    fn remove(&self, asked: &Asked<'_>) -> Result<bool, String> {
        let item = keyring_item(asked)?;
        // The host names go with the value they were said for.
        self.keyring.remove(&hosts_item(item))?;
        self.keyring.remove(item)
    }

    fn bind(&self, asked: &Asked<'_>, hosts: &[String]) -> Result<(), String> {
        if let Some(why) = hosts.iter().find_map(|host| not_an_address(host)) {
            return Err(format!("`--hosts` names {why}"));
        }
        self.keyring
            .set(&hosts_item(keyring_item(asked)?), &hosts.join("\n"))
    }
}

/// How a secret stands: what there is to say when its value can be had, or why it cannot
/// and what the person can do. Neither holds the value.
pub type State = Result<String, String>;

/// Says how the secret of one entry stands.
pub type Stand = dyn Fn(&Asked<'_>) -> State + Send + Sync;

/// How a secret read from the environment stands: whether its variable is set.
///
/// # Errors
///
/// As a [`State`]: the variable is not set, or the entry is wrong.
pub fn env_state(asked: &Asked<'_>) -> State {
    let variable = env_variable(asked)?;
    match std::env::var_os(variable) {
        Some(value) if !value.is_empty() => Ok(format!("${variable} is set")),
        Some(_) => Err(format!("${variable} is empty")),
        None => Err(format!("${variable} is not set")),
    }
}

/// How a secret kept in `keyring` stands: whether its item is there.
///
/// # Errors
///
/// As a [`State`]: nothing is kept, or the keyring cannot be reached.
pub fn keyring_state(asked: &Asked<'_>, keyring: &dyn Keyring) -> State {
    let item = keyring_item(asked)?;
    match keyring.get(item)? {
        Some(_) => Ok(format!(
            "in {}, {}",
            keyring.name(),
            going(keyring.get(&hosts_item(item))?.as_deref())
        )),
        None => Err(format!(
            "{} holds nothing as `{item}`: put the value there with `corduroy secrets set {}`",
            keyring.name(),
            asked.name
        )),
    }
}

/// Where a value kept in a keyring may be sent, as the lines kept beside it say.
fn going(hosts: Option<&str>) -> String {
    let Some(hosts) = hosts else {
        return "sent wherever an agent file sends it (no host names were said with `--hosts`)"
            .to_owned();
    };
    let hosts: Vec<&str> = hosts.lines().filter(|line| !line.is_empty()).collect();
    if hosts.is_empty() {
        "sent nowhere (it lists no host name)".to_owned()
    } else {
        format!("sent only to {}", hosts.join(", "))
    }
}

/// How a `ChatGPT` sign-in stands: who is signed in, where it is kept and how long its
/// token is good for.
///
/// Nothing is asked of `OpenAI`. A sign-in still in the file it was kept in before the
/// keyring was where one goes is said to be there, with what moves it.
///
/// # Errors
///
/// As a [`State`]: nobody is signed in, the plan may not be used, or what is kept cannot
/// be read.
pub fn chatgpt_state(asked: &Asked<'_>, keyring: &Arc<dyn Keyring>) -> State {
    let chatgpt = chatgpt_in(asked, keyring)?;
    let store = chatgpt.store();
    let Some(record) = store.load()? else {
        // Looked for only where a file is not what this entry reads.
        let left = store.file().is_file() && store.place() != store.file().display().to_string();
        return Err(if left {
            format!(
                "the sign-in is still in {}, and this entry keeps it in {}: `corduroy login {}` \
                 moves it, without the browser",
                store.file().display(),
                store.place(),
                asked.name
            )
        } else {
            format!(
                "nobody is signed in to ChatGPT (looked in {}): run `corduroy login {}`",
                store.place(),
                asked.name
            )
        });
    };
    let who = record
        .email
        .as_deref()
        .unwrap_or("an account without an email");
    if !record.plan() {
        return Err(format!(
            "signed in as {who}, without the use of the plan: run `corduroy login {}` and \
             allow it",
            asked.name
        ));
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let token = match record.expires_at().checked_sub(now) {
        Some(left) if left > 0 => format!("its token is good for {} more minutes", left / 60),
        _ => "its token has run out and is renewed at the next request".to_owned(),
    };
    Ok(format!(
        "signed in as {who}, kept in {}; {token}",
        store.place()
    ))
}

#[cfg(test)]
mod tests {
    use corduroy_keyring::{Memory, Missing};
    use serde_json::{Value, json};

    use super::*;
    use crate::places::Places;

    fn asked<'a>(name: &'a str, config: &'a Value, places: &'a Places) -> Asked<'a> {
        Asked {
            name,
            config,
            places,
        }
    }

    #[test]
    fn a_secret_from_the_environment_names_its_hosts_in_the_agent_file() {
        use corduroy_backends::{SECRETS, Secrets};
        use corduroy_harness::core::App;

        use crate::extension::{ENV_SECRET, Extensions, hosts_said};

        let places = Places::new("/work".into(), None);
        let named = json!({"env": "CORDUROY_TEST_UNSET", "hosts": ["api.example.com", "*.eu", "own.org:8443"]});
        let entry = asked("key", &named, &places);

        let hosts = hosts_said(&entry).unwrap().unwrap();
        assert!(hosts.permits_host("api.example.com") && hosts.permits_host("x.eu"));
        assert!(!hosts.permits_host("example.com"));
        // Saying nothing is not naming none, and what is no host name is refused.
        let unsaid = json!({"env": "X"});
        assert_eq!(hosts_said(&asked("key", &unsaid, &places)), Ok(None));
        let none = json!({"env": "X", "hosts": []});
        assert!(
            hosts_said(&asked("key", &none, &places))
                .unwrap()
                .unwrap()
                .is_empty()
        );
        for bad in [
            json!(["https://a.example"]),
            json!(["a.example:443/x"]),
            json!(["a.example:0"]),
            json!("a"),
        ] {
            let config = json!({"env": "X", "hosts": bad});
            assert!(
                hosts_said(&asked("key", &config, &places)).is_err(),
                "{config}"
            );
        }

        // The secret the kind builds is held to them.
        let mut app = App::new();
        let secrets = Arc::new(Secrets::new());
        app.provide(SECRETS, Arc::clone(&secrets)).unwrap();
        let built = Extensions::builtin()
            .build(ENV_SECRET, &entry)
            .unwrap()
            .unwrap();
        app.plugin(built);
        for (url, goes) in [
            ("https://api.example.com", true),
            ("https://elsewhere.example", false),
            ("http://api.example.com", false),
            ("https://own.org:8443", true),
            ("https://own.org", false),
        ] {
            assert_eq!(secrets.may_go("key", url).is_ok(), goes, "{url}");
        }
    }

    #[test]
    fn a_value_is_put_in_the_keyring_seen_there_and_taken_out() {
        let places = Places::new("/work".into(), None);
        let none = json!({});
        let entry = asked("anthropic", &none, &places);
        let keyring = Arc::new(Memory::new());
        let keep = InKeyring::new(Arc::<Memory>::clone(&keyring));

        let missing = keyring_state(&entry, &*keyring).unwrap_err();
        assert_eq!(
            missing,
            "a keyring in memory holds nothing as `anthropic`: put the value there with \
             `corduroy secrets set anthropic`"
        );
        assert_eq!(keep.put(&entry, "sk-1").unwrap(), "a keyring in memory");
        assert_eq!(keyring.items(), ["anthropic"]);
        assert_eq!(
            keyring_state(&entry, &*keyring).unwrap(),
            "in a keyring in memory, sent wherever an agent file sends it (no host names were said \
             with `--hosts`)"
        );
        // The host names it may go to are kept beside it, and go when it does.
        keep.bind(&entry, &["api.anthropic.com".to_owned()])
            .unwrap();
        assert_eq!(keyring.items(), ["anthropic", "anthropic.hosts"]);
        assert_eq!(
            keyring_state(&entry, &*keyring).unwrap(),
            "in a keyring in memory, sent only to api.anthropic.com"
        );
        keep.bind(&entry, &[]).unwrap();
        assert_eq!(
            keyring_state(&entry, &*keyring).unwrap(),
            "in a keyring in memory, sent nowhere (it lists no host name)"
        );
        assert!(keep.bind(&entry, &["https://x".to_owned()]).is_err());
        assert!(keep.remove(&entry).unwrap());
        assert!(!keep.remove(&entry).unwrap());

        // The kind takes no setting, and a name that could be another kind's item is refused.
        let odd = json!({"item": "other"});
        assert!(keep.put(&asked("anthropic", &odd, &places), "v").is_err());
        let dotted = keep.put(&asked("chatgpt-sign-in.plan", &none, &places), "v");
        assert!(dotted.unwrap_err().contains("only letters, digits"));
        assert_eq!(keyring.items(), Vec::<String>::new());
    }

    #[test]
    fn a_machine_without_a_keyring_keeps_nothing_and_says_so() {
        let places = Places::new("/work".into(), None);
        let none = json!({});
        let entry = asked("anthropic", &none, &places);
        let missing = Missing::new("nobody is logged in");
        let said = "this machine has no keyring (nobody is logged in)";
        assert_eq!(keyring_state(&entry, &missing).unwrap_err(), said);
        let keep = InKeyring::new(Arc::new(missing));
        assert_eq!(keep.put(&entry, "sk-1").unwrap_err(), said);
    }

    #[test]
    fn a_secret_from_the_environment_says_whether_its_variable_is_set() {
        let places = Places::new("/work".into(), None);
        let path = json!({"env": "PATH"});
        assert_eq!(
            env_state(&asked("p", &path, &places)).unwrap(),
            "$PATH is set"
        );
        let unset = json!({"env": "CORDUROY_NEVER_SET"});
        assert_eq!(
            env_state(&asked("p", &unset, &places)).unwrap_err(),
            "$CORDUROY_NEVER_SET is not set"
        );
        assert!(env_state(&asked("p", &json!({}), &places)).is_err());
    }
}
