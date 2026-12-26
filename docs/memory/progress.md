# Progress log

Append-only. Newest entry at the bottom. Read the last 2-3 entries at session start.

Template:

```
## YYYY-MM-DD - <task-slug>
- Done: what changed (commits)
- State: make check green/red; branch name
- Next: the single next concrete step
- Blockers / open questions:
```

## 2026-11-07 - agent-workflow
- Done: added the multi-agent setup from `dev_template`, tailored to Buzzdome:
  `AGENTS.md` canonical (content moved from `CLAUDE.md`), `CLAUDE.md` imports it
  and the memory; 9 subagents and 6 workflow skills in `.claude/` next to the
  `buzzdome-*` skills; hooks (dangerous commands, release tags, secrets,
  lockfiles, generated bindings, manual copies); `.claude/rules/`; `memory/`;
  `Makefile`; `REVIEW.md`; `docs/agent-workflow.md`; `.claude/ARCHITECTURE.md`
  moved to `docs/architecture.md`; `scripts/sync_agents.py` with Codex and
  Copilot copies; `.github/workflows/agents.yml` (agent config only, path-filtered);
  optional Claude review and `@claude` workflows, off until enabled.
- State: no application code changed; branch `claude/agent-workflow`.
- Next: Jakub reviews the PR and confirms the acceptance criteria in
  `memory/features.json` (drafted from `ROADMAP.md`).
- Blockers / open questions: ADR-0001 is Proposed until Jakub accepts it.

## 2026-11-07 - read-aloud-quality
- Done: the voice says numbers, dates, ordinals (gender from the next
  word, case from a preposition), Roman numerals, units, currencies and
  common abbreviations as words (`crates/voice/src/speech/`); the
  question, each answer's letter ("Á", "Bé") and each answer render as
  separate parts, trimmed, levelled and joined with pauses
  (`crates/voice/src/audio.rs`); 12 denoising steps; quiz setting
  `voiceSpeed` (80-120 %); question field `readAs` (editor Text page);
  `voice_clip` returns the spoken words for the system voice.
  The spreadsheet carries it as a `READ-AS` column. Version 1.1.0.
- State: make check green; branch `claude/project-thread-s4llq8`, PR #79,
  merged with main after #78; guardian BF181-BF186 fixed. Checked with the
  real model and Whisper small as listener (design.md 1.8).
- Next: merge with Jakub's OK (given for 1.1.0); Jakub pushes the tag and
  listens on Windows.
- Blockers / open questions: Czech locative nouns in -e ("ve 2. kole")
  read as feminine; `readAs` fixes such cases.

