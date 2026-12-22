//! The quiz editor's draft: an unpacked quiz the editor changes in place.
//! Every change is written at once, so closing or crashing the app loses
//! nothing; saving packs the draft into a `.quiz` file.
//!
//! Under `<local data>/editor/`, `draft.json` names the current draft folder
//! (`quiz.json` and `media/`) and remembers where it is saved. A new or
//! opened quiz gets a folder of its own and `draft.json` switches to it only
//! once it is complete, so a failure leaves the old draft as it was. Old
//! folders are deleted afterwards; one the web view still reads a file from
//! (Windows refuses that) goes the next time.
//!
//! The folder's name is the draft's id: a command for a draft that another
//! has replaced since is refused. A draft that cannot be read (its
//! `draft.json` or `quiz.json`) is never taken for "no draft": nothing is
//! deleted until the quizmaster discards the draft.

use crate::dialogs::{self, Picker};
use crate::error::{AppError, CmdResult};
use crate::recent_files::RecentFiles;
use crate::{app_local_data, app_log, folder_prefix, lock_show, media_player, off_ui, roaming_leftover, DiskWork};
use quiz_core::{Category, MediaKind, Quiz, QuizLanguage, ValidationError};
use quiz_file::{FileAction, FileStamp, SheetExport, SheetImport};
use serde::de::{Error as _, Unexpected};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::ipc::Request;
use tauri::{AppHandle, Manager, Window};
use ts_rs::TS;

const POINTER_FILE: &str = "draft.json";
const FOLDER_PREFIX: &str = "draft-";

/// One editor command at a time: they share the draft folder and its
/// pointer, which this holds while it could not be written (`Unwritten`).
#[derive(Default)]
pub struct EditorLock(Mutex<Unwritten>);

/// The current draft's pointer when writing `draft.json` failed after its
/// quiz file was saved (a full disk, a file another program holds): the
/// file is written, so `draft.json` names the source, its stamp and its
/// unsaved flag as they were before the save. This one is the draft's
/// until a write works, which every editor command tries again
/// (`Unwritten::pointer`). In memory only, and the quizmaster is not told:
/// after a restart the draft is as `draft.json` says. After a Save that
/// asks once too often; after a Save As it names the file saved from, not
/// the one saved to, so the next Save writes over that file without asking.
#[derive(Default)]
pub struct Unwritten(Option<Pointer>);

impl Unwritten {
    /// The current draft's pointer, or none when there is no draft: the
    /// one not written yet, written now when it can be, else `draft.json`'s.
    fn pointer(&mut self, dir: &Path) -> CmdResult<Option<Pointer>> {
        let Some(pointer) = &self.0 else { return read_pointer(dir) };
        if write_pointer(dir, pointer).is_ok() {
            return Ok(self.0.take());
        }
        Ok(Some(pointer.clone()))
    }

    /// Writes `pointer`, the draft's from now on.
    fn write(&mut self, dir: &Path, pointer: &Pointer) -> CmdResult<()> {
        write_pointer(dir, pointer)?;
        self.0 = None;
        Ok(())
    }

    /// Writes `pointer` of a draft whose quiz file was just saved; one that
    /// cannot be written is kept here as the draft's, as the file is saved.
    fn write_saved(&mut self, dir: &Path, pointer: Pointer) {
        if let Err(e) = self.write(dir, &pointer) {
            app_log::note(&format!("the saved draft's {POINTER_FILE} is not written yet: {e:?}"));
            self.0 = Some(pointer);
        }
    }

    /// The draft is discarded.
    fn forget(&mut self) {
        self.0 = None;
    }
}

/// Changes the editor gave (`editor_update`) that may be in neither the
/// draft nor its file: a write of unsaved changes under way, one that
/// failed (a full disk, a file another program holds) until a later write
/// of the draft works, or one the editor holds back until a file operation
/// (a save, an import) ends (`editor_pending`). In memory only: the pointer
/// on disk says saved meanwhile, and closing the app must still ask
/// (`has_unsaved_draft`).
#[derive(Default)]
pub struct UnkeptEdits(Mutex<BTreeMap<String, Unkept>>);

/// A draft's changes not known to be kept (`UnkeptEdits`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Unkept {
    /// Writes of unsaved changes under way.
    writing: usize,
    /// The last write of unsaved changes failed.
    failed: bool,
    /// An edit the editor holds until a file operation ends, by its number.
    waiting: Option<u64>,
}

impl UnkeptEdits {
    /// The write of the draft `draft` numbered `edit` begins; `unsaved`: its
    /// quiz differs from the file. It carries every edit given before it, so
    /// an edit held back (`wait`) with a number up to `edit` is in it.
    fn begin(&self, draft: &str, unsaved: bool, edit: u64) {
        self.change(draft, |unkept| {
            if unsaved {
                unkept.writing += 1;
            }
            if unkept.waiting.is_some_and(|waiting| edit >= waiting) {
                unkept.waiting = None;
            }
        });
    }

    /// The editor holds the edit numbered `edit` of the draft `draft` until
    /// a file operation ends; its write (`begin`) follows.
    fn wait(&self, draft: &str, edit: u64) {
        self.change(draft, |unkept| unkept.waiting = Some(unkept.waiting.map_or(edit, |waiting| waiting.max(edit))));
    }

    /// The write `begin` began ended, `kept` or not. One that worked holds
    /// the whole quiz, so an earlier failure is mended; one of a quiz the
    /// file has already loses nothing.
    fn end(&self, draft: &str, unsaved: bool, kept: bool) {
        self.change(draft, |unkept| {
            if unsaved {
                unkept.writing = unkept.writing.saturating_sub(1);
            }
            unkept.failed = unsaved && !kept;
        });
    }

    /// The draft `draft` was saved whole, so the changes of a write that
    /// failed are in its file; writes under way still count.
    fn saved(&self, draft: &str) {
        self.change(draft, |unkept| unkept.failed = false);
    }

    /// Changes what `draft` has unkept, forgetting it once nothing is.
    fn change(&self, draft: &str, change: impl FnOnce(&mut Unkept)) {
        let mut drafts = self.0.lock().unwrap();
        let unkept = drafts.entry(draft.to_owned()).or_default();
        change(unkept);
        if *unkept == Unkept::default() {
            drafts.remove(draft);
        }
    }

    /// Whether the draft `draft` may have changes that are not kept.
    fn has(&self, draft: &str) -> bool {
        self.0.lock().unwrap().contains_key(draft)
    }
}

/// Contents of `draft.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pointer {
    #[serde(deserialize_with = "draft_folder")]
    folder: String,
    source_path: Option<String>,
    unsaved: bool,
    /// What opening the file left out, until the draft is saved over it.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "known_problems")]
    dropped: Vec<ValidationError>,
    /// What the source file looked like when the draft was opened from it
    /// or last saved to it, so Save notices another program's change
    /// (`source_changed`); none for a new quiz, or from an older build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_stamp: Option<FileStamp>,
}

/// Whether the source file of `pointer` changed since the draft was opened
/// from it or saved to it: the pointer knows what it looked like and it
/// looks otherwise now (`now`). A file that is gone has not changed:
/// saving makes it again and loses nothing; nor has one the pointer knows
/// nothing about.
fn source_changed(pointer: &Pointer, now: Option<FileStamp>) -> bool {
    matches!((pointer.source_stamp, now), (Some(then), Some(now)) if !same_file(then, now))
}

