//! A folder as the durable log behind an event stream: one file for the workspace and one
//! for each session, read when asked for.
//!
//! **A prototype** (C21 and C13 in `docs/open-questions.md`; `docs/prototypes.md`, X11, says
//! what it found). That the second store is a folder is decided, and it is one of the
//! proofs the freeze waits on: that the core's [`Log`] is enough for a store that is not
//! the one file. What such a store hands the stream when it is opened, and what a session's
//! file is called, are not decided, and this crate is one form of each to try them with.
//! It is in no agent file and not in the `Standard`; nothing here is promised.
//!
//! ```text
//! workspace/
//!   lock              held while the log is open: a log has one writer
//!   workspace.jsonl   events of no session, and each session's start
//!   last.jsonl        the last commit, whole
//!   sessions/
//!     s-main.jsonl    the events of the session `main`
//!     s-main%2F1.jsonl
//! ```
//!
//! Every file is a JSON Lines log as `corduroy-jsonl` writes one (a header, then a line for
//! each commit), holding the part of each commit that belongs there, so ids rise along a
//! file and skip what went elsewhere. To the stream it is one log with one order of ids.
//!
//! **A commit is whole.** A commit may touch several files (a session's start goes to the
//! workspace file, what follows to the session's), and must be stored whole or not at all.
//! So it is written first to `last.jsonl`, in one step: from then on it is stored. Then
//! each file is given its part. A crash between the two leaves the files behind, and
//! opening the folder puts the last commit into the files that lack it. A file that cannot
//! be written once the commit is stored does not fail that commit, which is stored; it
//! fails the next one, which cannot be while the last is not in its files.
//!
//! **Opening hands over the workspace file only.** The stream holds the events of no
//! session and each session's start, and is told where numbering carries on
//! ([`EventStream::continuing`]). Everything else is read from a session's file when a
//! read asks for it ([`Log::read`]). This is the strictest of the forms C21 lists, chosen
//! because it shows every place that reads from memory what is no longer there.
//!
//! **A session's file is named after its id, encoded** (C13): `s-` and then the id, with
//! every byte but `a` to `z`, `0` to `9`, `-` and `_` written as `%` and two hexadecimal
//! digits. Capitals are encoded, so two ids that differ in case are two files where the file
//! system does not tell case apart, and the prefix keeps a name such as `con` from being one
//! Windows reserves. An id whose name would be longer than a file name may be is refused,
//! and with it the commit, which closes the stream: a store has no earlier point to refuse
//! an id at.
//!
//! **Removing a session deletes a file.** [`remove`] stores the markers as a commit, which
//! decides the removal, then deletes the files and takes the sessions' starts out of the
//! workspace file. Opening the folder finishes a removal a crash interrupted. To do that
//! the store reads the markers, so it knows two topics of the loop's, [`SESSION_START`] and
//! [`SESSION_REMOVED`], and the marker's payload.
//!
//! ```
//! # let folder = std::env::temp_dir().join(format!("corduroy-folder-doc-{}", std::process::id()));
//! # drop(std::fs::remove_dir_all(&folder));
//! use corduroy_core::{Draft, Query, SessionId, Source};
//!
//! let main = SessionId::new("main");
//! let stream = corduroy_folder::open(&folder)?;
//! stream.emit(Draft::new(Source::User, "message").session(main.clone()).payload("hi"))?;
//! drop(stream);
//!
//! // Later: the stream holds nothing of the session, and a read finds it in its file.
//! let stream = corduroy_folder::open(&folder)?;
//! assert!(stream.is_empty());
//! assert_eq!(stream.read(&Query::first(10).session(main))?.len(), 1);
//! assert_eq!(stream.emit(Draft::new(Source::User, "message"))?.get(), 2);
//! # drop(stream);
//! # drop(std::fs::remove_dir_all(&folder));
//! # Ok::<(), corduroy_core::LogError>(())
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use corduroy_core::{Draft, Event, EventId, EventStream, Log, LogError, Query, SessionId, Source};
use corduroy_jsonl::line;
use serde_json::Value;

/// Topic of the event that begins a session, as the loop writes it. Those whose source is `harness`
/// are kept in the workspace file, which is thereby the list of sessions.
pub const SESSION_START: &str = "session/start";

