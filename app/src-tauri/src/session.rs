//! Crash-safe show sessions. Each show gets a folder with a copy of the quiz and
//! an append-only journal of accepted commands, synced to disk on every write.
//! Replaying the journal on the quiz copy rebuilds the show exactly.
//!
//! The journal is opened for plain writing, not in append mode: on Windows an
//! append-mode handle lacks the write-data access that truncating needs
//! (Rust std, `library/std/src/sys/fs/windows.rs`, `get_access_mode`), and
//! truncating is how a torn line is cut off on resume and a failed write is
//! taken back. Every line is written at the end of the whole lines instead.

use crate::app_log;
use quiz_core::{Game, Quiz, QuizJsonError, ShapeChange, ShowPosition, Stamped};
use quiz_file::{Context, FileAction, QuizFileError};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const QUIZ_FILE: &str = "quiz.json";
const META_FILE: &str = "meta.json";
const JOURNAL_FILE: &str = "journal.jsonl";
/// Marks a show the quizmaster ended (`Session::end`), until it is resumed.
const ENDED_FILE: &str = "ended";
/// Where the journal is kept as it was each time resuming cut a torn last
/// line off it (`torn/journal-1.jsonl`, `-2`, ...).
const TORN_DIR: &str = "torn";
/// A UTF-8 byte order mark, which an editor may put at the start of a file.
const BOM: &[u8] = b"\xEF\xBB\xBF";

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SessionMeta {
    pub quiz_title: String,
    pub source_path: Option<String>,
    pub started_ms: u64,
    /// Folder with the quiz's unpacked media (see the quiz-file crate).
    #[serde(default)]
    pub media_root: Option<String>,
    /// The `RULES_VERSION` the show began under; 0 for a show from before it was kept.
    #[serde(default)]
    pub rules_version: u32,
}

impl SessionMeta {
    /// Whether replaying the show's journal may give another show than the
    /// one it recorded: it began under rules from before
    /// `REPLAYS_AS_PLAYED_FROM`, or under a newer app's.
    pub fn rules_changed(&self) -> bool {
        !(quiz_core::REPLAYS_AS_PLAYED_FROM..=quiz_core::RULES_VERSION).contains(&self.rules_version)
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub meta: SessionMeta,
    pub command_count: usize,
    /// How the show was done with, if it was: starting another one then
    /// loses nothing worth asking about, though it can still be resumed.
    /// None for a show that stopped mid-way (a crash, the app closed).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub finished: Option<ShowFinish>,
    /// Where the show stands (`Game::position`); none when the show's copy
    /// of the quiz does not read (resuming it says why).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub position: Option<ShowPosition>,
    /// The quiz file the show began from (`SessionMeta::source_path`) was
    /// saved with changes since, which the show can take as it resumes
    /// (`Command::TakeQuiz`); none when it reads as the show's quiz, is
    /// gone or does not read.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub edited: Option<QuizEdited>,
}

/// The quiz file of a show that can be resumed has changes the show does
/// not have (`SessionSummary::edited`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct QuizEdited {
    /// Why the show cannot take them (`Quiz::shape_change`); none when it can.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub refused: Option<ShapeChange>,
}

/// The quiz in the file `meta` names, if it reads and differs from the
/// show's `quiz`, and how the show could take it. A network path is not
/// looked at: Windows could sign in to its server just to look it up
/// (`quiz_file::network_or_device`).
fn edited(quiz: &Quiz, meta: &SessionMeta) -> Option<QuizEdited> {
    let source = meta.source_path.as_deref().filter(|source| !quiz_file::network_or_device(source))?;
    let saved = quiz_file::inspect(Path::new(source)).ok()?.read.quiz;
    (saved != *quiz).then(|| QuizEdited { refused: quiz.shape_change(&saved) })
}

/// How a show was done with (`SessionSummary::finished`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum ShowFinish {
    /// The quizmaster ended it (End show).
    Ended,
    /// It played to its end: the last slide is done.
    PlayedOut,
}

pub struct Session {
    /// The session's folder.
    dir: PathBuf,
    journal: File,
    /// Bytes of whole, accepted lines in the journal.
    len: u64,
    /// A failed write could not be taken back; nothing more may be appended.
    broken: bool,
    /// Resuming could not cut the torn last line off (`resume_latest`), so
    /// the next append cuts it first: a line written over it could leave
    /// some of it after the new line.
    torn_left: bool,
    /// The journal's file was deleted or replaced while the show ran
    /// (`check_journal`): lines still go to the open file, which no resume
    /// reads.
    gone: bool,
}

