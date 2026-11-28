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
/// `original` (not in the result of earlier replacements), and no two may overlap.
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
            0 => return Err(format!("edit {number}: oldText was not found")),
            1 => original.find(edit.old_text.as_str()).unwrap_or(0),
            count => {
                return Err(format!(
                    "edit {number}: found {count} occurrences of oldText; it must be unique"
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
    Ok(result)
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
    fn replaces_against_the_original_text() {
        let edits = [edit("two", "2"), edit("one", "two")];
        assert_eq!(replace("one two", &edits).unwrap(), "two 2");
    }

    #[test]
    fn rejects_missing_ambiguous_empty_and_overlapping_edits() {
        assert_eq!(replace("abc", &[]).unwrap_err(), "no edits given");
        assert_eq!(
            replace("abc", &[edit("x", "y")]).unwrap_err(),
            "edit 1: oldText was not found"
        );
        assert_eq!(
            replace("aa", &[edit("a", "b")]).unwrap_err(),
            "edit 1: found 2 occurrences of oldText; it must be unique"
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
