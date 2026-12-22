//! Errors of the app's commands. Each has a code and parameters, never an
//! English sentence: the UI words them in the quizmaster's language
//! (`errorText` in `app/src/i18n.ts`). `detail` fields carry the system's own
//! message, which the UI shows as it is.

use crate::session::{NotSaved, ResumeError};
use buzzers::colours::ColourClash;
use buzzers::learned::LearnError;
use lights::setup::SetupError;
use quiz_core::{BoardError, BuzzerId, Button, GameError, QuizJsonError, ShapeChange, SheetError, ValidationError, MAX_TEAMS};
use quiz_file::{FileAction, QuizFileError};
use serde::Serialize;
use std::io;
use std::path::Path;
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS, thiserror::Error)]
#[ts(export)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum AppError {
    // The show.
    #[error("no show is running")]
    NoShow,
    #[error("a show is running; end it first")]
    ShowRunning,
    /// Media are copied into the library only between shows: a large copy
    /// would compete with the show for the disk.
    #[error("media are not copied during a show")]
    MediaDuringShow,
    #[error("a show is starting")]
    ShowStarting,
    #[error("there is no show to resume")]
    NoShowToResume,
    /// A new show would put the last show, not finished (or not readable),
    /// out of Resume's reach, and the start did not say the quizmaster
    /// agreed (`may_replace_latest`).
    #[error("the last show is not finished; a new one replaces it only when asked to")]
    UnfinishedShow,
    #[error("this command does not apply in the current step")]
    NotNow,
    #[error("unknown buzzer {buzzer}")]
    UnknownBuzzer { buzzer: BuzzerId },
    #[error("no slide {slide}")]
    NoSuchSlide { slide: usize },
    /// The theme is not one made on this computer: one of the app's own, or deleted already.
    #[error("no theme {id} was made on this computer")]
    NoSuchTheme { id: String },
    #[error("buzzer {buzzer} already exists")]
    DuplicateBuzzer { buzzer: BuzzerId },
    #[error("more than {max} team names")]
    TooManyTeams { max: usize },
    /// The show's journal cannot be written, so the change was not made.
    #[error("the show cannot be saved: {detail}")]
    ShowNotSaved { detail: String },
    /// An earlier write to the show's journal failed and could not be taken
    /// back, so nothing more is saved until the show is resumed.
    #[error("the show's journal could not be repaired after a failed write")]
    JournalBroken,
    /// The projector window gave a command its keys do not stand for, which
    /// only the Director may give (`may_give`); or a window the app does not
    /// know gave one.
    #[error("the projector cannot give this command")]
    NotFromProjector,
    /// The show thread stopped (a bug), so the show takes no more commands;
    /// it can be resumed after a restart.
    #[error("the show stopped; restart the app and resume it")]
    ShowStopped,
    /// The show thread got stuck on something earlier (a journal write that
    /// does not finish, `SaveHangs`) before it began the command, so the
    /// command was given up: it is never made.
    #[error("the show is still busy with an earlier step; this one was not made")]
    ShowBusy,
    /// The show thread has been busy with one thing for
    /// `show_thread::STUCK_AFTER`: a journal write that does not finish,
    /// as when the disk does not answer. Presses wait for it.
    #[error("saving the show does not finish")]
    SaveHangs,
    #[error("the last show cannot be read: {detail}")]
    ShowNotRead { detail: String },
    /// Line `line` of the last show's journal does not read, so the show is
    /// not resumed and its journal is left as it is.
    #[error("line {line} of the last show's journal does not read")]
    JournalDamaged { line: usize },
    /// A file the app keeps (`app_file`) could not be read when the app
    /// started, so it is not written over until the app reads it again.
    #[error("{path} could not be read, so it is not written over")]
    FileLeftUnread { path: String },
    /// A resumed show began under rules its journal may not replay the same
    /// under (`SessionMeta::rules_changed`); it runs.
    #[error("the show began in another version of the app; its scores may differ")]
    RulesChanged,
    /// A resumed show's media are in a folder the windows may not load
    /// from; it runs without them.
    #[error("the show's media are in {folder}, which the windows may not load from")]
    MediaFolderRefused { folder: String },
    /// A resumed show could not take its quiz as edited since it began
    /// (`Command::TakeQuiz`): its slides differ (`change`), or it could
    /// not be saved; it runs with the quiz it had.
    #[error("the show goes on without the quiz's edits: {change:?}")]
    EditsNotTaken { change: Option<ShapeChange> },
    /// A resumed show took its quiz as edited, but for the question on
    /// screen (`slide`), whose results stand as scored (`Game::scored_slide`).
    #[error("slide {slide} keeps the version it was played in")]
    EditedSlideKept { slide: usize },
    /// A resumed show stopped while the question on `slide` was in play: it
    /// starts again, its answers and score changes taken back
    /// (`Game::recovery_command`), and waits for the quizmaster.
    #[error("the question on slide {slide} was in play when the show stopped; it starts again")]
    QuestionRestarted { slide: usize },
    /// A resumed show stopped while it counted down to a step it takes by
    /// itself: the step waits for the quizmaster (`Game::recovery_command`).
    #[error("the step the show was about to take by itself waits")]
    AutoStepHeld,

    // Quiz files and the editor.
    /// `detail` is the system's own words, for a `reason` the UI cannot word.
    #[error("cannot {action:?} {path}: {detail}")]
    File { action: FileAction, path: String, reason: FileReason, detail: String },
    #[error("the file is not a quiz file: {detail}")]
    NotAQuizFile { detail: String },
    #[error("the quiz file has no quiz.json")]
    MissingQuizJson,
    #[error("quiz.json cannot be read: {detail}")]
    BadQuizJson { detail: String },
    #[error("the quiz file uses schema version {found}, this app supports up to {supported}")]
    NewerSchema { found: u32, supported: u32 },
    #[error("the quiz file unpacks to more than {max_mb} MB")]
    #[serde(rename_all = "camelCase")]
    TooLarge { max_mb: u64 },
    #[error("the quiz file has more than {max} files")]
    TooManyFiles { max: usize },
    /// A file of more ZIP end records than a quiz file holds
    /// (`quiz_file::MAX_END_RECORDS`): not a quiz file, and refused before
    /// it is opened, which would read its entries again for each of them.
    #[error("the file has more than {max} ZIP end records")]
    TooManyEndRecords { max: usize },
    #[error("quiz.json is larger than {max_mb} MB")]
    #[serde(rename_all = "camelCase")]
    QuizJsonTooLarge { max_mb: u64 },
    #[error("the quiz has problems: {problems:?}")]
    QuizInvalid { problems: Vec<ValidationError> },
    #[error("no quiz is open in the editor")]
    NoDraft,
    /// The recent file the editor was asked to open is not in the list.
    #[error("the file is no longer in the recent files")]
    NotRecent,
    /// The recent quiz file `name` is gone from its folder, and so from
    /// the recent list.
    #[error("the quiz file {name} is no longer there")]
    QuizFileGone { name: String },
    /// The editor's quiz file `name` was changed by another program since
    /// the draft was opened from it or saved to it, so Save does not write
    /// over it unless the quizmaster chooses to (`editor_save`).
    #[error("the quiz file {name} has changed since it was opened in the editor")]
    QuizFileChanged { name: String },
    /// The recent quiz file `name` cannot be found, nor its folder `folder`:
    /// it may be on a drive that is not plugged in. It stays on the list.
    #[error("the quiz file {name} cannot be found, nor its folder {folder}")]
    QuizFileUnreachable { name: String, folder: String },
    /// The editor opened another quiz since the command was given.
    #[error("another quiz was opened in the editor meanwhile")]
    DraftChanged,
    /// The editor's `draft.json` does not hold what it should.
    #[error("the editor's draft cannot be read: {detail}")]
    DraftNotRead { detail: String },
    #[error("the spreadsheet cannot be read: {detail}")]
    NotASpreadsheet { detail: String },
    #[error("the spreadsheet is larger than {max_mb} MB, holds more than {max_text_mb} MB of text or has more than {max_rows} rows or {max_columns} columns")]
    #[serde(rename_all = "camelCase")]
    SpreadsheetTooLarge { max_mb: u64, max_text_mb: usize, max_rows: usize, max_columns: usize },
    #[error("a file of team names is larger than {max_kb} KB")]
    #[serde(rename_all = "camelCase")]
    TeamFileTooLarge { max_kb: u64 },
    /// The sheet reader process (`sheet_reader.rs`) needed more memory than
    /// it may have: a file small enough whose cells the parser spreads out.
    #[error("reading the spreadsheet needs more than {max_mb} MB of memory")]
    #[serde(rename_all = "camelCase")]
    SpreadsheetTooComplex { max_mb: u64 },
    /// The sheet reader process (`sheet_reader.rs`) stopped, overran or could not start.
    #[error("the spreadsheet reader failed")]
    SpreadsheetReaderFailed,
    #[error("no sheet has a question column")]
    NoQuestionColumn,

    // AI assistants.
    /// An AI app is not installed for this user: Claude Desktop, which is known by the folder it makes when it first starts.
    #[error("{app} is not installed")]
    AiAppMissing { app: String },
    /// An AI app's configuration file holds something else than its settings, so it is left as it is.
    #[error("{path} is not an AI app's configuration")]
    AiConfigUnreadable { path: String },
    /// No model is chosen for Studio's AI panel yet (File > AI assistants).
    #[error("no model on this computer is chosen")]
    LocalModelNotChosen,
    /// The address given for the model's server is no web address.
    #[error("{url} is no server address")]
    LocalModelBadUrl { url: String },
    /// Nothing answers at the model's address: the server (Ollama, LM
    /// Studio) is not running, or listens elsewhere.
    #[error("no server answers at {url}: {detail}")]
    LocalModelUnreachable { url: String, detail: String },
    /// The server answers but lists no models at its address.
    #[error("{url} lists no models")]
    LocalModelNoList { url: String },
    /// The server does not have the model chosen (deleted since, say).
    #[error("the server has no model {model}")]
    LocalModelMissing { model: String },
    /// The server refused the request; `detail` is its own message.
    #[error("the model's server refused ({status}): {detail}")]
    LocalModelRefused { status: u16, detail: String },
    /// The request did not fit the model's context, even with its texts shortened.
    #[error("the request does not fit the context of model {model}")]
    LocalModelContextFull { model: String },
    /// A reasoning model reasoned up to its length limit and wrote no answer.
    #[error("the model reasoned until its limit and wrote no questions")]
    LocalModelThoughtTooLong,
    #[error("the model took too long")]
    LocalModelTimedOut,
    /// The connection broke while the model wrote.
    #[error("the model's reply broke off: {detail}")]
    LocalModelInterrupted { detail: String },
    /// The server stopped the reply with an error while the model wrote.
    #[error("the model stopped with an error: {detail}")]
    LocalModelFailed { detail: String },
    #[error("the request to the model was cancelled")]
    LocalModelCancelled,
    /// A show began, which stops the AI panel's request or the recording
    /// being written down (`local_model::cancel_for_show`).
    #[error("a show began, so the AI panel stopped")]
    LocalModelStoppedForShow,
    /// The panel asks one request at a time.
    #[error("the model is still writing")]
    LocalModelBusy,
    #[error("nothing asked of the model")]
    LocalModelNothingAsked,
    #[error("more than {max} files for the model")]
    LocalModelTooManyFiles { max: usize },
    #[error("more than {max} pictures for the model")]
    LocalModelTooManyPictures { max: usize },
    /// The model wrote something else than the changes asked for.
    #[error("the model's answer is not changes to the quiz")]
    LocalModelNotChanges,
    /// The model's turn of the conversation was empty.
    #[error("the model said nothing")]
    LocalModelSaidNothing,
    /// The model stopped at its length limit before the changes ended.
    #[error("the model's answer was cut off")]
    LocalModelCutOff,
    /// The model made no change the quiz can take.
    #[error("the model made no changes")]
    LocalModelNoChanges,
    /// The folder chosen for an assistant holds or is inside the app's own data (shows, drafts, settings).
    #[error("{path} holds or is inside Buzzdome's own data")]
    AiFolderNotAllowed { path: String },
    /// The system names no documents folder for the quizmaster, where
    /// assistants work unless they choose another folder.
    #[error("the system has no documents folder")]
    NoDocumentsFolder,

    // The media player.
    #[error("{name} is not a picture, sound or video")]
    NotAMediaFile { name: String },
    #[error("{reference} is not in the media library")]
    NotInLibrary { reference: String },
    #[error("{name} is too large to drop (over {mb} MB)")]
    DroppedFileTooLarge { name: String, mb: u64 },
    #[error("there is no pad {pad} on the sound board")]
    NoSuchPad { pad: usize },

    // The buzzer receiver.
    #[error("USB-HID is not available")]
    UsbUnavailable,
    #[error("USB devices cannot be listed: {detail}")]
    UsbListFailed { detail: String },
    #[error("the receiver is not connected")]
    ReceiverNotConnected,
    #[error("the app knows this receiver's protocol, so its buttons need no teaching")]
    ReceiverNotLearnable,
    #[error("learning was not started")]
    LearnNotStarted,
    #[error("press the button at least {min} times")]
    LearnTooFewPresses { min: usize },
    #[error("the recorded presses differ in length")]
    LearnInconsistent,
    #[error("these presses look the same as buzzer {buzzer} button {button:?}")]
    LearnConflict { buzzer: BuzzerId, button: Button },
    /// Colours with which the buzzers do not tell ready apart (`LightColours::check`).
    #[error("the buzzer colours were refused: {clash}")]
    BuzzerColours { clash: ColourClash },

    // The stage lights.
    /// A lights setup that does not pass its checks (`LightsSetup::check`).
    #[error("the lights setup was refused: {refused}")]
    LightsRefused { refused: SetupError },
    /// The fixture library could not be downloaded (no connection, the
    /// site did not answer); the one in use stays.
    #[error("the fixture library cannot be downloaded: {detail}")]
    LibraryDownload { detail: String },
    /// The download was redirected to `to`, away from the library's own
    /// site (`fixture_library::DOWNLOAD_HOST`), so it was not read.
    #[error("the fixture library download was redirected to {to}")]
    LibraryRedirected { to: String },
    #[error("the downloaded fixture library cannot be read: {detail}")]
    LibraryNotRead { detail: String },
    /// The download is in another major version of the Open Fixture
    /// Library's format, which this version of the app does not know.
    #[error("the downloaded fixture library is in format {version}, which this app does not know")]
    LibraryFormatChanged { version: String },
    /// The download gave fewer models than a whole library has.
    #[error("the downloaded fixture library has only {models} models")]
    LibraryTooSmall { models: usize, least: usize },

    // Reading questions aloud (read_aloud.rs).
    /// The voice model could not be downloaded (no connection, the site
    /// did not answer, the disk refused it).
    #[error("the voice model cannot be downloaded: {detail}")]
    VoiceDownload { detail: String },
    /// The download is not the model it should be (its hash differs, or
    /// the archive does not have the model's files).
    #[error("the downloaded voice model is damaged")]
    VoiceDamaged,
    /// A show began during the download, which stopped it (BF111): the
    /// voices can be downloaded once the show ends.
    #[error("the voice model download stopped as a show began")]
    VoiceDownloadStopped,
    /// The quizmaster cancelled the voice model download.
    #[error("the voice model download was cancelled")]
    VoiceDownloadCancelled,
    /// The voice model is not downloaded, so nothing can be rendered.
    #[error("the voice model is not downloaded")]
    VoiceMissing,
    /// The voice process did not start, load the model or answer in time.
    #[error("the voice process failed")]
    VoiceFailed,
    /// The model or a clip could not be written to the disk (full, refused).
    #[error("the voice model cannot be saved: {detail}")]
    VoiceDisk { detail: String },

    // Writing down what a recording says, for the AI panel (`listen`).
    /// The speech recognition model could not be downloaded.
    #[error("the speech recognition model cannot be downloaded: {detail}")]
    ListenerDownload { detail: String },
    /// The download is not the model it should be.
    #[error("the downloaded speech recognition model is damaged")]
    ListenerDamaged,
    /// A show began during the download, which stopped it.
    #[error("the speech recognition model download stopped as a show began")]
    ListenerDownloadStopped,
    /// The quizmaster cancelled the download.
    #[error("the speech recognition model download was cancelled")]
    ListenerDownloadCancelled,
    /// The model is not downloaded, so no recording can be written down.
    #[error("the speech recognition model is not downloaded")]
    ListenerMissing,
    /// The model could not be written to the disk (full, refused).
    #[error("the speech recognition model cannot be saved: {detail}")]
    ListenerDisk { detail: String },
    /// The listening process did not start, load the model or finish in time.
    #[error("the recording {name} could not be written down")]
    ListenerFailed { name: String },
    /// The quizmaster cancelled writing a recording down.
    #[error("writing the recording down was cancelled")]
    ListenerCancelled,

    // Updates of the app.
    /// No newer version was found to install.
    #[error("no newer version of the app was found")]
    NoUpdate,
    /// The update server could not be asked whether a newer version is out,
    /// or its answer was not read; `detail` is the updater's message.
    #[error("checking for a newer version of the app failed: {detail}")]
    UpdateCheckFailed { detail: String },
    /// Downloading or installing a newer version failed; `detail` is the
    /// updater's message.
    #[error("updating the app failed: {detail}")]
    UpdateFailed { detail: String },
    /// A new version of the app is being installed, which ends the app.
    #[error("a new version of the app is being installed")]
    UpdateInstalling,
    /// The voice model is being put in place, which stops the voice process.
    #[error("the voice model is being installed")]
    VoiceInstalling,
    /// A quiz file is being opened, saved or read from a sheet, or media
    /// copied, which reads or writes much on the disk (`DiskWork`).
    #[error("a quiz file or media is being read or written")]
    DiskBusy,

    // Windows and the operating system.
    /// The system gave the app no folder for its data (team names, sessions, the media library).
    #[error("the app has no data folder")]
    NoDataFolder,
    /// Something the app cannot do anything about (a window or a system
    /// folder failed); `detail` is the system's message.
    #[error("{detail}")]
    System { detail: String },
}