/// Why the last show cannot be read or resumed.
#[derive(Debug, thiserror::Error)]
pub enum ResumeError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("meta.json: {0}")]
    Meta(#[from] serde_json::Error),
    /// The show's copy of the quiz does not read, such as one from a newer app.
    #[error(transparent)]
    Quiz(#[from] QuizJsonError),
    /// Line `line` (from 1) of the journal is whole but does not read as a
    /// command: a newer app wrote it, or the disk damaged it. Replaying
    /// without it would rebuild another show, so the show is not resumed
    /// and its journal is left as it is.
    #[error("line {line} of the show's journal does not read")]
    Damaged { line: usize },
}

/// Why a command was not journaled, so it must be rejected.
#[derive(Debug, thiserror::Error)]
pub enum NotSaved {
    #[error(transparent)]
    Io(#[from] io::Error),
    /// An earlier write failed and could not be taken back, so nothing more
    /// is appended until the show is resumed. Resuming cuts a torn line off;
    /// a line that was written whole (only syncing it failed) stays and is
    /// replayed, although the command was refused.
    #[error("the journal could not be repaired after a failed write")]
    Broken,
}

/// A session reopened after a restart, with everything needed to rebuild the show.
pub struct Resumed {
    pub session: Session,
    pub quiz: Quiz,
    pub journal: Vec<Stamped>,
    pub meta: SessionMeta,
    /// Why the torn last line could not be cut off, if it could not: the
    /// show resumes all the same, and the next append cuts it first.
    pub not_cut: Option<io::Error>,
}

impl Session {
    /// Starts a new session folder under `root`.
    pub fn create(root: &Path, quiz: &Quiz, meta: &SessionMeta) -> Result<Session, QuizFileError> {
        let dir = new_dir(root, meta.started_ms)?;
        // A power cut must not lose the new folder (or a sessions folder made
        // just now) or the journal's entry in it, only their unsynced data.
        for created in root.parent().into_iter().chain([root]) {
            quiz_file::sync_dir(created)?;
        }
        // The quiz last: a folder without it is a show that did not start
        // (`latest_dir`). The journal is on disk before it, so a show that
        // has its quiz and no journal lost it (`read_journal`).
        write_json(&dir.join(META_FILE), meta)?;
        let path = dir.join(JOURNAL_FILE);
        let journal = open_journal(&path).context(FileAction::Write, &path)?;
        quiz_file::sync_dir(&dir)?;
        write_json(&dir.join(QUIZ_FILE), quiz)?;
        quiz_file::sync_dir(&dir)?;
        let len = journal.metadata().context(FileAction::Read, &path)?.len();
        Ok(Session { dir, journal, len, broken: false, torn_left: false, gone: false })
    }

    /// Reopens the most recent session for appending, with its quiz and journal.
    pub fn resume_latest(root: &Path) -> Result<Option<Resumed>, ResumeError> {
        let Some(dir) = latest_dir(root)? else { return Ok(None) };
        let quiz = Quiz::from_json(&fs::read_to_string(dir.join(QUIZ_FILE))?)?;
        let meta = read_meta(&dir)?;
        let path = dir.join(JOURNAL_FILE);
        let (journal, kept) = read_journal(&path)?;
        // A torn last line, which no window ever saw, is cut off so new
        // commands start on a clean line. The journal as it was is kept
        // aside first if it can be: it is only there to look into, so a
        // full disk does not stop the show from resuming.
        let torn = fs::metadata(&path).is_ok_and(|journal| journal.len() > kept);
        if torn {
            if let Err(e) = keep_aside(&path, &dir) {
                app_log::note(&format!("the torn journal {} was not kept aside: {e}", path.display()));
            }
        }
        // A full disk does not stop it either when cutting fails: the
        // commands before the torn line are whole, and the next append
        // cuts it first (`torn_left`).
        let mut file = open_journal(&path)?;
        let not_cut = if torn { cut(&mut file, kept).err() } else { None };
        if let Some(e) = &not_cut {
            app_log::note(&format!("the torn line of {} was not cut off: {e}", path.display()));
        }
        let session = Session { dir, journal: file, len: kept, broken: false, torn_left: not_cut.is_some(), gone: false };
        Ok(Some(Resumed { session, quiz, journal, meta, not_cut }))
    }

    pub fn latest_summary(root: &Path) -> Result<Option<SessionSummary>, ResumeError> {
        let Some(dir) = latest_dir(root)? else { return Ok(None) };
        let meta = read_meta(&dir)?;
        let journal = read_journal(&dir.join(JOURNAL_FILE))?.0;
        let game = replayed(&dir, &meta, &journal);
        let finished = if dir.join(ENDED_FILE).exists() {
            Some(ShowFinish::Ended)
        } else {
            game.as_ref().is_some_and(Game::is_over).then_some(ShowFinish::PlayedOut)
        };
        let edited = game.as_ref().and_then(|game| edited(game.quiz(), &meta));
        Ok(Some(SessionSummary { meta, command_count: journal.len(), finished, position: game.as_ref().map(Game::position), edited }))
    }

    /// Whether the latest session under `root` is a show not done with
    /// (`SessionSummary::finished` is none), which a new show would put out
    /// of Resume's reach. As `latest_summary` reads it, without looking at
    /// the show's quiz file, and an ended show is not replayed.
    pub fn latest_unfinished(root: &Path) -> Result<bool, ResumeError> {
        let Some(dir) = latest_dir(root)? else { return Ok(false) };
        let meta = read_meta(&dir)?;
        let journal = read_journal(&dir.join(JOURNAL_FILE))?.0;
        if dir.join(ENDED_FILE).exists() {
            return Ok(false);
        }
        Ok(!replayed(&dir, &meta, &journal).as_ref().is_some_and(Game::is_over))
    }

    /// The show resumed (`resume_latest`, then its recovery journaled or
    /// refused, to be tried again): an ended show is no longer done with,
    /// so its end mark goes. Only once the resume worked, so one that
    /// failed leaves the show ended and the next start does not ask to
    /// give it up.
    pub fn resumed(&self) {
        match fs::remove_file(self.dir.join(ENDED_FILE)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => app_log::note(&format!("the end mark of {} stays: {e}", self.dir.display())),
            _ => {}
        }
    }

    /// The meta of the latest session under `root`, if any.
    pub fn latest_meta(root: &Path) -> Result<Option<SessionMeta>, ResumeError> {
        latest_dir(root)?.map(|dir| read_meta(&dir)).transpose()
    }

    /// Keeps `meta` in place of the show's: once the show took its quiz
    /// as edited (`Command::TakeQuiz`), whose media are in another folder.
    pub fn rewrite_meta(&self, meta: &SessionMeta) -> Result<(), QuizFileError> {
        write_json(&self.dir.join(META_FILE), meta)
    }

    /// The quizmaster ended the show (End show): marked on disk, so the
    /// next show starts without asking to give it up (`SessionSummary::finished`).
    pub fn end(self) -> Result<(), QuizFileError> {
        quiz_file::write_atomic(&self.dir.join(ENDED_FILE), b"")
    }

    /// Whether a torn line that resuming could not cut off is still there,
    /// to be cut off before the next append.
    pub fn torn_left(&self) -> bool {
        self.torn_left
    }

    /// Looks whether the journal's file is still the one the show writes
    /// to, and says why not when it is not: deleted (by a cleaning tool, an
    /// antivirus or by hand) or another file put in its place. Appends
    /// still work then, but no resume would read them. Once gone, it stays
    /// gone for the show (`journal_gone`).
    pub fn check_journal(&mut self) -> Option<NotSaved> {
        if !self.gone {
            self.gone = names_other_file(&self.journal, &self.dir.join(JOURNAL_FILE));
        }
        self.journal_gone()
    }

    /// Why the show is not saved where a resume reads it, once
    /// `check_journal` found its journal gone.
    pub fn journal_gone(&self) -> Option<NotSaved> {
        let path = self.dir.join(JOURNAL_FILE);
        self.gone.then(|| NotSaved::Io(io::Error::new(io::ErrorKind::NotFound, format!("the show's journal {} was deleted", path.display()))))
    }

    /// Lets appends work again after `break_for_test`.
    #[cfg(test)]
    pub fn repair_for_test(&mut self) {
        self.broken = false;
    }

    /// Makes every later append fail, as after a write that could not be taken back.
    #[cfg(test)]
    pub fn break_for_test(&mut self) {
        self.broken = true;
    }

    /// Appends one accepted command and waits until it is on disk. On an
    /// error the command is not in the journal and must be rejected.
    pub fn append(&mut self, stamped: &Stamped) -> Result<(), NotSaved> {
        if self.broken {
            return Err(NotSaved::Broken);
        }
        let mut line = serde_json::to_string(stamped).map_err(io::Error::from)?;
        line.push('\n');
        append_past_torn(&mut self.journal, &mut self.len, &mut self.torn_left, line.as_bytes()).inspect_err(|e| {
            if let AppendError::Unrepaired(_) = e {
                self.broken = true;
            }
        }).map_err(|e| NotSaved::Io(e.into_io()))
    }
}

/// Copies the journal at `path` into the session's `TORN_DIR`, under a name
/// no earlier copy has.
fn keep_aside(path: &Path, dir: &Path) -> io::Result<PathBuf> {
    let torn = dir.join(TORN_DIR);
    fs::create_dir_all(&torn)?;
    let mut number = 1u32;
    loop {
        let copy = torn.join(format!("journal-{number}.jsonl"));
        match OpenOptions::new().write(true).create_new(true).open(&copy) {
            Ok(mut file) => {
                io::copy(&mut File::open(path)?, &mut file)?;
                // On disk before the journal is cut, so a crash in between
                // loses neither: the copy, its name in `TORN_DIR` and that
                // folder's name in the session's.
                file.sync_all()?;
                sync_dir(&torn)?;
                sync_dir(dir)?;
                return Ok(copy);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(e) => return Err(e),
        }
    }
}

/// The show in `dir` as its journal leaves it; none when its quiz copy
/// does not read (it did not play to its end, and resuming it says why).
fn replayed(dir: &Path, meta: &SessionMeta, journal: &[Stamped]) -> Option<Game> {
    let quiz = fs::read_to_string(dir.join(QUIZ_FILE)).ok().and_then(|json| Quiz::from_json(&json).ok())?;
    Some(Game::replay(quiz, journal, meta.rules_version))
}

fn read_meta(dir: &Path) -> Result<SessionMeta, ResumeError> {
    Ok(serde_json::from_str(&fs::read_to_string(dir.join(META_FILE))?)?)
}

/// Whether `path` no longer names the open `file`: nothing is there, or
/// (where the system tells files apart) another file. A path that cannot be
/// looked at for another reason is taken as still there.
fn names_other_file(file: &File, path: &Path) -> bool {
    match fs::metadata(path) {
        Err(e) => e.kind() == io::ErrorKind::NotFound,
        Ok(named) => other_file(file, &named),
    }
}

#[cfg(unix)]
fn other_file(file: &File, named: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    file.metadata().is_ok_and(|open| (open.dev(), open.ino()) != (named.dev(), named.ino()))
}

/// On Windows (where the journal is open with FILE_SHARE_DELETE) a deleted
/// journal is seen once its name is gone, which recent versions do at once;
/// std gives no stable file id there, so a file put in its place is not
/// told apart.
#[cfg(not(unix))]
fn other_file(_file: &File, _named: &fs::Metadata) -> bool {
    false
}

/// Opens a journal for writing (and creates it), without append mode: see the module comment.
fn open_journal(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)
}

/// What the journal is written to; tests use a file that fails on purpose.
trait JournalFile {
    /// Writes `line` starting at byte `at`.
    fn write_at(&mut self, at: u64, line: &[u8]) -> io::Result<()>;
    fn sync(&mut self) -> io::Result<()>;
    fn truncate(&mut self, len: u64) -> io::Result<()>;
}

impl JournalFile for File {
    fn write_at(&mut self, at: u64, line: &[u8]) -> io::Result<()> {
        // After a failed write the position is past the whole lines, so it is set every time.
        self.seek(SeekFrom::Start(at))?;
        self.write_all(line)
    }

    fn sync(&mut self) -> io::Result<()> {
        self.sync_data()
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.set_len(len)
    }
}

#[derive(Debug)]
enum AppendError {
    /// The line is not in the journal; the journal is as before.
    Failed(io::Error),
    /// The line could not be taken back off; the journal may end in a torn line.
    Unrepaired(io::Error),
}

impl AppendError {
    fn into_io(self) -> io::Error {
        match self {
            AppendError::Failed(e) | AppendError::Unrepaired(e) => e,
        }
    }
}

/// Cuts the journal back to its first `len` bytes, on disk.
fn cut(file: &mut impl JournalFile, len: u64) -> io::Result<()> {
    file.truncate(len)?;
    file.sync()
}

/// `append_line`, first cutting off a torn line that resuming left
/// (`torn_left`); when that fails, nothing is written.
fn append_past_torn(file: &mut impl JournalFile, len: &mut u64, torn_left: &mut bool, line: &[u8]) -> Result<(), AppendError> {
    if *torn_left {
        cut(file, *len).map_err(AppendError::Failed)?;
        *torn_left = false;
    }
    append_line(file, len, line)
}

/// Appends `line` to a journal whose whole lines take `len` bytes, and syncs.
/// A failed write or sync is taken back off, so the journal never holds a
/// partial line (which would hide every later command on resume) nor a
/// command that was rejected (which would be replayed).
fn append_line(file: &mut impl JournalFile, len: &mut u64, line: &[u8]) -> Result<(), AppendError> {
    match file.write_at(*len, line).and_then(|()| file.sync()) {
        Ok(()) => {
            *len += line.len() as u64;
            Ok(())
        }
        Err(e) => match file.truncate(*len).and_then(|()| file.sync()) {
            Ok(()) => Err(AppendError::Failed(e)),
            Err(_) => Err(AppendError::Unrepaired(e)),
        },
    }
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), QuizFileError> {
    let json = serde_json::to_string_pretty(value).map_err(io::Error::from).context(FileAction::Write, path)?;
    quiz_file::write_atomic(path, json.as_bytes())
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    quiz_file::sync_dir(dir).map_err(io::Error::other)
}

/// The session folders under `root` and their numbers. A folder is named by
/// its show's start in milliseconds, or a number past the last folder's
/// when the clock went back (`new_dir`): the latest show has the highest.
fn session_dirs(root: &Path) -> io::Result<Vec<(u64, PathBuf)>> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut dirs = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if let Some(number) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.parse::<u64>().ok()) {
            dirs.push((number, path));
        }
    }
    Ok(dirs)
}

