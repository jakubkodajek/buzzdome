<p align="center">
  <img src="app/src-tauri/icons/128x128@2x.png" width="128" height="128" alt="Buzzdome logo">
</p>

<h1 align="center">Buzzdome</h1>

<p align="center">
  A desktop quiz show for live events.<br>
  Questions on the projector, players on wireless buzzers, the quizmaster in control from one laptop.
</p>

<p align="center">
  <b>English</b> · <a href="README.cs.md">Česky</a>
</p>

---

Buzzdome runs a quiz night from start to finish: writing the quiz,
registering the teams, asking the questions with a clock and sounds,
scoring, and showing the final ranking. It works offline on one laptop,
with no server and no phones. Every step of a show is saved to disk before
it appears on screen, so if the app crashes or the laptop restarts, the
show carries on where it stopped.

It runs on Windows and macOS. The interface is in Czech and English.

Buzzdome is an independent project. It is not affiliated with or endorsed
by the makers of any other quiz or game-show software.

## Contents

- [What it does](#what-it-does)
- [Install](#install)
- [Running a show](#running-a-show)
- [Quiz files](#quiz-files)
- [Writing quizzes with AI](#writing-quizzes-with-ai)
- [Building from source](#building-from-source)
- [Repository layout](#repository-layout)
- [Documentation](#documentation)
- [Licence](#licence)

## What it does

**Two windows.** The *Director* runs on the laptop screen: it moves the
show forward, shows each buzzer's state and lets the quizmaster correct
scores. The *projector* window shows the slides full screen on a second
monitor and never makes decisions of its own.

**Question types.** In *everyone answers* questions each team picks A to D
before the clock runs out. In *fastest finger* questions the first team to
buzz answers aloud, the quizmaster marks it right or wrong, and the next
team in the queue gets its turn. Quizzes can also have info slides,
explanations, round scores and a final podium.

**Wireless buzzers.** Buzzdome drives Enjoy 303S RGB buzzers (up to 64 per
receiver) through their USB receiver. The order of fastest-finger presses
comes from each buzzer's own timer, not from the computer. Buzzer lights
show ready, answered, locked, first, right and wrong, in colours the
quizmaster chooses. The quizmaster's handheld remote can drive the show.
A keyboard and on-screen buzzers always work, with or without hardware.

**Quiz editor (Studio).** A slide editor with a ribbon, thumbnails, a live
canvas, a properties panel and a table view. Pictures, video, sound and
text boxes can be placed freely on a slide. Undo, a crash-safe draft and a
test run are built in.

**Import and export.** Questions can be imported from Excel, OpenDocument
and CSV spreadsheets, and exported to CSV. Results can be exported to CSV,
printed or saved as PDF.

**Look and sound.** Twelve built-in themes, five clock designs,
backgrounds per screen, a welcome screen with the quiz's logo, a sound
library with a sound for each moment of the show, and a media player with
a sound board for the quizmaster.

**Reading aloud.** Questions and answers can be read out by a voice that
runs offline on the laptop, in Czech or English.

**Stage lights.** DMX over USB interfaces, Art-Net and sACN, with lighting
looks that follow the show. OSC and MIDI messages can drive other show
software.

**Crash-safe shows.** Every step is written to a journal before it is
shown. A show that crashed or was closed resumes from the start screen.

## Install

Download the latest installer from the
[Releases page](https://github.com/jakubkodajek/Buzzdome/releases/latest):

| System | File |
| --- | --- |
| Windows 10 and 11 | `Buzzdome_x64-setup.exe` |
| macOS (Intel and Apple silicon) | `Buzzdome_universal.dmg` |

Once installed, the app offers each newer release by itself when the
Director opens without a show running.

The installers are not code-signed with a Windows or Apple certificate yet:

- **Windows:** SmartScreen warns on first start. Choose *More info*, then
  *Run anyway*.
- **macOS:** open the app once, then go to *System Settings › Privacy &
  Security* and choose *Open Anyway*. Allow *Input Monitoring* if macOS asks,
  so the app can read the buzzer receiver.

Test builds between releases, including Linux packages, come from the
*Build* workflow in GitHub Actions (*Run workflow*, then download the
`buzzdome-windows`, `buzzdome-macos` or `buzzdome-linux` artifact). On
Linux, install the udev rule shown in the Director's *Receiver* tab so the
receiver can be opened without root.

## Running a show

1. Open a quiz on the Director's start screen: a recent file, *Open quiz…*
   or the demo quiz.
2. Open the projector window. It goes full screen on the monitor chosen in
   *Settings*.
3. Plug in the buzzer receiver. The *Receiver* tab finds it and lists each
   buzzer as it is pressed. Without a receiver, use the keyboard or the
   on-screen buzzers.
4. Register the teams. A press on a buzzer registers it, and team names
   can be prepared in advance.
5. Run the show with *Next*, the keyboard or the remote. The Director only
   offers the steps that make sense at that moment.

Before a show, the Director checks the receiver, the buzzers, the
projector, the sound, the reading voice and the free disk space. A checklist for testing real
hardware is in [`docs/hardware-test.md`](docs/hardware-test.md).

## Quiz files

A quiz is one `.quiz` file: a ZIP archive with a versioned `quiz.json` and
a `media/` folder. The format is a stable, documented contract, so quizzes
written today keep opening in later versions. It is described in
[`docs/quiz-format.md`](docs/quiz-format.md), and
[`samples/demo-quiz.json`](samples/demo-quiz.json) is a complete example.

## Writing quizzes with AI

There are two ways to let an AI help with a quiz.

- **An AI app on your computer.** Buzzdome works as an MCP server for
  Claude Desktop, Antigravity, Codex and other apps that run local MCP
  servers. Connect one under *File › AI assistants*, then ask it in its own
  chat to write a quiz on a topic. The app only gets access to one folder
  you choose.
- **The AI panel in Studio.** A chat panel inside the editor that talks to
  a model running on your own computer (for example through Ollama or
  LM Studio). It can draft questions, read pictures, write down a recording
  and look things up on the web.

Details are in [`docs/ai-assistants.md`](docs/ai-assistants.md).

## Building from source

Buzzdome is built with [Tauri 2](https://tauri.app): the core is Rust and
the interface is React with TypeScript.

### Prerequisites

- **Rust** at the version pinned in [`rust-toolchain.toml`](rust-toolchain.toml)
  (rustup fetches it automatically).
- **Node.js 22.**
- **Windows:** Rust with the MSVC toolchain and the Microsoft C++ Build
  Tools (*Desktop development with C++*). WebView2 ships with Windows 10
  1803 and later. The receiver is a HID device and needs no driver.
- **macOS:** the Xcode Command Line Tools.
- **Linux:** Tauri's WebKitGTK packages plus `libudev-dev` and
  `libasound2-dev`. The full list is in
  [`.github/actions/linux-deps/action.yml`](.github/actions/linux-deps/action.yml).

### Commands

The `Makefile` runs every step in the right order:

```sh
make setup     # install UI dependencies and fetch the voice libraries (once)
make dev       # run the app in development mode
make check     # lint, type-check, build and test everything, as CI does
make preview   # UI preview in a browser with a mocked backend
make e2e       # end-to-end tests of the real app (Linux)
make soak      # thousands of random shows and crash drills
make help      # list all targets
```

To build an installer for the current system:

```sh
cd app && npm run tauri build
```

On Windows this makes an `.exe` (NSIS) and an `.msi` installer. If the MSI
step fails at `light.exe`, turn on VBSCRIPT under *Settings › Apps ›
Optional features*, or build only the `.exe` with
`npm run tauri build -- --bundles nsis`.

The individual commands behind each target are listed in
[`AGENTS.md`](AGENTS.md#commands).

### Continuous integration

- [`build.yml`](.github/workflows/build.yml) lints and tests every push,
  runs the Windows tests and builds test installers on demand.
- [`e2e.yml`](.github/workflows/e2e.yml) runs the end-to-end tests on
  Linux and Windows on every push.
- [`nightly.yml`](.github/workflows/nightly.yml) runs 30 000 random shows,
  10 000 crash drills and repeated end-to-end runs every night.
- [`release.yml`](.github/workflows/release.yml) builds, signs and
  publishes a release when a version tag is pushed
  ([`docs/releasing.md`](docs/releasing.md)).

## Repository layout

```text
app/
  src/            React UI: director/, host/ (projector slides), editor/ (Studio)
  src-tauri/      Tauri shell: commands, windows, show thread, journal, built-in themes
  e2e/            end-to-end tests through WebDriver
crates/
  quiz-core/      game model, state machine, scoring (pure, no I/O)
  quiz-file/      .quiz files, media, spreadsheet import and export
  buzzers/        buzzer driver trait, USB-HID receiver, Enjoy 303S protocol
  lights/         stage lights: DMX, Art-Net, sACN, OSC, MIDI
  voice/          offline reading aloud and speech recognition
  quiz-ai/        quiz JSON Schema, MCP server, AI panel logic
  show-sim/       random quizzes and shows for soak tests
docs/             specification, architecture, design, quiz format, releasing
  adr/            architecture decision records
  memory/         project notes shared by people and AI agents
samples/          the demo quiz shipped with the app
.claude/          AI agents, skills and hooks for development
```

The architecture on one page is [`docs/architecture.md`](docs/architecture.md).

## Documentation

| Document | Covers |
| --- | --- |
| [`docs/architecture.md`](docs/architecture.md) | the codebase on one page: layers, invariants, where to change what |
| [`docs/design.md`](docs/design.md) | the full design: threads, buzzer stack and protocol, lights, build and release |
| [`docs/specification.md`](docs/specification.md) | requirements with IDs and their status |
| [`docs/quiz-format.md`](docs/quiz-format.md) | the `.quiz` file format |
| [`docs/ai-assistants.md`](docs/ai-assistants.md) | connecting AI apps, the AI panel, MCP tools |
| [`docs/hardware-test.md`](docs/hardware-test.md) | checklist for the real receiver and buzzers |
| [`docs/releasing.md`](docs/releasing.md) | how versions are released and how installed apps update |
| [`AGENTS.md`](AGENTS.md) | instructions for AI coding agents working on this repository |

## Licence

Copyright © 2026 Jakub Kodajek. All rights reserved. Buzzdome is
proprietary software for the author's own non-profit events; see
[`LICENSE`](LICENSE). Bundled third-party files keep their own licences:

- theme fonts, under the SIL Open Font License (`OFL.txt` next to each
  font in `app/src-tauri/themes/*/fonts/`);
- fixture data from the Open Fixture Library, under the MIT licence
  (`crates/lights/data/OPEN-FIXTURE-LIBRARY-LICENSE`).
