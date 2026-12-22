//! Studio's AI panel (docs/ai-assistants.md): questions from a model running
//! on the quizmaster's computer, through a server that speaks the OpenAI
//! chat completions API (Ollama, LM Studio, llama.cpp's server). What is
//! sent and how the reply becomes slides is `quiz_ai::local_model`; here the
//! requests are sent, streamed back and cancelled.
//!
//! With the quizmaster's leave (`QuestionRequest::internet`), the model
//! first says what to look up, and the app searches for it and reads the
//! pages (`research`, `quiz_ai::web_page`) before the model writes.
//!
//! A request is refused during a show, and a show that begins cancels the
//! request under way (`cancel_for_show`): a model takes the computer's
//! processor and memory for minutes, which a live show must not compete
//! with. The app stops waiting at once and says so (`LocalModelStoppedForShow`),
//! but the server hears of it only when the app drops the connection at the
//! model's next word: a model that is still reading a long request works on
//! until it writes, at most `FIRST_WORD_TIMEOUT`.

use crate::ai::SavedAiSettings;
use crate::editor;
use crate::error::{AppError, CmdResult};
use crate::{off_ui, refuse_during_show};
use quiz_ai::asking::{self, Halt, Reading, Research};
use quiz_ai::local_model::{self, FoundServer, LocalModel, LocalModelInfo, QuestionRequest, ReplyError, RequestError};
use quiz_ai::web_page::{self, Source, Url};
use crate::themes::Themes;
use quiz_ai::quiz_edits::{self, QuizChange};
use quiz_core::{QuizLanguage, Theme};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::BufReader;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

pub use quiz_ai::asking::LocalModelProgress;

/// How long a server may take to answer that it is there.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the list of models may take.
const LIST_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a model may take before it writes: loading a large model and
/// reading pictures on a processor without a graphics card takes minutes.
const FIRST_WORD_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How long a whole reply may take.
const REPLY_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Most bytes read of a reply or an error.
const MAX_REPLY_BYTES: u64 = 16 << 20;
/// How often a waiting request looks whether it was cancelled.
const CANCEL_CHECK: Duration = Duration::from_millis(100);

/// How long a web page or a search may take.
const WEB_TIMEOUT: Duration = Duration::from_secs(20);

/// The changes the model made to the quiz, as the editor applies them, and
/// what they come from.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct AiChanges {
    pub changes: Vec<QuizChange>,
    /// How many of the model's changes could not be read and were left out.
    pub left_out: usize,
    /// Values the changes made wrote that the quiz could not read, so they
    /// were left out or brought into range (`Resolved::dropped`).
    pub dropped: Vec<quiz_core::ValidationError>,
    /// What the model says it changed, for the quizmaster.
    pub summary: String,
    /// The web pages read for them.
    pub sources: Vec<Source>,
    /// Whether a search or a page the request needed could not be read.
    pub web_failed: bool,
}

/// The request under way, one at a time, and how to cancel it.
#[derive(Default)]
pub struct LocalModelState {
    asking: AtomicBool,
    /// Set to cancel the latest request. Each request has its own, so a
    /// cancelled one whose thread still waits on the server is not asked
    /// on by the next.
    cancelled: Mutex<Arc<AtomicBool>>,
}

impl LocalModelState {
    /// Begins a request, unless one is under way: the mark goes when the
    /// first of the two given back does, and the second cancels it.
    fn begin(&self) -> CmdResult<(Asking<'_>, Arc<AtomicBool>)> {
        if self.asking.swap(true, Ordering::SeqCst) {
            return Err(AppError::LocalModelBusy);
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        *self.cancelled.lock().unwrap_or_else(PoisonError::into_inner) = cancelled.clone();
        Ok((Asking(&self.asking), cancelled))
    }

    fn cancel(&self) {
        self.cancelled.lock().unwrap_or_else(PoisonError::into_inner).store(true, Ordering::SeqCst);
    }
}

/// A request under way (`LocalModelState::begin`).
struct Asking<'a>(&'a AtomicBool);

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Cancels a request to the model as a show begins.
pub(crate) fn cancel_for_show(app: &AppHandle) {
    if let Some(state) = app.try_state::<LocalModelState>() {
        state.cancel();
    }
}

/// `cancelled`, or `LocalModelStoppedForShow` when a show has begun, which
/// is what cancelled it: the quizmaster is told why the panel stopped.
pub(crate) fn stopped_for_show(app: &AppHandle, cancelled: AppError) -> AppError {
    if refuse_during_show(app).is_err() {
        AppError::LocalModelStoppedForShow
    } else {
        cancelled
    }
}

/// The model the AI panel asks (none until the quizmaster chose one) and
/// what a request may carry.
#[tauri::command]
pub fn ai_local_model(saved: State<'_, SavedAiSettings>) -> LocalModelInfo {
    LocalModelInfo::new(saved.get().local_model)
}

/// The models the server at `url` offers.
#[tauri::command]
pub async fn ai_local_models(url: String) -> CmdResult<Vec<String>> {
    off_ui(move || models_at(&url, Wait::FirstWord(LIST_TIMEOUT))).await
}

/// How long the app waits for one address in all (connecting, the reply
/// and its body) when it looks for servers: a server that is there answers
/// at once, and a closed or silent address must not hold the search.
const FIND_TIMEOUT: Duration = Duration::from_millis(2_500);

/// The model servers running on this computer, with their models: those at
/// the usual addresses (`local_model::KNOWN_SERVERS`) and the chosen one's,
/// all asked at once. A server that does not answer, or not with a list of
/// models, is left out.
#[tauri::command]
pub async fn ai_find_local_models(saved: State<'_, SavedAiSettings>) -> CmdResult<Vec<FoundServer>> {
    let addresses = local_model::server_addresses(saved.get().local_model.as_ref());
    off_ui(move || {
        let asking: Vec<_> = addresses
            .into_iter()
            .map(|(name, url)| std::thread::spawn(move || models_at(&url, Wait::AtMost(FIND_TIMEOUT)).ok().map(|models| FoundServer { name, url, models })))
            .collect();
        Ok(asking.into_iter().filter_map(|thread| thread.join().ok().flatten()).collect())
    })
    .await
}

/// How long a request for a server's models may wait.
#[derive(Clone, Copy)]
enum Wait {
    /// For the reply to begin; then as long as any reply.
    FirstWord(Duration),
    /// For everything.
    AtMost(Duration),
}

/// The models the server at `url` offers, waiting as `wait` says.
fn models_at(url: &str, wait: Wait) -> CmdResult<Vec<String>> {
    if !LocalModel::usable_url(url) {
        return Err(AppError::LocalModelBadUrl { url: url.to_string() });
    }
    let address = LocalModel::models_url(url);
    let agent = match wait {
        Wait::FirstWord(first_word) => agent(&address, first_word),
        Wait::AtMost(all) => agent_within(&address, all),
    };
    let mut response = agent.get(&address).call().map_err(|e| unreachable(url, e))?;
    let body = read_body(&mut response, url)?;
    if !response.status().is_success() {
        return Err(AppError::LocalModelRefused { status: response.status().as_u16(), detail: local_model::error_detail(&body) });
    }
    local_model::read_models(&body).ok_or(AppError::LocalModelNoList { url: url.to_string() })
}