/// How far a FAT drive's modification time can move for an untouched file:
/// it keeps local time, which Windows reads with the offset of the moment,
/// so a clock change or another time zone moves it by whole quarter hours,
/// up to 14 hours, and it keeps times only to 2 s.
const FAT_ZONE_STEP_MS: u64 = 15 * 60 * 1000;
const FAT_MAX_SHIFT_MS: u64 = 14 * 60 * 60 * 1000;
const FAT_GRANULARITY_MS: u64 = 2_000;

/// Whether two stamps are of the same, untouched file: equal, or of the
/// same size with times apart only as a FAT drive (a USB stick) moves them
/// across a daylight-saving change or a change of time zone.
fn same_file(then: FileStamp, now: FileStamp) -> bool {
    if then.size != now.size {
        return false;
    }
    let apart = then.modified_ms.abs_diff(now.modified_ms);
    let off_step = apart % FAT_ZONE_STEP_MS;
    apart <= FAT_MAX_SHIFT_MS + FAT_GRANULARITY_MS && (off_step <= FAT_GRANULARITY_MS || FAT_ZONE_STEP_MS - off_step <= FAT_GRANULARITY_MS)
}

/// The stamp of the file at `path` now; none when it is not there or its
/// stamp cannot be read, which tells nothing about a change.
fn stamp_now(path: &Path) -> Option<FileStamp> {
    quiz_file::file_stamp(path).ok().flatten()
}

/// Refuses a Save over `path`, the draft's own source file (`in_place`),
/// that another program changed since (`source_changed`), unless the
/// quizmaster chose to `overwrite` it. A file picked in the save dialog
/// is not checked: the dialog asked about replacing it.
fn refuse_changed_source(pointer: &Pointer, path: &Path, in_place: bool, overwrite: bool) -> CmdResult<()> {
    if in_place && !overwrite && source_changed(pointer, stamp_now(path)) {
        let name = path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |name| name.to_string_lossy().into_owned());
        return Err(AppError::QuizFileChanged { name });
    }
    Ok(())
}

/// The draft as the editor loads it.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct EditorDraft {
    /// Names the draft (its folder); commands for it are refused once
    /// another draft has replaced it.
    pub id: String,
    pub quiz: Quiz,
    /// The file it was opened from or last saved to.
    pub source_path: Option<String>,
    /// Save writes over that file: it is a quiz file, not a plain JSON quiz
    /// (which Save writes as a new quiz file, as for a quiz without a file).
    pub saves_in_place: bool,
    /// It has changes that are not in that file.
    pub unsaved: bool,
    /// That file changed since the draft was opened from it or saved to it
    /// (`source_changed`), so Save asks before writing over it. False for
    /// a plain JSON quiz, which Save does not write over, and for a file on
    /// a network or device path, which is not looked at to tell.
    pub source_changed: bool,
    /// Folder of the draft's media, ending with a path separator.
    pub media_root: String,
    /// What keeps it from being saved or played, and its warnings (`checked`).
    #[serde(flatten)]
    #[ts(flatten)]
    pub checked: Checked,
    /// What the file has that the quiz cannot keep (`quiz_core::ReadQuiz`),
    /// so saving leaves it out.
    pub dropped: Vec<ValidationError>,
}

/// What the editor shows of a quiz (`checked`), told apart by the backend
/// so the editor never decides which problem is a warning.
#[derive(Debug, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Checked {
    /// What keeps it from being saved or played (`quiz_file::problems`).
    pub problems: Vec<ValidationError>,
    /// What looks unfinished but plays (`Quiz::warnings`), which keeps it
    /// from nothing.
    pub warnings: Vec<ValidationError>,
}

/// Where `editor_save` saved the draft.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SavedDraft {
    /// The quiz file it saved, now the draft's source.
    pub path: String,
    /// Save writes over it from now on (`EditorDraft::saves_in_place`).
    pub saves_in_place: bool,
}

const EDITOR_FOLDER: &str = "editor";

pub(crate) fn editor_dir(app: &AppHandle) -> CmdResult<PathBuf> {
    app_local_data(app, EDITOR_FOLDER)
}

/// Moves the drafts that earlier versions kept in the roaming folder
/// (Windows) to where they are kept now, so an unsaved quiz is not lost.
pub fn move_roaming_drafts(app: &AppHandle) {
    let (Some(old), Ok(dir)) = (roaming_leftover(app, EDITOR_FOLDER), editor_dir(app)) else { return };
    if dir.exists() {
        return;
    }
    let moved = dir.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::rename(&old, &dir));
    if let Err(e) = moved {
        app_log::note(&format!("moving editor drafts from {}: {e}", old.display()));
    }
}

/// A draft folder's name in `draft.json`. The file is ours, but a name must
/// never lead out of the editor's folder.
fn draft_folder<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let folder = String::deserialize(deserializer)?;
    let plain = folder.strip_prefix(FOLDER_PREFIX).is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()));
    if !plain {
        return Err(D::Error::invalid_value(Unexpected::Str(&folder), &"a draft folder name"));
    }
    Ok(folder)
}

/// The left-out values in `draft.json` that this build can name. One that
/// another build named only goes unmentioned: it is no reason to refuse
/// the draft and its unsaved changes.
fn known_problems<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<ValidationError>, D::Error> {
    let named = Vec::<serde_json::Value>::deserialize(deserializer)?;
    Ok(named.into_iter().filter_map(|problem| serde_json::from_value(problem).ok()).collect())
}

/// The current draft's pointer, or none when there is no draft. One that
/// cannot be read is an error, not "no draft", so that nothing deletes the
/// draft it names. Not `AppFile`: a pointer has no default to go on with.
fn read_pointer(dir: &Path) -> CmdResult<Option<Pointer>> {
    let path = dir.join(POINTER_FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(AppError::file(FileAction::Read, &path, e)),
    };
    let pointer = serde_json::from_slice(&bytes).map_err(|e| AppError::DraftNotRead { detail: e.to_string() })?;
    Ok(Some(pointer))
}

/// Whether the editor's draft has changes that are not in its quiz file:
/// as its pointer last said, or not kept yet (`UnkeptEdits`). Read without
/// the drafts' lock, from the windows' thread: the pointer is written
/// whole, and a draft that cannot be read counts as none.
pub(crate) fn has_unsaved_draft(app: &AppHandle) -> bool {
    let pointer = editor_dir(app).ok().and_then(|dir| read_pointer(&dir).ok().flatten());
    pointer.is_some_and(|pointer| unsaved(app, &pointer))
}

/// Whether the draft `pointer` names has changes that are not in its file.
fn unsaved(app: &AppHandle, pointer: &Pointer) -> bool {
    pointer.unsaved || app.state::<UnkeptEdits>().has(&pointer.folder)
}

