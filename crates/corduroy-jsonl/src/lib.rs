//! An append-only JSON Lines file as the durable log behind an event stream.
//!
//! The core defines what a log must do ([`Log`]) and stores nothing itself; this crate is one
//! store. The file is plain text so a run can be read, searched and repaired by hand:
//!
//! ```text
//! {"corduroy-log":5}
//! [{"id":1,"time":1795368645804,"session":"main","source":"user","cause":null,"topic":"message","payload":{"role":"user","parts":[...]}}]
//! [{"id":2,"time":1795368647113,"session":"main","source":"agent","cause":null,"topic":"message","payload":{...}},{"id":3,...}]
//! ```
//!
//! The first line is the header and carries the schema version. Version 2 added `time`
//! (milliseconds since the Unix epoch) to each event; a version 1 log is still read, its
//! events having time 0.
//!
//! Version 3 stores a payload as the JSON it is, so that a reader decodes a line once. An
//! event's payload is text ([`Event::payload`]), and by contract JSON for every topic the
//! core and the loop define. Where that text is a JSON object, array, number, `true`,
//! `false` or `null`, written the way this crate writes JSON (no spaces, an object's keys
//! in the order `serde_json` keeps them), `payload` holds that value. Any other payload is
//! held as a JSON string of its text, exactly as versions 1 and 2 held every payload: text
//! that is not JSON (an add-on's own topic may hold anything), JSON written another way
//! (spaces, another order of keys, a number this crate would write differently), and JSON
//! that is itself a string. So a `payload` that is a string is always the payload's text,
//! in every version, and what is read back is byte for byte what was committed.
//!
//! Version 4 changes no line's shape. It marks two names the harness writes differently
//! from then on: its own events have the source `harness` where they had `host`, and a run
//! ends with `run/end` where it ended with `turn/end`. The older names are still read,
//! wherever they are in a file; the number is there so that a build which knows only them
//! refuses the file, and does not take every run in it for one that never ended.
//!
//! Version 5 changes no line's shape either. From it on a `session/start` may say what its
//! session is held to (`with`: a loop, instructions, grants and limits of its own). A build
//! that does not know the field would pass over it and go on with the session with all the
//! agent has, so the number is there for that build to refuse the file.
//!
//! An older log is continued in the new form: the first commit made to it writes the
//! header again as version 5, in place, so that a build which reads only the older
//! versions refuses the file whole instead of failing at a line.
//!
//! Every line after the header is one commit: the events of one step, written with a single
//! `write` and flushed to the device before the stream shows them to anyone. A crash can therefore leave at most one unfinished
//! last line, which [`JsonlLog::open`] cuts off, so a commit is in the log whole or not at all.
//!
//! The file is locked while it is open: a log has one writer. Others may [`read`] it
//! alongside, where the system lets them.
//!
//! While a stream writes to it the file only grows. Between runs, [`remove`] takes whole
//! sessions out of it, as maintenance a person asks for: the file is written again without
//! them, and with a commit recording their removal, then put in place of the old one in one
//! step. Ids are never used again, so a log may have gaps in them.
//!
//! ```
//! # let path = std::env::temp_dir().join(format!("corduroy-jsonl-doc-{}.jsonl", std::process::id()));
//! # drop(std::fs::remove_file(&path));
//! use corduroy_core::{Draft, Query, Source};
//!
//! let stream = corduroy_jsonl::open(&path)?;
//! stream.emit(Draft::new(Source::User, "message").payload("hi"))?;
//! drop(stream);
//!
//! // Later, perhaps after a crash: the same events, and numbering carries on.
//! let stream = corduroy_jsonl::open(&path)?;
//! assert_eq!(stream.read(&Query::all())?.len(), 1);
//! assert_eq!(stream.emit(Draft::new(Source::User, "message"))?.get(), 2);
//! # drop(stream);
//! # drop(std::fs::remove_file(&path));
//! # Ok::<(), corduroy_core::LogError>(())
//! ```

use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};

use corduroy_core::{Draft, Event, EventId, EventStream, Log, LogError, SessionId};
use serde_json::{Value, json};

/// The schema version this crate writes.
pub const SCHEMA_VERSION: u64 = 5;

/// The oldest schema version this crate still reads.
pub const OLDEST_READ: u64 = 1;

/// The key of the header line, whose value is the schema version.
const HEADER_KEY: &str = "corduroy-log";

/// Open the log at `path`, creating it if it does not exist, as an event stream holding
/// everything the log already does. Every later commit is stored there first.
///
/// # Errors
///
/// As [`JsonlLog::open`].
pub fn open(path: impl AsRef<Path>) -> Result<EventStream, LogError> {
    let (log, events) = JsonlLog::open(path)?;
    Ok(EventStream::load(events).with_log(log))
}

