//! A package as it lies in its folder: the manifest, the code it names, and what it wants.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use corduroy_harness::core::{Pattern, capability};
use corduroy_harness::wasm::CAPABILITIES;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use corduroy_std::Places;

/// The names a manifest may have, in the order they are looked for.
///
/// Which one is kept is open (H7 in `docs/open-questions.md`: "try both in a folder before
/// choosing"), so both are read, and a folder that holds both is refused rather than read
/// one way.
pub const MANIFESTS: [&str; 2] = ["add-on.toml", "corduroy-add-on.toml"];

/// What a package wants of one capability: patterns reached, and patterns never reached
/// whatever the first say. As written, with `{workspace}`, `{data}` and `{home}` unfilled.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, Deserialize)]
pub(super) struct Want {
    /// Patterns reached.
    pub(super) allow: Vec<String>,
    /// Patterns never reached.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) deny: Vec<String>,
}

/// What a package wants, by capability.
pub(super) type Wants = BTreeMap<String, Want>;

/// One grant as a manifest writes it: as an `[[add-ons]]` entry of the agent file does.
#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    One(String),
    Many(Vec<String>),
    Scoped {
        allow: Vec<String>,
        #[serde(default)]
        deny: Vec<String>,
    },
}

impl From<Written> for Want {
    fn from(written: Written) -> Self {
        match written {
            Written::One(pattern) => Self {
                allow: vec![pattern],
                deny: Vec::new(),
            },
            Written::Many(allow) => Self {
                allow,
                deny: Vec::new(),
            },
            Written::Scoped { allow, deny } => Self { allow, deny },
        }
    }
}

/// The manifest's keys.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    script: Option<String>,
    #[serde(default)]
    component: Option<String>,
    #[serde(default)]
    config: Option<toml::Table>,
    #[serde(default)]
    wants: BTreeMap<String, Written>,
}

/// What a package runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Code {
    /// A script the script host runs, with its text.
    Script(String),
    /// A component of its own, at this path.
    Component(PathBuf),
}

/// A package read from its folder.
#[derive(Debug, Clone)]
pub(super) struct Package {
    /// Its name: the folder's.
    pub(super) name: String,
    /// The folder.
    pub(super) dir: PathBuf,
    /// The manifest's file name, one of [`MANIFESTS`].
    pub(super) manifest: &'static str,
    /// What it says it is for.
    pub(super) description: String,
    /// A label for people, which decides nothing.
    pub(super) version: Option<String>,
    /// What it runs.
    pub(super) code: Code,
    /// The file that holds it, as the manifest names it.
    pub(super) file: String,
    /// The configuration its code is handed, as JSON.
    pub(super) config: Value,
    /// What it wants.
    pub(super) wants: Wants,
    /// The SHA-256 of the manifest and the code together, in hex: what a load records.
    pub(super) hash: String,
}

/// Whether `name` may name a package: lowercase letters, digits and single `-`, starting
/// with a letter, as a plugin's name and the start of a tool's name can be.
fn plain(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !name.contains("--")
        && !name.ends_with('-')
        && name.len() <= 40
}

/// Refuse `name` where it cannot name a package.
pub(super) fn named(name: &str) -> Result<(), String> {
    if plain(name) {
        return Ok(());
    }
    Err(format!(
        "`{name}` cannot name a package: use lowercase letters, digits and single `-`, \
         starting with a letter, 40 at most"
    ))
}

/// The file `name` in `dir`, refused if it would leave the folder.
fn inside(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let relative = Path::new(name);
    let stays = relative
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)));
    if name.is_empty() || !stays {
        return Err(format!(
            "`{name}` is not a file in the package's folder: name one beside the manifest"
        ));
    }
    Ok(dir.join(relative))
}

/// A package's folder, read: its name, or what is wrong with it.
pub(super) type Found = (String, Result<Package, String>);

/// The manifest in `dir`: its file name and its text.
fn manifest_in(dir: &Path) -> Result<(&'static str, String), String> {
    let found: Vec<&'static str> = MANIFESTS
        .into_iter()
        .filter(|file| dir.join(file).is_file())
        .collect();
    let manifest = match found.as_slice() {
        [one] => *one,
        [] => {
            return Err(format!(
                "no manifest: write `{}` in the folder",
                MANIFESTS.first().copied().unwrap_or_default()
            ));
        }
        _ => {
            return Err(format!(
                "two manifests, `{}`: keep one",
                found.join("` and `")
            ));
        }
    };
    let text =
        fs::read_to_string(dir.join(manifest)).map_err(|error| format!("`{manifest}`: {error}"))?;
    Ok((manifest, text))
}