#[cfg(test)]
thread_local! {
    /// In tests: writing `draft.json` fails while it still reads, as when
    /// another program holds it.
    static POINTER_WRITE_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn write_pointer(dir: &Path, pointer: &Pointer) -> CmdResult<()> {
    #[cfg(test)]
    if POINTER_WRITE_FAILS.get() {
        return Err(AppError::file(FileAction::Write, &dir.join(POINTER_FILE), std::io::Error::other("held by another program")));
    }
    let json = serde_json::to_string_pretty(pointer).expect("a pointer serializes: strings, a flag and problems");
    Ok(quiz_file::write_atomic(&dir.join(POINTER_FILE), json.as_bytes())?)
}

/// The folder and pointer of the draft `id`, while it is the current one.
fn current(dir: &Path, id: &str) -> CmdResult<(PathBuf, Pointer)> {
    of_draft(dir, read_pointer(dir)?, id)
}

/// `current`, with the pointer not written yet (`Unwritten`) taken for the draft's.
fn current_known(dir: &Path, unwritten: &mut Unwritten, id: &str) -> CmdResult<(PathBuf, Pointer)> {
    of_draft(dir, unwritten.pointer(dir)?, id)
}

fn of_draft(dir: &Path, pointer: Option<Pointer>, id: &str) -> CmdResult<(PathBuf, Pointer)> {
    let pointer = pointer.ok_or(AppError::NoDraft)?;
    if pointer.folder != id {
        return Err(AppError::DraftChanged);
    }
    Ok((dir.join(&pointer.folder), pointer))
}

/// Runs `work` on the editor's folder and its pointer not written yet, one
/// editor command at a time and off the async workers: it reads and writes
/// files (`off_ui`).
async fn with_drafts<T: Send + 'static>(app: AppHandle, work: impl FnOnce(&AppHandle, &Path, &mut Unwritten) -> CmdResult<T> + Send + 'static) -> CmdResult<T> {
    off_ui(move || {
        let mut unwritten = lock(&app);
        work(&app, &editor_dir(&app)?, &mut unwritten)
    })
    .await
}

/// Runs `work` on the draft `id` (its folder and pointer), refused once
/// another draft has replaced it.
async fn on_draft<T: Send + 'static>(
    app: AppHandle,
    id: String,
    work: impl FnOnce(&AppHandle, &Path, PathBuf, Pointer) -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    with_drafts(app, move |app, dir, unwritten| {
        let (root, pointer) = current_known(dir, unwritten, &id)?;
        work(app, dir, root, pointer)
    })
    .await
}

/// Holds the editor's folder, as every editor command does. Taken before
/// the show state, never while holding it (`crate::lock_show`).
pub(crate) fn lock(app: &AppHandle) -> MutexGuard<'_, Unwritten> {
    app.state::<EditorLock>().inner().0.lock().unwrap()
}

/// Folder of the draft `id`, for a test run; the caller holds `lock`.
pub(crate) fn draft_root(app: &AppHandle, id: &str) -> CmdResult<PathBuf> {
    current(&editor_dir(app)?, id).map(|(root, _)| root)
}

/// Deletes the draft folders but `keep` and the one a test run plays from.
fn prune(app: &AppHandle, dir: &Path, keep: Option<&Path>) {
    let playing = lock_show(app).media_root.clone();
    let keep: Vec<&Path> = keep.into_iter().chain(playing.as_deref()).collect();
    if let Err(e) = quiz_file::prune(dir, &keep) {
        app_log::note(&format!("cleaning old editor drafts: {e}"));
    }
}

/// Nanoseconds since 1970 on the system clock; 0 on a clock set before it.
fn nanos_now() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}

/// A name for a new draft folder that is not taken.
fn new_folder(dir: &Path) -> String {
    (nanos_now()..).map(|n| format!("{FOLDER_PREFIX}{n}")).find(|name| !dir.join(name).exists()).expect("a free name")
}

/// Makes `pointer` the current draft, then deletes the other folders.
fn switch_to(app: &AppHandle, dir: &Path, unwritten: &mut Unwritten, pointer: &Pointer) -> CmdResult<()> {
    unwritten.write(dir, pointer)?;
    prune(app, dir, Some(&dir.join(&pointer.folder)));
    Ok(())
}

/// A folder for a new draft in place of the current one, refused while
/// the current one cannot be read, its pointer or its quiz: it would be
/// deleted unseen.
fn new_draft_folder(dir: &Path, unwritten: &mut Unwritten) -> CmdResult<(String, PathBuf)> {
    if let Some(pointer) = unwritten.pointer(dir)? {
        quiz_file::read_quiz_json(&dir.join(&pointer.folder))?;
    }
    let folder = new_folder(dir);
    let root = dir.join(&folder);
    Ok((folder, root))
}

/// What the editor shows of the quiz in `root`: what keeps it from being
/// saved or played (`quiz_file::problems`), and what looks unfinished
/// (`Quiz::warnings`), which keeps it from nothing.
fn checked(quiz: &Quiz, root: &Path) -> Checked {
    Checked { problems: quiz_file::problems(quiz, root), warnings: quiz.warnings() }
}

/// Describes the draft in `root` for the editor.
fn describe(root: &Path, pointer: Pointer, quiz: Quiz) -> EditorDraft {
    let saves_in_place = pointer.source_path.as_deref().is_some_and(|source| is_quiz_file(Path::new(source)));
    // Only a file Save writes over is looked at: a plain JSON quiz is saved as a new quiz file.
    let source = pointer.source_path.as_deref().filter(|source| saves_in_place && !quiz_file::network_or_device(source));
    let source_changed = source.is_some_and(|source| source_changed(&pointer, stamp_now(Path::new(source))));
    EditorDraft {
        source_changed,
        checked: checked(&quiz, root),
        id: pointer.folder,
        quiz,
        saves_in_place,
        source_path: pointer.source_path,
        unsaved: pointer.unsaved,
        media_root: folder_prefix(root),
        dropped: pointer.dropped,
    }
}

/// The draft left from last time, if any; unsaved also while a change the
/// editor gave is not kept (`UnkeptEdits`).
#[tauri::command]
pub async fn editor_load(app: AppHandle) -> CmdResult<Option<EditorDraft>> {
    with_drafts(app, |app, dir, unwritten| {
        let Some(pointer) = unwritten.pointer(dir)? else { return Ok(None) };
        let root = dir.join(&pointer.folder);
        let quiz = quiz_file::read_quiz_json(&root)?;
        let unsaved = unsaved(app, &pointer);
        Ok(Some(describe(&root, Pointer { unsaved, ..pointer }, quiz)))
    })
    .await
}

/// Starts a new, empty quiz in place of the draft.
#[tauri::command]
pub async fn editor_new(app: AppHandle, title: String) -> CmdResult<EditorDraft> {
    with_drafts(app, move |app, dir, unwritten| {
        let (folder, root) = new_draft_folder(dir, unwritten)?;
        let mut quiz = Quiz::new(title, Vec::new());
        // A new quiz opens on its welcome screen, so the room can be handed its buzzers first (SF-3).
        quiz.welcome.on = true;
        fs::create_dir_all(&root).map_err(|e| AppError::file(FileAction::CreateFolder, &root, e))?;
        quiz_file::write_quiz_json(&root, &quiz)?;
        let pointer = Pointer { folder, source_path: None, unsaved: false, dropped: Vec::new(), source_stamp: None };
        switch_to(app, dir, unwritten, &pointer)?;
        Ok(describe(&root, pointer, quiz))
    })
    .await
}

