# Buzzdome

Canonical instructions for every AI coding agent working in this repository.
`CLAUDE.md` imports this file and adds the Claude Code specifics. Keep it
short: it is loaded into every session and every subagent.

A desktop quiz and game-show app for Jakub's own non-profit events, played
with wireless hardware buzzers. It is Jakub's own replacement for
Windows-only desktop game-show software.

## Status

Released: installed apps update themselves from signed GitHub releases
(`version` in `app/src-tauri/tauri.conf.json`). Stability beats new
features. What the app does: the feature matrix (`docs/features.csv`,
`status` column) and the status of each spec ID in `docs/specification.md`.

## Product shape

One desktop app, Windows first (the event laptop runs Windows), macOS for
development. Two windows on one machine:

- **Director**: the quizmaster's control window on the laptop screen. Runs the
  show, edits scores, shows buzzer status. Also hosts the quiz editor (Studio)
  and show settings.
- **Host screen**: full-screen window on the projector. A view of the game
  state, never the source of truth.

The app is called Buzzdome (decided 2026-10-10). Its logo is a top view of a
dome buzzer in six colours, orange by default (`app/src-tauri/icons`). The
bundle identifier `cz.kodajek.quizshow` and the `quiz-show.*` preference keys
keep the working title, so saved settings and data stay where they are.

Players answer only with wireless buzzers (no phones, no network, no server).
Up to ~50 buzzers. Quizzes are written by a colleague, so the quiz file format
is a stable, versioned contract.

## Stack

- Tauri 2. Rust owns all state and logic; the UI is TypeScript + React (Vite).
- Rust crates: game model, scoring and session state machine in a pure crate
  with no UI or I/O dependencies; buzzer drivers behind a `BuzzerDriver` trait
  (keyboard, on-screen virtual buzzers, and the hardware receiver).
- Quiz file: one ZIP file with `quiz.json` (versioned schema) plus `media/`.
  Excel import of questions.

## Commands

Rust comes from Homebrew's keg-only `rustup`: put `/opt/homebrew/opt/rustup/bin`
on `PATH` first (macOS dev machine).

| task | command (from the repo root unless noted) |
| --- | --- |
| install UI deps (as locked; `npm install <pkg>` only to add or upgrade one) | `cd app && npm ci` |
| run the app (dev) | `cd app && npm run tauri dev` |
| core + driver tests (also regenerates `app/src/bindings`) | `cargo test --workspace` |
| checked voice libraries for a local Rust build (once; `crates/voice` links sherpa-onnx, `docs/releasing.md`) | `.github/scripts/sherpa-onnx-libs.sh .`, then export `SHERPA_ONNX_ARCHIVE_DIR` as the folder it names |
| lint Rust | `cargo clippy --workspace --all-targets` |
| lint UI (incl. React hooks rules) | `cd app && npm run lint` |
| type-check and build UI | `cd app && npm run build` |
| UI logic tests (editor history, draft queue, slide changes) | `cd app && npm test` |
| E2E tests of the real app (Linux; needs `tauri-driver`, `webkit2gtk-driver`, `xvfb`, `xdotool`. Windows only on CI: they use the real app data) | `cd app && npm run tauri build -- --debug --no-bundle && xvfb-run -a npm run e2e` |
| random shows / crash drills (more, or replay one) | `SOAK_SHOWS=5000 cargo test --release -p show-sim`; `SOAK_SEED=<n> cargo test -p buzzdome crash_drill` |
| UI preview in a browser (mocked backend) | `cd app && npm run dev`, then `/preview.html?window=host&scene=running` (scenes in `app/src/dev/preview.tsx`) |
| nightly soak and E2E | CI: `.github/workflows/nightly.yml` every night (new seeds each night), and on "Run workflow" |
| test installers (unsigned) | CI: `.github/workflows/build.yml` on "Run workflow"; artifacts `buzzdome-windows`, `buzzdome-macos`, `buzzdome-linux` |
| release (signed, offered to installed apps) | push an annotated tag `v<version>` of main: `.github/workflows/release.yml` (`docs/releasing.md`) |
| the app as an AI app's MCP server (no window; folder and instructions from `ai.json` in the app's data) | `target/debug/buzzdome --mcp` (`docs/ai-assistants.md`) |
| receiver probe (no app) | `cargo run -p buzzers --example hid-monitor [-- VID:PID]` |
| build installer | `cd app && npm run tauri build` (each OS builds its own installer) |
| agent config check (settings JSON, hook tests) | `make agents` |
| workflow lint (after editing `.github/`; CI: `workflow-lint.yml`) | `actionlint` (with `shellcheck` on `PATH`) |

