// Layout check of every window in the UI preview (mocked backend).
//
// Opens the Director (each tab, with and without a show, light and dark),
// the quiz editor (each ribbon tab and properties page) and the projector
// (each preview scene) at a few window sizes, and reports what a
// quizmaster would see as broken layout:
//
//   page-scroll  the window itself scrolls, so bars meant to stay put
//                (tabs, status bar, ribbon) scroll away or land mid-window
//   bar          a pinned bar is not at its edge or not fully on screen
//   covered      a visible control is drawn under something else
//   off-screen   a control lies outside the window with no way to scroll to it
//   overlap      two controls or texts are drawn over each other, or two
//                headers that stay put while their box scrolls
//   stuck        a header that stays put leaves a gap above it, where the
//                rows it should cover show
//   cut          a control's text does not fit in it, or a text is cut off
//                without an ellipsis
//   squashed     a control is too low for its text
//   sideways     a box scrolls sideways: its content does not fit the window
//   stage        (projector scenes) a text reaches past the 1920x1080 stage,
//                is cut off by a box it lies in, or spills out of its own box
//                (an answer's text out of its tile, the seconds out of the clock);
//                a ranking's heading drawn at its smallest because the
//                leaderboard leaves it no room; an answer under the bar at
//                the screen's foot (the buzz bar, the joker strip); a part of
//                the welcome or registration screen's body under its header
//                or footer; beside a stage of another shape, the slide's
//                background around a screen drawn over it (the leaderboard)
//
// Each is looked for where the screen opens and, in every box that scrolls,
// a box's height further down, to its end.
//
// Usage (from the repo root, with `cd app && npm run dev` running):
//   node .claude/skills/buzzdome-layout/check-layout.mjs [--url http://localhost:5173] [--only director|editor|host] [--lang cs|en] [--size WxH] [--shots <dir>] [--engine chromium|webkit]
// The Director and the editor are checked in Czech and English (texts differ in length),
// the projector in Czech (its texts are the quiz's).
// Chromium is the engine of the Windows app; WebKit (Linux only, `webkit-page.mjs`)
// is that of the macOS app, which lays some things out differently: run both.
// Exits 1 when it finds a problem.

import { createRequire } from "node:module";
import { mkdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { launchWebKit } from "./webkit-page.mjs";

const require = createRequire(import.meta.url);
async function launchChromium() {
  try {
    return require("playwright").chromium.launch();
  } catch {
    return (await import("playwright")).chromium.launch();
  }
}

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : fallback;
};
const base = option("url", "http://localhost:5173");
const only = option("only", null);
const shots = option("shots", null);
const engine = option("engine", "chromium");
if (!["chromium", "webkit"].includes(engine)) throw new Error(`--engine ${engine}: chromium or webkit`);
const LANGS = option("lang", null) ? [option("lang")] : ["cs", "en"];
if (shots) mkdirSync(shots, { recursive: true });

const repo = join(dirname(fileURLToPath(import.meta.url)), "../../..");
/** The preview's scene names, read from `app/src/dev/preview.tsx` so new scenes are checked too. */
const scenes = (() => {
  const source = readFileSync(join(repo, "app/src/dev/preview.tsx"), "utf8");
  const block = source.slice(source.indexOf("const SCENES"), source.indexOf("\n};", source.indexOf("const SCENES")));
  return [...block.matchAll(/^ {2}(\w+):/gm)].map((m) => m[1]);
})();

/**
 * Window sizes the app meets on Windows, as CSS pixels inside a maximized
 * window (screen / display scale, less the title bar and the taskbar), each at
 * its display scale so text and borders round as they do there. Laptops:
 * the smallest the Director allows (`minWidth`/`minHeight` in tauri.conf.json),
 * full HD at 150 % and 125 %, HD at 100 %, 16:10 full HD at 150 %. Monitors:
 * full HD (or 4K at 200 %), QHD at 100 % and 125 %, 4K at 150 % and 100 %,
 * ultrawide 2560x1080 and 3440x1440. Projectors (full screen): XGA 4:3, WXGA 16:10 and full HD.
 * `--size WxH` checks one of them.
 */
