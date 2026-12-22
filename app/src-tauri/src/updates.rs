//! Updates of the app itself. The Director asks whether the update server
//! offers a newer version (`update_check`) and installs it only while no
//! show runs (`update_install`), since installing ends the app. Each update
//! is signed with the release key, and the download is checked against its
//! public half (`plugins.updater` in tauri.conf.json) before anything is
//! installed (docs/releasing.md).

use crate::error::{AppError, CmdResult};
use crate::{app_log, lock_show, off_ui, read_show, stage_lights, Inner};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::async_runtime::Mutex;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};
use ts_rs::TS;

/// The longest a check may take: a venue without internet must not keep
/// the Director waiting for its answer.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// The longest the download of an update may take, on a slow connection.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// The most of a release's notes the Director is given, in each language.
const MAX_NOTES_CHARS: usize = 1_000;
/// The line of a release's notes that starts its English part; the text
/// before it is Czech (docs/releasing.md).
const ENGLISH_NOTES: &str = "[en]";
/// How often the download reports its progress when the server does not
/// say how large the update is.
const UNSIZED_PROGRESS_STEP: u64 = 512 * 1024;

/// A newer version the update server offers.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct AvailableUpdate {
    pub version: String,
    /// What the release says changed, in each language of the app.
    pub notes: ReleaseNotes,
    /// An AI app runs this app's MCP server (`--mcp`), which it keeps
    /// running in the old version until it is opened again.
    pub ai_apps: bool,
}

/// What a release says changed, in Czech and in English, each cut after
/// `MAX_NOTES_CHARS`. A release that writes its notes in one language only
/// gives them in both; empty when it says nothing.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ReleaseNotes {
    pub cs: String,
    pub en: String,
}

impl ReleaseNotes {
    /// The notes `text` gives: Czech up to a line `ENGLISH_NOTES`, English
    /// after it.
    fn parse(text: &str) -> ReleaseNotes {
        let mut lines = text.lines();
        let czech: Vec<&str> = lines.by_ref().take_while(|line| line.trim() != ENGLISH_NOTES).collect();
        let english: Vec<&str> = lines.collect();
        let (cs, en) = (czech.join("\n"), english.join("\n"));
        let (cs, en) = (cs.trim(), en.trim());
        let (cs, en) = match (cs.is_empty(), en.is_empty()) {
            (true, false) => (en, en),
            (false, true) => (cs, cs),
            _ => (cs, en),
        };
        let cut = |notes: &str| notes.chars().take(MAX_NOTES_CHARS).collect();
        ReleaseNotes { cs: cut(cs), en: cut(en) }
    }
}

/// How much of an update has been downloaded.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub downloaded: u64,
    /// The update's size, when the server says it.
    pub total: Option<u64>,
}

/// What a check that got an answer found.
enum Checked {
    Newer(Box<Update>),
    Current,
}

/// The last answer the update server gave in this run, kept so that what
/// is installed is what a check found. A check that fails is not kept: the
/// next one asks again, as the venue's network may come up later. Whether
/// an update is being downloaded or installed is apart from it, so that a
/// check meanwhile is refused at once instead of waiting for the download.
#[derive(Default)]
pub struct Updates {
    checked: Mutex<Option<Checked>>,
    installing: AtomicBool,
}

/// Marks an update as being installed while it lives.
struct Installing<'a>(&'a AtomicBool);

impl Drop for Installing<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// The newer version the update server offers, if any. The server is asked
/// until it answers once, and again when `again` (the quizmaster's "Check
/// for updates"); other checks give the last answer. A check that fails
/// keeps the last answer and says why, as the Director would otherwise show
/// nothing at all. Debug builds, which are run from the source, never update.
#[tauri::command]
pub async fn update_check(app: AppHandle, updates: State<'_, Updates>, again: bool) -> CmdResult<Option<AvailableUpdate>> {
    if updates.installing.load(Ordering::SeqCst) {
        return Err(AppError::UpdateInstalling);
    }
    let mut checked = updates.checked.lock().await;
    if checked.is_none() || again {
        let answer = check(&app).await.map_err(|e| {
            let detail = error_chain(&e);
            app_log::note(&format!("checking for an update failed: {detail}"));
            AppError::UpdateCheckFailed { detail }
        })?;
        *checked = Some(answer);
    }
    Ok(match checked.as_ref() {
        Some(Checked::Newer(update)) => Some(available(update)),
        Some(Checked::Current) | None => None,
    })
}