/// The code `written` names in `dir`, with its bytes.
fn code_in(dir: &Path, manifest: &str, written: &Manifest) -> Result<(Code, Vec<u8>), String> {
    match (&written.script, &written.component) {
        (Some(script), None) => {
            let path = inside(dir, script)?;
            let text = fs::read_to_string(&path)
                .map_err(|error| format!("`script = \"{script}\"`: {error}"))?;
            let bytes = text.clone().into_bytes();
            Ok((Code::Script(text), bytes))
        }
        (None, Some(component)) => {
            let path = inside(dir, component)?;
            let bytes = fs::read(&path)
                .map_err(|error| format!("`component = \"{component}\"`: {error}"))?;
            Ok((Code::Component(path), bytes))
        }
        (Some(_), Some(_)) => Err(format!(
            "`{manifest}` names both a `script` and a `component`: a package runs one"
        )),
        (None, None) => Err(format!(
            "`{manifest}` names no code: say `script = \"main.js\"` or `component = \
             \"<file>.wasm\"`"
        )),
    }
}

/// What `written` wants, each a capability there is.
fn wants_of(written: BTreeMap<String, Written>) -> Result<Wants, String> {
    let mut wants = Wants::new();
    for (capability, want) in written {
        if !CAPABILITIES.contains(&capability.as_str()) {
            return Err(format!(
                "`[wants] {capability}` is no capability; there are {}",
                CAPABILITIES.join(", ")
            ));
        }
        let want: Want = want.into();
        let odd = want
            .allow
            .iter()
            .chain(&want.deny)
            .find_map(|pattern| capability::flaw(&capability, &Pattern::new(pattern.as_str())));
        if let Some(why) = odd {
            return Err(format!("`[wants] {capability}` cannot be read: {why}"));
        }
        wants.insert(capability, want);
    }
    Ok(wants)
}

/// The SHA-256 of `parts` one after another, in hex.
fn hash_of(parts: &[&[u8]]) -> String {
    let mut digest = Sha256::new();
    for part in parts {
        digest.update(part);
    }
    digest
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            // Writing to a `String` cannot fail.
            write!(hex, "{byte:02x}").unwrap_or_default();
            hex
        })
}

/// Read the package in `dir`.
///
/// # Errors
///
/// Says what is wrong, in words a model that wrote it can act on.
pub(super) fn read(dir: &Path) -> Result<Package, String> {
    let name = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    named(&name)?;
    let (manifest, text) = manifest_in(dir)?;
    let written: Manifest =
        toml::from_str(&text).map_err(|error| format!("`{manifest}`: {error}"))?;
    if let Some(said) = written.name.as_deref().filter(|said| *said != name) {
        return Err(format!(
            "`{manifest}` says `name = \"{said}\"` and the folder is `{name}`: a package is \
             known by its folder, so name the two alike or leave `name` out"
        ));
    }
    let (code, bytes) = code_in(dir, manifest, &written)?;
    let config = written.config.map_or_else(
        || Value::Object(serde_json::Map::new()),
        |table| serde_json::to_value(table).unwrap_or(Value::Null),
    );
    Ok(Package {
        name,
        dir: dir.to_owned(),
        manifest,
        description: written.description,
        version: written.version,
        code,
        file: written.script.or(written.component).unwrap_or_default(),
        config,
        wants: wants_of(written.wants)?,
        hash: hash_of(&[text.as_bytes(), &bytes]),
    })
}

