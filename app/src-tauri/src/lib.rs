//! Desktop shell: owns the live game, journals every accepted command before
//! the windows see it and drives the buzzer lights. `app_windows` keeps the
//! Director and projector windows.

mod ai;
mod app_file;
mod app_icon;
mod app_log;
mod app_windows;
#[cfg(test)]
mod crash_drill;
mod dialogs;
mod editor;
mod error;
mod fixture_library;
mod fonts;
mod hardware;
mod helper_process;
pub mod listen;
mod local_model;
mod media_player;
mod model_install;
mod pump;
mod recent_files;
mod remote;
mod session;
pub mod sheet_reader;
mod show_thread;
mod stage_lights;
mod teams;
mod themes;
mod updates;
pub mod read_aloud;

use buzzers::clock::ShowClock;
use buzzers::receiver::HardwareDriver;
use buzzers::{BuzzerDriver, Press, VirtualDriver};
use dialogs::Picker;
use editor::ListSeparator;
use error::CmdResult;
pub use error::AppError;
use hardware::Hardware;
use quiz_core::{BuzzerId, BuzzerMode, Command, Effect, Game, GameView, Light, Quiz, ShowResults, Stamped};
use quiz_file::Package;
use recent_files::RecentFiles;
use session::{NotSaved, Resumed, Session, SessionMeta, SessionSummary};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, LazyLock, Mutex, MutexGuard, TryLockError};
use tauri::{AppHandle, Emitter, Manager, Window};

const DEMO_QUIZ: &str = include_str!("../../../samples/demo-quiz.json");

struct Inner {
    game: Option<Game>,
    session: Option<Session>,
    /// Folder with the running quiz's media files, served to the windows.
    media_root: Option<PathBuf>,
    driver: Box<dyn BuzzerDriver>,
    /// The team names prepared for the next show (`teams`).
    teams: Vec<String>,
    /// Where the prepared names are kept, and why they were not read, if
    /// so (for the Teams tab). Known once the app has started.
    teams_file: Option<app_file::AppFile>,
    /// Why the running show's last journal write failed, if it did; none
    /// once one works again. The Director shows it.
    save_problem: Option<AppError>,
    /// When the running show began on the show clock (`before_show`).
    began_ms: u64,
    /// The windows' close request, forgotten when a show begins or ends.
    close_request: app_windows::CloseRequest,
    /// A new version of the app is being installed, which ends the app, so
    /// no show may begin (`updates::install`).
    updating: bool,
    /// How many models are being put in place now (the voice's, the
    /// speech recognition's), which fills their folders, so no show may
    /// begin (`model_install::Unpacking`).
    voice_unpacking: u32,
    /// How many commands read or write much on the disk now, such as
    /// saving a quiz file or copying a video, so no show may begin
    /// (`DiskWork`): its journal would wait for the disk behind them.
    disk_work: u32,
    /// The resumed show stopped mid-question and its recovery
    /// (`Game::recovery_command`) is not in the journal yet: the journal
    /// refused it. The windows show the show as replayed until it is; it is
    /// tried again before anything else is journaled (`recover`).
    recovery_due: bool,
    /// The app's themes folder, known once the app has started, and the
    /// hold on it while a show runs, so an AI app changes no theme the
    /// projector draws (`theme_package::hold_for_show`).
    themes_folder: Option<PathBuf>,
    themes_hold: Option<quiz_file::theme_package::ShowHold>,
}

impl Inner {
    /// No show, the on-screen buzzers and no team names: the app as it starts.
    fn new() -> Inner {
        Inner {
            game: None,
            session: None,
            media_root: None,
            driver: Box::new(VirtualDriver),
            teams: Vec::new(),
            teams_file: None,
            save_problem: None,
            began_ms: 0,
            close_request: app_windows::CloseRequest::default(),
            updating: false,
            voice_unpacking: 0,
            disk_work: 0,
            recovery_due: false,
            themes_folder: None,
            themes_hold: None,
        }
    }

    /// Refuses a new show while one runs, a new version of the app is
    /// being installed, the voice model is put in place or other large
    /// disk work runs (`DiskWork`).
    fn may_start_show(&self) -> CmdResult<()> {
        if self.game.is_some() {
            return Err(AppError::ShowRunning);
        }
        if self.updating {
            return Err(AppError::UpdateInstalling);
        }
        if self.voice_unpacking > 0 {
            return Err(AppError::VoiceInstalling);
        }
        if self.disk_work > 0 {
            return Err(AppError::DiskBusy);
        }
        Ok(())
    }

    /// Refuses to install a new version of the app, which ends it, while a
    /// show runs, a model is put in place or other large disk work runs
    /// (`DiskWork`): ending the app would cut that work off.
    fn may_install_update(&self) -> CmdResult<()> {
        refuse_show(self)?;
        if self.voice_unpacking > 0 {
            return Err(AppError::VoiceInstalling);
        }
        if self.disk_work > 0 {
            return Err(AppError::DiskBusy);
        }
        Ok(())
    }

    /// Refuses large disk work (`DiskWork`) or putting a model in place
    /// (`model_install::Unpacking`) while a show runs or a new version of
    /// the app is being installed, which ends the app.
    pub(crate) fn may_begin_disk_work(&self) -> CmdResult<()> {
        refuse_show(self)?;
        if self.updating {
            return Err(AppError::UpdateInstalling);
        }
        Ok(())
    }

    /// Whether a command or press given at `at_ms` came before the running
    /// show began, while it started: it was meant for no show or the one
    /// before, and does not reach this one.
    fn before_show(&self, at_ms: u64) -> bool {
        at_ms < self.began_ms
    }
}

struct AppState(Mutex<Inner>);

/// The arguments after `flag` when the app was started again as one of its
/// own helper processes (the sheet reader, the voice, the MCP server), whose
/// flag is then the first argument; none when it was not.
fn started_as(flag: &str) -> Option<std::iter::Skip<std::env::ArgsOs>> {
    let mut args = std::env::args_os().skip(1);
    (args.next().as_deref() == Some(std::ffi::OsStr::new(flag))).then_some(args)
}

/// An HTTP client that goes over HTTPS only, redirects included, following
/// at most `max_redirects` and giving up after `timeout` in all.
fn https_agent(max_redirects: u32, timeout: std::time::Duration) -> ureq::Agent {
    ureq::Agent::config_builder().https_only(true).max_redirects(max_redirects).timeout_global(Some(timeout)).build().into()
}

/// The whole of `body`, refused when it is longer than `max` bytes (`AtMost`).
fn read_at_most(body: &mut ureq::Body, max: u64) -> Result<Vec<u8>, ureq::Error> {
    use std::io::Read;
    let mut bytes = Vec::new();
    AtMost::new(body.with_config().limit(max).reader(), max).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Reads a reply and fails once it is longer than `max` bytes, so that a cut
/// one never reads as whole. `ureq` counts its own limit as received, so a
/// small compressed reply could still unpack to gigabytes.
struct AtMost<R> {
    reader: R,
    max: u64,
    left: u64,
}

impl<R> AtMost<R> {
    fn new(reader: R, max: u64) -> AtMost<R> {
        AtMost { reader, max, left: max }
    }
}

impl<R: std::io::Read> std::io::Read for AtMost<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.reader.read(buffer)?;
        self.left = self.left.checked_sub(read as u64).ok_or_else(|| ureq::Error::BodyExceedsLimit(self.max).into_io())?;
        Ok(read)
    }
}

/// The show state. The app's locks are taken in one order: the editor's
/// (`editor::lock`), then this one, then the learn lock (`hardware`). So
/// code holding the learn lock never waits for this one, which a journal
/// write can hold for a while. A settings change
/// (`Hardware::change_settings`) is never taken under this one, and is
/// taken before the learn lock. The close request
/// (`app_windows::CloseRequest`) is taken under this one when a show begins
/// or ends, and holds no other lock; so does what the stage lights were
/// last told (`stage_lights`), taken under this one with every change.
/// The updates lock (`updates::Updates`) is taken before this one and
/// never under it; installing an update does not hold this one, but marks
/// it (`Inner::updating`) so that no show begins meanwhile. Putting the
/// voice model in place marks it the same way (`Inner::voice_unpacking`),
/// and so does other large disk work (`DiskWork`), which may hold the
/// editor's lock or the media library's.
fn lock_show(app: &AppHandle) -> MutexGuard<'_, Inner> {
    app.state::<AppState>().inner().0.lock().unwrap()
}

/// The clock every command and press is stamped with, shared with the
/// receiver thread (`Stamped::at_ms`).
static SHOW_CLOCK: LazyLock<ShowClock> = LazyLock::new(ShowClock::start);

fn now_ms() -> u64 {
    SHOW_CLOCK.now_ms()
}

/// Runs `work` on a thread that may wait, never the windows' thread: Tauri
/// runs synchronous commands there, so one that waits for the show state,
/// which a journal write holds, would freeze both windows.
async fn off_ui<T: Send + 'static>(work: impl FnOnce() -> CmdResult<T> + Send + 'static) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(work).await?
}

/// Reads the show state off the windows' thread (`off_ui`).
async fn read_show<T: Send + 'static>(app: AppHandle, read: impl FnOnce(&Inner) -> T + Send + 'static) -> CmdResult<T> {
    off_ui(move || Ok(read(&lock_show(&app)))).await
}

/// `folder` as text ending with a path separator, so the windows can
/// append a media reference to it.
pub(crate) fn folder_prefix(folder: &Path) -> String {
    folder.join("").to_string_lossy().into_owned()
}

/// A folder of the app's data, which a roaming profile on Windows takes
/// along to the user's other computers: settings, sessions, the media library.
pub(crate) fn app_data(app: &AppHandle, folder: &str) -> CmdResult<PathBuf> {
    Ok(app.path().app_data_dir()?.join(folder))
}

/// A folder of the app's data for this computer only (Local, not Roaming,
/// on Windows; elsewhere the same as `app_data`): unpacked quizzes and
/// editor drafts, which can be large.
pub(crate) fn app_local_data(app: &AppHandle, folder: &str) -> CmdResult<PathBuf> {
    Ok(app.path().app_local_data_dir()?.join(folder))
}

/// `folder` where earlier versions kept it (`app_data`), while it is still
/// there and that is not where it is kept now (`app_local_data`).
pub(crate) fn roaming_leftover(app: &AppHandle, folder: &str) -> Option<PathBuf> {
    let old = app_data(app, folder).ok()?;
    (old != app_local_data(app, folder).ok()? && old.exists()).then_some(old)
}

fn sessions_root(app: &AppHandle) -> CmdResult<PathBuf> {
    app_data(app, "sessions")
}

const QUIZZES_FOLDER: &str = "quizzes";

/// Unpacked quiz files (quiz-file packages).
fn quizzes_cache(app: &AppHandle) -> CmdResult<PathBuf> {
    app_local_data(app, QUIZZES_FOLDER)
}

/// Held while a quiz is unpacked into `quizzes_cache` or old ones are
/// deleted from it, so neither runs during the other.
static QUIZZES_CACHE: Mutex<()> = Mutex::new(());

/// Lets the windows load files from `folder` (the asset protocol). A folder
/// they cannot load from is noted in the log: the app still starts, without
/// those pictures, fonts or clips.
fn serve_folder(app: &AppHandle, folder: &Path) {
    if let Err(e) = app.asset_protocol_scope().allow_directory(folder, true) {
        app_log::note(&format!("{} not served to the windows: {e}", folder.display()));
    }
}

/// Makes the folder of the designs made on this computer (TH-6) unless it
/// is there; false, with a line in the log, when it cannot be (a file in
/// its place, a folder the antivirus guards). The app then starts with the
/// built-in themes.
fn designs_folder(folder: &Path) -> bool {
    match fs::create_dir_all(folder) {
        Ok(()) => true,
        Err(e) => {
            app_log::note(&format!("themes folder {} not made: {e}", folder.display()));
            false
        }
    }
}

/// Opens the quiz file `path` for a show: unpacks it into `quizzes_cache`
/// (holding `QUIZZES_CACHE` only while it unpacks) and takes the theme it
/// carries (`themes::take_carried`).
fn open_for_show(app: &AppHandle, path: &Path) -> CmdResult<Package> {
    let package = {
        let _cache = QUIZZES_CACHE.lock().unwrap();
        quiz_file::open(path, &quizzes_cache(app)?)?
    };
    themes::take_carried(app, &package.root, package.quiz.theme.as_deref());
    Ok(package)
}

/// Held while a quiz file opens and its show starts (`one_start`).
static STARTING: Mutex<()> = Mutex::new(());

/// The folders a show's media can be in, unpacked quizzes and editor
/// drafts: the windows may load files from these, allowed once at start,
/// and from no other folder of the disk.
fn media_folders(app: &AppHandle) -> CmdResult<[PathBuf; 2]> {
    Ok([quizzes_cache(app)?, editor::editor_dir(app)?])
}

/// Whether the media folder `root` is outside the `folders` the windows may
/// load from (`media_folders`), with links followed (`leads_inside`). One
/// that is gone is missing, not refused.
fn refused(root: &Path, folders: &[PathBuf]) -> bool {
    let inside: std::io::Result<Vec<bool>> = folders.iter().map(|folder| quiz_file::leads_inside(root, folder)).collect();
    inside.is_ok_and(|inside| !inside.contains(&true))
}

fn emit_state(app: &AppHandle, game: Option<&Game>) {
    let view = game.map(|g| g.view(now_ms()));
    let _ = app.emit("game-state", view);
}

/// A different show (or none) is loaded: the windows hear of it and reload the quiz.
fn show_changed(app: &AppHandle, inner: &Inner) {
    let _ = app.emit("show-changed", ());
    // A show has its own team names, and the prepared ones are back after it.
    let _ = app.emit("teams-changed", teams::current(inner));
    emit_state(app, inner.game.as_ref());
}

/// Applies a command that happened at `at_ms` on a copy, journals it, then
/// commits. The show never shows a state that is not on disk. Gives false
/// for a press that changes nothing, which is neither journaled nor shown.
fn execute_at(app: &AppHandle, inner: &mut Inner, command: Command, at_ms: u64) -> CmdResult<bool> {
    if inner.before_show(at_ms) {
        return Err(AppError::NoShow);
    }
    let Some(effects) = apply_journaled(inner, command, at_ms)? else {
        return Ok(false);
    };
    deliver(app, inner, effects);
    Ok(true)
}