/// Keeps the model the AI panel asks.
#[tauri::command]
pub async fn ai_set_local_model(app: AppHandle, url: String, model: String) -> CmdResult<LocalModel> {
    off_ui(move || {
        let chosen = LocalModel::new(&url, &model);
        if chosen.url.is_empty() || chosen.model.is_empty() {
            return Err(AppError::LocalModelNotChosen);
        }
        if !LocalModel::usable_url(&chosen.url) {
            return Err(AppError::LocalModelBadUrl { url: chosen.url });
        }
        app.state::<SavedAiSettings>().change(|settings| settings.local_model = Some(chosen.clone()))?;
        Ok(chosen)
    })
    .await
}

/// The text of a text file added to the AI panel, sent as its first bytes
/// (at most four for each character a request takes), decoded as the
/// spreadsheet import decodes a CSV (`quiz_file::decode_text_start`).
#[tauri::command]
pub fn editor_read_text(request: tauri::ipc::Request<'_>) -> CmdResult<String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err(AppError::system("a text file comes as its bytes")) };
    Ok(quiz_file::decode_text_start(&bytes[..bytes.len().min(local_model::MAX_TEXT_CHARS * 4)]).into_owned())
}

/// Asks the chosen model to change the quiz `asked` holds (`quiz_edits`),
/// for the editor to apply as one undo step. The files the request names
/// must be the draft's already (`editor_add_dropped_media`); one that is
/// not is on no slide. `progress` hears how far the model is. Cancelled by
/// `editor_ask_local_model_cancel` or a show that begins: the command
/// ends at once, and the connection closes as the server next writes, so
/// the server stops too.
#[tauri::command]
pub async fn editor_ask_local_model(app: AppHandle, draft: String, mut asked: QuestionRequest, progress: Channel<LocalModelProgress>) -> CmdResult<AiChanges> {
    let state = app.state::<LocalModelState>();
    // Begun first, so a cancel from now on reaches this request.
    let (_asking, cancelled) = state.begin()?;
    let model = chosen_model(&app)?;
    let themes = app.state::<Themes>().list().iter().map(|theme| (theme.id.clone(), theme_name(theme, asked.language))).collect();
    asked.themes = themes;
    asked.fonts = crate::fonts::installed_fonts().await;
    asked.instructions = app.state::<SavedAiSettings>().get().instructions().to_string();
    // Checked before anything is looked up.
    local_model::request(&model, &asked, None, local_model::MAX_TEXT_CHARS)?;
    let media = editor::draft_media(app.clone(), draft, asked.attachments.iter().map(|a| a.media.clone()).collect()).await?;
    let media = asking::slide_media(&asked.attachments, media);
    if cancelled.load(Ordering::SeqCst) {
        return Err(stopped_for_show(&app, AppError::LocalModelCancelled));
    }
    let quiz = asked.quiz.clone().unwrap_or_else(|| quiz_core::Quiz::new("", Vec::new()));
    let (selected, theme_ids): (Option<usize>, Vec<String>) = (asked.selected, asked.themes.iter().map(|(id, _)| id.clone()).collect());
    let (content, cut_off, found) = off_ui(move || {
        cancellably(cancelled, move |stop| {
            let tell = |step: LocalModelProgress| {
                let _ = progress.send(step);
            };
            find_and_write(&model, &Server::of(&model), &asked, stop, tell)
        })
    })
    .await
    .map_err(|e| if e == AppError::LocalModelCancelled { stopped_for_show(&app, e) } else { e })?;
    let edits = local_model::read_changes(&content, cut_off).map_err(|e| match e {
        ReplyError::CutOff => AppError::LocalModelCutOff,
        ReplyError::NoChanges => AppError::LocalModelNoChanges,
        ReplyError::NotChanges => AppError::LocalModelNotChanges,
    })?;
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let resolved = quiz_edits::resolve(&quiz, &edits, &media, selected, &theme_ids, seed);
    if resolved.changes.is_empty() {
        return Err(AppError::LocalModelNoChanges);
    }
    Ok(AiChanges { changes: resolved.changes, left_out: resolved.left_out, dropped: resolved.dropped, summary: edits.summary, sources: found.sources, web_failed: found.failed })
}

/// The model's turn of the conversation about the quiz, as the panel shows it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ChatReply {
    pub text: String,
    /// Whether the model stopped at its length limit before it ended.
    pub cut_off: bool,
    /// The web pages read for it.
    pub sources: Vec<Source>,
    /// Whether a search or a page could not be read.
    pub web_failed: bool,
    /// What was found on the internet so far in the conversation
    /// (`QuestionRequest::notes`), which the panel sends with the next
    /// message and with the request for the questions.
    pub notes: Option<String>,
}

/// The model's next turn of the conversation about the quiz that `asked`
/// holds (`asking::chat`), after it looked up on the internet what the
/// latest message needs, when it may. `progress` hears the words as they
/// come (`LocalModelProgress::Said`). Refused during a show, and cancelled
/// as `editor_ask_local_model` is.
#[tauri::command]
pub async fn editor_chat_local_model(app: AppHandle, mut asked: QuestionRequest, progress: Channel<LocalModelProgress>) -> CmdResult<ChatReply> {
    let state = app.state::<LocalModelState>();
    // Begun first, so a cancel from now on reaches this request.
    let (_asking, cancelled) = state.begin()?;
    let model = chosen_model(&app)?;
    asked.themes = app.state::<Themes>().list().iter().map(|theme| (theme.id.clone(), theme_name(theme, asked.language))).collect();
    asked.fonts = crate::fonts::installed_fonts().await;
    asked.instructions = app.state::<SavedAiSettings>().get().instructions().to_string();
    // Checked before anything is looked up.
    local_model::chat_request(&model, &asked, None, local_model::MAX_TEXT_CHARS)?;
    off_ui(move || {
        cancellably(cancelled, move |stop| {
            let tell = |step: LocalModelProgress| {
                let _ = progress.send(step);
            };
            chat_turn(&model, &Server::of(&model), &asked, stop, tell)
        })
    })
    .await
    .map_err(|e| if e == AppError::LocalModelCancelled { stopped_for_show(&app, e) } else { e })
}

/// A theme's name in the quiz's language, which the model is shown.
fn theme_name(theme: &Theme, language: QuizLanguage) -> String {
    match language {
        QuizLanguage::Cs => theme.name.cs.clone(),
        QuizLanguage::En => theme.name.en.clone(),
    }
}

/// The model the quizmaster chose, unless a show runs.
fn chosen_model(app: &AppHandle) -> CmdResult<LocalModel> {
    refuse_during_show(app)?;
    let model = app.state::<SavedAiSettings>().get().local_model.ok_or(AppError::LocalModelNotChosen)?;
    if !LocalModel::usable_url(&model.url) {
        return Err(AppError::LocalModelBadUrl { url: model.url });
    }
    Ok(model)
}

