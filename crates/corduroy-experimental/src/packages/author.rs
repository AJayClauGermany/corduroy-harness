//! A package of one tool written from what a model says of it: `<plugin>__write`.
//!
//! A package is two files, a manifest in TOML and a script returning an object of a shape
//! of its own, and a small model gets one of the two wrong. What it can give is a name,
//! what the tool takes and the body of a function. The files are the same ones it could
//! have written by hand, for the person to read and for either of them to change after.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::manifest;

/// The manifest this writes.
const MANIFEST: &str = "add-on.toml";
/// The script this writes.
const SCRIPT: &str = "main.js";
/// The first line of a script this wrote, by which it is known as one that may be written
/// again: a script written by hand is not taken from under whoever wrote it.
const MARK: &str = "// Written by packages__write: writing the package again replaces this file.";

/// The one tool of a package written so.
pub(super) const TOOL: &str = "run";

/// The input schema of `<plugin>__write`. The example, `add`, is here and not in the tool's
/// description because the switch `short_tools` sends a description's first sentence alone.
pub(super) const INPUT: &str = r#"{"type":"object","properties":{
"name":{"type":"string","description":"The package's name: lowercase letters, digits and -, such as word-count"},
"description":{"type":"string","description":"What the tool does, in a sentence"},
"parameters":{"type":"object","description":"What the tool takes: the name you give each parameter, with its type, as `add` takes {\"a\": \"number\", \"b\": \"number\"}","additionalProperties":{"type":"string","enum":["string","number","integer","boolean","array","object"]}},
"code":{"type":"string","description":"JavaScript: the body of the tool's function. Each parameter is a variable of its name. End with `return` and the answer, as `add` has `return a + b;`. To read a file: const text = read(path). To write one: write(path, text). Of Node.js there is `fs` alone"},
"reads":{"type":"array","items":{"type":"string"},"description":"The files it may read, relative to the project, such as [\"**\"] for all of them or [\"data/*.csv\"]. Left out, a tool that reads asks for all of them"},
"writes":{"type":"array","items":{"type":"string"},"description":"The files it may write, in the same way. Needed if it writes any"}
},"required":["name","description","parameters","code"]}"#;

/// What calls a function of Node.js's `fs` that reads a file.
const READING: [&str; 2] = ["readFileSync(", "existsSync("];
/// What calls the one that writes.
const WRITING: &str = "writeFileSync(";
/// Node.js's `fs`, which a model writes for unasked, over the calls the package was granted:
/// it reaches no more than they do.
const NODE: &str = "\
const require = () => ({
  readFileSync: (path) => host.fsRead.read(path),
  existsSync: (path) => { try { host.fsRead.read(path); return true; } catch { return false; } },
  writeFileSync: (path, text) => host.fsWrite.write(path, String(text)),
});
";

/// What the model gives.
#[derive(Deserialize)]
pub(super) struct Written {
    name: String,
    description: String,
    #[serde(default)]
    parameters: Map<String, Value>,
    code: String,
    #[serde(default)]
    reads: Vec<String>,
    #[serde(default)]
    writes: Vec<String>,
}

/// `name` as a package's: a model names a tool as its language names a function
/// (`word_count`, `Word Count`), and what it means by that is not in doubt.
fn plain(name: &str) -> String {
    let words: Vec<String> = name
        .split(|letter: char| letter == '_' || letter == '-' || letter.is_whitespace())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    words.join("-")
}