const ALL_SIZES = [
  { width: 960, height: 600, scale: 1 },
  { width: 1280, height: 640, scale: 1.5 },
  { width: 1366, height: 690, scale: 1 },
  { width: 1280, height: 720, scale: 1.5 },
  { width: 1536, height: 780, scale: 1.25 },
  { width: 1920, height: 1000, scale: 1 },
  { width: 2048, height: 1080, scale: 1.25 },
  { width: 2560, height: 1360, scale: 1 },
  { width: 2560, height: 1360, scale: 1.5 },
  { width: 3840, height: 2080, scale: 1 },
  { width: 2560, height: 1000, scale: 1 },
  { width: 3440, height: 1360, scale: 1 },
  { width: 1024, height: 768, scale: 1 },
  { width: 1280, height: 800, scale: 1 },
  { width: 1920, height: 1080, scale: 1 },
];
const SIZES = option("size", null)
  ? ALL_SIZES.filter((s) => `${s.width}x${s.height}` === option("size"))
  : ALL_SIZES;

/** Bars that keep their place while the rest scrolls, and the edge each belongs to. */
const BARS = [
  { selector: ".director > .workspace > .tabs", edge: "top" },
  { selector: ".director > .workspace > .status-bar", edge: "bottom" },
  { selector: ".director > .command-panel", edge: "left" },
  { selector: ".ribbon-tabs", edge: "top" },
  { selector: ".studio > .studio-status", edge: "bottom" },
];

const problems = [];