/// A JSON Lines file holding one commit per line. See the [crate documentation](crate).
pub struct JsonlLog {
    file: File,
    /// The id of the last event stored, to check that commits arrive in order.
    last: u64,
    /// Whether the file's header names an older schema version than this crate writes, and
    /// is to be written again before the first commit.
    older: bool,
}

impl fmt::Debug for JsonlLog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsonlLog")
            .field("last", &self.last)
            .finish_non_exhaustive()
    }
}

impl JsonlLog {
    /// Open the log at `path`, creating it if it does not exist, and read back its events.
    ///
    /// An unfinished last line, left by a crash in the middle of a write, is removed.
    ///
    /// # Errors
    ///
    /// Returns a [`LogError`] if the file cannot be opened, read or locked (another writer has
    /// it), is not a corduroy log, has a schema version outside [`OLDEST_READ`] to
    /// [`SCHEMA_VERSION`], or holds a complete line that is not a valid commit.
    pub fn open(path: impl AsRef<Path>) -> Result<(Self, Vec<Event>), LogError> {
        let Opened {
            file,
            commits,
            older,
        } = open_locked(path.as_ref())?;
        let events: Vec<Event> = commits.into_iter().flatten().collect();
        let last = events.last().map_or(0, |event| event.id.get());
        Ok((Self { file, last, older }, events))
    }
}

/// A log file opened and locked, and what it holds.
struct Opened {
    /// The file, locked.
    file: File,
    /// Its commits, in order, without an unfinished last line.
    commits: Vec<Vec<Event>>,
    /// Whether its header names an older schema version than this crate writes.
    older: bool,
}

/// Open, lock and read the log at `path`, creating it if it does not exist and cutting off
/// an unfinished last line.
fn open_locked(path: &Path) -> Result<Opened, LogError> {
    let fail = |what: &str, error: &dyn fmt::Display| {
        LogError::new(format!("{what} {}: {error}", path.display()))
    };
    // Written, not appended: on Windows a handle opened to append cannot be cut short. Writes
    // still land at the end, as this is the only writer (the lock) and where a cut is made
    // the position follows it.
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|error| fail("cannot open", &error))?;
    file.try_lock().map_err(|error| match error {
        TryLockError::WouldBlock => fail(
            "cannot lock",
            &"another process holds it, and a log has one writer at a time",
        ),
        TryLockError::Error(error) => fail("cannot lock", &error),
    })?;
    let bytes = read_locked(&mut file).map_err(|error| fail("cannot read", &error))?;
    let Read {
        commits,
        kept,
        torn,
        version,
    } = parse(&bytes).map_err(|(what, error)| fail(&what, &error))?;
    let Some(version) = version else {
        cut(&mut file, 0)
            .and_then(|()| file.write_all(format!("{}\n", header()).as_bytes()))
            .and_then(|()| file.sync_data())
            .map_err(|error| fail("cannot start", &error))?;
        return Ok(Opened {
            file,
            commits: Vec::new(),
            older: false,
        });
    };
    if torn {
        cut(&mut file, kept as u64)
            .and_then(|()| file.sync_data())
            .map_err(|error| fail("cannot repair", &error))?;
    }
    Ok(Opened {
        file,
        commits,
        older: version < SCHEMA_VERSION,
    })
}

/// What the bytes of a log hold.
struct Read {
    /// Its commits, in order, without an unfinished last line.
    commits: Vec<Vec<Event>>,
    /// How many bytes the whole lines take.
    kept: usize,
    /// Whether an unfinished last line follows them.
    torn: bool,
    /// The schema version its header names; none for a log with no header yet.
    version: Option<u64>,
}

/// Read the commits of the log whose bytes are `bytes`, setting aside an unfinished last
/// line. An error says what could not be done, and why.
fn parse(bytes: &[u8]) -> Result<Read, (String, String)> {
    let failed = |what: &str, why: String| (what.to_owned(), why);
    // Everything after the last newline is a write that never finished. It may end in the
    // middle of a character, so it is set aside before the rest is read as text.
    let kept = bytes
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |newline| newline + 1);
    let (whole, torn) = bytes.split_at_checked(kept).unwrap_or((&[], bytes));
    let whole = str::from_utf8(whole).map_err(|error| failed("cannot read", error.to_string()))?;
    let mut lines = whole.lines();
    let Some(first) = lines.next() else {
        if !header().as_bytes().starts_with(torn) {
            return Err(failed("cannot use", "it is not a corduroy log".to_owned()));
        }
        return Ok(Read {
            commits: Vec::new(),
            kept: 0,
            torn: !torn.is_empty(),
            version: None,
        });
    };
    let version = check_header(first).map_err(|error| failed("cannot use", error))?;
    let mut commits: Vec<Vec<Event>> = Vec::new();
    let mut last = 0;
    for (number, line) in lines.enumerate() {
        let commit = parse_commit(line, last)
            .map_err(|error| failed(&format!("line {} of", number + 2), error))?;
        last = commit.last().map_or(last, |event| event.id.get());
        commits.push(commit);
    }
    Ok(Read {
        commits,
        kept,
        torn: !torn.is_empty(),
        version: Some(version),
    })
}

