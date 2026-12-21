# Buzzdome architecture

A map of the codebase for a person or an AI agent that has never seen it. It says what
each part owns, which rules hold everywhere, and where to look next. The
full design, with the reasons behind each choice, is
[`docs/design.md`](design.md); requirements with IDs are in
[`docs/specification.md`](specification.md). When this file and
those disagree, the docs and the code win: fix this file.

## What the app is

A desktop quiz show for live events. The quizmaster runs it on one laptop
with two windows:

- **Director**: the control window on the laptop screen. Runs the show,
  edits scores, shows the buzzers, and hosts the quiz editor and settings.
- **Projector** (host screen): full screen on the projector. It only shows
  the game state and is never its source.

Players answer only with wireless buzzers (Enjoy 303S, A-D plus a big
button, through a USB-HID receiver), or with keyboard and on-screen
buzzers when there is no hardware. There is no network, no server and no
phone client. Stage lights (DMX, Art-Net, sACN) and show messages (OSC,
MIDI) follow the show.

## One process, three layers

```text
React UI (app/src)              Director and projector windows
   │  api.ts: invoke(command)        ▲ BackendEvents: game-state, clock-tick, ...
   ▼                                 │
Tauri shell (app/src-tauri)     owns all state, I/O, threads, the journal
   │  Command                        ▲ GameView, Effects
   ▼                                 │
quiz-core (crates/quiz-core)    pure game state machine, rules, scoring, view
```

- **`quiz-core` decides, everything else carries.** Every change to a show
  is a timestamped `Command` applied to `Game` (`game.rs`), which returns
  `Effect`s (sound cues, lights). `Game::view` builds the `GameView` both
  windows draw. The crate has no UI or I/O dependencies.
- **The shell persists before it shows.** `app/src-tauri/src/lib.rs`
  (`execute_at`) applies a command, appends it to the session journal
  (`session.rs`, `sessions/<start ms>/` in the OS app-data folder), and only
  then emits the new view. After a crash the show is rebuilt by replaying
  the journal.
- **The UI only asks.** Components call the backend through `api` and
  listen through `BackendEvents` (both in `app/src/api.ts`), wrapped by the
  hooks in `app/src/hooks.ts`. Game actions from buttons, keys, on-screen
  and real buzzers all become the same `dispatch(Command)`.

## Crates and folders