/** Runs in the page: every layout problem on screen now, as short strings. */
function inspect(bars) {
  const found = [];
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const root = document.scrollingElement;
  if (root.scrollHeight > vh + 1 || root.scrollWidth > vw + 1) {
    found.push(`page-scroll: the window scrolls (${root.scrollWidth}x${root.scrollHeight} in ${vw}x${vh})`);
  }
  const name = (el) => {
    const cls = typeof el.className === "string" && el.className.trim() ? "." + el.className.trim().split(/\s+/).join(".") : "";
    const text = (el.getAttribute("aria-label") || el.textContent || "").trim().replace(/\s+/g, " ").slice(0, 40);
    return `${el.tagName.toLowerCase()}${cls}${text ? ` "${text}"` : ""}`;
  };
  for (const { selector, edge } of bars) {
    for (const el of document.querySelectorAll(selector)) {
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) continue;
      const off = r.top < -1 || r.left < -1 || r.bottom > vh + 1 || r.right > vw + 1;
      const atEdge = { top: r.top <= 120, bottom: Math.abs(r.bottom - vh) <= 1, left: Math.abs(r.left) <= 1 }[edge];
      if (off || !atEdge) found.push(`bar: ${name(el)} is at ${Math.round(r.left)},${Math.round(r.top)}-${Math.round(r.right)},${Math.round(r.bottom)}, not on the ${edge} edge of ${vw}x${vh}`);
      // A top or bottom bar is one line: an item taller than the bar wrapped and is cut.
      if (edge === "top" || edge === "bottom") {
        for (const item of el.children) {
          const ir = item.getBoundingClientRect();
          if (ir.height > r.height + 1) found.push(`bar: ${name(item)} in ${name(el).split(" ")[0]} is ${Math.round(ir.height)} px tall, more than the bar's ${Math.round(r.height)} px`);
        }
      }
    }
  }
  // What a control's ancestors let show of it: their clipping boxes, intersected.
  const shown = (el) => {
    let r = el.getBoundingClientRect();
    let box = { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
    for (let a = el.parentElement; a && a !== document.documentElement; a = a.parentElement) {
      const style = getComputedStyle(a);
      if (style.overflowX === "visible" && style.overflowY === "visible") continue;
      r = a.getBoundingClientRect();
      box = { left: Math.max(box.left, r.left), top: Math.max(box.top, r.top), right: Math.min(box.right, r.right), bottom: Math.min(box.bottom, r.bottom) };
    }
    return box;
  };
  const scrollable = (el) => {
    for (let a = el.parentElement; a; a = a.parentElement) {
      const style = getComputedStyle(a);
      if (/(auto|scroll)/.test(style.overflowY + style.overflowX) && (a.scrollHeight > a.clientHeight || a.scrollWidth > a.clientWidth)) return true;
    }
    return false;
  };
  // The content of a closed <details> is not drawn, though it still has a box.
  const hiddenInDetails = (el) => {
    const details = el.closest("details:not([open])");
    return details !== null && !el.closest("summary");
  };
  // Boxes that show a part of their content on purpose: a gallery its arrows
  // page through, the ribbon of a narrow window, and the example sheet.
  const PAGED = ".theme-gallery";
  const SCROLLS_SIDEWAYS = ".ribbon-body, .sheet-example";
  /** Whether `el` is a part of `header`'s own table, in a box scrolled down, and `header` stays put over it. */
  const scrolledUnder = (el, header) => {
    if (!header || getComputedStyle(header).position !== "sticky" || header.closest("tr").contains(el) || !header.closest("table").contains(el)) return false;
    for (let a = header.parentElement; a; a = a.parentElement) {
      if (/(auto|scroll)/.test(getComputedStyle(a).overflowY)) return a.scrollTop > 0;
    }
    return false;
  };
  const controls = document.querySelectorAll("button, input, select, textarea, a[href], [role=tab]");
  for (const el of controls) {
    const style = getComputedStyle(el);
    if (style.visibility === "hidden" || style.display === "none" || el.closest("[hidden], [aria-hidden=true], dialog:not([open])") || hiddenInDetails(el)) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) continue;
    const box = shown(el);
    if (box.right - box.left < 2 || box.bottom - box.top < 2) {
      if (!scrollable(el) && !el.closest(PAGED) && (r.bottom > vh || r.right > vw)) found.push(`off-screen: ${name(el)} at ${Math.round(r.left)},${Math.round(r.top)}`);
      continue;
    }
    const x = Math.min(Math.max((box.left + box.right) / 2, 0), vw - 1);
    const y = Math.min(Math.max((box.top + box.bottom) / 2, 0), vh - 1);
    if (x < box.left || y < box.top) continue;
    const hit = document.elementFromPoint(x, y);
    if (!hit || el.contains(hit) || hit.contains(el)) continue;
    // A row that has scrolled under its table's header.
    if (scrolledUnder(el, hit.closest("th"))) continue;
    // A label or wrapper drawn around the control is the control's own.
    if (hit.closest("label") && hit.closest("label").contains(el)) continue;
    // Toasts and popups float over the window on purpose.
    if (hit.closest(".toasts, .toast, .popup, .menu, .dialog, [role=dialog], [role=menu], .context-menu")) continue;
    found.push(`covered: ${name(el)} lies under ${name(hit)} at ${Math.round(x)},${Math.round(y)}`);
  }
  // Everything the user reads or uses, with what is drawn of it: each control
  // and each element's own text. A slide (`.stage`) is a picture here.
  const parts = [];
  const visible = (el) => el.checkVisibility({ visibilityProperty: true, opacityProperty: true }) && !el.closest("[hidden], .stage, svg") && !hiddenInDetails(el);
  const add = (el, r, kind) => {
    let box = { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
    for (let a = kind === "text" ? el : el.parentElement; a && a !== document.documentElement; a = a.parentElement) {
      const style = getComputedStyle(a);
      if (style.overflowX === "visible" && style.overflowY === "visible") continue;
      const ar = a.getBoundingClientRect();
      box = { left: Math.max(box.left, ar.left), top: Math.max(box.top, ar.top), right: Math.min(box.right, ar.right), bottom: Math.min(box.bottom, ar.bottom) };
    }
    if (box.right - box.left > 3 && box.bottom - box.top > 3) parts.push({ el, kind, box });
  };
  /** The nearest part around `el` (or itself) placed over the page's flow: a popup, a sticky header. */
  const layer = (el) => {
    for (let a = el; a && a !== document.body; a = a.parentElement) {
      if (["sticky", "absolute", "fixed"].includes(getComputedStyle(a).position)) return a;
    }
    return null;
  };
  const CONTROLS = "button, input, select, textarea, a[href], [role=tab]";
  for (const el of document.querySelectorAll("body *")) {
    if (!visible(el)) continue;
    const style = getComputedStyle(el);
    const control = el.matches(CONTROLS);
    if (control) {
      const r = el.getBoundingClientRect();
      if (r.width < 2 || r.height < 2) continue;
      add(el, r, "control");
      const line = parseFloat(style.fontSize);
      if (!el.matches("[type=checkbox], [type=radio], [type=range], [type=color], [role=switch]") && r.height < line + 2) found.push(`squashed: ${name(el)} is ${Math.round(r.height)} px high`);
      if (style.textOverflow !== "ellipsis" && el.scrollWidth > el.clientWidth + 1 && style.overflowX !== "visible" && !el.matches("input:not([type=number]), textarea")) {
        found.push(`cut: ${name(el)} needs ${el.scrollWidth} px and has ${el.clientWidth}`);
      }
    }
    const own = [...el.childNodes].filter((n) => n.nodeType === 3 && n.textContent.trim());
    if (own.length === 0 || el.closest("select, textarea")) continue;
    const paged = el.closest(PAGED) !== null;
    for (const node of own) {
      const range = document.createRange();
      range.selectNodeContents(node);
      const r = range.getBoundingClientRect();
      add(el, r, "text");
      // Cut at the side by a box that neither scrolls nor ends it with an ellipsis.
      for (let a = paged ? null : el; a && a !== document.body; a = a.parentElement) {
        const as = getComputedStyle(a);
        if (as.overflowX === "visible") continue;
        if (r.right > a.getBoundingClientRect().right + 1 && !/(auto|scroll)/.test(as.overflowX) && as.textOverflow !== "ellipsis" && as.webkitLineClamp === "none") {
          found.push(`cut: ${name(el)} is cut off by ${name(a).split(" ")[0]}`);
        }
        break;
      }
    }
  }
  for (let i = 0; i < parts.length; i++) {
    for (let j = i + 1; j < parts.length; j++) {
      const [a, b] = [parts[i], parts[j]];
      if (a.el.contains(b.el) || b.el.contains(a.el)) continue;
      const w = Math.min(a.box.right, b.box.right) - Math.max(a.box.left, b.box.left);
      const h = Math.min(a.box.bottom, b.box.bottom) - Math.max(a.box.top, b.box.top);
      if (w <= 3 || h <= 3) continue;
      // What floats over the page covers it on purpose; what shares a layer, or two sticky headers, must not.
      const [la, lb] = [layer(a.el), layer(b.el)];
      if (la !== lb && !(la && lb && getComputedStyle(la).position === "sticky" && getComputedStyle(lb).position === "sticky")) continue;
      found.push(`overlap: ${name(a.el)} and ${name(b.el)} by ${Math.round(w)}x${Math.round(h)} px`);
    }
  }
  for (const el of document.querySelectorAll("body *")) {
    const style = getComputedStyle(el);
    if (/(auto|scroll)/.test(style.overflowX) && el.scrollWidth > el.clientWidth + 1 && el.clientWidth > 0 && visible(el) && !el.matches(`input, textarea, ${SCROLLS_SIDEWAYS}`)) {
      found.push(`sideways: ${name(el).split(" ")[0]} is ${el.clientWidth} px wide and its content ${el.scrollWidth}`);
    }
    if (style.position !== "sticky" || !visible(el)) continue;
    let box = el.parentElement;
    while (box && !/(auto|scroll)/.test(getComputedStyle(box).overflowY)) box = box.parentElement;
    if (!box || box.scrollTop === 0) continue;
    const gap = el.getBoundingClientRect().top - box.getBoundingClientRect().top - box.clientTop;
    const above = document.elementFromPoint(el.getBoundingClientRect().left + 4, el.getBoundingClientRect().top - 2);
    if (gap > 2 && gap <= parseFloat(getComputedStyle(box).paddingTop) + 1 && above && el.closest("table")?.contains(above)) {
      found.push(`stuck: ${name(el)} stays ${Math.round(gap)} px under the top of ${name(box).split(" ")[0]}, with rows showing above it`);
    }
  }
  return [...new Set(found)];
}