/// Makes the folder of a show started at `started_ms`, with a name higher
/// than every folder's before it, so two shows never share one.
fn new_dir(root: &Path, started_ms: u64) -> Result<PathBuf, QuizFileError> {
    fs::create_dir_all(root).context(FileAction::CreateFolder, root)?;
    // A number past the highest there is, which only a folder made by hand
    // can be; past the highest of all, that folder is in the way.
    let after = |number: u64| {
        let in_the_way = root.join(number.to_string());
        number.checked_add(1).ok_or(io::Error::from(io::ErrorKind::AlreadyExists)).context(FileAction::CreateFolder, &in_the_way)
    };
    let mut number = match session_dirs(root).context(FileAction::Read, root)?.into_iter().map(|(number, _)| number).max() {
        Some(last) => started_ms.max(after(last)?),
        None => started_ms,
    };
    loop {
        let dir = root.join(number.to_string());
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => number = after(number)?,
            Err(e) => return Err(e).context(FileAction::CreateFolder, &dir),
        }
    }
}

/// The latest show's folder, if any has its quiz.
fn latest_dir(root: &Path) -> io::Result<Option<PathBuf>> {
    let mut dirs = session_dirs(root)?;
    dirs.retain(|(_, path)| path.join(QUIZ_FILE).exists());
    Ok(dirs.into_iter().max_by_key(|(number, _)| *number).map(|(_, path)| path))
}

