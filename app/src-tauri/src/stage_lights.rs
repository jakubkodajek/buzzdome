//! The stage lights and the show's messages to outside programs (`lights`
//! crate, spec section 12): the venue's setup kept in `lights.json`, and
//! what the show tells the lights thread. The show never waits for the
//! lights: it only queues what happened, and nothing of the lights is
//! journaled, as they follow the show's state (`Game::stage`). The
//! quizmaster's blackout and held look are kept in `lights-live.json`, so
//! they stand again after a restart or a crash, and so is the look the
//! show's stage last showed, so that a show resumed after a crash, or
//! after the quizmaster ended it, in a stage that keeps the look before
//! shows that look again.

use crate::app_file::{AppFile, SettingsLost};
use crate::app_log;
use crate::error::{AppError, CmdResult};
use crate::{now_ms, off_ui};
use lights::dmx::FoundOutput;
use lights::setup::SetupError;
use lights::{Control, Held, Lights, LightsSetup, LightsStatus, LookId, ShowMoment, StageLooks, Universe};
use quiz_core::{Cue, Effect, Game, Phase, QuestionStep, Stage};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use ts_rs::TS;

/// Where the setup is kept, in the app's data folder.
pub const LIGHTS_FILE: &str = "lights.json";
/// Where the blackout and the held look are kept (`Live`), in the app's data folder.
pub const LIVE_FILE: &str = "lights-live.json";
/// The longest the app waits, as it ends, for the lights to let go of their
/// output (`release`): a few frames at the slowest output's rate.
const RELEASE_WAIT: std::time::Duration = std::time::Duration::from_millis(200);
/// Tells the Director the lights' status (`LightsStatus`).
const STATUS_EVENT: &str = "lights-status";

/// What the quizmaster set on the lights by hand, whatever the show does:
/// a deliberate choice for the room that a restart must not undo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Live {
    #[serde(default)]
    blackout: bool,
    #[serde(default)]
    hold: Option<LookId>,
    /// The look the show's stage shows (`Desk::stage_look`), or showed
    /// last once the show ended, for its resume after a crash or an end;
    /// none from a new show's beginning until its first moment.
    #[serde(default)]
    stage_look: Option<LookId>,
}

impl Live {
    /// Lets go of a held or kept look that `setup` lacks, as the lights do
    /// (`Desk::set_setup`): look ids are reused, so a deleted look's id
    /// may later name another one. Whether it let go.
    fn fit(&mut self, setup: &LightsSetup) -> bool {
        let gone = |look: &mut Option<LookId>| look.take_if(|id| setup.look(*id).is_none()).is_some();
        let hold = gone(&mut self.hold);
        let stage_look = gone(&mut self.stage_look);
        hold || stage_look
    }

    /// Changes it by `change`, keeping only looks `setup` has (`fit`).
    fn change(&mut self, change: impl FnOnce(&mut Live), setup: &LightsSetup) {
        change(self);
        self.fit(setup);
    }

    /// Lets go of a held or kept look `setup` lacks (`fit`) and keeps that
    /// in `file`; one that cannot be written is noted only, as the next
    /// start lets go of the look again.
    fn fit_and_keep(&mut self, setup: &LightsSetup, file: &AppFile) {
        if self.fit(setup) {
            if let Err(e) = file.store(&*self) {
                app_log::note(&format!("a held look that is gone is still kept: {e}"));
            }
        }
    }
}

/// The live state and its file, shared with the thread that keeps the
/// stage's look (`keep_stage_looks`).
struct LiveKept {
    /// The blackout, the held look and the stage's look as kept; held
    /// while one changes, from the lights to the file, so the file ends
    /// with the last.
    live: Mutex<Live>,
    /// The live state as read from the file, while the setup kept at start
    /// is refused and the default stands in for it: what the file keeps,
    /// with only the stage's look changed, so a held look the default
    /// lacks stays for the quizmaster's own setup. None once a setup is
    /// kept or the quizmaster changes the live state. Taken under `live`.
    as_read: Mutex<Option<Live>>,
    file: AppFile,
}

impl LiveKept {
    /// A setup is kept: lets go of a held or kept look `setup` lacks
    /// (`Live::fit`) and keeps the live state in the file, also when the
    /// file still held what it was read as for a refused setup
    /// (`as_read`), so it agrees with the lights; one that cannot be
    /// written is noted only, as in `Live::fit_and_keep`.
    fn setup_kept(&self, setup: &LightsSetup) {
        let mut live = self.live.lock().unwrap();
        let as_read = self.as_read.lock().unwrap().take();
        if live.fit(setup) || as_read.is_some() {
            if let Err(e) = self.file.store(&*live) {
                app_log::note(&format!("a held look that is gone is still kept: {e}"));
            }
        }
    }
}