/// Applies `command` to a copy of the running show and journals it; only
/// then does the copy replace the show (S1). Gives the effects, for
/// `deliver`, or none for a press that changes nothing (`Game::ignores`):
/// a burst of those costs no journal write. Keeps whether the journal
/// write failed, for the Director. Refused, for the reason the journal
/// gave, while a resumed show's recovery is not journaled yet
/// (`Inner::recovery_due`): nothing goes in the journal before it.
fn apply_journaled(inner: &mut Inner, command: Command, at_ms: u64) -> CmdResult<Option<Vec<Effect>>> {
    let game = inner.game.as_ref().ok_or(AppError::NoShow)?;
    let stamped = Stamped { at_ms, command };
    if game.ignores(&stamped) {
        return Ok(None);
    }
    if inner.recovery_due {
        return Err(inner.save_problem.clone().unwrap_or(AppError::JournalBroken));
    }
    // A step into a round, or into answers, gives the buzzers its mode
    // before the write, which can take a while: a press read meanwhile
    // under the mode before would pass the round's checks (a buzzer
    // pressed while dark, `buzzers::enjoy303s`) and reach the show after
    // the step. A write that fails puts the mode back; the step tried
    // again starts the round afresh. Any other step tells them once it is
    // written (`light_buzzers`): a press read meanwhile reaches the show
    // after the step, which judges it. Leaving a round and coming back
    // would start the receiver's round again, and a write that fails would
    // then leave every buzzer's timer counting from before it.
    let before = game.buzzer_mode();
    let driver = &mut inner.driver;
    let mut told_early = false;
    let applied = apply_and_journal_then(game, inner.session.as_mut(), &stamped, |next| {
        if takes_mode_before_write(before, next.buzzer_mode()) {
            driver.set_mode(next.buzzer_mode());
            told_early = true;
        }
    });
    note_saved(inner, &applied);
    if applied.is_err() && told_early {
        send_mode(inner);
    }
    let (next, effects) = applied?;
    inner.game = Some(next);
    Ok(Some(effects))
}

/// Whether the buzzers take the mode of a step from `before` to `next`
/// before the step is written (`apply_journaled`): one that begins a
/// fastest-finger round or the answers to a question.
fn takes_mode_before_write(before: BuzzerMode, next: BuzzerMode) -> bool {
    let begins_round = next.takes_buzzes() && !before.takes_buzzes();
    let begins_answers = next == BuzzerMode::Answers && before != BuzzerMode::Answers;
    begins_round || begins_answers
}

/// Keeps whether a journal write worked, for the Director (`save_problem`).
fn note_saved<T>(inner: &mut Inner, applied: &CmdResult<T>) {
    match applied {
        // A journal gone from its folder still takes lines (`check_journal`).
        Ok(_) => {
            if let Some(session) = &inner.session {
                inner.save_problem = session.journal_gone().map(AppError::from);
            }
        }
        Err(e) if e.is_not_saved() => inner.save_problem = Some(e.clone()),
        _ => {}
    }
}

/// Looks whether the running show's journal is still where a resume reads
/// it (`Session::check_journal`), and when it is gone, tells the Director
/// the show is not saved, unless it already says why. The show runs on, so
/// the quizmaster can still export its results.
pub(crate) fn check_journal(inner: &mut Inner) {
    if let Some(gone) = inner.session.as_mut().and_then(Session::check_journal) {
        if inner.save_problem.is_none() {
            app_log::note(&format!("the show is not saved: {gone}"));
            inner.save_problem = Some(gone.into());
        }
    }
}

/// Journals the recovery of a resumed show that its journal refused when
/// it resumed (`Inner::recovery_due`), and only then makes it the show.
/// Gives its effects, for `deliver`, or none when none is due. Keeps whether
/// the write failed, for the Director, as `apply_journaled` does.
fn recover(inner: &mut Inner, at_ms: u64) -> CmdResult<Option<Vec<Effect>>> {
    if !inner.recovery_due {
        return Ok(None);
    }
    let game = inner.game.as_ref().ok_or(AppError::NoShow)?;
    let Some(command) = game.recovery_command() else {
        inner.recovery_due = false;
        return Ok(None);
    };
    let applied = apply_and_journal(game, inner.session.as_mut(), &Stamped { at_ms, command });
    note_saved(inner, &applied);
    match applied {
        Ok((next, effects)) => {
            inner.game = Some(next);
            inner.recovery_due = false;
            Ok(Some(effects))
        }
        Err(e) => {
            // Only the journal is tried again: a show that refuses its
            // recovery (none does) plays on without it.
            if !e.is_not_saved() {
                inner.recovery_due = false;
            }
            Err(e)
        }
    }
}

/// Tries the resumed show's recovery again at `at_ms` (`recover`), as the
/// show thread does with due commands (`Ticker::tick`), and tells the
/// buzzers and windows once it is journaled.
pub(crate) fn retry_recovery(app: &AppHandle, inner: &mut Inner, at_ms: u64) -> CmdResult<()> {
    if inner.before_show(at_ms) {
        return Ok(());
    }
    if let Some(effects) = recover(inner, at_ms)? {
        app_log::note("the resumed show's recovery is journaled now");
        deliver(app, inner, effects);
    }
    Ok(())
}

/// Makes `game` the running show, or none, journaled in `session` (none in
/// a test run), beginning now. A new journal has no failed write yet, and
/// the next close during a show asks again. Every show begins and ends here.
fn replace_show(inner: &mut Inner, game: Option<Game>, session: Option<Session>) {
    // The buzzers show the new show's lights as it stands and every other
    // one goes dark, whatever they showed before: another show's lights,
    // those a receiver kept while the app restarted, or another program's.
    let lights = game.as_ref().map(Game::lights).unwrap_or_default();
    inner.game = game;
    inner.session = session;
    inner.save_problem = None;
    inner.recovery_due = false;
    inner.began_ms = now_ms();
    // A close request left unanswered was about the show before.
    inner.close_request.forget();
    hold_themes(inner);
    send_mode(inner);
    noted(inner.driver.reset_lights(&lights));
}

/// Reads the themes as they are once a show holds them (`hold_themes`), so
/// the windows draw what no AI app changes until it ends. Called by every
/// start of a show, after the show state is let go.
fn themes_for_show(app: &AppHandle) {
    app.state::<themes::Themes>().refresh(app);
}

/// Holds the themes folder while a show runs, and lets it go when none does.
fn hold_themes(inner: &mut Inner) {
    if inner.game.is_none() {
        inner.themes_hold = None;
    } else if let (None, Some(folder)) = (&inner.themes_hold, &inner.themes_folder) {
        match quiz_file::theme_package::hold_for_show(folder) {
            Ok(hold) => {
                if hold.change_running {
                    app_log::note("a design was still being saved as the show began");
                }
                inner.themes_hold = Some(hold);
            }
            Err(e) => app_log::note(&format!("themes not held for the show: {e}")),
        }
    }
}

/// Tells the buzzers what they take now (`Game::buzzer_mode`). With no show
/// they register as in a lobby, so the Receiver tab sees their presses.
fn send_mode(inner: &mut Inner) {
    let mode = inner.game.as_ref().map_or(BuzzerMode::Register, Game::buzzer_mode);
    inner.driver.set_mode(mode);
}

/// Applies `stamped` to a copy of `game` and journals it in `session` (none
/// in a test run). Gives the copy, to replace the show, and its effects.
fn apply_and_journal(game: &Game, session: Option<&mut Session>, stamped: &Stamped) -> CmdResult<(Game, Vec<Effect>)> {
    apply_and_journal_then(game, session, stamped, |_| {})
}

/// `apply_and_journal`, calling `before_write` with the changed copy
/// before it is journaled.
fn apply_and_journal_then(
    game: &Game,
    session: Option<&mut Session>,
    stamped: &Stamped,
    before_write: impl FnOnce(&Game),
) -> CmdResult<(Game, Vec<Effect>)> {
    let mut next = game.clone();
    let effects = next.apply(stamped)?;
    before_write(&next);
    if let Some(session) = session {
        session.append(stamped)?;
    }
    Ok((next, effects))
}

/// Sends a show change's effects to the buzzers and the windows, then the new state.
fn deliver(app: &AppHandle, inner: &mut Inner, effects: Vec<Effect>) {
    send_effects(app, inner, effects);
    emit_state(app, inner.game.as_ref());
}

/// Sends a show change's effects to the buzzer lights, the stage lights and
/// the windows' sound.
fn send_effects(app: &AppHandle, inner: &mut Inner, effects: Vec<Effect>) {
    light_buzzers(inner, &effects);
    stage_lights::follow(app, inner.game.as_ref(), inner.session.is_some(), &effects, now_ms());
    for effect in effects {
        if let Effect::Sound { cue } = effect {
            let _ = app.emit("sound-cue", cue);
        }
    }
}

/// Tells the buzzers what a show change's effects call for. The mode goes
/// before the lights: by the time the buzzers light ready, the receiver
/// thread holds a round's presses for the buzzers' timers, and tells one
/// made in the step before by the light it showed (`buzzers::enjoy303s`).
/// The change's lights go at once, in the frames the game split them into
/// (`Effect::light_frames`): a question that starts as it is shown darkens
/// the buzzers before it turns them ready.
fn light_buzzers(inner: &mut Inner, effects: &[Effect]) {
    send_mode(inner);
    for lights in Effect::light_frames(effects) {
        set_lights(inner, &lights);
    }
}

/// Lights the buzzers; a failure is logged and never stops the show.
fn set_lights(inner: &mut Inner, lights: &[(BuzzerId, Light)]) {
    noted(inner.driver.set_lights(lights));
}

/// Logs a failure to light the buzzers, which never stops the show.
fn noted(lit: Result<(), buzzers::DriverError>) {
    if let Err(e) = lit {
        app_log::note(&format!("buzzer lights: {e}"));
    }
}

/// Locks the show state to start a show, refusing while one runs or the
/// app is being updated (`Inner::may_start_show`). Learn
/// mode ends, because in a show every press must play; learn mode starts
/// only while holding the show state (`hardware::receiver_learn_start`),
/// so it cannot start again until the show has.
fn lock_for_new_show(app: &AppHandle) -> CmdResult<MutexGuard<'_, Inner>> {
    let inner = lock_show(app);
    inner.may_start_show()?;
    hardware::end_learning(app);
    local_model::cancel_for_show(app);
    listen::cancel_for_show(app);
    Ok(inner)
}

/// Refuses a new show while the latest show under `root` is not finished
/// (`Session::latest_unfinished`), or cannot be read, unless the start says
/// the quizmaster agreed to replace it (`replace_unfinished`): only the
/// latest show can be resumed. The Director asks before it says so
/// (`startQuestion` in `app/src/director/show-start.ts`); a start that
/// did not ask, as one that read the last show before it was there, is
/// refused with `UnfinishedShow`, and the next start asks.
fn may_replace_latest(root: &Path, replace_unfinished: bool) -> CmdResult<()> {
    if replace_unfinished {
        return Ok(());
    }
    match Session::latest_unfinished(root) {
        Ok(false) => Ok(()),
        Ok(true) | Err(_) => Err(AppError::UnfinishedShow),
    }
}

/// Starts a show of `quiz`, whose media (if any) are in `media_root`. The
/// command that calls it checks first that the show may replace the latest
/// one (`may_replace_latest`), before it unpacks anything.
fn start_show(app: &AppHandle, quiz: Quiz, source_path: Option<String>, media_root: Option<PathBuf>) -> CmdResult<()> {
    quiz_file::check_playable(&quiz, media_root.as_deref().unwrap_or(Path::new("")))?;
    let named = {
        let mut inner = lock_for_new_show(app)?;
        let meta = SessionMeta {
            quiz_title: quiz.title.clone(),
            source_path,
            started_ms: now_ms(),
            media_root: media_root.as_ref().map(|root| root.to_string_lossy().into_owned()),
            rules_version: quiz_core::RULES_VERSION,
        };
        let session = Session::create(&sessions_root(app)?, &quiz, &meta)?;
        inner.media_root = media_root.clone();
        // A new journaled show lets go of the look kept for a resume; a test run does not.
        stage_lights::show_begins(app, false);
        begin_show(app, &mut inner, Game::new(quiz), Some(session))
    };
    themes_for_show(app);
    // Only the latest show can be resumed, so other unpacked quizzes can go,
    // also when the show runs without the names its journal refused. Not
    // while holding the show state: deleting a big quiz takes a while.
    if let Ok(cache) = quizzes_cache(app) {
        let _cache = QUIZZES_CACHE.lock().unwrap();
        let keep: Vec<&Path> = media_root.iter().map(PathBuf::as_path).collect();
        if let Err(e) = quiz_file::prune(&cache, &keep) {
            app_log::note(&format!("cleaning unpacked quizzes: {e}"));
        }
        // Where earlier versions unpacked (Windows): their show is not the latest either.
        if let Some(old) = roaming_leftover(app, QUIZZES_FOLDER) {
            if let Err(e) = fs::remove_dir_all(&old) {
                app_log::note(&format!("removing {}: {e}", old.display()));
            }
        }
    }
    named
}

/// Makes `game` the running show, journaled in `session` (none in a test
/// run), and gives it the prepared team names as its first command.
fn begin_show(app: &AppHandle, inner: &mut Inner, game: Game, session: Option<Session>) -> CmdResult<()> {
    // The show runs even if its journal refuses the names; the Director says why.
    let named = teams::begin(inner, game, session, now_ms());
    if let Ok(effects) = &named {
        send_effects(app, inner, effects.clone());
    }
    show_changed(app, inner);
    named.map(drop)
}

/// Refuses work that must not run during a show: work that reads or writes
/// much on the disk (opening or saving a quiz file, copying a video, reading
/// a sheet, installing an update or the voice model), whose journal must not wait for the disk
/// behind it, or that would disturb the buzzers. The windows offer it only
/// when no show runs; this holds also for a command already on its way.
/// Disk work also keeps a show from beginning until it is done (`DiskWork`).
/// Not to be called while holding the show state (`refuse_show` then).
pub(crate) fn refuse_during_show(app: &AppHandle) -> CmdResult<()> {
    refuse_show(&lock_show(app))
}

/// Marks the show state while a command reads or writes much on the disk
/// (`refuse_during_show`), so that no show begins meanwhile
/// (`Inner::disk_work`); the mark goes when this does, however the work
/// ends. Taken in place of `refuse_during_show`, and not while holding the
/// show state.
pub(crate) struct DiskWork<'a>(&'a AppHandle);

