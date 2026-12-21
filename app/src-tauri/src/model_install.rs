//! The offline models the app downloads once into its local data: the
//! voice that reads questions aloud (`read_aloud.rs`) and the speech
//! recognition of the AI panel (`listen.rs`). Both download over HTTPS,
//! are checked against their hash as they arrive (`voice::model`), are
//! unpacked while no show can begin (`Unpacking`) and are removed the same
//! way (`ModelFiles`); each says its failures in its own words
//! (`ModelErrors`).

use crate::error::{AppError, CmdResult};
use crate::refuse_during_show;
use quiz_file::FileAction;
use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
use tauri::AppHandle;
use ts_rs::TS;
use voice::model::ModelSource;
use voice::VoiceError;

/// Redirects followed, each over HTTPS only (GitHub sends release files
/// on to its file host).
const MAX_REDIRECTS: u32 = 5;
/// How long the download may take in all.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// How often the download's progress goes to the windows.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// How far the model's download is.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct VoiceDownload {
    pub received: u64,
    pub total: u64,
}

/// The `AppError` codes a model's failures are said with: the voice's
/// (`VoiceDownload*`) or the speech recognition's (`ListenerDownload*`),
/// which the windows word apart.
#[derive(Clone, Copy)]
pub(crate) struct ModelErrors {
    pub(crate) download: fn(String) -> AppError,
    pub(crate) disk: fn(String) -> AppError,
    pub(crate) damaged: fn() -> AppError,
    /// A download stopped for a show that began.
    pub(crate) stopped: fn() -> AppError,
    /// A download stopped as the quizmaster cancelled it.
    pub(crate) cancelled: fn() -> AppError,
    /// The model could not load or say something.
    pub(crate) failed: fn() -> AppError,
}

impl ModelErrors {
    /// `e` in these words.
    pub(crate) fn of(&self, e: VoiceError) -> AppError {
        match e {
            VoiceError::Download(detail) => (self.download)(detail),
            VoiceError::Disk(detail) => (self.disk)(detail),
            VoiceError::Damaged => (self.damaged)(),
            // The app stops a download for a show that began or a cancel (`stopped_why`).
            VoiceError::Stopped => (self.stopped)(),
            VoiceError::Load | VoiceError::Render => (self.failed)(),
        }
    }

    /// A download that stopped as the quizmaster `cancelled` it is said as
    /// cancelled; else a show began. Any other failure stays as it is.
    fn stopped_why(&self, e: AppError, cancelled: bool) -> AppError {
        if cancelled && e == (self.stopped)() {
            (self.cancelled)()
        } else {
            e
        }
    }
}

/// A model's files in the app's local data: downloaded, checked and
/// unpacked (`install`) or removed (`remove`), one at a time.
pub(crate) struct ModelFiles {
    source: &'static ModelSource,
    root: PathBuf,
    /// Held while the model is downloaded or removed.
    installing: Mutex<()>,
    /// The quizmaster cancelled the download under way, which stops at its next progress report.
    cancelled: AtomicBool,
    errors: ModelErrors,
}

impl ModelFiles {
    pub(crate) fn new(source: &'static ModelSource, root: PathBuf, errors: ModelErrors) -> ModelFiles {
        ModelFiles { source, root, installing: Mutex::new(()), cancelled: AtomicBool::new(false), errors }
    }

    /// Whether the model is there, whole.
    pub(crate) fn installed(&self) -> bool {
        self.source.installed(&self.root)
    }