/// Topic of the marker a removed session leaves, as the loop writes it. Its payload names
/// the session (`{"session"}`).
pub const SESSION_REMOVED: &str = "session/removed";

/// The longest name a session's file may have, in bytes: what the file systems of the
/// platforms promised all take.
pub const MAX_NAME: usize = 255;

const WORKSPACE: &str = "workspace.jsonl";
const LAST: &str = "last.jsonl";
const LOCK: &str = "lock";
const SESSIONS: &str = "sessions";
/// What a file is called while it is written, before it takes its name in one step.
const NEW: &str = ".new";

/// Open the workspace in `folder`, creating it if it does not exist, as an event stream.
///
/// The stream holds the workspace file. Every later commit is stored in the folder first,
/// and what the stream does not hold is read from the folder when asked for.
///
/// # Errors
///
/// As [`FolderLog::open`].
pub fn open(folder: impl AsRef<Path>) -> Result<EventStream, LogError> {
    let (log, opened) = FolderLog::open(folder)?;
    Ok(opened.stream().with_log(log))
}

/// What opening a folder read back: what to hand the stream, and where it carries on.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Opened {
    /// The events of the workspace file: those of no session, and each session's start.
    pub events: Vec<Event>,
    /// The last event stored, which may be in a session's file and so not among `events`.
    pub last: EventId,
    /// When the last commit was stored, in milliseconds since the Unix epoch.
    pub time: u64,
    /// How many session files the store has read, counted from now on: what a read cost.
    pub reads: Arc<AtomicUsize>,
}

impl Opened {
    /// A stream holding what was handed over, numbering on from the last event stored. It
    /// has no log yet: give it the [`FolderLog`] with [`EventStream::with_log`].
    #[must_use]
    pub fn stream(&self) -> EventStream {
        EventStream::load(self.events.iter().cloned()).continuing(self.last, self.time)
    }
}

/// A folder holding a workspace file and a file for each session. See the
/// [crate documentation](crate).
pub struct FolderLog {
    folder: PathBuf,
    /// Held while the log is open.
    _lock: File,
    /// The id of the last event stored, to check that commits arrive in order.
    last: u64,
    /// The last commit, while some file may not hold its part of it yet.
    pending: Vec<Event>,
    /// The id of the last event each file holds, for the files read or written so far.
    ends: BTreeMap<PathBuf, u64>,
    /// How many session files were read.
    reads: Arc<AtomicUsize>,
}

impl fmt::Debug for FolderLog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FolderLog")
            .field("folder", &self.folder)
            .field("last", &self.last)
            .finish_non_exhaustive()
    }
}

fn fail(what: &str, path: &Path, error: &dyn fmt::Display) -> LogError {
    LogError::new(format!("{what} {}: {error}", path.display()))
}

/// The file a session's events are kept in, by name. See the [crate documentation](crate).
///
/// # Errors
///
/// Returns a [`LogError`] if the name would be longer than [`MAX_NAME`] bytes.
pub fn file_name(session: &SessionId) -> Result<String, LogError> {
    let mut name = String::from("s-");
    for byte in session.as_str().bytes() {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_' {
            name.push(char::from(byte));
        } else {
            name.push('%');
            for digit in [byte >> 4, byte & 0xF] {
                let digit = char::from_digit(u32::from(digit), 16).unwrap_or('0');
                name.push(digit.to_ascii_uppercase());
            }
        }
    }
    name.push_str(".jsonl");
    if name.len() > MAX_NAME {
        return Err(LogError::new(format!(
            "the session id `{session}` is too long to name a file: {} bytes, and a name \
             holds {MAX_NAME}",
            name.len()
        )));
    }
    Ok(name)
}

/// The session whose file an event is kept in, or `None` for the workspace file: an event
/// of no session, and a session's start whose source is `harness`.
fn place(event: &Event) -> Option<&SessionId> {
    let start = event.topic == SESSION_START && event.source == Source::Harness;
    event.session.as_ref().filter(|_| !start)
}

/// Make a file's name in the directory holding `path` survive a crash.
#[cfg(unix)]
fn sync_directory(path: &Path) {
    if let Some(directory) = path.parent().and_then(|parent| File::open(parent).ok()) {
        drop(directory.sync_all());
    }
}

