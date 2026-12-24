//! The code a model gives for a tool, read as it is written: which function is meant, what it
//! takes and what it needs that is not there.
//!
//! This reads text and not JavaScript: what it cannot tell it says nothing of, and the
//! script host has the last word.

/// `code` as the body of a function that hands back the answer, or a function giving it.
///
/// Asked for a body, a model often writes a whole function, and exports it or leaves it
/// standing: what it means is that function. A body that returns is left as it is.
pub(super) fn body(code: &str) -> String {
    let code = escaped_once(code);
    let code = code.trim_matches('\n');
    let mut lines: Vec<String> = code
        .lines()
        .map(|line| {
            let bare = line.strip_prefix("export ");
            let line = bare
                .filter(|rest| !rest.starts_with("default "))
                .unwrap_or(line);
            required(line).unwrap_or_else(|| line.to_owned())
        })
        .collect();
    for exported in ["export default ", "module.exports = "] {
        if let Some(line) = lines.iter_mut().rfind(|line| line.starts_with(exported)) {
            *line = line.replacen(exported, "return ", 1);
            return lines.join("\n");
        }
    }
    if lines.iter().any(|line| line.starts_with("return")) {
        return lines.join("\n");
    }
    let declared = lines.iter().rev().find_map(|line| {
        let named = line.strip_prefix("function ").or_else(|| {
            line.strip_prefix("const ")
                .filter(|rest| rest.contains("=>"))
        })?;
        let name = named.split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_');
        name.into_iter().next().filter(|name| variable(name))
    });
    if let Some(name) = declared {
        lines.push(format!("return {name};"));
    }
    lines.join("\n")
}

/// The line `import fs from 'fs';` as `const fs = require('fs');`, if it is one.
fn required(line: &str) -> Option<String> {
    let (what, module) = line.strip_prefix("import ")?.split_once(" from ")?;
    let what = what.trim().trim_start_matches("* as ");
    Some(format!(
        "const {what} = require({});",
        module.trim().trim_end_matches(';')
    ))
}

/// The first module `code` requires that is not `fs`.
pub(super) fn missing(code: &str) -> Option<&str> {
    code.split("require(").skip(1).find_map(|rest| {
        let quote = rest
            .chars()
            .next()
            .filter(|first| matches!(first, '\'' | '"'))?;
        let name = rest.get(1..)?.split(quote).next()?;
        (name.trim_start_matches("node:") != "fs").then_some(name)
    })
}

/// Whether `code` calls the function `name`, as itself and not as another thing's method.
pub(super) fn calls(code: &str, name: &str) -> bool {
    code.match_indices(&format!("{name}(")).any(|(at, _)| {
        let before = code.get(..at).and_then(|before| before.chars().next_back());
        before.is_none_or(|before| {
            !before.is_ascii_alphanumeric() && !matches!(before, '_' | '.' | '$')
        })
    })
}

/// `code`, where it was escaped once too often: one line in which a statement is followed by
/// the two characters `\n`. It is read again as the JSON string it still is. A line that only
/// has such a pair in a string of its own (`text.split('\n')`) is left alone.
fn escaped_once(code: &str) -> String {
    let doubled =
        !code.trim().contains('\n') && ["{\\n", ";\\n"].iter().any(|end| code.contains(end));
    let inner = code.trim().trim_end_matches('"');
    doubled
        .then(|| serde_json::from_str(&format!("\"{inner}\"")).ok())
        .flatten()
        .unwrap_or_else(|| code.to_owned())
}

/// Whether `name` can be a variable of the script.
pub(super) fn variable(name: &str) -> bool {
    let mut letters = name.chars();
    letters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

/// What a function takes: a name, and whether it can be left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Takes {
    pub(super) name: String,
    pub(super) needed: bool,
}

/// Names that stand for all a tool is handed and not for one thing it takes.
const WHOLE: [&str; 5] = ["input", "params", "args", "options", "opts"];

/// What the function that `body` hands back takes, where it hands one back. `None` where the
/// answer itself is handed back, or where the function takes all it is handed as one.
///
/// A model that writes a function says there what the tool takes, and says it right; asked
/// for it a second time, apart, it gave nothing or copied the example.
pub(super) fn takes(body: &str) -> Option<Vec<Takes>> {
    let at = body.rfind("\nreturn ").map(|at| at.saturating_add(1));
    let at = at.or_else(|| body.starts_with("return ").then_some(0))?;
    let handed = body.get(at..)?.strip_prefix("return ")?.trim();
    let named = handed.trim_end_matches(';').trim();
    // `{ count }` and `{ count: count }` are the function of that name.
    let named = named
        .strip_prefix('{')
        .and_then(|inner| inner.strip_suffix('}'))
        .map_or(named, |inner| {
            inner.rsplit(':').next().unwrap_or(inner).trim()
        });
    let written = if variable(named) {
        let declared = [
            format!("function {named}("),
            format!("const {named} = "),
            format!("let {named} = "),
        ];
        let start = declared.iter().find_map(|words| body.find(words))?;
        body.get(start..at)?
    } else {
        handed
    };
    let takes: Vec<Takes> = signature(written)?
        .split(',')
        .map(str::trim)
        .filter(|taken| !taken.is_empty())
        .map(|taken| {
            let name = taken.split('=').next().unwrap_or(taken).trim();
            variable(name).then(|| Takes {
                name: name.to_owned(),
                needed: name == taken,
            })
        })
        .collect::<Option<_>>()?;
    let whole = matches!(takes.as_slice(), [only] if WHOLE.contains(&only.name.as_str()));
    (!whole).then_some(takes)
}