| Path | Owns | Notes |
| --- | --- | --- |
| `crates/quiz-core` | quiz model (`model.rs`, `SCHEMA_VERSION`), game state machine (`game.rs`, `RULES_VERSION`), view, scoring, results after the show (`results.rs`), the welcome screen (`welcome.rs`), themes, styles, spreadsheet rows, the stage (the show's moment the lights follow, `stage.rs`), media player and sound board | Pure. Writes `app/src/bindings` (ts-rs) when tested. |
| `crates/quiz-file` | `.quiz` files: ZIP with `quiz.json`, `media/` and the theme it carries (`theme/`), unpack cache, atomic save, spreadsheet import and CSV export, theme packages on disk (`theme_package.rs`) | Format: `docs/quiz-format.md`. |
| `crates/buzzers` | `BuzzerDriver` trait, USB-HID receiver thread, protocols (`enjoy303s.rs` over `cp2110.rs`, `learned.rs`), the colour of each light state as the quizmaster picks it (`colours.rs`, `LightColours`), the quizmaster's remote keys (`RemoteKey`), edge filter, fastest-finger timer order (`timer_order.rs`), show clock, fake receiver for E2E | Read `docs/hardware-research.md` and `docs/design.md` §2 first. |
| `crates/lights` | stage lights: setup checks, looks (`look.rs`), desk priority and fades, DMX frame formats, outputs, OSC and MIDI, the lights thread | A view of the show, never journaled (`docs/design.md` §7). |
| `crates/quiz-ai` | quiz writing for AI assistants: JSON Schema, quiz folders, MCP server, the folder and instructions, connecting AI apps, requests to a model on this computer and its answers (`local_model.rs`), the changes an AI makes to a quiz: reading, resolving and applying them, shared by Studio's AI assistant and MCP `change_quiz` (`quiz_edits.rs`), the AI panel's web research, retry and streamed replies with I/O passed in (`asking.rs`), reading web pages and search results (`web_page.rs`) | `docs/ai-assistants.md`. |
| `crates/voice` | reading questions aloud offline: the voice and listener models' download check and unpacking (`model.rs`), the sherpa-onnx engine (`engine.rs`), the voice process's line protocol (`server.rs`), clip names and WAV files; writing down speech for the AI panel (`listen.rs`) | The engine runs only in the voice process (`app/src-tauri/src/read_aloud.rs`), the listener only in the listening process (`app/src-tauri/src/listen.rs`, `docs/design.md` §1.8). |
| `crates/show-sim` | random quizzes and shows for soak tests | Used by CI nightly. |
| `app/src-tauri` | Tauri shell: commands, windows, show thread and event order (`show_thread.rs`, `pump.rs`), journal (`session.rs`), error codes (`error.rs`), editor draft, file pickers (`dialogs.rs`), recent quiz files, receiver setup and buzzer colours (`hardware.rs`), what the remote's keys do (`remote.rs`), media player, themes, fonts, lights setup, AI assistants (`ai.rs`), Studio's AI assistant (`local_model.rs`) and its speech recognition (`listen.rs`), app updates (`updates.rs`), the voice model and voice process (`read_aloud.rs`), the two models' download and removal (`model_install.rs`), the helper processes' start and end (`helper_process.rs`), log, crash drills (`crash_drill.rs`) | Module list below. The same exe also runs as a child process with no window: the spreadsheet reader (`--read-sheet`, `sheet_reader.rs`), the voice that reads questions aloud (`--voice`, `read_aloud.rs`), the listener that writes down a recording for the AI panel (`--listen`, `listen.rs`) and an AI app's MCP server (`--mcp`, `ai.rs`). |
| `app/src` | React UI: `director/`, `host/` (slides), `editor/` (Studio), `theme/`, `audio/`, messages (`notice.tsx`), icons (`icons.tsx`), shared helpers | Conventions in `.claude/rules/frontend.md`. |
| `app/e2e` | E2E tests of the real app through WebDriver | Linux locally, Windows on CI only. |
| `app/src-tauri/themes/<id>/` | built-in theme packages (`theme.json`, fonts, pictures) | Themes made on this computer (MCP `save_theme`, or brought by a quiz file) are packages in `themes/<id>/` of the app's local data (`app_local_data`), read again by `list_themes`; the windows get `themes` when they change. |
| `samples/demo-quiz.json` | the demo quiz the app ships | |
| `docs/` | specification, design, quiz format, AI assistants, hardware test and research, releasing, feature matrix (`features.csv`), ADRs, project memory | |

## Module list

The files worth knowing by name, by crate. Add a new module here.

`crates/quiz-core` (model, game state machine, scoring, view, results, welcome screen),
`crates/show-sim` (random quizzes and shows for the soak tests),
`crates/quiz-file` (`.quiz` files: ZIP with media, unpack cache, save;
`sheet.rs` spreadsheet import and CSV export, `theme_package.rs` theme packages: installed themes, installing, the theme a quiz file carries),
`crates/quiz-ai` (quiz writing for AI assistants: the quiz JSON Schema, `workbench.rs` quiz folders,
`mcp.rs` the MCP server, `roots.rs` the folders it may use, `settings.rs` the folder and instructions the app keeps,
`assistants.rs` connecting AI apps, `local_model.rs` requests to a model on this computer and its answers,
`quiz_edits.rs` the changes an AI makes to a quiz: reading, resolving and applying them, shared by Studio's AI assistant and MCP `change_quiz`
(`Resolved::dropped_on_added` marks the left-out entries of slides the reply adds, which alone `apply_resolved` renames to the id `quiz.json` gives the slide),
`theme_design.rs` themes an AI makes with MCP `save_theme`,
`asking.rs` the AI panel's research, retry and streamed replies, `web_page.rs` reading web pages and search results),
`crates/buzzers` (driver trait, USB-HID receiver thread, protocols, light colours, learn mode, `clock.rs` show clock, `fake_receiver.rs` the E2E tests' fake receiver),
`crates/voice` (reading questions aloud offline: voice model download check, sherpa-onnx engine, the voice process's protocol; `listen.rs` writing down speech for the AI panel),
`crates/lights` (stage lights: DMX outputs, looks, the lights thread, OSC and MIDI show messages),
`app/src-tauri` (Tauri shell, `session.rs` session journal, `crash_drill.rs` crash drills, `show_thread.rs` and `pump.rs` the show thread and its
event order, `app_windows.rs` the Director and projector windows, `remote.rs` what the quizmaster's remote keys do, `app_log.rs` the log file, `editor.rs` draft (its `EditorLock` also holds a `draft.json` pointer not yet written, `Unwritten`),
`dialogs.rs` file pickers, `recent_files.rs` recent quiz files, `sheet_reader.rs` spreadsheet reader process, `hardware.rs` receiver setup,
`teams.rs` prepared team names, `media_player.rs` media library, player, volume and sound board,
`themes.rs` built-in themes, `fonts.rs` installed fonts, `app_file.rs` settings files,
`app_icon.rs` the windows' icon colour, `stage_lights.rs` the lights setup and what the show tells them,
`fixture_library.rs` the fixture library in use and its download, `ai.rs` `--mcp` and File › AI assistants, `local_model.rs` Studio's AI assistant asking a model on this computer, `listen.rs` the speech recognition model and the listening process,
`updates.rs` checking for and installing app updates, `read_aloud.rs` the voice model and the voice process, and pruning `voice-clips/` between shows,
`model_install.rs` downloading, checking and removing those two models, `helper_process.rs` starting and ending the app's helper processes),
`app/src` (React UI: `director/`, `host/`, `editor/`; `browser-guard.ts` and `error-boundary.tsx`
keep the windows from acting as a browser or going blank; in `hooks.ts`, `useBackendValue` makes its first load once its refresh event is listened to, as `usePushedValue` does), `app/e2e` (E2E tests through WebDriver),
`samples/demo-quiz.json`.
Show sessions are journaled under the OS app-data dir in `sessions/<start ms>/`.

## A press, from buzzer to projector

```mermaid
sequenceDiagram
    participant B as Buzzer / key / on-screen
    participant R as Receiver thread (crates/buzzers)
    participant S as Show thread (show_thread.rs)
    participant G as Game (quiz-core)
    participant J as Journal (session.rs)
    participant W as Director + projector
    B->>R: HID report (303S over CP2110)
    R->>S: Press with the buzzer's own timer
    W->>S: dispatch(Command) from a button or key
    S->>G: apply(Command, at_ms)
    G-->>S: new state + Effects (sounds, lights)
    S->>J: append the command line, flushed
    S-->>W: game-state (GameView), only after the journal write
    S-->>R: buzzer lights (Effect::Lights)
```

The journal write comes before the view: that is invariant 1 below. After a
crash the shell replays the journal through the same `Game::apply`.

## Threads

- **Show thread** (`show_thread.rs`): the only thread that changes a running
  show. Receiver events and the windows' show commands reach it through one
  queue, in arrival order. It applies due timer commands and sends
  `clock-tick`. Windows never wait on a journal write.
- **Receiver thread** (`crates/buzzers/src/receiver.rs`): owns the open HID
  device, decodes presses with the active protocol, writes modes and
  lights. Others talk to it through `ReceiverHandle`.
- **Lights thread** (`crates/lights/src/engine.rs`): sends a frame every
  25 ms; the show thread only pushes to its channel.
- Async Tauri commands that read or start a show, write files or list USB
  devices run off the windows' thread. Lock order and the reasons are in
  `docs/design.md` §1.1 (Threads).
- Small cleanup that may overlap a show start (voice-clip pruning) checks
  `refuse_during_show` before each delete instead of taking `DiskWork`, so
  it never makes a show start fail with `diskBusy`.

## Invariants (do not break these)

1. **Persist before show.** No state change reaches a window before it is
   in the journal. A show resumes after a crash or restart.
2. **Rules live in `quiz-core`.** Points, correctness, which step commands
   apply now (`Game::controls` → `GameView.controls`), where Next goes
   (`Game::following`). The UI offers only what `controls` allows.
3. **Replays stay faithful.** A rule change that alters how a journal
   replays bumps `RULES_VERSION` and gates the old behaviour on
   `Game.rules_version`, so older shows replay as they were played.
4. **The quiz format is a contract.** Quizzes are written by a colleague
   and by AI assistants. Change it only in a versioned way
   (`SCHEMA_VERSION`, `docs/quiz-format.md`, the JSON Schema in
   `crates/quiz-ai`).
5. **Fastest-finger order comes from the hardware** (the buzzers' own
   timers or the receiver's order), never re-ordered by the PC.
6. **Usable without hardware.** Keyboard and on-screen buzzers always work.
7. **One source for shared types.** Rust types cross to TypeScript only
   through ts-rs into `app/src/bindings`; never edit the bindings by hand.
   UI constants come from `bindings/Constants.ts`.
8. **No English sentences from Rust.** Errors are `AppError` codes with
   parameters, quiz problems are `Problem` codes; the UI words them in
   Czech or English (`app/src/messages.ts`, `app/src/i18n.ts`).
9. **Each window gets only its commands.** A new Tauri command is listed in
   `build.rs`, `generate_handler!` and the window capabilities; a test
   keeps them in step.

## Where to change what

| Task | Start here | Skill |
| --- | --- | --- |
| Check a change before a PR | the commands table in `AGENTS.md`, `make check` | `buzzdome-verify` |
| Add or change a backend command | `app/src-tauri/build.rs`, `src/lib.rs`, `capabilities/`, `app/src/api.ts` | `buzzdome-backend-command` |
| Change a game rule or the quiz format | `crates/quiz-core/src/game.rs`, `model.rs`, `docs/quiz-format.md` | `buzzdome-game-rules` |
| Change a screen, the editor or a text | `app/src`, `i18n.ts`, `editor/slides.ts`, `host/SlideScreen.tsx` | `buzzdome-ui-change` |
| A window's layout: bars, scrolling, what covers what | `app/src/director/director.css`, `editor/editor.css`, `host/` | `buzzdome-layout` |
| A message to the quizmaster, an icon | `useApp()` (`notify`, `caution`, `fail`), `notice.tsx`, `icons.tsx` | `buzzdome-ui-change` |
| Buzzers, receiver, remote, buzzer colours or stage lights | `crates/buzzers`, `crates/lights`, `app/src-tauri/src/hardware.rs`, `remote.rs`, `docs/hardware-test.md` | `buzzdome-hardware` |
| AI assistants: MCP tools, connecting AI apps, instructions; Studio's AI assistant | `crates/quiz-ai`, `app/src-tauri/src/ai.rs`, `local_model.rs`, `editor/AiPage.tsx`, `editor/AiPanel.tsx`, `docs/ai-assistants.md` | none |
| Agents, skills, hooks, project memory | `.claude/agents`, `.claude/skills`, `.claude/settings.json`, `docs/memory/` | `docs/agent-workflow.md` |
| Release a version, in-app updates | `version` in `app/src-tauri/tauri.conf.json`, `.github/workflows/release.yml`, `app/src-tauri/src/updates.rs`, `docs/releasing.md` | none (only Jakub's go-ahead pushes a tag) |

The skills are in `.claude/skills/<name>/SKILL.md`. Assistants that do not
load skills can read them as plain checklists.

## Testing layers

- `cargo test --workspace`: Rust unit and integration tests, including a
  game-flow suite, 40 random shows (`show-sim`) and 40 crash drills through
  the real journal. Also regenerates the bindings.
- `npm test` in `app/`: vitest for UI logic (editor history, draft queue,
  slide changes, keys, colours, audio maths).
- `npm run e2e` in `app/`: the real app driven through `tauri-driver`
  (Linux; Windows only on GitHub-hosted CI machines, because there the
  tests use and wipe the real app data, `app/e2e/harness.ts`).
- UI preview in a browser with a mocked backend: `cd app && npm run dev`,
  then open `/preview.html?window=<director|host>&scene=<name>`
  (scenes in `app/src/dev/preview.tsx`).
- CI: `.github/workflows/build.yml` on every push (check, Windows tests,
  and E2E through `e2e.yml`: Linux always, Windows only on main and on
  "Run workflow"; installers only on "Run workflow"), `nightly.yml`
  (30 000 random shows, 10 000 crash drills, E2E repeated) and
  `release.yml` (signed release from a `v*` tag, `docs/releasing.md`).
  A PR that touches `app/e2e` or Windows-only code needs a manual "Run
  workflow" of Build on its branch before merging, as its own runs skip
  Windows E2E.

## Boundaries

- **Clean room.** No code, text, screenshots, sounds, skins, icons or
  example quizzes of another product, and no vendor SDK file, go into the
  repository. Third-party files are bundled only under their own licences
  (OFL fonts in the themes, the Open Fixture Library data in
  `crates/lights/data/`).
- **No trademarked names** in the product or UI (see `AGENTS.md`).
- **Languages.** UI in Czech (default) and English; all code, comments,
  commits and docs in English.