/** Runs in the page: marks the boxes that scroll down, and gives their number. */
function scrollBoxes() {
  window.layoutBoxes = [...document.querySelectorAll("body *")].filter((el) => /(auto|scroll)/.test(getComputedStyle(el).overflowY) && el.clientHeight > 80 && el.scrollHeight > el.clientHeight + 4 && !el.matches("textarea"));
  return window.layoutBoxes.length;
}

/** Runs in the page: scrolls a marked box to its `step`-th screen; at the end, puts it back and gives false. */
function scrollBox([index, step]) {
  const box = window.layoutBoxes[index];
  const screen = Math.max(40, box.clientHeight - 60);
  if (!box.isConnected || (step - 1) * screen >= box.scrollHeight - box.clientHeight) {
    box.scrollTop = 0;
    return false;
  }
  box.scrollTop = step * screen;
  return true;
}

/**
 * Runs in the page: what of the projector's stage is drawn wrong, as short
 * strings. Every text is measured as drawn (the line boxes of its own text,
 * not its children's), in stage pixels: past the stage; cut off by a box
 * that clips it (unless that box ends it on purpose, with an ellipsis or a
 * line clamp); or past the sides of its own box, or an answer's text past
 * its tile, where another part or the tile's edge covers it.
 */
function inspectStage() {
  const found = [];
  const stage = document.querySelector(".stage");
  if (!stage) return found;
  const sr = stage.getBoundingClientRect();
  const k = sr.width / 1920 || 1;
  const px = (v) => Math.round(v / k);
  const at = (r) => `${px(r.left - sr.left)},${px(r.top - sr.top)}-${px(r.right - sr.left)},${px(r.bottom - sr.top)}`;
  const tolerance = 2 * k;
  const outside = (r, box, slack = tolerance) => r.left < box.left - slack || r.top < box.top - slack || r.right > box.right + slack || r.bottom > box.bottom + slack;
  // A box that ends its text on purpose: an ellipsis, or a line clamp.
  const endsOnPurpose = (box) => {
    const style = getComputedStyle(box);
    return style.textOverflow === "ellipsis" || (style.webkitLineClamp && style.webkitLineClamp !== "none");
  };
  for (const e of stage.querySelectorAll("*")) {
    if (e.closest("svg")) continue;
    const own = [...e.childNodes].filter((n) => n.nodeType === 3 && n.textContent.trim());
    if (own.length === 0) continue;
    const style = getComputedStyle(e);
    if (style.visibility === "hidden" || style.display === "none" || e.closest("[hidden], [aria-hidden=true]")) continue;
    const rects = own.map((n) => {
      const range = document.createRange();
      range.selectNodeContents(n);
      return range.getBoundingClientRect();
    });
    const tr = {
      left: Math.min(...rects.map((r) => r.left)),
      top: Math.min(...rects.map((r) => r.top)),
      right: Math.max(...rects.map((r) => r.right)),
      bottom: Math.max(...rects.map((r) => r.bottom)),
    };
    if (tr.right - tr.left < 1 || tr.bottom - tr.top < 1) continue;
    const text = e.textContent.trim().replace(/\s+/g, " ").slice(0, 30);
    const cls = typeof e.className === "string" && e.className.trim() ? `.${e.className.trim().split(/\s+/).join(".")}` : "";
    const what = `${e.tagName.toLowerCase()}${cls} "${text}"`;
    // What the boxes that clip it let show of it.
    let shown = { ...tr };
    let cut = null;
    let onPurpose = false;
    for (let a = e; a && a !== stage; a = a.parentElement) {
      const as = getComputedStyle(a);
      if (as.overflowX === "visible" && as.overflowY === "visible") continue;
      const ar = a.getBoundingClientRect();
      if (outside(tr, ar)) {
        if (endsOnPurpose(a)) onPurpose = true;
        else cut ??= a;
      }
      shown = { left: Math.max(shown.left, ar.left), top: Math.max(shown.top, ar.top), right: Math.min(shown.right, ar.right), bottom: Math.min(shown.bottom, ar.bottom) };
    }
    if (outside(shown, sr)) {
      found.push(`stage: ${what} reaches past the stage (${at(shown)})`);
      continue;
    }
    if (cut && !onPurpose) {
      found.push(`stage: ${what} is cut off by ${cut.tagName.toLowerCase()}.${[...cut.classList].join(".")} (${at(tr)})`);
      continue;
    }
    if (onPurpose) continue;
    // Its own box at the sides; an answer's text in its tile, also at the top and bottom (by more than its letters' overhang).
    const tile = e.closest(".answer");
    const box = (tile ?? e).getBoundingClientRect();
    const overhang = tile ? 0.15 * parseFloat(style.fontSize) * k : Infinity;
    if (tr.left < box.left - tolerance || tr.right > box.right + tolerance || tr.top < box.top - overhang || tr.bottom > box.bottom + overhang) {
      found.push(`stage: ${what} spills out of its ${tile ? "tile" : "box"} (${at(tr)} in ${at(box)})`);
    }
  }
  // A ranking (end of round, final) whose leaderboard leaves its heading no room at any size: the heading shrinks to its floor.
  for (const slide of stage.querySelectorAll(".center-slide")) {
    if (!slide.querySelector(".leaderboard")) continue;
    const fit = parseFloat(slide.style.getPropertyValue("--fit") || "1");
    if (fit <= 0.3) found.push(`stage: the ranking's heading is drawn at its floor (--fit ${fit}): the leaderboard leaves it no room`);
  }
  // The bars placed over the question screen's foot cover no answer.
  for (const bar of stage.querySelectorAll(".buzz-bar, .joker-strip")) {
    const br = bar.getBoundingClientRect();
    for (const answer of stage.querySelectorAll(".answer")) {
      const ar = answer.getBoundingClientRect();
      if (ar.bottom > br.top + tolerance && ar.top < br.bottom && ar.right > br.left && ar.left < br.right) {
        found.push(`stage: .${[...answer.classList].join(".")} lies under .${[...bar.classList].join(".")} (${at(ar)} under ${at(br)})`);
      }
    }
  }
  // A screen drawn over the slide (the leaderboard) has its background in the bars beside a stage of another shape too.
  const bleed = document.querySelector(".stage-bleed");
  if (stage.querySelector(".overlay") && bleed && getComputedStyle(bleed).visibility !== "hidden") {
    const point = sr.top > 4 ? [innerWidth / 2, sr.top / 2] : sr.left > 4 ? [sr.left / 2, innerHeight / 2] : null;
    const there = point && document.elementFromPoint(...point);
    if (there && !there.closest(".stage-bleed-overlay")) found.push(`stage: beside the stage, ${there.tagName.toLowerCase()}.${[...there.classList].join(".") || there.parentElement?.className} shows around the leaderboard drawn over the slide`);
  }
  // The welcome and registration screens' bars hold their own: nothing of the body (the hint, a row of buzzers) runs under them.
  for (const bar of stage.querySelectorAll(".welcome > .welcome-header, .welcome > .welcome-footer")) {
    const br = bar.getBoundingClientRect();
    for (const part of bar.parentElement.querySelectorAll(".welcome-body > *, .register-grid > *")) {
      const pr = part.getBoundingClientRect();
      if (pr.height > 0 && pr.bottom > br.top + tolerance && pr.top < br.bottom - tolerance) {
        found.push(`stage: ${part.tagName.toLowerCase()}${part.className ? `.${[...part.classList].join(".")}` : ""} "${part.textContent.trim().slice(0, 20)}" lies under .${[...bar.classList].join(".")} (${at(pr)} under ${at(br)})`);
      }
    }
  }
  return [...new Set(found)];
}