/// Opens a quiz file in place of the draft: the `recent` file, which has to
/// be in the list (`RecentFiles`), or one the quizmaster picks (none when
/// they cancel). A file that is not there is reported as such
/// (`RecentFiles::explain`).
/// Refused during a show (`DiskWork`).
#[tauri::command]
pub async fn editor_open(app: AppHandle, window: Window, recent: Option<String>, picker: Picker) -> CmdResult<Option<EditorDraft>> {
    let path = match recent {
        Some(recent) => app.state::<RecentFiles>().get(&recent)?,
        None => match dialogs::pick_file(window, picker, quiz_file::OPEN_EXTENSIONS.to_vec()).await? {
            Some(path) => path,
            None => return Ok(None),
        },
    };
    with_drafts(app, move |app, dir, unwritten| {
        let _disk = DiskWork::begin(app)?;
        let (folder, root) = new_draft_folder(dir, unwritten)?;
        let source_path = path.to_string_lossy().into_owned();
        // Taken before the file is read, so a change while it is read shows later.
        let source_stamp = stamp_now(&path);
        let opened = quiz_file::open_into(&path, &root).map_err(|e| app.state::<RecentFiles>().explain(&source_path, e.into()))?;
        crate::themes::take_carried(app, &root, opened.quiz.theme.as_deref());
        // A quiz that opening changed has to be saved to keep the change.
        let pointer = Pointer { folder, source_path: Some(source_path.clone()), unsaved: opened.changed, dropped: opened.dropped, source_stamp };
        switch_to(app, dir, unwritten, &pointer)?;
        app.state::<RecentFiles>().remember(&source_path);
        Ok(Some(describe(&root, pointer, opened.quiz)))
    })
    .await
}

/// Stores the edited quiz in the draft `draft` and returns what keeps it
/// from being played, and its warnings (`checked`). `unsaved` tells whether it differs from the saved
/// file; the pointer says so before the quiz is written (`keep_edit`), and
/// until such a change is written, closing the app asks (`UnkeptEdits`).
/// `edit` numbers the write (`editor_pending`).
#[tauri::command]
pub async fn editor_update(app: AppHandle, draft: String, quiz: Quiz, unsaved: bool, edit: u64) -> CmdResult<Checked> {
    let unkept = app.state::<UnkeptEdits>();
    unkept.begin(&draft, unsaved, edit);
    let id = draft.clone();
    let written = with_drafts(app.clone(), move |_, dir, unwritten| {
        let (root, pointer) = current_known(dir, unwritten, &id)?;
        keep_edit(dir, &root, unwritten, pointer, &quiz, unsaved)?;
        Ok(checked(&quiz, &root))
    })
    .await;
    unkept.end(&draft, unsaved, written.is_ok());
    written
}

/// The editor holds an unsaved edit of the draft `draft`, numbered `edit`,
/// until a file operation ends (a save, an import): closing the app asks
/// until a write numbered at least as high arrives (`UnkeptEdits`). Takes
/// no editor lock (the file operation holds it) and touches no file.
#[tauri::command]
pub fn editor_pending(app: AppHandle, draft: String, edit: u64) {
    app.state::<UnkeptEdits>().wait(&draft, edit);
}

/// Writes the edited `quiz` into the draft folder `root` and, when the flag
/// changes, `unsaved` into its pointer in `dir`. The pointer is marked
/// unsaved before the quiz is written and marked saved only after it, so a
/// crash in between leaves at worst a pointer that asks once too often,
/// never an edited quiz under a pointer that says saved. `pointer` may be
/// one not written yet (`Unwritten`), which a pointer written replaces.
/// When marking it unsaved cannot be written but `draft.json` already says
/// unsaved (edited before a save whose pointer was not written), the quiz
/// is written and the marked pointer kept to write later (`Unwritten`).
fn keep_edit(dir: &Path, root: &Path, unwritten: &mut Unwritten, pointer: Pointer, quiz: &Quiz, unsaved: bool) -> CmdResult<()> {
    match (pointer.unsaved, unsaved) {
        (false, true) => {
            let marked = Pointer { unsaved, ..pointer };
            if let Err(e) = unwritten.write(dir, &marked) {
                let stored_unsaved = read_pointer(dir).ok().flatten().is_some_and(|stored| stored.folder == marked.folder && stored.unsaved);
                if !stored_unsaved {
                    return Err(e);
                }
                unwritten.0 = Some(marked);
            }
            Ok(quiz_file::write_quiz_json(root, quiz)?)
        }
        (true, false) => {
            quiz_file::write_quiz_json(root, quiz)?;
            unwritten.write(dir, &Pointer { unsaved, ..pointer })
        }
        _ => Ok(quiz_file::write_quiz_json(root, quiz)?),
    }
}

/// Saves the quiz of the draft `draft` with its media as a quiz file: over
/// the quiz file it came from, unless `save_as`, else where the quizmaster
/// picks (none when they cancel; a plain JSON quiz is never written over).
/// Gives the file's path and whether Save writes over it from now on.
/// Save over the source file is refused when another program changed it
/// since (`QuizFileChanged`), unless `overwrite`: the editor asks first.
/// A write of the draft that failed is mended by it (`UnkeptEdits::saved`).
/// Once the file is written the save is done, also when the draft's
/// pointer cannot be written (`record_save`).
/// Refused during a show (`DiskWork`).
#[tauri::command]
pub async fn editor_save(app: AppHandle, window: Window, draft: String, quiz: Quiz, save_as: bool, overwrite: bool, picker: Picker) -> CmdResult<Option<SavedDraft>> {
    let source = on_draft(app.clone(), draft.clone(), |_, _, _, pointer| Ok(pointer.source_path.map(PathBuf::from))).await?;
    let (path, in_place) = match source {
        Some(source) if !save_as && is_quiz_file(&source) => (source, true),
        source => match dialogs::pick_save(window, picker, quiz_file::EXTENSION, source).await? {
            Some(path) => (path, false),
            None => return Ok(None),
        },
    };
    let id = draft.clone();
    let saved = with_drafts(app.clone(), move |app, dir, unwritten| {
        let (root, pointer) = current_known(dir, unwritten, &id)?;
        let _disk = DiskWork::begin(app)?;
        refuse_changed_source(&pointer, &path, in_place, overwrite)?;
        quiz_file::write_quiz_json(&root, &quiz)?;
        // A quiz in a design made on this computer, or brought by its quiz file, carries it (TH-6).
        let theme = crate::themes::package_for(app, quiz.theme.as_deref(), &root);
        quiz_file::save(&quiz, &root, &path, theme.as_deref())?;
        let saved = record_save(dir, unwritten, pointer, &path);
        app.state::<RecentFiles>().remember(&saved);
        Ok(Some(SavedDraft { saves_in_place: is_quiz_file(&path), path: saved }))
    })
    .await?;
    app.state::<UnkeptEdits>().saved(&draft);
    Ok(saved)
}

/// Records that the draft of `pointer` was saved as the quiz file `path`,
/// stamped as it is now, and gives that path. The file is written, so a
/// pointer that cannot be written is kept in memory as the draft's
/// (`Unwritten`) rather than fail the save: failing it would leave the next
/// Save taking its own file for another program's change, or writing to the
/// file before a Save As.
fn record_save(dir: &Path, unwritten: &mut Unwritten, pointer: Pointer, path: &Path) -> String {
    let saved = path.to_string_lossy().into_owned();
    let source_stamp = stamp_now(path);
    unwritten.write_saved(dir, Pointer { source_path: Some(saved.clone()), unsaved: false, dropped: Vec::new(), source_stamp, ..pointer });
    saved
}

/// Whether `path` names a quiz file (not a plain JSON quiz).
fn is_quiz_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(quiz_file::EXTENSION))
}