/// Reads the journal: its commands, and how many of its bytes hold them.
///
/// Each line is synced before the next is written, so only the last one can
/// be a line the app never accepted, and that is left out: one without its
/// newline, which was being written when the app stopped, or a whole one
/// that is no journal line at all (`is_journal_line`), which a power cut
/// leaves when the disk kept the newline but not the bytes before it. Any
/// other line that does not read as a command refuses the journal
/// (`ResumeError::Damaged`): a newer app wrote it, or the disk damaged it.
///
/// A journal that is not there was deleted: a show has it before its quiz
/// (`Session::create`), so it is not read as empty, which would resume the
/// show from its start.
fn read_journal(path: &Path) -> Result<(Vec<Stamped>, u64), ResumeError> {
    let bytes = fs::read(path)?;
    let start = if bytes.starts_with(BOM) { BOM.len() } else { 0 };
    let whole = bytes.iter().rposition(|&b| b == b'\n').map_or(start, |last| last + 1);
    let mut commands = Vec::new();
    let mut end = start;
    for (index, line) in bytes[start..whole].split_inclusive(|&b| b == b'\n').enumerate() {
        let line_start = end;
        end += line.len();
        let line = line.trim_ascii();
        if line.is_empty() {
            continue;
        }
        match serde_json::from_slice(line) {
            Ok(command) => commands.push(command),
            Err(_) if end == bytes.len() && !is_journal_line(line) => return Ok((commands, line_start as u64)),
            Err(_) => return Err(ResumeError::Damaged { line: index + 1 }),
        }
    }
    Ok((commands, whole as u64))
}