impl<'a> DiskWork<'a> {
    /// Marks it, unless a show runs or an update is being installed.
    pub(crate) fn begin(app: &'a AppHandle) -> CmdResult<DiskWork<'a>> {
        let mut inner = lock_show(app);
        inner.may_begin_disk_work()?;
        inner.disk_work += 1;
        Ok(DiskWork(app))
    }
}

impl Drop for DiskWork<'_> {
    fn drop(&mut self) {
        let mut inner = lock_show(self.0);
        inner.disk_work = inner.disk_work.saturating_sub(1);
    }
}

/// `refuse_during_show` for one who holds the show state.
pub(crate) fn refuse_show(inner: &Inner) -> CmdResult<()> {
    if inner.game.is_some() {
        return Err(AppError::ShowRunning);
    }
    Ok(())
}

// The commands that read or start the show are async, so Tauri runs them
// off the windows' thread, and they take the show state on a thread that
// may wait (`off_ui`). Those that change or end a running show run on
// the show thread (`show_thread::run`).

#[tauri::command]
async fn get_view(app: AppHandle) -> CmdResult<Option<GameView>> {
    read_show(app, |inner| inner.game.as_ref().map(|g| g.view(now_ms()))).await
}

/// The show's results so far, for the Director's Results tab (spec SF-11).
#[tauri::command]
async fn show_results(app: AppHandle) -> CmdResult<Option<ShowResults>> {
    read_show(app, |inner| inner.game.as_ref().map(Game::show_results)).await
}

/// Writes the show's results, as the Director lays them out in `rows`, to a
/// CSV file the quizmaster picks; false when they cancel.
#[tauri::command]
async fn export_results(window: Window, rows: Vec<Vec<String>>, separator: ListSeparator, picker: Picker) -> CmdResult<bool> {
    let Some(path) = dialogs::pick_save(window, picker, quiz_file::CSV_EXTENSION, None).await? else { return Ok(false) };
    off_ui(move || {
        quiz_file::export_results(rows, &path, separator.byte())?;
        Ok(true)
    })
    .await
}

/// The whole quiz, for the Director's slide list and previews.
#[tauri::command]
async fn get_quiz(app: AppHandle) -> CmdResult<Option<Quiz>> {
    read_show(app, |inner| inner.game.as_ref().map(|g| g.quiz().clone())).await
}

/// Folder of the running quiz's media, ending with a path separator, so the
/// windows can append a media reference to it.
#[tauri::command]
async fn media_root(app: AppHandle) -> CmdResult<Option<String>> {
    read_show(app, |inner| inner.media_root.as_deref().map(folder_prefix)).await
}

/// Why the running show's journal cannot be written, or that a write does
/// not finish, if so; also sent with `show-not-saved` whenever it changes.
#[tauri::command]
async fn show_not_saved(app: AppHandle) -> CmdResult<Option<AppError>> {
    Ok(show_thread::not_saved(&app))
}

/// Free space in bytes on the disk the shows' journals are written to
/// (`sessions_root`), for the check before a show (spec SF-2); none when
/// the system does not say. Read off the windows' thread: a disk that does
/// not answer freezes no window.
#[tauri::command]
async fn show_disk_space(app: AppHandle) -> CmdResult<Option<u64>> {
    let root = sessions_root(&app)?;
    // A folder not made yet will be on the disk of its nearest parent that is.
    off_ui(move || Ok(root.ancestors().find(|dir| dir.is_dir()).and_then(|dir| fs4::available_space(dir).ok()))).await
}

/// Picks a quiz file to play (`.quiz` or a plain quiz JSON) and puts it
/// first in the recent list, so `start_show_from_recent` starts it once the
/// Director asked what it asks before a show of that file; none when the
/// quizmaster cancels.
#[tauri::command]
async fn pick_quiz_file(app: AppHandle, window: Window, picker: Picker) -> CmdResult<Option<String>> {
    let Some(path) = dialogs::pick_file(window, picker, quiz_file::OPEN_EXTENSIONS.to_vec()).await? else { return Ok(None) };
    off_ui(move || {
        let path = path.to_string_lossy().into_owned();
        app.state::<RecentFiles>().remember(&path);
        Ok(Some(path))
    })
    .await
}

/// Opens the `recent` quiz file, which has to be in the list
/// (`RecentFiles`), and starts a show with it, one start at a time
/// (`one_start`), over an unfinished last show only when
/// `replace_unfinished` (`may_replace_latest`). The file goes first in the
/// list once it opens; one that is not there is reported as such
/// (`RecentFiles::explain`).
#[tauri::command]
async fn start_show_from_recent(app: AppHandle, recent: String, replace_unfinished: bool) -> CmdResult<()> {
    off_ui(move || {
        let files = app.state::<RecentFiles>();
        let path = files.get(&recent)?;
        one_start(&STARTING, || {
            may_replace_latest(&sessions_root(&app)?, replace_unfinished)?;
            // Unpacking big media takes a moment: it runs before the show is
            // locked. `explain` changes an error only when the listed file
            // is missing, so explaining the cache folder's errors too is the
            // same as before.
            let package = open_for_show(&app, &path).map_err(|e| files.explain(&recent, e))?;
            files.remember(&recent);
            start_show(&app, package.quiz, Some(recent.clone()), Some(package.root))
        })
    })
    .await
}

/// Runs `start` unless another start holds `starting`, so a second click
/// does not unpack the quiz again while the first show begins: it is
/// refused with `ShowStarting`, which the Director does not report.
fn one_start(starting: &Mutex<()>, start: impl FnOnce() -> CmdResult<()>) -> CmdResult<()> {
    let _starting = match starting.try_lock() {
        Ok(guard) => guard,
        // A start that panicked leaves nothing half done that this one needs.
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return Err(AppError::ShowStarting),
    };
    start()
}

/// Plays the editor's quiz without a journal, so the last real show stays
/// the one that can be resumed. It begins at the slide `from`, if given,
/// in the same step: a jump the editor sent once the show began would
/// carry the step its window saw in the show before, and be dropped
/// (`dispatch`).
#[tauri::command]
async fn editor_test_run(app: AppHandle, draft: String, quiz: Quiz, from: Option<usize>) -> CmdResult<()> {
    off_ui(move || {
        if let Some(slide) = from.filter(|&slide| slide >= quiz.slides.len()) {
            return Err(AppError::NoSuchSlide { slide });
        }
        // Held until the show serves the draft's media, which the editor then keeps.
        let _editor = editor::lock(&app);
        let root = editor::draft_root(&app, &draft)?;
        quiz_file::check_playable(&quiz, &root)?;
        let mut inner = lock_for_new_show(&app)?;
        inner.media_root = Some(root);
        begin_show(&app, &mut inner, Game::new(quiz), None)?;
        // A slide of the quiz, from the welcome screen or the lobby: the jump is never refused.
        let jumped = from.map_or(Ok(()), |slide| execute_at(&app, &mut inner, Command::GoTo { slide }, now_ms()).map(drop));
        drop(inner);
        themes_for_show(&app);
        jumped
    })
    .await
}

/// Starts a show of the demo quiz, over an unfinished last show only when
/// `replace_unfinished` (`may_replace_latest`).
#[tauri::command]
async fn start_demo_show(app: AppHandle, replace_unfinished: bool) -> CmdResult<()> {
    off_ui(move || {
        may_replace_latest(&sessions_root(&app)?, replace_unfinished)?;
        start_show(&app, Quiz::from_json(DEMO_QUIZ)?, None, None)
    })
    .await
}

#[tauri::command]
async fn last_session(app: AppHandle) -> CmdResult<Option<SessionSummary>> {
    off_ui(move || Ok(Session::latest_summary(&sessions_root(&app)?)?)).await
}

/// What the quizmaster is told about a resumed show that runs: its media
/// are missing (deleted, say) or in a folder the windows may not load from
/// (`refused`), and it began under other rules.
fn resume_warnings(quiz: &Quiz, media_root: Option<&Path>, refused: Option<&Path>, rules_changed: bool) -> Vec<AppError> {
    let missing = media_root.and_then(|root| quiz_file::check_playable(quiz, root).err()).map(AppError::from);
    let refused = refused.map(|folder| AppError::MediaFolderRefused { folder: folder.display().to_string() });
    missing.into_iter().chain(refused).chain(rules_changed.then_some(AppError::RulesChanged)).collect()
}

/// The last show, rebuilt from its journal and ready to run.
struct ResumedShow {
    game: Game,
    session: Session,
    /// The quiz's media folder, if it is still there.
    media_root: Option<PathBuf>,
    /// What the recovery (`Game::recovery_command`) sends to the buzzers and windows.
    effects: Vec<Effect>,
    /// For the quizmaster (`resume_warnings`).
    warnings: Vec<AppError>,
    /// The journal refused the recovery, which is to be tried again
    /// (`Inner::recovery_due`).
    recovery_due: bool,
    /// Why the journal refused a write, the recovery or cutting a torn
    /// line off, if it did (`Inner::save_problem`).
    save_problem: Option<AppError>,
}

/// Rebuilds the latest show under `root` from its journal. A show that
/// stopped mid-question has the question restarted, journaled at `at_ms`,
/// before anything is shown: no window sees the stopped question while
/// the journal takes the restart. When it refuses it (a full disk), the
/// show resumes as it was journaled, and the restart is tried again
/// (`recover`). With the `edited` quiz, opened from the show's file, the
/// show then goes on with it (`take_edited`), a step its settings switch
/// on held (`hold_after_edits`). Its media are served only
/// from the `media_folders`.
fn resume_show(root: &Path, at_ms: u64, media_folders: &[PathBuf], edited: Option<Package>) -> CmdResult<ResumedShow> {
    let resumed = Session::resume_latest(root)?.ok_or(AppError::NoShowToResume)?;
    resume_session(resumed, at_ms, media_folders, edited)
}

/// `resume_show` for the session reopened.
fn resume_session(resumed: Resumed, at_ms: u64, media_folders: &[PathBuf], edited: Option<Package>) -> CmdResult<ResumedShow> {
    let Resumed { mut session, quiz, journal, mut meta, not_cut } = resumed;
    let game = Game::replay(quiz, &journal, meta.rules_version);
    let recovery = game.recovery_command();
    let (game, mut effects, mut refused) = recover_resumed(game, &mut session, at_ms)?;
    let mut warnings = Vec::new();
    // Said once it is journaled: until then the stopped question stays on
    // screen, and the Director shows that the show is not saved.
    if refused.is_none() {
        warnings.extend(recovery.and_then(|command| recovery_warning(&command, game.slide_index())));
    }
    let (game, edit_warnings) = match edited {
        Some(package) if refused.is_none() => {
            let (game, edit_warnings) = take_edited(game, &mut session, &mut meta, package, at_ms);
            let (game, hold_refused) = hold_after_edits(game, &mut session, at_ms, &mut effects, &mut warnings)?;
            refused = hold_refused;
            (game, edit_warnings)
        }
        Some(_) => (game, vec![AppError::EditsNotTaken { change: None }]),
        None => (game, Vec::new()),
    };
    // A journal edited by hand, or one where an earlier version unpacked,
    // may name another folder.
    let (media_root, refused_folder) = match meta.media_root.as_deref().map(PathBuf::from) {
        Some(named) if self::refused(&named, media_folders) => (None, Some(named)),
        named => (named, None),
    };
    // The show must go on: without its media it still runs, and the Director says why.
    let warnings = resume_warnings(game.quiz(), media_root.as_deref(), refused_folder.as_deref(), meta.rules_changed()).into_iter().chain(warnings).chain(edit_warnings).collect();
    let recovery_due = refused.is_some();
    session.resumed();
    let save_problem = resume_save_problem(refused, not_cut, session.torn_left());
    if let Some(problem) = &save_problem {
        app_log::note(&format!("the resumed show is not saved: {problem}"));
    }
    Ok(ResumedShow { game, session, media_root: media_root.filter(|root| root.is_dir()), effects, warnings, recovery_due, save_problem })
}

/// The resumed `game`'s recovery once more, after it took the edited quiz
/// (`take_edited`), journaled at `at_ms`: the taken quiz's settings may
/// switch on a step the show takes by itself, whose wait counts from the
/// run before and so is over at once (`Game::pending_step`); it is held
/// as the first recovery holds one, for the quizmaster to take. Adds its
/// effects to `effects` and what the quizmaster is told to `warnings`,
/// unless the first recovery said it already. Gives the show and why the
/// journal refused the hold, if it did: then it is tried again as a
/// refused recovery is (`Inner::recovery_due`).
fn hold_after_edits(game: Game, session: &mut Session, at_ms: u64, effects: &mut Vec<Effect>, warnings: &mut Vec<AppError>) -> CmdResult<(Game, Option<AppError>)> {
    let hold = game.recovery_command();
    let (game, held, refused) = recover_resumed(game, session, at_ms)?;
    effects.extend(held);
    if refused.is_none() {
        let told = hold.and_then(|command| recovery_warning(&command, game.slide_index()));
        if let Some(warning) = told.filter(|warning| !warnings.contains(warning)) {
            warnings.push(warning);
        }
    }
    Ok((game, refused))
}

/// The resumed `game` goes on with the quiz of `edited`, its file as
/// saved since the show began (`Command::TakeQuiz`), journaled at
/// `at_ms`; the show's `meta` then names its media folder and title, so
/// it resumes with them again. Gives the show, and what the quizmaster is
/// told: that the question on screen keeps its edits out, as its results
/// stand (`Game::scored_slide`); or why the show is the one before, if it
/// is: the edited quiz is of another shape, or the journal refused the
/// change, which the show then does not make. The shape is checked here
/// with today's check (`Quiz::shape_change`), whatever rules the show
/// runs under: a show begun before rules version 9 would take moved slides.
fn take_edited(game: Game, session: &mut Session, meta: &mut SessionMeta, edited: Package, at_ms: u64) -> (Game, Vec<AppError>) {
    if let Some(change) = game.quiz().shape_change(&edited.quiz) {
        return (game, vec![AppError::EditsNotTaken { change: Some(change) }]);
    }
    let kept_out = game.scored_slide().filter(|&slide| edited.quiz.slides.get(slide) != game.quiz().slides.get(slide));
    let command = Command::TakeQuiz { quiz: Box::new(edited.quiz) };
    match apply_and_journal(&game, Some(&mut *session), &Stamped { at_ms, command }) {
        Ok((next, _)) => {
            meta.quiz_title = next.quiz().title.clone();
            meta.media_root = Some(edited.root.to_string_lossy().into_owned());
            // Not kept, the next resume looks for the media where the show began.
            let not_kept = session.rewrite_meta(meta).err().map(AppError::from);
            if let Some(e) = &not_kept {
                app_log::note(&format!("the media folder of the edited quiz is not kept: {e}"));
            }
            (next, kept_out.map(|slide| AppError::EditedSlideKept { slide }).into_iter().chain(not_kept).collect())
        }
        Err(AppError::EditsNotTaken { change }) => (game, vec![AppError::EditsNotTaken { change }]),
        Err(e) => {
            app_log::note(&format!("the edited quiz is not taken: {e}"));
            (game, vec![AppError::EditsNotTaken { change: None }])
        }
    }
}