const browser = await (engine === "webkit" ? launchWebKit() : launchChromium());

/** Waits until `selector` is in the page. */
async function waitFor(page, selector) {
  for (let waited = 0; !(await page.evaluate((s) => document.querySelector(s) !== null, selector)); waited += 100) {
    if (waited >= 15000) throw new Error(`${selector} did not appear`);
    await page.waitForTimeout(100);
  }
}

/** Clicks the first `selector` whose text has one of `texts` in it (any, without `texts`). */
async function click(page, selector, texts = [""]) {
  await waitFor(page, selector);
  const clicked = await page.evaluate(
    ([s, words]) => {
      const el = [...document.querySelectorAll(s)].find((e) => words.some((w) => e.textContent.includes(w)));
      el?.click();
      return el !== undefined;
    },
    [selector, texts],
  );
  if (!clicked) throw new Error(`no ${selector} says ${texts.join(" or ")}`);
}

/** Opens the quiz editor from the Director's start; it first asks what to work on: the preview's quiz, left open. */
async function openEditor(page) {
  await click(page, ".command-panel .command", ["Editor kvízů", "Quiz editor"]);
  await click(page, ".quiz-start-dialog .continue");
  await waitFor(page, ".ribbon-tabs");
}

async function check(label, url, size, lang, steps = async () => {}, stage = false) {
  label = `${label} ${lang}`;
  const page = await browser.newPage({ viewport: { width: size.width, height: size.height }, deviceScaleFactor: size.scale });
  // The UI's language is a preference (`i18n.ts`), read before the first render.
  await page.addInitScript((value) => localStorage.setItem("quiz-show.lang", value), lang);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(`${base}${url}`);
  await waitFor(page, "#root > *");
  await page.waitForTimeout(400);
  await steps(page);
  const visit = async (what) => {
    await page.waitForTimeout(250);
    const where = `${label} ${what} @${size.width}x${size.height}${size.scale === 1 ? "" : `x${size.scale}`}`;
    const look = async (scrolled) => {
      for (const p of await page.evaluate(inspect, BARS)) problems.push(`${where}${scrolled}: ${p}`);
      if (shots) await page.screenshot({ path: join(shots, `${(where + scrolled).replace(/[^\p{L}\d@.-]+/gu, "_")}.png`) });
    };
    await look("");
    if (stage) {
      for (const p of await page.evaluate(inspectStage)) problems.push(`${where}: ${p}`);
      return;
    }
    const boxes = await page.evaluate(scrollBoxes);
    for (let box = 0; box < boxes; box++) {
      for (let step = 1; await page.evaluate(scrollBox, [box, step]); step++) {
        await page.waitForTimeout(80);
        await look(` box ${box + 1} scrolled ${step}x`);
      }
    }
  };
  return { page, visit, errors, close: () => page.close() };
}