/// Copies a picture, sound or video of `kinds` that the quizmaster picks
/// into the draft `draft` and returns its reference (none when they cancel).
/// Refused during a show (`DiskWork`).
#[tauri::command]
pub async fn editor_add_media(app: AppHandle, window: Window, draft: String, kinds: Vec<MediaKind>, picker: Picker) -> CmdResult<Option<String>> {
    let Some(path) = dialogs::pick_file(window, picker, media_player::extensions(&kinds)).await? else { return Ok(None) };
    media_player::of_kind(&media_player::file_name(&path), &kinds)?;
    on_draft(app, draft, move |app, _, root, _| {
        let _disk = DiskWork::begin(app)?;
        Ok(Some(quiz_file::import_media(&root, quiz_file::MediaSource::File(&path))?))
    })
    .await
}

/// The header that names the draft a dropped file is for: a command whose
/// body is a file's bytes takes no other arguments.
const DRAFT_HEADER: &str = "draft";

/// Copies a picture or video dropped into the AI panel, sent as its bytes
/// with its name in `media_player::DROPPED_NAME_HEADER` and the draft in
/// `DRAFT_HEADER`, into that draft, and returns its reference. Refused during
/// a show (`DiskWork`).
#[tauri::command]
pub async fn editor_add_dropped_media(app: AppHandle, request: Request<'_>) -> CmdResult<String> {
    let (name, draft) = (media_player::header(&request, media_player::DROPPED_NAME_HEADER), media_player::header(&request, DRAFT_HEADER));
    let bytes = media_player::dropped_bytes(&request, &name)?;
    media_player::of_kind(&name, &[MediaKind::Image, MediaKind::Video])?;
    on_draft(app, draft, move |app, _, root, _| {
        let _disk = DiskWork::begin(app)?;
        Ok(quiz_file::import_media(&root, quiz_file::MediaSource::Bytes { name: &name, bytes: &bytes })?)
    })
    .await
}

/// Of the media `references` the AI panel gave, those in the draft `draft`;
/// none in the place of one that is not.
pub(crate) async fn draft_media(app: AppHandle, draft: String, references: Vec<Option<String>>) -> CmdResult<Vec<Option<String>>> {
    on_draft(app, draft, move |_, _, root, _| {
        let there = |reference: &String| quiz_core::is_safe_reference(reference) && root.join(reference).is_file();
        Ok(references.into_iter().map(|reference| reference.filter(there)).collect())
    })
    .await
}

/// A name for a new category that none of `categories` has (spec QZ-10).
#[tauri::command]
pub fn editor_category_name(categories: Vec<Category>, base: String) -> String {
    quiz_core::fresh_category_name(&categories, &base)
}

/// Reads questions from a spreadsheet the quizmaster picks (none when they
/// cancel) and copies the media they use into the draft; the editor
/// inserts the slides as one change (spec QZ-8), giving a row that names
/// one of the draft's categories its look. Refused during a show
/// (`DiskWork`).
#[tauri::command]
pub async fn editor_import_sheet(app: AppHandle, window: Window, draft: String, picker: Picker) -> CmdResult<Option<SheetImport>> {
    let Some(path) = dialogs::pick_file(window, picker, quiz_file::SHEET_EXTENSIONS.to_vec()).await? else { return Ok(None) };
    // The sheet reader may take until its time limit: the draft stays free
    // for other commands meanwhile.
    let (read, reader) = (path.clone(), app.clone());
    let tables = off_ui(move || {
        let _disk = DiskWork::begin(&reader)?;
        crate::sheet_reader::read_tables(&read)
    })
    .await?;
    on_draft(app, draft, move |app, _, root, _| {
        let _disk = DiskWork::begin(app)?;
        let quiz = quiz_file::read_quiz_json(&root)?;
        let categories = quiz.categories;
        // Shuffles the answers of a question with none marked right.
        let seed = nanos_now() as u64;
        Ok(Some(quiz_file::import_sheet(&path, &tables, &categories, &root, seed, quiz.settings.language)?))
    })
    .await
}

/// The character between the cells of a CSV file. Excel splits a CSV file
/// it opens at the system's list separator, a semicolon where the decimal
/// separator is a comma (as in Czech).
#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum ListSeparator {
    Semicolon,
    Comma,
}

impl ListSeparator {
    pub fn byte(self) -> u8 {
        match self {
            ListSeparator::Semicolon => b';',
            ListSeparator::Comma => b',',
        }
    }
}

/// Writes the quiz of the draft `draft` as a CSV file the quizmaster picks
/// (none when they cancel), with its media next to it and its column
/// headings in `language`, the quizmaster's (spec QZ-8).
#[tauri::command]
pub async fn editor_export_sheet(
    app: AppHandle,
    window: Window,
    draft: String,
    quiz: Quiz,
    separator: ListSeparator,
    language: QuizLanguage,
    picker: Picker,
) -> CmdResult<Option<SheetExport>> {
    let Some(path) = dialogs::pick_save(window, picker, quiz_file::CSV_EXTENSION, None).await? else { return Ok(None) };
    on_draft(app, draft, move |_, _, root, _| Ok(Some(quiz_file::export_sheet(&quiz, &root, &path, separator.byte(), language)?))).await
}

