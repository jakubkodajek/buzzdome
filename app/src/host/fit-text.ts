// Text that would not fit its box on the stage is drawn smaller, down to a
// floor: a long question or answer is never cut off by its tile or
// pushed off the stage. The projector, the editor's canvas and thumbnails
// draw slides with the same code, so the author sees what the room will.

import { createContext, useContext, useLayoutEffect, type RefObject } from "react";
import { MAX_TEXT_SIZE } from "../bindings/Constants";

/**
 * The smallest share of the theme's size a text is drawn at to fit. A
 * text the author made larger (its style's size, `--text-scale`) may
 * shrink below that size down to this share of the theme's; one made
 * smaller than this keeps its size (`drawnScale`).
 */
export const FIT_FLOOR = 0.6;

/** The smallest fit a screen is tried at: what takes a text at the largest size (`MAX_TEXT_SIZE`) to the floor. */
export const MIN_FIT = FIT_FLOOR / (MAX_TEXT_SIZE / 100);

/**
 * The share of the theme's size a text of `textScale` is drawn at with
 * `fit`: as slide.css computes a fitted text's size, never below the
 * floor, or the author's own size where that is smaller.
 */
export function drawnScale(textScale: number, fit: number): number {
  return Math.max(Math.min(textScale, FIT_FLOOR), textScale * fit);
}

/** How much smaller each try draws the text. */
const FIT_STEP = 0.05;

/**
 * The largest scale from 1 down in steps of `FIT_STEP` at which nothing
 * `overflows`; `floor` when even that does not fit.
 */
export function fitScale(overflows: (scale: number) => boolean, floor = FIT_FLOOR): number {
  for (let step = 0; ; step += 1) {
    const scale = Math.round((1 - step * FIT_STEP) * 100) / 100;
    if (scale <= floor || !overflows(scale)) return Math.max(scale, floor);
  }
}

/**
 * A part of a screen that fits by its own scale: `set` draws it at a
 * scale, `overflows` measures it as drawn. `breakWords` lets its words
 * that are too long for their box break (`fitScreen`) and says whether
 * there were any.
 */
export interface FitPart {
  set: (scale: number) => void;
  overflows: () => boolean;
  breakWords?: () => boolean;
}

/**
 * Fits a screen in steps, each part as large as it fits (`fitScale` down
 * to `floor`), and leaves each part at its scale: first the `boxes` alone
 * (answers in their tiles, each box of a screen that fits them apart),
 * with the rest of the screen at its size; then the `screen` for what
 * still does not fit; then the boxes again, in the room the screen gave
 * back. So a part that does not fit shrinks without shrinking one that
 * does. `overflows`: something still does not fit at the floor.
 */
export function fitInSteps(boxes: readonly FitPart[], screen: FitPart, floor = MIN_FIT): { boxes: number[]; screen: number; overflows: boolean } {
  const fit = (part: FitPart) => fitPart(part, floor);
  screen.set(1);
  boxes.forEach(fit);
  const screenScale = fit(screen);
  const boxScales = boxes.map(fit);
  return { boxes: boxScales, screen: screenScale, overflows: screen.overflows() || boxes.some((box) => box.overflows()) };
}

/** Draws `part` as large as it fits (`fitScale` down to `floor`) and says at what scale. */
function fitPart(part: FitPart, floor: number): number {
  const scale = fitScale((tried) => {
    part.set(tried);
    return part.overflows();
  }, floor);
  part.set(scale);
  return scale;
}

/**
 * Fits boxes each on its own (a free layout's frames, `FreeSlide`), each
 * as large as it fits down to `floor`, with their words kept whole
 * (`keepWhole`), so a box that would fit only by breaking a word is drawn
 * smaller first. A box that does not fit even at the floor because a word
 * is too long for it lets that word break (`breakWords`) and is fitted
 * again, as `fitScreen` does a screen's parts. Says each box's scale.
 */
export function fitApart(boxes: readonly FitPart[], keepWhole: (whole: boolean) => void, floor = MIN_FIT): number[] {
  keepWhole(true);
  const scales = boxes.map((box) => {
    const scale = fitPart(box, floor);
    return box.overflows() && (box.breakWords?.() ?? false) ? fitPart(box, floor) : scale;
  });
  keepWhole(false);
  return scales;
}