/// The parameters of the first function in `code`, as they are written, without the braces
/// of one that takes its input apart (`({ path }) => …`).
fn signature(code: &str) -> Option<&str> {
    // `n => …`, before anything in parentheses.
    if let Some((before, _)) = code.split_once("=>") {
        let bare = before.rsplit(['=', ':']).next().unwrap_or(before).trim();
        if variable(bare) {
            return Some(bare);
        }
    }
    code.match_indices('(').find_map(|(at, _)| {
        let (inner, after) = code.get(at.saturating_add(1)..)?.split_once(')')?;
        let after = after.trim_start();
        let before = code.get(..at)?.trim_end();
        let word = before.rsplit(|letter: char| !letter.is_ascii_alphanumeric());
        let word = word.into_iter().next().unwrap_or_default();
        let function = after.starts_with("=>")
            || after.starts_with('{') && !["if", "for", "while", "switch", "catch"].contains(&word);
        let inner = inner.trim();
        let apart = inner
            .strip_prefix('{')
            .and_then(|inner| inner.strip_suffix('}'));
        function.then(|| apart.unwrap_or(inner))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_function_is_taken_for_the_body_that_hands_it_back() {
        for (code, taken) in [
            ("return a + b;", "return a + b;"),
            (
                "function f(n) {\n  return n;\n}\nexport default f;",
                "function f(n) {\n  return n;\n}\nreturn f;",
            ),
            (
                "export default function f(n) {\n  return n;\n}",
                "return function f(n) {\n  return n;\n}",
            ),
            (
                "function f(n) {\n  return n;\n}\n",
                "function f(n) {\n  return n;\n}\nreturn f;",
            ),
            ("const f = (n) => n;", "const f = (n) => n;\nreturn f;"),
            ("const x = 1;", "const x = 1;"),
            // Escaped once too often, with the quote that ended it.
            (
                r#"export function f(n) {\n  return n.split('\\n');\n}""#,
                "function f(n) {\n  return n.split('\\n');\n}\nreturn f;",
            ),
            (
                r"return text.split('\n').length;",
                r"return text.split('\n').length;",
            ),
        ] {
            assert_eq!(body(code), taken);
        }
    }

    #[test]
    fn a_call_is_told_from_a_method_and_from_a_longer_name() {
        assert!(calls("const t = read(path);", "read"));
        assert!(!calls("host.fsRead.read(path); spread(a)", "read"));
    }

    /// The names, a `?` after each that may be left out.
    fn shown(takes: &[Takes]) -> String {
        let marks = takes
            .iter()
            .map(|one| format!("{}{}", one.name, if one.needed { "" } else { "?" }));
        marks.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn what_a_function_takes_is_read_from_the_function() {
        for (code, taken) in [
            ("function f(n) {\n  return n;\n}", Some("n")),
            ("const f = (a, b = 2) => a + b;", Some("a b?")),
            ("const f = n => n;", Some("n")),
            (
                "module.exports = ({ path, text }) => {\n  return text;\n};",
                Some("path text"),
            ),
            (
                "function f(p) {\n  return p;\n}\nmodule.exports = { f };",
                Some("p"),
            ),
            (
                "module.exports = {\n  f: (path) => {\n    if (path) {}\n  }\n};",
                Some("path"),
            ),
            (
                "export default function (path) {\n  return path;\n}",
                Some("path"),
            ),
            ("function f() {\n  return 1;\n}", Some("")),
            // A helper beside it is not the tool.
            (
                "function g(x) {\n  return x;\n}\nfunction f(n) {\n  return g(n);\n}",
                Some("n"),
            ),
            // The answer itself, and functions that take all they are handed as one.
            ("return a + b;", None),
            (
                "let t = 0;\nfor (const c of s) {\n  t += 1;\n}\nreturn t;",
                None,
            ),
            ("return words.filter((w) => w).length;", None),
            (
                "module.exports = {\n  run: function (input) {\n  }\n};",
                None,
            ),
            ("const f = (...all) => all;", None),
        ] {
            let read = takes(&body(code)).map(|all| shown(&all));
            assert_eq!(read.as_deref(), taken, "{code}");
        }
    }
}