## 2026-11-07 - resume-quiz-edits
- Done: a resumed show can take its quiz file as saved since the show began
  (Jakub's choice): `Quiz::shape_change`, journaled `Command::TakeQuiz` with the
  whole quiz, `SessionSummary.edited`, `resume_last_session(takeEdits)`,
  `Session::rewrite_meta` for the new media folder; the Director asks With the
  edits / Without / Cancel when Resume is pressed. BF173: the restart warning
  only once the recovery is journaled (`resume_session` test with a broken journal).
- State: make check green; branch `claude/project-thread-u9fky8`, PR #78.
  Guardian BF178 (journaled quiz read through `Quiz::read_value`, migrated)
  and BF179 (the scored question on screen keeps its slide as played,
  `editedSlideKept`) fixed; BF180 this line.
- Next: guardian review of the PR, then Jakub's OK to merge.
- Blockers / open questions: none.

## 2026-11-10 - simpler-sheet-import
- Done: spreadsheet columns have full-word headings in English and Czech
  (`Question`/`Otázka`, `Answer 1`/`Odpověď 1`...) next to the reference's
  short ones; an import knows any of them whatever their case, accents,
  spaces and dashes (`text::heading_key`), and notes name a column as the
  sheet does. Export and the template write the headings in the app's
  language (`editor_export_sheet` takes `language`), leave the answer time,
  points and penalty empty at their defaults, and write a `{Q, EA}`/`{Q, FF}`
  prefix only where the row would read otherwise. Import help, template
  notes and docs/quiz-format.md say only the question and answers are needed.
- State: make check green; branch `claude/project-thread-28dmvy`.
- Next: Jakub's review of the PR, then his OK to merge.
- Blockers / open questions: none.

## 2026-11-14 - sheet-import-new-format-only
- Done (Jakub's OK of the plan): the import reads only the English and Czech
  headings; the reference's short headings (`Q`, `A1`...), `{B}`/`{Q, FF}`
  prefixes, `{L}`, `||` and the "unsupported column" list are gone (their
  `ImportIssue` codes too). A Type/Typ column (Section, Explanation, End of
  round, Results, Question, Fastest finger, either language) replaces the
  prefixes; an unknown type is noted (`unknownType`). Export and template
  write the basic columns (Type to Points) and the others only when the
  quiz uses them. File › Import shows a short hint, then a guide with an
  example sheet whose headings and types come from Rust
  (`sheet::sheet_words`, `SHEET_WORDS` in Constants.ts).
- State: make check green; branch `claude/project-thread-28dmvy`, PR #80.
- Next: guardian review of the new commit, then Jakub's OK to merge.
- Blockers / open questions: none.

## 2026-11-14 - audit-2026-11-14 (20-team readiness)
- Done (Jakub asked for a full audit and a 20-player test): six review
  agents (show, hardware, editor/import, security, every screen and button,
  bug hunt) and a verifier: nothing critical or major; findings and repros
  in `.work/audit-2026-11-14/` (this container only). Fixed: a buzzer of the
  receiver that joins once the slides began is named in the Director
  (`Game::joins_late`, `PressEvent.joinedLate`; Jakub chose "add and warn"),
  projector ranking and buzz queue and the Teams tab fit 20 long names
  (`longCrowd*` preview scenes, checked by buzzdome-layout), team files are
  read in Rust (`add_team_file`, `quiz_file::team_names`: UTF-16, quoted
  cells), on-screen buzzers reach the highest registered buzzer, vite/zod
  advisories, show-sim gives `TakeQuiz` and the crash drill resumes with
  edits. New E2E `app/e2e/scale.e2e.ts`: 24 teams on the fake receiver, 30
  questions, every round's presses in one write, a crash and resume
  (`SCALE_SEED` replays). Sheet-import findings went into PR #80.
- State: make check green; branch `claude/project-thread-0oi7d3`, stacked on
  PR #80.
- Next: merge #80, rebase, CI, merge, raise the version, Jakub tags.
- Blockers / open questions: hardware-only checks are `docs/hardware-test.md`
  section 8a (full-room rehearsal). Running E2E from a copy of the binary
  needs it under a `target/debug/` folder with a `.cargo-lock` file beside it
  and the `themes/` folder, or Tauri looks for resources in /usr/lib.

## 2026-11-14 - sheet-template-time-points (1.2.1)

- Done: the import template's first question has a 30 s answer time and
  its notes say the time is in seconds (empty = 20 s, 0 = no clock); the
  second has 20 points and its notes say points are what a team gets for a
  correct answer (empty = 10). File › Import's example shows both columns
  and two bullets explain them, with the defaults read from `Constants.ts`.
  Version raised to 1.2.1 (Jakub's OK).
- State: make check green; branch `claude/project-thread-28dmvy`.
- Next: guardian review, CI, merge, Jakub pushes tag `v1.2.1`.

## 2026-11-23 - windows-display-scale

- Done: a colleague's Lenovo laptop showed the app differently. The
  Director opens at 1280x800 logical pixels, which Windows' display scale
  enlarges past the work area of a full HD laptop at 150 % (about
  1280x690 above the taskbar) or an HD laptop at 100 %: its status bar sat
  under the taskbar or off the screen. `app_windows::fit_on_screen`
  maximizes a Director (and a projector window that is not full screen)
  larger than its screen's work area, and centres one that fits but sticks
  out. The buzzdome-layout check now runs at the sizes a maximized window
  has on Windows, at their display scale: laptops (960x600 up, full HD at
  125 % and 150 %), full HD, QHD, 4K and ultrawide monitors, 4:3 and 16:10
  projectors (14 sizes): no layout problems in any window.
- State: make check green; branch `claude/project-thread-tuspp5`.
- Next: Jakub's colleague confirms on the laptop (a screenshot if it still
  differs); the UI font is Segoe UI on Windows and the system font on
  macOS, so Windows and a Mac never look exactly alike.

## 2026-11-23 - text-limits (QZ-13)

- Done (Jakub's screenshot: a pasted question ran off the slide): each
  quiz text has a longest length (`quiz_core::text_limits`, `TextField`,
  `TEXT_LIMITS` in Constants.ts): question 250, answer 80, slide title 80,
  information/explanation text 400, quiz title and welcome heading 80,
  welcome footer 120, read-as 500, notes 2000. Measured in the preview: at
  these lengths six answers with a picture still fit at the fit-text floor.
  `TextTooLong` / `AnswerTooLong` keep a quiz from being saved and the AI
  tools from packing it, never from playing; the JSON Schema has
  `maxLength`; editor fields take no more and the properties panel counts
  characters from 80 %. Information and explanation slides now use
  `useFitText` too. File › AI assistants shows each app's model and company
  (`Assistant::maker`).
- State: make check green; branch `claude/project-thread-dv8265`.
- Next: guardian review, Jakub's OK to merge.
- Blockers / open questions: none.

## 2026-11-23 - local-ai-panel (QZ-14)

- Done (Jakub chose "local AI only", no API keys, no subscription logins:
  Anthropic and Google forbid them in other apps, OpenAI's is partner-only):
  Studio's AI assistant (Home › AI assistant, `editor/AiPanel.tsx`) takes
  pictures, videos and text files and a request, and asks a model on this
  computer through an OpenAI-compatible server (Ollama, LM Studio). The
  window shrinks pictures and takes video frames (canvas, `ai-files.ts`;
  CSP media-src now allows `blob:`); `editor_add_dropped_media` copies the
  media into the draft; `editor_ask_local_model` streams the reply with
  progress and a real cancel (`app/src-tauri/src/local_model.rs`); the
  questions become sheet rows read by `quiz_core::import_tables`
  (`quiz_ai::local_model::draft_table`) and are inserted like a sheet
  import. The model is chosen in File › AI assistants (`ai.json`
  `localModel`). Refused during a show.
- State: branch `claude/project-thread-5u62lr`; not tried against a real
  model (the container cannot reach Ollama's registry or Hugging Face).
- Next: Jakub tries it with Ollama on his Mac or Windows (a vision model
  such as qwen3-vl:8b or gemma3, context 16k); review; merge only with his OK.
- Blockers / open questions: Ollama's default 4k context on < 24 GiB VRAM
  limits how much a request may carry (limits in `local_model.rs`).

## 2026-11-23 - release-1.3.0

- Done: review of #83, #84 and #85 in fresh contexts (code, security, UX)
  before the release; #85 merged as it was, #83 and #84 through this
  branch. Fixed on #84: page fetches refuse a public name that resolves
  to a local address (`InternetOnly`, wider `web_page::is_local_address`);
  the unpacking mark is a count, so the voice and the speech recognition
  model can unpack at once without a show starting; `decode_text` keeps a
  Windows-1250 letter at a whole file's end (`decode_text_start` for the
  start of a file); a cancelled request is not sent; the panel shows a
  failure by its buttons; the AI assistant is spec QZ-14 (QZ-13 is the
  text lengths). Version raised to 1.3.0 (Jakub's OK).
- State: make check green on main + #85 + #83 + #84 with the fixes;
  layout check clean at 960x600, 1280x640, 1366x690 and 1920x1000; branch
  `claude/project-thread-il2cug`.
- Next: Jakub pushes tag `v1.3.0`.
- Blockers / open questions: left for later, none blocks the release: a
  very long recording is decoded whole before it is cut to 15 minutes
  (`ai-files.ts` `soundOf`); the panel's pinned footer is tall at
  1024x700; `maxLength` in `reply_schema` (BF212) was left out, as no real
  model could be asked with it here; the layout script does not open the
  AI panel; no test that a show's start cancels the panel's request.

## 2026-11-24 - ai-panel-chat (release 1.4.0)

- Done: Studio's AI panel (QZ-14) is a chat: talk, a proposal, refine it,
  then Make questions from the conversation (PR #88). One + button for all
  files; files sent move into the message's bubble; replies drawn with
  paragraphs, lists and bold, a copy button, Stop while the model works.
  Ollama is asked through its own `/api/chat` with `num_ctx` 16k/32k
  (8k when short of memory), so reasoning models (qwen3-vl) have room.
  Two review rounds (fresh context, then code and security) fixed: role
  alternation, one text budget, newest notes kept, local redirects only
  to addresses typed in the message, chat reply cap. Version 1.4.0
  (Jakub's OK, 2026-11-24).
- State: make check green; layout check clean (editor).
- Next: Jakub pushes tag `v1.4.0`; try qwen3-vl through Ollama on his Mac
  and on the event laptop (memory for 16k context).
- Blockers / open questions: pictures are sent with every turn and not
  dropped on the shorter retry; no UI test of the panel's run/cancel flow.

## 2026-11-24 - ai-quiz-changes (release 1.4.0)

- Done: the AI panel and the MCP server change anything the editor can
  (Jakub: "uplne vsechno jako v editoru", also fonts and looks). The
  model sees the whole quiz (`quiz_edits::quiz_view`) and replies with
  changes (add, edit as a JSON merge patch, delete, move, quiz fields);
  `quiz_edits::resolve` checks them with the quiz model and the editor
  applies them as one undo step (`editor/ai-changes.ts`). MCP gained
  `change_quiz` (same changes) and `list_fonts`. A test checks the guide
  names every field of the quiz format. Review findings CR-1..CR-11
  fixed (edits build on each other, insert order, deleted anchors, view
  budget, correct answers by text, stale snapshot kept as the
  quizmaster's, media and category checks). Guard findings BF215-BF223
  fixed: `resolve` gives a slide its category's look once, under the
  style the model wrote, and the changes carry final slides (neither
  `apply` nor `changeEdits` restyles); `drop_unsafe_media` on slides,
  categories, sounds and the welcome screen covers the quiz's own fields; the shared cases in
  `crates/quiz-ai/tests/fixtures/quiz-changes.json` run in cargo test and
  vitest; cut-off changes are counted as left out; at most
  `MAX_ADDED_SLIDES` per reply.
- State: make check green; layout check clean (editor).
- Next: Jakub pushes tag `v1.4.0`; try "change" requests (time, theme,
  fonts, move a round) with a real model on his Mac.
- Blockers / open questions: MCP cannot measure loudness (gainDb is set
  blind), transcribe recordings, or render a slide; it works on quiz
  folders, not on the draft open in Studio.

## 2026-11-24 - ai-connect-simpler (local AI found automatically, web text as data)

- Done (Jakub: "co nejintuitivnejsi a jednoduche z pohledu UI i UX"): the
  app looks for model servers at their usual addresses (Ollama, LM Studio,
  Jan, llama.cpp; `local_model::KNOWN_SERVERS`, `ai_find_local_models`) and
  lists their models in File › AI assistants and in the AI panel
  (`editor/LocalModelPicker.tsx`); one click uses a model, the only model
  found is used at once. Web text goes to the model between marks a page
  cannot write, as data; the research plan reads only the quizmaster's
  messages. The default instructions are plain words (Jakub chose "Jen
  srozumitelnější text"), `settings::SLIDE_WORDS` maps them to the format,
  MCP adds `QUIZ_RULES`, and Studio's AI assistant follows them too. Guard
  nits BF224 (edited slide takes the category's background, as the
  editor) and BF225 fixed.
- Review fixes (Fable CR-1..CR-9, guard BF226/BF227): each address is
  probed within 2.5 s in all; the chosen server under another spelling
  of localhost is probed once; auto-use only in the AI panel; the
  instructions say how they apply (quiz language wins, the chat still
  talks first, the app saves); runs of 3+ angle brackets are cut in web
  text; the research plan reads the model's replies until something was
  read from the web. Version 1.5.0 (Jakub OK'd merge and release).
- Next: Jakub pushes tag `v1.5.0`. Open: CR-2 (how long Windows takes to
  refuse a closed loopback port) needs a measurement on the event laptop.

## 2026-11-28 - ai-made-themes
- Done: an AI app makes named themes (designs) over MCP: `save_theme`
  (new from a built-in parent, or changed by id; colours, corners,
  headings, buzzer colours, backgrounds from photos/videos in the folder
  or SVG the AI draws, font files) in `crates/quiz-ai/src/theme_design.rs`.
  A design made on this computer has a `.made-here` mark in its folder,
  which a quiz file never replaces. Theme
  packages on disk in `crates/quiz-file/src/theme_package.rs`: installed
  in `<app data>/themes/<id>/` (TH-6), a `.quiz` file carries its custom
  theme in `theme/` and opening it installs it unless one as new is there
  (TH-1). The app reads themes again on window focus (`list_themes`) and
  tells every window (`themes` event); Studio's Design gallery deletes a
  custom theme from its tile's context menu (`delete_theme`). No MCP
  delete tool (Jakub's decision 2026-11-28).
- Then 17 rounds of Opus code, security and bug-hunt review and a final
  Fable review, all fixed: a lock file and staging for every change, the
  `.show` hold so nothing changes during a show, folder limits (200
  themes, 4 GB, 512 MB a package), themes in local app data, designs
  Claude Desktop from the Store saves in its MSIX copy taken in
  (`theme_package::adopt`), no link leading out of a quiz folder, a theme
  a quiz carries that this app cannot read kept as it came
  (`read_as_is`). Version 1.6.0 (Jakub OK'd merge and release).
- State: make check green; branch `claude/project-thread-t2dax4`, PR #90.
- Next: Jakub pushes tag `v1.6.0`, then tries it with Claude Desktop on
  Windows (docs/hardware-test.md §8 step 7: the Store app's copy, the
  `.lock` in Process Monitor, save_theme during a show).
- Blockers / open questions: an import dialog for theme packages (TH-1)
  is still planned; Studio's local AI panel cannot make themes yet.
  Accepted: a link swapped in the MSIX copy between check and copy; an AI
  change to a design a quiz brought makes it made here.

## 2026-12-04 - read-aloud-switch (reading out switched in the Director)
- Done (Jakub: reading aloud was hidden in Studio › File › Quiz settings;
  he wants a quick on/off in the Director): the quiz's `readAloud` now
  only says how a show starts. The quizmaster switches reading for the
  running show with `Command::SetReadAloud { readAloud }` (journaled, so a
  resumed show reads as switched; `Game::read_aloud`, `GameView.readAloud`;
  `waits_for_reading` goes by it, and switching off while a question
  waits for its reading starts its clock). Three places: a Reading aloud
  toggle at the foot of the command panel (beside the projector, always
  in reach), a Reading aloud row with a switch button in the check before
  a show (shown also when off), and "Reading aloud in this show" in
  Settings › Voices for reading aloud. Turning it on in a quiz set to off
  reads the question alone (`readingSwitchedOn`).
- State: branch `claude/project-thread-4twvjf`; make check green before the PR.
- show-sim now plays `SetReadAloud` too, which shifts its random stream:
  a `SOAK_SEED` noted before this change replays another show.
- Next: Jakub's review and OK to merge.

## 2026-12-04 - welcome-holds-buzzers (waiting screen before the registration)

- Done (Jakub: people handed buzzers early press them out of boredom and
  register; he wants everyone registered together after the buzzers are
  handed out): from rules version 9 the welcome screen (SF-3) holds the
  buzzers back (`Game::welcome_holds_buzzers`): presses there are ignored
  and not journaled, the buzzers are `BuzzerMode::Off` and dark, and Next
  (the remote's middle key) opens the registration. Older shows replay as
  played. The intro video can play its own sound (`welcome.introSound`,
  a looping clip with music) in place of the welcome music, at the music
  volume. The AI's default instructions switch a "starting soon" welcome
  screen on, with the quizmaster's logo when given.
- Next: Jakub tries it with the 303S receiver (presses on the welcome
  screen do nothing, Next opens the registration); sound of the intro
  video on the event laptop's WebView2.

## 2026-12-04 - powerpoint-layout
- Done: a review of where things live against PowerPoint; a Fable model
  judged each proposal against the current state (Jakub asked for that)
  and this branch builds what it chose. Director: Receiver, Lights and
  Settings apart at the right of the tab row (icons only below 1100 px),
  a one-line status bar, Settings in two columns from 1200 px, the time
  left large over the Questions tab's preview and a card with the next
  slide. Editor: QUESTION is a contextual tab (question slides and the
  Categories view), the slide type is on HOME, HOME has a font group for
  the selected text (`fontRows`), QUIZ SHOW has Quiz settings instead of
  Back to the Director, AI assistants sit apart at the bottom of File,
  the status bar has Test (F5), property pages always show their names.
- Not done, by the judge's choice: typing on the canvas (E1, after the
  event season), thumbnails of recent quizzes (D4), a projector mirror in
  the Director.
- State: make check green; buzzdome-layout clean from 960x600 to
  2560x1360; branch `claude/project-thread-0lapxo`.
- Open: the editor E2E crawl clicks QUESTION, which now exists only while
  a question (or the Categories view) is selected; the crawl's quiz holds
  questions only. The E2E harness finds Director tabs by visible text, so
  it needs a window of 1100 px or more (default 1280).

## 2026-12-04 - full-review-and-attack (whole-app review, attack pass, 1.7.0)
- Done: #91-#94 merged via #95. A whole-codebase review (Fable
  orchestrating Opus reviewers) gave FR-1..FR-53, fixed on this branch
  with Jakub's eight decisions (FR-9 Save asks when the file changed on
  disk, FR-27 "Ukončit", FR-28, FR-29, FR-30, FR-43, FR-48 "Editor
  kvízů", FR-53; FR-12 not done, FR-35 after the event). Then an
  attacker/defender pass over every part of the app gave AD-1..AD-53
  (0 critical, 7 major), all fixed with regression tests and re-checked
  against their proofs. Behaviour decided with the recommended options:
  resumed shows refuse edits that move, add or remove slides (AD-2); the
  quizmaster's pause survives a wrong buzz or a switched-off team (AD-8)
  and holds the all-answered step (AD-9); a press counts by its own
  arrival time (AD-11); after a resume a "keep the one before" stage
  shows the last look it showed (AD-14); welcome heading and footer wrap
  and shrink (AD-33); a billboard picture keeps about 40 % of the stage
  (AD-35); 200 % text may shrink below the author's size and the editor
  warns (AD-36); ending a question just after zero is a time-up with its
  cue (AD-44). New shows start over an unfinished one only when the
  quizmaster agreed (backend refuses otherwise). Version 1.7.0.
- Reports: /mnt/project-files/reviews/full-review-2026-12-04/ and
  attack-2026-12-04/ (outside the repo).
- State: make check green, Linux E2E 57/57; rules changes folded into the
  unreleased RULES_VERSION 9.
- Fixed after the attack pass: BF244 (a test run keeps the kept stage
  look), BF245 (held look kept in the file while the lights setup is
  refused) and BF246 (303S message rest bounded to 100 ms).
- Open: a question's own picture still yields to text (AD-35 limit);
  FR-23 part c (sound board and voice over the intro); Windows-only code
  in helper_process.rs is compiled only on Windows CI.

## 2026-12-05 - deep-branch-hunt (every code branch, before the 1.7.0 tag)
- Done: a final check of main 1.7.0 (BF247 lights hold after a refused
  setup, setup told only while running, answer chart room, docs), then
  a branch-by-branch hunt over 12 areas gave DB-1..DB-38 (6 major), all
  fixed with regression tests. Behaviour chosen with the recommended
  options: an open leaderboard holds an automatic step that would start
  under it (DB-1, rules 9); sheet answers keep their column place when a
  right answer is marked (DB-3); typed Excel cells (flags, dates,
  decimals) get an import note and flags follow the quiz language
  (DB-4); cancelling "Restart the question?" after the step got held
  shows a caution (DB-22); a hidden answer hides the answer chart
  (DB-23); registration draws buzzers above 100 (DB-25); Studio cannot
  be left or test-run while the AI assistant writes (DB-33).
- Report: /mnt/project-files/reviews/deep-2026-12-05/findings.json.
- Open: a fastest-finger question with no readable right answer from an
  AI is not flagged (judged by hand); whole-number percent cells (100 %
  as 1) get no import note; registration with very many buzzers above
  100 is not layout-checked.

## 2026-12-12 - read-aloud feedback (colleague's test on the event laptop)
- Done: the first words of a reading were lost after a pause. Likely
  cause: a clip played as its own media element on an output that went
  to sleep in the silence (Chromium's SilentSinkSuspender; HDMI, USB,
  Bluetooth and power-saving sound chips). The clip now plays through the
  window's audio context, and the Director keeps it sounding with noise at
  -84 dBFS while a show runs (`audio/keep-awake.ts`). Not verified on the
  event laptop yet.
- Done: the voice says the right answer once shown ("Správná odpověď je
  za Bé" + answer; `voice::Line::correct`) and reads section and
  explanation slides (`Line::title`); quiz settings `readCorrectAnswer`,
  `readInfoSlides`, per-show switches `Command::SetReading`. The Director's
  command panel has three switches and sliders for the voice, effects and
  music levels (`SoundLevels`, per computer in `library/player.json`).
  The Questions switch now turns on the question with its answers.
- Open: hear the fix on the Windows laptop with the projector's HDMI
  sound; the voice is not tied to the quiz's effects volume any more.

## 2026-12-12 - free-slide-layout (QZ-15)
- Done: a slide's parts, further pictures and text boxes placed freely,
  as in a presentation program (Jakub agreed to all eight design
  recommendations on 2026-12-12). Format: `Slide.layout` (quiz-core
  `layout.rs`); a quiz is written as schema 6 only when a slide has a
  layout, else 5, so older apps still open quizzes without one and the
  shipped journal lines keep their version. Projector: `host/FreeSlide.tsx`
  fits each box's text. Editor: drag, eight handles with smart guides
  (`editor/snapping.ts`), arrows nudge, front/back, Reset layout, INSERT
  text box, a second picture becomes a layout object (`useFreeLayout.tsx`,
  pure changes in `layout-edits.ts`). AI panel and MCP `change_quiz` write
  `layout` (`quiz_edits.rs` `layout_guide`).
- Open: category sample slides cannot be placed (categories carry looks,
  not layouts); the frame of a part measured on the canvas is its drawn
  box, so the answers block can look slightly different once frozen.
- Review fixes (BF253, BF254): the buzz bar and joker strip band at the
  stage's foot (`footBand`, `answersClearOf` in `host/layout.ts`) keeps a
  free question's answers above it on the projector, the editor shades it
  and snaps to its top edge, the question's default frames end above y 910;
  an explanation's question is selectable in its type's layout too.
  Later review rounds (BF264-BF299): answers stored where drawn, selection
  follows objects, measured answers keep their tiles, canvas menu, handles
  at the stage's edge, type change keeps frames for the same role.
- Merged with #99 (read-aloud feedback): an info slide's reading now says
  its free layout's text boxes after its text, in layout order, empty ones
  passed over (BF255, `infoLine`). Version 1.8.0 with this PR.

## 2026-12-12: Director sound controls polish, reading after effects

- Reading switches are green while on and red while off (Jakub's choice),
  white text and ring; the icons fit their ring on a low window (28 px ring,
  16 px glyph) instead of overflowing it.
- Level sliders are drawn by the app (`.sound-level input`, `--level`), so
  the knob reaches the track's end and the lit track ends at the knob; on a
  low window the levels are one grid (`.sound-levels`, subgrid rows), so
  the three sliders are as wide and start at one line.
- A reading whose moment came with an effect waits 1.25 s
  (`READ_AFTER_CUE_MS`, `cueAtMoment`): the right answer after the reveal's
  cue, and a question that shows with its clock running after the clock's
  start cue (was 0.7 s for the answer only).
## 2026-12-12 - editor-headings-and-details
- Done: presses go through the empty part of a free layout's box (an empty media
  part, a text box frame) to what is drawn behind it, so a heading under them
  moves again; new text boxes and pictures go where they cover nothing
  (`clearSpot`); a text's size shows as a share of the slide's normal text
  (`theme/text-size.ts`, the stored `TextStyle.size` keeps its meaning); Text
  style row (theme's, normal, heading 1-4); most used fonts at the top of the
  font list. Fable's detail hunt: line breaks in titles and questions, cut /
  copy / paste / duplicate of a picture or text box, the clock bar kept whole on
  the stage, Escape cancels a drag, pictures keep their shape by a corner, Tab
  cycles the canvas parts, a note for a text drawn below 70 %, clearer disabled
  reasons and labels.
- State: branch `claude/project-thread-l840fy`.
- Next: guardian review, then merge and release 1.9.0 with Jakub's go-ahead
  (given 2026-12-12 13:05 UTC once everything is ready).
- Blockers / open questions: not done from the hunt: a larger minimum text
  frame (F7), type change covering own objects (F6), the Edit dialog over the
  text (F10), first move of a media question growing its text (F12).

## 2026-12-12 - read-aloud-audit-fixes
- Done: Fable's read-aloud audit, fixed in `crates/voice/src/speech/` and
  `voice::Line::parts`: ordinals agree with more nouns and cases (kole, roce,
  -ou, -em, léta, joined ordinals, "v 2. polovině 19. století"), rulers'
  numerals follow the name's case, inner abbreviations ("např.", "tj.",
  "e.g.") no longer end a sentence, new abbreviations and titles,
  subtractions vs ranges vs scores, fractions, dotted Czech numbers, times
  (h.mm, seconds, whole hours, ranges), ISO dates, more units and money,
  spelled Czech acronyms and initials, text in capitals, signs (§ # ® ™ ©),
  English decades, scales and single Roman numerals; parts with nothing to
  say are passed over and parts end as sentences. UI (`read-aloud.ts`): an
  info slide's lines are sentences, text boxes in reading order, the system
  voice's fallback ends sentences the same way. Checked by ear: 342 test
  lines re-rendered, 150 changed, all reviewed and heard with Whisper small
  (`docs/design.md` 1.8).
- Skipped on purpose: a spaced ":" between numbers stays (score or
  division); the "jeden" noun list, ordinal gender guessing beyond the
  lists, "1. Mistrovství" (a capital after an ordinal reads as a sentence
  end), the audit's format question (C3).
- State: branch `claude/project-thread-fohoh2`, merged with main at #102.
- Next: PR, guardian review, merge and release with Jakub's go-ahead.


## 2026-12-12 - pronunciation-list
- Done: a per-quiz pronunciation list (`Quiz::pronunciations`, `{word, sayAs}`,
  optional, no schema bump: older builds list it as not read and drop it on
  save, as with `settings` before). Read leniently, limits 200 entries of 80
  characters (`tooManyPronunciations`, `textTooLong`; keep from saving, not
  from playing). `GameView.pronunciations` carries it to the show's reading;
  `audio/pronunciation.ts` `pronounce` is applied in `read-aloud.ts` `said`,
  the one place every voice line is made. Studio: File › Settings, after the
  voice, rows of word / say as / try / remove / "N× v kvízu", an empty last
  row adds one. AI: `{"action":"quiz","set":{"pronunciations":[...]}}`.
- State: make check green; branch `claude/project-thread-fohoh2`.
- Next: listen to a few entries with the real voice model in the app.

## 2026-12-12 - read-aloud guardian round 1 (BF322-BF355)
- Done: voice text fixes (ranges down from 100+ read "až", ambiguous units,
  instrumental ordinals only after s/před/za/nad/pod/mezi, abbreviations kept
  in shouted text, CD/XL/DC spelled not Roman, 1 and 2 agree with the noun,
  genitive ordinals after a noun, units after "kolik", powers and roots,
  "St." Street, an answer's own "A)" not said twice). Pronunciation list:
  stable rows (an emptied row goes on blur), blank words never written,
  states per row (twice, not in quiz, only another form, missing how to say),
  forms the entry misses, paste of a two-column list, filter from 10 words,
  own scroll box, "Přidat do slovníčku výslovnosti…" under a question's
  "Jak přečíst" (adds the selected word); one-letter and capital entries
  match as written, any apostrophe matches. MCP: heading levels as quiz-core
  constants and in the guides, single-entry pronunciation changes, unread
  values of change_quiz/write_quiz reported in leftOut, schema ranges.
- Left: BF354 (look_at_picture SVG/video frames), BF334 nits (list in every
  GameView), glued "5km" not matched by a "km" entry (voice reads units
  itself), English "1,5 million" and ".5".

## 2026-12-13 - agent-setup
- Done: tightened the agent setup. Subagents: sharper descriptions, models
  by role (opus for planner, implementer, code and security reviewers,
  bug-hunter, verifier; sonnet for test-engineer and UX reviewer; haiku for
  docs-keeper, now bookkeeping only), reviewers can write their report and
  a frontmatter hook (`protect_files.py --only`) keeps them inside `.work/`.
  Skills: `/feature` sizes the task first, `/review` picks reviewers from
  the diff and skips the verifier when nothing was found, the fix loop
  re-reviews only the fix. One fact in one place: finding format in
  `docs/review-guide.md`, module list in `docs/architecture.md`, UI
  conventions in `.claude/rules/frontend.md`; `AGENTS.md` is under 200
  lines. Stale paths fixed (feature matrix, hardware research).
- State: no application code changed; `make agents` green (99 hook cases);
  branch `claude/project-thread-7048h9`.
- Next: Jakub sets ADR-0001 to Accepted or rejects it; run one real
  `/feature` and adjust models if a role proves too weak or too costly.
- Blockers / open questions: frontmatter hooks were not exercised in a live
  Claude Code session, only through `test_hooks.py`.

## 2026-12-18 - review-2026-12-18
- Done: whole-repo review of Buzzdome 1.10.0 (findings RV-1..RV-66 and RV-S1/S2) fixed on `claude/project-thread-b1ldt0`, 72 commits `47f75f2..093b0dd` (first fix `abb7419`, rules-10 changes first). `RULES_VERSION` is now 10: Next in the grace after time up ends a question as End question does (RV-18); a joker may be played on an interim ranking shown in full (RV-19); `AddPlayer` takes a name another player has (RV-46). Replays below version 10 are unchanged. Majors: RV-1 a failed journal write no longer makes the receiver restart a fastest-finger round; RV-2 a background video's sound plays at the show's levels; RV-3 the right-answer voice line reads "Kdy?" answers as the question's clip does; RV-4 an AI list written as no list is reported (`listUnread`), not dropped silently. Other areas: quiz format and sheet export (RV-24..26, RV-47, RV-48), shell and watchdog (RV-11, RV-12, RV-14, RV-15, RV-66), voice reading (RV-9, RV-10, RV-20, RV-38..40, RV-56..60), Director (RV-5..8, RV-13, RV-21, RV-22, RV-49..55), Studio (RV-17, RV-28..33, RV-51, RV-52, RV-S1, RV-S2), E2E and CI gates (RV-42..44, RV-62..65).
- Docs: this entry and one lessons-learned line only. The docs-keeper may edit only `docs/memory/`, `docs/features.csv` and spec status cells, so the design, specification and architecture lines in `.work/review-2026-12-18/doc_lines.md` are NOT applied yet (see Next).
- State: `make check` not run in this step; no check output for the round was in the material. Branch `claude/project-thread-b1ldt0`, HEAD `093b0dd`, not pushed.
- Next: run `make check` on `093b0dd` and show the output; then apply the pending doc lines (SF-8, QZ-11, design.md sections for rules 10, reading, receiver, lights, updates, sheet, AI changes, Studio), checking each against the code (the fix2 entry wins).
- Blockers / open questions: known gaps left: RV-27 a draft.json pointer that cannot be written is only logged (no UI warning; after a Save As a restart names the earlier file); RV-57 "A"/"V" after "kolik" before a lowercase word reads as a unit (pinned trade-off, `readAs` fixes it); Shift resize of a question's answers above the bar band may grow wider than the stage (a shipped test requires it); English reading still splits a grouped number after a spaced "+" in a sum. Czech "+" numbers read as phone groups only at the start of the text or after a phone word (tel., volejte, infolinka, telefonní číslo, …); "Číslo: +420 …" without a phone word reads as one amount, as on main. Hardware not yet checked: the SoundSwitch release at quit, and how Windows reports a journal deleted while open.

## 2026-12-22 - update-check-in-settings
- Done: a Windows 11 install offered no update and the Director said nothing about why: a failed check was only logged, and the banner hides while a show is open. Server side verified fine (latest.json of 1.11.0 on the new and the old repository address, installer signature valid, every release since 0.2.0 asks the Buzzdome address). Settings › Updates now shows the version, what the last check found (latest, newer version, waits for the show) or why it failed, and *Check for updates* asks the server again (`update_check { again }`). A failed check is its own error `UpdateCheckFailed`; updater errors carry their causes (`updates::error_chain`), as reqwest's own message leaves the cause out. The banner and Settings share one store (`hooks.ts`, `useUpdateCheck`). Preview: `?update=unreachable`.
- State: branch `claude/project-thread-z1j0j4`.
- Next: once released, ask the colleague what Settings › Updates says; the published installer has no Authenticode signature, so a company policy that blocks unsigned programs in `%TEMP%` would show as a failed install.
- Blockers / open questions: the colleague's actual reason is still unknown.

## 2026-12-22 - security-review
- Done: security review of the whole app and its fixes on
  `claude/project-thread-2uvzm3`. Dependencies: `cargo audit` 22 to 0
  vulnerabilities (one let a crafted quiz file crash the app), `npm audit`
  15 to 0 (build and test tools only). Web research: more address forms
  count as the local network, and a compressed page, library download or
  model reply is limited by what it unpacks to (`read_at_most`). Sheet
  export copies only pictures, sounds and videos; formulas after spaces or
  with full-width signs are defused. A quiz file with many ZIP64 end records
  is refused. An error of a formula in an `.ods` sheet stays empty with
  calamine 0.39.
- State: version unchanged (1.11.0); installed apps get this only with a
  release. `cargo audit` still warns of 7 unmaintained or unsound crates
  that the stack brings in (glib 0.18 and others), with no update to take.
- Next: watch `windows-tests` in CI, as the lockfile moved some
  Windows-only dependencies.
- Blockers / open questions: none.

## 2026-12-22 - layout-in-webkit
- Done: two faults the owner photographed on macOS in 1.12.0 (a light look's brightness slider over "Effect"; the row headers of the buzzer colour table stacked while scrolling) and more found by going through screenshots of every tab, editor page and projector scene in WebKitGTK, light and dark, Czech and English: columns pushed out of a narrow window (Questions, Results), names cut in Teams, number headers not over their numbers, buttons under the scroll bar in the show check, an empty line in the Settings boxes, a light's + and - on two lines, editor text boxes at half width, ribbon selects over the row below. The layout check gained `--engine webkit`, scrolled states and the reports overlap, stuck, cut, squashed and sideways.
- State: branch `claude/project-thread-xqu90c`; no Rust change; version 1.12.1 (the owner asked for a release on 2026-12-22).
- Next: look at the two photographed places on a Mac after the release.
- Blockers / open questions: a Mac's own WKWebView cannot run in CI or the cloud; its selects and number boxes are drawn differently from WebKitGTK's.

## 2026-12-22 - release-signing-job
- Done: `release.yml` signs the updates in a job of its own (`sign`), the
  only one with the release key; the build jobs bundle with a throwaway key
  and have no secret. `build.yml` bundles the same way, so a manual Build
  tries it. A streamed model reply that unpacks past the limit fails instead
  of ending as if whole (BF602). The receiver E2E test waits for the
  result's colours before the receiver is pulled out: it could note them too
  early (e2e/windows failed once on 3579252).
- State: the signing step was tried locally with a throwaway key; the whole
  Release workflow runs first at the next tag.
- Next: a manual Build of this branch before the merge; at the next release
  Jakub approves after the installers are built, not before.
- Blockers / open questions: none.

## 2026-12-26 - ci-optimization
- Done: every action on its Node 24 release, pinned by commit; Linux jobs
  on Ubuntu 24.04 (22.04 runners retire in April 2027); a timeout on every
  job but release `sign`; a "Run workflow" has its own concurrency group and
  each commit of main has one; Windows E2E on every push and the nightly
  soak every night (public repository: standard runners cost no minutes);
  apt retries; `workflow-lint.yml` (actionlint + shellcheck). Version 1.12.2
  (the owner asked for a release on 2026-12-26).
- State: `make check` and the Linux E2E suite (63 tests) passed on Ubuntu
  24.04; the branch's Build was green, Windows E2E included.
- Next: a manual Build of main before the tag tries the installers and the
  signing rehearsal with upload-artifact v7.
- Blockers / open questions: none.