/**
 * Fits a screen (`fitInSteps`) with its words kept whole (`keepWhole`), so
 * a text that would fit only by breaking a word is drawn smaller first.
 * A part that does not fit even at the floor because a word is too long
 * for its box lets that word break (`breakWords`), and the screen is
 * fitted again: the word breaks at any size, so the part is drawn as large
 * as it fits with it broken, not at the floor for nothing. Then says
 * whether something still does not fit as the screen is drawn
 * (`drawnOverflows`), where a word too long for its box at the floor
 * breaks inside it rather than leaving it.
 */
export function fitScreen(boxes: readonly FitPart[], screen: FitPart, keepWhole: (whole: boolean) => void, drawnOverflows: () => boolean, floor = MIN_FIT): boolean {
  keepWhole(true);
  fitInSteps(boxes, screen, floor);
  const broken = [...boxes, screen].filter((part) => part.overflows()).map((part) => part.breakWords?.() ?? false);
  if (broken.some(Boolean)) fitInSteps(boxes, screen, floor);
  keepWhole(false);
  return drawnOverflows();
}

/**
 * Where a screen's fit is told what still does not fit at the floor: the
 * editor element of the box of a free layout (its `data-element`), "slide"
 * for a screen laid out by its type, null when all fits. The editor's
 * canvas warns the author (DesignArea.tsx). Not a quiz check: it needs the
 * layout only a drawn slide has, which quiz-core cannot measure.
 */
export const FitReport = createContext<((overflowing: string | null) => void) | null>(null);

/**
 * How far past its box, as a share of its font size, a box's bare text may
 * reach and still count as fitting: a font's letters reach past a tight
 * line box (an 80px title with a line height of 1.1 by 4 pixels in
 * Classic's font, by 20 in Sunset's), while a line that does not fit is a
 * whole line taller.
 */
const GLYPH_OVERHANG = 0.3;

/**
 * How far past its box at a side, as a share of its font size, a text may
 * reach and still count as fitting: an italic letter's overhang, not a
 * word that does not fit.
 */
const SIDE_OVERHANG = 0.1;

/** A box measured for `overflowsBox`; its sides only where they are measured. */
export interface FitBox {
  scrollHeight: number;
  clientHeight: number;
  fontSizePx: number;
  scrollWidth?: number;
  clientWidth?: number;
  paddingLeft?: number;
  paddingRight?: number;
}

/** Where a part laid out in a box starts and ends, in pixels from the top (and left) of the box's padding. */
export interface BoxPart {
  top: number;
  bottom: number;
  left?: number;
  right?: number;
}

/**
 * Whether a box's content does not fit it. A box whose content is laid
 * out in `parts` (an answer's text in its tile) overflows when one of them
 * reaches past its top or bottom, as their boxes hold whole lines, or past
 * its padding at a side; a box of bare text (a title) when its content is
 * taller than the box by more than its letters' overhang (`GLYPH_OVERHANG`)
 * or wider by more than `SIDE_OVERHANG`. While a screen is fitted its
 * words are kept whole (`useFitText`), so a word wider than its box
 * counts; what is told to `FitReport` is measured as drawn.
 */
export function overflowsBox(box: FitBox, parts: readonly BoxPart[] = []): boolean {
  if (widerThanBox(box, parts)) return true;
  if (parts.length > 0) return parts.some((part) => part.top < -1 || part.bottom > box.clientHeight + 1);
  return box.scrollHeight > box.clientHeight + Math.max(1, GLYPH_OVERHANG * box.fontSizePx);
}

/**
 * Whether a box's content reaches past it at a side by more than
 * `overhang` of its font size (`SIDE_OVERHANG`, `overflowsBox`), and at
 * least a pixel: with words kept whole, a word too long for the box.
 */
export function widerThanBox(box: FitBox, parts: readonly BoxPart[] = [], overhang = SIDE_OVERHANG): boolean {
  const side = Math.max(1, overhang * box.fontSizePx);
  const { clientWidth, paddingLeft = 0, paddingRight = 0 } = box;
  if (parts.length > 0) {
    return parts.some(
      (part) =>
        (part.left !== undefined && part.left < paddingLeft - side) ||
        (part.right !== undefined && clientWidth !== undefined && part.right > clientWidth - paddingRight + side),
    );
  }
  return box.scrollWidth !== undefined && clientWidth !== undefined && box.scrollWidth > clientWidth + side;
}