/// Elsewhere a directory cannot be opened to be synced, and the name is the file system's
/// to keep.
#[cfg(not(unix))]
const fn sync_directory(_path: &Path) {}

/// The commits the file at `path` holds, oldest first; none if there is no such file. A
/// last line a crash left unfinished is not read, and is cut off if `repair` says so, as
/// it must be before the file is written to again.
fn commits(path: &Path, repair: bool) -> Result<Vec<Vec<Event>>, LogError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(fail("cannot read", path, &error)),
    };
    let kept = bytes
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |newline| newline + 1);
    let (whole, torn) = bytes.split_at_checked(kept).unwrap_or((&[], &bytes));
    if repair && !torn.is_empty() {
        OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|file| file.set_len(kept as u64).and_then(|()| file.sync_data()))
            .map_err(|error| fail("cannot repair", path, &error))?;
    }
    let whole = str::from_utf8(whole).map_err(|error| fail("cannot read", path, &error))?;
    let mut lines = whole.lines();
    let Some(header) = lines.next() else {
        return Ok(Vec::new());
    };
    line::version(header).map_err(|error| fail("cannot use", path, &error))?;
    let mut commits = Vec::new();
    let mut last = 0;
    for (number, text) in lines.enumerate() {
        let commit = line::read(text, last)
            .map_err(|error| fail(&format!("line {} of", number + 2), path, &error))?;
        last = commit.last().map_or(last, |event| event.id.get());
        commits.push(commit);
    }
    Ok(commits)
}

/// The text of a file holding `commits`: the header, then a line for each.
fn text_of<'commits>(commits: impl IntoIterator<Item = &'commits [Event]>) -> String {
    let mut text = format!("{}\n", line::header());
    for commit in commits {
        text.push_str(&line::write(commit));
        text.push('\n');
    }
    text
}

/// Add `batch` to the file at `path` as one line, with one write, starting the file with
/// its header if it is new, and have it on the device before returning.
fn append(path: &Path, batch: &[Event]) -> Result<(), LogError> {
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .map_err(|error| fail("cannot open", path, &error))?;
    let new = file
        .metadata()
        .map_err(|error| fail("cannot read", path, &error))?
        .len()
        == 0;
    let text = if new {
        text_of([batch])
    } else {
        format!("{}\n", line::write(batch))
    };
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_data())
        .map_err(|error| fail("cannot store a commit in", path, &error))?;
    if new {
        sync_directory(path);
    }
    Ok(())
}

/// Put `text` at `path` in one step: a crash leaves the file as it was or as `text`.
fn replace(path: &Path, text: &str) -> Result<(), LogError> {
    let mut name = path.as_os_str().to_owned();
    name.push(NEW);
    let new = PathBuf::from(name);
    File::create(&new)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())
                .and_then(|()| file.sync_data())
        })
        .map_err(|error| fail("cannot write", &new, &error))?;
    fs::rename(&new, path).map_err(|error| fail("cannot put in place", path, &error))?;
    sync_directory(path);
    Ok(())
}

/// The id of the first event the file at `path` holds, if it holds one, read without
/// reading the rest.
fn first_id(path: &Path) -> Option<u64> {
    let file = File::open(path).ok()?;
    let second = BufReader::new(file).lines().nth(1)?.ok()?;
    line::read(&second, 0)
        .ok()?
        .first()
        .map(|event| event.id.get())
}