pub type CmdResult<T> = Result<T, AppError>;

/// Why a file could not be read or written, in the cases the quizmaster
/// can do something about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum FileReason {
    /// The file, or its folder, is not there.
    NotFound,
    /// A folder was expected and the path is something else.
    NotAFolder,
    /// The system refuses the app.
    NoAccess,
    /// Another program holds the file open.
    InUse,
    DiskFull,
    ReadOnly,
    /// Any other failure: the UI shows the system's words.
    Other,
}

impl FileReason {
    pub fn of(error: &io::Error) -> FileReason {
        // Windows: ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION, a file another program holds.
        if cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33)) {
            return FileReason::InUse;
        }
        match error.kind() {
            io::ErrorKind::NotFound => FileReason::NotFound,
            io::ErrorKind::NotADirectory => FileReason::NotAFolder,
            io::ErrorKind::PermissionDenied => FileReason::NoAccess,
            io::ErrorKind::ResourceBusy => FileReason::InUse,
            io::ErrorKind::StorageFull => FileReason::DiskFull,
            io::ErrorKind::ReadOnlyFilesystem => FileReason::ReadOnly,
            _ => FileReason::Other,
        }
    }
}

impl AppError {
    /// A file operation that failed with `error`.
    pub fn file(action: FileAction, path: &Path, error: io::Error) -> AppError {
        AppError::File { action, path: path.display().to_string(), reason: FileReason::of(&error), detail: error.to_string() }
    }

