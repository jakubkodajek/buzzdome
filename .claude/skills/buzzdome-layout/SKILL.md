---
name: buzzdome-layout
description: Checks every Buzzdome window (Director tabs, quiz editor, projector scenes) for broken layout - a window that scrolls as a whole, bars that leave their edge or cover content, controls drawn under others or out of reach, texts over each other, also scrolled and in the macOS engine. Use after any change to app/src layout or CSS, before a release, or when a screen looks misplaced.
---

# Check the layout of every window

The Director, the editor and the projector are fixed frames: bars stay on
their edges (the Director's tabs on top, its status bar at the bottom, the
command panel on the left; the editor's ribbon and status bar), and only a
part inside scrolls. When a part grows taller than the window without its
own scroll box, the whole window scrolls instead: the status bar ends up in
the middle of the window over the content and the command panel stops
short. `check-layout.mjs` finds that and similar faults in the browser
preview.

## Run it

1. `cd app && npm ci` (once), then `npm run dev` and leave it running.
2. From the repository root:
   `node .claude/skills/buzzdome-layout/check-layout.mjs --shots <scratch dir>`
   (`--only director|editor|host` and `--lang cs|en` narrow it, `--url`
   points at another dev server). It needs Playwright: the cloud container
   has it; elsewhere `npm i -g playwright && npx playwright install chromium`.
3. It opens each Director tab with no show, in the lobby, while a
   question runs (also with sound, reading and video, with 20 long team names, and a long buzz queue), light and dark, in Czech and English; each ribbon tab, properties page and
   File page (quiz settings, AI assistants, ...) of the editor; and every projector scene of
   `app/src/dev/preview.tsx` (new scenes are picked up). Each at the
   window sizes a maximized window has on Windows, at that display scale
   (`ALL_SIZES` in the script): laptops from 960x600 (the Director's
   smallest) and full HD at 125 % and 150 %, monitors from full HD to QHD,
   4K and ultrawide, and 4:3 and 16:10 projectors. `--size WxH` checks one;
   a full run takes about half an hour, so run sizes in parallel
   (`xargs -P4`) when checking them all. It exits 1 and prints one line per
   problem. Every box that scrolls is also checked and photographed further
   down, to its end.
4. Run it again with `--engine webkit` (Linux only: `apt-get install
   webkit2gtk-driver xvfb`; `webkit-page.mjs`). The macOS app draws with
   WebKit, which lays some things out differently from Chromium. WebKitGTK
   is a close relative of it, not the same: a Mac draws its own selects and
   number boxes, so say in the report that a Mac itself was not checked.
5. **Look at the screenshots** of every screen you changed, small and large,
   scrolled too, even when the check reports nothing (the owner's rule of
   2026-12-22). It cannot see a text cropped inside a select, a button
   alone on its line, or a header not over its numbers. A contact sheet of
   a dozen screenshots reads well enough. Popups and dialogs are not opened
   by the script: open those you changed yourself.

## What it reports, and the usual fix

| report | what is wrong | fix |
| --- | --- | --- |
| `page-scroll` | the window itself scrolls | the part that grows gets its own scroll box: `overflow: auto` on the tab's root (as `.receiver`, `.lights`, `.settings`), or `flex: 1; min-height: 0` down the flex chain to the element that scrolls. A row of buttons that is too wide wraps (`flex-wrap: wrap`) |
| `bar` | a bar is not on its edge or not fully on screen | as for `page-scroll`; a new bar goes in `BARS` in the script |
| `covered` | a control is drawn under another element | a bar or panel overlaps content: find what grows past its box. Toasts and popups float on purpose and are skipped |
| `off-screen` | a control lies outside the window with no scroll box to reach it | as for `page-scroll` |
| `overlap` | two controls or texts lie over each other, or two headers that stay put do | in WebKit often a `flex-basis` in a parent as wide as its content (`inline-flex`), which WebKit does not count: give the part a `width`. Only a table's `thead` stays put, never a row's `th` |
| `stuck` | a header stays put below the top of its box, so rows show above it | no top padding on the box that scrolls, or no sticky header in it |
| `cut` | a text does not fit its control or is cut off without an ellipsis | let the part wrap or shrink with an ellipsis |
| `squashed` | a control is lower than its text | do not let it shrink (`flex: none`) or raise its height |
| `sideways` | a box scrolls sideways | let long texts wrap, or give the box more of a narrow window. A box meant to scroll sideways goes in `SCROLLS_SIDEWAYS`, one paged by arrows in `PAGED` |
| `stage` | (projector) a text leaves its part or the stage | see the script's header |

Never hide the problem with `overflow: hidden` on the window or a bar:
content would be cut off where the quizmaster cannot reach it.

## Keep it working

- A new tab, ribbon tab or properties page is found by its `role="tab"`.
  A new File page is found by its `data-page` in the backstage menu.
- A new kind of window or screen (a dialog that is its own page, a new
  editor mode) gets a block in the script's main loop.
- A new projector state gets a preview scene (`buzzdome-ui-change`, step
  10), which the script then checks.
- This script is the one browser check kept in the repository; other
  Playwright scripts stay outside it (`buzzdome-verify`, step 7).