/// `code` as the body of a function that hands back the answer, or a function giving it.
///
/// Asked for a body, a model often writes a whole function, and exports it or leaves it
/// standing: what it means is that function. A body that returns is left as it is.
fn body(code: &str) -> String {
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
fn missing(code: &str) -> Option<&str> {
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
fn calls(code: &str, name: &str) -> bool {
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
fn variable(name: &str) -> bool {
    let mut letters = name.chars();
    letters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

impl Written {
    /// The name it was given, as it was given.
    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// What is wrong with the code that can be told by reading it, and how to write it. A
    /// small model mends what the call it has just made complains of; what fails later it
    /// goes looking for.
    fn unfit(&self) -> Option<String> {
        let code = body(&self.code);
        if let Some(module) = missing(&code) {
            return Some(format!(
                "`code` requires `{module}`, and there is no such module here: of Node.js there \
                 is `fs` alone, to read and write files"
            ));
        }
        if self.writes.is_empty() && (calls(&code, "write") || code.contains(WRITING)) {
            return Some(
                "`code` writes a file and `writes` is not given: say which files, such as \
                 \"writes\": [\"out.txt\"]"
                    .to_owned(),
            );
        }
        (!code.contains("return") && !code.contains("=>"))
            .then(|| "`code` hands nothing back: end it with `return` and the answer".to_owned())
    }

    /// The files it may read: those it was given, or the project's where the code reads and
    /// it does not say which. The person is asked about either.
    fn may_read(&self) -> Vec<String> {
        let silent = self.reads.is_empty() && {
            let code = body(&self.code);
            calls(&code, "read") || READING.iter().any(|call| code.contains(call))
        };
        if silent {
            vec!["**".to_owned()]
        } else {
            self.reads.clone()
        }
    }

    /// The schema of what the tool takes, all of it required.
    fn schema(&self) -> Result<Value, String> {
        let mut properties = Map::new();
        for (name, kind) in &self.parameters {
            if !variable(name) {
                return Err(format!(
                    "`{name}` cannot name a parameter: use letters, digits and `_`"
                ));
            }
            let schema = match kind {
                Value::String(kind) => json!({ "type": kind }),
                // A model that knows JSON Schema writes one, and it says the same.
                Value::Object(_) => kind.clone(),
                _ => {
                    return Err(format!(
                        "the parameter `{name}` has no type: write `\"{name}\": \"string\"`"
                    ));
                }
            };
            properties.insert(name.clone(), schema);
        }
        let required: Vec<&String> = self.parameters.keys().collect();
        Ok(json!({ "type": "object", "properties": properties, "required": required }))
    }

    /// The script: the code as a function of its own, first, so that the lines an error
    /// names are few, and the add-on object after it. Code that hands back a function, or an
    /// object with one, where the answer was asked for, means that function's answer.
    /// It is handed the parameters in their order, or all in one where it takes them apart
    /// itself (`({ path }) => …`).
    fn script(&self) -> Result<String, String> {
        let names: Vec<&str> = self.parameters.keys().map(String::as_str).collect();
        let takes = names.join(", ");
        // By position, so that no parameter's name stands in for one of the wrapper's.
        let given: Vec<String> = names.iter().map(|name| format!("input.{name}")).collect();
        // Where it names no parameter, its function is handed what the call gave, whole.
        let given = if given.is_empty() {
            "input".to_owned()
        } else {
            given.join(", ")
        };
        let code = body(&self.code);
        let mut script = format!("{MARK}\n");
        for (name, helper) in [
            ("read", "const read = (path) => host.fsRead.read(path);\n"),
            (
                "write",
                "const write = (path, text) => host.fsWrite.write(path, text);\n",
            ),
            ("require", NODE),
        ] {
            if calls(&code, name) {
                script.push_str(helper);
            }
        }
        // Writing to a `String` cannot fail. A JSON string is a JavaScript one.
        write!(
            script,
            "function code({takes}) {{\n{code}\n}}\n\
             return {{\n  tools: {{\n    {TOOL}: {{\n      description: {},\n      input: {},\n      \
             readOnly: {},\n      run(input) {{\n        const given = [{given}];\n        \
             let answer = code(...given);\n        \
             if (answer && typeof answer === 'object') {{\n          \
             const own = Object.values(answer).filter((one) => typeof one === 'function');\n          \
             if (own.length === 1) answer = own[0];\n        }}\n        \
             if (typeof answer === 'function') {{\n          \
             const whole = /^[^(]*\\(\\s*\\{{/.test(String(answer));\n          \
             answer = whole ? answer(input) : answer(...given);\n        }}\n        \
             if (answer === undefined) throw new ToolError('failed', 'the code returned nothing: \
             end it with `return` and the answer');\n        \
             return answer;\n      }},\n    }},\n  }},\n}};\n",
            json!(self.description),
            self.schema()?,
            self.writes.is_empty(),
        )
        .unwrap_or_default();
        Ok(script)
    }

    /// The manifest.
    fn manifest(&self) -> Result<String, String> {
        let mut table = toml::Table::new();
        table.insert("description".to_owned(), self.description.clone().into());
        table.insert("script".to_owned(), SCRIPT.into());
        let mut wants = toml::Table::new();
        let reads = self.may_read();
        for (capability, paths) in [("fs-read", &reads), ("fs-write", &self.writes)] {
            if !paths.is_empty() {
                let patterns: Vec<String> = paths.iter().map(|path| within(path)).collect();
                wants.insert(capability.to_owned(), patterns.into());
            }
        }
        if !wants.is_empty() {
            table.insert("wants".to_owned(), wants.into());
        }
        toml::to_string(&table).map_err(|error| error.to_string())
    }

    /// Write the package into `dir`, the folder of all of them. Returns its name.
    ///
    /// # Errors
    ///
    /// Says what is wrong with what was given, or that the package there is not one this
    /// wrote. Then nothing is written.
    pub(super) fn write(&self, dir: &Path) -> Result<String, String> {
        if self.code.trim().is_empty() {
            return Err("`code` is empty: give the body of the tool's function".to_owned());
        }
        if let Some(unfit) = self.unfit() {
            return Err(unfit);
        }
        let name = plain(&self.name);
        manifest::named(&name)?;
        let folder = dir.join(&name);
        let script = folder.join(SCRIPT);
        // This writes with the command's own reach, which is more than the agent's shell has:
        // a link the shell left in the way would carry the write to where it points.
        let on_the_way = [dir.parent().unwrap_or(dir), dir, &folder, &script];
        let link = on_the_way
            .into_iter()
            .chain([folder.join(MANIFEST).as_path()])
            .find(|path| path.is_symlink())
            .map(Path::to_owned);
        if let Some(link) = link {
            return Err(format!(
                "`{}` is a link, and a package is written only where it says it is",
                link.display()
            ));
        }
        let ours = fs::read_to_string(&script).is_ok_and(|text| text.starts_with(MARK));
        if folder.exists() && !ours {
            return Err(format!(
                "there is a package `{name}` already, whose files were written by hand: edit them, \
                 or choose another name"
            ));
        }
        let (code, manifest) = (self.script()?, self.manifest()?);
        fs::create_dir_all(&folder)
            .and_then(|()| fs::write(folder.join(MANIFEST), manifest))
            .and_then(|()| fs::write(&script, code))
            .map_err(|error| format!("`{}` cannot be written: {error}", folder.display()))?;
        Ok(name)
    }
}

/// `path`, given relative to the project, as the manifest's pattern for it. One that says
/// already where it starts from is left as it is, for the person to be asked about.
fn within(path: &str) -> String {
    if path.starts_with('/') || path.starts_with('{') {
        path.to_owned()
    } else {
        format!("{{workspace}}/{}", path.trim_start_matches("./"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use corduroy_test_support::scratch;

    fn count() -> Value {
        json!({
            "name": "word-count",
            "description": "Counts the \"words\" of a file.",
            "parameters": {"path": "string"},
            "code": "return String(read(path).split(/\\s+/).filter(Boolean).length);",
            "reads": ["./notes/**"],
        })
    }

    fn written(value: Value) -> Written {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn what_is_written_is_a_package_that_asks_for_what_was_said() {
        let dir = scratch("author-written");
        assert_eq!(written(count()).write(&dir).unwrap(), "word-count");
        let package = manifest::read(&dir.join("word-count")).unwrap();
        assert_eq!(package.description, "Counts the \"words\" of a file.");
        assert_eq!(
            package.wants["fs-read"].allow,
            ["{workspace}/notes/**".to_owned()]
        );
        assert_eq!(package.wants.len(), 1);
        let manifest::Code::Script(script) = package.code else {
            panic!("a script was written");
        };
        assert!(script.contains("function code(path) {"), "{script}");
        assert!(script.contains("readOnly: true"), "{script}");
    }

    #[test]
    fn a_name_written_as_a_functions_is_taken_as_the_packages() {
        for name in ["word_count", "Word Count", "word--count"] {
            assert_eq!(plain(name), "word-count");
        }
    }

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

    #[test]
    fn code_for_node_reads_through_what_the_person_allows() {
        let mut given = count();
        given["reads"] = json!([]);
        given["code"] = json!(
            "import fs from 'fs';\nfunction f(p) {\n  return fs.readFileSync(p, 'utf8');\n}\n\
             module.exports = { f };"
        );
        let given = written(given);
        let script = given.script().unwrap();
        assert!(script.contains("const fs = require('fs');"), "{script}");
        assert!(script.contains("return { f };"), "{script}");
        assert!(script.contains(NODE), "{script}");
        // It did not say which files, so the person is asked for the project's.
        let manifest = given.manifest().unwrap();
        assert!(manifest.contains("{workspace}/**"), "{manifest}");
    }

    #[test]
    fn it_writes_its_own_package_again_and_never_one_written_by_hand() {
        let dir = scratch("author-again");
        written(count()).write(&dir).unwrap();
        written(count()).write(&dir).unwrap();
        fs::write(dir.join("word-count").join(SCRIPT), "return {};").unwrap();
        let error = written(count()).write(&dir).unwrap_err();
        assert!(error.contains("written by hand"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_way_is_not_written_through() {
        let dir = scratch("author-link");
        let elsewhere = scratch("author-link-elsewhere");
        std::os::unix::fs::symlink(&elsewhere, dir.join("word-count")).unwrap();
        let error = written(count()).write(&dir).unwrap_err();
        assert!(error.contains("is a link"), "{error}");
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    }

    #[test]
    fn what_cannot_be_a_package_is_refused_and_nothing_is_written() {
        let dir = scratch("author-refused");
        for (key, value) in [
            ("name", json!("../out")),
            ("name", json!("2 words")),
            ("parameters", json!({"a b": "string"})),
            ("parameters", json!({"path": 1})),
            ("code", json!(" ")),
            ("code", json!("const os = require('os');\nreturn 1;")),
            ("code", json!("const words = path.length;")),
            // It writes, and does not say what.
            ("code", json!("write(path, 'x');\nreturn 1;")),
        ] {
            let mut given = count();
            given[key] = value;
            assert!(written(given).write(&dir).is_err(), "{key}");
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    }
}
