//! Reading questions aloud with the offline voice model (spec SN-10). The
//! model is downloaded once into the app's local data (`voice/`) and
//! checked against its hash (`voice::model`). Clips are rendered in the
//! voice process, the app started again with `--voice <folder>`, so that
//! the engine's native code ending badly ends only that process, never a
//! running show; a clip is kept in `voice-clips/` under a name made from
//! what it says (`voice::Line::clip_name`), so a show plays clips rendered
//! beforehand without waiting. The windows read the system's own voice
//! when a clip is not there. A clip served is marked used, and between
//! shows those not used for weeks, or beyond a size limit, are deleted
//! (`prune_clips`), as new wording, voices and app versions make new ones.

use crate::error::{AppError, CmdResult};
use crate::helper_process::{self, Ended};
use crate::model_install::{ModelErrors, ModelFiles, VoiceDownload};
use crate::{app_log, off_ui, refuse_during_show};
use quiz_file::FileAction;
use serde::Serialize;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ChildStdin;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
use ts_rs::TS;
use voice::server::{Reply, Request};
use voice::{Line, MODEL};

/// The argument that starts the app as the voice process.
const VOICE: &str = "--voice";
/// The model's folder, in the app's local data.
const MODEL_FOLDER: &str = "voice";
/// The rendered clips, in the app's local data.
const CLIPS_FOLDER: &str = "voice-clips";
/// How long the voice process may take to load the model.
const LOAD_TIMEOUT: Duration = Duration::from_secs(60);
/// How long one clip may take: a long question with six answers takes a few
/// seconds on a laptop's CPU [no source - measured in a 4-core container:
/// 10 s of speech in about 2 s], so this much and a little more for each
/// character, as the longest (`voice::MAX_TEXT_CHARS`) take minutes to say.
const CLIP_TIMEOUT: Duration = Duration::from_secs(20);
const CLIP_TIMEOUT_PER_CHAR: Duration = Duration::from_millis(60);
/// The most of one line of the voice process's output that is read: a
/// reply is a few bytes, and a longer line (a native library's) is not one.
const MAX_LINE_BYTES: u64 = 4096;
/// How long a clip that no line has asked for is kept: a quiz's clips are
/// asked for whenever it is tried in Studio or played, and one deleted is
/// rendered again when asked for.
const KEEP_UNUSED: Duration = Duration::from_secs(8 * 7 * 24 * 60 * 60);
/// The most the clips may take on the disk that holds the show journals:
/// beyond it the least recently used go first. A 60-question quiz's clips
/// take about 100 MB.
const MAX_CLIPS_BYTES: u64 = 1 << 30;
/// A served clip older than this is marked used again (`mark_used`): once a
/// day is enough for `KEEP_UNUSED` and writes little.
const MARK_USED_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
/// A partial clip older than this was left by a voice process that was
/// ended while writing it: the longest clip is written in minutes.
const PARTIAL_LEFT_AFTER: Duration = Duration::from_secs(60 * 60);
/// The voice's failures, in its own words (`VoiceDownload*`).
pub(crate) const VOICE_ERRORS: ModelErrors = ModelErrors {
    download: |detail| AppError::VoiceDownload { detail },
    disk: |detail| AppError::VoiceDisk { detail },
    damaged: || AppError::VoiceDamaged,
    stopped: || AppError::VoiceDownloadStopped,
    cancelled: || AppError::VoiceDownloadCancelled,
    failed: || AppError::VoiceFailed,
};

pub struct Voice {
    /// The model, downloaded or removed one at a time.
    model_files: ModelFiles,
    clips: PathBuf,
    /// The voice process, started on the first clip it is asked for.
    process: Mutex<Option<VoiceProcess>>,
    /// Set when the voice process could not start or load the model: no
    /// other is started until the model is installed again or removed, so
    /// a broken one is not loaded again for every question.
    broken: AtomicBool,
    /// Set once pruning the clips began in this run (`prune_once`).
    pruned: AtomicBool,
}

/// Whether the voice model is there, for the settings and the check before a show.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct VoiceModel {
    pub installed: bool,
    /// The download's size.
    pub bytes: u64,
    /// How many voices it has, numbered from 0.
    pub voices: u8,
}

/// A line's clip, when one is kept, and its words as they are said, which
/// the system's voice reads when there is no clip.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct VoiceClip {
    pub path: Option<String>,
    pub words: String,
}