    /// The folder the model is kept under.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Cancels the download under way, if one is: it stops within
    /// `PROGRESS_EVERY`, also while the connection stalls, and fails with
    /// the `cancelled` error.
    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// Downloads the model, checks it and unpacks it, telling `progress`
    /// how the download goes; a model already there is kept as it is (a
    /// second request, given while the first one downloaded, finds it
    /// done). Refused during a show, as the editor's large files are: the
    /// journal shares the disk. A show that begins meanwhile, or a cancel,
    /// stops the download within `PROGRESS_EVERY`, also while no data comes
    /// (`unstalled`). `before_unpack` runs once no show can begin, just
    /// before the model is put in place. True when it was put in place,
    /// false when it was there already.
    pub(crate) fn install(&self, app: &AppHandle, progress: impl FnMut(VoiceDownload), before_unpack: impl FnOnce()) -> CmdResult<bool> {
        self.install_with(|| refuse_during_show(app), || Unpacking::begin(app), progress, before_unpack)
    }

    /// `install`, with `no_show` saying whether a show runs and `unpacking`
    /// keeping one from beginning while the model is put in place.
    fn install_with<U>(
        &self,
        no_show: impl Fn() -> CmdResult<()>,
        unpacking: impl FnOnce() -> CmdResult<U>,
        progress: impl FnMut(VoiceDownload),
        before_unpack: impl FnOnce(),
    ) -> CmdResult<bool> {
        no_show()?;
        let _installing = self.installing.lock().unwrap();
        if self.installed() {
            return Ok(false);
        }
        fs::create_dir_all(&self.root).map_err(|e| AppError::file(FileAction::CreateFolder, &self.root, e))?;
        let archive = self.root.join(format!("{}.download", self.source.id));
        self.cancelled.store(false, Ordering::SeqCst);
        let cancelled = || self.cancelled.load(Ordering::SeqCst);
        let downloaded = download(self.source, &archive, progress, || !cancelled() && no_show().is_ok(), &self.errors).map_err(|e| self.errors.stopped_why(e, cancelled()));
        // A show started after the last report: its journal keeps the disk
        // (and the voice's clips its process). None starts while it unpacks.
        let installed = downloaded.and_then(|sha| {
            let _unpacking = unpacking()?;
            before_unpack();
            self.source.unpack(&archive, &sha, &self.root).map_err(|e| self.errors.of(e))
        });
        let _ = fs::remove_file(&archive);
        installed.map(|()| true)
    }

    /// Removes the model, after `before` (which may stop what holds it).
    /// Refused during a show.
    pub(crate) fn remove(&self, app: &AppHandle, before: impl FnOnce()) -> CmdResult<()> {
        refuse_during_show(app)?;
        let _installing = self.installing.lock().unwrap();
        before();
        self.source.remove(&self.root).map_err(|e| self.errors.of(e))
    }
}

/// Marks the show state while a model (the voice's, the speech
/// recognition's) is put in place, so that no show begins meanwhile
/// (`Inner::voice_unpacking`, a count: both can unpack at once); the mark
/// goes when this does, however unpacking ends.
pub(crate) struct Unpacking<'a>(&'a AppHandle);

impl<'a> Unpacking<'a> {
    /// Marks it, unless a show runs or an update is being installed.
    pub(crate) fn begin(app: &'a AppHandle) -> CmdResult<Unpacking<'a>> {
        let mut inner = crate::lock_show(app);
        inner.may_begin_disk_work()?;
        inner.voice_unpacking += 1;
        Ok(Unpacking(app))
    }
}

impl Drop for Unpacking<'_> {
    fn drop(&mut self) {
        let mut inner = crate::lock_show(self.0);
        inner.voice_unpacking = inner.voice_unpacking.saturating_sub(1);
    }
}

