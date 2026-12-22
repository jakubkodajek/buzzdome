import { getVersion } from "@tauri-apps/api/app";
import { Channel, invoke } from "@tauri-apps/api/core";
import type { Lang } from "./i18n";
import type {
  AiConnected,
  AiPage,
  AppError,
  Assistant,
  AvailableUpdate,
  BoardChange,
  Button,
  BuzzerId,
  BuzzerSeen,
  Category,
  Checked,
  ClockView,
  CloseReason,
  Command,
  Cue,
  DeviceInfo,
  EditorDraft,
  FoundServer,
  GameView,
  HostProblem,
  IconColor,
  LearnProgress,
  LightColours,
  LightsDevices,
  LibraryMatches,
  LibraryInfo,
  LightsInfo,
  LightsSetup,
  LightsStatus,
  ListSeparator,
  LocalModel,
  LocalModelInfo,
  LocalModelProgress,
  AiChanges,
  ChatReply,
  MediaKind,
  MediaLibrary,
  MediaNow,
  MenuWords,
  MonitorInfo,
  Picker,
  ProjectorWindow,
  PlayerCommand,
  Press,
  PressEvent,
  QuestionRequest,
  Quiz,
  QuizLanguage,
  RawReport,
  ReceiverInfo,
  Rgb,
  ReceiverStatus,
  RemoteAction,
  RemoteKey,
  RemoteKeyAction,
  SavedDraft,
  SoundChannel,
  SoundLevels,
  SessionSummary,
  SettingsLost,
  SheetExport,
  SheetImport,
  ShowResults,
  SoundBoard,
  Theme,
  UpdateProgress,
  VoiceDownload,
  ListenerModel,
  VoiceClip,
  VoiceLine,
  VoiceModel,
} from "./types";

/** The header that names a file dropped into the window (`media_add_dropped`). */
const DROPPED_NAME_HEADER = "file-name";
/** The header that names the draft a dropped file is for (`editor::DRAFT_HEADER`). */
const DRAFT_HEADER = "draft";