/// Reads the blackout, the held look and the stage's look kept at
/// `live_path`, fitted to `setup` (`Live::fit`). Not kept against a default
/// that stands in for a `refused` setup: the file stays as the
/// quizmaster's own setup left it.
fn read_live(live_path: PathBuf, setup: &LightsSetup, refused: bool) -> LiveKept {
    let (file, mut live) = AppFile::load::<Live>(live_path);
    if let Some(lost) = file.lost() {
        app_log::note(&format!("lights blackout and hold not read: {} (kept as {:?})", lost.detail, lost.kept_as));
    }
    let as_read = refused.then_some(live);
    if refused {
        live.fit(setup);
    } else {
        live.fit_and_keep(setup, &file);
    }
    LiveKept { live: Mutex::new(live), as_read: Mutex::new(as_read), file }
}

/// What the lights were last told of the show.
struct Told {
    moment: ShowMoment,
    /// The looks of the stages, as the lights have them.
    looks: StageLooks,
    /// The look of the show's stage, by the lights' own rule
    /// (`StageLooks`), as the desk has it.
    stage_look: Option<LookId>,
    /// The stage's look kept by a show the app stopped in, or the last
    /// one of a show that ended, for that show's resume (`show_begins`);
    /// taken by the first moment of the show, dropped by a new show.
    resume: Option<LookId>,
    /// Whether the last moment told was one of a journaled show. A show
    /// without a journal, Studio's test run, follows the stage but neither
    /// takes nor keeps the look kept for a resume.
    running: bool,
    /// The stage's look last handed to the file.
    kept: Option<LookId>,
    /// Hands the stage's look to the thread that keeps it.
    keep: Sender<Option<LookId>>,
}

impl Told {
    /// A show begins: `resumed` after the app stopped or the show ended,
    /// so its stage shows the look kept from it; a new show lets go of
    /// that look, also in the file.
    fn show_begins(&mut self, resumed: bool) {
        if !resumed {
            self.resume = None;
            self.keep(None);
        }
    }

    /// What to tell the lights of the show's `moment`, with a journaled
    /// show `running` or not (none, or a test run): the stage, a resume's
    /// kept look, and the events. Hands the stage's look to be kept while
    /// a journaled show runs; once it ends, its last look stays kept, and
    /// is the one a resume of it shows, so a stage that keeps the look
    /// before never shows the no-show look while a show runs.
    fn follow(&mut self, running: bool, moment: ShowMoment) -> Vec<Control> {
        let resume = if running { self.resume.take() } else { None };
        if !running && self.running {
            self.resume = self.stage_look;
        }
        self.running = running;
        if moment == self.moment && resume.is_none() {
            return Vec::new();
        }
        let mut controls = Vec::new();
        if let Some(kept) = resume {
            controls.push(Control::Resume { stage: moment.stage, kept: Some(kept) });
            self.stage_look = self.looks.resumed(moment.stage, Some(kept), self.stage_look);
        } else if moment.stage != self.moment.stage {
            controls.push(Control::Stage(moment.stage));
            self.stage_look = self.looks.look(moment.stage, self.stage_look);
        }
        controls.extend(moment.signals_since(&self.moment).into_iter().map(Control::Signal));
        self.moment = moment;
        if running {
            let look = self.stage_look;
            self.keep(look);
        }
        controls
    }

    /// Takes a new setup's looks for the stages, as the desk does
    /// (`Desk::set_setup`); hands the stage's look to be kept only while a
    /// journaled show runs, so a test run's look never replaces the one
    /// kept for a resume.
    fn setup(&mut self, setup: &LightsSetup) {
        self.looks = StageLooks::new(setup);
        self.stage_look = self.looks.look(self.moment.stage, self.stage_look);
        self.resume = self.looks.known(self.resume);
        // As `Live::fit` lets go of it in the file.
        self.kept = self.looks.known(self.kept);
        if self.running {
            let look = self.stage_look;
            self.keep(look);
        }
    }

    /// Hands `look` to the thread that keeps it, when it changed.
    fn keep(&mut self, look: Option<LookId>) {
        if look != self.kept {
            self.kept = look;
            let _ = self.keep.send(look);
        }
    }
}