/// Discards the draft, also one that cannot be read: the quizmaster chose to.
#[tauri::command]
pub async fn editor_close(app: AppHandle) -> CmdResult<()> {
    with_drafts(app, |app, dir, unwritten| {
        let pointer = dir.join(POINTER_FILE);
        match fs::remove_file(&pointer) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(AppError::file(FileAction::Write, &pointer, e)),
            _ => {}
        }
        unwritten.forget();
        prune(app, dir, None);
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("buzzdome-editor-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Here and not in quiz-core: Tauri turns on serde_json's `raw_value`,
    /// which reads such text again (RUSTSEC-2026-0650).
    #[test]
    fn a_quiz_nested_too_deep_is_refused() {
        let mut nested = "1".to_string();
        for _ in 0..400 {
            let text = format!("{}{nested}{}", "[".repeat(120), "]".repeat(120)).replace('\\', "\\u005c").replace('"', "\\u0022");
            nested = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
        }
        for deep in [nested, format!("{}1{}", "[".repeat(100_000), "]".repeat(100_000))] {
            let json = format!(r#"{{"schemaVersion":1,"title":"Quiz","slides":[],"more":{deep}}}"#);
            assert!(matches!(Quiz::from_json(&json), Err(quiz_core::QuizJsonError::Syntax(_))));
        }
    }

    #[test]
    fn the_editor_is_told_warnings_apart_from_problems() {
        let root = editor_dir("checked");
        let empty = Quiz::new("Quiz", Vec::new());
        assert_eq!(checked(&empty, &root), Checked { problems: Vec::new(), warnings: empty.warnings() });
        let mut quiz = Quiz::from_json(crate::DEMO_QUIZ).unwrap();
        let question = quiz.slides.iter_mut().find(|slide| matches!(slide.content, quiz_core::SlideContent::Question(_))).unwrap();
        question.picture = Some("media/gone.png".into());
        if let quiz_core::SlideContent::Question(question) = &mut question.content {
            question.text.clear();
        }
        let found = checked(&quiz, &root);
        assert!(!found.problems.is_empty() && !found.warnings.is_empty(), "{found:?}");
        assert!(found.problems.iter().all(|found| !found.problem.is_warning()), "{found:?}");
        assert!(found.warnings.iter().all(|found| found.problem.is_warning()), "{found:?}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_change_not_kept_yet_counts_as_unsaved_until_a_later_write_works() {
        let unkept = UnkeptEdits::default();
        assert!(!unkept.has("draft-1"));
        // Under way.
        unkept.begin("draft-1", true, 1);
        assert!(unkept.has("draft-1"));
        unkept.end("draft-1", true, true);
        assert!(!unkept.has("draft-1"), "kept: the pointer says it");
        // Failed, then tried again and failed, then kept.
        unkept.begin("draft-1", true, 2);
        unkept.end("draft-1", true, false);
        assert!(unkept.has("draft-1"), "the change is in neither the draft nor the file");
        unkept.begin("draft-1", true, 3);
        unkept.end("draft-1", true, false);
        assert!(unkept.has("draft-1"));
        assert!(!unkept.has("draft-2"), "another draft has nothing unkept");
        unkept.begin("draft-1", true, 4);
        unkept.end("draft-1", true, true);
        assert!(!unkept.has("draft-1"));
        // A quiz the file has (undone back to it, say) loses nothing, kept or not.
        unkept.begin("draft-1", true, 5);
        unkept.end("draft-1", true, false);
        unkept.begin("draft-1", false, 6);
        assert!(unkept.has("draft-1"), "not kept yet");
        unkept.end("draft-1", false, false);
        assert!(!unkept.has("draft-1"));
        // Two writes under way, the first one ends.
        unkept.begin("draft-1", true, 7);
        unkept.begin("draft-1", true, 8);
        unkept.end("draft-1", true, true);
        assert!(unkept.has("draft-1"), "the second is still under way");
        unkept.end("draft-1", true, true);
        assert!(!unkept.has("draft-1"));
        // A failed write, then the quiz is saved: its changes are in the file.
        unkept.begin("draft-1", true, 9);
        unkept.end("draft-1", true, false);
        unkept.saved("draft-1");
        assert!(!unkept.has("draft-1"), "saved");
        // A write under way when the save ends still counts.
        unkept.begin("draft-1", true, 10);
        unkept.saved("draft-1");
        assert!(unkept.has("draft-1"), "still under way");
        unkept.end("draft-1", true, true);
        assert!(!unkept.has("draft-1"));
        unkept.saved("draft-2");
        assert!(!unkept.has("draft-2"), "nothing to forget");
    }

    #[test]
    fn an_edit_is_marked_unsaved_before_its_quiz_is_written() {
        let dir = editor_dir("keep-edit");
        let quiz = Quiz::new("Edited", Vec::new());
        let saved = Pointer { folder: "draft-1".into(), source_path: None, unsaved: false, dropped: Vec::new(), source_stamp: None };
        // The draft's folder is not there, so writing its quiz fails.
        write_pointer(&dir, &saved).unwrap();
        assert!(keep_edit(&dir, &dir.join("draft-1"), &mut Unwritten::default(), saved.clone(), &quiz, true).is_err());
        assert!(read_pointer(&dir).unwrap().unwrap().unsaved, "a crash now still asks before closing");
        // Back to the file's quiz: the pointer says unsaved until the quiz is written.
        let unsaved = Pointer { unsaved: true, ..saved.clone() };
        write_pointer(&dir, &unsaved).unwrap();
        assert!(keep_edit(&dir, &dir.join("draft-1"), &mut Unwritten::default(), unsaved.clone(), &quiz, false).is_err());
        assert!(read_pointer(&dir).unwrap().unwrap().unsaved);
        // Both written, the flag as given.
        fs::create_dir_all(dir.join("draft-1")).unwrap();
        for (pointer, flag) in [(saved.clone(), true), (unsaved.clone(), false), (saved, false), (unsaved, true)] {
            write_pointer(&dir, &pointer).unwrap();
            keep_edit(&dir, &dir.join("draft-1"), &mut Unwritten::default(), pointer, &quiz, flag).unwrap();
            assert_eq!(read_pointer(&dir).unwrap().unwrap().unsaved, flag);
            assert_eq!(quiz_file::read_quiz_json(&dir.join("draft-1")).unwrap().title, "Edited");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_edit_held_back_by_a_file_operation_counts_as_unsaved_until_its_write_arrives() {
        let unkept = UnkeptEdits::default();
        unkept.wait("d", 5);
        assert!(unkept.has("d"), "the editor holds an edit");
        // A write given before the held edit does not carry it.
        unkept.begin("d", true, 4);
        unkept.end("d", true, true);
        assert!(unkept.has("d"));
        // The held edit's write carries it, even one of the file's quiz.
        unkept.begin("d", false, 5);
        unkept.end("d", false, true);
        assert!(!unkept.has("d"));
        // Another draft's held edit is its own.
        unkept.wait("other", 3);
        assert!(!unkept.has("d"));
        assert!(unkept.has("other"));
        // The latest held edit counts.
        unkept.wait("d", 9);
        unkept.wait("d", 7);
        unkept.begin("d", true, 8);
        unkept.end("d", true, true);
        assert!(unkept.has("d"), "edit 9 has not arrived");
        unkept.begin("d", true, 9);
        unkept.end("d", true, true);
        assert!(!unkept.has("d"));
    }

    #[test]
    fn a_command_for_a_draft_that_another_replaced_is_refused() {
        let dir = editor_dir("replaced");
        assert_eq!(current(&dir, "draft-1").unwrap_err(), AppError::NoDraft);
        let pointer = Pointer { folder: "draft-2".into(), source_path: None, unsaved: false, dropped: Vec::new(), source_stamp: None };
        write_pointer(&dir, &pointer).unwrap();
        assert_eq!(current(&dir, "draft-1").unwrap_err(), AppError::DraftChanged);
        assert_eq!(current(&dir, "draft-2").unwrap().0, dir.join("draft-2"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_draft_whose_quiz_does_not_read_is_not_replaced() {
        let dir = editor_dir("quiz-unread");
        let pointer = Pointer { folder: "draft-1".into(), source_path: None, unsaved: true, dropped: Vec::new(), source_stamp: None };
        write_pointer(&dir, &pointer).unwrap();
        // Its folder is gone, then its quiz.json does not parse.
        assert_eq!(new_draft_folder(&dir, &mut Unwritten::default()).unwrap_err(), AppError::MissingQuizJson);
        fs::create_dir_all(dir.join("draft-1")).unwrap();
        fs::write(dir.join("draft-1/quiz.json"), "{ broken").unwrap();
        assert!(matches!(new_draft_folder(&dir, &mut Unwritten::default()), Err(AppError::BadQuizJson { .. })));
        quiz_file::write_quiz_json(&dir.join("draft-1"), &Quiz::new("Kept", Vec::new())).unwrap();
        let (folder, root) = new_draft_folder(&dir, &mut Unwritten::default()).unwrap();
        assert_eq!(root, dir.join(&folder));
        assert_ne!(folder, "draft-1");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_pointer_that_does_not_read_is_no_reason_to_start_afresh() {
        let dir = editor_dir("unread");
        assert!(read_pointer(&dir).unwrap().is_none(), "no pointer, no draft");
        for broken in ["{ not json", r#"{"folder":"../elsewhere","sourcePath":null,"unsaved":true}"#] {
            fs::write(dir.join(POINTER_FILE), broken).unwrap();
            assert!(matches!(read_pointer(&dir), Err(AppError::DraftNotRead { .. })), "{broken}");
            assert!(matches!(new_draft_folder(&dir, &mut Unwritten::default()), Err(AppError::DraftNotRead { .. })), "{broken}");
            assert!(matches!(current(&dir, "draft-1"), Err(AppError::DraftNotRead { .. })), "{broken}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_left_out_value_another_build_named_does_not_refuse_the_draft() {
        let dir = editor_dir("dropped-unknown");
        let known = ValidationError::of_quiz(quiz_core::Problem::ThemeUnread);
        let pointer = serde_json::json!({
            "folder": "draft-1",
            "sourcePath": null,
            "unsaved": true,
            "dropped": [known, { "slideId": "s1", "problem": { "code": "fromANewerBuild" } }],
        });
        fs::write(dir.join(POINTER_FILE), pointer.to_string()).unwrap();
        let read = read_pointer(&dir).unwrap().unwrap();
        assert_eq!((read.folder.as_str(), read.unsaved, read.dropped), ("draft-1", true, vec![known]));
        // An entry an older build wrote, before problems said whether they are on the welcome screen.
        let older = serde_json::json!({ "folder": "draft-1", "sourcePath": null, "unsaved": true, "dropped": [{ "slideId": null, "problem": { "code": "themeUnread" } }] });
        fs::write(dir.join(POINTER_FILE), older.to_string()).unwrap();
        assert_eq!(read_pointer(&dir).unwrap().unwrap().dropped, [ValidationError::of_quiz(quiz_core::Problem::ThemeUnread)]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A pointer to the quiz file `source`, stamped as it is now.
    fn stamped(source: &Path) -> Pointer {
        let source_stamp = stamp_now(source);
        assert!(source_stamp.is_some(), "the file is there");
        Pointer { folder: "draft-1".into(), source_path: Some(source.to_string_lossy().into_owned()), unsaved: true, dropped: Vec::new(), source_stamp }
    }

    #[test]
    fn a_source_file_another_program_wrote_over_counts_as_changed() {
        let dir = editor_dir("source-changed");
        let source = dir.join("final.quiz");
        fs::write(&source, b"the quiz as opened").unwrap();
        let pointer = stamped(&source);
        assert!(!source_changed(&pointer, stamp_now(&source)), "untouched");
        fs::write(&source, b"the colleague's corrected quiz").unwrap();
        assert!(source_changed(&pointer, stamp_now(&source)), "written over");
        // Saved since: the pointer has the new stamp, so nothing changed.
        assert!(!source_changed(&stamped(&source), stamp_now(&source)));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_source_file_on_a_usb_stick_has_not_changed_when_the_clocks_change() {
        // FAT keeps local time: after a daylight-saving change or in another
        // time zone the same untouched file reads hours apart, and to 2 s.
        let then = FileStamp { size: 1_000, modified_ms: 1_700_000_000_000 };
        let pointer = Pointer { folder: "draft-1".into(), source_path: None, unsaved: false, dropped: Vec::new(), source_stamp: Some(then) };
        let at = |shift_ms: i64| Some(FileStamp { modified_ms: then.modified_ms.checked_add_signed(shift_ms).unwrap(), ..then });
        for shift_ms in [3_600_000, -3_600_000, 5 * 3_600_000 + 1_800_000, -14 * 3_600_000, 3_600_000 + 1_999, 1_998, -2_000] {
            assert!(!source_changed(&pointer, at(shift_ms)), "{shift_ms} ms");
        }
        // Another time, or another size: changed.
        for shift_ms in [10_000, 3_600_000 + 60_000, 15 * 3_600_000] {
            assert!(source_changed(&pointer, at(shift_ms)), "{shift_ms} ms");
        }
        assert!(source_changed(&pointer, Some(FileStamp { size: 999, ..then })));
    }

    #[test]
    fn a_source_file_that_is_gone_or_was_never_stamped_has_not_changed() {
        let dir = editor_dir("source-gone");
        let source = dir.join("final.quiz");
        fs::write(&source, b"the quiz as opened").unwrap();
        let pointer = stamped(&source);
        fs::remove_file(&source).unwrap();
        assert!(!source_changed(&pointer, stamp_now(&source)), "saving makes it again and loses nothing");
        fs::write(&source, b"another quiz from an older build's time").unwrap();
        let unknown = Pointer { source_stamp: None, ..pointer };
        assert!(!source_changed(&unknown, stamp_now(&source)), "nothing is known about it");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn save_over_a_changed_source_file_is_refused_unless_chosen_and_writes_nothing() {
        let dir = editor_dir("save-refused");
        let source = dir.join("final.quiz");
        fs::write(&source, b"the quiz as opened").unwrap();
        let pointer = stamped(&source);
        write_pointer(&dir, &pointer).unwrap();
        fs::write(&source, b"the colleague's corrected quiz").unwrap();
        assert_eq!(refuse_changed_source(&pointer, &source, true, false), Err(AppError::QuizFileChanged { name: "final.quiz".into() }));
        assert_eq!(fs::read(&source).unwrap(), b"the colleague's corrected quiz");
        let kept = read_pointer(&dir).unwrap().unwrap();
        assert_eq!((kept.unsaved, kept.source_stamp), (true, pointer.source_stamp), "the draft is as it was");
        // Chosen to overwrite, or a file picked in the save dialog: no question.
        assert_eq!(refuse_changed_source(&pointer, &source, true, true), Ok(()));
        assert_eq!(refuse_changed_source(&pointer, &source, false, false), Ok(()));
        // An untouched source is saved over without asking.
        assert_eq!(refuse_changed_source(&stamped(&source), &source, true, false), Ok(()));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_restored_draft_tells_that_its_source_file_changed() {
        let dir = editor_dir("describe-changed");
        let source = dir.join("final.quiz");
        fs::write(&source, b"the quiz as opened").unwrap();
        let pointer = stamped(&source);
        let quiz = Quiz::new("Quiz", Vec::new());
        assert!(!describe(&dir, pointer.clone(), quiz.clone()).source_changed);
        fs::write(&source, b"the colleague's corrected quiz").unwrap();
        assert!(describe(&dir, pointer.clone(), quiz.clone()).source_changed);
        // A network path is not looked at to tell.
        let network = Pointer { source_path: Some(r"\\server\share\final.quiz".into()), ..pointer };
        assert!(!describe(&dir, network, quiz.clone()).source_changed);
        // A plain JSON quiz is never written over by Save, so its changes are not told.
        let json = dir.join("final.json");
        fs::write(&json, b"{}").unwrap();
        let opened = stamped(&json);
        fs::write(&json, b"{\"title\": \"changed\"}").unwrap();
        assert!(source_changed(&opened, stamp_now(&json)), "the file did change");
        let described = describe(&dir, opened, quiz);
        assert!(!described.saves_in_place);
        assert!(!described.source_changed);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Makes writing `draft.json` in `dir` fail (as a full disk or another
    /// program's lock would), or work again.
    fn block_pointer(dir: &Path, blocked: bool) {
        let path = dir.join(POINTER_FILE);
        if blocked {
            let _ = fs::remove_file(&path);
            fs::create_dir_all(path.join("held")).unwrap();
        } else {
            fs::remove_dir_all(&path).unwrap();
        }
    }

    #[test]
    fn a_save_whose_pointer_write_fails_is_still_known_as_saved_and_the_pointer_is_written_later() {
        let dir = editor_dir("save-pointer-fails");
        let root = dir.join("draft-1");
        fs::create_dir_all(&root).unwrap();
        let quiz = Quiz::new("Quiz", Vec::new());
        quiz_file::write_quiz_json(&root, &quiz).unwrap();
        let source = dir.join("final.quiz");
        quiz_file::save(&quiz, &root, &source, None).unwrap();
        let opened = stamped(&source);
        write_pointer(&dir, &opened).unwrap();
        let mut unwritten = Unwritten::default();
        // Save: the file is written, then its pointer is not.
        let mut edited = quiz.clone();
        edited.title = "Quiz, corrected and longer".into();
        quiz_file::save(&edited, &root, &source, None).unwrap();
        block_pointer(&dir, true);
        assert_eq!(record_save(&dir, &mut unwritten, opened.clone(), &source), source.to_string_lossy());
        // The next Save over it is not taken for another program's change.
        let (_, known) = current_known(&dir, &mut unwritten, "draft-1").unwrap();
        assert_eq!((known.unsaved, known.source_stamp), (false, stamp_now(&source)));
        assert_eq!(refuse_changed_source(&known, &source, true, false), Ok(()));
        // Save As to another file, whose pointer is not written either: the next Save goes there.
        let other = dir.join("copy.quiz");
        quiz_file::save(&edited, &root, &other, None).unwrap();
        record_save(&dir, &mut unwritten, known, &other);
        let (_, known) = current_known(&dir, &mut unwritten, "draft-1").unwrap();
        assert_eq!(known.source_path.as_deref(), Some(other.to_string_lossy().as_ref()));
        assert_eq!(known.source_stamp, stamp_now(&other));
        // Once it can be written, the next command writes it.
        block_pointer(&dir, false);
        let (_, known) = current_known(&dir, &mut unwritten, "draft-1").unwrap();
        let stored = read_pointer(&dir).unwrap().unwrap();
        assert_eq!((stored.source_path, stored.source_stamp, stored.unsaved), (known.source_path, known.source_stamp, false));
        assert!(unwritten.0.is_none());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_edit_after_a_save_whose_pointer_was_not_written_marks_the_saved_pointer_unsaved() {
        let dir = editor_dir("edit-after-unwritten");
        let root = dir.join("draft-1");
        fs::create_dir_all(&root).unwrap();
        let quiz = Quiz::new("Quiz", Vec::new());
        quiz_file::write_quiz_json(&root, &quiz).unwrap();
        let source = dir.join("final.quiz");
        quiz_file::save(&quiz, &root, &source, None).unwrap();
        let opened = stamped(&source);
        write_pointer(&dir, &opened).unwrap();
        let mut unwritten = Unwritten::default();
        block_pointer(&dir, true);
        record_save(&dir, &mut unwritten, opened, &source);
        // An edit while it still cannot be written fails, and leaves the saved pointer known.
        let (_, known) = current_known(&dir, &mut unwritten, "draft-1").unwrap();
        assert!(keep_edit(&dir, &root, &mut unwritten, known, &quiz, true).is_err());
        assert!(!current_known(&dir, &mut unwritten, "draft-1").unwrap().1.unsaved);
        // One once it can be: the saved pointer, marked unsaved, is the draft's.
        block_pointer(&dir, false);
        fs::write(dir.join(POINTER_FILE), serde_json::to_string(&Pointer { source_stamp: None, ..stamped(&source) }).unwrap()).unwrap();
        let known = unwritten.0.clone().unwrap();
        keep_edit(&dir, &root, &mut unwritten, known, &quiz, true).unwrap();
        assert!(unwritten.0.is_none());
        let stored = read_pointer(&dir).unwrap().unwrap();
        assert_eq!((stored.unsaved, stored.source_stamp), (true, stamp_now(&source)));
        assert!(current_known(&dir, &mut unwritten, "draft-1").unwrap().1.unsaved, "not written back as saved");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_edit_after_a_save_whose_pointer_was_not_written_is_kept_while_the_stored_pointer_says_unsaved() {
        let dir = editor_dir("edit-stored-unsaved");
        let root = dir.join("draft-1");
        fs::create_dir_all(&root).unwrap();
        let quiz = Quiz::new("Quiz", Vec::new());
        quiz_file::write_quiz_json(&root, &quiz).unwrap();
        let source = dir.join("final.quiz");
        quiz_file::save(&quiz, &root, &source, None).unwrap();
        // Edited, then saved: the stored pointer says unsaved, and another program holds it.
        let edited = stamped(&source);
        write_pointer(&dir, &edited).unwrap();
        let mut unwritten = Unwritten::default();
        POINTER_WRITE_FAILS.set(true);
        record_save(&dir, &mut unwritten, edited, &source);
        let (_, known) = current_known(&dir, &mut unwritten, "draft-1").unwrap();
        assert!(!known.unsaved);
        // The next edit is written to the draft, under the stored pointer that says unsaved.
        let mut changed = quiz.clone();
        changed.title = "Changed after the save".into();
        keep_edit(&dir, &root, &mut unwritten, known, &changed, true).unwrap();
        assert_eq!(quiz_file::read_quiz_json(&root).unwrap().title, "Changed after the save");
        assert!(read_pointer(&dir).unwrap().unwrap().unsaved, "a crash now still asks before closing");
        let (_, known) = current_known(&dir, &mut unwritten, "draft-1").unwrap();
        assert_eq!((known.unsaved, known.source_stamp), (true, stamp_now(&source)));
        // Once it can be written, the next command stores it, marked unsaved.
        POINTER_WRITE_FAILS.set(false);
        current_known(&dir, &mut unwritten, "draft-1").unwrap();
        assert!(unwritten.0.is_none());
        let stored = read_pointer(&dir).unwrap().unwrap();
        assert_eq!((stored.unsaved, stored.source_stamp), (true, stamp_now(&source)));
        // Under a stored pointer that says saved, an edit that cannot mark it is not written.
        let saved = Pointer { unsaved: false, ..stamped(&source) };
        write_pointer(&dir, &saved).unwrap();
        POINTER_WRITE_FAILS.set(true);
        assert!(keep_edit(&dir, &root, &mut Unwritten::default(), saved, &quiz, true).is_err());
        POINTER_WRITE_FAILS.set(false);
        assert_eq!(quiz_file::read_quiz_json(&root).unwrap().title, "Changed after the save");
        assert!(!read_pointer(&dir).unwrap().unwrap().unsaved);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_pointer_keeps_its_source_stamp_and_one_without_it_reads() {
        let dir = editor_dir("stamp-pointer");
        let source = dir.join("final.quiz");
        fs::write(&source, b"the quiz as opened").unwrap();
        let pointer = stamped(&source);
        write_pointer(&dir, &pointer).unwrap();
        assert_eq!(read_pointer(&dir).unwrap().unwrap().source_stamp, pointer.source_stamp);
        // A draft.json an older build wrote has no stamp.
        let older = serde_json::json!({ "folder": "draft-1", "sourcePath": source.to_string_lossy(), "unsaved": true });
        fs::write(dir.join(POINTER_FILE), older.to_string()).unwrap();
        let read = read_pointer(&dir).unwrap().unwrap();
        assert_eq!((read.unsaved, read.source_stamp), (true, None));
        // A pointer without a stamp writes none.
        write_pointer(&dir, &read).unwrap();
        assert!(!fs::read_to_string(dir.join(POINTER_FILE)).unwrap().contains("sourceStamp"));
        fs::remove_dir_all(&dir).unwrap();
    }
}