/// Downloads the model `source` into `archive`, telling `progress` how far
/// it got every `PROGRESS_EVERY`: the download's SHA-256. `go_on` is asked
/// as often, also while no data comes, and stops it by answering false,
/// which fails it with the `stopped` error of `errors`.
pub(crate) fn download(source: &ModelSource, archive: &Path, mut progress: impl FnMut(VoiceDownload), go_on: impl Fn() -> bool, errors: &ModelErrors) -> CmdResult<String> {
    let failed = |detail: String| errors.of(VoiceError::Download(detail));
    let response = agent().get(source.url).call().map_err(|e| failed(e.to_string()))?;
    let file = fs::File::create(archive).map_err(|e| AppError::file(FileAction::Write, archive, e))?;
    let body = response.into_body().into_with_config().limit(source.bytes + 1).reader();
    let stopped = AtomicBool::new(false);
    let body = unstalled(body.take(source.bytes + 1), PROGRESS_EVERY, || {
        let going = go_on();
        stopped.store(!going, Ordering::Relaxed);
        going
    })
    .map_err(|e| failed(e.to_string()))?;
    let mut last = Instant::now();
    let total = source.bytes;
    let sha = source
        .receive(body, std::io::BufWriter::new(&file), |received| {
            if last.elapsed() < PROGRESS_EVERY && received != total {
                return true;
            }
            last = Instant::now();
            progress(VoiceDownload { received, total });
            go_on()
        })
        // A read given up as `go_on` said stop is a stop, not a network failure.
        .map_err(|e| errors.of(if stopped.load(Ordering::Relaxed) { VoiceError::Stopped } else { e }))?;
    file.sync_all().map_err(|e| AppError::file(FileAction::Write, archive, e))?;
    Ok(sha)
}

/// `from`, read on a thread of its own, so that a read that stalls (the
/// venue's network dropped) does not keep the download from stopping:
/// while no data comes, `go_on` is asked every `every`, and once it says
/// stop the read fails at once. The thread then ends with its read, at the
/// latest when the agent's timeout ends it. Fails when the system gives no
/// thread.
fn unstalled<'a>(mut from: impl Read + Send + 'static, every: Duration, go_on: impl FnMut() -> bool + 'a) -> std::io::Result<impl Read + 'a> {
    let (chunks, received) = mpsc::sync_channel::<std::io::Result<Vec<u8>>>(4);
    thread::Builder::new().name("voice-download".into()).spawn(move || {
        let mut buffer = vec![0u8; 1 << 16];
        loop {
            let read = from.read(&mut buffer).map(|n| buffer[..n].to_vec());
            let last = !matches!(&read, Ok(chunk) if !chunk.is_empty());
            // Nobody waits any more: the download stopped.
            if chunks.send(read).is_err() || last {
                return;
            }
        }
    })?;
    Ok(Unstalled { received, pending: std::io::Cursor::new(Vec::new()), every, go_on })
}

/// The reading end of `unstalled`.
struct Unstalled<F> {
    received: Receiver<std::io::Result<Vec<u8>>>,
    /// What came and is not read yet.
    pending: std::io::Cursor<Vec<u8>>,
    every: Duration,
    go_on: F,
}

impl<F: FnMut() -> bool> Read for Unstalled<F> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let n = self.pending.read(into)?;
            if n > 0 || into.is_empty() {
                return Ok(n);
            }
            match self.received.recv_timeout(self.every) {
                Ok(Ok(chunk)) if chunk.is_empty() => return Ok(0),
                Ok(Ok(chunk)) => self.pending = std::io::Cursor::new(chunk),
                Ok(Err(e)) => return Err(e),
                Err(RecvTimeoutError::Timeout) if (self.go_on)() => {}
                Err(RecvTimeoutError::Timeout) => return Err(std::io::Error::other("stopped")),
                Err(RecvTimeoutError::Disconnected) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            }
        }
    }
}