async fn check(app: &AppHandle) -> tauri_plugin_updater::Result<Checked> {
    if cfg!(debug_assertions) {
        return Ok(Checked::Current);
    }
    let update = app.updater_builder().timeout(CHECK_TIMEOUT).build()?.check().await?;
    Ok(update.map_or(Checked::Current, |update| Checked::Newer(Box::new(update))))
}

/// What the Director is told of `update`.
fn available(update: &Update) -> AvailableUpdate {
    let notes = ReleaseNotes::parse(update.body.as_deref().unwrap_or_default());
    AvailableUpdate { version: update.version.clone(), notes, ai_apps: crate::ai::connected_somewhere() }
}

/// Downloads the update the check found, verifies its signature and
/// installs it, telling `progress` how the download goes. Refused while a
/// show runs, a model is put in place or other large disk work runs, as
/// installing ends the app: on Windows the installer closes it and starts
/// the new version, elsewhere the app starts again once the new version is
/// in place.
#[tauri::command]
pub async fn update_install(app: AppHandle, updates: State<'_, Updates>, progress: Channel<UpdateProgress>) -> CmdResult<()> {
    // Held to the end, so a second install waits for this one.
    let checked = updates.checked.lock().await;
    let Some(Checked::Newer(update)) = checked.as_ref() else {
        return Err(AppError::NoUpdate);
    };
    updates.installing.store(true, Ordering::SeqCst);
    let _installing = Installing(&updates.installing);
    read_show(app.clone(), Inner::may_install_update).await??;
    let mut update = Update::clone(update);
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    let mut downloaded = 0;
    let bytes = update
        .download(
            |chunk, total| {
                let before = downloaded;
                downloaded += chunk as u64;
                if progress_step_crossed(before, downloaded, total) {
                    // A window that went away needs no progress.
                    let _ = progress.send(UpdateProgress { downloaded, total });
                }
            },
            || (),
        )
        .await
        .inspect_err(|e| app_log::note(&format!("downloading version {} failed: {}", update.version, error_chain(e))))?;
    off_ui(move || install(&app, &update, &bytes)).await
}

/// `error` and the errors that caused it, as "error: cause: cause". The
/// updater's own message often leaves the cause out ("error sending request
/// for url"), and the cause (a refused certificate, a proxy, a name that
/// does not resolve) is what tells the quizmaster why an update failed.
pub fn error_chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let words = cause.to_string();
        if !text.contains(&words) {
            text.push_str(": ");
            text.push_str(&words);
        }
        source = cause.source();
    }
    text
}

/// Whether the download reports its progress on going from `before` to
/// `after` bytes: on each further hundredth of `total` and at its end, or
/// each `UNSIZED_PROGRESS_STEP` when the size is not known.
fn progress_step_crossed(before: u64, after: u64, total: Option<u64>) -> bool {
    let step = total.map_or(UNSIZED_PROGRESS_STEP, |total| (total / 100).max(1));
    before / step != after / step || total == Some(after)
}