impl Voice {
    pub fn new(app: &AppHandle) -> CmdResult<Voice> {
        Ok(Voice::at(crate::app_local_data(app, MODEL_FOLDER)?, crate::app_local_data(app, CLIPS_FOLDER)?))
    }

    fn at(root: PathBuf, clips: PathBuf) -> Voice {
        Voice { model_files: ModelFiles::new(&MODEL, root, VOICE_ERRORS), clips, process: Mutex::new(None), broken: AtomicBool::new(false), pruned: AtomicBool::new(false) }
    }

    /// The folder the windows play clips from.
    pub fn clips_folder(&self) -> &Path {
        &self.clips
    }

    fn model(&self) -> VoiceModel {
        VoiceModel { installed: self.model_files.installed(), bytes: MODEL.bytes, voices: voice::model::VOICES }
    }

    /// The clip of `line` when it is kept; rendered first when `render`.
    fn clip(&self, line: &Line, render: bool, exe: impl FnOnce() -> CmdResult<PathBuf>) -> CmdResult<Option<PathBuf>> {
        if line.is_empty() {
            return Ok(None);
        }
        let path = self.clips.join(line.clip_name());
        if path.is_file() {
            mark_used(&path);
            return Ok(Some(path));
        }
        if !render {
            return Ok(None);
        }
        if !self.model_files.installed() {
            return Err(AppError::VoiceMissing);
        }
        fs::create_dir_all(&self.clips).map_err(|e| AppError::file(FileAction::CreateFolder, &self.clips, e))?;
        let mut process = self.process.lock().unwrap();
        // Another call may have rendered it while this one waited.
        if path.is_file() {
            return Ok(Some(path));
        }
        if process.is_none() {
            if self.broken.load(Ordering::Relaxed) {
                return Err(AppError::VoiceFailed);
            }
            let started = exe().and_then(|exe| VoiceProcess::start(&exe, self.model_files.root()));
            match started {
                Ok(started) => *process = Some(started),
                Err(e) => {
                    self.broken.store(true, Ordering::Relaxed);
                    return Err(e);
                }
            }
        }
        let rendered = process.as_mut().map(|running| running.render(line, &path)).unwrap_or(Err(AppError::VoiceFailed));
        match rendered {
            Ok(true) => Ok(Some(path)),
            // The engine could not say this line (or the clip could not be
            // written): a failure, though the process goes on.
            Ok(false) => Err(AppError::VoiceFailed),
            Err(e) => {
                // A process that does not answer is ended; the next clip starts another.
                *process = None;
                Err(e)
            }
        }
    }

    /// Prunes the clips (`prune_clips`) once in a run, between shows: it
    /// stops deleting when a show begins, and never keeps one from
    /// beginning. Not large disk work (`DiskWork`), which would refuse a
    /// show, also the one resumed after a crash, while the Director's first
    /// call (`voice_model`) prunes.
    fn prune_once(&self, app: &AppHandle) {
        if self.pruned.swap(true, Ordering::Relaxed) {
            return;
        }
        let between_shows = || refuse_during_show(app).is_ok();
        let pruned = prune_clips(&self.clips, SystemTime::now(), MAX_CLIPS_BYTES, &between_shows);
        if pruned.files > 0 {
            app_log::note(&format!("voice clips: {} files deleted, {} bytes", pruned.files, pruned.bytes));
        }
    }

    /// Ends the voice process, as before the model it holds changes; the
    /// next clip may start one again.
    fn stop(&self) {
        *self.process.lock().unwrap() = None;
        self.broken.store(false, Ordering::Relaxed);
    }
}

/// Marks the clip at `path` used now, when it was last marked a while ago
/// (`MARK_USED_AFTER`), so that `prune_clips` keeps it. A clip that cannot be
/// marked (one the windows hold open) is still served.
fn mark_used(path: &Path) {
    let now = SystemTime::now();
    let modified = fs::metadata(path).and_then(|meta| meta.modified());
    // A time after now (a clock set back) is taken for now.
    if modified.is_ok_and(|modified| now.duration_since(modified).is_ok_and(|age| age > MARK_USED_AFTER)) {
        let _ = fs::File::options().write(true).open(path).and_then(|file| file.set_modified(now));
    }
}

