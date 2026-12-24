//! Pure text handling for the file tools: paging and exact replacement. What `bash` does
//! with a command's output is in the `shell-tool` crate, with the rest of its contract.

use serde::Deserialize;

/// One `edit` replacement.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Replacement {
    pub old_text: String,
    pub new_text: String,
}

/// The replacements an `edit` call asks for: its `edits` list, or the one replacement it
/// wrote flat as `oldText` and `newText`. A call says it one way, and says something.
pub fn replacements(
    edits: Option<Vec<Replacement>>,
    old_text: Option<String>,
    new_text: Option<String>,
) -> Result<Vec<Replacement>, String> {
    match (edits, old_text, new_text) {
        (Some(edits), None, None) => Ok(edits),
        (None, Some(old_text), Some(new_text)) => Ok(vec![Replacement { old_text, new_text }]),
        (Some(_), _, _) => {
            Err("give `edits` or one `oldText` and `newText` beside `path`, not both".to_owned())
        }
        (None, _, _) => Err(
            "give `edits`, a list of {\"oldText\": .., \"newText\": ..}, or one `oldText` and \
             `newText` beside `path`"
                .to_owned(),
        ),
    }
}

/// A window onto a file.
pub struct Page {
    pub text: String,
    /// Lines included in `text`.
    pub shown: usize,
    /// Lines in the whole file.
    pub total: usize,
}

/// Up to `limit` lines of `contents` starting at line `offset` (from 1), stopping early
/// rather than exceed `max_bytes`. At least one line is returned if any is in range.
pub fn page(contents: &str, offset: usize, limit: usize, max_bytes: usize) -> Page {
    let total = contents.lines().count();
    let mut text = String::new();
    let mut shown = 0;
    for line in contents.lines().skip(offset - 1).take(limit) {
        if shown > 0 && text.len() + line.len() + 1 > max_bytes {
            break;
        }
        if shown > 0 {
            text.push('\n');
        }
        text.push_str(line);
        shown += 1;
    }
    Page { text, shown, total }
}

/// Apply every replacement to `original`. Each `old_text` must occur exactly once in
/// `original` (not in the result of earlier replacements), and no two may overlap. Edits
/// that leave the text as it was are refused: a model told that they were applied goes on
/// as if it had made the change it meant.
pub fn replace(original: &str, edits: &[Replacement]) -> Result<String, String> {
    if edits.is_empty() {
        return Err("no edits given".to_owned());
    }
    let mut spans = Vec::with_capacity(edits.len());
    for (index, edit) in edits.iter().enumerate() {
        let number = index + 1;
        if edit.old_text.is_empty() {
            return Err(format!("edit {number}: oldText is empty"));
        }
        let start = match original.matches(edit.old_text.as_str()).count() {
            0 => return Err(not_found(original, edit, number)),
            1 => original.find(edit.old_text.as_str()).unwrap_or(0),
            count => {
                let lines: Vec<String> = original
                    .match_indices(edit.old_text.as_str())
                    .map(|(at, _)| {
                        let line = original.get(..at).unwrap_or_default().matches('\n').count() + 1;
                        line.to_string()
                    })
                    .collect();
                return Err(format!(
                    "edit {number}: found {count} occurrences of oldText, on lines {}; it must \
                     be unique: take in more of the text around the one meant",
                    lines.join(", ")
                ));
            }
        };
        spans.push((start, start + edit.old_text.len(), edit.new_text.as_str()));
    }
    spans.sort_by_key(|&(start, _, _)| start);

    let mut result = String::with_capacity(original.len());
    let mut cursor = 0;
    for (start, end, new_text) in spans {
        if start < cursor {
            return Err("edits overlap".to_owned());
        }
        result.push_str(original.get(cursor..start).unwrap_or_default());
        result.push_str(new_text);
        cursor = end;
    }
    result.push_str(original.get(cursor..).unwrap_or_default());
    if result == original {
        return Err(
            "nothing was changed: newText is the same as oldText. Give in newText the text as \
             it should be after the edit"
                .to_owned(),
        );
    }
    Ok(result)
}