/** `element` measured for `overflowsBox`; parts placed over it do not count. */
function measured(element: Element): [FitBox, BoxPart[]] {
  const style = getComputedStyle(element);
  const parts = [...element.children]
    .filter((part): part is HTMLElement => part instanceof HTMLElement && part.offsetParent === element && getComputedStyle(part).position !== "absolute")
    .map((part) => ({
      top: part.offsetTop,
      bottom: part.offsetTop + part.offsetHeight,
      left: part.offsetLeft,
      right: part.offsetLeft + Math.max(part.offsetWidth, part.scrollWidth),
    }));
  const box = {
    scrollHeight: element.scrollHeight,
    clientHeight: element.clientHeight,
    fontSizePx: parseFloat(style.fontSize) || 0,
    scrollWidth: element.scrollWidth,
    clientWidth: element.clientWidth,
    paddingLeft: parseFloat(style.paddingLeft) || 0,
    paddingRight: parseFloat(style.paddingRight) || 0,
  };
  return [box, parts];
}

/** Whether `element`'s content reaches past it at a side by more than `overhang` (`widerThanBox`): with words kept whole, a word too long for it. */
export function tooWide(element: Element, overhang = SIDE_OVERHANG): boolean {
  return widerThanBox(...measured(element), overhang);
}

/** Whether `element`'s content does not fit its box (`overflowsBox`). */
function tallerThanBox(element: Element): boolean {
  return overflowsBox(...measured(element));
}

/**
 * Lets the words of `elements` that are too long for their box
 * (`widerThanBox`, by more than `overhang`) break while the screen is fitted (slide.css,
 * `[data-break-words]`); whether there were any.
 */
export function breakLongWords(elements: readonly Element[], overhang = SIDE_OVERHANG): boolean {
  const wide = elements.filter((element) => tooWide(element, overhang));
  for (const element of wide) element.setAttribute("data-break-words", "");
  return wide.length > 0;
}

/**
 * Whether a part of `screen` laid out in its flow ends below its padding.
 * Parts placed over it (the buzz bar, which slides in from below) and
 * transforms (a right answer drawn larger) do not count.
 */
function pastScreen(screen: HTMLElement): boolean {
  const bottom = screen.clientHeight - parseFloat(getComputedStyle(screen).paddingBottom);
  return [...screen.children].some(
    (part) => part instanceof HTMLElement && getComputedStyle(part).position !== "absolute" && part.offsetTop + part.offsetHeight > bottom + 1,
  );
}

/** A slide's picture or video as drawn, for `squeezedMedia`. */
export interface DrawnMedia {
  /** Its box's height now. */
  height: number;
  /** The least height the stage gives it (`--least-media`). */
  least: number;
  /** The file's own size; null while it is not known (not loaded). */
  natural: { width: number; height: number } | null;
  /** The width it may take, and the most height (its box's `max-height`). */
  room: number;
  maxHeight: number;
}

/**
 * Whether a slide's picture is drawn lower than it may be: lower than its
 * least height, or than its own height where that is less (at the width it
 * has room for; a smaller picture is never made larger).
 */
export function squeezedMedia({ height, least, natural, room, maxHeight }: DrawnMedia): boolean {
  if (!natural || natural.width <= 0 || natural.height <= 0) return false;
  const own = Math.min(natural.height * Math.min(1, room / natural.width), maxHeight);
  return height + 1 < Math.min(least, own);
}

/** `squeezedMedia` of a media box on the stage. */
function squeezed(box: HTMLElement): boolean {
  const style = getComputedStyle(box);
  const least = parseFloat(style.getPropertyValue("--least-media"));
  if (!(least > 0)) return false;
  const file = box.querySelector("img, video");
  const natural =
    file instanceof HTMLImageElement ? { width: file.naturalWidth, height: file.naturalHeight }
    : file instanceof HTMLVideoElement ? { width: file.videoWidth, height: file.videoHeight }
    : null;
  const parent = box.parentElement;
  const parentStyle = parent ? getComputedStyle(parent) : null;
  const room = parent && parentStyle ? parent.clientWidth - parseFloat(parentStyle.paddingLeft) - parseFloat(parentStyle.paddingRight) : box.clientWidth;
  const maxHeight = parseFloat(style.maxHeight);
  return squeezedMedia({ height: box.clientHeight, least, natural, room, maxHeight: Number.isFinite(maxHeight) ? maxHeight : Infinity });
}

/** Whether a box laid out with a least height (an answer's tile, `min-height`) has grown taller than that to hold its text. */
function grown(box: HTMLElement): boolean {
  const least = parseFloat(getComputedStyle(box).minHeight);
  return least > 0 && box.offsetHeight > least + 1;
}

/**
 * Whether a box keeps its least height while its text can still shrink
 * (slide.css `--fit-keep-height: 1`: a question's answers beside its
 * picture): until the floor, growing counts as not fitting even where the
 * screen would hold it.
 */