/// Keeps the stage's look each time it changes, off the show thread: the
/// show never waits for a disk. Only the last of looks that came at once
/// is written; one that cannot be written is noted only. While the setup
/// is refused, the file keeps the rest as it was read (`LiveKept::as_read`).
fn keep_stage_looks(kept: Arc<LiveKept>, looks: Receiver<Option<LookId>>) {
    while let Ok(mut look) = looks.recv() {
        while let Ok(later) = looks.try_recv() {
            look = later;
        }
        let mut live = kept.live.lock().unwrap();
        if live.stage_look != look {
            live.stage_look = look;
            let mut as_read = kept.as_read.lock().unwrap();
            let stored = match as_read.as_mut() {
                Some(copy) => {
                    copy.stage_look = look;
                    *copy
                }
                None => *live,
            };
            if let Err(e) = kept.file.store(&stored) {
                app_log::note(&format!("the stage's look not kept: {e}"));
            }
        }
    }
}

pub struct StageLights {
    lights: Lights,
    file: AppFile,
    /// Held while a change is kept, from the file to the lights, so the
    /// last setup kept is the one the lights take, and while the blackout
    /// or held look changes (`set_live`), so a hold is checked against the
    /// setup the lights have. Taken off the windows' thread only
    /// (`lights_store`, `lights_hold`, `lights_blackout`); `setup`,
    /// `refused`, the live state and `told` are taken under it, in that order.
    storing: Mutex<()>,
    /// The setup as kept.
    setup: Mutex<LightsSetup>,
    /// Why the setup kept at start was not used: it did not pass its
    /// checks; and where it was copied. Cleared once a setup is kept.
    refused: Mutex<Option<Refused>>,
    /// What the lights were last told of the show. A leaf lock: taken
    /// under the show state and under `storing`, and nothing is taken under it.
    told: Mutex<Told>,
    live: Arc<LiveKept>,
}

impl StageLights {
    /// Starts the lights thread with the setup kept at `path`. One that
    /// cannot be read is kept aside, and one that does not pass its checks
    /// (edited by hand) is not used; the lights start with the default.
    /// The blackout and the held look kept at `live_path` stand again.
    pub fn start(app: &AppHandle, path: PathBuf, live_path: PathBuf) -> StageLights {
        let (file, setup, refused) = read_setup(path);
        let notify = {
            let app = app.clone();
            move |status: &LightsStatus| {
                let _ = app.emit(STATUS_EVENT, status);
            }
        };
        // Read before the lights start, so their first frame already
        // keeps the blackout and the held look.
        let kept = read_live(live_path, &setup, refused.is_some());
        let live = *kept.live.lock().unwrap();
        let held = Held { hold: live.hold, blackout: live.blackout };
        let lights = Lights::start(setup.clone(), held, now_ms, lights::engine::Openers::default(), notify);
        let looks = StageLooks::new(&setup);
        let (keep, to_keep) = mpsc::channel();
        let told = Told {
            moment: ShowMoment::NO_SHOW,
            stage_look: looks.look(Stage::NoShow, None),
            looks,
            resume: live.stage_look,
            running: false,
            kept: live.stage_look,
            keep,
        };
        let live = Arc::new(kept);
        std::thread::Builder::new()
            .name("lights-live".into())
            .spawn({
                let live = live.clone();
                move || keep_stage_looks(live, to_keep)
            })
            .expect("spawn lights-live thread");
        StageLights { lights, file, storing: Mutex::new(()), setup: Mutex::new(setup), refused: Mutex::new(refused), told: Mutex::new(told), live }
    }

    /// Changes the blackout or the held look by `change`: the lights take
    /// it at once, then it is kept for the next start. A held look the
    /// setup kept lacks is let go of, as the lights do (`Desk::hold`), so
    /// the file and the lights agree. Under `storing`, so the setup cannot
    /// change in between.
    fn set_live(&self, change: impl FnOnce(&mut Live)) -> CmdResult<()> {
        let _storing = self.storing.lock().unwrap();
        let setup = self.setup.lock().unwrap();
        let mut live = self.live.live.lock().unwrap();
        live.change(change, &setup);
        drop(setup);
        self.lights.send(Control::Hold(live.hold));
        self.lights.send(Control::Blackout(live.blackout));
        // The quizmaster's own change: the file keeps the live state as the lights have it.
        *self.live.as_read.lock().unwrap() = None;
        self.live.file.store(&*live)
    }

    /// A show begins: `resumed` after the app stopped, so its stage shows
    /// the look kept from it; a new show leaves that look be.
    fn show_begins(&self, resumed: bool) {
        self.told.lock().unwrap().show_begins(resumed);
    }