/// Read the events of the log at `path` alongside the process that writes it, if one does.
///
/// Every whole commit is read, without taking the lock and without changing the file. An
/// unfinished last line, a commit still being written or one a crash cut short, is left out.
///
/// On Windows the writer's lock keeps every other process from reading the file, so there
/// this succeeds only while nothing has the log open.
///
/// # Errors
///
/// Returns a [`LogError`] if the file cannot be read, is not a corduroy log, has a schema
/// version outside [`OLDEST_READ`] to [`SCHEMA_VERSION`], or holds a complete line that is
/// not a valid commit.
pub fn read(path: impl AsRef<Path>) -> Result<Vec<Event>, LogError> {
    let path = path.as_ref();
    let fail = |what: &str, error: &dyn fmt::Display| {
        LogError::new(format!("{what} {}: {error}", path.display()))
    };
    let bytes = fs::read(path).map_err(|error| fail("cannot read", &error))?;
    let Read { commits, .. } = parse(&bytes).map_err(|(what, error)| fail(&what, &error))?;
    Ok(commits.into_iter().flatten().collect())
}

/// The lines of a log, for a store that keeps them somewhere other than one file.
///
/// **A prototype** (C21 in `docs/open-questions.md`; `docs/prototypes.md`, X11): the folder
/// store writes each of its files as this crate writes its one, so that every file of a
/// workspace is read by whatever reads a JSON Lines log. Nothing here is promised.
pub mod line {
    use corduroy_core::Event;

    /// The header line this crate writes, without its newline.
    #[must_use]
    pub fn header() -> String {
        super::header()
    }

    /// The schema version a header `line` names.
    ///
    /// # Errors
    ///
    /// Why `line` is not the header of a log this crate reads.
    pub fn version(line: &str) -> Result<u64, String> {
        super::check_header(line)
    }

    /// One commit as the line that stores it, without its newline.
    #[must_use]
    pub fn write(batch: &[Event]) -> String {
        super::line_of(batch).to_string()
    }

    /// The events of the commit `line` stores, whose ids must rise from above `last`.
    ///
    /// # Errors
    ///
    /// Why `line` is not a commit.
    pub fn read(line: &str, last: u64) -> Result<Vec<Event>, String> {
        super::parse_commit(line, last)
    }
}

/// The header line this crate writes.
fn header() -> String {
    format!("{}", json!({HEADER_KEY: SCHEMA_VERSION}))
}

/// Take whole sessions out of the log at `path`, between runs: nothing may have it open.
///
/// `choose` is shown every event the log holds and returns the sessions to remove and the
/// events recording their removal (a marker for each, as `corduroy_harness::removal` gives
/// them). The log is written
/// again beside the old one without those sessions' events, each commit keeping what is
/// left of it, then with the markers as one more commit numbered after every event the log
/// held, so no id is used twice. The new file then takes the old one's place in one step:
/// a crash leaves one or the other, never a mix. Nothing is written if `choose` picks no
/// session.
///
/// Returns the sessions removed.
///
/// # Errors
///
/// Returns a [`LogError`] if the log cannot be opened as [`JsonlLog::open`] would, if
/// `choose` fails, or if the new file cannot be written or put in place; the log is then as
/// it was.
pub fn remove(
    path: impl AsRef<Path>,
    choose: impl FnOnce(&EventStream) -> Result<(BTreeSet<SessionId>, Vec<Draft>), LogError>,
) -> Result<BTreeSet<SessionId>, LogError> {
    let path = path.as_ref();
    let Opened {
        file: held,
        commits,
        ..
    } = open_locked(path)?;
    let all: Vec<Event> = commits.iter().flatten().cloned().collect();
    let (removed, markers) = choose(&EventStream::load(all))?;
    if removed.is_empty() {
        return Ok(removed);
    }
    let next = write_without(path, commits, &removed, markers)?;
    fs::rename(&next, path).map_err(|error| {
        LogError::new(format!("cannot put {} in place: {error}", next.display()))
    })?;
    sync_directory(path);
    // The old file, and its lock, go only once the new one is in its place.
    drop(held);
    Ok(removed)
}