/// Every folder in `dir`, each read as a package or with what is wrong with it, by name.
pub(super) fn all(dir: &Path) -> Vec<Found> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<Found> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, read(&entry.path()))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// What of `wants` is not within `given`, each as a line a person reads: a capability not
/// given, a pattern no given pattern covers, an exception given that is no longer kept.
/// Empty when everything wanted was given.
///
/// One pattern covers another where every resource the second reaches the first is certain to
/// reach too ([`capability::covers`]). An exception the person allowed with (`deny`) has to be kept, or what was given
/// would grow.
#[must_use]
pub(super) fn beyond(wants: &Wants, given: &Wants, places: &Places) -> Vec<String> {
    let mut more = Vec::new();
    for (capability, want) in wants {
        let Some(had) = given.get(capability) else {
            let reach = if want.allow.is_empty() {
                "linked, reaching nothing".to_owned()
            } else {
                want.allow.join(", ")
            };
            more.push(format!("{capability}: {reach}"));
            continue;
        };
        let covers: Vec<Pattern> = had
            .allow
            .iter()
            .map(|pattern| Pattern::new(places.expand(pattern)))
            .collect();
        for pattern in &want.allow {
            let wanted = Pattern::new(places.expand(pattern));
            if !covers
                .iter()
                .any(|cover| capability::covers(capability, cover, &wanted))
            {
                more.push(format!("{capability}: {pattern}"));
            }
        }
        for kept in &had.deny {
            if !want.deny.contains(kept) {
                more.push(format!("{capability}: no longer except {kept}"));
            }
        }
    }
    more
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = corduroy_test_support::scratch("packages-manifest").join(name);
        fs::create_dir_all(&dir).unwrap();
        for (file, text) in files {
            fs::write(dir.join(file), text).unwrap();
        }
        dir
    }

    #[test]
    fn a_script_package_is_read_with_its_wants_under_either_name() {
        for manifest in MANIFESTS {
            let dir = folder(
                "shout",
                &[
                    (
                        manifest,
                        "description = \"Shouts.\"\nversion = \"0.1.0\"\nscript = \"main.js\"\n\
                         [config]\nloud = true\n[wants]\nlog = \"*\"\n\
                         fs-read = { allow = [\"{workspace}/*\"], deny = [\"{workspace}/.env\"] }\n",
                    ),
                    ("main.js", "return { tools: {} };"),
                ],
            );
            let package = read(&dir).unwrap();
            assert_eq!(package.name, "shout");
            assert_eq!(package.manifest, manifest);
            assert_eq!(
                package.code,
                Code::Script("return { tools: {} };".to_owned())
            );
            assert_eq!(package.config, serde_json::json!({"loud": true}));
            assert_eq!(package.wants["log"].allow, ["*"]);
            assert_eq!(package.wants["fs-read"].deny, ["{workspace}/.env"]);
            assert_eq!(package.hash.len(), 64);
            fs::remove_dir_all(&dir).unwrap();
        }
    }

    #[test]
    fn what_is_wrong_with_a_package_is_said_so_that_its_writer_can_mend_it() {
        let wrong = |name: &str, files: &[(&str, &str)]| read(&folder(name, files)).unwrap_err();

        assert!(wrong("none", &[]).contains("no manifest"));
        let both = wrong(
            "both",
            &[
                ("add-on.toml", "script = \"a.js\""),
                ("corduroy-add-on.toml", ""),
            ],
        );
        assert!(both.contains("two manifests"), "{both}");
        assert!(wrong("Bad_Name", &[]).contains("cannot name a package"));
        let named = wrong(
            "one",
            &[("add-on.toml", "name = \"two\"\nscript = \"a.js\"")],
        );
        assert!(named.contains("known by its folder"), "{named}");
        let code = wrong("code", &[("add-on.toml", "description = \"x\"")]);
        assert!(code.contains("names no code"), "{code}");
        let out = wrong("out", &[("add-on.toml", "script = \"../other/a.js\"")]);
        assert!(out.contains("not a file in the package's folder"), "{out}");
        let unknown = wrong(
            "unknown",
            &[
                ("add-on.toml", "script = \"a.js\"\n[wants]\nnetwork = \"*\""),
                ("a.js", ""),
            ],
        );
        assert!(unknown.contains("no capability"), "{unknown}");
        let key = wrong("key", &[("add-on.toml", "script = \"a.js\"\ngrants = {}")]);
        assert!(key.contains("unknown field `grants`"), "{key}");
    }

    #[test]
    fn only_what_was_not_given_is_beyond() {
        let places = Places::new(PathBuf::from("/work"), None);
        let want = |allow: &[&str], deny: &[&str]| Want {
            allow: allow.iter().map(|s| (*s).to_owned()).collect(),
            deny: deny.iter().map(|s| (*s).to_owned()).collect(),
        };
        let given: Wants = [
            (
                "fs-read".to_owned(),
                want(&["{workspace}/**"], &["{workspace}/.env"]),
            ),
            ("log".to_owned(), want(&["*"], &[])),
        ]
        .into();

        // Narrower, with the exception kept: nothing beyond.
        let narrower: Wants = [(
            "fs-read".to_owned(),
            want(&["/work/src/**"], &["{workspace}/.env"]),
        )]
        .into();
        assert_eq!(beyond(&narrower, &given, &places), Vec::<String>::new());
        // A pattern outside, a capability not given, an exception dropped.
        let wider: Wants = [
            (
                "fs-read".to_owned(),
                want(&["/other/*", "{workspace}/a"], &[]),
            ),
            ("http".to_owned(), want(&["example.com"], &[])),
        ]
        .into();
        assert_eq!(
            beyond(&wider, &given, &places),
            [
                "fs-read: /other/*",
                "fs-read: no longer except {workspace}/.env",
                "http: example.com"
            ]
        );
        // A `*` in what is wanted is covered only by a `*` that spans it.
        let star: Wants = [("fs-read".to_owned(), want(&["*"], &["{workspace}/.env"]))].into();
        assert_eq!(beyond(&star, &given, &places), ["fs-read: *"]);
    }
}