`make setup`, `make lint`, `make test`, `make check`, `make e2e`, `make dev`,
`make preview`, `make soak` and `make layout` (`Makefile`) run the same
commands in the right order (the UI is built before Rust compiles, the voice
libraries are fetched and `SHERPA_ONNX_ARCHIVE_DIR` is set). `make check` is
what CI's `check` job runs, plus the agent-config check; show its output
before calling a change done.

## Where things live

- `README.md` (English) and `README.cs.md` (Czech) say the same thing:
  change them together.
- `docs/architecture.md`: the architecture in one page: the three layers,
  the module list, the invariants and where to change what. Read it before
  any non-trivial change.
- Code: `crates/quiz-core` (pure game model, state machine, scoring, view),
  `crates/quiz-file` (`.quiz` files, spreadsheets, theme packages),
  `crates/quiz-ai` (MCP server and AI quiz writing), `crates/buzzers`
  (drivers, receiver thread, protocols), `crates/lights` (stage lights),
  `crates/voice` (reading aloud, speech recognition), `crates/show-sim`
  (random shows for soak tests), `app/src-tauri` (Tauri shell: commands,
  show thread, journal), `app/src` (React UI: `director/`, `host/`,
  `editor/`), `app/e2e` (E2E tests), `samples/demo-quiz.json`.
  Show sessions are journaled under the OS app-data dir in
  `sessions/<start ms>/`.
- UI conventions (one way of doing each thing): `.claude/rules/frontend.md`,
  loaded when you work in `app/src`; game-core and testing rules are next
  to it.
- `docs/specification.md`: requirements with IDs. `docs/design.md`: the
  full design and its reasons. `docs/quiz-format.md`: the quiz file format.
  `docs/ai-assistants.md`: quizzes written by AI assistants.
  `docs/hardware-research.md` and `docs/hardware-test.md`: what is known
  about the buzzers and receiver, and the checklist for the real receiver.
  `docs/releasing.md`: releases and in-app updates.
- `docs/features.csv`: the feature matrix (must / should / could). Set a
  row's `status` to `yes` or `partial` as a feature lands.
- `docs/memory/`: project memory shared by people and agents
  (`docs/memory/README.md`). Decisions are ADRs in `docs/adr/`.
- `.claude/skills/<name>/SKILL.md`: the task checklists

  | Skill | Use it to |
  | --- | --- |
  | `buzzdome-verify` | run the local checks before a commit or PR |
  | `buzzdome-backend-command` | add or change a Tauri command or backend event |
  | `buzzdome-game-rules` | change game rules, scoring or the quiz file format |
  | `buzzdome-ui-change` | change the Director, projector slides, editor or texts |
  | `buzzdome-layout` | check every window for broken layout (bars, scrolling, covered controls) |
  | `buzzdome-hardware` | work on the buzzers, the receiver or the stage lights |

  and the workflow skills (`feature`, `review`, `bug-hunt`, `ux-audit`,
  `adr`, `handoff`) run with the subagents in `.claude/agents/`
  (`docs/agent-workflow.md`).

## Rules