/// What the latest message of `asked` needs from the internet, when it may
/// be looked up (`asking::research`; `for_quiz` when the questions are to
/// be written, which then reads all the sites the quizmaster named).
fn look_up(model: &LocalModel, server: &Server, asked: &QuestionRequest, stop: &AtomicBool, tell: &impl Fn(LocalModelProgress), for_quiz: bool) -> CmdResult<Research> {
    // Pages on this computer or the local network only when the quizmaster named them, redirects included:
    // in the same messages whose sites are read (`asking::research`).
    let typed = web_page::addresses_in(&asked.read_from(for_quiz));
    let plan = |body: Value, thinking: &dyn Fn(LocalModelProgress)| {
        ask(model, server, body, stop, Reading::PLAN, thinking).inspect_err(|e| {
            if *e != AppError::LocalModelCancelled {
                crate::app_log::note(&format!("local model: no research plan ({e})"));
            }
        })
    };
    asking::research(model, asked, stop, tell, plan, |url| fetch_html(url, &typed), for_quiz)
}

/// Whether a request did not fit the model: asked again shorter (`asking::write_changes`).
fn too_much(error: &AppError) -> bool {
    matches!(error, AppError::LocalModelContextFull { .. } | AppError::LocalModelThoughtTooLong)
}

/// Looks up on the internet what `asked` needs when it may (with notes from
/// the conversation, only the sites its latest message names), then asks `model` for the questions
/// (`asking::write_changes`): the model's text, whether it stopped at its
/// length limit, and what was found.
fn find_and_write(model: &LocalModel, server: &Server, asked: &QuestionRequest, stop: &AtomicBool, tell: impl Fn(LocalModelProgress)) -> CmdResult<(String, bool, Research)> {
    // With notes from the conversation, only sites named in the latest message are read.
    let found = match asked.research_scope(true) {
        Some(whole) => look_up(model, server, asked, stop, &tell, whole)?,
        None => Research::default(),
    };
    let (content, cut_off) = asking::write_changes(model, asked, &found, |body| ask(model, server, body, stop, Reading::CHANGES, &tell), too_much)?;
    Ok((content, cut_off, found))
}

/// The model's turn of the conversation `asked` holds, with what the latest
/// message needs from the internet when it may (`editor_chat_local_model`).
fn chat_turn(model: &LocalModel, server: &Server, asked: &QuestionRequest, stop: &AtomicBool, tell: impl Fn(LocalModelProgress)) -> CmdResult<ChatReply> {
    let found = match asked.research_scope(false) {
        Some(whole) => look_up(model, server, asked, stop, &tell, whole)?,
        None => Research::default(),
    };
    let (content, cut_off) = asking::chat(model, asked, &found, |body| ask(model, server, body, stop, Reading::CHAT, &tell), too_much)?;
    let text = local_model::said(&content);
    if text.is_empty() {
        return Err(AppError::LocalModelSaidNothing);
    }
    let notes = local_model::notes(asked.notes.as_deref(), found.text(local_model::MAX_TEXT_CHARS).as_deref());
    Ok(ChatReply { text, cut_off, sources: found.sources, web_failed: found.failed, notes })
}

impl From<RequestError> for AppError {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::Empty => AppError::LocalModelNothingAsked,
            RequestError::TooManyFiles { max } => AppError::LocalModelTooManyFiles { max },
            RequestError::TooManyPictures { max } => AppError::LocalModelTooManyPictures { max },
            RequestError::NotAPicture => AppError::system("a picture for the model is not a data URL"),
        }
    }
}

impl From<Halt> for AppError {
    fn from(halt: Halt) -> Self {
        match halt {
            Halt::Cancelled => AppError::LocalModelCancelled,
            Halt::ThoughtTooLong => AppError::LocalModelThoughtTooLong,
            Halt::Failed { detail } => AppError::LocalModelFailed { detail },
            Halt::NotACompletion => AppError::LocalModelNotChanges,
        }
    }
}

/// A client for the web page at `url`: a time limit, no redirects of its
/// own (`fetch_html` checks each), and the system's proxy unless `url` is
/// on this computer. Unless the request named the page's host (`named`),
/// it connects only to addresses on the internet (`InternetOnly`).
fn web_agent(url: &Url, named: bool) -> ureq::Agent {
    let config = ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).timeout_global(Some(WEB_TIMEOUT)).user_agent("Mozilla/5.0 (compatible; Buzzdome)");
    let config = if is_this_computer(url.as_str()) { config.proxy(None) } else { config }.build();
    match url.host_str() {
        Some(host) if !named => ureq::Agent::with_parts(config, DefaultConnector::default(), InternetOnly { host: host.to_string(), system: DefaultResolver::default() }),
        _ => config.into(),
    }
}

/// Looks names up as the system does, and refuses the page's `host` when
/// any address it resolves to is on this computer or the local network
/// (`web_page::is_local_address`): a public name in a search result, a
/// link or a redirect can point there (`127.0.0.1.nip.io`, or a name whose
/// owner answers with the router's address). The connection goes to the
/// addresses checked here, so a second lookup cannot answer differently.
/// A proxy looks the page's name up itself; its own name is not checked.
#[derive(Debug)]
struct InternetOnly {
    host: String,
    system: DefaultResolver,
}

impl Resolver for InternetOnly {
    fn resolve(&self, uri: &ureq::http::Uri, config: &ureq::config::Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.system.resolve(uri, config, timeout)?;
        let of_page = uri.host().is_some_and(|host| host.eq_ignore_ascii_case(&self.host));
        if of_page && found.iter().any(|address| web_page::is_local_address(address.ip())) {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(found)
    }
}

/// Redirects a page may take, as a browser follows them.
const MAX_REDIRECTS: usize = 5;

/// The page at `url` as HTML, with the address it was read at after its
/// redirects; None for one that is not there, is no web page, or redirects
/// to this computer or the local network when the request did not name that
/// address (`web_page::may_read` against `typed`, and `InternetOnly` for
/// what a name resolves to).
fn fetch_html(url: &str, typed: &[Url]) -> Option<(String, String)> {
    let mut at = Url::parse(url).ok()?;
    for _ in 0..=MAX_REDIRECTS {
        if !web_page::may_read(&at, typed) {
            return None;
        }
        let mut response = web_agent(&at, web_page::typed_host(&at, typed)).get(at.as_str()).header("Accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.5").header("Accept-Language", "cs,en;q=0.8").call().ok()?;
        if response.status().is_redirection() {
            let location = response.headers().get("location").and_then(|v| v.to_str().ok())?;
            at = at.join(location).ok().filter(|next| matches!(next.scheme(), "http" | "https"))?;
            continue;
        }
        let content_type = response.headers().get("content-type").and_then(|v| v.to_str().ok()).map(str::to_string);
        if !response.status().is_success() || content_type.as_deref().is_some_and(|t| !t.contains("html") && !t.starts_with("text/")) {
            return None;
        }
        let bytes = crate::read_at_most(response.body_mut(), web_page::MAX_PAGE_BYTES).ok()?;
        return Some((at.to_string(), web_page::page_html(&bytes, content_type.as_deref())));
    }
    None
}

/// Cancels the request under way; it then fails with `localModelCancelled`.
#[tauri::command]
pub fn editor_ask_local_model_cancel(state: State<'_, LocalModelState>) {
    state.cancel();
}

/// Runs `job` on a thread of its own and waits for it, which ends at once
/// when `cancelled` is set: a server that takes minutes before it writes
/// (loading the model, reading the pictures) does not keep the panel
/// waiting. The job sees `cancelled` too and stops at its next step, or
/// its connection closes when the server next writes or at its time limit;
/// `cancelled` stays set for it, as the next request has its own.
fn cancellably<T: Send + 'static>(cancelled: Arc<AtomicBool>, job: impl FnOnce(&AtomicBool) -> CmdResult<T> + Send + 'static) -> CmdResult<T> {
    let (sender, receiver) = mpsc::channel();
    let stop = cancelled.clone();
    std::thread::spawn(move || {
        let _ = sender.send(job(&stop));
    });
    loop {
        match receiver.recv_timeout(CANCEL_CHECK) {
            Ok(reply) => return reply,
            Err(mpsc::RecvTimeoutError::Timeout) if cancelled.load(Ordering::SeqCst) => return Err(AppError::LocalModelCancelled),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(AppError::system("the request to the model stopped")),
        }
    }
}

