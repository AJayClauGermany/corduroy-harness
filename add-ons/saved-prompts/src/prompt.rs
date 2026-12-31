//! What a prompt's file says. No host calls.

/// Where in a prompt what was typed after its name goes.
const ARGUMENTS: &str = "$ARGUMENTS";
/// Most characters of a prompt's first line taken as what it does.
const DOES: usize = 80;

/// A prompt, read from its file.
#[derive(Debug, PartialEq, Eq)]
pub struct Prompt {
    /// What it does, in a line.
    pub does: String,
    /// What follows its name, if it says.
    pub args: Option<String>,
    /// What is said.
    body: String,
}

impl Prompt {
    /// What is said, `rest` having been typed after the name.
    pub fn with(&self, rest: &str) -> String {
        if self.body.contains(ARGUMENTS) {
            self.body.replace(ARGUMENTS, rest)
        } else if rest.is_empty() {
            self.body.clone()
        } else {
            format!("{}\n\n{rest}", self.body)
        }
    }
}

/// Whether `name` can be typed as a chat command: lowercase letters, digits, `-` and `_`,
/// beginning with a letter or a digit. Such a name leaves the directory by no path.
pub fn is_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_lowercase() || first.is_ascii_digit())
        && name.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || "-_".contains(character)
        })
}

/// The prompt `text` is, or `None` if it says nothing.
pub fn read(text: &str) -> Option<Prompt> {
    let text = text.replace("\r\n", "\n");
    // Front matter is what stands between a first line `---` and the next.
    let (header, body) = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .unwrap_or(("", &text));
    let body = body.trim();
    let first = body.lines().next()?;
    let field = |key: &str| {
        header
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
            .map(|value| value.trim().trim_matches(['"', '\'']).to_owned())
            .filter(|value| !value.is_empty())
    };
    Some(Prompt {
        does: field("description").unwrap_or_else(|| {
            first
                .trim_start_matches(['#', ' '])
                .chars()
                .take(DOES)
                .collect()
        }),
        args: field("argument-hint"),
        body: body.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_typed_goes_where_the_prompt_says_or_at_its_end() {
        let placed = read("Look at $ARGUMENTS.\nBe brief.").unwrap();
        assert_eq!(placed.with("the gate"), "Look at the gate.\nBe brief.");
        let plain = read("Look around.\n").unwrap();
        assert_eq!(plain.with(""), "Look around.");
        assert_eq!(plain.with("the gate"), "Look around.\n\nthe gate");
    }

    #[test]
    fn front_matter_describes_a_prompt_and_is_not_said() {
        let prompt = read(
            "---\ndescription: \"Reviews a file\"\nargument-hint: <file>\n---\n\nReview it.\n",
        )
        .unwrap();
        assert_eq!(prompt.does, "Reviews a file");
        assert_eq!(prompt.args.as_deref(), Some("<file>"));
        assert_eq!(prompt.with(""), "Review it.");

        let plain = read("# Review\n\nReview it.").unwrap();
        assert_eq!((plain.does.as_str(), plain.args), ("Review", None));
    }

    #[test]
    fn a_file_that_says_nothing_is_no_prompt() {
        assert_eq!(read(""), None);
        assert_eq!(read("---\ndescription: x\n---\n\n"), None);
    }

    #[test]
    fn a_name_cannot_leave_the_directory() {
        assert!(is_name("stand-up_2"));
        for name in ["", "../x", "a/b", "A", "a.b", "-x"] {
            assert!(!is_name(name), "{name}");
        }
    }
}