- Clean room. Never copy another product's code, text, screenshots, sounds,
  skins, icons or quizzes, and never use decompiled code. No vendor SDK
  file or code goes into the repository; the buzzer SDK comes from the
  manufacturer or not at all. One exception, Jakub's decision of 2026-10-20
  for this private, non-distributed app: Enjoy's protocol may be read from
  an unofficial copy of its SDK too. The Enjoy 303S driver implements a
  description written in our own words from Enjoy's official 303S kit
  (Jakub's, 2026-10-21) and that copy (`docs/design.md` 2.4). No file or
  code from either goes into the repository.
- Never commit, edit or quote the local third-party material `.gitignore`
  lists (some `docs/` subfolders and files on Jakub's machine). It is not
  ours; `.claude/hooks/protect_files.py` refuses edits there and
  `guard_bash.py` a forced `git add`.
- No trademarked names in the product or UI: not another quiz product's
  name, not Jeopardy!, Who Wants to Be a Millionaire?, Family Feud or Wheel
  of Fortune. Use generic names ("topic board", "ladder round", "survey
  round").
- Live events cannot fail mid-show: every state change is persisted to disk before
  it is shown, and the app resumes the show after a crash or restart.
- Fastest-finger order comes from the buzzer hardware (receiver order or press
  timestamps), never re-ordered by the PC. Document what the receiver reports.
- The app must stay usable without buzzer hardware: keyboard and on-screen
  virtual buzzers are always available.
- UI in Czech (default) and English. Text-answer matching must handle diacritics.
- English for all code, comments, commit messages, docs and identifiers.
- Installed apps update themselves from GitHub releases of this repository, so
  only a release reaches them. To release: raise `version` in
  `app/src-tauri/tauri.conf.json`, merge to main, wait for `check`,
  `windows-tests`, `e2e / linux` and `e2e / windows`, then push an
  annotated tag of that commit,
  `git tag -a v<version> -m "<notes in Czech>" -m "[en]" -m "<notes in English>" origin/main && git push origin v<version>`,
  and Jakub approves the run (Review deployments, environment `release`).
  The tag's message is what the quizmaster reads before updating, in the
  app's language: Czech, then a line `[en]`, then English.
  `release.yml` builds, signs and publishes; never make the release or the
  tag on GitHub's Releases page, and never push a tag without Jakub's
  go-ahead (`docs/releasing.md`).
- Merging and the version: an agent merges a PR or raises `version` only
  after Jakub's explicit consent to that step, given for that PR or version
  (Jakub's decision of 2026-11-07). Agents never push a `v*` tag or make a
  release; Jakub pushes the tag.

## Agent workflow

The protocol is `docs/agent-workflow.md`. In short:

1. **Size the work.** A small fix (one layer, no invariant touched): test,
   change, the checks that apply, `/review`. Anything larger: `/feature`,
   which starts with a plan in `.work/<task-slug>/plan.md` (gitignored)
   whose acceptance criteria a test or command can check.
2. **Read before you write.** `docs/architecture.md`, the code around the
   change, and the `buzzdome-*` skill for its layer.
3. **One feature at a time.** Take one request (a spec ID or a
   feature-matrix row), finish and verify it before starting another.
4. **Evidence over assertion.** Done means `make check` (or the
   `buzzdome-verify` checks that apply) passed and the output was shown.
   Screen changes also need a look in the browser preview; layout or CSS
   changes the `buzzdome-layout` check.
5. **Never weaken tests.** Do not delete, skip, `#[ignore]` or loosen a test
   or assertion to get green, and never change a shipped journal line in
   `crates/quiz-core/tests/journal.rs`.
6. **Separation of duties.** The agent that wrote code does not approve it.
   Reviews run in a fresh context (`/review`), and an independent verifier
   filters false positives before fixes. Merging, raising the version and
   tags follow the merging rule in Rules: only with Jakub's consent, and
   never a tag.
7. **Update memory before you stop** (`/handoff`): an entry in
   `docs/memory/progress.md`, new decisions as an ADR in `docs/adr/`,
   repeated mistakes in `docs/memory/lessons-learned.md`, and the feature
   matrix and spec status where a feature landed.
8. **Small commits** with Conventional Commit prefixes (`feat:`, `fix:`,
   `test:`, `docs:`, `refactor:`, `chore:`). PRs fill in
   `.github/pull_request_template.md`; reviewers follow
   `docs/review-guide.md`.