/// What kind of server the model is on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Server {
    /// Any server of the OpenAI chat completions API.
    OpenAi,
    /// Ollama, asked through its own API at `root` (`local_model::for_ollama`),
    /// which sets the model's context: its OpenAI-compatible API cannot,
    /// and Ollama's default leaves a reasoning model no room to answer.
    /// `most` is the model's own longest context.
    Ollama { root: String, most: Option<u32> },
}

impl Server {
    /// The server of `model`: Ollama when `/api/version` there answers as
    /// Ollama does, else any OpenAI-compatible one.
    fn of(model: &LocalModel) -> Server {
        let root = local_model::ollama_root(&model.url);
        let version = format!("{root}/api/version");
        let agent = agent(&version, CONNECT_TIMEOUT);
        let answers = |response: Result<ureq::http::Response<ureq::Body>, ureq::Error>| -> Option<Value> {
            let mut response = response.ok().filter(|r| r.status().is_success())?;
            serde_json::from_str(&read_body(&mut response, &model.url).ok()?).ok()
        };
        if answers(agent.get(&version).call()).and_then(|v| v.get("version").cloned()).is_none() {
            return Server::OpenAi;
        }
        let show = format!("{root}/api/show");
        let most = answers(agent.post(&show).header("Content-Type", "application/json").send(json!({ "model": model.model }).to_string())).and_then(|v| local_model::model_context(&v));
        Server::Ollama { root, most }
    }
}

/// Sends `body`, a chat completion request, to `model`'s server as a
/// streamed request (in Ollama's own form on `Server::Ollama`) and gives
/// back the model's text and whether it stopped at its length limit, read
/// as `reading` says. A server that refuses the response format or the
/// reasoning setting is asked again without them
/// (`local_model::without_extras`).
fn ask(model: &LocalModel, server: &Server, body: Value, cancelled: &AtomicBool, reading: Reading, progress: impl Fn(LocalModelProgress)) -> CmdResult<(String, bool)> {
    let (address, body) = match server {
        Server::OpenAi => (model.chat_url(), local_model::streamed(body)),
        Server::Ollama { root, most } => {
            let mut native = local_model::for_ollama(&local_model::streamed(body), 0);
            let context = local_model::ollama_context(&native, *most);
            if !local_model::ollama_fits(&native, context) {
                return Err(AppError::LocalModelContextFull { model: model.model.clone() });
            }
            native["options"]["num_ctx"] = json!(context);
            (format!("{root}/api/chat"), native)
        }
    };
    let agent = agent(&address, FIRST_WORD_TIMEOUT);
    // A request cancelled meanwhile (a show began while a page was read) is not sent: the model would work on during the show.
    let send = |body: &Value| {
        if cancelled.load(Ordering::SeqCst) {
            return Err(AppError::LocalModelCancelled);
        }
        agent.post(&address).header("Content-Type", "application/json").send(body.to_string()).map_err(|e| unreachable(&model.url, e))
    };
    let mut body = body;
    let mut response = send(&body)?;
    if !response.status().is_success() {
        let mut detail = local_model::error_detail(&read_body(&mut response, &model.url)?);
        // A computer without the memory for the context Ollama was asked for is asked again with less.
        let asked_for = body.pointer("/options/num_ctx").and_then(Value::as_u64).unwrap_or(0);
        if asked_for > u64::from(local_model::OLLAMA_SMALL_CONTEXT) && local_model::short_of_memory(&detail) {
            body["options"]["num_ctx"] = json!(local_model::OLLAMA_SMALL_CONTEXT);
            if !local_model::ollama_fits(&body, local_model::OLLAMA_SMALL_CONTEXT) {
                return Err(AppError::LocalModelContextFull { model: model.model.clone() });
            }
            response = send(&body)?;
            if !response.status().is_success() {
                detail = local_model::error_detail(&read_body(&mut response, &model.url)?);
            }
        }
        if !response.status().is_success() {
            if !local_model::refuses_extras(&detail) || !local_model::has_extras(&body) {
                return Err(refused(response.status().as_u16(), detail, &model.model));
            }
            response = send(&local_model::without_extras(body))?;
            if !response.status().is_success() {
                let detail = local_model::error_detail(&read_body(&mut response, &model.url)?);
                return Err(refused(response.status().as_u16(), detail, &model.model));
            }
        }
    }
    let reader = crate::AtMost::new(response.into_body().into_with_config().limit(MAX_REPLY_BYTES).reader(), MAX_REPLY_BYTES);
    asking::read_stream(BufReader::new(reader), cancelled, reading, progress, stream_failed)
}

/// A client for a model's server at `address`: plain HTTP is fine, as the
/// server is usually this computer; a proxy set for the system is not used
/// for this computer's own address.
fn agent(address: &str, first_word: Duration) -> ureq::Agent {
    client(address, ureq::Agent::config_builder().timeout_recv_response(Some(first_word)).timeout_recv_body(Some(REPLY_TIMEOUT)))
}

/// A client like `agent` whose request may take `all` in all.
fn agent_within(address: &str, all: Duration) -> ureq::Agent {
    client(address, ureq::Agent::config_builder().timeout_global(Some(all)))
}

/// A client for a model's server at `address`, with `config`'s timeouts.
fn client(address: &str, config: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>) -> ureq::Agent {
    let config = config
        .http_status_as_error(false)
        // The address the quizmaster gave, and no other it sends on to.
        .max_redirects(0)
        .timeout_connect(Some(CONNECT_TIMEOUT));
    let config = if is_this_computer(address) { config.proxy(None) } else { config };
    config.build().into()
}