impl FolderLog {
    /// Open the workspace in `folder`, creating it if it does not exist, and read back its
    /// workspace file.
    ///
    /// A last commit that a crash kept from some of its files is put into them, and a
    /// removal a crash interrupted is finished.
    ///
    /// # Errors
    ///
    /// Returns a [`LogError`] if the folder cannot be made, read or locked (another writer
    /// has it), or holds a file that is not a log `corduroy-jsonl` reads.
    pub fn open(folder: impl AsRef<Path>) -> Result<(Self, Opened), LogError> {
        let folder = folder.as_ref().to_owned();
        let sessions = folder.join(SESSIONS);
        fs::create_dir_all(&sessions).map_err(|error| fail("cannot make", &sessions, &error))?;
        let lock_path = folder.join(LOCK);
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|error| fail("cannot open", &lock_path, &error))?;
        lock.try_lock()
            .map_err(|error| fail("cannot lock", &folder, &error))?;
        let reads = Arc::new(AtomicUsize::new(0));
        let mut log = Self {
            folder,
            _lock: lock,
            last: 0,
            pending: Vec::new(),
            ends: BTreeMap::new(),
            reads: Arc::clone(&reads),
        };
        // The last commit is stored whether or not its files hold it yet.
        let last: Vec<Event> = commits(&log.folder.join(LAST), false)?
            .into_iter()
            .flatten()
            .collect();
        log.pending.clone_from(&last);
        log.settle()?;
        log.finish_removals()?;
        let events: Vec<Event> = commits(&log.workspace(), true)?
            .into_iter()
            .flatten()
            .collect();
        let end = last.last().or_else(|| events.last());
        let (id, time) = end.map_or((0, 0), |event| (event.id.get(), event.time));
        log.last = id;
        reads.store(0, Ordering::SeqCst);
        let opened = Opened {
            events,
            last: EventId::new(id),
            time,
            reads,
        };
        Ok((log, opened))
    }

    fn workspace(&self) -> PathBuf {
        self.folder.join(WORKSPACE)
    }

    /// Where the events `place` puts in one file are kept.
    fn path_of(&self, session: Option<&SessionId>) -> Result<PathBuf, LogError> {
        match session {
            Some(session) => Ok(self.folder.join(SESSIONS).join(file_name(session)?)),
            None => Ok(self.workspace()),
        }
    }

    /// The commits of a session's file, counted as one file read.
    fn session_commits(&self, path: &Path, repair: bool) -> Result<Vec<Vec<Event>>, LogError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        commits(path, repair)
    }

    /// The id of the last event the file at `path` holds, which is read once to learn it
    /// and cut where a crash left a line unfinished.
    fn end_of(&mut self, path: &Path) -> Result<u64, LogError> {
        if let Some(end) = self.ends.get(path) {
            return Ok(*end);
        }
        let held = self.session_commits(path, true)?;
        let end = held
            .iter()
            .flatten()
            .last()
            .map_or(0, |event| event.id.get());
        self.ends.insert(path.to_owned(), end);
        Ok(end)
    }

    /// Give each file the part of the last commit it does not hold yet.
    fn settle(&mut self) -> Result<(), LogError> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let mut parts: Vec<(PathBuf, Vec<Event>)> = Vec::new();
        for event in &self.pending {
            let path = self.path_of(place(event))?;
            match parts.iter_mut().find(|(of, _)| *of == path) {
                Some((_, part)) => part.push(event.clone()),
                None => parts.push((path, vec![event.clone()])),
            }
        }
        for (path, part) in parts {
            let end = self.end_of(&path)?;
            let behind: Vec<Event> = part
                .into_iter()
                .filter(|event| event.id.get() > end)
                .collect();
            if let Some(last) = behind.last() {
                append(&path, &behind)?;
                self.ends.insert(path, last.id.get());
            }
        }
        self.pending.clear();
        Ok(())
    }

    /// Finish every removal the workspace file records: for each marker, delete the
    /// session's file if it holds what was there before the marker, and take the session's
    /// earlier start out of the workspace file. Nothing is done where nothing is left to do.
    fn finish_removals(&mut self) -> Result<(), LogError> {
        let workspace = self.workspace();
        let held = commits(&workspace, true)?;
        let mut removed: BTreeMap<SessionId, u64> = BTreeMap::new();
        // Only a person removes a session: an add-on's event on this topic is not a marker.
        let markers = held
            .iter()
            .flatten()
            .filter(|event| event.topic == SESSION_REMOVED && event.source == Source::User);
        for marker in markers {
            let payload: Option<Value> = serde_json::from_str(&marker.payload).ok();
            let session = payload
                .as_ref()
                .and_then(|payload| payload.get("session"))
                .and_then(Value::as_str);
            if let Some(session) = session {
                removed.insert(SessionId::new(session), marker.id.get());
            }
        }
        for (session, marker) in &removed {
            let path = self.path_of(Some(session))?;
            if first_id(&path).is_some_and(|first| first < *marker) {
                fs::remove_file(&path).map_err(|error| fail("cannot remove", &path, &error))?;
                sync_directory(&path);
                self.ends.remove(&path);
            }
        }
        let gone = |event: &Event| {
            let marker = event.session.as_ref().and_then(|id| removed.get(id));
            marker.is_some_and(|marker| event.id.get() < *marker)
        };
        if held.iter().flatten().any(gone) {
            let kept: Vec<Vec<Event>> = held
                .into_iter()
                .map(|commit| commit.into_iter().filter(|event| !gone(event)).collect())
                .filter(|commit: &Vec<Event>| !commit.is_empty())
                .collect();
            replace(&workspace, &text_of(kept.iter().map(Vec::as_slice)))?;
        }
        self.ends.remove(&workspace);
        Ok(())
    }

    /// The files of sessions that may hold an event after `after`: the one session's, or
    /// every file there is but those known to end at or before it.
    fn files(&self, session: Option<&SessionId>, after: u64) -> Result<Vec<PathBuf>, LogError> {
        if let Some(session) = session {
            return Ok(vec![self.path_of(Some(session))?]);
        }
        let folder = self.folder.join(SESSIONS);
        let entries =
            fs::read_dir(&folder).map_err(|error| fail("cannot read", &folder, &error))?;
        let mut files = Vec::new();
        for entry in entries {
            let path = entry
                .map_err(|error| fail("cannot read", &folder, &error))?
                .path();
            let behind = self.ends.get(&path).is_some_and(|end| *end <= after);
            if !behind
                && path
                    .extension()
                    .is_some_and(|extension| extension == "jsonl")
            {
                files.push(path);
            }
        }
        Ok(files)
    }
}

