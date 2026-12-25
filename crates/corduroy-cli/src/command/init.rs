//! `corduroy init`: write the default agent file, saying where its keys come from.

use std::path::Path;
use std::process::ExitCode;

use corduroy_std::{OLD_KEYRING, Standard};

use super::Done;
use crate::agent::{AGENT_FILE, KeyFrom, Keys, Served, Starter, Vendor};
use crate::terminal::{Out, say};

/// What the words after `init` ask for: whose model, and where the keys come from. Either
/// may be left to the command. Or a model the command is told of, and does not know
/// (`told`, a prototype).
#[derive(Debug, Default, PartialEq, Eq)]
struct Wanted {
    vendor: Option<Vendor>,
    keys: Option<Keys>,
    told: Told,
}

/// What `init` is told of a model served somewhere: the options `--url`, `--model`,
/// `--context`, `--kind`, `--key-env` and `--key`. A prototype (H18 in `docs/open-questions.md`).
#[derive(Debug, Default, PartialEq, Eq)]
struct Told {
    url: Option<String>,
    model: Option<String>,
    context: Option<u64>,
    kind: Option<String>,
    key: Option<KeyFrom>,
}

impl Told {
    /// Take in the option `word` with what follows it, if it is one of these.
    fn take(&mut self, word: &str, value: Option<&str>) -> Result<bool, String> {
        let said = || {
            value
                .map(str::to_owned)
                .ok_or_else(|| format!("{word} needs a value"))
        };
        match word {
            "--url" => self.url = Some(said()?),
            "--model" => self.model = Some(said()?),
            "--context" => {
                let tokens = said()?.parse().ok().filter(|tokens| *tokens > 0);
                let tokens = tokens.ok_or("--context takes a number of tokens, such as 32768")?;
                self.context = Some(tokens);
            }
            "--kind" => self.kind = Some(said()?),
            "--key-env" => self.key = Some(KeyFrom::Environment(said()?)),
            "--key" if value == Some("keyring") => self.key = Some(KeyFrom::Keyring),
            "--key" if value == Some(OLD_KEYRING) => return Err(old_word("--key")),
            "--key" => {
                return Err("--key takes `keyring`: `--key-env VAR` names a variable".into());
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The model told of, if one was: it takes an address and a name, and the kind is
    /// that of whatever speaks `OpenAI`'s chat completions unless another is said.
    fn served(self, vendor: Option<Vendor>) -> Result<Option<Served>, String> {
        let Self {
            url,
            model,
            context,
            kind,
            key,
        } = self;
        let more = context.is_some() || kind.is_some() || key.is_some();
        let any = url.is_some() || model.is_some() || more;
        match (url, model) {
            _ if !any => Ok(None),
            (Some(_), Some(_)) if vendor.is_some() => Err(
                "a vendor is an agent init knows, and --url and --model one it is told: \
                 give one or the other"
                    .to_owned(),
            ),
            (Some(url), Some(model)) => {
                let kind = kind.unwrap_or_else(|| "openai-compatible".to_owned());
                let served = Served {
                    kind,
                    url,
                    model,
                    context,
                    key,
                };
                served.check().map(|()| Some(served))
            }
            _ => Err(
                "a model init is told of takes --url (where it is served) and --model (its \
                 name there); --context, --kind and --key-env or --key say what else is known \
                 of it"
                    .to_owned(),
            ),
        }
    }
}

/// What `init` says to an option given the keyring's old word.
fn old_word(option: &str) -> String {
    format!("`{option} {OLD_KEYRING}` is the old word: write `{option} keyring`")
}

fn asked(words: &[&str]) -> Result<Wanted, String> {
    let (mut vendor, mut keys, mut told) = (None, None, Told::default());
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if *word == "--secrets" {
            keys = Some(match words.next() {
                Some(&"keyring") => Keys::Keyring,
                Some(&"env") => Keys::Environment,
                Some(&OLD_KEYRING) => return Err(old_word("--secrets")),
                _ => return Err("--secrets takes `keyring` or `env`".to_owned()),
            });
        } else if word.starts_with("--") {
            let value = words.clone().next().copied();
            if !told.take(word, value)? {
                return Err(format!("init has no option `{word}`"));
            }
            words.next();
        } else {
            vendor = Some(Vendor::named(word).ok_or_else(|| {
                format!(
                    "`{word}` is not something init writes an agent for: one of {}",
                    Vendor::WORDS.join(", ")
                )
            })?);
        }
    }
    Ok(Wanted { vendor, keys, told })
}

/// Write the agent for a model the command was told of, and say what is left to do: where
/// its key is put, if it has one, and the command that tries the agent for real.
fn init_told(served: &Served, path: &Path, standard: &Standard, out: &Out) -> Done {
    std::fs::write(path, served.text())?;
    say(
        out,
        &format!(
            "wrote {}: every model the agent asks is `{}` at {}",
            path.display(),
            served.model,
            served.url
        ),
    );
    if served.context.is_none() {
        say(
            out,
            "it does not say how much the model holds, so a long conversation can outgrow it \
             before it is summarised: fill in `context_tokens` there (--context N writes it)",
        );
    }
    let name = Served::SECRET;
    match &served.key {
        Some(KeyFrom::Environment(variable)) => {
            let set = std::env::var_os(variable).is_some_and(|value| !value.is_empty());
            let stands = if set { "set" } else { "not set" };
            say(
                out,
                &format!("the key `{name}` is read from ${variable}, which is {stands} here"),
            );
        }
        Some(KeyFrom::Keyring) => say(
            out,
            &format!(
                "put the key `{name}` in {}:  corduroy secrets set {name}",
                standard.keyring().name()
            ),
        ),
        None => {}
    }
    say(out, "then try it for real:  corduroy doctor");
    Ok(ExitCode::SUCCESS)
}

/// What the person does next about `vendor`'s key, kept as `keys` says.
fn next(vendor: Vendor, keys: Keys, standard: &Standard) -> Vec<String> {
    let (Some(name), variable) = (vendor.secret(), vendor.variable()) else {
        return Vec::new();
    };
    let here = |variable: &str| std::env::var_os(variable).is_some_and(|value| !value.is_empty());
    match (vendor, keys, variable) {
        (Vendor::ChatGpt, ..) => vec![format!(
            "sign in to your ChatGPT plan:  corduroy login {name}"
        )],
        (_, Keys::Keyring, variable) => {
            let mut lines = vec![format!(
                "put the key `{name}` in {}:  corduroy secrets set {name}",
                standard.keyring().name()
            )];
            if let Some(variable) = variable.filter(|variable| here(variable)) {
                let piped = if cfg!(windows) {
                    format!("echo $env:{variable} | corduroy secrets set {name}")
                } else {
                    format!("printenv {variable} | corduroy secrets set {name}")
                };
                lines.push(format!(
                    "  (${variable} is set here; this copies it:  {piped})"
                ));
            }
            lines
        }
        (_, _, Some(variable)) => vec![format!(
            "the key `{name}` is read from ${variable}, which is {} here",
            if here(variable) { "set" } else { "not set" }
        )],
        (_, _, None) => Vec::new(),
    }
}

/// Write the default agent file into `workspace`: for the vendor the words name (or the one
/// whose key the environment holds), with its keys in the keyring where this machine has
/// one and in the environment where it has none, unless `--secrets` says which.
pub(super) fn init(words: &[&str], workspace: &Path, standard: &Standard, out: &Out) -> Done {
    let path = workspace.join(AGENT_FILE);
    if path.exists() {
        return Err(format!("{} already exists", path.display()).into());
    }
    let Wanted { vendor, keys, told } = asked(words)?;
    if let Some(served) = told.served(vendor)? {
        return init_told(&served, &path, standard, out);
    }
    let reachable = standard.keyring().reachable();
    let (keys, why_not) = match (keys, reachable) {
        // Asked for and not there: nothing else is chosen in its place.
        (Some(Keys::Keyring), Err(why)) => {
            return Err(format!("{why}: `--secrets env` reads keys from the environment").into());
        }
        (Some(keys), _) => (keys, None),
        (None, Ok(())) => (Keys::Keyring, None),
        (None, Err(why)) => (Keys::Environment, Some(why)),
    };
    let starter = Starter::from_environment(vendor, keys);
    std::fs::write(&path, starter.text())?;
    let wrote = format!(
        "wrote {}: edit it to change what the agent can do",
        path.display()
    );
    say(out, &wrote);
    if let Some(why) = why_not.filter(|_| !starter.secrets().is_empty()) {
        // A sign-in is no variable: without a keyring it is kept in a file.
        let instead = if starter.vendor == Vendor::ChatGpt {
            "so the sign-in is kept in a file of your own"
        } else {
            "so its keys are read from the environment"
        };
        say(out, &format!("{why}, {instead}"));
    }
    for vendor in starter.secrets() {
        for line in next(vendor, starter.keys, standard) {
            say(out, &line);
        }
    }
    say(out, "then try it for real:  corduroy doctor");
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyrings_old_word_is_refused_with_the_new_one() {
        let said = asked(&["--secrets", "keychain"]).unwrap_err();
        assert!(said.contains("--secrets keyring"), "{said}");
        let said = asked(&["--url", "http://x", "--model", "m", "--key", "keychain"]).unwrap_err();
        assert!(said.contains("--key keyring"), "{said}");
    }

    #[test]
    fn the_words_after_init_say_whose_model_and_where_keys_come_from() {
        assert_eq!(asked(&[]), Ok(Wanted::default()));
        assert_eq!(
            asked(&["chatgpt", "--secrets", "keyring"]),
            Ok(Wanted {
                vendor: Some(Vendor::ChatGpt),
                keys: Some(Keys::Keyring),
                told: Told::default(),
            })
        );
        assert_eq!(
            asked(&["--secrets", "env", "openai"]),
            Ok(Wanted {
                vendor: Some(Vendor::OpenAi),
                keys: Some(Keys::Environment),
                told: Told::default(),
            })
        );
        assert!(
            asked(&["--secrets"])
                .unwrap_err()
                .contains("`keyring` or `env`")
        );
        assert!(asked(&["--secrets", "file"]).is_err());
        let unknown = asked(&["gemini"]).unwrap_err();
        assert!(
            unknown.contains("anthropic, openai, chatgpt, ollama"),
            "{unknown}"
        );
        assert!(asked(&["--frobnicate"]).unwrap_err().contains("no option"));
    }

    #[test]
    fn a_model_init_is_told_of_takes_an_address_and_a_name() {
        let told =
            |words: &[&str]| asked(words).and_then(|wanted| wanted.told.served(wanted.vendor));
        assert_eq!(told(&[]), Ok(None));
        let url = "http://127.0.0.1:8080/v1";
        let served = told(&["--url", url, "--model", "lfm3"]).unwrap().unwrap();
        assert_eq!(
            served,
            Served {
                kind: "openai-compatible".to_owned(),
                url: url.to_owned(),
                model: "lfm3".to_owned(),
                context: None,
                key: None,
            }
        );
        let sized = told(&["--url", url, "--model", "lfm3", "--context", "32768"]).unwrap();
        assert_eq!(sized.unwrap().context, Some(32768));
        for odd in ["0", "lots", "-1"] {
            let why = told(&["--url", url, "--model", "m", "--context", odd]).unwrap_err();
            assert!(why.contains("a number of tokens"), "{why}");
        }
        let kept = told(&[
            "--model",
            "m",
            "--url",
            url,
            "--kind",
            "anthropic-compatible",
            "--key-env",
            "KEY",
        ]);
        let kept = kept.unwrap().unwrap();
        assert_eq!(kept.kind, "anthropic-compatible");
        assert_eq!(kept.key, Some(KeyFrom::Environment("KEY".to_owned())));
        let kept = told(&["--url", url, "--model", "m", "--key", "keyring"]).unwrap();
        assert_eq!(kept.unwrap().key, Some(KeyFrom::Keyring));
        // Half of it, a vendor beside it, or a kind that is none, says what it takes.
        for (words, why) in [
            (&["--url", url][..], "takes --url"),
            (&["--model", "m"][..], "takes --url"),
            (
                &["ollama", "--url", url, "--model", "m"][..],
                "one or the other",
            ),
            (
                &["--url", url, "--model", "m", "--kind", "gemini"][..],
                "not a kind of provider",
            ),
            (&["--url", url, "--model"][..], "--model needs a value"),
            (
                &["--url", url, "--model", "m", "--key", "file"][..],
                "--key takes `keyring`",
            ),
        ] {
            let error = told(words).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }
}