/// Write the log at `path` again beside it, as [`remove`] puts it in place: `commits`
/// without the events of `removed`, then `markers` as one commit numbered after the last
/// event of `commits`. Returns where it was written.
fn write_without(
    path: &Path,
    commits: Vec<Vec<Event>>,
    removed: &BTreeSet<SessionId>,
    markers: Vec<Draft>,
) -> Result<PathBuf, LogError> {
    let (last, time) = commits
        .iter()
        .flatten()
        .last()
        .map_or((0, 0), |event| (event.id.get(), event.time));
    let gone = |event: &Event| {
        event
            .session
            .as_ref()
            .is_some_and(|session| removed.contains(session))
    };
    let kept: Vec<Vec<Event>> = commits
        .into_iter()
        .map(|commit| commit.into_iter().filter(|event| !gone(event)).collect())
        .filter(|commit: &Vec<Event>| !commit.is_empty())
        .collect();
    let next = beside(path)?;
    let fail = |what: &str, error: &dyn fmt::Display| {
        LogError::new(format!("{what} {}: {error}", next.display()))
    };
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&next)
        .map_err(|error| fail("cannot open", &error))?;
    file.try_lock()
        .map_err(|error| fail("cannot lock", &error))?;
    let mut text = format!("{}\n", header());
    for commit in &kept {
        text.push_str(&line_of(commit).to_string());
        text.push('\n');
    }
    cut(&mut file, 0)
        .and_then(|()| file.write_all(text.as_bytes()))
        .and_then(|()| file.sync_data())
        .map_err(|error| fail("cannot write", &error))?;
    // Numbered after the last event the old log held, removed or not, so no id comes back.
    let stream = EventStream::load(kept.into_iter().flatten())
        .continuing(EventId::new(last), time)
        .with_log(JsonlLog {
            file,
            last,
            older: false,
        });
    stream.commit(markers)?;
    Ok(next)
}

/// Where a log at `path` is written again before it takes the old one's place.
fn beside(path: &Path) -> Result<PathBuf, LogError> {
    let name = path
        .file_name()
        .ok_or_else(|| LogError::new(format!("{} names no file", path.display())))?;
    let mut name = name.to_owned();
    name.push(".removing");
    Ok(path.with_file_name(name))
}

/// Make a file's new name in the directory holding `path` survive a crash.
#[cfg(unix)]
fn sync_directory(path: &Path) {
    if let Some(directory) = path.parent().and_then(|parent| File::open(parent).ok()) {
        drop(directory.sync_all());
    }
}

/// Elsewhere a directory cannot be opened to be synced, and the rename is the file system's
/// to keep.
#[cfg(not(unix))]
const fn sync_directory(_path: &Path) {}

/// One commit as the line that stores it, without its newline.
fn line_of(batch: &[Event]) -> Value {
    Value::Array(
        batch
            .iter()
            .map(|event| {
                json!({
                    "id": event.id.get(),
                    "time": event.time,
                    "session": event.session.as_ref().map(SessionId::as_str),
                    "source": event.source.to_string(),
                    "cause": event.cause.map(EventId::get),
                    "topic": event.topic,
                    "payload": stored(&event.payload),
                })
            })
            .collect(),
    )
}

/// A payload as a line holds it: the JSON it is, where reading that back gives the same
/// text, and otherwise its text as a JSON string. A payload that is itself a JSON string is
/// held as its text too, so that a string in a line always means the text.
fn stored(payload: &str) -> Value {
    let nested = serde_json::from_str::<Value>(payload)
        .ok()
        .filter(|value| !value.is_string())
        .map(|value| (value.to_string(), value))
        .filter(|(written, _)| written == payload);
    match nested {
        Some((_, value)) => value,
        None => Value::String(payload.to_owned()),
    }
}

/// The text of a payload a line holds: a string's own text, as every version holds what it
/// could not nest and versions 1 and 2 held everything, and any other value as it is
/// written.
fn payload_of(entry: &Value) -> Result<String, String> {
    match entry.get("payload") {
        Some(Value::String(text)) => Ok(text.clone()),
        Some(value) => Ok(value.to_string()),
        None => Err("an event has no `payload`".to_owned()),
    }
}

impl JsonlLog {
    /// Write the header again as this crate's version, in place, where the file was begun
    /// by an older one. Both headers are as long as each other while a version is one
    /// digit; one that is not is left, and the file stays readable either way.
    fn renew_header(&mut self) -> io::Result<()> {
        if !self.older {
            return Ok(());
        }
        let header = header();
        let mut first = vec![0; header.len() + 1];
        self.file.seek(SeekFrom::Start(0))?;
        let fits = self.file.read_exact(&mut first).is_ok() && first.last() == Some(&b'\n');
        if fits {
            self.file.seek(SeekFrom::Start(0))?;
            self.file.write_all(header.as_bytes())?;
        }
        self.file.seek(SeekFrom::End(0))?;
        self.older = false;
        Ok(())
    }
}

impl Log for JsonlLog {
    fn commit(&mut self, batch: &[Event]) -> Result<(), LogError> {
        let mut last = self.last;
        for event in batch {
            if event.id.get() != last + 1 {
                return Err(LogError::new(format!(
                    "event {} does not follow {last}, the last one stored",
                    event.id
                )));
            }
            last += 1;
        }
        // A commit of nothing leaves no line: a log an earlier build wrote may hold such
        // lines (`[]`), which read as nothing.
        if batch.is_empty() {
            return Ok(());
        }
        // One write for the whole commit, so a crash cannot store only some of its events.
        let line = format!("{}\n", line_of(batch));
        self.renew_header()
            .and_then(|()| self.file.write_all(line.as_bytes()))
            .and_then(|()| self.file.sync_data())
            .map_err(|error| LogError::new(format!("cannot store a commit: {error}")))?;
        self.last = last;
        Ok(())
    }
}