    pub fn system(error: impl ToString) -> AppError {
        AppError::System { detail: error.to_string() }
    }

    /// Whether the running show's journal refused a write.
    pub fn is_not_saved(&self) -> bool {
        matches!(self, AppError::ShowNotSaved { .. } | AppError::JournalBroken)
    }
}

impl From<GameError> for AppError {
    fn from(e: GameError) -> AppError {
        match e {
            GameError::NotNow => AppError::NotNow,
            GameError::UnknownBuzzer(buzzer) => AppError::UnknownBuzzer { buzzer },
            GameError::NoSuchSlide(slide) => AppError::NoSuchSlide { slide },
            GameError::DuplicateBuzzer(buzzer) => AppError::DuplicateBuzzer { buzzer },
            GameError::TooManyTeams => AppError::TooManyTeams { max: MAX_TEAMS },
            GameError::OtherShape(change) => AppError::EditsNotTaken { change: Some(change) },
        }
    }
}

impl From<BoardError> for AppError {
    fn from(e: BoardError) -> AppError {
        match e {
            BoardError::NoSuchPad(pad) => AppError::NoSuchPad { pad },
            BoardError::NotInLibrary(reference) => AppError::NotInLibrary { reference },
        }
    }
}

impl From<QuizJsonError> for AppError {
    fn from(e: QuizJsonError) -> AppError {
        match e {
            QuizJsonError::NewerSchema { found, supported } => AppError::NewerSchema { found, supported },
            QuizJsonError::Syntax(detail) => AppError::BadQuizJson { detail },
        }
    }
}