/** The backend commands (`#[tauri::command]` in app/src-tauri). */
export const api = {
  getView: () => invoke<GameView | null>("get_view"),
  /** The show's results so far (spec SF-11). */
  showResults: () => invoke<ShowResults | null>("show_results"),
  /** Writes `rows` of results to a CSV file the quizmaster picks; false when they cancel. */
  exportResults: (rows: string[][], separator: ListSeparator, picker: Picker) => invoke<boolean>("export_results", { rows, separator, picker }),
  /** Opens the system's print dialog for this window, which prints what its print style shows. */
  printWindow: () => invoke<void>("print_window"),
  getQuiz: () => invoke<Quiz | null>("get_quiz"),
  /** Folder of the running quiz's media, ending with a path separator. */
  mediaRoot: () => invoke<string | null>("media_root"),
  /** Why the running show's journal cannot be written, if so. */
  showNotSaved: () => invoke<AppError | null>("show_not_saved"),
  /** Free space in bytes on the disk the shows are saved to; null when the system does not say. */
  showDiskSpace: () => invoke<number | null>("show_disk_space"),
  // The backend opens the file pickers: a window names no file to write.
  /** Picks a quiz file to play, which goes first in `recentFiles` so `startShowFromRecent` starts it; null when they cancel. */
  pickQuizFile: (picker: Picker) => invoke<string | null>("pick_quiz_file", { picker }),
  /**
   * Starts a show of `recent`, a file in `recentFiles`. Over a last show not
   * finished (or not readable) only when `replaceUnfinished`: the
   * quizmaster agreed to it (`startQuestion`); else `unfinishedShow`.
   */
  startShowFromRecent: (recent: string, replaceUnfinished: boolean) => invoke<void>("start_show_from_recent", { recent, replaceUnfinished }),
  /** Quiz files opened, saved or played lately, latest first. */
  recentFiles: () => invoke<string[]>("recent_files"),
  /** Takes `path` off the recent quiz files; the file stays where it is. */
  forgetRecentFile: (path: string) => invoke<void>("forget_recent_file", { path }),
  /** Starts a show of the demo quiz; `replaceUnfinished` as for `startShowFromRecent`. */
  startDemoShow: (replaceUnfinished: boolean) => invoke<void>("start_demo_show", { replaceUnfinished }),
  lastSession: () => invoke<SessionSummary | null>("last_session"),
  /**
   * Resumes the last show, with its quiz file as saved since the show began
   * if `takeEdits` (`SessionSummary.edited`); returns warnings when it runs
   * but not quite as before (its media are missing, other rules, a question
   * started again, a step held, the edits not taken).
   */
  resumeLastSession: (takeEdits: boolean) => invoke<AppError[]>("resume_last_session", { takeEdits }),
  endShow: () => invoke<void>("end_show"),
  /** `seen`: the step the window shows, for a command that moves the show on (`StepGuard`). */
  dispatch: (command: Command, seen: number | null = null) => invoke<void>("dispatch", { command, seen }),
  listMonitors: () => invoke<MonitorInfo[]>("list_monitors"),
  /** Opens the projector on the monitor with this `MonitorInfo.id`, or on one the Director is not on (null). */
  openHostWindow: (monitor: string | null, fullscreen: boolean) =>
    invoke<void>("open_host_window", { monitor, fullscreen }),
  closeHostWindow: () => invoke<void>("close_host_window"),
  hostWindowOpen: () => invoke<boolean>("host_window_open"),
  /** Where the projector window is; null while it is closed. */
  projectorWindow: () => invoke<ProjectorWindow | null>("projector_window"),
  reportHostProblem: (problem: HostProblem) => invoke<void>("report_host_problem", { problem }),
  /** Ends the app, once the quizmaster confirmed a close (`close-requested`); a running show stays saved for resuming, the editor's draft for the next start. */
  quitApp: () => invoke<void>("quit_app"),
  /** The app's version, which an update changes. */
  appVersion: () => getVersion(),
  /** The quizmaster chose not to close the app after a `close-requested`: the next close asks again. */
  closeDeclined: () => invoke<void>("close_declined"),
  /** Notes in the app's log a problem this window has nowhere to show. */
  logProblem: (message: string) => invoke<void>("log_problem", { message }),
  /** Words the macOS app menu in the UI's language; other systems have none. */
  setMenuWords: (words: MenuWords) => invoke<void>("set_menu_words", { words }),
  /** Every installed theme with all its values, the default theme among them, read again: an AI app may have saved a theme since (then every window gets `themes`). */
  listThemes: () => invoke<Theme[]>("list_themes"),
  /** Deletes a theme made on this computer; the app's own themes stay. */
  deleteTheme: (id: string) => invoke<void>("delete_theme", { id }),
  /** The family names of the installed fonts, sorted; empty when they cannot be read. */
  installedFonts: () => invoke<string[]>("installed_fonts"),
  /** The team names prepared for shows (the running show's while one runs). */
  preparedTeams: () => invoke<string[]>("prepared_teams"),
  teamsLost: () => invoke<SettingsLost | null>("teams_lost"),
  addTeams: (names: string[]) => invoke<void>("add_teams", { names }),
  /** The names in a text or CSV file's bytes (`csv`: its first column). */
  addTeamFile: (bytes: Uint8Array, csv: boolean) => invoke<void>("add_team_file", { bytes: Array.from(bytes), csv }),
  removeTeam: (name: string) => invoke<void>("remove_team", { name }),
  /** The media player's library of files, kept on this computer. */
  mediaLibrary: () => invoke<MediaLibrary>("media_library"),
  /** Copies files the quizmaster picks into the library; returns their references in order. */
  mediaAdd: (picker: Picker) => invoke<string[]>("media_add", { picker }),
  /** Copies a file dropped into the window into the library; returns its reference. */
  mediaAddDropped: async (file: File) =>
    invoke<string>("media_add_dropped", new Uint8Array(await file.arrayBuffer()), { headers: { [DROPPED_NAME_HEADER]: encodeURIComponent(file.name) } }),
  /** Removes a file from the library and deletes its copy. */
  mediaRemove: (reference: string) => invoke<void>("media_remove", { reference }),
  soundBoard: () => invoke<SoundBoard>("sound_board"),
  soundBoardChange: (change: BoardChange) => invoke<void>("sound_board_change", { change }),
  /** What the media player plays, if anything. */
  mediaNow: () => invoke<MediaNow>("media_now"),
  mediaControl: (command: PlayerCommand) => invoke<void>("media_control", { command }),
  /** The projector's video `id` played to its end. */
  mediaEnded: (id: number) => invoke<void>("media_ended", { id }),
  /** The player's volume in percent, the level everything the show plays sounds at. */
  mediaVolume: () => invoke<number>("media_volume"),
  mediaSetVolume: (volume: number) => invoke<void>("media_set_volume", { volume }),
  /** How loud the voice, the show's effects and its music play, each in percent of the player's volume. */
  soundLevels: () => invoke<SoundLevels>("sound_levels"),
  soundSetLevel: (channel: SoundChannel, level: number) => invoke<void>("sound_set_level", { channel, level }),
  /** The colour of the windows' icon. */
  appIcon: () => invoke<IconColor>("app_icon"),
  setAppIcon: (color: IconColor) => invoke<void>("set_app_icon", { color }),
  receiverInfo: () => invoke<ReceiverInfo>("receiver_info"),
  receiverDevices: () => invoke<DeviceInfo[]>("receiver_devices"),
  receiverSelect: (device: DeviceInfo | null) => invoke<void>("receiver_select", { device }),
  receiverLearnStart: (buzzer: BuzzerId, button: Button) => invoke<void>("receiver_learn_start", { buzzer, button }),
  receiverLearnCancel: () => invoke<void>("receiver_learn_cancel"),
  /** Saves the button being learned and returns it. */
  receiverLearnFinish: () => invoke<Press>("receiver_learn_finish"),
  receiverForgetLearned: () => invoke<void>("receiver_forget_learned"),
  /** Makes a key of the quizmaster's remote do `action` from now on. */
  receiverSetRemoteAction: (key: RemoteKey, action: RemoteAction) => invoke<void>("receiver_set_remote_action", { key, action }),
  /** Gives every key of the remote its default action again. */
  receiverResetRemote: () => invoke<void>("receiver_reset_remote"),
  /** Shows each light on the buzzers in its colour in `colours` from now on; refused when ready does not stand out. */
  receiverSetColours: (colours: LightColours) => invoke<void>("receiver_set_colours", { colours }),
  /** Gives every light on the buzzers its default colour again. */
  receiverResetColours: () => invoke<void>("receiver_reset_colours"),
  /** Keeps `colours` at hand for picking buzzer colours. */
  receiverSetMyColours: (colours: Rgb[]) => invoke<void>("receiver_set_my_colours", { colours }),
  /** Writes the receiver's recent reports to a file the quizmaster picks; false when they cancel. */
  receiverExportLog: (picker: Picker) => invoke<boolean>("receiver_export_log", { picker }),
  receiverUdevRule: () => invoke<string>("receiver_udev_rule"),
  /** The venue's lights setup, how its output does, and why a kept setup was not used. */
  lightsInfo: () => invoke<LightsInfo>("lights_info"),
  /** Checks and keeps the lights setup, then the lights take it. */
  lightsStore: (setup: LightsSetup) => invoke<void>("lights_store", { setup }),
  /** Refuses `setup` as `lightsStore` would as a change from the setup kept, keeping nothing. */
  lightsCheckChange: (setup: LightsSetup) => invoke<void>("lights_check_change", { setup }),
  /** The USB-DMX interfaces and MIDI outputs on this computer. */
  lightsDevices: () => invoke<LightsDevices>("lights_devices"),
  /** The fixture models of the built-in library whose names hold every word of `query`. */
  lightsLibrary: (query: string) => invoke<LibraryMatches>("lights_library", { query }),
  lightsLibraryInfo: () => invoke<LibraryInfo>("lights_library_info"),
  lightsLibraryUpdate: () => invoke<LibraryInfo>("lights_library_update"),
  lightsLibraryReset: () => invoke<LibraryInfo>("lights_library_reset"),
  /** Holds a look whatever the show does, or lets go with null. */
  lightsHold: (look: number | null) => invoke<void>("lights_hold", { look }),
  lightsBlackout: (on: boolean) => invoke<void>("lights_blackout", { on }),
  /** The 512 channel values the lights show now. */
  lightsUniverse: () => invoke<number[]>("lights_universe"),
  /**
   * The newer version of the app the update server offers, if any. The
   * server is asked until it answers once a run, and again when `again`;
   * otherwise its last answer is given.
   */
  updateCheck: (again: boolean) => invoke<AvailableUpdate | null>("update_check", { again }),
  /**
   * Downloads the update found, verifies it and installs it, telling
   * `onProgress` how the download goes; the app then starts again in the
   * new version. Refused while a show runs.
   */
  updateInstall: (onProgress: (progress: UpdateProgress) => void) => {
    const progress = new Channel<UpdateProgress>();
    progress.onmessage = onProgress;
    return invoke<void>("update_install", { progress });
  },
  /** Whether the offline voice model is downloaded. */
  voiceModel: () => invoke<VoiceModel>("voice_model"),
  /** Downloads the voice model (about 129 MB), checks and unpacks it, telling `onProgress` how the download goes. */
  voiceInstall: (onProgress: (progress: VoiceDownload) => void) => {
    const progress = new Channel<VoiceDownload>();
    progress.onmessage = onProgress;
    return invoke<VoiceModel>("voice_install", { progress });
  },
  /** Cancels the voice model download under way; `voiceInstall` then fails with `voiceDownloadCancelled`. */
  voiceInstallCancel: () => invoke<void>("voice_install_cancel"),
  /** Removes the voice model and the clips made with it. */
  voiceRemove: () => invoke<VoiceModel>("voice_remove"),
  /** Whether the speech recognition model the AI panel writes recordings down with is downloaded. */
  listenerModel: () => invoke<ListenerModel>("listener_model"),
  listenerInstall: (onProgress: (progress: VoiceDownload) => void) => {
    const progress = new Channel<VoiceDownload>();
    progress.onmessage = onProgress;
    return invoke<ListenerModel>("listener_install", { progress });
  },
  /** Cancels the download under way; `listenerInstall` then fails with `listenerDownloadCancelled`. */
  listenerInstallCancel: () => invoke<void>("listener_install_cancel"),
  listenerRemove: () => invoke<ListenerModel>("listener_remove"),
  /** What the recording `samples` (mono, `ListenerModel.rate` a second) say, in `language`; `name` names it in a failure. Fails with `listenerCancelled` after `editorTranscribeCancel`. */
  editorTranscribe: (name: string, language: QuizLanguage, samples: Float32Array) =>
    invoke<string>("editor_transcribe", new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength), {
      headers: { name: encodeURIComponent(name), language },
    }),
  editorTranscribeCancel: () => invoke<void>("editor_transcribe_cancel"),
  /** The text in `bytes`, the start of a text file, decoded as a CSV is (UTF-8, UTF-16 or Windows-1250). */
  editorReadText: (bytes: Uint8Array) => invoke<string>("editor_read_text", bytes),
  /** The path of the kept clip that says `line`; with `render`, rendered first when it is not kept (a few seconds). Null when there is nothing to say, or it is not kept and not to be rendered. */
  voiceClip: (line: VoiceLine, render: boolean) => invoke<VoiceClip>("voice_clip", { line, render }),
  // The editor's commands on a draft name it (`EditorDraft.id`): one that
  // another draft has replaced since is refused with `draftChanged`.
  /** The quiz editor's draft left from last time, if any. */
  editorLoad: () => invoke<EditorDraft | null>("editor_load"),
  editorNew: (title: string) => invoke<EditorDraft>("editor_new", { title }),
  /** Opens `recent`, a file in `recentFiles`, or a quiz file the quizmaster picks; null when they cancel. */
  editorOpen: (recent: string | null, picker: Picker) => invoke<EditorDraft | null>("editor_open", { recent, picker }),
  /** Stores the edited quiz, its write numbered `edit`; returns what keeps it from being played. */
  editorUpdate: (draft: string, quiz: Quiz, unsaved: boolean, edit: number) => invoke<Checked>("editor_update", { draft, quiz, unsaved, edit }),
  /** An unsaved edit numbered `edit` waits for a file operation to end: closing the app asks until its write arrives. */
  editorPending: (draft: string, edit: number) => invoke<void>("editor_pending", { draft, edit }),
  /**
   * Saves over the quiz file the draft came from, unless `saveAs`, else where the quizmaster picks; returns the path, null when they cancel.
   * Saving over that file is refused with `quizFileChanged` when another program changed it since, unless `overwrite` (`editor/save-draft.ts`).
   */
  editorSave: (draft: string, quiz: Quiz, saveAs: boolean, overwrite: boolean, picker: Picker) =>
    invoke<SavedDraft | null>("editor_save", { draft, quiz, saveAs, overwrite, picker }),
  /** Copies a media file of `kinds` the quizmaster picks into the draft; returns its reference (`media/...`), null when they cancel. */
  editorAddMedia: (draft: string, kinds: MediaKind[], picker: Picker) => invoke<string | null>("editor_add_media", { draft, kinds, picker }),
  /** A name for a new category, "`base` 2" or so, that none of `categories` has. */
  editorCategoryName: (categories: readonly Category[], base: string) => invoke<string>("editor_category_name", { categories, base }),
  /**
   * Reads questions from a spreadsheet, copying their media into the draft,
   * for the editor to insert; a row's Category column names one of the draft's categories.
   */
  editorImportSheet: (draft: string, picker: Picker) => invoke<SheetImport | null>("editor_import_sheet", { draft, picker }),
  /**
   * Writes the quiz as a CSV file the quizmaster picks, with its media next to it and
   * its column headings in `language`; null when they cancel.
   */
  editorExportSheet: (draft: string, quiz: Quiz, separator: ListSeparator, language: QuizLanguage, picker: Picker) =>
    invoke<SheetExport | null>("editor_export_sheet", { draft, quiz, separator, language, picker }),
  /** Discards the draft, also one that cannot be read. */
  editorClose: () => invoke<void>("editor_close"),
  /** Plays the editor's quiz as a show that is not kept for resuming, from the slide `from` if given. */
  editorTestRun: (draft: string, quiz: Quiz, from: number | null = null) => invoke<void>("editor_test_run", { draft, quiz, from }),
  /** The AI assistants page: the folder, the instructions (defaults in `language`) and the AI apps it connects. */
  aiPage: (language: Lang) => invoke<AiPage>("ai_page", { language }),
  /** Lets the quizmaster pick the folder assistants work in; the folder, null when they cancel. */
  aiChooseFolder: () => invoke<string | null>("ai_choose_folder"),
  /** Adds the app to `assistant`'s settings as the MCP server it writes quizzes with; says what changed. */
  aiConnect: (assistant: Assistant, language: Lang) => invoke<AiConnected>("ai_connect", { assistant, language }),
  /** The settings with the app as an MCP server, to paste into another AI app. */
  aiServerConfig: (language: Lang) => invoke<string>("ai_server_config", { language }),
  /** Keeps the quizmaster's instructions for every quiz; empty gives the default ones back. */
  aiSetInstructions: (instructions: string, language: Lang) => invoke<void>("ai_set_instructions", { instructions, language }),
  /** The model on this computer that the AI panel asks, and what a request may carry. */
  aiLocalModel: () => invoke<LocalModelInfo>("ai_local_model"),
  /** The models the server at `url` (Ollama, LM Studio...) offers, sorted. */
  aiLocalModels: (url: string) => invoke<string[]>("ai_local_models", { url }),
  aiFindLocalModels: () => invoke<FoundServer[]>("ai_find_local_models"),
  /** Keeps the server and model the AI panel asks; returns them as kept. */
  aiSetLocalModel: (url: string, model: string) => invoke<LocalModel>("ai_set_local_model", { url, model }),
  /** Copies a picture or video dropped into the AI panel into the draft; returns its reference. */
  editorAddDroppedMedia: async (draft: string, file: File) =>
    invoke<string>("editor_add_dropped_media", new Uint8Array(await file.arrayBuffer()), {
      headers: { [DROPPED_NAME_HEADER]: encodeURIComponent(file.name), [DRAFT_HEADER]: encodeURIComponent(draft) },
    }),
  /**
   * Asks the chosen model to change the quiz `asked` holds, telling
   * `onProgress` how far it is; returns the changes for the editor to make
   * as one undo step (`editor/ai-changes.ts`). Fails with
   * `localModelCancelled` after `editorAskLocalModelCancel`.
   */
  editorAskLocalModel: (draft: string, asked: QuestionRequest, onProgress: (progress: LocalModelProgress) => void) => {
    const progress = new Channel<LocalModelProgress>();
    progress.onmessage = onProgress;
    return invoke<AiChanges>("editor_ask_local_model", { draft, asked, progress });
  },
  /**
   * The model's next turn of the conversation `asked` holds; `onProgress`
   * hears its words as they come. Fails with `localModelCancelled` after
   * `editorAskLocalModelCancel`.
   */
  editorChatLocalModel: (asked: QuestionRequest, onProgress: (progress: LocalModelProgress) => void) => {
    const progress = new Channel<LocalModelProgress>();
    progress.onmessage = onProgress;
    return invoke<ChatReply>("editor_chat_local_model", { asked, progress });
  },
  editorAskLocalModelCancel: () => invoke<void>("editor_ask_local_model_cancel"),
};