    /// Tells the lights where the show is now: its stage, slide and buzz;
    /// hands the stage's look to be kept while a `journaled` show runs.
    fn follow(&self, game: Option<&Game>, journaled: bool, now: u64) {
        let moment = game.map_or(ShowMoment::NO_SHOW, |game| moment(game, now));
        for control in self.told.lock().unwrap().follow(game.is_some() && journaled, moment) {
            self.lights.send(control);
        }
    }

    /// Takes a new setup's looks for the stages, as the desk does (`Desk::set_setup`).
    fn told_setup(&self, setup: &LightsSetup) {
        self.told.lock().unwrap().setup(setup);
    }

    /// Refuses `setup` as a change from the setup kept
    /// (`LightsSetup::check_change`).
    fn check_change(&self, setup: &LightsSetup) -> CmdResult<()> {
        setup.check_change(&self.setup.lock().unwrap()).map_err(|refused| AppError::LightsRefused { refused })
    }

    fn cue(&self, cue: Cue) {
        self.lights.send(Control::Cue(cue));
        self.lights.send(Control::Signal(lights::Signal::Cue { cue }));
    }
}

/// A kept setup that did not pass its checks, so the default stands in for it.
#[derive(Debug, Clone)]
struct Refused {
    why: SetupError,
    /// Where it was copied (`AppFile::copy_aside`); none when it could not be.
    kept_as: Option<String>,
}

/// Reads the setup kept at `path`: one that cannot be read is kept aside
/// (`AppFile::load`), and one that does not pass its checks (edited by
/// hand, or by another version) is copied aside (`AppFile::copy_aside`),
/// so the next change kept does not lose it, and is not used: the
/// default stands in for it. Gives why it was refused and where it went.
fn read_setup(path: PathBuf) -> (AppFile, LightsSetup, Option<Refused>) {
    let (file, kept) = AppFile::load::<LightsSetup>(path);
    if let Some(lost) = file.lost() {
        app_log::note(&format!("lights setup not read: {} (kept as {:?})", lost.detail, lost.kept_as));
    }
    match kept.check() {
        Ok(()) => (file, kept, None),
        Err(why) => {
            let kept_as = file.copy_aside().map(|aside| aside.display().to_string());
            app_log::note(&format!("lights setup refused: {why} (copied to {kept_as:?})"));
            (file, LightsSetup::default(), Some(Refused { why, kept_as }))
        }
    }
}

/// The show's moment as the lights follow it.
fn moment(game: &Game, now: u64) -> ShowMoment {
    let slide = (!game.before_slides()).then(|| u32::try_from(game.slide_index() + 1).unwrap_or(u32::MAX));
    let buzzer = match game.phase() {
        Phase::Question(QuestionStep::Buzzed { buzzer, .. }) => Some(*buzzer),
        _ => None,
    };
    ShowMoment { stage: game.stage(now), slide, buzzer }
}

/// Tells the lights a show change's cues, then where the show is now, of
/// a `journaled` show or a test run. Runs with every change and every tick
/// of the show thread, so a stage that time changes (the last seconds) is
/// followed too.
pub fn follow(app: &AppHandle, game: Option<&Game>, journaled: bool, effects: &[Effect], now: u64) {
    let Some(lights) = app.try_state::<StageLights>() else { return };
    for effect in effects {
        if let Effect::Sound { cue } = effect {
            lights.cue(*cue);
        }
    }
    lights.follow(game, journaled, now);
}

/// Tells the lights a journaled show begins, `resumed` after the app
/// stopped or new; before its first `follow`. Not for a test run, which
/// leaves the look kept for a resume be.
pub fn show_begins(app: &AppHandle, resumed: bool) {
    if let Some(lights) = app.try_state::<StageLights>() {
        lights.show_begins(resumed);
    }
}

/// Lets go of the lights' output as the app ends: it quits, or installs an
/// update, which ends it. Each output does what it asks for at its release
/// (a SoundSwitch interface goes dark; the others hold their last frame),
/// as `docs/design.md` 7.5 has it on close. Waits for that at most
/// `RELEASE_WAIT`, so a stuck interface does not keep the app from ending.
pub fn release(app: &AppHandle) {
    if let Some(lights) = app.try_state::<StageLights>() {
        if !lights.lights.release(RELEASE_WAIT) {
            app_log::note("the stage lights were not let go of in time");
        }
    }
}

/// Opens the lights' output again after `release`, when the app did not end
/// after all: an update that did not install.
pub fn reopen(app: &AppHandle) {
    if let Some(lights) = app.try_state::<StageLights>() {
        lights.lights.reopen();
    }
}