impl From<NotSaved> for AppError {
    fn from(e: NotSaved) -> AppError {
        match e {
            NotSaved::Io(e) => AppError::ShowNotSaved { detail: e.to_string() },
            NotSaved::Broken => AppError::JournalBroken,
        }
    }
}

impl From<ResumeError> for AppError {
    fn from(e: ResumeError) -> AppError {
        match e {
            ResumeError::Io(e) => AppError::ShowNotRead { detail: e.to_string() },
            ResumeError::Meta(e) => AppError::ShowNotRead { detail: e.to_string() },
            ResumeError::Quiz(e) => e.into(),
            ResumeError::Damaged { line } => AppError::JournalDamaged { line },
        }
    }
}

impl From<QuizFileError> for AppError {
    fn from(e: QuizFileError) -> AppError {
        match e {
            QuizFileError::Io { action, path, source } => AppError::file(action, &path, source),
            QuizFileError::Zip(e) => AppError::NotAQuizFile { detail: e.to_string() },
            QuizFileError::Json(e) => e.into(),
            QuizFileError::MissingQuizJson => AppError::MissingQuizJson,
            QuizFileError::TooLarge => AppError::TooLarge { max_mb: quiz_file::MAX_UNPACKED_BYTES >> 20 },
            QuizFileError::TooManyFiles => AppError::TooManyFiles { max: quiz_file::MAX_ENTRIES },
            QuizFileError::TooManyEndRecords => AppError::TooManyEndRecords { max: quiz_file::MAX_END_RECORDS },
            QuizFileError::QuizJsonTooLarge => AppError::QuizJsonTooLarge { max_mb: quiz_file::MAX_QUIZ_JSON_BYTES >> 20 },
            QuizFileError::Invalid(problems) => AppError::QuizInvalid { problems },
            QuizFileError::Spreadsheet(detail) => AppError::NotASpreadsheet { detail },
            QuizFileError::SpreadsheetTooLarge => {
                AppError::SpreadsheetTooLarge {
                    max_mb: quiz_file::MAX_SHEET_BYTES >> 20,
                    max_text_mb: quiz_file::MAX_SHEET_TEXT_BYTES >> 20,
                    max_rows: quiz_file::MAX_SHEET_ROWS,
                    max_columns: quiz_file::MAX_SHEET_COLUMNS,
                }
            }
            QuizFileError::TeamFileTooLarge => AppError::TeamFileTooLarge { max_kb: quiz_core::MAX_TEAM_FILE_KB },
            QuizFileError::Sheet(SheetError::NoQuestionColumn) => AppError::NoQuestionColumn,
        }
    }
}