/// Whether `address` names this computer.
fn is_this_computer(address: &str) -> bool {
    let Ok(uri) = address.parse::<ureq::http::Uri>() else { return false };
    let Some(host) = uri.host() else { return false };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn read_body(response: &mut ureq::http::Response<ureq::Body>, url: &str) -> CmdResult<String> {
    let bytes = crate::read_at_most(response.body_mut(), MAX_REPLY_BYTES).map_err(|e| unreachable(url, e))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// A request that did not get a reply from the server at `url`.
fn unreachable(url: &str, error: ureq::Error) -> AppError {
    match error {
        ureq::Error::Timeout(_) => AppError::LocalModelTimedOut,
        ureq::Error::BadUri(_) | ureq::Error::Http(_) => AppError::LocalModelBadUrl { url: url.to_string() },
        other => AppError::LocalModelUnreachable { url: url.to_string(), detail: other.to_string() },
    }
}

/// The server refused the request; a model it does not have, and a request
/// too long for its context, are said so.
fn refused(status: u16, detail: String, model: &str) -> AppError {
    if status == 404 && detail.to_lowercase().contains("not found") {
        AppError::LocalModelMissing { model: model.to_string() }
    } else if local_model::context_full(&detail) {
        AppError::LocalModelContextFull { model: model.to_string() }
    } else {
        AppError::LocalModelRefused { status, detail }
    }
}

fn stream_failed(error: std::io::Error) -> AppError {
    if error.kind() == std::io::ErrorKind::TimedOut {
        AppError::LocalModelTimedOut
    } else {
        AppError::LocalModelInterrupted { detail: error.to_string() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quiz_ai::local_model::{Attachment, AttachmentContent, DEFAULT_URL};
    use quiz_core::QuizLanguage;
    use std::io::{BufRead, Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;

    /// A server on this computer that answers each request with the next of
    /// `replies` (status and body) and keeps the requests' bodies.
    fn server(replies: Vec<(u16, &'static str, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
        server_for(|_| replies)
    }

    /// `server`, with replies that may name its own address (`http://127.0.0.1:<port>`).
    fn server_for(replies: impl FnOnce(&str) -> Vec<(u16, &'static str, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let replies = replies(&base);
        let url = format!("{base}/v1");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        std::thread::spawn(move || {
            for (status, kind, body) in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                let mut first = String::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if first.is_empty() {
                        first = line.clone();
                    }
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if line == "\r\n" {
                        break;
                    }
                }
                let mut request = vec![0; length];
                reader.read_exact(&mut request).unwrap();
                // A page asked for (no body) is kept as its request line.
                let request = String::from_utf8(request).unwrap();
                kept.lock().unwrap().push(if request.is_empty() { first.trim().to_string() } else { request });
                // A redirect's body is where it points.
                let location = if (300..400).contains(&status) { format!("Location: {body}\r\n") } else { String::new() };
                let head = format!("HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body.as_bytes());
            }
        });
        (url, seen)
    }

    fn sse(texts: &[&str]) -> String {
        let mut body: String = texts.iter().map(|text| format!("data: {}\n\n", serde_json::json!({ "choices": [{ "delta": { "content": text }, "finish_reason": null }] }))).collect();
        body.push_str("data: [DONE]\n\n");
        body
    }

    fn asked() -> QuestionRequest {
        let picture = Attachment { name: "a.jpg".into(), media: Some("media/a.jpg".into()), content: AttachmentContent::Picture { image: "data:image/jpeg;base64,AAAA".into() } };
        QuestionRequest { prompt: "Kvíz".into(), attachments: vec![picture], language: QuizLanguage::Cs, internet: false, ..Default::default() }
    }

    fn ask_server(url: &str) -> (CmdResult<(String, bool)>, usize) {
        let model = LocalModel::new(url, "gemma3");
        let body = local_model::request(&model, &asked(), None, local_model::MAX_TEXT_CHARS).unwrap();
        let told = Arc::new(AtomicUsize::new(0));
        let counted = told.clone();
        let reply = ask(&model, &Server::OpenAi, body, &AtomicBool::new(false), Reading::CHANGES, move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
        });
        (reply, told.load(Ordering::SeqCst))
    }

    #[test]
    fn a_streamed_reply_is_put_together_and_its_progress_told() {
        let json = r#"{"changes":[{"action":"add","slides":[{"type":"question","text":"Co je na obrázku?","answers":["Most","Řeka"]}]}],"summary":"Přidal jsem otázku."}"#;
        let (first, rest) = json.split_at(30);
        let (url, seen) = server(vec![(200, "text/event-stream", sse(&[first, rest]))]);
        let (reply, told) = ask_server(&url);
        assert_eq!(reply, Ok((json.to_string(), false)));
        assert!(told >= 1);
        let sent: Value = serde_json::from_str(&seen.lock().unwrap()[0]).unwrap();
        assert_eq!((sent["stream"].as_bool(), sent["model"].as_str()), (Some(true), Some("gemma3")));
        assert!(sent["response_format"].is_object());
    }

    #[test]
    fn a_server_that_refuses_the_format_is_asked_again_without_it() {
        let error = r#"{"error":{"message":"response_format json_schema is not supported"}}"#.to_string();
        let (url, seen) = server(vec![(400, "application/json", error), (200, "text/event-stream", sse(&["[]"]))]);
        assert_eq!(ask_server(&url).0, Ok(("[]".to_string(), false)));
        let sent: Value = serde_json::from_str(&seen.lock().unwrap()[1]).unwrap();
        assert!(sent.get("response_format").is_none());
    }

    #[test]
    fn a_reply_sent_whole_is_read_too() {
        let whole = serde_json::json!({ "choices": [{ "message": { "content": "[]" }, "finish_reason": "length" }] }).to_string();
        let (url, _) = server(vec![(200, "application/json", whole)]);
        assert_eq!(ask_server(&url).0, Ok(("[]".to_string(), true)));
    }

    #[test]
    fn a_missing_model_and_other_refusals_are_told_apart() {
        let missing = r#"{"error":{"message":"model \"gemma3\" not found, try pulling it first"}}"#.to_string();
        let (url, _) = server(vec![(404, "application/json", missing), (500, "text/plain", "out of memory".into())]);
        assert_eq!(ask_server(&url).0, Err(AppError::LocalModelMissing { model: "gemma3".into() }));
        assert_eq!(ask_server(&url).0, Err(AppError::LocalModelRefused { status: 500, detail: "out of memory".into() }));
    }

    #[test]
    fn no_server_is_said_so_with_its_address() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{port}/v1");
        assert!(matches!(ask_server(&url).0, Err(AppError::LocalModelUnreachable { url: said, .. }) if said == url));
    }

    #[test]
    fn a_cancel_ends_the_wait_at_once() {
        // A server that accepts but never answers.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/v1", listener.local_addr().unwrap().port());
        let model = LocalModel::new(&url, "m");
        let body = local_model::request(&model, &asked(), None, local_model::MAX_TEXT_CHARS).unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel = cancelled.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            cancel.store(true, Ordering::SeqCst);
        });
        assert_eq!(cancellably(cancelled, move |stop| ask(&model, &Server::OpenAi, body, stop, Reading::CHANGES, |_| {})), Err(AppError::LocalModelCancelled));
        drop(listener);
    }

    #[test]
    fn a_site_the_request_names_is_read_with_its_telling_pages_before_the_model_writes() {
        let (url, seen) = server_for(|base| {
            let plan = serde_json::json!({ "choices": [{ "message": { "content": "{\"queries\":[],\"sites\":[]}" }, "finish_reason": "stop" }] }).to_string();
            let home = format!(r#"<html><head><title>Pekárna Novák</title></head><body><h1>Pečeme od 1921</h1><a href="{base}/o-nas">O nás</a> <a href="/cenik.pdf">Ceník</a></body></html>"#);
            let about = "<html><title>O nás</title><p>Založil ji Jan Novák v Brně.</p></html>".to_string();
            vec![(200, "application/json", plan), (200, "text/html; charset=utf-8", home), (200, "text/html", about), (200, "text/event-stream", sse(&["[]"]))]
        });
        let base = url.trim_end_matches("/v1").to_string();
        let model = LocalModel::new(&url, "m");
        let asked = QuestionRequest { prompt: format!("Kvíz o firmě podle webu {base}/firma"), attachments: vec![], language: QuizLanguage::Cs, internet: true, ..Default::default() };
        let steps = Mutex::new(Vec::new());
        let (_, _, found) = find_and_write(&model, &Server::OpenAi, &asked, &AtomicBool::new(false), |step| steps.lock().unwrap().push(step)).unwrap();
        assert_eq!(found.sources.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Pekárna Novák", "O nás"]);
        assert!(!found.failed);
        let text = found.text(local_model::MAX_TEXT_CHARS).unwrap();
        assert!(text.contains("Pečeme od 1921") && text.contains("Založil ji Jan Novák v Brně."), "{text}");
        assert_eq!(steps.lock().unwrap()[0], LocalModelProgress::Planning);
        // Then the questions are asked with what was found.
        let seen = seen.lock().unwrap();
        assert_eq!(seen[1], "GET /firma HTTP/1.1");
        assert_eq!(seen[2], "GET /o-nas HTTP/1.1");
        assert!(seen[3].contains("Založil ji Jan Novák"));
    }

    #[test]
    fn a_redirect_to_the_local_network_is_not_followed_unless_the_request_named_it() {
        let (url, seen) = server_for(|base| {
            let to_router = (302, "text/html", "http://192.168.1.1/admin".to_string());
            let to_itself = (301, "text/html", format!("{base}/novy"));
            vec![to_router, to_itself, (200, "text/html", "<html><title>Nový</title></html>".into())]
        });
        let base = Url::parse(url.trim_end_matches("/v1")).unwrap();
        assert_eq!(fetch_html(base.join("stary").unwrap().as_str(), std::slice::from_ref(&base)), None);
        let (at, html) = fetch_html(base.join("stary").unwrap().as_str(), std::slice::from_ref(&base)).unwrap();
        assert_eq!((at, html.contains("Nový")), (base.join("novy").unwrap().to_string(), true));
        // A page on this computer the request did not name is not read at all.
        assert_eq!(fetch_html(base.join("stary").unwrap().as_str(), &[]), None);
        assert_eq!(seen.lock().unwrap().len(), 3);
    }

    /// `text` as one gzip member; members may follow each other in one file (RFC 1952).
    fn gzip(text: &[u8]) -> Vec<u8> {
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        gzip.write_all(text).unwrap();
        gzip.finish().unwrap()
    }

    /// A server on this computer that answers one request with the compressed `body`.
    fn gzip_server(kind: &'static str, body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut line, mut length) = (String::new(), 0);
            while line != "\r\n" {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            reader.read_exact(&mut vec![0; length]).unwrap();
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        });
        url
    }

    #[test]
    fn a_streamed_reply_that_unpacks_past_the_limit_fails_rather_than_reads_as_whole() {
        // A piece of text, then empty lines, which count for nothing in the reply but its bytes.
        let start = gzip(sse(&["Most"]).replace("data: [DONE]\n\n", "").as_bytes());
        let lines = gzip(&[b'\n'; 1 << 16]);
        let reply = |unpacked: u64| {
            let body = [start.clone(), lines.repeat((unpacked >> 16) as usize)].concat();
            assert!((body.len() as u64) < MAX_REPLY_BYTES);
            ask_server(&gzip_server("text/event-stream", body)).0
        };
        assert_eq!(reply(1 << 16), Ok(("Most".to_string(), false)));
        let past = reply(MAX_REPLY_BYTES);
        assert!(past.is_err(), "{past:?}");
    }

    #[test]
    fn a_page_that_unpacks_past_the_limit_is_not_read() {
        let member = gzip(&[b' '; 1 << 16]);
        let page = |unpacked: u64| {
            let body = member.repeat((unpacked >> 16) as usize);
            assert!((body.len() as u64) < web_page::MAX_PAGE_BYTES);
            let url = gzip_server("text/html", body);
            fetch_html(&url, &[Url::parse(&url).unwrap()]).map(|(_, html)| html.len() as u64)
        };
        assert_eq!(page(web_page::MAX_PAGE_BYTES), Some(web_page::MAX_PAGE_BYTES));
        assert_eq!(page(web_page::MAX_PAGE_BYTES + (1 << 16)), None);
        assert_eq!(page(64 << 20), None);
    }

    #[test]
    fn a_cancelled_request_is_not_sent_to_the_model() {
        let (url, seen) = server_for(|_| vec![(200, "text/event-stream", sse(&[r#"{"changes":[]}"#]))]);
        let model = LocalModel::new(&url, "gemma3");
        let body = local_model::request(&model, &asked(), None, local_model::MAX_TEXT_CHARS).unwrap();
        assert_eq!(ask(&model, &Server::OpenAi, body, &AtomicBool::new(true), Reading::CHANGES, |_| {}), Err(AppError::LocalModelCancelled));
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn a_name_that_resolves_to_this_computer_is_not_connected_to_unless_the_request_named_it() {
        // `localhost` stands for a public name whose owner points it at a local address:
        // `fetch_html` refuses the name itself earlier (`web_page::may_read`).
        let page = Url::parse("http://localhost:9/").unwrap();
        assert!(matches!(web_agent(&page, false).get(page.as_str()).call(), Err(ureq::Error::HostNotFound)));
        assert!(!matches!(web_agent(&page, true).get(page.as_str()).call(), Err(ureq::Error::HostNotFound)), "a named host is looked up as it is");
    }

    #[test]
    fn a_request_too_long_for_the_context_is_asked_again_shorter() {
        let full = r#"{"error":{"message":"the prompt is longer than the context length currently available to the model"}}"#.to_string();
        let reply = sse(&[r#"{"changes":[]}"#]);
        let (url, seen) = server(vec![(400, "application/json", full.clone()), (200, "text/event-stream", reply), (400, "application/json", full.clone()), (400, "application/json", full)]);
        let model = LocalModel::new(&url, "gemma3:4b");
        let text = Attachment { name: "a.txt".into(), media: None, content: AttachmentContent::Text { text: "slovo ".repeat(5_000) } };
        let asked = QuestionRequest { prompt: "Kvíz".into(), attachments: vec![text], language: QuizLanguage::Cs, internet: false, ..Default::default() };
        assert!(find_and_write(&model, &Server::OpenAi, &asked, &AtomicBool::new(false), |_| {}).is_ok());
        {
            let seen = seen.lock().unwrap();
            assert!(seen[0].len() > local_model::MAX_TEXT_CHARS && seen[1].len() < local_model::MAX_TEXT_CHARS, "{} then {}", seen[0].len(), seen[1].len());
        }
        // Once shortened, a refusal is said so with the model's name.
        assert_eq!(find_and_write(&model, &Server::OpenAi, &asked, &AtomicBool::new(false), |_| {}).map(|_| ()), Err(AppError::LocalModelContextFull { model: "gemma3:4b".into() }));
    }

    #[test]
    fn ollama_is_asked_through_its_own_api_with_room_to_reason_and_reply() {
        let stream = [r#"{"message":{"role":"assistant","content":"","thinking":"Hm"},"done":false}"#, r#"{"message":{"role":"assistant","content":"Navrhuji 3 kola."},"done":false}"#, r#"{"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop"}"#].join("\n");
        let (url, seen) = server(vec![
            (200, "application/json", r#"{"version":"0.12.0"}"#.into()),
            (200, "application/json", r#"{"model_info":{"general.architecture":"qwen3vl","qwen3vl.context_length":262144}}"#.into()),
            (200, "application/x-ndjson", stream),
        ]);
        let model = LocalModel::new(&url, "qwen3-vl:8b");
        let kind = Server::of(&model);
        assert_eq!(kind, Server::Ollama { root: url.trim_end_matches("/v1").into(), most: Some(262_144) });
        let said = Mutex::new(String::new());
        let asked = QuestionRequest { prompt: "Kvíz o Praze".into(), ..Default::default() };
        let reply = chat_turn(&model, &kind, &asked, &AtomicBool::new(false), |step| {
            if let LocalModelProgress::Said { text } = step {
                said.lock().unwrap().push_str(&text);
            }
        })
        .unwrap();
        assert_eq!((reply.text.as_str(), said.lock().unwrap().as_str(), reply.notes), ("Navrhuji 3 kola.", "Navrhuji 3 kola.", None));
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0], "GET /api/version HTTP/1.1");
        assert_eq!(serde_json::from_str::<Value>(&seen[1]).unwrap()["model"], "qwen3-vl:8b");
        let chat: Value = serde_json::from_str(&seen[2]).unwrap();
        assert_eq!((chat["options"]["num_ctx"].as_u64(), chat["stream"].as_bool()), (Some(u64::from(local_model::OLLAMA_CONTEXT)), Some(true)));
        assert!(chat["messages"][1]["content"].as_str().unwrap().contains("Kvíz o Praze"));
    }

    #[test]
    fn ollama_without_the_memory_for_the_context_is_asked_again_with_less() {
        let stream = r#"{"message":{"role":"assistant","content":"Dobře."},"done":true,"done_reason":"stop"}"#.to_string();
        let (url, seen) = server(vec![
            (500, "application/json", r#"{"error":"model requires more system memory (9.1 GiB) than is available (6.0 GiB)"}"#.into()),
            (200, "application/x-ndjson", stream),
        ]);
        let model = LocalModel::new(&url, "qwen3-vl:8b");
        let kind = Server::Ollama { root: url.trim_end_matches("/v1").into(), most: None };
        let asked = QuestionRequest { prompt: "Kvíz o Praze".into(), ..Default::default() };
        let reply = chat_turn(&model, &kind, &asked, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(reply.text, "Dobře.");
        let seen = seen.lock().unwrap();
        let contexts: Vec<_> = seen.iter().map(|body| serde_json::from_str::<Value>(body).unwrap()["options"]["num_ctx"].as_u64()).collect();
        assert_eq!(contexts, [Some(u64::from(local_model::OLLAMA_CONTEXT)), Some(u64::from(local_model::OLLAMA_SMALL_CONTEXT))]);
    }

    #[test]
    fn another_server_is_asked_through_the_openai_api() {
        let (url, _) = server(vec![(404, "text/plain", "404 page not found".into())]);
        assert_eq!(Server::of(&LocalModel::new(&url, "m")), Server::OpenAi);
    }

    #[test]
    fn a_cancelled_request_stays_cancelled_and_one_runs_at_a_time() {
        let state = LocalModelState::default();
        let (asking, first) = state.begin().unwrap();
        assert!(matches!(state.begin(), Err(AppError::LocalModelBusy)));
        state.cancel();
        drop(asking);
        // The next request has its own flag: the first, whose thread may
        // still wait on the server, is not asked on again.
        let (_asking, second) = state.begin().unwrap();
        assert!(first.load(Ordering::SeqCst));
        assert!(!second.load(Ordering::SeqCst));
        state.cancel();
        assert!(second.load(Ordering::SeqCst));
    }

    #[test]
    fn this_computer_is_known_by_its_names() {
        for address in ["http://localhost:11434/v1", "http://127.0.0.1:1234/v1", "http://[::1]:8080/v1", "http://LocalHost/v1"] {
            assert!(is_this_computer(address), "{address}");
        }
        for address in ["http://192.168.1.5:11434/v1", "https://example.com/v1", "http://localhost.example.com/v1", "http://localhost:80@evil.example/v1", "not an address"] {
            assert!(!is_this_computer(address), "{address}");
        }
    }

    /// `bytes` in base64 (RFC 4648), for the live test's picture.
    fn base64(bytes: &[u8]) -> String {
        const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
            for i in 0..4 {
                text.push(if i <= chunk.len() { DIGITS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
            }
        }
        text
    }

    #[test]
    fn base64_is_as_the_rfc_says() {
        assert_eq!([base64(b""), base64(b"f"), base64(b"fo"), base64(b"foo"), base64(b"foob")], ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
    }

    /// Asks a real model, when `BUZZDOME_LIVE_MODEL` names one (and
    /// `BUZZDOME_LIVE_URL` its server, Ollama's by default), about a
    /// picture and a text, and checks that its reply becomes slides that
    /// show the picture (docs/ai-assistants.md). Does nothing otherwise.
    #[test]
    fn live_model_writes_slides_about_a_picture_and_a_text() {
        let Ok(name) = std::env::var("BUZZDOME_LIVE_MODEL") else { return };
        let url = std::env::var("BUZZDOME_LIVE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
        let model = LocalModel::new(&url, &name);
        let image = format!("data:image/png;base64,{}", base64(include_bytes!("../icons/128x128.png")));
        let asked = QuestionRequest {
            prompt: "4 otázky: 2 o obrázku (logo aplikace na kvízy) a 2 o textu, ve dvou kolech.".into(),
            attachments: vec![
                Attachment { name: "logo.png".into(), media: Some("media/logo.png".into()), content: AttachmentContent::Picture { image } },
                Attachment { name: "poznamky.txt".into(), media: None, content: AttachmentContent::Text { text: "Vltava je nejdelší řeka v Česku. Měří 430 km a teče Prahou.".into() } },
            ],
            language: QuizLanguage::Cs,
            internet: false,
            ..Default::default()
        };
        let told = Arc::new(AtomicUsize::new(0));
        let counted = told.clone();
        let started = std::time::Instant::now();
        let (content, cut_off) = cancellably(Arc::new(AtomicBool::new(false)), move |stop| {
            find_and_write(&model, &Server::of(&model), &asked, stop, move |progress| {
                if let LocalModelProgress::Writing { changes, .. } = progress {
                    counted.store(changes, Ordering::SeqCst);
                }
            })
            .map(|(content, cut_off, _)| (content, cut_off))
        })
        .unwrap();
        println!("model wrote in {:?} ({} changes told):\n{content}", started.elapsed(), told.load(Ordering::SeqCst));
        let logo = quiz_edits::AttachedFile { reference: "media/logo.png".into(), kind: quiz_core::MediaKind::Image };
        let slides = live_quiz(&content, cut_off, &[Some(logo), None]).slides;
        for slide in &slides {
            println!("{:?} picture={:?}", slide.content, slide.picture);
        }
        let questions = slides.iter().filter(|s| matches!(s.content, quiz_core::SlideContent::Question(_))).count();
        assert!(questions >= 2, "{questions} questions");
        assert!(matches!(slides.last().unwrap().content, quiz_core::SlideContent::Final { .. }));
        assert!(told.load(Ordering::SeqCst) >= 1, "the progress was told");
        println!("pictures shown: {}", slides.iter().filter(|s| s.picture.is_some()).count());
    }

    /// With `BUZZDOME_LIVE_MODEL`, `LISTENER_MODEL_ROOT` and
    /// `VOICE_MODEL_ROOT` set (folders the speech recognition model and the
    /// reading voice are installed under), the reading voice says a short
    /// talk, the listener writes it down as the panel does with a
    /// recording, and the real model writes questions about it and about a
    /// video's frames and speech. What was heard and written is printed.
    #[test]
    fn live_model_writes_questions_about_what_a_recording_says() {
        let (Ok(name), Some(heard_root), Some(voice_root)) = (std::env::var("BUZZDOME_LIVE_MODEL"), std::env::var_os("LISTENER_MODEL_ROOT"), std::env::var_os("VOICE_MODEL_ROOT")) else { return };
        let say = |text: &str| -> Vec<f32> {
            let line = voice::Line { title: String::new(), question: text.into(), answers: vec![], correct: false, right: vec![], language: QuizLanguage::Cs, voice: 1, speed: quiz_core::DEFAULT_VOICE_SPEED };
            let clip = voice::engine::Engine::load(std::path::Path::new(&voice_root)).unwrap().render(&line).unwrap();
            voice::listen::resampled(&clip.samples, clip.rate)
        };
        let listener = voice::listen::Listener::load(std::path::Path::new(&heard_root), QuizLanguage::Cs).unwrap();
        let started = std::time::Instant::now();
        let talk = listener.transcribe(&say("Hrad Karlštejn založil Karel Čtvrtý v roce 1348. Měl chránit korunovační klenoty. Leží asi třicet kilometrů od Prahy."), |_| {}).unwrap();
        let video_words = listener.transcribe(&say("Na videu vidíte logo aplikace Buzzdome, oranžové tlačítko v modrém kruhu."), |_| {}).unwrap();
        println!("heard in {:?}:\n  {talk}\n  {video_words}", started.elapsed());
        let url = std::env::var("BUZZDOME_LIVE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
        let model = LocalModel::new(&url, &name);
        let image = format!("data:image/png;base64,{}", base64(include_bytes!("../icons/128x128.png")));
        let asked = QuestionRequest {
            prompt: "Udělej 4 otázky: 3 z nahrávky a 1 z videa.".into(),
            attachments: vec![
                Attachment { name: "pruvodce.mp3".into(), media: None, content: AttachmentContent::Recording { words: talk } },
                Attachment { name: "logo.mp4".into(), media: Some("media/logo.mp4".into()), content: AttachmentContent::Video { frames: vec![image.clone(), image], words: video_words } },
            ],
            language: QuizLanguage::Cs,
            internet: false,
            ..Default::default()
        };
        let started = std::time::Instant::now();
        let (content, cut_off) = cancellably(Arc::new(AtomicBool::new(false)), move |stop| find_and_write(&model, &Server::of(&model), &asked, stop, |_| {}).map(|(content, cut_off, _)| (content, cut_off))).unwrap();
        println!("model wrote in {:?}:\n{content}", started.elapsed());
        let video = quiz_edits::AttachedFile { reference: "media/logo.mp4".into(), kind: quiz_core::MediaKind::Video };
        let slides = live_quiz(&content, cut_off, &[None, Some(video)]).slides;
        for slide in &slides {
            println!("{slide:?}");
        }
        let questions = slides.iter().filter(|s| matches!(s.content, quiz_core::SlideContent::Question(_))).count();
        assert!(questions >= 2, "{questions} questions");
    }

    /// With `BUZZDOME_LIVE_MODEL` and `BUZZDOME_LIVE_WEB` set, asks a real
    /// model for a quiz about a company that only the internet knows about:
    /// what it looked up, the pages read and the questions are printed.
    #[test]
    fn live_model_looks_up_a_company_on_the_internet() {
        let (Ok(name), Ok(_)) = (std::env::var("BUZZDOME_LIVE_MODEL"), std::env::var("BUZZDOME_LIVE_WEB")) else { return };
        let url = std::env::var("BUZZDOME_LIVE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
        let model = LocalModel::new(&url, &name);
        let prompt = std::env::var("BUZZDOME_LIVE_PROMPT").unwrap_or_else(|_| "Udělej 5 otázek o firmě Bakerini, pekárně v Brně, podle jejích webových stránek.".into());
        let asked = QuestionRequest { prompt, attachments: vec![], language: QuizLanguage::Cs, internet: true, ..Default::default() };
        let started = std::time::Instant::now();
        let (content, cut_off, found) = cancellably(Arc::new(AtomicBool::new(false)), move |stop| {
            let tell = |step: LocalModelProgress| println!("{:?} {step:?}", std::time::Instant::now() - started);
            find_and_write(&model, &Server::of(&model), &asked, stop, tell)
        })
        .unwrap();
        println!("in {:?}; pages read: {:?}; a search or page failed: {}", started.elapsed(), found.sources, found.failed);
        println!("found:\n{}\n\nmodel wrote:\n{content}", found.text(local_model::MAX_TEXT_CHARS).as_deref().unwrap_or("(nothing)"));
        assert!(!live_quiz(&content, cut_off, &[]).slides.is_empty());
        assert!(!found.sources.is_empty(), "nothing was read");
    }

    /// The empty quiz a live model was asked to change, with its changes made.
    fn live_quiz(content: &str, cut_off: bool, media: &[Option<quiz_edits::AttachedFile>]) -> quiz_core::Quiz {
        let empty = quiz_core::Quiz::new("", Vec::new());
        let edits = local_model::read_changes(content, cut_off).unwrap();
        println!("summary: {}", edits.summary);
        let resolved = quiz_edits::resolve(&empty, &edits, media, None, &[], 1);
        println!("{} changes, {} left out", resolved.changes.len(), resolved.left_out);
        quiz_edits::apply(&empty, &resolved.changes)
    }

    #[test]
    fn the_default_address_is_this_computer() {
        assert!(is_this_computer(DEFAULT_URL));
    }
}