/// The lights as the Director's Lights tab shows them.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LightsInfo {
    pub setup: LightsSetup,
    pub status: LightsStatus,
    /// Why the kept setup could not be read, if so.
    pub settings_error: Option<SettingsLost>,
    /// Why the kept setup was not used, if so.
    pub refused: Option<SetupError>,
    /// Where that setup was copied, so the quizmaster can find it; none
    /// when it was used or could not be copied (the next change kept
    /// writes over it).
    pub refused_kept_as: Option<String>,
}

/// The interfaces and MIDI outputs on this computer.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LightsDevices {
    pub outputs: Vec<FoundOutput>,
    pub midi_ports: Vec<String>,
}

#[tauri::command]
pub fn lights_info(state: State<StageLights>) -> LightsInfo {
    let refused = state.refused.lock().unwrap().clone();
    LightsInfo {
        setup: state.setup.lock().unwrap().clone(),
        status: state.lights.status(),
        settings_error: state.file.lost().cloned(),
        refused_kept_as: refused.as_ref().and_then(|refused| refused.kept_as.clone()),
        refused: refused.map(|refused| refused.why),
    }
}

/// Checks `setup`, also as a change from the one kept
/// (`LightsSetup::check_change`), keeps it, then gives it to the lights;
/// a held look it lacks is let go of (`Live::fit`).
/// Off the windows' thread (`off_ui`): a disk that does not answer freezes
/// no window.
#[tauri::command]
pub async fn lights_store(app: AppHandle, setup: LightsSetup) -> CmdResult<()> {
    setup.check().map_err(|refused| AppError::LightsRefused { refused })?;
    off_ui(move || {
        let state = app.state::<StageLights>();
        let _storing = state.storing.lock().unwrap();
        state.check_change(&setup)?;
        state.file.store(&setup)?;
        *state.setup.lock().unwrap() = setup.clone();
        *state.refused.lock().unwrap() = None;
        state.live.setup_kept(&setup);
        state.told_setup(&setup);
        state.lights.send(Control::Setup(setup));
        Ok(())
    })
    .await
}

/// Whether `lights_store` would refuse `setup` as a change from the setup
/// kept (`LightsSetup::check_change`), keeping nothing: the Director asks
/// before it offers to remove a fixture. The setup's other checks are the
/// store's, so a refused host does not stop a removal.
#[tauri::command]
pub fn lights_check_change(state: State<StageLights>, setup: LightsSetup) -> CmdResult<()> {
    state.check_change(&setup)
}

/// Lists the interfaces and MIDI outputs; asking the system can take a while.
#[tauri::command]
pub async fn lights_devices() -> CmdResult<LightsDevices> {
    off_ui(|| Ok(LightsDevices { outputs: lights::dmx::find(), midi_ports: lights::signals::midi_ports() })).await
}

/// Holds `look` whatever the show does, or lets go with none; kept for the
/// next start. Off the windows' thread (`off_ui`), as it writes a file.
#[tauri::command]
pub async fn lights_hold(app: AppHandle, look: Option<LookId>) -> CmdResult<()> {
    off_ui(move || app.state::<StageLights>().set_live(|live| live.hold = look)).await
}

/// Blacks the stage out, or lights it again; kept for the next start.
#[tauri::command]
pub async fn lights_blackout(app: AppHandle, on: bool) -> CmdResult<()> {
    off_ui(move || app.state::<StageLights>().set_live(|live| live.blackout = on)).await
}

/// The channels the lights show now, for the Director's preview.
#[tauri::command]
pub fn lights_universe(state: State<StageLights>) -> Vec<u8> {
    let universe: Universe = state.lights.universe();
    universe.slots().to_vec()
}

/// Where the setup is kept.
pub fn lights_path(app: &AppHandle) -> CmdResult<PathBuf> {
    crate::app_data(app, LIGHTS_FILE)
}