async function eachTab(page, selector, visit) {
  const labels = await page.evaluate((s) => [...document.querySelectorAll(s)].map((tab, i) => (tab.textContent || tab.title || `#${i}`).trim()), selector);
  for (const [i, label] of labels.entries()) {
    await page.evaluate(([s, n]) => document.querySelectorAll(s)[n].click(), [selector, i]);
    await visit(`tab "${label}"`);
  }
}

for (const size of SIZES) {
  for (const lang of LANGS) {
    if (!only || only === "director") {
      for (const scene of ["none", "lobby", "running", "crowded", "longCrowdRunning", "longCrowdQueue"]) {
        for (const dark of [false, true]) {
          const { page, visit, errors, close } = await check(`director scene=${scene}${dark ? " dark" : ""}`, `/preview.html?window=director&scene=${scene}`, size, lang);
          if (dark) await page.evaluate(() => document.querySelector(".director")?.classList.add("dark"));
          await eachTab(page, ".director > .workspace > .tabs [role=tab]", visit);
          for (const e of errors) problems.push(`director scene=${scene}: page error: ${e}`);
          await close();
        }
      }
    }
    if (!only || only === "editor") {
      const { page, visit, errors, close } = await check("editor", "/preview.html?window=director&scene=none", size, lang, openEditor);
      await eachTab(page, ".ribbon-tabs [role=tab]", visit);
      await eachTab(page, ".props-pages [role=tab]", visit);
      // File: each page of the backstage (quiz settings, AI assistants, ...).
      await click(page, ".ribbon-tab.file");
      await eachTab(page, ".backstage-menu [data-page]", (what) => visit(`file ${what}`));
      for (const e of errors) problems.push(`editor: page error: ${e}`);
      await close();
      // A quiz file deep in a synced folder: its long path must leave the status bar one line.
      const long = await check("editor path=long", "/preview.html?window=director&scene=none&path=long&draft=unsaved", size, lang, openEditor);
      await long.visit("status bar");
      for (const e of long.errors) problems.push(`editor path=long: page error: ${e}`);
      await long.close();
    }
    if ((!only || only === "host") && lang === LANGS[0]) {
      for (const scene of scenes) {
        const { visit, errors, close } = await check(`host scene=${scene}`, `/preview.html?window=host&scene=${scene}`, size, lang, undefined, true);
        await visit("");
        for (const e of errors) problems.push(`host scene=${scene}: page error: ${e}`);
        await close();
      }
    }
  }
}
await browser.close();

for (const p of problems) console.log(p);
console.log(problems.length ? `\n${problems.length} layout problem(s).` : "No layout problems found.");
process.exit(problems.length ? 1 : 0);