/** Events the backend emits (`app.emit` in app/src-tauri), with their payloads. */
export interface BackendEvents {
  /** The game after every accepted command; null when no show runs. */
  "game-state": GameView | null;
  /** A different show (or none) is loaded: reload the quiz. */
  "show-changed": null;
  /** The running question clock, a few times per second. */
  "clock-tick": ClockView;
  /** The running show's journal refused a write (why), or works again (null). */
  "show-not-saved": AppError | null;
  "sound-cue": Cue;
  "receiver-status": ReceiverStatus;
  "receiver-raw": RawReport;
  "receiver-press": PressEvent;
  /** A buzzer the receiver heard, as it now stands. */
  "receiver-buzzer": BuzzerSeen;
  "receiver-learn": LearnProgress;
  /** A key of the quizmaster's remote was pressed, with what it does: the Director does it. */
  "receiver-remote": RemoteKeyAction;
  /** The stage lights' output, look, hold and blackout, whenever one changes. */
  "lights-status": LightsStatus;
  /** The projector window opened (true) or closed (false). */
  "host-window": boolean;
  /** A problem the projector met, worded for the Director to show. */
  "host-problem": HostProblem;
  /** The Director was asked to close while something would be left behind (a show, an unsaved quiz or AI instructions, all that hold): the quizmaster confirms it (`quitApp`) or not (`closeDeclined`). */
  "close-requested": CloseReason;
  /** The prepared team names changed, or a show started or ended. */
  "teams-changed": string[];
  /** Files came into the media library or left it. */
  "media-library": MediaLibrary;
  "sound-board": SoundBoard;
  /** The media player started, paused or stopped something. */
  "media-playing": MediaNow;
  /** The player's volume changed, in percent. */
  "media-volume": number;
  /** The level of the voice, the effects or the music changed. */
  "sound-levels": SoundLevels;
  /** The windows' icon took another colour. */
  "app-icon": IconColor;
  /** The installed themes changed: an AI app saved one, a quiz file brought one, or one was deleted. */
  themes: Theme[];
}