/// What `prune_clips` deleted.
#[derive(Debug, Default, PartialEq, Eq)]
struct Pruned {
    files: usize,
    bytes: u64,
}

/// Deletes from the clips `folder` the partial clips a voice process left
/// when it was ended while writing (older than `PARTIAL_LEFT_AFTER`), the
/// clips not used (`mark_used`) in `KEEP_UNUSED` before `now`, and beyond
/// `max_bytes` the least recently used. Other files stay; one that cannot be
/// deleted (the windows play it) stays until the next time. Each file is
/// deleted only while `between_shows` says no show runs: one that begins
/// keeps the rest, as its journal must not wait for the disk.
fn prune_clips(folder: &Path, now: SystemTime, max_bytes: u64, between_shows: &dyn Fn() -> bool) -> Pruned {
    let mut pruned = Pruned::default();
    let Ok(entries) = fs::read_dir(folder) else { return pruned };
    let mut show_began = false;
    let mut delete = |path: &Path, bytes: u64| {
        show_began = show_began || !between_shows();
        if show_began {
            return false;
        }
        let deleted = fs::remove_file(path).is_ok();
        if deleted {
            pruned.files += 1;
            pruned.bytes += bytes;
        }
        deleted
    };
    // Kept clips: how long since they were used, their size and path.
    let mut kept = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let age = meta.modified().ok().and_then(|modified| now.duration_since(modified).ok()).unwrap_or_default();
        match path.extension().and_then(|extension| extension.to_str()) {
            Some("partial") if age > PARTIAL_LEFT_AFTER => {
                delete(&path, meta.len());
            }
            Some("wav") if age > KEEP_UNUSED => {
                delete(&path, meta.len());
            }
            Some("wav") => kept.push((age, meta.len(), path)),
            _ => {}
        }
    }
    let mut total: u64 = kept.iter().map(|(_, bytes, _)| bytes).sum();
    // The least recently used first.
    kept.sort_by_key(|&(age, _, _)| std::cmp::Reverse(age));
    for (_, bytes, path) in kept {
        if total <= max_bytes {
            break;
        }
        if delete(&path, bytes) {
            total -= bytes;
        }
    }
    pruned
}

/// The voice process and the replies it sends, read as they come; ended
/// when this is dropped.
struct VoiceProcess {
    /// Held only to end the process with this.
    _child: Ended,
    requests: ChildStdin,
    replies: Receiver<Reply>,
}

impl VoiceProcess {
    fn start(exe: &Path, root: &Path) -> CmdResult<VoiceProcess> {
        let mut command = helper_process::command(exe, VOICE);
        command.arg(root);
        let mut child = Ended(command.spawn().map_err(|_| AppError::VoiceFailed)?);
        let requests = child.0.stdin.take().expect("the voice process's input is piped");
        let output = child.0.stdout.take().expect("the voice process's output is piped");
        let (send, replies) = mpsc::channel();
        thread::spawn(move || {
            let mut output = BufReader::new(output);
            while let Some(line) = read_line(&mut output) {
                // A line that is not a reply (a native library writing to the
                // output) is passed over, so the replies after it still arrive.
                let Ok(reply) = serde_json::from_slice::<Reply>(&line) else {
                    app_log::note(&format!("voice: not a reply: {}", String::from_utf8_lossy(&line).chars().take(200).collect::<String>()));
                    continue;
                };
                if send.send(reply).is_err() {
                    break;
                }
            }
        });
        let process = VoiceProcess { _child: child, requests, replies };
        match process.reply(LOAD_TIMEOUT)? {
            Reply::Ready => Ok(process),
            _ => Err(AppError::VoiceFailed),
        }
    }

    /// Renders `line` into `out`: whether the clip was written.
    fn render(&mut self, line: &Line, out: &Path) -> CmdResult<bool> {
        let request = Request { line: line.clone(), out: out.to_path_buf() };
        let mut text = serde_json::to_string(&request).map_err(|_| AppError::VoiceFailed)?;
        text.push('\n');
        self.requests.write_all(text.as_bytes()).and_then(|()| self.requests.flush()).map_err(|_| AppError::VoiceFailed)?;
        let started = Instant::now();
        let chars = line.words().chars().count();
        let reply = self.reply(CLIP_TIMEOUT + CLIP_TIMEOUT_PER_CHAR * chars as u32)?;
        app_log::note(&format!("voice: {chars} chars in {} ms, {reply:?}", started.elapsed().as_millis()));
        Ok(reply == Reply::Written)
    }