impl From<LearnError> for AppError {
    fn from(e: LearnError) -> AppError {
        match e {
            LearnError::TooFewPresses => AppError::LearnTooFewPresses { min: buzzers::learned::MIN_SAMPLES },
            LearnError::Inconsistent => AppError::LearnInconsistent,
            LearnError::Conflict { buzzer, button } => AppError::LearnConflict { buzzer, button },
        }
    }
}

impl From<tauri_plugin_updater::Error> for AppError {
    fn from(e: tauri_plugin_updater::Error) -> AppError {
        AppError::UpdateFailed { detail: crate::updates::error_chain(&e) }
    }
}

impl From<tauri::Error> for AppError {
    fn from(e: tauri::Error) -> AppError {
        AppError::system(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_reach_the_ui_as_codes_with_parameters() {
        let json = |e: AppError| serde_json::to_value(e).unwrap();
        assert_eq!(json(AppError::NotNow), serde_json::json!({ "code": "notNow" }));
        assert_eq!(json(AppError::TooLarge { max_mb: 4096 }), serde_json::json!({ "code": "tooLarge", "maxMb": 4096 }));
        let file = AppError::file(FileAction::CreateFolder, Path::new("x"), io::Error::new(io::ErrorKind::PermissionDenied, "denied"));
        assert_eq!(
            json(file),
            serde_json::json!({ "code": "file", "action": "createFolder", "path": "x", "reason": "noAccess", "detail": "denied" })
        );
    }

    #[test]
    fn a_file_failure_names_its_reason_when_the_quizmaster_can_act_on_it() {
        let reason = |kind| FileReason::of(&io::Error::from(kind));
        assert_eq!(reason(io::ErrorKind::NotFound), FileReason::NotFound);
        assert_eq!(reason(io::ErrorKind::PermissionDenied), FileReason::NoAccess);
        assert_eq!(reason(io::ErrorKind::StorageFull), FileReason::DiskFull);
        assert_eq!(reason(io::ErrorKind::InvalidData), FileReason::Other);
    }
}