/// Downloads over HTTPS only, redirects included; what arrives is checked
/// by its hash, so the host it comes from does not matter.
fn agent() -> ureq::Agent {
    crate::https_agent(MAX_REDIRECTS, DOWNLOAD_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listen::LISTENER_ERRORS;
    use crate::read_aloud::VOICE_ERRORS;

    #[test]
    fn a_stopped_download_says_whether_it_was_cancelled() {
        assert_eq!(VOICE_ERRORS.stopped_why(AppError::VoiceDownloadStopped, true), AppError::VoiceDownloadCancelled);
        assert_eq!(VOICE_ERRORS.stopped_why(AppError::VoiceDownloadStopped, false), AppError::VoiceDownloadStopped, "a show began");
        assert_eq!(VOICE_ERRORS.stopped_why(AppError::VoiceDamaged, true), AppError::VoiceDamaged, "it failed before");
        assert_eq!(LISTENER_ERRORS.stopped_why(AppError::ListenerDownloadStopped, true), AppError::ListenerDownloadCancelled);
        assert_eq!(LISTENER_ERRORS.stopped_why(AppError::ListenerDownloadStopped, false), AppError::ListenerDownloadStopped, "a show began");
        assert_eq!(LISTENER_ERRORS.stopped_why(AppError::ListenerDamaged, true), AppError::ListenerDamaged, "it failed before");
        // Each in its own words: the other model's stop is not this one's.
        assert_eq!(LISTENER_ERRORS.stopped_why(AppError::VoiceDownloadStopped, true), AppError::VoiceDownloadStopped);
        assert_eq!(VOICE_ERRORS.of(VoiceError::Stopped), AppError::VoiceDownloadStopped);
        assert_eq!(VOICE_ERRORS.of(VoiceError::Load), AppError::VoiceFailed);
    }

    #[test]
    fn an_installed_model_is_not_downloaded_again() {
        let root = std::env::temp_dir().join(format!("buzzdome-model-installed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let files = ModelFiles::new(&voice::MODEL, root.clone(), VOICE_ERRORS);
        let model = voice::MODEL.dir(&root);
        fs::create_dir_all(&model).unwrap();
        for file in voice::model::MODEL_FILES.iter().chain(["installed"].iter()) {
            fs::write(model.join(file), b"x").unwrap();
        }
        assert!(files.installed());
        let installed = files.install_with(
            || Ok(()),
            || -> CmdResult<()> { panic!("nothing to unpack") },
            |_| panic!("nothing downloaded"),
            || panic!("nothing put in place"),
        );
        assert_eq!(installed, Ok(false));
        // During a show nothing is looked at.
        let refused = files.install_with(|| Err(AppError::ShowRunning), || -> CmdResult<()> { panic!() }, |_| panic!(), || panic!());
        assert_eq!(refused, Err(AppError::ShowRunning));
        fs::remove_dir_all(&root).unwrap();
    }

    /// A connection that sends `first`, then nothing until the test ends.
    struct Stalls {
        first: Option<Vec<u8>>,
        hold: Receiver<()>,
    }

    impl Read for Stalls {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            if let Some(first) = self.first.take() {
                into[..first.len()].copy_from_slice(&first);
                return Ok(first.len());
            }
            let _ = self.hold.recv();
            Ok(0)
        }
    }

    #[test]
    fn a_stalled_download_stops_once_asked_without_waiting_for_data() {
        let (release, hold) = mpsc::channel();
        let asked = std::cell::Cell::new(0);
        let mut body = unstalled(Stalls { first: Some(b"abc".to_vec()), hold }, Duration::from_millis(10), || {
            asked.set(asked.get() + 1);
            asked.get() < 3
        })
        .unwrap();
        let mut got = [0u8; 8];
        assert_eq!(body.read(&mut got).unwrap(), 3);
        assert_eq!(&got[..3], b"abc");
        let began = Instant::now();
        assert!(body.read(&mut got).is_err(), "stopped while the connection stalls");
        assert_eq!(asked.get(), 3);
        assert!(began.elapsed() < Duration::from_secs(5));
        drop(release);
    }

    #[test]
    fn an_unstalled_read_passes_everything_on_to_the_end() {
        let data: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
        let mut body = unstalled(std::io::Cursor::new(data.clone()), Duration::from_millis(10), || true).unwrap();
        let mut got = Vec::new();
        body.read_to_end(&mut got).unwrap();
        assert_eq!(got, data);
    }

    #[test]
    fn a_download_goes_over_https_only() {
        let agent = agent();
        assert!(agent.config().https_only());
        assert!(voice::MODEL.url.starts_with("https://"));
        assert!(voice::LISTENER.url.starts_with("https://"));
    }
}