/// The shortest `newText` taken as a sign that an edit was made already: a shorter one
/// (a digit, a word) is in many files by chance.
const MADE_ALREADY: usize = 6;

/// The most of a line a hint shows.
const SHOWN: usize = 120;

/// Why edit `number`, whose `oldText` is not in `original`, was not made, with what helps a
/// model make it: that its `newText` is there already (the edit was made, and is being
/// made again), or the line of the file most like the first line of its `oldText`, which
/// is the usual case: other spacing, or a line remembered wrong.
fn not_found(original: &str, edit: &Replacement, number: usize) -> String {
    let said = format!("edit {number}: oldText was not found");
    if edit.new_text.trim().chars().count() >= MADE_ALREADY
        && original.contains(edit.new_text.as_str())
    {
        return format!(
            "{said}, but its newText is in the file already: the change may have been made. \
             Read the file to see what it holds now."
        );
    }
    match closest(original, &edit.old_text) {
        Some((line, text)) => format!(
            "{said}. oldText must match the file exactly, spaces and indentation included; \
             the line most like its first line is line {line}: `{text}`"
        ),
        None => format!(
            "{said}. oldText must match the file exactly, spaces and indentation included: \
             read the file and copy the text to change from what it shows."
        ),
    }
}

/// The line of `original` (numbered from 1, as `read` shows it) most like the first line of
/// `old_text` that is not blank, where one is alike enough to be worth naming: the same
/// but for spacing, or sharing most of its pairs of letters.
fn closest(original: &str, old_text: &str) -> Option<(usize, String)> {
    let wanted = squash(old_text.lines().find(|line| !line.trim().is_empty())?);
    let pairs = bigrams(&wanted);
    original
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let squashed = squash(line);
            let alike = if squashed == wanted {
                1.0
            } else {
                dice(&pairs, &bigrams(&squashed))
            };
            (alike >= 0.5).then_some((alike, index + 1, line))
        })
        // The first of equally alike lines.
        .fold(None, |best: Option<(f64, usize, &str)>, line| match best {
            Some(kept) if kept.0 >= line.0 => Some(kept),
            _ => Some(line),
        })
        .map(|(_, number, line)| {
            let line = line.trim_end();
            let shown: String = line.chars().take(SHOWN).collect();
            let cut = if shown.len() < line.len() { "…" } else { "" };
            (number, format!("{shown}{cut}"))
        })
}

