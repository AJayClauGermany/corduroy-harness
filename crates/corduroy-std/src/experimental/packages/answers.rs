//! The person's answers about packages: for each workspace, which package was allowed what.
//!
//! Kept in one file of JSON in the person's own directory, outside every workspace, as the
//! design keeps answers at account level ("How people meet it" in `docs/design.md`). The
//! add-on host already keeps that directory from every add-on. The file is rewritten whole
//! on each change, through a file beside it that takes its place, so a reader never meets
//! half of one; two processes that change it at once can lose one change.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::manifest::Wants;

/// What the person allowed one package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Allowed {
    /// What it was given, as the manifest wrote it then.
    pub(super) wants: Wants,
    /// The package's hash when the person answered: a record, which decides nothing.
    pub(super) hash: String,
    /// When, in seconds since 1970.
    pub(super) at: u64,
}

/// The file, whole.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// By workspace, by package.
    #[serde(default)]
    workspaces: BTreeMap<String, BTreeMap<String, Allowed>>,
}

/// The answers about the packages of one workspace.
#[derive(Debug, Clone)]
pub(super) struct Answers {
    file: PathBuf,
    workspace: String,
}

impl Answers {
    /// The answers in `file` about the packages of `workspace`.
    pub(super) fn new(file: PathBuf, workspace: &Path) -> Self {
        let workspace = workspace
            .canonicalize()
            .unwrap_or_else(|_| workspace.to_owned());
        Self {
            file,
            workspace: workspace.display().to_string(),
        }
    }

    /// The file they are kept in.
    pub(super) fn file(&self) -> &Path {
        &self.file
    }

    fn kept(&self) -> Result<Kept, String> {
        match fs::read_to_string(&self.file) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|error| format!("{}: {error}", self.file.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default()),
            Err(error) => Err(format!("{}: {error}", self.file.display())),
        }
    }

    fn keep(&self, kept: &Kept) -> Result<(), String> {
        let at = |error: std::io::Error| format!("{}: {error}", self.file.display());
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir).map_err(at)?;
        }
        let text = serde_json::to_string_pretty(kept).map_err(|error| error.to_string())?;
        let fresh = self.file.with_extension("json.new");
        fs::write(&fresh, text).map_err(at)?;
        fs::rename(&fresh, &self.file).map_err(at)
    }

    /// What the person allowed `package`, if they allowed it anything.
    ///
    /// # Errors
    ///
    /// If the file cannot be read.
    pub(super) fn allowed(&self, package: &str) -> Result<Option<Allowed>, String> {
        Ok(self
            .kept()?
            .workspaces
            .get(&self.workspace)
            .and_then(|packages| packages.get(package))
            .cloned())
    }

    /// Keep that the person allowed `package` what `wants` holds.
    ///
    /// # Errors
    ///
    /// If the file cannot be read or written.
    pub(super) fn allow(&self, package: &str, wants: &Wants, hash: &str) -> Result<(), String> {
        let mut kept = self.kept()?;
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        kept.workspaces
            .entry(self.workspace.clone())
            .or_default()
            .insert(
                package.to_owned(),
                Allowed {
                    wants: wants.clone(),
                    hash: hash.to_owned(),
                    at,
                },
            );
        self.keep(&kept)
    }
}

#[cfg(test)]
mod tests {
    use super::super::manifest::Want;
    use super::*;

    #[test]
    fn an_answer_is_kept_for_its_workspace_alone() {
        let dir = corduroy_test_support::scratch("packages-answers");
        let file = dir.join("person").join("packages.json");
        let here = Answers::new(file.clone(), &dir.join("one"));
        let there = Answers::new(file.clone(), &dir.join("two"));
        assert_eq!(here.allowed("shout").unwrap(), None);

        let wants: Wants = [(
            "log".to_owned(),
            Want {
                allow: vec!["*".to_owned()],
                deny: Vec::new(),
            },
        )]
        .into();
        here.allow("shout", &wants, "abc").unwrap();

        let allowed = here.allowed("shout").unwrap().unwrap();
        assert_eq!((allowed.wants, allowed.hash.as_str()), (wants, "abc"));
        assert_eq!(there.allowed("shout").unwrap(), None);
        assert!(!file.with_extension("json.new").exists());
    }
}