    fn reply(&self, timeout: Duration) -> CmdResult<Reply> {
        match self.replies.recv_timeout(timeout) {
            Ok(reply) => Ok(reply),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Err(AppError::VoiceFailed),
        }
    }
}

/// Called first in `main`: when the app was started as the voice process,
/// serves clips until the app closes its input, then ends the process.
pub fn serve_if_asked() {
    let Some(mut args) = crate::started_as(VOICE) else { return };
    let Some(root) = args.next() else { std::process::exit(2) };
    // A crash ends it quietly, and rendering gives way to the show.
    helper_process::run_quietly();
    let Ok(engine) = voice::engine::Engine::load(Path::new(&root)) else {
        std::process::exit(1);
    };
    let served = voice::server::serve(&engine, std::io::stdin().lock(), std::io::stdout().lock());
    std::process::exit(if served.is_ok() { 0 } else { 1 });
}

/// Whether the voice model is downloaded.
#[tauri::command]
pub async fn voice_model(app: AppHandle) -> CmdResult<VoiceModel> {
    off_ui(move || {
        let state = app.state::<Voice>();
        state.prune_once(&app);
        Ok(state.model())
    })
    .await
}

/// Downloads the voice model, checks it and unpacks it, telling `progress`
/// how the download goes (`ModelFiles::install`): refused during a show,
/// stopped by one that begins or a cancel (`voice_install_cancel`). A
/// model already there is kept until the new one is whole; the voice
/// process stops before it is put in place.
#[tauri::command]
pub async fn voice_install(app: AppHandle, progress: Channel<VoiceDownload>) -> CmdResult<VoiceModel> {
    off_ui(move || {
        let state = app.state::<Voice>();
        let installed = state.model_files.install(
            &app,
            |done| {
                let _ = progress.send(done);
            },
            || state.stop(),
        )?;
        if installed {
            app_log::note(&format!("voice model {} installed", MODEL.id));
        }
        Ok(state.model())
    })
    .await
}

/// Cancels the voice model download under way, if one is: it fails with
/// `VoiceDownloadCancelled`.
#[tauri::command]
pub fn voice_install_cancel(app: AppHandle) {
    app.state::<Voice>().model_files.cancel();
}

/// Removes the voice model and the clips made with it. Refused during a show.
#[tauri::command]
pub async fn voice_remove(app: AppHandle) -> CmdResult<VoiceModel> {
    off_ui(move || {
        let state = app.state::<Voice>();
        state.model_files.remove(&app, || state.stop())?;
        match fs::remove_dir_all(&state.clips) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(AppError::file(FileAction::Delete, &state.clips, e)),
            _ => {}
        }
        Ok(state.model())
    })
    .await
}

/// The kept clip of `line`, as a path the windows can play; with `render`,
/// rendered first when it is not kept (which takes a few seconds). No path
/// when there is nothing to say, or it is not kept and not to be rendered.
#[tauri::command]
pub async fn voice_clip(app: AppHandle, line: Line, render: bool) -> CmdResult<VoiceClip> {
    off_ui(move || {
        let exe = || std::env::current_exe().map_err(|_| AppError::VoiceFailed);
        let line = line.checked();
        let state = app.state::<Voice>();
        if render {
            state.prune_once(&app);
        }
        let clip = state.clip(&line, render, exe)?;
        Ok(VoiceClip { path: clip.map(|path| path.to_string_lossy().into_owned()), words: line.words() })
    })
    .await
}