/// `text` without its whitespace, in lower case: what two lines that differ only in
/// spacing have in common.
fn squash(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The pairs of neighbouring characters of `text`, sorted.
fn bigrams(text: &str) -> Vec<(char, char)> {
    let chars: Vec<char> = text.chars().collect();
    let mut pairs: Vec<(char, char)> = chars
        .windows(2)
        .filter_map(|pair| match pair {
            [a, b] => Some((*a, *b)),
            _ => None,
        })
        .collect();
    pairs.sort_unstable();
    pairs
}

/// How alike two sorted lists of pairs are, from 0 to 1: twice the pairs they share over
/// the pairs of both.
#[expect(
    clippy::cast_precision_loss,
    reason = "a line's pairs are far fewer than a float holds exactly"
)]
fn dice(a: &[(char, char)], b: &[(char, char)]) -> f64 {
    let total = a.len() + b.len();
    if total == 0 {
        return 0.0;
    }
    let (mut i, mut j, mut shared) = (0, 0, 0_usize);
    while let (Some(x), Some(y)) = (a.get(i), b.get(j)) {
        match x.cmp(y) {
            core::cmp::Ordering::Less => i += 1,
            core::cmp::Ordering::Greater => j += 1,
            core::cmp::Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    (2 * shared) as f64 / total as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(old: &str, new: &str) -> Replacement {
        Replacement {
            old_text: old.to_owned(),
            new_text: new.to_owned(),
        }
    }

    #[test]
    fn one_replacement_may_be_written_flat_in_place_of_the_list() {
        let flat = replacements(None, Some("a".to_owned()), Some("b".to_owned())).unwrap();
        assert_eq!(replace("a c", &flat).unwrap(), "b c");
        let listed = replacements(Some(vec![edit("c", "d")]), None, None).unwrap();
        assert_eq!(replace("a c", &listed).unwrap(), "a d");
        // Neither, half of one, or both ways at once says how to ask.
        assert!(
            replacements(None, None, None)
                .unwrap_err()
                .starts_with("give `edits`, a list")
        );
        assert!(replacements(None, Some("a".to_owned()), None).is_err());
        assert!(
            replacements(Some(Vec::new()), Some("a".to_owned()), Some("b".to_owned()))
                .unwrap_err()
                .ends_with("not both")
        );
    }

    #[test]
    fn pages_by_line_and_stops_at_the_byte_limit() {
        let middle = page("a\nb\nc\nd", 2, 2, 1024);
        assert_eq!(
            (middle.text.as_str(), middle.shown, middle.total),
            ("b\nc", 2, 4)
        );

        let capped = page("aaaa\nbbbb\ncccc", 1, 10, 9);
        assert_eq!((capped.text.as_str(), capped.shown), ("aaaa\nbbbb", 2));

        // A single line over the limit is still returned.
        assert_eq!(page("aaaa", 1, 10, 2).shown, 1);
        assert_eq!(page("a", 5, 10, 10).shown, 0);
    }

    #[test]
    fn text_that_is_not_found_is_answered_with_the_line_most_like_it() {
        let config = "[server]\nhost = 0.0.0.0\nport = 8080\nworkers = 4\n";
        // Other spacing: the line is named, as the file has it.
        assert_eq!(
            replace(config, &[edit("port=8080", "port=9000")]).unwrap_err(),
            "edit 1: oldText was not found. oldText must match the file exactly, spaces and \
             indentation included; the line most like its first line is line 3: `port = 8080`"
        );
        // A line remembered wrong, in a block.
        let code = "def area(w, h):\n    return w * h\n";
        assert!(
            replace(code, &[edit("def area(width, h):\n    return w*h", "x")])
                .unwrap_err()
                .ends_with("line 1: `def area(w, h):`")
        );
        // Nothing like it: no line is made up.
        assert!(
            replace(config, &[edit("VERSION", "2")])
                .unwrap_err()
                .ends_with("copy the text to change from what it shows.")
        );
    }

    #[test]
    fn an_edit_made_already_is_said_to_be() {
        let config = "port = 9000\n";
        assert!(
            replace(config, &[edit("port = 8080", "port = 9000")])
                .unwrap_err()
                .contains("its newText is in the file already")
        );
        // A newText too short to say so is in many files by chance.
        assert!(
            !replace("v 2\n", &[edit("1", "2")])
                .unwrap_err()
                .contains("already")
        );
    }

    #[test]
    fn replaces_against_the_original_text() {
        let edits = [edit("two", "2"), edit("one", "two")];
        assert_eq!(replace("one two", &edits).unwrap(), "two 2");
    }

    #[test]
    fn an_edit_that_changes_nothing_is_refused() {
        let error = replace("a\nb", &[edit("b", "b")]).unwrap_err();
        assert!(error.starts_with("nothing was changed"), "{error}");
        // One of several may be the same: the others are what was meant.
        assert_eq!(
            replace("a b", &[edit("a", "a"), edit("b", "c")]).unwrap(),
            "a c"
        );
    }

    #[test]
    fn rejects_missing_ambiguous_empty_and_overlapping_edits() {
        assert_eq!(replace("abc", &[]).unwrap_err(), "no edits given");
        assert!(
            replace("abc", &[edit("x", "y")])
                .unwrap_err()
                .starts_with("edit 1: oldText was not found. oldText must match the file exactly")
        );
        assert_eq!(
            replace("a\nxa", &[edit("a", "b")]).unwrap_err(),
            "edit 1: found 2 occurrences of oldText, on lines 1, 2; it must be unique: take in \
             more of the text around the one meant"
        );
        assert_eq!(
            replace("abc", &[edit("", "b")]).unwrap_err(),
            "edit 1: oldText is empty"
        );
        assert_eq!(
            replace("abcd", &[edit("abc", "x"), edit("bcd", "y")]).unwrap_err(),
            "edits overlap"
        );
    }
}