/// Installs `bytes`, the verified download of `update`, unless a show, a
/// model being put in place or other large disk work began during the
/// download (`Inner::may_install_update`). None of them can begin while it
/// installs: the show state is marked as updating until the new version is
/// in place. It is not held meanwhile, as on macOS installing may wait for
/// a password dialog on the windows' thread.
fn install(app: &AppHandle, update: &Update, bytes: &[u8]) -> CmdResult<()> {
    {
        let mut inner = lock_show(app);
        inner.may_install_update()?;
        inner.updating = true;
    }
    app_log::note(&format!("installing version {} over {}", update.version, update.current_version));
    // The app ends without its exit event (`stage_lights::release`).
    stage_lights::release(app);
    // On Windows the installer takes over and the app ends here.
    if let Err(e) = update.install(bytes) {
        app_log::note(&format!("installing version {} failed: {e}", update.version));
        stage_lights::reopen(app);
        lock_show(app).updating = false;
        return Err(e.into());
    }
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_download_reports_each_hundredth_once() {
        let total = Some(10_000);
        assert!(!progress_step_crossed(0, 99, total));
        assert!(progress_step_crossed(99, 100, total));
        assert!(!progress_step_crossed(100, 150, total));
        // A large chunk crossing several steps reports once.
        assert!(progress_step_crossed(150, 1_000, total));
        assert!(progress_step_crossed(9_999, 10_000, total));
    }

    #[test]
    fn the_end_of_the_download_is_reported() {
        // The last bytes cross no hundredth, yet the Director learns the download is complete.
        assert!(progress_step_crossed(10_000, 10_050, Some(10_050)));
        assert!(!progress_step_crossed(10_000, 10_040, Some(10_050)));
    }

    #[test]
    fn a_download_of_unknown_size_reports_every_half_megabyte() {
        assert!(!progress_step_crossed(0, UNSIZED_PROGRESS_STEP - 1, None));
        assert!(progress_step_crossed(UNSIZED_PROGRESS_STEP - 1, UNSIZED_PROGRESS_STEP, None));
    }

    #[test]
    fn a_tiny_update_reports_every_byte() {
        assert!(progress_step_crossed(0, 1, Some(50)));
        assert!(progress_step_crossed(1, 2, Some(50)));
    }

    /// An error caused by `cause`, saying `words`, as the updater's errors are.
    #[derive(Debug)]
    struct Caused {
        words: &'static str,
        cause: Option<Box<Caused>>,
    }

    impl std::fmt::Display for Caused {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.words)
        }
    }

    impl std::error::Error for Caused {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            self.cause.as_deref().map(|cause| cause as _)
        }
    }

    fn caused(words: &'static str, cause: Option<Caused>) -> Caused {
        Caused { words, cause: cause.map(Box::new) }
    }

    #[test]
    fn an_error_says_what_caused_it() {
        let refused = caused("invalid peer certificate: UnknownIssuer", None);
        let error = caused("error sending request for url (https://github.com/)", Some(caused("client error (Connect)", Some(refused))));
        assert_eq!(error_chain(&error), "error sending request for url (https://github.com/): client error (Connect): invalid peer certificate: UnknownIssuer");
        assert_eq!(error_chain(&caused("timed out", None)), "timed out");
    }

    #[test]
    fn a_cause_the_error_already_says_is_not_said_twice() {
        let error = caused("Network Error: dns error", Some(caused("dns error", None)));
        assert_eq!(error_chain(&error), "Network Error: dns error");
    }

    fn notes(cs: &str, en: &str) -> ReleaseNotes {
        ReleaseNotes { cs: cs.into(), en: en.into() }
    }

    #[test]
    fn release_notes_are_czech_up_to_the_english_line() {
        let text = "Opravy po akci\n\n- Rychlejší start\n\n[en]\nFixes after the event\n\n- Faster start\n";
        assert_eq!(ReleaseNotes::parse(text), notes("Opravy po akci\n\n- Rychlejší start", "Fixes after the event\n\n- Faster start"));
        // Spaces around the marker, as an editor may leave them.
        assert_eq!(ReleaseNotes::parse("Opravy\n  [en] \nFixes"), notes("Opravy", "Fixes"));
    }

    #[test]
    fn release_notes_in_one_language_are_given_in_both() {
        // Every release before the English part was written, and one that forgets it.
        assert_eq!(ReleaseNotes::parse("Opravy po akci\n- Rychlejší start"), notes("Opravy po akci\n- Rychlejší start", "Opravy po akci\n- Rychlejší start"));
        assert_eq!(ReleaseNotes::parse("[en]\nFixes"), notes("Fixes", "Fixes"));
        assert_eq!(ReleaseNotes::parse("Opravy\n[en]\n  \n"), notes("Opravy", "Opravy"));
        assert_eq!(ReleaseNotes::parse(""), notes("", ""));
        assert_eq!(ReleaseNotes::parse("[en]"), notes("", ""));
    }

    #[test]
    fn release_notes_are_cut_in_each_language() {
        let long = "á".repeat(MAX_NOTES_CHARS + 5);
        let parsed = ReleaseNotes::parse(&format!("{long}\n[en]\n{long}"));
        assert_eq!(parsed.cs.chars().count(), MAX_NOTES_CHARS);
        assert_eq!(parsed.en.chars().count(), MAX_NOTES_CHARS);
    }

    #[test]
    fn the_update_server_is_asked_over_https_for_a_signed_update() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater = &config["plugins"]["updater"];
        let endpoints = updater["endpoints"].as_array().unwrap();
        assert!(!endpoints.is_empty());
        assert!(endpoints.iter().all(|url| url.as_str().unwrap().starts_with("https://")), "{endpoints:?}");
        assert!(updater["dangerousInsecureTransportProtocol"].is_null());
        assert_eq!(updater["requireSignedVersion"], true);
        assert!(!updater["pubkey"].as_str().unwrap().is_empty());
        // Builds made without the release key stay possible: only a release asks for updater bundles.
        assert!(config["bundle"]["createUpdaterArtifacts"].is_null());
        let release: serde_json::Value = serde_json::from_str(include_str!("../tauri.release.conf.json")).unwrap();
        assert_eq!(release["bundle"]["createUpdaterArtifacts"], true);
    }
}