impl Log for FolderLog {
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
            // An id that names no file refuses the commit before anything is written.
            self.path_of(place(event))?;
        }
        if batch.is_empty() {
            return Ok(());
        }
        // The commit before this one is in `last.jsonl` alone until its files hold it.
        self.settle()?;
        replace(&self.folder.join(LAST), &text_of([batch]))?;
        // Stored. What is left is putting it where it is read from, which a later commit,
        // or the next opening, does again if it fails here.
        self.last = last;
        self.pending = batch.to_vec();
        drop(self.settle());
        Ok(())
    }

    fn read(
        &mut self,
        query: &Query,
        keep: &dyn Fn(&Event) -> bool,
    ) -> Result<Vec<Event>, LogError> {
        // What is still pending the stream holds: it was committed through it.
        drop(self.settle());
        let after = query.after.get();
        let mut found = Vec::new();
        for path in self.files(query.session.as_ref(), after)? {
            let held = self.session_commits(&path, false)?;
            let end = held.iter().flatten().last().map(|event| event.id.get());
            if let Some(end) = end {
                self.ends.insert(path, end);
            }
            found.extend(
                held.into_iter()
                    .flatten()
                    .filter(|event| event.id.get() > after && query.selects(event) && keep(event)),
            );
        }
        found.sort_by_key(|event| event.id);
        found.truncate(query.limit);
        Ok(found)
    }
}

/// Take whole sessions out of the workspace in `folder`, between runs: nothing may have it
/// open.
///
/// `choose` is given the workspace as a stream and returns the sessions to remove and the
/// events recording their removal (a marker for each, as `corduroy_harness::removal` gives
/// them). The markers are stored as one commit, which decides the removal; then each
/// session's file is deleted and its start taken out of the workspace file. Nothing is
/// written if `choose` picks no session.
///
/// Returns the sessions removed.
///
/// # Errors
///
/// Returns a [`LogError`] if the folder cannot be opened as [`FolderLog::open`] would, if
/// `choose` fails, or if the markers cannot be stored; the workspace is then as it was. An
/// error after that leaves the removal decided, and the next opening finishes it.
pub fn remove(
    folder: impl AsRef<Path>,
    choose: impl FnOnce(&EventStream) -> Result<(BTreeSet<SessionId>, Vec<Draft>), LogError>,
) -> Result<BTreeSet<SessionId>, LogError> {
    let folder = folder.as_ref();
    let stream = open(folder)?;
    let (removed, markers) = choose(&stream)?;
    if removed.is_empty() {
        return Ok(removed);
    }
    stream.commit(markers)?;
    // The lock goes with the stream, and opening the folder finishes what was decided.
    drop(stream);
    drop(FolderLog::open(folder)?);
    Ok(removed)
}