/// Where the blackout and the held look are kept.
pub fn live_path(app: &AppHandle) -> CmdResult<PathBuf> {
    crate::app_data(app, LIVE_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quiz_core::{Button, Command, Quiz, Stage, Stamped};

    #[test]
    fn the_blackout_and_held_look_read_back_and_default_to_none() {
        let live = Live { blackout: true, hold: Some(2), stage_look: Some(3) };
        assert_eq!(serde_json::from_str::<Live>(&serde_json::to_string(&live).unwrap()).unwrap(), live);
        assert_eq!(serde_json::from_str::<Live>("{}").unwrap(), Live::default());
        assert_eq!(Live::default(), Live { blackout: false, hold: None, stage_look: None });
        // A file from before the stage's look was kept.
        assert_eq!(serde_json::from_str::<Live>(r#"{"blackout":true,"hold":4}"#).unwrap(), Live { blackout: true, hold: Some(4), stage_look: None });
    }

    #[test]
    fn a_hold_of_a_look_not_yet_stored_is_not_kept_and_does_not_come_back_after_a_restart() {
        let before = LightsSetup::default();
        let mut with_new = before.clone();
        let mut new_look = with_new.looks[0].clone();
        new_look.id = 13;
        with_new.looks.push(new_look);
        let path = std::env::temp_dir().join(format!("lights-live-unknown-hold-{}.json", std::process::id()));
        let (file, mut live) = AppFile::load::<Live>(path.clone());
        // The Hold button of look 13, before the Lights tab stored it.
        live.change(|live| live.hold = Some(13), &before);
        assert_eq!(live.hold, None, "the lights refuse it (`Desk::hold`), so the file does not keep it");
        file.store(&live).unwrap();
        // The look is stored, then the app restarts.
        live.fit_and_keep(&with_new, &file);
        let (_, mut kept) = AppFile::load::<Live>(path.clone());
        kept.fit(&with_new);
        assert_eq!(kept.hold, None);
        // A look the setup has is held.
        live.change(|live| live.hold = Some(13), &with_new);
        assert_eq!(live.hold, Some(13));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_refused_setup_is_copied_aside_before_a_change_overwrites_it() {
        let dir = std::env::temp_dir().join(format!("lights-refused-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(LIGHTS_FILE);
        // The quizmaster's setup with a value out of range, as a hand edit leaves it.
        let mut setup = serde_json::to_value(LightsSetup::default()).unwrap();
        setup["master"] = serde_json::json!(101);
        setup["looks"][0]["name"] = serde_json::json!("My own look");
        let original = serde_json::to_string_pretty(&setup).unwrap();
        std::fs::write(&path, &original).unwrap();
        let (file, used, refused) = read_setup(path.clone());
        assert_eq!(used, LightsSetup::default());
        let aside = dir.join("lights.json.refused");
        // The Lights tab says where it went.
        assert_eq!(refused.and_then(|refused| refused.kept_as), Some(aside.display().to_string()));
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), original);
        // A second start keeps the one copy.
        let (_, _, again) = read_setup(path.clone());
        assert!(again.is_some());
        assert!(!dir.join("lights.json.refused-2").exists());
        // The next change kept leaves the copy.
        file.store(&used).unwrap();
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), original);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_kept_stage_look_the_setup_lacks_is_dropped() {
        let mut setup = LightsSetup::default();
        let (first, second) = (setup.looks[0].id, setup.looks[1].id);
        let mut live = Live { blackout: false, hold: Some(second), stage_look: Some(first) };
        assert!(!live.fit(&setup));
        setup.looks.remove(0);
        assert!(live.fit(&setup));
        assert_eq!(live, Live { blackout: false, hold: Some(second), stage_look: None });
    }

    #[test]
    fn the_stage_look_is_kept_off_the_show_thread_and_only_the_last_of_a_burst() {
        let path = std::env::temp_dir().join(format!("lights-live-kept-{}.json", std::process::id()));
        let (file, live) = AppFile::load::<Live>(path.clone());
        let kept = Arc::new(LiveKept { live: Mutex::new(Live { hold: Some(5), ..live }), as_read: Mutex::new(None), file });
        let (keep, looks) = mpsc::channel();
        let mut told = Told { moment: ShowMoment::NO_SHOW, looks: StageLooks::default(), stage_look: None, resume: None, running: false, kept: None, keep };
        told.keep(Some(2));
        told.keep(Some(2));
        told.keep(Some(3));
        drop(told);
        // The thread ends once the sender is gone; here it runs on the test's.
        keep_stage_looks(kept.clone(), looks);
        assert_eq!(AppFile::load::<Live>(path.clone()).1, Live { blackout: false, hold: Some(5), stage_look: Some(3) });
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn with_a_refused_setup_the_stage_look_is_kept_without_letting_go_of_the_held_look() {
        let path = std::env::temp_dir().join(format!("lights-live-refused-{}.json", std::process::id()));
        // The quizmaster held look 20 of the own setup, which is refused at
        // this start, so the default, which lacks it, stands in.
        std::fs::write(&path, r#"{"blackout":true,"hold":20,"stageLook":21}"#).unwrap();
        let kept = Arc::new(read_live(path.clone(), &LightsSetup::default(), true));
        assert_eq!(*kept.live.lock().unwrap(), Live { blackout: true, hold: None, stage_look: None }, "the lights let go of it");
        let (keep, looks) = mpsc::channel();
        // The show's first moment.
        keep.send(Some(2)).unwrap();
        drop(keep);
        keep_stage_looks(kept.clone(), looks);
        let (_, file) = AppFile::load::<Live>(path.clone());
        assert_eq!(file, Live { blackout: true, hold: Some(20), stage_look: Some(2) }, "the file keeps the quizmaster's hold");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_setup_stored_after_a_refused_one_keeps_the_live_state_the_lights_have() {
        let path = std::env::temp_dir().join(format!("lights-live-refused-store-{}.json", std::process::id()));
        // The quizmaster held look 20 of the own setup, which is refused at
        // this start, so the default, which lacks it, stands in.
        std::fs::write(&path, r#"{"blackout":false,"hold":20}"#).unwrap();
        let kept = read_live(path.clone(), &LightsSetup::default(), true);
        assert_eq!(kept.live.lock().unwrap().hold, None, "the lights let go of it");
        // The Lights tab stores a setup that has a look 20 again (look ids are reused).
        let mut stored = LightsSetup::default();
        let mut look = stored.looks[0].clone();
        look.id = 20;
        stored.looks.push(look);
        kept.setup_kept(&stored);
        assert_eq!(*kept.as_read.lock().unwrap(), None);
        // The next start holds what the lights held: nothing.
        let next = read_live(path.clone(), &stored, false);
        assert_eq!(next.live.lock().unwrap().hold, None, "the Director showed no hold, so the next start holds none");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn an_ended_show_resumed_in_a_stage_that_keeps_the_look_before_shows_its_last_look() {
        let mut setup = LightsSetup::default();
        // The explanation keeps the look before; the question's is 2, no show's 12.
        setup.stages.remove(&Stage::Explanation);
        let (keep, kept) = mpsc::channel();
        let looks = StageLooks::new(&setup);
        let mut told = Told { moment: ShowMoment::NO_SHOW, stage_look: looks.look(Stage::NoShow, None), looks, resume: None, running: false, kept: None, keep };
        let question = ShowMoment { stage: Stage::QuestionReady, slide: Some(1), buzzer: None };
        let explanation = ShowMoment { stage: Stage::Explanation, slide: Some(2), buzzer: None };
        told.show_begins(false);
        told.follow(true, question);
        told.follow(true, explanation);
        assert_eq!(told.stage_look, Some(2));
        // End show: the lights show no show's look, and the show's last stays kept.
        told.follow(false, ShowMoment::NO_SHOW);
        assert_eq!(told.stage_look, Some(12));
        assert_eq!(kept.try_iter().last(), Some(Some(2)), "the file keeps the ended show's look for a restart");
        // Resume in the same run.
        told.show_begins(true);
        let controls = told.follow(true, explanation);
        assert!(
            matches!(controls.first(), Some(Control::Resume { stage: Stage::Explanation, kept: Some(2) })),
            "{controls:?}"
        );
        assert_eq!(told.stage_look, Some(2), "never the no-show look while a show runs");
        // Ended again, then the app restarts: the look comes from the file.
        told.follow(false, ShowMoment::NO_SHOW);
        let looks = StageLooks::new(&setup);
        let (keep, _kept) = mpsc::channel();
        let file_look = Some(2);
        let mut restarted = Told { moment: ShowMoment::NO_SHOW, stage_look: looks.look(Stage::NoShow, None), looks, resume: file_look, running: false, kept: file_look, keep };
        restarted.show_begins(true);
        assert!(matches!(restarted.follow(true, explanation).first(), Some(Control::Resume { kept: Some(2), .. })));
        assert_eq!(restarted.stage_look, Some(2));
        // A new show lets go of the ended show's look, also in the file.
        told.show_begins(false);
        assert_eq!(told.resume, None);
        assert_eq!(kept.try_iter().last(), Some(None));
        let controls = told.follow(true, question);
        assert!(matches!(controls.first(), Some(Control::Stage(Stage::QuestionReady))), "{controls:?}");
        assert_eq!(kept.try_iter().last(), Some(Some(2)));
    }

    #[test]
    fn a_test_run_from_the_editor_neither_drops_nor_takes_the_look_kept_for_a_resume() {
        let mut setup = LightsSetup::default();
        // The explanation keeps the look before; the question's is 2, no show's 12.
        setup.stages.remove(&Stage::Explanation);
        let looks = StageLooks::new(&setup);
        let (keep, kept) = mpsc::channel();
        // The app restarted after a crash in a question's explanation: the file kept look 7.
        let file_look = Some(7);
        let mut told = Told { moment: ShowMoment::NO_SHOW, stage_look: looks.look(Stage::NoShow, None), looks, resume: file_look, running: false, kept: file_look, keep };
        let question = ShowMoment { stage: Stage::QuestionReady, slide: Some(1), buzzer: None };
        let explanation = ShowMoment { stage: Stage::Explanation, slide: Some(2), buzzer: None };
        // Studio's test run: a show without a journal, so not `running`, and no `show_begins`.
        assert!(matches!(told.follow(false, question).first(), Some(Control::Stage(Stage::QuestionReady))));
        told.follow(false, explanation);
        assert_eq!(told.stage_look, Some(2), "the test run's own looks are shown");
        told.follow(false, ShowMoment::NO_SHOW);
        assert_eq!(told.resume, file_look, "the crashed show's look stays the one to resume");
        assert_eq!(kept.try_iter().last(), None, "the file keeps the crashed show's look");
        // The real show is resumed.
        told.show_begins(true);
        let controls = told.follow(true, explanation);
        assert!(matches!(controls.first(), Some(Control::Resume { stage: Stage::Explanation, kept: Some(7) })), "{controls:?}");
        assert_eq!(told.stage_look, Some(7));
    }

    #[test]
    fn a_setup_stored_during_a_test_run_keeps_the_look_kept_for_a_resume() {
        let mut setup = LightsSetup::default();
        // The explanation keeps the look before; the question's is 2.
        setup.stages.remove(&Stage::Explanation);
        let looks = StageLooks::new(&setup);
        let (keep, kept) = mpsc::channel();
        // A stopped show waits for Resume; the file kept its look 5.
        let file_look = Some(5);
        let mut told = Told { moment: ShowMoment::NO_SHOW, stage_look: looks.look(Stage::NoShow, None), looks, resume: file_look, running: false, kept: file_look, keep };
        // Studio's test run is at a question when the Lights tab stores a setup.
        told.follow(false, ShowMoment { stage: Stage::QuestionReady, slide: Some(1), buzzer: None });
        assert_eq!(told.stage_look, Some(2));
        told.setup(&setup);
        assert_eq!(kept.try_iter().last(), None, "the file keeps the stopped show's look");
        assert_eq!(told.resume, file_look);
    }

    #[test]
    fn a_held_look_the_setup_lacks_is_let_go_of() {
        let mut setup = LightsSetup::default();
        let first = setup.looks[0].id;
        let mut live = Live { blackout: true, hold: Some(first), stage_look: None };
        assert!(!live.fit(&setup), "the look is there");
        assert_eq!(live.hold, Some(first));
        setup.looks.remove(0);
        assert!(live.fit(&setup));
        assert_eq!(live, Live { blackout: true, hold: None, stage_look: None });
        assert!(!live.fit(&setup), "nothing held");
        // Kept, so a restart does not hold it again.
        let path = std::env::temp_dir().join(format!("lights-live-fit-{}.json", std::process::id()));
        let (file, mut kept) = AppFile::load::<Live>(path.clone());
        kept.hold = Some(first);
        file.store(&kept).unwrap();
        kept.fit_and_keep(&setup, &file);
        assert_eq!(AppFile::load::<Live>(path.clone()).1, Live::default());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn the_lights_follow_the_slide_the_stage_and_the_buzz() {
        let quiz = Quiz::from_json(crate::DEMO_QUIZ).unwrap();
        let mut game = Game::new(quiz);
        let run = |game: &mut Game, command| game.apply(&Stamped { at_ms: 0, command }).unwrap();
        run(&mut game, Command::Press { buzzer: 3, button: Button::Big });
        assert_eq!(moment(&game, 0), ShowMoment { stage: Stage::Lobby, slide: None, buzzer: None });
        run(&mut game, Command::Next);
        assert_eq!(moment(&game, 0).slide, Some(1));
        // The demo quiz's slide 8 is a fastest-finger question answered aloud.
        run(&mut game, Command::GoTo { slide: 7 });
        run(&mut game, Command::Press { buzzer: 3, button: Button::Big });
        assert_eq!(moment(&game, 0), ShowMoment { stage: Stage::Buzzed, slide: Some(8), buzzer: Some(3) });
    }
}