/// What the Director shows as not saved when a show resumes: the journal's
/// refusal of the recovery, or else that the torn line could not be cut
/// off (`not_cut`) and is still there (`torn_left`; it is cut off before the
/// next write).
fn resume_save_problem(refused: Option<AppError>, not_cut: Option<std::io::Error>, torn_left: bool) -> Option<AppError> {
    refused.or_else(|| not_cut.filter(|_| torn_left).map(|e| NotSaved::Io(e).into()))
}

/// Journals the recovery of the replayed `game`, if it needs one, at
/// `at_ms`. Gives the show to resume, what the recovery sends to the
/// buzzers and windows, and why the journal refused it, if it did: then
/// the show is `game` as replayed, which is on disk.
fn recover_resumed(game: Game, session: &mut Session, at_ms: u64) -> CmdResult<(Game, Vec<Effect>, Option<AppError>)> {
    let Some(command) = game.recovery_command() else { return Ok((game, Vec::new(), None)) };
    match apply_and_journal(&game, Some(session), &Stamped { at_ms, command }) {
        Ok((next, effects)) => Ok((next, effects, None)),
        Err(e) if e.is_not_saved() => Ok((game, Vec::new(), Some(e))),
        Err(e) => Err(e),
    }
}

/// What the quizmaster is told of the recovery `command` a resumed show
/// took on `slide` (`Game::recovery_command`): the hall answers the
/// question again, or the show waits for them to take its step.
fn recovery_warning(command: &Command, slide: usize) -> Option<AppError> {
    match command {
        Command::RestartQuestion => Some(AppError::QuestionRestarted { slide }),
        Command::PauseClock => Some(AppError::AutoStepHeld),
        _ => None,
    }
}

/// Resumes the last show, with its quiz as saved since it began if
/// `take_edits` (`SessionSummary::edited`). Returns warnings for the
/// quizmaster when the show runs but not quite as before (`resume_warnings`).
#[tauri::command]
async fn resume_last_session(app: AppHandle, take_edits: bool) -> CmdResult<Vec<AppError>> {
    off_ui(move || {
        let root = sessions_root(&app)?;
        // Unpacking big media takes a moment: it runs before the show is locked.
        let edited = if take_edits { Some(open_edited(&app, &root)?) } else { None };
        // Locked first: the running show's journal must not be reopened.
        let mut inner = lock_for_new_show(&app)?;
        let show = resume_show(&root, now_ms(), &media_folders(&app)?, edited)?;
        inner.media_root = show.media_root;
        replace_show(&mut inner, Some(show.game), Some(show.session));
        stage_lights::show_begins(&app, true);
        // The show thread tries a refused recovery again (`Ticker::tick`).
        inner.recovery_due = show.recovery_due;
        inner.save_problem = show.save_problem;
        send_effects(&app, &mut inner, show.effects);
        show_changed(&app, &inner);
        drop(inner);
        themes_for_show(&app);
        Ok(show.warnings)
    })
    .await
}

/// Opens the quiz file the latest show under `root` began from, as saved
/// now, for the show to take as it resumes (`take_edited`).
fn open_edited(app: &AppHandle, root: &Path) -> CmdResult<Package> {
    let meta = Session::latest_meta(root)?.ok_or(AppError::NoShowToResume)?;
    let source = meta.source_path.ok_or(AppError::EditsNotTaken { change: None })?;
    open_for_show(app, Path::new(&source))
}

/// Closes the running show. Its journal stays on disk, so it can be
/// resumed. In order with the show's commands, so a step given before it
/// still counts and none given after it reaches the show.
#[tauri::command]
async fn end_show(app: AppHandle) -> CmdResult<()> {
    show_thread::run(&app, |app, inner, at_ms| {
        if inner.before_show(at_ms) {
            return Ok(());
        }
        // Done with: the next show starts without asking to give it up.
        if let Some(Err(e)) = inner.session.take().map(Session::end) {
            app_log::note(&format!("the ended show is not marked as ended: {e}"));
        }
        replace_show(inner, None, None);
        inner.media_root = None;
        show_changed(app, inner);
        Ok(())
    })
    .await
}

/// The commands the projector window may give: those its keys stand for
/// (`commandForKey`, whose tests check it against this list in the
/// bindings): `goTo` for Left and Page Up, which go back a slide where the
/// show lets them (`Controls::go_to`), and only to `Game::previous`
/// (`goes_back_only`). Scores, names and the other jumps are the Director's
/// alone.
const PROJECTOR_COMMANDS: [&str; 8] = ["press", "next", "judgeRight", "judgeWrong", "pauseClock", "resumeClock", "showLeaderboard", "goTo"];

/// The buzzers the projector's keys press, 1 to 9 and 0 for 10, always
/// with the big button (`commandForKey`).
const KEY_BUZZERS: std::ops::RangeInclusive<quiz_core::BuzzerId> = 1..=10;

/// Whether the window labelled `window` may give `command`: the Director
/// any, the projector only what its keys stand for, and a window the app
/// does not know none.
fn may_give(window: &str, command: &Command) -> bool {
    // Only resuming gives it (`take_edited`).
    if matches!(command, Command::TakeQuiz { .. }) {
        return false;
    }
    match window {
        app_windows::DIRECTOR_LABEL => true,
        app_windows::HOST_LABEL => match command {
            Command::Press { buzzer, button } => *button == quiz_core::Button::Big && KEY_BUZZERS.contains(buzzer),
            command => {
                let tag = || serde_json::to_value(command).ok()?.get("type")?.as_str().map(str::to_owned);
                tag().is_some_and(|tag| PROJECTOR_COMMANDS.contains(&tag.as_str()))
            }
        },
        _ => false,
    }
}

/// Whether a projector's `command` stays within its keys in the show as it
/// stands: its `GoTo` only to the slide before (`Game::previous`), never a
/// jump forwards that would show an answer early. Anything else `may_give`
/// has judged.
fn goes_back_only(game: Option<&Game>, command: &Command) -> bool {
    match command {
        Command::GoTo { slide } => game.and_then(Game::previous) == Some(*slide),
        _ => true,
    }
}

/// A window's command that moves the show on was meant for the step it
/// showed (`seen`, `Game::step_no`), and the show has taken another since.
fn step_gone(game: Option<&Game>, seen: Option<u32>) -> bool {
    seen.is_some_and(|step| game.is_some_and(|game| game.step_no() != step))
}

/// Runs a window's `command`. One meant for a step the show has left
/// (`step_gone`) is dropped, as the window's step guard drops one sent too
/// soon, and the window is sent the show as it stands: one that missed a
/// view (it opened as the step was taken) catches up, so its next press counts.
#[tauri::command]
async fn dispatch(app: AppHandle, window: Window, command: Command, seen: Option<u32>) -> CmdResult<()> {
    if !may_give(window.label(), &command) {
        return Err(AppError::NotFromProjector);
    }
    if let Command::Press { buzzer, button } = command {
        return show_thread::press(&app, Press::new(buzzer, button));
    }
    let projector = window.label() == app_windows::HOST_LABEL;
    show_thread::run(&app, move |app, inner, at_ms| {
        if step_gone(inner.game.as_ref(), seen) {
            emit_state(app, inner.game.as_ref());
            return Ok(());
        }
        if projector && !goes_back_only(inner.game.as_ref(), &command) {
            return Err(AppError::NotFromProjector);
        }
        match command {
            // The names a show is given are the prepared ones, also kept on disk.
            Command::SetTeams { names } => teams::set(app, inner, names, at_ms),
            command => execute_at(app, inner, command, at_ms).map(drop),
        }
    })
    .await
}

/// What became of a press fed into the show (`play_press`).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Played {
    /// The show took it. Why one failed is the Director's to show (`save_problem`).
    pub used: bool,
    /// It added a team once the slides began (`Game::joins_late`).
    pub joined_late: bool,
}