/// Cut `file` to `len` bytes and write from there on, so that nothing written next leaves a
/// gap where the cut-off bytes were.
fn cut(file: &mut File, len: u64) -> io::Result<()> {
    file.set_len(len)?;
    file.seek(SeekFrom::Start(len)).map(drop)
}

/// The whole file, read through the handle that holds the lock.
#[expect(
    clippy::verbose_file_reads,
    reason = "reading by path could read a different file from the one that is locked"
)]
fn read_locked(file: &mut File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Check that `line` is the header of a log this crate can read.
fn check_header(line: &str) -> Result<u64, String> {
    let version = serde_json::from_str::<Value>(line)
        .ok()
        .and_then(|header| header.get(HEADER_KEY).and_then(Value::as_u64))
        .ok_or("it is not a corduroy log")?;
    if (OLDEST_READ..=SCHEMA_VERSION).contains(&version) {
        Ok(version)
    } else {
        Err(format!(
            "it has schema version {version}, and this build reads versions {OLDEST_READ} \
             to {SCHEMA_VERSION}"
        ))
    }
}

/// Decode one line into the events of a commit, whose ids must rise from above `last`. They
/// may skip some, where whole sessions were removed.
fn parse_commit(line: &str, mut last: u64) -> Result<Vec<Event>, String> {
    let commit: Vec<Value> = serde_json::from_str(line).map_err(|error| error.to_string())?;
    let mut events = Vec::with_capacity(commit.len());
    for entry in commit {
        let text = |field: &str| {
            entry
                .get(field)
                .and_then(Value::as_str)
                .ok_or_else(|| format!("an event has no `{field}`"))
        };
        let id = entry
            .get("id")
            .and_then(Value::as_u64)
            .ok_or("an event has no `id`")?;
        if id <= last {
            return Err(format!("event #{id} does not follow #{last}"));
        }
        last = id;
        events.push(Event {
            id: EventId::new(id),
            // Version 1 had no times.
            time: entry.get("time").and_then(Value::as_u64).unwrap_or(0),
            session: entry
                .get("session")
                .and_then(Value::as_str)
                .map(SessionId::new),
            source: text("source")?
                .parse()
                .map_err(|error: LogError| error.to_string())?,
            cause: entry.get("cause").and_then(Value::as_u64).map(EventId::new),
            topic: text("topic")?.to_owned(),
            payload: payload_of(&entry)?,
        });
    }
    Ok(events)
}

#[cfg(test)]
mod tests {

    use corduroy_core::{Query, Source};
    use corduroy_test_support::scratch;

    use super::*;

    fn log_in(test: &str) -> PathBuf {
        scratch(test).join("run.jsonl")
    }

    fn user(topic: &str) -> Draft {
        Draft::new(Source::User, topic)
    }

    #[test]
    fn a_reopened_log_holds_the_same_events_and_continues_them() {
        let path = log_in("jsonl-reopen");
        let stream = open(&path).unwrap();
        let first = stream
            .emit(
                user("message")
                    .session(SessionId::new("main"))
                    .payload("{\"text\":\"hi\\n\"}"),
            )
            .unwrap();
        stream
            .commit([
                Draft::new(Source::Plugin("skills".into()), "skills/saved").cause(first),
                Draft::new(Source::Agent, "tool/call").cause_in_batch(0),
            ])
            .unwrap();
        let written = stream.read(&Query::all()).unwrap();
        drop(stream);

        let stream = open(&path).unwrap();

        assert_eq!(stream.read(&Query::all()).unwrap(), written);
        assert_eq!(stream.emit(user("next")).unwrap().get(), 4);
        // Read once the log lets go of it: on Windows a locked file cannot be read by another.
        drop(stream);
        let text = fs::read_to_string(&path).unwrap();
        // A header, then one line per commit.
        assert_eq!(text.lines().count(), 4);
        assert_eq!(text.lines().next(), Some(r#"{"corduroy-log":5}"#));
    }

    #[test]
    fn a_commit_of_nothing_leaves_no_line_and_those_an_earlier_build_left_are_read() {
        let path = log_in("jsonl-empty-commit");
        let stream = open(&path).unwrap();
        stream.commit([]).unwrap();
        stream.emit(user("a")).unwrap();
        stream.commit([]).unwrap();
        drop(stream);
        let text = fs::read_to_string(&path).unwrap();
        // The header and the one commit.
        assert_eq!(text.lines().count(), 2, "{text}");

        // As an earlier build wrote it: a line for every commit, empty ones included.
        fs::write(&path, format!("{text}[]\n[]\n")).unwrap();
        let stream = open(&path).unwrap();
        assert_eq!(stream.read(&Query::all()).unwrap().len(), 1);
        assert_eq!(stream.emit(user("b")).unwrap().get(), 2);
    }

    #[test]
    fn an_unfinished_last_line_is_cut_off() {
        let path = log_in("jsonl-torn");
        let stream = open(&path).unwrap();
        stream.emit(user("kept")).unwrap();
        drop(stream);
        let whole = fs::read_to_string(&path).unwrap();
        // Cut in the middle of a commit, and in the middle of a character of it.
        let mut torn = format!("{whole}[{{\"id\":2,\"source\":\"us").into_bytes();
        torn.extend_from_slice(&"é".as_bytes()[..1]);
        fs::write(&path, torn).unwrap();

        let stream = open(&path).unwrap();

        assert_eq!(stream.read(&Query::all()).unwrap().len(), 1);
        assert_eq!(stream.emit(user("next")).unwrap().get(), 2);
        // Read once the log lets go of it: on Windows a locked file cannot be read by another.
        drop(stream);
        // The unfinished line is gone, and the next commit was written where it began, with
        // no gap: what was kept, then one line.
        let text = fs::read_to_string(&path).unwrap();
        let after = text.strip_prefix(whole.as_str()).unwrap();
        assert_eq!(after.lines().count(), 1, "{after:?}");
        assert!(after.starts_with("[{"), "{after:?}");
        assert_eq!(open(&path).unwrap().read(&Query::all()).unwrap().len(), 2);
    }

    #[test]
    fn a_log_cut_off_in_its_header_starts_again() {
        let path = log_in("jsonl-torn-header");
        fs::write(&path, r#"{"corduro"#).unwrap();

        let stream = open(&path).unwrap();
        stream.emit(user("first")).unwrap();
        drop(stream);

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(r#"{"corduroy-log":5}"#), "{text:?}");
        assert_eq!(open(&path).unwrap().read(&Query::all()).unwrap().len(), 1);
    }

    /// The writer's lock keeps every other process from reading on Windows, so reading
    /// alongside is for the others.
    #[cfg(not(windows))]
    #[test]
    fn a_log_is_read_alongside_its_writer_whole_commits_only() {
        let path = log_in("jsonl-alongside");
        let stream = open(&path).unwrap();
        stream.emit(user("first")).unwrap();
        stream.emit(user("second")).unwrap();

        assert_eq!(read(&path).unwrap().len(), 2);

        // A commit half written is left out, and the file is not touched.
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(br#"[{"id":3,"#).unwrap();
        let before = fs::read(&path).unwrap();
        assert_eq!(read(&path).unwrap().len(), 2);
        assert_eq!(fs::read(&path).unwrap(), before);
        drop(stream);
    }

    #[test]
    fn reading_a_log_that_is_not_one_says_so() {
        let path = log_in("jsonl-read-other");
        fs::write(&path, "hello\n").unwrap();
        let error = read(&path).unwrap_err();
        assert!(error.to_string().contains("not a corduroy log"), "{error}");
        assert!(read(path.with_extension("none")).is_err());
    }

    #[test]
    fn a_log_has_one_writer() {
        let path = log_in("jsonl-writer");
        let _held = open(&path).unwrap();

        let error = open(&path).unwrap_err();

        assert!(error.to_string().contains("cannot lock"), "{error}");
        assert!(
            error.to_string().contains("another process holds it"),
            "{error}"
        );
    }

    #[test]
    fn a_version_one_log_is_read_without_times_and_continued() {
        let path = log_in("jsonl-v1");
        let old = "{\"corduroy-log\":1}\n[{\"id\":1,\"source\":\"user\",\"topic\":\"a\",\"payload\":\"\"}]\n";
        fs::write(&path, old).unwrap();

        let stream = open(&path).unwrap();
        assert_eq!(stream.read(&Query::all()).unwrap()[0].time, 0);
        stream.emit(user("b")).unwrap();
        let stored = stream.read(&Query::all()).unwrap()[1].time;
        drop(stream);

        assert!(stored > 0);
        assert_eq!(
            open(&path).unwrap().read(&Query::all()).unwrap()[1].time,
            stored
        );
    }

    #[test]
    fn a_payload_that_is_json_is_stored_as_json_and_read_back_as_it_was() {
        let path = log_in("jsonl-nested");
        let payloads = [
            // As the loop writes it: nested.
            r#"{"id":"1","ok":true,"output":"a\nb"}"#,
            "[1,2]",
            "null",
            // Kept as text: not JSON, JSON written another way, and JSON that is a string.
            "",
            "side",
            r#"{ "b": 1, "a": 2 }"#,
            "1.0e3",
            r#""quoted""#,
        ];
        let stream = open(&path).unwrap();
        for payload in payloads {
            stream.emit(user("a").payload(payload)).unwrap();
        }
        let written = stream.read(&Query::all()).unwrap();
        drop(stream);

        let read = open(&path).unwrap().read(&Query::all()).unwrap();
        assert_eq!(read, written);
        let read: Vec<&str> = read.iter().map(|event| event.payload.as_str()).collect();
        assert_eq!(read, payloads);

        let text = fs::read_to_string(&path).unwrap();
        let held: Vec<Value> = text
            .lines()
            .skip(1)
            .map(|line| serde_json::from_str::<Value>(line).unwrap()[0]["payload"].clone())
            .collect();
        assert_eq!(held[0]["output"], "a\nb");
        assert_eq!(held[1], json!([1, 2]));
        assert_eq!(held[2], Value::Null);
        for (kept, payload) in held.iter().zip(payloads).skip(3) {
            assert_eq!(kept.as_str(), Some(payload));
        }
    }

    /// A log as version 2 wrote it, kept as it was: every payload a string.
    const VERSION_TWO: &str = include_str!("../tests/fixtures/version-2.jsonl");

    #[test]
    fn a_version_two_log_is_read_and_continued_as_the_newest_version() {
        let path = log_in("jsonl-v2");
        fs::write(&path, VERSION_TWO).unwrap();

        let stream = open(&path).unwrap();
        let events = stream.read(&Query::all()).unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(
            events[0].payload,
            r#"{"role":"user","parts":[{"type":"text","text":"hi"}]}"#
        );
        assert_eq!(events[2].payload, "not json");
        drop(stream);
        // Reading alone changes nothing.
        assert_eq!(fs::read_to_string(&path).unwrap(), VERSION_TWO);

        let stream = open(&path).unwrap();
        stream.emit(user("next").payload(r#"{"a":1}"#)).unwrap();
        drop(stream);

        let text = fs::read_to_string(&path).unwrap();
        // The header says what the file now holds; the old lines are as they were.
        assert_eq!(text.lines().next(), Some(r#"{"corduroy-log":5}"#));
        let old: Vec<&str> = VERSION_TWO.lines().skip(1).collect();
        let kept: Vec<&str> = text.lines().skip(1).take(old.len()).collect();
        assert_eq!(kept, old);
        assert!(text.contains(r#""payload":{"a":1}"#), "{text}");
        let again = open(&path).unwrap().read(&Query::all()).unwrap();
        assert_eq!(again.len(), 4);
        assert_eq!(again[..3], events[..]);
        assert_eq!(again[3].payload, r#"{"a":1}"#);
    }

    /// A log as version 3 wrote it, with the names of its day: the harness's own events
    /// from the source `host`, and a run ended by `turn/end`.
    const VERSION_THREE: &str = include_str!("../tests/fixtures/version-3.jsonl");

    #[test]
    fn a_version_three_log_is_read_with_its_older_names_and_continued() {
        let path = log_in("jsonl-v3");
        fs::write(&path, VERSION_THREE).unwrap();

        let stream = open(&path).unwrap();
        let events = stream.read(&Query::all()).unwrap();
        assert_eq!(events.len(), 4);
        // `host` is what the harness's source was written as, and reads as the harness's.
        assert_eq!(events[1].source, Source::Harness);
        assert_eq!(events[3].source, Source::Harness);
        // A topic is kept as it was stored: whoever looks for a run's end knows both names.
        assert_eq!(events[3].topic, "turn/end");
        drop(stream);
        // Reading alone changes nothing.
        assert_eq!(fs::read_to_string(&path).unwrap(), VERSION_THREE);

        let stream = open(&path).unwrap();
        stream
            .emit(Draft::new(Source::Harness, "run/end").payload("{}"))
            .unwrap();
        drop(stream);

        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().next(), Some(r#"{"corduroy-log":5}"#));
        let old: Vec<&str> = VERSION_THREE.lines().skip(1).collect();
        let kept: Vec<&str> = text.lines().skip(1).take(old.len()).collect();
        assert_eq!(kept, old);
        assert!(text.contains(r#""source":"harness""#), "{text}");
        assert_eq!(open(&path).unwrap().read(&Query::all()).unwrap().len(), 5);
    }

    /// A log as version 4 wrote it: the names of today, and no session held to less than the
    /// agent has.
    const VERSION_FOUR: &str = include_str!("../tests/fixtures/version-4.jsonl");

    #[test]
    fn a_version_four_log_is_marked_as_the_newest_before_it_can_hold_a_narrowed_session() {
        let path = log_in("jsonl-v4");
        fs::write(&path, VERSION_FOUR).unwrap();

        let stream = open(&path).unwrap();
        assert_eq!(stream.read(&Query::all()).unwrap().len(), 4);
        drop(stream);
        // Reading alone changes nothing.
        assert_eq!(fs::read_to_string(&path).unwrap(), VERSION_FOUR);

        let stream = open(&path).unwrap();
        let start = r#"{"with":{"grants":{"tools":[]}}}"#;
        stream
            .emit(Draft::new(Source::Harness, "session/start").payload(start))
            .unwrap();
        drop(stream);

        // What a build that reads no further than version 4 looks at first, and refuses.
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().next(), Some(r#"{"corduroy-log":5}"#));
        let old: Vec<&str> = VERSION_FOUR.lines().skip(1).collect();
        let kept: Vec<&str> = text.lines().skip(1).take(old.len()).collect();
        assert_eq!(kept, old);
        let events = open(&path).unwrap().read(&Query::all()).unwrap();
        assert_eq!(events[4].payload, start);
    }

    /// The markers removing `sessions` leave, as the harness writes them.
    fn markers(sessions: &[&str]) -> (BTreeSet<SessionId>, Vec<Draft>) {
        let drafts = sessions
            .iter()
            .map(|session| Draft::new(Source::User, "session/removed").payload(*session))
            .collect();
        (
            sessions.iter().copied().map(SessionId::new).collect(),
            drafts,
        )
    }

    #[test]
    fn removing_a_session_keeps_the_rest_and_never_reuses_an_id() {
        let path = log_in("jsonl-remove");
        let (main, side) = (SessionId::new("main"), SessionId::new("side"));
        let stream = open(&path).unwrap();
        stream.emit(user("a").session(main.clone())).unwrap();
        // One commit holding events of both sessions and of none.
        stream
            .commit([
                user("b").session(side.clone()),
                user("c").session(main),
                Draft::new(Source::Harness, "plugin/activated"),
            ])
            .unwrap();
        stream.emit(user("d").session(side.clone())).unwrap();
        drop(stream);

        let removed = remove(&path, |events| {
            assert_eq!(events.read(&Query::all()).unwrap().len(), 5);
            Ok(markers(&["side"]))
        })
        .unwrap();

        assert_eq!(removed, BTreeSet::from([side.clone()]));
        let stream = open(&path).unwrap();
        let kept: Vec<(u64, String)> = stream
            .read(&Query::all())
            .unwrap()
            .into_iter()
            .map(|event| (event.id.get(), event.topic))
            .collect();
        // What was left of each commit, then the marker after the last id the log held.
        let topics = ["a", "c", "plugin/activated", "session/removed"];
        let expected: Vec<(u64, String)> = [1, 3, 4, 6]
            .into_iter()
            .zip(topics.map(str::to_owned))
            .collect();
        assert_eq!(kept, expected);
        assert_eq!(stream.read(&Query::all().session(side)).unwrap().len(), 0);
        assert_eq!(stream.read(&Query::all()).unwrap()[3].payload, "side");
        assert_eq!(stream.emit(user("e")).unwrap().get(), 7);
        drop(stream);
        let text = fs::read_to_string(&path).unwrap();
        // The header, the two commits left (one of them shorter), the marker and `e`.
        assert_eq!(text.lines().count(), 5, "{text}");
        assert!(!beside(&path).unwrap().exists());
    }

    #[test]
    fn a_removal_that_fails_or_picks_nothing_leaves_the_log_as_it_was() {
        let path = log_in("jsonl-remove-nothing");
        let stream = open(&path).unwrap();
        stream
            .emit(user("a").session(SessionId::new("main")))
            .unwrap();
        drop(stream);
        let before = fs::read_to_string(&path).unwrap();

        let none = remove(&path, |_| Ok(markers(&[]))).unwrap();
        let error = remove(&path, |_| Err(LogError::new("no such session"))).unwrap_err();
        let held = open(&path).unwrap();
        let locked = remove(&path, |_| Ok(markers(&["main"]))).unwrap_err();
        drop(held);

        assert_eq!(none.len(), 0);
        assert_eq!(error.to_string(), "event log: no such session");
        assert!(locked.to_string().contains("cannot lock"), "{locked}");
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn files_that_are_not_a_readable_log_are_refused_untouched() {
        let cases = [
            ("notes", "shopping list", "not a corduroy log"),
            ("foreign", "{\"other\":1}\n", "not a corduroy log"),
            ("future", "{\"corduroy-log\":6}\n", "schema version 6"),
            ("corrupt", "{\"corduroy-log\":1}\nnot json\n", "line 2 of"),
            (
                "backwards",
                "{\"corduroy-log\":2}\n[{\"id\":2,\"source\":\"user\",\"topic\":\"a\",\"payload\":\"\"}]\n\
                 [{\"id\":2,\"source\":\"user\",\"topic\":\"a\",\"payload\":\"\"}]\n",
                "does not follow #2",
            ),
        ];
        for (name, contents, expected) in cases {
            let path = log_in(&format!("jsonl-{name}"));
            fs::write(&path, contents).unwrap();

            let error = open(&path).unwrap_err().to_string();

            assert!(error.contains(expected), "{name}: {error}");
            assert_eq!(fs::read_to_string(&path).unwrap(), contents, "{name}");
        }
    }
}