/// The next line of the voice process's output, without its end; at most
/// `MAX_LINE_BYTES` of it, the rest of a longer one passed over, so that
/// output with no line end cannot fill the memory. None when it ends.
fn read_line(output: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    let read = output.by_ref().take(MAX_LINE_BYTES).read_until(b'\n', &mut line).ok()?;
    if read == 0 {
        return None;
    }
    if line.last() == Some(&b'\n') {
        line.pop();
    } else if read as u64 == MAX_LINE_BYTES {
        output.skip_until(b'\n').ok()?;
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(name: &str) -> (Voice, PathBuf) {
        let dir = std::env::temp_dir().join(format!("voice-shell-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        (Voice::at(dir.join("voice"), dir.join("voice-clips")), dir)
    }

    fn line(text: &str) -> Line {
        Line { title: String::new(), question: text.into(), answers: vec![], correct: false, right: vec![], language: quiz_core::QuizLanguage::Cs, voice: 0, speed: quiz_core::DEFAULT_VOICE_SPEED }
    }

    #[test]
    fn a_long_output_line_is_cut_and_the_next_one_still_read() {
        let long = "x".repeat(3 * MAX_LINE_BYTES as usize);
        let output = format!("{long}\n\"ready\"\nlast");
        let mut output = std::io::Cursor::new(output.into_bytes());
        assert_eq!(read_line(&mut output).map(|line| line.len() as u64), Some(MAX_LINE_BYTES));
        assert_eq!(read_line(&mut output), Some(b"\"ready\"".to_vec()));
        assert_eq!(read_line(&mut output), Some(b"last".to_vec()));
        assert_eq!(read_line(&mut output), None);
    }

    #[test]
    fn a_kept_clip_is_found_and_nothing_is_rendered_without_the_model() {
        let (voice, dir) = voice("kept");
        let no_exe = || -> CmdResult<PathBuf> { panic!("no process is started") };
        assert_eq!(voice.clip(&line(" "), true, no_exe).unwrap(), None);
        assert_eq!(voice.clip(&line("Kolik?"), false, no_exe).unwrap(), None);
        assert_eq!(voice.clip(&line("Kolik?"), true, no_exe), Err(AppError::VoiceMissing));
        fs::create_dir_all(&voice.clips).unwrap();
        let kept = voice.clips.join(line("Kolik?").clip_name());
        fs::write(&kept, b"RIFF").unwrap();
        assert_eq!(voice.clip(&line("Kolik?"), true, no_exe).unwrap(), Some(kept));
        assert!(!voice.model().installed);
        let _ = fs::remove_dir_all(&dir);
    }

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    /// A file of `bytes` in `folder`, last changed `age` before `now`.
    fn file_aged(folder: &Path, name: &str, bytes: usize, now: SystemTime, age: Duration) -> PathBuf {
        let path = folder.join(name);
        fs::write(&path, vec![0; bytes]).unwrap();
        fs::File::options().write(true).open(&path).unwrap().set_modified(now - age).unwrap();
        path
    }

    #[test]
    fn a_kept_clip_that_is_served_is_marked_used() {
        let (voice, dir) = voice("used");
        fs::create_dir_all(&voice.clips).unwrap();
        let now = SystemTime::now();
        let kept = file_aged(&voice.clips, &line("Kolik?").clip_name(), 8, now, 30 * DAY);
        let no_exe = || -> CmdResult<PathBuf> { panic!("kept, so not rendered") };
        assert_eq!(voice.clip(&line("Kolik?"), false, no_exe).unwrap(), Some(kept.clone()));
        let age = now.duration_since(fs::metadata(&kept).unwrap().modified().unwrap()).unwrap_or_default();
        assert!(age < DAY, "used {age:?} ago");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clips_not_used_for_weeks_and_partial_files_left_by_a_killed_render_are_deleted() {
        let (voice, dir) = voice("prune");
        let clips = voice.clips.clone();
        assert_eq!(prune_clips(&clips, SystemTime::now(), MAX_CLIPS_BYTES, &|| true), Pruned::default(), "no folder yet");
        fs::create_dir_all(&clips).unwrap();
        let now = SystemTime::now();
        let recent = file_aged(&clips, "recent.wav", 10, now, 3 * DAY);
        let unused = file_aged(&clips, "unused.wav", 20, now, KEEP_UNUSED + DAY);
        let left = file_aged(&clips, "killed.wav.partial", 5, now, 2 * PARTIAL_LEFT_AFTER);
        // One being written now, and a file that is not a clip, stay.
        let writing = file_aged(&clips, "writing.wav.partial", 5, now, Duration::from_secs(1));
        let other = file_aged(&clips, "notes.txt", 5, now, 10 * KEEP_UNUSED);
        assert_eq!(prune_clips(&clips, now, MAX_CLIPS_BYTES, &|| true), Pruned { files: 2, bytes: 25 });
        assert!(recent.is_file() && writing.is_file() && other.is_file());
        assert!(!unused.exists() && !left.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clips_beyond_the_size_limit_go_least_recently_used_first() {
        let (voice, dir) = voice("prune-size");
        let clips = voice.clips.clone();
        fs::create_dir_all(&clips).unwrap();
        let now = SystemTime::now();
        let oldest = file_aged(&clips, "a.wav", 40, now, 9 * DAY);
        let older = file_aged(&clips, "b.wav", 40, now, 5 * DAY);
        let newer = file_aged(&clips, "c.wav", 40, now, 2 * DAY);
        let newest = file_aged(&clips, "d.wav", 40, now, Duration::ZERO);
        assert_eq!(prune_clips(&clips, now, 100, &|| true), Pruned { files: 2, bytes: 80 });
        assert!(!oldest.exists() && !older.exists());
        assert!(newer.is_file() && newest.is_file());
        assert_eq!(prune_clips(&clips, now, 100, &|| true), Pruned::default(), "within the limit");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pruning_stops_deleting_once_a_show_begins() {
        let (voice, dir) = voice("prune-show");
        let clips = voice.clips.clone();
        fs::create_dir_all(&clips).unwrap();
        let now = SystemTime::now();
        let old: Vec<PathBuf> = ["a.wav", "b.wav", "c.wav"].iter().map(|name| file_aged(&clips, name, 10, now, KEEP_UNUSED + DAY)).collect();
        let fresh: Vec<PathBuf> = ["d.wav", "e.wav"].iter().map(|name| file_aged(&clips, name, 40, now, DAY)).collect();
        // A show runs: nothing is deleted.
        assert_eq!(prune_clips(&clips, now, 50, &|| false), Pruned::default());
        assert!(old.iter().chain(&fresh).all(|path| path.is_file()));
        // One begins after the first file was deleted: the rest stay.
        let asked = std::cell::Cell::new(0);
        let between_shows = || {
            asked.set(asked.get() + 1);
            asked.get() == 1
        };
        assert_eq!(prune_clips(&clips, now, 50, &between_shows), Pruned { files: 1, bytes: 10 });
        assert_eq!(old.iter().chain(&fresh).filter(|path| path.is_file()).count(), 4);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_voice_process_that_cannot_start_is_not_started_again_until_the_model_changes() {
        let (voice, dir) = voice("broken");
        let model = voice::MODEL.dir(voice.model_files.root());
        fs::create_dir_all(&model).unwrap();
        for file in voice::model::MODEL_FILES.iter().chain(["installed"].iter()) {
            fs::write(model.join(file), b"x").unwrap();
        }
        assert!(voice.model().installed);
        let fails = || -> CmdResult<PathBuf> { Err(AppError::VoiceFailed) };
        assert_eq!(voice.clip(&line("Kolik?"), true, fails), Err(AppError::VoiceFailed));
        let no_exe = || -> CmdResult<PathBuf> { panic!("not started again") };
        assert_eq!(voice.clip(&line("Kde?"), true, no_exe), Err(AppError::VoiceFailed));
        voice.stop();
        assert_eq!(voice.clip(&line("Kde?"), true, fails), Err(AppError::VoiceFailed));
        let _ = fs::remove_dir_all(&dir);
    }

    /// The real voice process, when `VOICE_MODEL_ROOT` names a folder the
    /// model is installed under and the app binary is built (its path in
    /// `BUZZDOME_APP`): a clip is rendered once, then kept.
    #[test]
    fn the_voice_process_renders_a_clip_once() {
        let (Some(root), Some(exe)) = (std::env::var_os("VOICE_MODEL_ROOT"), std::env::var_os("BUZZDOME_APP")) else {
            eprintln!("VOICE_MODEL_ROOT or BUZZDOME_APP not set: skipped");
            return;
        };
        let (_, dir) = voice("process");
        let voice = Voice::at(PathBuf::from(root), dir.join("voice-clips"));
        let exe = || Ok(PathBuf::from(&exe));
        let clip = voice.clip(&line("Kolik nohou má pavouk?"), true, exe).unwrap().unwrap();
        assert!(fs::metadata(&clip).unwrap().len() > 44 + 44_100);
        let no_exe = || -> CmdResult<PathBuf> { panic!("kept, so not rendered again") };
        assert_eq!(voice.clip(&line("Kolik nohou má pavouk?"), true, no_exe).unwrap(), Some(clip));
        let _ = fs::remove_dir_all(&dir);
    }
}