/// Feeds a press made at `at_ms`, on a buzzer, a key or an on-screen
/// buzzer, into the running show, if any.
pub(crate) fn play_press(app: &AppHandle, press: Press, at_ms: u64) -> Played {
    let mut inner = show_thread::lock(app);
    let late = inner.game.as_ref().is_some_and(|game| game.joins_late(press.buzzer));
    let command = Command::Press { buzzer: press.buzzer, button: press.button };
    let used = matches!(execute_at(app, &mut inner, command, at_ms), Ok(true));
    Played { used, joined_late: late && used }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    ai::serve_mcp_if_asked(&context.package_info().version.to_string(), &context.config().identifier);
    let builder = tauri::Builder::default()
        // First, so a second start ends before it touches the show: it brings
        // the running app's Director forward instead.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| app_windows::show_director(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(app_windows::navigation_guard());
    // Only macOS has an app menu, whose Quit asks during a show.
    #[cfg(target_os = "macos")]
    let builder = builder.menu(app_windows::app_menu);
    let inner = Inner::new();
    builder
        .on_window_event(app_windows::on_window_event)
        .on_menu_event(app_windows::on_menu_event)
        .manage(inner.close_request.clone())
        .manage(editor::EditorLock::default())
        .manage(editor::UnkeptEdits::default())
        .manage(updates::Updates::default())
        .manage(AppState(Mutex::new(inner)))
        .setup(|app| {
            app_log::start(app.path().app_log_dir()?, &app.package_info().version.to_string());
            editor::move_roaming_drafts(app.handle());
            // One queue for the receiver's events and the quizmaster's commands.
            let (queue, events) = mpsc::channel();
            let hardware = Hardware::start(app.handle(), queue.clone(), *SHOW_CLOCK);
            if let Some(handle) = hardware.handle() {
                let mut inner = lock_show(app.handle());
                inner.driver = Box::new(HardwareDriver(handle));
                send_mode(&mut inner);
            }
            app.manage(hardware);
            app.manage(stage_lights::StageLights::start(app.handle(), stage_lights::lights_path(app.handle())?, stage_lights::live_path(app.handle())?));
            app.manage(fixture_library::FixtureLibrary::new(fixture_library::library_path(app.handle())?));
            // The Director plays the voice's clips, rendered into a folder of their own.
            let voice = read_aloud::Voice::new(app.handle())?;
            serve_folder(app.handle(), voice.clips_folder());
            app.manage(voice);
            show_thread::start(app.handle(), queue, events);
            // The windows load theme pictures and fonts from the built-in
            // packages, and a show's media from where they can be.
            let packages = app.path().resource_dir()?.join(themes::RESOURCE_FOLDER);
            serve_folder(app.handle(), &packages);
            for folder in media_folders(app.handle())? {
                serve_folder(app.handle(), &folder);
            }
            // And the designs made on this computer (TH-6), which can be large: not in a roaming profile.
            let designs = app_local_data(app.handle(), quiz_file::theme_package::THEMES_FOLDER)?;
            // Not needed to run a show: one that cannot be made leaves the built-in themes.
            if designs_folder(&designs) {
                // A change an AI app's server stopped halfway is undone before the gallery is read.
                if let Err(e) = quiz_file::theme_package::mend(&designs) {
                    app_log::note(&format!("themes folder not mended: {e}"));
                }
                serve_folder(app.handle(), &designs);
            }
            let builtin = themes::builtin_sources(|id| folder_prefix(&packages.join(id)))?;
            let packages = themes::Packages::of(&app.path().local_data_dir()?, &app.config().identifier);
            app.manage(themes::Themes::load(builtin, designs.clone(), packages));
            {
                let mut inner = lock_show(app.handle());
                inner.themes_folder = Some(designs);
                hold_themes(&mut inner);
            }
            if let Ok(path) = teams::teams_path(app.handle()) {
                let mut inner = lock_show(app.handle());
                let (teams, file) = teams::load(path);
                (inner.teams, inner.teams_file) = (teams, Some(file));
            }
            let library = media_player::MediaState::open(app_data(app.handle(), media_player::LIBRARY_FOLDER)?);
            serve_folder(app.handle(), library.root());
            app.manage(library);
            app.manage(app_icon::AppIcon::load(app_data(app.handle(), app_icon::ICON_FILE)?));
            app.manage(local_model::LocalModelState::default());
            app.manage(listen::Listening::new(app.handle())?);
            app.manage(ai::SavedAiSettings::load(app_data(app.handle(), quiz_ai::settings::SETTINGS_FILE)?));
            app.manage(recent_files::RecentFiles::load(app_local_data(app.handle(), recent_files::RECENT_FILES)?));
            if let Some(director) = app.get_webview_window(app_windows::DIRECTOR_LABEL) {
                app_windows::fit_on_screen(&director);
            }
            for window in app.webview_windows().values() {
                app_icon::apply(app.handle(), window);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_view,
            show_results,
            export_results,
            get_quiz,
            media_root,
            show_not_saved,
            show_disk_space,
            pick_quiz_file,
            start_show_from_recent,
            start_demo_show,
            last_session,
            resume_last_session,
            end_show,
            dispatch,
            app_windows::list_monitors,
            app_windows::open_host_window,
            app_windows::close_host_window,
            app_windows::host_window_open,
            app_windows::projector_window,
            app_windows::report_host_problem,
            app_windows::quit_app,
            app_windows::close_declined,
            app_windows::log_problem,
            app_windows::print_window,
            app_windows::set_menu_words,
            themes::list_themes,
            themes::delete_theme,
            fonts::installed_fonts,
            teams::prepared_teams,
            teams::teams_lost,
            teams::add_teams,
            teams::add_team_file,
            teams::remove_team,
            media_player::media_library,
            media_player::media_add,
            media_player::media_add_dropped,
            media_player::media_remove,
            media_player::sound_board,
            media_player::sound_board_change,
            media_player::media_now,
            media_player::media_control,
            media_player::media_ended,
            media_player::media_volume,
            media_player::media_set_volume,
            media_player::sound_levels,
            media_player::sound_set_level,
            app_icon::app_icon,
            app_icon::set_app_icon,
            editor::editor_load,
            editor::editor_new,
            editor::editor_open,
            recent_files::recent_files,
            recent_files::forget_recent_file,
            editor::editor_update,
            editor::editor_pending,
            editor::editor_save,
            editor::editor_add_media,
            editor::editor_category_name,
            editor::editor_import_sheet,
            editor::editor_export_sheet,
            editor::editor_close,
            editor_test_run,
            ai::ai_page,
            ai::ai_choose_folder,
            ai::ai_connect,
            ai::ai_server_config,
            ai::ai_set_instructions,
            local_model::ai_local_model,
            local_model::ai_local_models,
            local_model::ai_find_local_models,
            local_model::ai_set_local_model,
            editor::editor_add_dropped_media,
            local_model::editor_ask_local_model,
            local_model::editor_chat_local_model,
            local_model::editor_ask_local_model_cancel,
            local_model::editor_read_text,
            listen::listener_model,
            listen::listener_install,
            listen::listener_install_cancel,
            listen::listener_remove,
            listen::editor_transcribe,
            listen::editor_transcribe_cancel,
            hardware::receiver_info,
            hardware::receiver_devices,
            hardware::receiver_select,
            hardware::receiver_learn_start,
            hardware::receiver_learn_cancel,
            hardware::receiver_learn_finish,
            hardware::receiver_forget_learned,
            hardware::receiver_set_remote_action,
            hardware::receiver_reset_remote,
            hardware::receiver_set_colours,
            hardware::receiver_reset_colours,
            hardware::receiver_set_my_colours,
            hardware::receiver_export_log,
            hardware::receiver_udev_rule,
            stage_lights::lights_info,
            stage_lights::lights_store,
            stage_lights::lights_check_change,
            stage_lights::lights_devices,
            fixture_library::lights_library,
            fixture_library::lights_library_info,
            fixture_library::lights_library_update,
            fixture_library::lights_library_reset,
            stage_lights::lights_hold,
            stage_lights::lights_blackout,
            stage_lights::lights_universe,
            updates::update_check,
            updates::update_install,
            read_aloud::voice_model,
            read_aloud::voice_install,
            read_aloud::voice_install_cancel,
            read_aloud::voice_remove,
            read_aloud::voice_clip,
        ])
        .build(context)
        .expect("error while building tauri application")
        .run(|app, event| {
            // Every way the app ends but an update (`updates::install`)
            // comes here: Quit, the Director's window closed, the app menu.
            if let tauri::RunEvent::Exit = event {
                stage_lights::release(app);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_windows::{CloseAnswer, CLOSE_ANSWER_WAIT};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Instant;

    #[test]
    fn no_show_begins_while_one_runs_or_an_update_the_voice_or_disk_work_runs() {
        let mut inner = Inner::new();
        assert_eq!(inner.may_start_show(), Ok(()));
        inner.updating = true;
        assert_eq!(inner.may_start_show(), Err(AppError::UpdateInstalling));
        inner.updating = false;
        // The voice and the speech recognition model at once: the show waits for both.
        inner.voice_unpacking = 2;
        assert_eq!(inner.may_start_show(), Err(AppError::VoiceInstalling));
        inner.voice_unpacking = 1;
        assert_eq!(inner.may_start_show(), Err(AppError::VoiceInstalling));
        inner.voice_unpacking = 0;
        // Saving a quiz file and copying a video at once: the show waits for both.
        inner.disk_work = 2;
        assert_eq!(inner.may_start_show(), Err(AppError::DiskBusy));
        inner.disk_work = 1;
        assert_eq!(inner.may_start_show(), Err(AppError::DiskBusy));
        inner.disk_work = 0;
        assert_eq!(inner.may_start_show(), Ok(()));
        inner.game = Some(Game::new(Quiz::new("Quiz", Vec::new())));
        assert_eq!(inner.may_start_show(), Err(AppError::ShowRunning));
    }

    #[test]
    fn no_update_installs_while_a_show_the_voice_or_disk_work_runs() {
        let mut inner = Inner::new();
        assert_eq!(inner.may_install_update(), Ok(()));
        inner.voice_unpacking = 1;
        assert_eq!(inner.may_install_update(), Err(AppError::VoiceInstalling));
        inner.voice_unpacking = 0;
        // A Save to a USB stick: installing would end the app mid-save.
        inner.disk_work = 1;
        assert_eq!(inner.may_install_update(), Err(AppError::DiskBusy));
        inner.disk_work = 0;
        assert_eq!(inner.may_install_update(), Ok(()));
        inner.game = Some(Game::new(Quiz::new("Quiz", Vec::new())));
        assert_eq!(inner.may_install_update(), Err(AppError::ShowRunning));
    }

    #[test]
    fn no_disk_work_or_model_unpacking_begins_while_a_show_runs_or_an_update_installs() {
        let mut inner = Inner::new();
        assert_eq!(inner.may_begin_disk_work(), Ok(()));
        inner.updating = true;
        assert_eq!(inner.may_begin_disk_work(), Err(AppError::UpdateInstalling));
        inner.updating = false;
        inner.game = Some(Game::new(Quiz::new("Quiz", Vec::new())));
        assert_eq!(inner.may_begin_disk_work(), Err(AppError::ShowRunning));
    }

    #[test]
    fn no_theme_changes_while_a_show_runs() {
        use quiz_file::theme_package::show_running;
        let folder = std::env::temp_dir().join(format!("buzzdome-show-themes-{}", std::process::id()));
        let mut inner = Inner::new();
        inner.themes_folder = Some(folder.clone());
        replace_show(&mut inner, Some(Game::new(Quiz::new("Quiz", Vec::new()))), None);
        assert!(show_running(&folder));
        // Another show in its place keeps the hold.
        replace_show(&mut inner, Some(Game::new(Quiz::new("Quiz", Vec::new()))), None);
        assert!(show_running(&folder));
        replace_show(&mut inner, None, None);
        assert!(!show_running(&folder));
    }

    #[test]
    fn a_new_show_replaces_an_unfinished_or_unreadable_last_show_only_when_agreed() {
        let root = sessions_dir("replace-latest");
        assert_eq!(may_replace_latest(&root, false), Ok(()), "no show yet");
        let inner = journaled_show(&root, vec![Command::Next]);
        assert_eq!(may_replace_latest(&root, false), Err(AppError::UnfinishedShow), "the show runs, or stopped in a crash");
        assert_eq!(may_replace_latest(&root, true), Ok(()));
        inner.session.unwrap().end().unwrap();
        assert_eq!(may_replace_latest(&root, false), Ok(()), "ended");
        let dir = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();
        fs::remove_file(dir.join("ended")).unwrap();
        fs::write(dir.join("meta.json"), "not a meta").unwrap();
        assert_eq!(may_replace_latest(&root, false), Err(AppError::UnfinishedShow), "a last show that does not read");
        assert_eq!(may_replace_latest(&root, true), Ok(()));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_second_start_meanwhile_is_refused_and_unpacks_nothing() {
        let (starting, unpacked) = (Mutex::new(()), AtomicUsize::new(0));
        let (begun, has_begun) = mpsc::channel();
        let (finish, may_finish) = mpsc::channel();
        std::thread::scope(|scope| {
            let (starting, unpacked) = (&starting, &unpacked);
            let first = scope.spawn(move || {
                one_start(starting, || {
                    unpacked.fetch_add(1, Ordering::SeqCst);
                    begun.send(()).unwrap();
                    may_finish.recv().unwrap();
                    Ok(())
                })
            });
            has_begun.recv().unwrap();
            let second = one_start(starting, || {
                unpacked.fetch_add(1, Ordering::SeqCst);
                Ok(())
            });
            assert_eq!(second, Err(AppError::ShowStarting));
            finish.send(()).unwrap();
            assert_eq!(first.join().unwrap(), Ok(()));
        });
        assert_eq!(unpacked.load(Ordering::SeqCst), 1, "only the first start unpacked");
        assert_eq!(one_start(&starting, || Ok(())), Ok(()), "the next start runs once the first is done");
    }

    #[test]
    fn a_designs_folder_that_cannot_be_made_does_not_stop_the_app() {
        let base = std::env::temp_dir().join(format!("buzzdome-designs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let file = base.join("themes");
        fs::write(&file, "not a folder").unwrap();
        assert!(!designs_folder(&file), "a file in its place");
        assert!(!designs_folder(&file.join("under")), "under a file");
        let folder = base.join("made");
        assert!(designs_folder(&folder) && folder.is_dir());
        assert!(designs_folder(&folder), "already there");
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_start_runs_after_one_that_panicked() {
        let starting = Mutex::new(());
        let panicked = std::panic::catch_unwind(|| one_start(&starting, || panic!("the unpacking failed")));
        assert!(panicked.is_err());
        assert_eq!(one_start(&starting, || Ok(())), Ok(()));
    }

    #[test]
    fn the_demo_quiz_is_current_and_plays() {
        let quiz = Quiz::from_json(DEMO_QUIZ).unwrap();
        // Current: the version the app writes it as (a quiz without a free layout is still version 5).
        assert_eq!(serde_json::from_str::<serde_json::Value>(DEMO_QUIZ).unwrap()["schemaVersion"], quiz.written_version());
        assert_eq!(quiz.validate(), Ok(()));
    }

    /// The app's state with a show of the demo quiz journaled under `root`,
    /// given `commands` a second apart.
    fn journaled_show(root: &Path, commands: Vec<Command>) -> Inner {
        journaled_show_under(quiz_core::RULES_VERSION, root, commands)
    }

    /// `journaled_show` for a show begun under `rules_version`.
    fn journaled_show_under(rules_version: u32, root: &Path, commands: Vec<Command>) -> Inner {
        journaled_show_of(Quiz::from_json(DEMO_QUIZ).unwrap(), rules_version, root, commands)
    }

    /// `journaled_show_under` for a show of `quiz`.
    fn journaled_show_of(quiz: Quiz, rules_version: u32, root: &Path, commands: Vec<Command>) -> Inner {
        let meta = SessionMeta { quiz_title: quiz.title.clone(), source_path: None, started_ms: 1, media_root: None, rules_version };
        let session = Session::create(root, &quiz, &meta).unwrap();
        let game = Game::replay(quiz, &[], rules_version);
        let mut inner = Inner { game: Some(game), session: Some(session), ..Inner::new() };
        for (n, command) in commands.into_iter().enumerate() {
            apply_journaled(&mut inner, command, 1_000 * (n as u64 + 1)).unwrap();
        }
        inner
    }

    /// Runs a show as `journaled_show` does, then stops without closing
    /// anything, as a crash does. Gives the show as the windows last saw it.
    fn run_show_and_crash(root: &Path, commands: Vec<Command>) -> Game {
        journaled_show(root, commands).game.unwrap()
    }

    fn journal_len(root: &Path) -> usize {
        Session::resume_latest(root).unwrap().unwrap().journal.len()
    }

    fn sessions_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("resume-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// The demo show up to its first question, with two players and a Czech name.
    fn up_to_the_first_question() -> Vec<Command> {
        vec![
            Command::Press { buzzer: 1, button: quiz_core::Button::Big },
            Command::AddPlayer { buzzer: 2, name: "Žluťoučký kůň".into() },
            Command::Next, // the billboard
            Command::Next, // the question, whose clock starts as it is shown
            Command::Press { buzzer: 1, button: quiz_core::Button::A },
        ]
    }

    #[test]
    fn media_are_served_only_from_the_apps_own_folders() {
        let base = sessions_dir("served");
        let (cache, drafts, elsewhere) = (base.join("quizzes"), base.join("editor"), base.join("home"));
        for folder in [cache.join("abc"), drafts.join("draft-1"), elsewhere.clone()] {
            fs::create_dir_all(folder).unwrap();
        }
        let folders = [cache.clone(), drafts.clone()];
        assert!(!refused(&cache.join("abc"), &folders));
        assert!(!refused(&drafts.join("draft-1"), &folders));
        assert!(refused(&elsewhere, &folders));
        assert!(refused(&cache.join("abc/../../home"), &folders), "no way out with ..");
        assert!(!refused(&cache.join("gone"), &folders), "a folder that is gone is missing, not refused");
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_show_resumes_after_a_crash_as_the_windows_last_saw_it() {
        let root = sessions_dir("same");
        let mut commands = up_to_the_first_question();
        commands.extend([Command::Press { buzzer: 2, button: quiz_core::Button::C }, Command::Next]);
        let before = run_show_and_crash(&root, commands);
        assert!(matches!(before.phase(), quiz_core::Phase::Question(quiz_core::QuestionStep::Revealed { .. })), "{:?}", before.phase());

        let resumed = resume_show(&root, 60_000, &[], None).unwrap();
        assert_eq!(resumed.game, before);
        assert!(resumed.effects.is_empty());
        assert_eq!(resumed.warnings, []);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_question_a_crash_stopped_restarts_before_any_window_sees_it() {
        let root = sessions_dir("mid-question");
        let before = run_show_and_crash(&root, up_to_the_first_question());
        let slide = before.slide_index();
        assert_eq!(before.recovery_command(), Some(Command::RestartQuestion), "{:?}", before.phase());

        let resumed = resume_show(&root, 60_000, &[], None).unwrap();
        assert_eq!(resumed.warnings, [AppError::QuestionRestarted { slide }], "the quizmaster is told");
        // What the windows will see is on disk: the restart is journaled.
        let on_disk = Session::resume_latest(&root).unwrap().unwrap();
        assert_eq!(on_disk.journal.last(), Some(&Stamped { at_ms: 60_000, command: Command::RestartQuestion }));
        assert_eq!(Game::replay(on_disk.quiz, &on_disk.journal, quiz_core::RULES_VERSION), resumed.game);
        assert_eq!(resumed.game.slide_index(), slide);
        assert_ne!(resumed.game, before, "the question started again");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_step_command_meant_for_a_step_the_show_left_is_dropped() {
        let quiz = Quiz::from_json(DEMO_QUIZ).unwrap();
        let journal: Vec<Stamped> = up_to_the_first_question().into_iter().map(|command| Stamped { at_ms: 1_000, command }).collect();
        let game = Game::replay(quiz, &journal, quiz_core::RULES_VERSION);
        let now = game.step_no();
        assert!(!step_gone(Some(&game), Some(now)));
        assert!(step_gone(Some(&game), Some(now - 1)), "meant for the step before");
        assert!(!step_gone(Some(&game), None), "a command that does not move the show on");
        assert!(!step_gone(None, Some(now)), "no show: the command is refused as before");
    }

    #[test]
    fn a_show_that_stopped_during_the_wait_resumes_holding_the_step() {
        let root = sessions_dir("wait");
        let mut quiz = Quiz::from_json(DEMO_QUIZ).unwrap();
        quiz.settings = quiz_core::QuizSettings { all_answered: quiz_core::AllAnswered::NextSlide, ..Default::default() };
        let mut commands = up_to_the_first_question();
        commands.push(Command::Press { buzzer: 2, button: quiz_core::Button::C });
        let before = journaled_show_of(quiz, quiz_core::RULES_VERSION, &root, commands).game.unwrap();
        assert!(before.view(7_000).auto_step.is_some(), "the step was on its way");

        let resumed = resume_show(&root, 60_000, &[], None).unwrap();
        assert_eq!(resumed.warnings, [AppError::AutoStepHeld], "the quizmaster is told");
        // The question waits for the quizmaster, and the hold is on disk.
        let on_disk = Session::resume_latest(&root).unwrap().unwrap();
        assert_eq!(on_disk.journal.last(), Some(&Stamped { at_ms: 60_000, command: Command::PauseClock }));
        assert_eq!(Game::replay(on_disk.quiz, &on_disk.journal, quiz_core::RULES_VERSION), resumed.game);
        assert_eq!((resumed.game.slide_index(), resumed.game.phase()), (before.slide_index(), before.phase()));
        assert_eq!(resumed.game.due_command(60_000), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_show_begun_under_rules_version_1_resumes_with_its_restart_by_go_to() {
        let root = sessions_dir("rules-1");
        let mut inner = journaled_show_under(1, &root, up_to_the_first_question());
        let slide = inner.game.as_ref().unwrap().slide_index();
        // Version 1 restarted the question after a crash with a jump to it;
        // today's rules refuse that jump, so it is written as it was.
        let session = inner.session.as_mut().unwrap();
        session.append(&Stamped { at_ms: 60_000, command: Command::GoTo { slide } }).unwrap();
        session.append(&Stamped { at_ms: 61_000, command: Command::Next }).unwrap();
        session.append(&Stamped { at_ms: 62_000, command: Command::Press { buzzer: 2, button: quiz_core::Button::C } }).unwrap();
        drop(inner);

        let resumed = resume_show(&root, 120_000, &[], None).unwrap();
        assert_eq!(resumed.warnings, [AppError::RulesChanged, AppError::QuestionRestarted { slide }]);
        // Replayed with its jump, the question ran again, so it is restarted once more.
        let on_disk = Session::resume_latest(&root).unwrap().unwrap();
        assert_eq!(on_disk.journal.last(), Some(&Stamped { at_ms: 120_000, command: Command::RestartQuestion }));
        assert_eq!(Game::replay(on_disk.quiz, &on_disk.journal, on_disk.meta.rules_version), resumed.game);
        assert_eq!(resumed.game.slide_index(), slide);
        assert_eq!(resumed.game.phase(), &quiz_core::Phase::Question(quiz_core::QuestionStep::Ready));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_show_begun_under_rules_version_2_keeps_its_rules_across_resumes() {
        let root = sessions_dir("rules-2");
        drop(journaled_show_under(2, &root, up_to_the_first_question()));
        let resumed = resume_show(&root, 60_000, &[], None).unwrap();
        assert_eq!(resumed.warnings, [AppError::RulesChanged]);
        let mut inner = Inner { game: Some(resumed.game), session: Some(resumed.session), ..Inner::new() };
        apply_journaled(&mut inner, Command::Next, 61_000).unwrap(); // the restarted question's clock
        apply_journaled(&mut inner, Command::Press { buzzer: 1, button: quiz_core::Button::A }, 62_000).unwrap();
        // The last player still to answer is switched off: today that closes
        // the question, under version 2 the quizmaster closes it with Next.
        apply_journaled(&mut inner, Command::SetPlayerEnabled { buzzer: 2, enabled: false }, 63_000).unwrap();
        let game = inner.game.as_ref().unwrap();
        assert!(matches!(game.phase(), quiz_core::Phase::Question(quiz_core::QuestionStep::Running { .. })), "{:?}", game.phase());
        apply_journaled(&mut inner, Command::Next, 64_000).unwrap();
        apply_journaled(&mut inner, Command::Next, 65_000).unwrap();
        let live = inner.game.take().unwrap();
        drop(inner);

        let again = resume_show(&root, 120_000, &[], None).unwrap();
        assert_eq!(again.game, live, "the second resume brings back the show the windows saw");
        assert!(again.effects.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_resumed_show_plays_on_when_the_new_runs_clock_reads_earlier() {
        // The system clock went back between the runs, so the new run's show
        // clock reads before the journal's last command (6 s).
        let root = sessions_dir("clock-back");
        run_show_and_crash(&root, up_to_the_first_question());
        let resumed = resume_show(&root, 500, &[], None).unwrap();
        let mut inner = Inner { game: Some(resumed.game), session: Some(resumed.session), ..Inner::new() };
        apply_journaled(&mut inner, Command::Next, 600).unwrap(); // the restarted question's clock
        let press = Command::Press { buzzer: 2, button: quiz_core::Button::C };
        assert!(apply_journaled(&mut inner, press, 700).unwrap().is_some(), "the press counts");
        let game = inner.game.as_ref().unwrap();
        assert_eq!(game.responses().keys().collect::<Vec<_>>(), [&2]);
        // Time is up 20 s after the new start, not after the old one.
        assert_eq!(game.due_command(20_000), None);
        assert_eq!(game.due_command(21_000), Some(Command::CloseQuestion));
        // The journal, with both runs' times, replays into the same show.
        let on_disk = Session::resume_latest(&root).unwrap().unwrap();
        assert_eq!(&Game::replay(on_disk.quiz, &on_disk.journal, quiz_core::RULES_VERSION), game);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_presses_that_change_the_show_are_journaled() {
        let root = sessions_dir("ignored");
        let mut inner = journaled_show(&root, up_to_the_first_question());
        let before = journal_len(&root);
        // Buzzer 1 has answered: pressing again changes nothing.
        let again = Command::Press { buzzer: 1, button: quiz_core::Button::B };
        assert_eq!(apply_journaled(&mut inner, again, 7_000), Ok(None));
        assert_eq!(journal_len(&root), before);
        // A buzzer the show does not know yet registers.
        let new = Command::Press { buzzer: 9, button: quiz_core::Button::B };
        assert!(apply_journaled(&mut inner, new, 7_100).unwrap().is_some());
        assert_eq!(journal_len(&root), before + 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_show_whose_journal_refuses_its_recovery_resumes_as_journaled_and_recovers_later() {
        let root = sessions_dir("recovery-refused");
        let live = run_show_and_crash(&root, up_to_the_first_question());
        let before = journal_len(&root);
        let Resumed { mut session, quiz, journal, meta, .. } = Session::resume_latest(&root).unwrap().unwrap();
        let replayed = Game::replay(quiz, &journal, meta.rules_version);
        assert_eq!(replayed.recovery_command(), Some(Command::RestartQuestion));
        // The disk is full: the restart is not journaled, so it is not made.
        session.break_for_test();
        let (game, effects, refused) = recover_resumed(replayed, &mut session, 60_000).unwrap();
        assert_eq!(game, live, "the show resumes as it is on disk");
        assert!(effects.is_empty());
        assert_eq!(refused, Some(AppError::JournalBroken));
        let mut inner = Inner { game: Some(game), session: Some(session), recovery_due: true, save_problem: refused, ..Inner::new() };

        // Nothing goes in the journal before the restart, and trying it again fails while the disk is full.
        let press = Command::Press { buzzer: 2, button: quiz_core::Button::C };
        assert_eq!(apply_journaled(&mut inner, Command::AdjustScore { buzzer: 1, delta: 100 }, 61_000), Err(AppError::JournalBroken));
        assert_eq!(recover(&mut inner, 61_500), Err(AppError::JournalBroken));
        assert!(inner.recovery_due);
        assert_eq!(inner.save_problem, Some(AppError::JournalBroken));
        assert_eq!(inner.game.as_ref(), Some(&live));
        assert_eq!(journal_len(&root), before);

        // Space is freed: the restart is journaled first, then the show plays on.
        inner.session.as_mut().unwrap().repair_for_test();
        assert!(recover(&mut inner, 62_000).unwrap().is_some());
        assert!(!inner.recovery_due);
        assert_eq!(inner.save_problem, None);
        assert_eq!(inner.game.as_ref().unwrap().phase(), &quiz_core::Phase::Question(quiz_core::QuestionStep::Ready));
        assert_eq!(recover(&mut inner, 62_100), Ok(None), "it is made once");
        apply_journaled(&mut inner, Command::Next, 63_000).unwrap(); // the restarted question's clock
        assert!(apply_journaled(&mut inner, press, 64_000).unwrap().is_some());
        let on_disk = Session::resume_latest(&root).unwrap().unwrap();
        assert_eq!(on_disk.journal[before], Stamped { at_ms: 62_000, command: Command::RestartQuestion });
        assert_eq!(Game::replay(on_disk.quiz, &on_disk.journal, on_disk.meta.rules_version), inner.game.unwrap());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_resumed_show_whose_journal_refuses_the_restart_does_not_say_it_restarted() {
        let root = sessions_dir("refused-wording");
        let live = run_show_and_crash(&root, up_to_the_first_question());
        let mut resumed = Session::resume_latest(&root).unwrap().unwrap();
        resumed.session.break_for_test();
        let show = resume_session(resumed, 60_000, &[], None).unwrap();
        assert_eq!(show.game, live, "the stopped question stays on screen");
        assert_eq!(show.warnings, [], "the restart is not made yet");
        assert!(show.recovery_due);
        assert_eq!(show.save_problem, Some(AppError::JournalBroken));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// `quiz` saved as the file `source` under `base`, and a show of it
    /// journaled under `base/sessions` with `commands`, then stopped as by
    /// a crash. Gives the sessions folder.
    fn show_of_a_file(base: &Path, source: &Path, quiz: &Quiz, commands: Vec<Command>) -> PathBuf {
        show_of_a_file_under(quiz_core::RULES_VERSION, base, source, quiz, commands)
    }

    /// `show_of_a_file` for a show begun under `rules_version`.
    fn show_of_a_file_under(rules_version: u32, base: &Path, source: &Path, quiz: &Quiz, commands: Vec<Command>) -> PathBuf {
        fs::create_dir_all(base).unwrap();
        fs::write(source, serde_json::to_string(quiz).unwrap()).unwrap();
        let root = base.join("sessions");
        let source_path = Some(source.to_string_lossy().into_owned());
        let meta = SessionMeta { quiz_title: quiz.title.clone(), source_path, started_ms: 1, media_root: None, rules_version };
        let session = Session::create(&root, quiz, &meta).unwrap();
        let mut inner = Inner { game: Some(Game::replay(quiz.clone(), &[], rules_version)), session: Some(session), ..Inner::new() };
        for (n, command) in commands.into_iter().enumerate() {
            apply_journaled(&mut inner, command, 1_000 * (n as u64 + 1)).unwrap();
        }
        root
    }

    #[test]
    fn a_resumed_show_takes_its_quiz_as_saved_since_and_resumes_with_it_again() {
        let base = sessions_dir("edited");
        let (source, cache) = (base.join("quiz.json"), base.join("quizzes"));
        let quiz = Quiz::from_json(DEMO_QUIZ).unwrap();
        let root = show_of_a_file(&base, &source, &quiz, up_to_the_first_question());
        let summary = || Session::latest_summary(&root).unwrap().unwrap();
        assert_eq!(summary().edited, None, "the file is as the show began with it");

        let mut edited = quiz.clone();
        edited.title = "Edited".into();
        edited.settings.read_aloud = quiz_core::ReadAloud::QuestionAndAnswers;
        fs::write(&source, serde_json::to_string(&edited).unwrap()).unwrap();
        assert_eq!(summary().edited, Some(session::QuizEdited { refused: None }));

        let package = quiz_file::open(&source, &cache).unwrap();
        let package_root = package.root.clone();
        let resumed = resume_show(&root, 60_000, std::slice::from_ref(&cache), Some(package)).unwrap();
        assert_eq!(resumed.game.quiz(), &edited);
        assert!(matches!(resumed.warnings[..], [AppError::QuestionRestarted { .. }]), "{:?}", resumed.warnings);
        assert_eq!(resumed.media_root.as_deref(), Some(package_root.as_path()));
        // On disk: it resumes with the edits again, from its new media folder, and has none left to take.
        let after = summary();
        assert_eq!((after.edited, after.meta.quiz_title.as_str()), (None, "Edited"));
        assert_eq!(after.meta.media_root, Some(package_root.to_string_lossy().into_owned()));
        drop(resumed);
        let again = resume_show(&root, 120_000, &[cache], None).unwrap();
        assert_eq!(again.game.quiz(), &edited);
        assert_eq!(again.warnings, []);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_resumed_show_keeps_its_quiz_when_the_edited_one_has_other_slides() {
        let base = sessions_dir("reshaped");
        let (source, cache) = (base.join("quiz.json"), base.join("quizzes"));
        let quiz = Quiz::from_json(DEMO_QUIZ).unwrap();
        let root = show_of_a_file(&base, &source, &quiz, up_to_the_first_question());
        let mut edited = quiz.clone();
        edited.slides.remove(0);
        fs::write(&source, serde_json::to_string(&edited).unwrap()).unwrap();
        let (was, now) = (quiz.slides.len(), edited.slides.len());
        let change = quiz_core::ShapeChange::SlideCount { was, now };
        assert_eq!(Session::latest_summary(&root).unwrap().unwrap().edited, Some(session::QuizEdited { refused: Some(change) }));

        let package = quiz_file::open(&source, &cache).unwrap();
        let journaled = journal_len(&root);
        let resumed = resume_show(&root, 60_000, &[cache], Some(package)).unwrap();
        assert_eq!(resumed.game.quiz(), &quiz);
        assert_eq!(resumed.warnings.last(), Some(&AppError::EditsNotTaken { change: Some(change) }));
        assert_eq!(journal_len(&root), journaled + 1, "only the restart is journaled");
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_resumed_show_keeps_its_quiz_when_a_played_question_was_deleted_and_another_added() {
        // The demo's three everyone-answers questions, the first played and the second in play.
        let demo = Quiz::from_json(DEMO_QUIZ).unwrap();
        let slides: Vec<_> = demo.slides.iter().filter(|slide| ["q-capital", "q-river", "q-peak"].contains(&slide.id.as_str())).cloned().collect();
        let quiz = Quiz { slides, ..demo };
        let press = |buzzer, button| Command::Press { buzzer, button };
        let commands = vec![
            press(1, quiz_core::Button::Big),
            Command::AddPlayer { buzzer: 2, name: "Bob".into() },
            Command::Next, // q-capital, its clock running
            press(1, quiz_core::Button::A),
            press(2, quiz_core::Button::C),
            Command::Next, // its answer
            Command::Next, // q-river, its clock running
            press(1, quiz_core::Button::A),
        ];
        // q-capital deleted and a question added at the end: the same count, each place still a question of four answers.
        let mut edited = quiz.clone();
        edited.slides.remove(0);
        let mut added = edited.slides[1].clone();
        added.id = "q-added".into();
        edited.slides.push(added);
        let change = quiz_core::ShapeChange::SlideMoved { slide: 0 };
        // A show begun under rules version 8, whose core took such a quiz, is refused it too.
        for rules_version in [quiz_core::RULES_VERSION, 8] {
            let base = sessions_dir(&format!("moved-{rules_version}"));
            let (source, cache) = (base.join("quiz.json"), base.join("quizzes"));
            let root = show_of_a_file_under(rules_version, &base, &source, &quiz, commands.clone());
            fs::write(&source, serde_json::to_string(&edited).unwrap()).unwrap();
            assert_eq!(Session::latest_summary(&root).unwrap().unwrap().edited, Some(session::QuizEdited { refused: Some(change) }));

            let package = quiz_file::open(&source, &cache).unwrap();
            let journaled = journal_len(&root);
            let resumed = resume_show(&root, 60_000, &[cache], Some(package)).unwrap();
            assert_eq!(resumed.game.quiz(), &quiz, "rules version {rules_version}");
            assert_eq!(resumed.warnings.last(), Some(&AppError::EditsNotTaken { change: Some(change) }));
            assert_eq!(journal_len(&root), journaled + 1, "only the restart is journaled");
            assert_eq!(resumed.game.current_slide().map(|slide| slide.id.as_str()), Some("q-river"));
            fs::remove_dir_all(&base).unwrap();
        }
    }

    /// The demo show, its first question answered by both teams (closed
    /// for that) and then `more`, saved as a file and stopped as by a
    /// crash; the file is then saved with `settings`. Resumes it with the
    /// edits a few minutes later, at `RESUMED_AT`. Gives the show, what is on disk and the sessions folder's base.
    fn resumed_with_settings(name: &str, more: Vec<Command>, settings: quiz_core::QuizSettings) -> (ResumedShow, Resumed, PathBuf) {
        let base = sessions_dir(name);
        let (source, cache) = (base.join("quiz.json"), base.join("quizzes"));
        let quiz = Quiz::from_json(DEMO_QUIZ).unwrap();
        let mut commands = up_to_the_first_question();
        commands.push(Command::Press { buzzer: 2, button: quiz_core::Button::C });
        commands.extend(more);
        let root = show_of_a_file(&base, &source, &quiz, commands);
        let before = Session::resume_latest(&root).unwrap().unwrap();
        let game = Game::replay(before.quiz, &before.journal, before.meta.rules_version);
        assert_eq!((game.recovery_command(), game.view(RESUMED_AT).auto_step), (None, None), "no step was on its way");
        fs::write(&source, serde_json::to_string(&Quiz { settings, ..quiz }).unwrap()).unwrap();
        let package = quiz_file::open(&source, &cache).unwrap();
        let resumed = resume_show(&root, RESUMED_AT, &[cache], Some(package)).unwrap();
        let on_disk = Session::resume_latest(&root).unwrap().unwrap();
        (resumed, on_disk, base)
    }

    const RESUMED_AT: u64 = 600_000;

    /// The resumed show took the edited quiz and then held the step its
    /// settings switched on: nothing comes by itself, the journal ends with
    /// the quiz and the hold, and the quizmaster is told once.
    fn assert_edits_taken_and_step_held(resumed: &ResumedShow, on_disk: &Resumed) {
        assert_eq!(resumed.game.due_command(RESUMED_AT + 50), None, "a step comes by itself at the first tick");
        assert_eq!(resumed.game.view(RESUMED_AT).auto_step, None);
        let last: Vec<_> = on_disk.journal.iter().rev().take(2).rev().map(|stamped| &stamped.command).collect();
        assert!(matches!(last[..], [Command::TakeQuiz { .. }, Command::PauseClock]), "{last:?}");
        assert_eq!(on_disk.journal.last().map(|stamped| stamped.at_ms), Some(RESUMED_AT));
        assert_eq!(resumed.warnings.iter().filter(|&warning| *warning == AppError::AutoStepHeld).count(), 1, "{:?}", resumed.warnings);
        assert_eq!(Game::replay(on_disk.quiz.clone(), &on_disk.journal, on_disk.meta.rules_version), resumed.game);
        assert!(!resumed.recovery_due && resumed.save_problem.is_none());
    }

    #[test]
    fn a_show_resumed_on_an_answer_with_next_after_reveal_switched_on_in_the_edits_waits_for_the_quizmaster() {
        let settings = quiz_core::QuizSettings { next_after_reveal: true, next_after_reveal_delay_s: 5, ..Default::default() };
        let (resumed, on_disk, base) = resumed_with_settings("edited-after-reveal", vec![Command::Next], settings);
        assert_edits_taken_and_step_held(&resumed, &on_disk);
        assert!(matches!(resumed.game.phase(), quiz_core::Phase::Question(quiz_core::QuestionStep::Revealed { .. })));
        // Next still goes on.
        assert!(resumed.game.controls().next);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_show_resumed_on_a_question_everyone_answered_with_all_answered_switched_on_in_the_edits_waits_for_the_quizmaster() {
        let settings = quiz_core::QuizSettings { all_answered: quiz_core::AllAnswered::Reveal, all_answered_delay_s: 3, ..Default::default() };
        let (resumed, on_disk, base) = resumed_with_settings("edited-all-answered", vec![], settings);
        assert_edits_taken_and_step_held(&resumed, &on_disk);
        assert_eq!(resumed.game.phase(), &quiz_core::Phase::Question(quiz_core::QuestionStep::Closed));
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_show_resumed_with_next_after_reveal_switched_on_does_not_start_the_next_question_by_itself() {
        // The quiz's clocks start as a question is shown (the default), so the step would start the next one's clock.
        let settings = quiz_core::QuizSettings { next_after_reveal: true, ..Default::default() };
        assert!(!settings.start_on_next);
        let (resumed, on_disk, base) = resumed_with_settings("edited-next-clock", vec![Command::Next], settings);
        assert_edits_taken_and_step_held(&resumed, &on_disk);
        let slide = resumed.game.slide_index();
        assert_eq!(resumed.game.due_command(RESUMED_AT + 3_600_000), None, "nothing is due however long the quizmaster waits");
        assert_eq!(resumed.game.slide_index(), slide);
        assert!(resumed.game.clock().is_none_or(|clock| !clock.is_running()));
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_hold_after_the_edits_that_the_journal_refuses_is_tried_again_as_the_recovery_is() {
        let root = sessions_dir("edited-hold-refused");
        let mut commands = up_to_the_first_question();
        commands.extend([Command::Press { buzzer: 2, button: quiz_core::Button::C }, Command::Next]);
        let mut inner = journaled_show(&root, commands);
        // The edited quiz switched on the step after the answer, and is journaled; then the disk is full.
        let mut quiz = inner.game.as_ref().unwrap().quiz().clone();
        quiz.settings.next_after_reveal = true;
        apply_journaled(&mut inner, Command::TakeQuiz { quiz: Box::new(quiz) }, RESUMED_AT).unwrap();
        let game = inner.game.take().unwrap();
        assert_eq!(game.recovery_command(), Some(Command::PauseClock));
        let session = inner.session.as_mut().unwrap();
        session.break_for_test();
        let (mut effects, mut warnings) = (Vec::new(), Vec::new());
        let (game, refused) = hold_after_edits(game, session, RESUMED_AT, &mut effects, &mut warnings).unwrap();
        assert_eq!(refused, Some(AppError::JournalBroken));
        assert_eq!(warnings, [], "the hold is not made yet");
        // As a refused recovery: the show takes nothing else first, and the show thread tries it again.
        inner.game = Some(game);
        inner.recovery_due = true;
        inner.save_problem = refused;
        assert!(apply_journaled(&mut inner, Command::Next, RESUMED_AT + 100).is_err());
        inner.session.as_mut().unwrap().repair_for_test();
        assert!(recover(&mut inner, RESUMED_AT + 200).unwrap().is_some());
        assert_eq!(inner.game.as_ref().unwrap().due_command(RESUMED_AT + 60_000), None);
        let on_disk = Session::resume_latest(&root).unwrap().unwrap();
        assert_eq!(on_disk.journal.last(), Some(&Stamped { at_ms: RESUMED_AT + 200, command: Command::PauseClock }));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_show_resumed_on_a_scored_question_keeps_it_as_played_and_says_so() {
        let base = sessions_dir("scored");
        let (source, cache) = (base.join("quiz.json"), base.join("quizzes"));
        let quiz = Quiz::from_json(DEMO_QUIZ).unwrap();
        let mut commands = up_to_the_first_question();
        commands.extend([Command::Press { buzzer: 2, button: quiz_core::Button::C }, Command::Next]);
        let root = show_of_a_file(&base, &source, &quiz, commands);
        let slide = Session::resume_latest(&root).map(|r| r.unwrap()).map(|r| Game::replay(r.quiz, &r.journal, r.meta.rules_version)).unwrap().scored_slide().unwrap();
        let mut edited = quiz.clone();
        edited.title = "Edited".into();
        if let quiz_core::SlideContent::Question(q) = &mut edited.slides[slide].content {
            q.text = "Edited?".into();
        }
        fs::write(&source, serde_json::to_string(&edited).unwrap()).unwrap();

        let package = quiz_file::open(&source, &cache).unwrap();
        let resumed = resume_show(&root, 60_000, std::slice::from_ref(&cache), Some(package)).unwrap();
        assert_eq!(resumed.warnings, [AppError::EditedSlideKept { slide }]);
        assert_eq!((resumed.game.quiz().title.as_str(), &resumed.game.quiz().slides[slide]), ("Edited", &quiz.slides[slide]));
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn no_window_gives_the_edited_quiz() {
        let take = Command::TakeQuiz { quiz: Box::new(Quiz::from_json(DEMO_QUIZ).unwrap()) };
        assert!(!may_give(app_windows::DIRECTOR_LABEL, &take));
        assert!(!may_give(app_windows::HOST_LABEL, &take));
    }

    #[test]
    fn a_resumed_show_says_it_is_not_saved_while_its_torn_line_could_not_be_cut_off() {
        let full = || std::io::Error::other("disk full");
        assert_eq!(resume_save_problem(None, None, false), None);
        let not_cut = resume_save_problem(None, Some(full()), true).expect("the torn line is still there");
        assert!(not_cut.is_not_saved(), "{not_cut:?}");
        assert_eq!(resume_save_problem(None, Some(full()), false), None, "cut off since");
        assert_eq!(resume_save_problem(Some(AppError::JournalBroken), Some(full()), true), Some(AppError::JournalBroken), "the refused recovery first");
    }

    #[test]
    fn a_resumed_show_that_needs_no_recovery_has_nothing_due() {
        let root = sessions_dir("no-recovery");
        run_show_and_crash(&root, vec![Command::Press { buzzer: 1, button: quiz_core::Button::Big }]);
        let resumed = resume_show(&root, 60_000, &[], None).unwrap();
        assert!(!resumed.recovery_due);
        assert_eq!(resumed.save_problem, None);
        let mut inner = Inner { game: Some(resumed.game), session: Some(resumed.session), ..Inner::new() };
        assert_eq!(recover(&mut inner, 61_000), Ok(None));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_failed_journal_write_is_kept_for_the_director_until_one_works() {
        let root = sessions_dir("not-saved");
        let mut inner = journaled_show(&root, vec![Command::Press { buzzer: 1, button: quiz_core::Button::Big }]);
        let name = |n: u16| Command::AddPlayer { buzzer: n, name: format!("Team {n}") };
        assert_eq!(inner.save_problem, None);
        inner.session.as_mut().unwrap().break_for_test();
        assert_eq!(apply_journaled(&mut inner, name(2), 2_000), Err(AppError::JournalBroken));
        assert_eq!(inner.save_problem, Some(AppError::JournalBroken));
        // A command the show refuses says nothing of the disk.
        assert_eq!(apply_journaled(&mut inner, Command::JudgeRight, 3_000), Err(AppError::NotNow));
        assert_eq!(inner.save_problem, Some(AppError::JournalBroken));
        inner.session.as_mut().unwrap().repair_for_test();
        assert!(apply_journaled(&mut inner, name(2), 4_000).is_ok());
        assert_eq!(inner.save_problem, None);

        // Another show starts with a journal that has not failed.
        inner.session.as_mut().unwrap().break_for_test();
        assert!(apply_journaled(&mut inner, name(3), 5_000).is_err());
        replace_show(&mut inner, None, None);
        assert_eq!(inner.save_problem, None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_projector_may_give_only_what_its_keys_stand_for() {
        let press = Command::Press { buzzer: 3, button: quiz_core::Button::Big };
        let keys = [
            press,
            Command::Next,
            Command::JudgeRight,
            Command::JudgeWrong,
            Command::PauseClock,
            Command::ResumeClock,
            Command::ShowLeaderboard { visible: true },
            Command::GoTo { slide: 2 },
        ];
        for command in &keys {
            assert!(may_give(app_windows::HOST_LABEL, command), "{command:?}");
        }
        let directors = [
            Command::AdjustScore { buzzer: 3, delta: 100 },
            Command::SetTeams { names: vec!["A".into()] },
            Command::GoToFinal,
            Command::StartOver,
            Command::ResetScores,
            Command::AddPlayer { buzzer: 3, name: "A".into() },
            Command::RenamePlayer { buzzer: 3, name: "A".into() },
            Command::PairTeam { buzzer: 3, name: "A".into() },
            Command::SetPlayerEnabled { buzzer: 3, enabled: false },
            Command::CloseQuestion,
            Command::RestartQuestion,
            Command::PlayVideo,
        ];
        for command in &directors {
            assert!(!may_give(app_windows::HOST_LABEL, command), "{command:?}");
        }
        for (buzzer, button) in [(11, quiz_core::Button::Big), (0, quiz_core::Button::Big), (3, quiz_core::Button::A)] {
            assert!(!may_give(app_windows::HOST_LABEL, &Command::Press { buzzer, button }), "a press no key gives: {buzzer} {button:?}");
        }
        for command in keys.iter().chain(&directors) {
            assert!(may_give(app_windows::DIRECTOR_LABEL, command), "{command:?}");
            assert!(!may_give("editor", command), "a window the app does not know: {command:?}");
        }
    }

    #[test]
    fn the_projector_goes_back_only_to_the_slide_before() {
        let mut game = Game::new(Quiz::from_json(DEMO_QUIZ).unwrap());
        let explanation = game.quiz().slides.iter().position(|slide| matches!(slide.content, quiz_core::SlideContent::Explanation { .. })).unwrap();
        assert!(!goes_back_only(Some(&game), &Command::GoTo { slide: 0 }), "no slide before the lobby");
        assert!(!goes_back_only(None, &Command::GoTo { slide: 0 }), "no show");
        game.apply(&Stamped { at_ms: 1_000, command: Command::GoTo { slide: explanation } }).unwrap();
        assert_eq!(game.previous(), Some(explanation - 1));
        assert!(goes_back_only(Some(&game), &Command::GoTo { slide: explanation - 1 }));
        for slide in [explanation + 1, game.quiz().slides.len() - 1, 0] {
            assert!(!goes_back_only(Some(&game), &Command::GoTo { slide }), "a jump to {slide}");
        }
        assert!(goes_back_only(Some(&game), &Command::Next), "judged by `may_give`");
    }

    /// For the tests of the projector's keys: the commands typed as command
    /// tags, so a tag that is not one does not compile, and the buzzers its
    /// keys may press.
    #[test]
    fn export_projector_commands() {
        let Ok(dir) = std::env::var("TS_RS_EXPORT_DIR") else { return };
        let ts = format!(
            "// Generated by `cargo test` from PROJECTOR_COMMANDS and KEY_BUZZERS in src-tauri/src/lib.rs. Do not edit this file manually.\n\n\
             import type {{ Command }} from \"./Command\";\n\n\
             /** The commands the projector window may give. */\n\
             export const PROJECTOR_COMMANDS: readonly Command[\"type\"][] = {};\n\n\
             /** The buzzers the projector's keys may press, always with the big button. */\n\
             export const KEY_BUZZERS: readonly number[] = {};\n",
            serde_json::to_string(&PROJECTOR_COMMANDS).unwrap(),
            serde_json::to_string(&KEY_BUZZERS.collect::<Vec<_>>()).unwrap(),
        );
        fs::write(Path::new(&dir).join("ProjectorCommands.ts"), ts).unwrap();
    }

    #[test]
    fn a_close_request_left_unanswered_is_forgotten_when_a_show_begins_or_ends() {
        let mut inner = Inner::new();
        let request = inner.close_request.clone();
        let now = Instant::now();
        let demo = || Game::new(Quiz::from_json(DEMO_QUIZ).unwrap());
        assert_eq!(request.answer(now), CloseAnswer::Ask);
        assert_eq!(request.answer(now), CloseAnswer::Wait);
        replace_show(&mut inner, Some(demo()), None);
        assert_eq!(request.answer(now), CloseAnswer::Ask, "a show began");
        assert_eq!(request.answer(now + CLOSE_ANSWER_WAIT), CloseAnswer::Close);
        replace_show(&mut inner, None, None);
        assert_eq!(request.answer(now + CLOSE_ANSWER_WAIT), CloseAnswer::Ask, "the show ended");
        // The show resumed after a crash begins here too (`resume_last_session`).
        replace_show(&mut inner, Some(demo()), None);
        assert_eq!(request.answer(now + CLOSE_ANSWER_WAIT), CloseAnswer::Ask, "a show resumed");
    }

    /// Notes what the buzzers are told, in order.
    struct Recording(Arc<Mutex<Vec<String>>>);

    impl BuzzerDriver for Recording {
        fn name(&self) -> &'static str {
            "recording"
        }

        fn has_lights(&self) -> bool {
            true
        }

        fn set_lights(&mut self, lights: &[(BuzzerId, Light)]) -> Result<(), buzzers::DriverError> {
            self.0.lock().unwrap().push(format!("lights {lights:?}"));
            Ok(())
        }

        fn reset_lights(&mut self, lights: &[(BuzzerId, Light)]) -> Result<(), buzzers::DriverError> {
            self.0.lock().unwrap().push(format!("lights {lights:?}, others dark"));
            Ok(())
        }

        fn set_mode(&mut self, mode: BuzzerMode) {
            self.0.lock().unwrap().push(format!("mode {mode:?}"));
        }
    }

    #[test]
    fn the_buzzers_hear_the_mode_before_the_lights() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let mut inner = Inner { driver: Box::new(Recording(told.clone())), ..Inner::new() };
        let quiz = Quiz::from_json(DEMO_QUIZ).unwrap();
        let fastest_finger = quiz
            .slides
            .iter()
            .position(|slide| matches!(&slide.content, quiz_core::SlideContent::Question(q) if q.mode == quiz_core::AnswerMode::FastestFinger))
            .unwrap();
        replace_show(&mut inner, Some(Game::new(quiz)), None);
        // Whatever another program left on them, the buzzers go dark.
        assert_eq!(*told.lock().unwrap(), ["mode Register", "lights [], others dark"]);
        let mut step = |command, at_ms| {
            told.lock().unwrap().clear();
            let effects = apply_journaled(&mut inner, command, at_ms).unwrap().unwrap();
            light_buzzers(&mut inner, &effects);
            told.lock().unwrap().clone()
        };
        assert_eq!(step(Command::Press { buzzer: 3, button: quiz_core::Button::Big }, 1_000), ["mode Register", "lights [(3, Ready)]"]);
        // A fastest-finger question starts as it is shown: the buzzers take
        // presses as buzzes, then go dark and turn ready in two changes, so
        // every buzzer's timer starts from the second.
        // The mode goes before the step is journaled too (`apply_journaled`).
        let shown = step(Command::GoTo { slide: fastest_finger }, 2_000);
        assert_eq!(shown, ["mode FastestFinger", "mode FastestFinger", "lights [(3, Off)]", "lights [(3, Ready)]"]);
        told.lock().unwrap().clear();
        replace_show(&mut inner, None, None);
        assert_eq!(*told.lock().unwrap(), ["mode Register", "lights [], others dark"], "the show ended");
    }

    #[test]
    fn the_buzzers_take_a_steps_mode_before_it_is_journaled() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let root = sessions_dir("mode-before-write");
        let quiz = Quiz::from_json(DEMO_QUIZ).unwrap();
        let fastest_finger = quiz
            .slides
            .iter()
            .position(|slide| matches!(&slide.content, quiz_core::SlideContent::Question(q) if q.mode == quiz_core::AnswerMode::FastestFinger))
            .unwrap();
        let mut inner = Inner { driver: Box::new(Recording(told.clone())), ..journaled_show(&root, vec![]) };
        // A press read while the step is written is read in the round.
        apply_journaled(&mut inner, Command::GoTo { slide: fastest_finger }, 2_000).unwrap().unwrap();
        assert_eq!(*told.lock().unwrap(), ["mode FastestFinger"]);
        // A step that keeps the mode does not tell it again.
        told.lock().unwrap().clear();
        apply_journaled(&mut inner, Command::Press { buzzer: 3, button: quiz_core::Button::Big }, 2_100).unwrap();
        assert!(told.lock().unwrap().is_empty());
        // A step out of the round that is not written leaves the buzzers in
        // the round: they hear of the step only once it is written.
        told.lock().unwrap().clear();
        inner.session.as_mut().unwrap().break_for_test();
        assert!(apply_journaled(&mut inner, Command::Next, 3_000).is_err());
        assert!(told.lock().unwrap().is_empty(), "{:?}", told.lock().unwrap());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_journal_deleted_during_the_show_keeps_the_director_saying_the_show_is_not_saved() {
        let root = sessions_dir("journal-deleted");
        let mut inner = journaled_show(&root, vec![Command::Press { buzzer: 1, button: quiz_core::Button::Big }]);
        check_journal(&mut inner);
        assert_eq!(inner.save_problem, None);
        let dir = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();
        fs::remove_file(dir.join("journal.jsonl")).unwrap();
        check_journal(&mut inner);
        assert!(matches!(&inner.save_problem, Some(AppError::ShowNotSaved { .. })), "{:?}", inner.save_problem);
        // The next step is written to the open file, which no resume reads: the warning stays.
        apply_journaled(&mut inner, Command::Press { buzzer: 2, button: quiz_core::Button::Big }, 5_000).unwrap().unwrap();
        assert!(matches!(&inner.save_problem, Some(AppError::ShowNotSaved { .. })), "{:?}", inner.save_problem);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_step_into_a_round_that_is_not_written_puts_the_mode_back() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let root = sessions_dir("enter-round-not-written");
        let quiz = Quiz::from_json(DEMO_QUIZ).unwrap();
        let fastest_finger = quiz
            .slides
            .iter()
            .position(|slide| matches!(&slide.content, quiz_core::SlideContent::Question(q) if q.mode == quiz_core::AnswerMode::FastestFinger))
            .unwrap();
        let mut inner = Inner { driver: Box::new(Recording(told.clone())), ..journaled_show(&root, vec![]) };
        inner.session.as_mut().unwrap().break_for_test();
        assert!(apply_journaled(&mut inner, Command::GoTo { slide: fastest_finger }, 2_000).is_err());
        assert_eq!(*told.lock().unwrap(), ["mode FastestFinger", "mode Register"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_a_step_into_a_round_or_into_answers_gives_the_buzzers_its_mode_before_it_is_written() {
        use BuzzerMode::*;
        let early: Vec<(BuzzerMode, BuzzerMode)> = [Off, Register, Answers, FastestFinger, Buzzed, Results]
            .into_iter()
            .flat_map(|before| [Off, Register, Answers, FastestFinger, Buzzed, Results].map(|next| (before, next)))
            .filter(|&(before, next)| takes_mode_before_write(before, next))
            .collect();
        let expected = [
            (Off, Answers),
            (Off, FastestFinger),
            (Off, Buzzed),
            (Register, Answers),
            (Register, FastestFinger),
            (Register, Buzzed),
            (Answers, FastestFinger),
            (Answers, Buzzed),
            (FastestFinger, Answers),
            (Buzzed, Answers),
            (Results, Answers),
            (Results, FastestFinger),
            (Results, Buzzed),
        ];
        assert_eq!(early, expected);
    }

    #[test]
    fn a_step_out_of_a_round_that_is_not_written_leaves_the_round_running() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let root = sessions_dir("leave-round-not-written");
        let quiz = Quiz::from_json(DEMO_QUIZ).unwrap();
        let fastest_finger = quiz
            .slides
            .iter()
            .position(|slide| matches!(&slide.content, quiz_core::SlideContent::Question(q) if q.mode == quiz_core::AnswerMode::FastestFinger))
            .unwrap();
        let big = |buzzer| Command::Press { buzzer, button: quiz_core::Button::Big };
        let commands = vec![big(1), big(2), big(3), Command::GoTo { slide: fastest_finger }, big(3)];
        let mut inner = Inner { driver: Box::new(Recording(told.clone())), ..journaled_show(&root, commands) };
        assert_eq!(inner.game.as_ref().unwrap().buzzer_mode(), BuzzerMode::Buzzed, "team 3's buzz is judged");
        // The journal refuses the quizmaster's Right and End question. The
        // receiver would take leaving the round and coming back as a new
        // round, and drop every later buzz as pressed before it.
        inner.session.as_mut().unwrap().break_for_test();
        assert!(apply_journaled(&mut inner, Command::JudgeRight, 6_000).is_err());
        assert!(apply_journaled(&mut inner, Command::CloseQuestion, 6_100).is_err());
        assert!(told.lock().unwrap().is_empty(), "the round runs on: {:?}", told.lock().unwrap());
        // The next write works: Wrong goes on with the round, and another team buzzes in.
        inner.session.as_mut().unwrap().repair_for_test();
        let effects = apply_journaled(&mut inner, Command::JudgeWrong, 7_000).unwrap().unwrap();
        light_buzzers(&mut inner, &effects);
        assert!(told.lock().unwrap().iter().all(|told| !told.starts_with("mode") || told == "mode FastestFinger"), "{:?}", told.lock().unwrap());
        assert!(apply_journaled(&mut inner, big(2), 7_500).unwrap().is_some(), "team 2's buzz plays");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn what_was_given_before_a_show_began_does_not_reach_it() {
        let mut inner = Inner::new();
        let given = now_ms();
        std::thread::sleep(std::time::Duration::from_millis(5));
        replace_show(&mut inner, Some(Game::new(Quiz::from_json(DEMO_QUIZ).unwrap())), None);
        assert!(inner.before_show(given));
        assert!(!inner.before_show(now_ms()));
    }

    #[test]
    fn a_resumed_show_warns_of_missing_media_and_of_other_rules_both() {
        let mut quiz = Quiz::from_json(DEMO_QUIZ).unwrap();
        let question = quiz.slides.iter_mut().find(|slide| matches!(slide.content, quiz_core::SlideContent::Question(_))).unwrap();
        question.picture = Some("media/gone.png".into());
        let empty = std::env::temp_dir().join(format!("resume-warnings-{}", std::process::id()));
        std::fs::create_dir_all(&empty).unwrap();
        let warnings = resume_warnings(&quiz, Some(&empty), None, true);
        assert!(matches!(warnings[..], [AppError::QuizInvalid { .. }, AppError::RulesChanged]), "{warnings:?}");
        assert_eq!(resume_warnings(&quiz, None, None, false), []);
        let warnings = resume_warnings(&quiz, None, Some(&empty), false);
        assert!(matches!(warnings[..], [AppError::MediaFolderRefused { .. }]), "{warnings:?}");
        std::fs::remove_dir_all(&empty).unwrap();
    }
}