function keepsHeight(box: HTMLElement): boolean {
  return getComputedStyle(box).getPropertyValue("--fit-keep-height").trim() === "1";
}

/** What of a screen `useFitText` fits; each a selector. */
export interface FitTexts {
  /**
   * Boxes whose texts fit on their own (`--fit-box` on each, which
   * slide.css reads in place of `--fit`): together at one size, or each
   * on its own with `apart`. A box overflows when its content does not fit
   * it (`overflowsBox`), or when it grew past its least height and the
   * screen no longer holds it (`grown`), or keeps that height while its
   * text can shrink (`keepsHeight`).
   */
  boxes?: string;
  apart?: boolean;
  /** Texts drawn at the screen's `--fit`, each of which must hold its content (`overflowsBox`). */
  texts?: string;
  /**
   * A slide's picture or video, which keeps its least height
   * (`--least-media`, `squeezedMedia`) while the texts can shrink; at
   * their floor it may get smaller.
   */
  media?: string;
}

/**
 * Sets the scales a screen's texts are drawn at (slide.css multiplies
 * their sizes by them, never below the floor, `drawnScale`) so that the
 * screen holds its parts and each of `boxes` and `texts` its content, in
 * height and with every word whole in width; only at the floor may a word
 * break. The boxes fit first, then the rest of the screen (`fitInSteps`):
 * `--fit-box` on each box, `--fit` and `--fit-floor` on the screen.
 * Measured again when `content` changes and once a font has loaded; what
 * still does not fit at the floor is told to `FitReport`.
 */
export function useFitText(screen: RefObject<HTMLElement | null>, { boxes, apart = false, texts, media }: FitTexts, content: string) {
  const report = useContext(FitReport);
  useLayoutEffect(() => {
    const element = screen.current;
    if (!element) return;
    const all = (selector: string | undefined) => (selector ? [...element.querySelectorAll<HTMLElement>(selector)] : []);
    const fit = () => {
      element.style.setProperty("--fit-floor", String(FIT_FLOOR));
      const boxed = all(boxes);
      // Measured with their whole text, not as slide.css ended it after the last fit, and with their words whole.
      for (const box of boxed) box.removeAttribute("data-overflows");
      for (const text of [...boxed, ...all(texts)]) text.removeAttribute("data-break-words");
      const groups = apart ? boxed.map((box) => [box]) : boxed.length > 0 ? [boxed] : [];
      // As drawn: a box grown to hold its text fits while the screen holds it.
      const spills = (group: HTMLElement[]) => group.some(tallerThanBox) || (group.some(grown) && pastScreen(element));
      const parts = groups.map(
        (group): FitPart => ({
          set: (scale) => group.forEach((box) => box.style.setProperty("--fit-box", String(scale))),
          overflows: () => spills(group) || group.some((box) => keepsHeight(box) && grown(box)),
          breakWords: () => breakLongWords(group),
        }),
      );
      const fits = () => !pastScreen(element) && !all(texts).some(tallerThanBox);
      const whole: FitPart = {
        set: (scale) => element.style.setProperty("--fit", String(scale)),
        overflows: () => !fits() || all(media).some(squeezed),
        breakWords: () => breakLongWords(all(texts)),
      };
      const overflows = fitScreen(
        parts,
        whole,
        // Words kept whole: slide.css, `.fitting`.
        (keep) => element.classList.toggle("fitting", keep),
        // A picture made smaller at the floor is drawn as it fits; only text that does not is told.
        () => !fits() || groups.some(spills),
      );
      // A box that still does not fit at the floor: slide.css may end its text there (the welcome bars).
      for (const box of boxed) box.toggleAttribute("data-overflows", tallerThanBox(box));
      report?.(overflows ? "slide" : null);
    };
    fit();
    document.fonts?.addEventListener("loadingdone", fit);
    // A picture or video takes its size once it has loaded (load events do not bubble, so they are caught on the way down).
    const loaded = (event: Event) => {
      if (media && event.target instanceof Element && event.target.closest(media)) fit();
    };
    element.addEventListener("load", loaded, true);
    element.addEventListener("loadedmetadata", loaded, true);
    return () => {
      document.fonts?.removeEventListener("loadingdone", fit);
      element.removeEventListener("load", loaded, true);
      element.removeEventListener("loadedmetadata", loaded, true);
      report?.(null);
    };
  }, [screen, boxes, apart, texts, media, content, report]);
}