/// Whether `line` is a journal line as some version of the app writes it:
/// an object with a time and a command, whatever the command. Every version
/// writes its lines so and every later one must keep to it, or a newer
/// app's last line would be cut off as torn. The app never writes a NUL.
fn is_journal_line(line: &[u8]) -> bool {
    !line.contains(&0)
        && serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(line).is_ok_and(|line| line.contains_key("atMs") && line.contains_key("command"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quiz_core::{Button, Command};

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("buzzdome-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn meta(started_ms: u64) -> SessionMeta {
        SessionMeta {
            quiz_title: format!("show {started_ms}"),
            source_path: None,
            started_ms,
            media_root: None,
            rules_version: quiz_core::RULES_VERSION,
        }
    }

    /// Starts a show under `root` that journals `Next` and a named player.
    fn journaled_show(root: &Path, started_ms: u64) -> PathBuf {
        let mut session = Session::create(root, &Quiz::new("T", vec![]), &meta(started_ms)).unwrap();
        session.append(&Stamped { at_ms: 5, command: Command::Next }).unwrap();
        session.append(&Stamped { at_ms: 6, command: Command::AddPlayer { buzzer: 1, name: "Šneci".into() } }).unwrap();
        latest_dir(root).unwrap().unwrap()
    }

    #[test]
    fn a_line_torn_inside_a_czech_letter_is_cut_off_and_kept_aside() {
        let root = temp_root("torn-utf8");
        let dir = journaled_show(&root, 1);
        let journal = dir.join(JOURNAL_FILE);
        let whole = fs::read(&journal).unwrap();
        // The write stopped between the two bytes of "Š".
        let torn = [&whole[..], &b"{\"atMs\":7,\"command\":{\"type\":\"addPlayer\",\"buzzer\":2,\"name\":\"\xc5"[..]].concat();
        fs::write(&journal, &torn).unwrap();

        assert_eq!(Session::latest_summary(&root).unwrap().unwrap().command_count, 2);
        let resumed = Session::resume_latest(&root).unwrap().unwrap();
        assert_eq!(resumed.journal.len(), 2);
        assert_eq!(fs::read(&journal).unwrap(), whole, "the torn line is cut off");
        assert_eq!(fs::read(dir.join(TORN_DIR).join("journal-1.jsonl")).unwrap(), torn, "the journal as it was is kept");
        fs::remove_dir_all(&root).unwrap();
    }

    /// Writes `tail` after the journal of a show that journaled two commands,
    /// and gives the show's folder and the journal as it was before.
    fn show_ending_in(root: &Path, tail: &[u8]) -> (PathBuf, Vec<u8>) {
        let dir = journaled_show(root, 1);
        let journal = dir.join(JOURNAL_FILE);
        let whole = fs::read(&journal).unwrap();
        fs::write(&journal, [&whole[..], tail].concat()).unwrap();
        (dir, whole)
    }

    #[test]
    fn a_whole_last_line_that_is_not_json_is_cut_off_like_a_torn_one() {
        // A power cut kept the page with the newline but not the bytes before it.
        for (name, tail) in [
            ("nul", &b"\0\0\0\0\0\0\0\0\n"[..]),
            ("cut", b"{\"atMs\":7,\"comm\n"),
            ("nul-in-json", b"{\"atMs\":7,\"command\":{\"type\":\"next\"}}\0\n"),
            ("json-but-no-line", b"7\n"),
            ("object-but-no-line", b"{\"atMs\":7}\n"),
        ] {
            let root = temp_root(&format!("garbled-{name}"));
            let (dir, whole) = show_ending_in(&root, tail);
            assert_eq!(Session::latest_summary(&root).unwrap().unwrap().command_count, 2, "{name}");
            let resumed = Session::resume_latest(&root).unwrap().unwrap();
            assert_eq!(resumed.journal.len(), 2, "{name}");
            assert_eq!(fs::read(dir.join(JOURNAL_FILE)).unwrap(), whole, "{name}");
            assert!(dir.join(TORN_DIR).join("journal-1.jsonl").exists(), "{name}");
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn a_last_line_from_a_newer_app_refuses_the_resume() {
        let root = temp_root("newer-last");
        let tail = b"{\"atMs\":7,\"command\":{\"type\":\"newerCommand\"}}\n";
        let (dir, whole) = show_ending_in(&root, tail);
        assert!(matches!(Session::resume_latest(&root), Err(ResumeError::Damaged { line: 3 })));
        assert_eq!(fs::read(dir.join(JOURNAL_FILE)).unwrap(), [&whole[..], tail].concat());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_garbled_line_before_others_refuses_the_resume() {
        for (name, tail) in [
            ("then-a-line", &b"\0\0\0\n{\"atMs\":8,\"command\":{\"type\":\"next\"}}\n"[..]),
            ("then-a-torn-line", b"\0\0\0\n{\"atMs\":8,\"comm"),
            ("then-an-empty-line", b"\0\0\0\n\n"),
        ] {
            let root = temp_root(&format!("garbled-middle-{name}"));
            let (dir, whole) = show_ending_in(&root, tail);
            assert!(matches!(Session::resume_latest(&root), Err(ResumeError::Damaged { line: 3 })), "{name}");
            assert_eq!(fs::read(dir.join(JOURNAL_FILE)).unwrap(), [&whole[..], tail].concat(), "{name}");
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn journals_an_editor_wrote_or_with_nothing_whole_read() {
        let root = temp_root("shapes");
        let dir = journaled_show(&root, 1);
        let journal = dir.join(JOURNAL_FILE);
        let lines = fs::read_to_string(&journal).unwrap();
        // Saved again in an editor: CRLF line ends and a byte order mark.
        fs::write(&journal, [BOM, lines.replace('\n', "\r\n").as_bytes()].concat()).unwrap();
        assert_eq!(Session::resume_latest(&root).unwrap().unwrap().journal.len(), 2);
        // Nothing at all, a torn line, a byte order mark alone or before a
        // torn line, and a garbled line alone.
        let bom_torn = [BOM, b"{\"atMs\":1,\"comm"].concat();
        for (contents, kept) in [(&b""[..], 0), (b"{\"atMs\":1,\"comm", 0), (BOM, 3), (&bom_torn[..], 3), (b"\0\0\0\n", 0)] {
            fs::write(&journal, contents).unwrap();
            let mut resumed = Session::resume_latest(&root).unwrap().unwrap();
            assert!(resumed.journal.is_empty());
            assert_eq!(fs::metadata(&journal).unwrap().len(), kept);
            resumed.session.append(&Stamped { at_ms: 9, command: Command::Next }).unwrap();
            assert_eq!(Session::latest_summary(&root).unwrap().unwrap().command_count, 1);
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_torn_line_is_cut_off_even_when_it_cannot_be_kept_aside() {
        let root = temp_root("no-backup");
        let (dir, whole) = show_ending_in(&root, b"{\"atMs\":7,\"comm");
        // A file where the copies' folder belongs, so the copy fails.
        fs::write(dir.join(TORN_DIR), b"").unwrap();
        assert_eq!(Session::resume_latest(&root).unwrap().unwrap().journal.len(), 2);
        assert_eq!(fs::read(dir.join(JOURNAL_FILE)).unwrap(), whole);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn each_torn_line_cut_off_is_kept_in_a_copy_of_its_own() {
        let root = temp_root("two-backups");
        let (dir, whole) = show_ending_in(&root, b"{\"atMs\":7,\"comm");
        drop(Session::resume_latest(&root).unwrap().unwrap());
        fs::write(dir.join(JOURNAL_FILE), [&whole[..], b"\0\0\n"].concat()).unwrap();
        drop(Session::resume_latest(&root).unwrap().unwrap());
        let copy = |n: u32| fs::read(dir.join(TORN_DIR).join(format!("journal-{n}.jsonl"))).unwrap();
        assert_eq!(copy(1), [&whole[..], b"{\"atMs\":7,\"comm"].concat());
        assert_eq!(copy(2), [&whole[..], b"\0\0\n"].concat());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn no_show_starts_past_the_highest_folder_number() {
        let root = temp_root("last-number");
        let highest = root.join(u64::MAX.to_string());
        fs::create_dir_all(&highest).unwrap();
        let refused = Session::create(&root, &Quiz::new("T", vec![]), &meta(1));
        assert!(matches!(refused, Err(QuizFileError::Io { action: FileAction::CreateFolder, path, .. }) if path == highest));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_show_that_cannot_start_says_which_file_and_why() {
        let root = temp_root("not-a-folder");
        fs::write(&root, "a file where the shows go").unwrap();
        let refused = Session::create(&root, &Quiz::new("T", vec![]), &meta(1));
        assert!(matches!(refused, Err(QuizFileError::Io { action: FileAction::CreateFolder, path, .. }) if path == root));
        fs::remove_file(&root).unwrap();
    }

    #[test]
    fn a_show_whose_start_stopped_before_its_quiz_leaves_the_last_show_to_resume() {
        let root = temp_root("start-stopped");
        journaled_show(&root, 70);
        // Stopped after the meta, which is written first.
        let stopped = root.join("80");
        fs::create_dir(&stopped).unwrap();
        fs::write(stopped.join(META_FILE), serde_json::to_string(&meta(80)).unwrap()).unwrap();
        let summary = Session::latest_summary(&root).unwrap().unwrap();
        assert_eq!((summary.meta.started_ms, summary.command_count), (70, 2));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_show_whose_journal_is_gone_is_not_resumed_from_its_start() {
        let root = temp_root("journal-gone");
        let dir = journaled_show(&root, 1);
        let journal = dir.join(JOURNAL_FILE);
        fs::remove_file(&journal).unwrap();
        // Resuming it would rebuild it in the lobby, with no teams and no scores.
        assert!(matches!(Session::resume_latest(&root), Err(ResumeError::Io(e)) if e.kind() == io::ErrorKind::NotFound));
        assert!(matches!(Session::latest_summary(&root), Err(ResumeError::Io(e)) if e.kind() == io::ErrorKind::NotFound));
        assert!(Session::latest_unfinished(&root).is_err(), "a new show asks before it puts the show out of reach");
        assert!(!journal.exists(), "no empty journal is made in its place");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_new_show_has_its_journal_once_it_has_its_quiz() {
        let root = temp_root("journal-first");
        let dir = journaled_show(&root, 1);
        assert!(dir.join(QUIZ_FILE).exists() && dir.join(JOURNAL_FILE).exists());
        let summary = Session::latest_summary(&root).unwrap().unwrap();
        assert_eq!(summary.command_count, 2);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_journal_deleted_during_the_show_is_noticed() {
        let root = temp_root("journal-deleted");
        let mut session = Session::create(&root, &Quiz::new("T", vec![]), &meta(1)).unwrap();
        session.append(&Stamped { at_ms: 5, command: Command::Next }).unwrap();
        assert!(session.check_journal().is_none());
        let journal = latest_dir(&root).unwrap().unwrap().join(JOURNAL_FILE);
        fs::remove_file(&journal).unwrap();
        // The open journal still takes lines, which no resume will read.
        session.append(&Stamped { at_ms: 6, command: Command::Next }).unwrap();
        assert!(matches!(session.check_journal(), Some(NotSaved::Io(e)) if e.kind() == io::ErrorKind::NotFound));
        assert!(session.journal_gone().is_some(), "and says so from then on");
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_journal_replaced_during_the_show_is_noticed() {
        let root = temp_root("journal-replaced");
        let mut session = Session::create(&root, &Quiz::new("T", vec![]), &meta(1)).unwrap();
        let journal = latest_dir(&root).unwrap().unwrap().join(JOURNAL_FILE);
        fs::remove_file(&journal).unwrap();
        fs::write(&journal, b"").unwrap();
        assert!(session.check_journal().is_some());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_whole_line_that_does_not_read_refuses_the_resume_and_changes_nothing() {
        let root = temp_root("damaged");
        let dir = journaled_show(&root, 1);
        let journal = dir.join(JOURNAL_FILE);
        let text = fs::read_to_string(&journal).unwrap();
        let (first, second) = text.split_once('\n').unwrap();
        // A command from a newer app between two this app knows.
        let damaged = format!("{first}\n{{\"atMs\":6,\"command\":{{\"type\":\"newerCommand\"}}}}\n{second}");
        fs::write(&journal, &damaged).unwrap();

        assert!(matches!(Session::latest_summary(&root), Err(ResumeError::Damaged { line: 2 })));
        assert!(matches!(Session::resume_latest(&root), Err(ResumeError::Damaged { line: 2 })));
        assert_eq!(fs::read_to_string(&journal).unwrap(), damaged);
        assert!(!dir.join(TORN_DIR).exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_latest_show_resumes_also_after_the_clock_went_back() {
        let root = temp_root("clock");
        journaled_show(&root, 50);
        let mut later = Session::create(&root, &Quiz::new("T", vec![]), &meta(20)).unwrap();
        later.append(&Stamped { at_ms: 7, command: Command::Next }).unwrap();
        let summary = Session::latest_summary(&root).unwrap().unwrap();
        assert_eq!((summary.meta.started_ms, summary.command_count), (20, 1));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn two_shows_started_in_one_millisecond_get_a_folder_each() {
        let root = temp_root("same-ms");
        journaled_show(&root, 60);
        Session::create(&root, &Quiz::new("T", vec![]), &meta(60)).unwrap();
        let mut folders: Vec<u64> = session_dirs(&root).unwrap().into_iter().map(|(number, _)| number).collect();
        folders.sort();
        assert_eq!(folders, [60, 61]);
        assert_eq!(Session::latest_summary(&root).unwrap().unwrap().command_count, 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_show_ended_or_played_to_its_end_is_finished_until_it_is_resumed() {
        let root = temp_root("finished");
        journaled_show(&root, 1);
        let summary = || Session::latest_summary(&root).unwrap().unwrap();
        assert_eq!(summary().finished, None, "stopped mid-show");
        let resumed = Session::resume_latest(&root).unwrap().unwrap();
        resumed.session.end().unwrap();
        assert_eq!(summary().finished, Some(ShowFinish::Ended));
        let mut resumed = Session::resume_latest(&root).unwrap().unwrap();
        assert_eq!(summary().finished, Some(ShowFinish::Ended), "not resumed until the resume worked");
        resumed.session.resumed();
        assert_eq!(summary().finished, None, "resumed, it runs again");
        // A quiz of no slides: Next opens the final ranking, whose steps end the show.
        for at_ms in 10..10 + u64::from(quiz_core::game::FINAL_LAST_STEP) {
            assert_eq!(summary().finished, None);
            resumed.session.append(&Stamped { at_ms, command: Command::Next }).unwrap();
        }
        assert_eq!(summary().finished, Some(ShowFinish::PlayedOut));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_latest_show_is_unfinished_exactly_when_its_summary_says_so() {
        let root = temp_root("unfinished");
        let unfinished = || Session::latest_unfinished(&root).unwrap();
        let summarised = || Session::latest_summary(&root).unwrap().is_some_and(|summary| summary.finished.is_none());
        assert!(!unfinished(), "no show yet");
        let dir = journaled_show(&root, 1);
        assert!(unfinished() && summarised(), "stopped mid-show");
        Session::resume_latest(&root).unwrap().unwrap().session.end().unwrap();
        assert!(!unfinished() && !summarised(), "ended");
        Session::resume_latest(&root).unwrap().unwrap().session.resumed();
        assert!(unfinished() && summarised(), "resumed");
        fs::write(dir.join(QUIZ_FILE), "not a quiz").unwrap();
        assert!(unfinished() && summarised(), "a quiz that does not read is not played out");
        fs::write(dir.join(META_FILE), "not a meta").unwrap();
        assert!(Session::latest_unfinished(&root).is_err() && Session::latest_summary(&root).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_summary_says_where_the_show_stands_unless_its_quiz_does_not_read() {
        let root = temp_root("position");
        let mut session = Session::create(&root, &Quiz::from_json(crate::DEMO_QUIZ).unwrap(), &meta(1)).unwrap();
        let position = || Session::latest_summary(&root).unwrap().unwrap().position;
        assert_eq!(position(), Some(ShowPosition::BeforeSlides));
        session.append(&Stamped { at_ms: 5, command: Command::Next }).unwrap();
        assert_eq!(position(), Some(ShowPosition::Slide { number: 1, count: 12 }));
        // The demo quiz's eighth slide is its fourth question of six.
        session.append(&Stamped { at_ms: 6, command: Command::GoTo { slide: 7 } }).unwrap();
        assert_eq!(position(), Some(ShowPosition::Question { number: 4, count: 6 }));
        fs::write(latest_dir(&root).unwrap().unwrap().join(QUIZ_FILE), "{").unwrap();
        assert_eq!(position(), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn resumes_the_latest_session_and_drops_a_torn_line() {
        let root = temp_root("resume");
        let quiz = Quiz::new("T", vec![]);
        for started_ms in [1, 2] {
            let meta = SessionMeta {
                quiz_title: format!("show {started_ms}"),
                source_path: None,
                started_ms,
                media_root: Some(format!("/media/{started_ms}")),
                rules_version: quiz_core::RULES_VERSION,
            };
            let mut session = Session::create(&root, &quiz, &meta).unwrap();
            session.append(&Stamped { at_ms: 5, command: Command::Next }).unwrap();
            session
                .append(&Stamped { at_ms: 6, command: Command::Press { buzzer: 1, button: Button::A } })
                .unwrap();
        }
        let mut torn = OpenOptions::new().append(true).open(root.join("2").join(JOURNAL_FILE)).unwrap();
        torn.write_all(b"{\"atMs\": 7, \"comm").unwrap();

        let summary = Session::latest_summary(&root).unwrap().unwrap();
        assert_eq!((summary.meta.quiz_title.as_str(), summary.command_count), ("show 2", 2));
        let mut resumed = Session::resume_latest(&root).unwrap().unwrap();
        assert_eq!(resumed.journal.len(), 2);
        assert_eq!(resumed.meta.media_root.as_deref(), Some("/media/2"));
        resumed.session.append(&Stamped { at_ms: 8, command: Command::Next }).unwrap();
        assert_eq!(Session::latest_summary(&root).unwrap().unwrap().command_count, 3);
        fs::remove_dir_all(&root).unwrap();
    }

    /// A journal in memory that fails its next write after `fail_after` bytes,
    /// or its next truncate.
    #[derive(Default)]
    struct FlakyJournal {
        bytes: Vec<u8>,
        fail_after: Option<usize>,
        fail_truncate: bool,
    }

    impl JournalFile for FlakyJournal {
        fn write_at(&mut self, at: u64, line: &[u8]) -> io::Result<()> {
            let at = at as usize;
            let (written, result) = match self.fail_after.take() {
                Some(n) => (&line[..n.min(line.len())], Err(io::Error::other("disk full"))),
                None => (line, Ok(())),
            };
            let end = at + written.len();
            if self.bytes.len() < end {
                self.bytes.resize(end, 0);
            }
            self.bytes[at..end].copy_from_slice(written);
            result
        }

        fn sync(&mut self) -> io::Result<()> {
            Ok(())
        }

        fn truncate(&mut self, len: u64) -> io::Result<()> {
            if self.fail_truncate {
                return Err(io::Error::other("cannot truncate"));
            }
            self.bytes.truncate(len as usize);
            Ok(())
        }
    }

    #[test]
    fn a_failed_append_leaves_no_partial_line() {
        let mut journal = FlakyJournal::default();
        let mut len = 0;
        append_line(&mut journal, &mut len, b"one\n").unwrap();
        journal.fail_after = Some(2);
        assert!(matches!(append_line(&mut journal, &mut len, b"two\n"), Err(AppendError::Failed(_))));
        append_line(&mut journal, &mut len, b"three\n").unwrap();
        assert_eq!(journal.bytes, b"one\nthree\n");
        assert_eq!(len, 10);
    }

    #[test]
    fn a_line_after_a_failed_write_lands_right_after_the_whole_lines() {
        let mut journal = FlakyJournal::default();
        let mut len = 0;
        append_line(&mut journal, &mut len, b"one\n").unwrap();
        // The failed write left bytes past the whole lines that were not taken back yet.
        journal.bytes.extend_from_slice(b"tw");
        append_line(&mut journal, &mut len, b"three\n").unwrap();
        assert_eq!(journal.bytes, b"one\nthree\n");
    }

    #[test]
    fn a_torn_line_resuming_could_not_cut_off_is_cut_before_the_next_line() {
        // A whole line that is no journal line, longer than the next one.
        let mut journal = FlakyJournal { bytes: b"one\n{\"garbage\": true, \"long\": 1}\n".to_vec(), fail_truncate: true, ..FlakyJournal::default() };
        let (mut len, mut torn_left) = (4, true);
        assert!(matches!(append_past_torn(&mut journal, &mut len, &mut torn_left, b"two\n"), Err(AppendError::Failed(_))));
        assert!(torn_left, "it is tried again");
        assert_eq!(&journal.bytes[..4], b"one\n");
        assert_eq!(len, 4);
        journal.fail_truncate = false;
        append_past_torn(&mut journal, &mut len, &mut torn_left, b"two\n").unwrap();
        assert!(!torn_left);
        assert_eq!(journal.bytes, b"one\ntwo\n", "nothing of the torn line is left after the new one");
        append_past_torn(&mut journal, &mut len, &mut torn_left, b"three\n").unwrap();
        assert_eq!(journal.bytes, b"one\ntwo\nthree\n");
    }

    #[test]
    fn the_journal_file_can_be_cut_back_and_written_after() {
        let root = temp_root("truncate");
        fs::create_dir_all(&root).unwrap();
        let path = root.join(JOURNAL_FILE);
        let mut file = open_journal(&path).unwrap();
        let mut len = 0;
        append_line(&mut file, &mut len, b"one\n").unwrap();
        file.write_all(b"torn").unwrap();
        // What a failed write is taken back with, and what resume does to a torn line.
        file.truncate(len).unwrap();
        append_line(&mut file, &mut len, b"two\n").unwrap();
        drop(file);
        assert_eq!(fs::read(&path).unwrap(), b"one\ntwo\n");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_a_show_that_may_replay_otherwise_says_its_rules_changed() {
        let old: SessionMeta = serde_json::from_str(r#"{"quizTitle":"T","sourcePath":null,"startedMs":1,"mediaRoot":null}"#).unwrap();
        assert_eq!(old.rules_version, 0, "a show from before the rules version was kept");
        assert!(old.rules_changed());
        let under = |rules_version| SessionMeta { rules_version, ..old.clone() };
        assert!(under(quiz_core::REPLAYS_AS_PLAYED_FROM - 1).rules_changed());
        // Every change since is kept to the shows begun under it.
        for rules_version in quiz_core::REPLAYS_AS_PLAYED_FROM..=quiz_core::RULES_VERSION {
            assert!(!under(rules_version).rules_changed(), "{rules_version}");
        }
        assert!(under(quiz_core::RULES_VERSION + 1).rules_changed(), "a newer app's");
    }

    #[test]
    fn an_append_that_cannot_be_taken_back_says_so() {
        let mut journal = FlakyJournal { fail_after: Some(2), fail_truncate: true, ..Default::default() };
        let mut len = 0;
        assert!(matches!(append_line(&mut journal, &mut len, b"one\n"), Err(AppendError::Unrepaired(_))));
    }
}
