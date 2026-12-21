import { describe, expect, it } from "vitest";
import { MAX_TEXT_SIZE } from "../bindings/Constants";
import { drawnScale, FIT_FLOOR, fitApart, fitInSteps, fitScale, fitScreen, MIN_FIT, overflowsBox, squeezedMedia, widerThanBox } from "./fit-text";

describe("fitScale", () => {
  it("keeps text that fits at its size", () => {
    expect(fitScale(() => false)).toBe(1);
  });

  it("draws text that does not fit as large as it fits", () => {
    expect(fitScale((scale) => scale > 0.8)).toBe(0.8);
    expect(fitScale((scale) => scale > 0.75)).toBe(0.75);
  });

  it("stops at the floor when nothing fits", () => {
    const tried: number[] = [];
    expect(
      fitScale((scale) => {
        tried.push(scale);
        return true;
      }),
    ).toBe(FIT_FLOOR);
    expect(Math.min(...tried)).toBeGreaterThan(FIT_FLOOR);
  });
});

describe("overflowsBox", () => {
  // A one-line title at 80px in a box of line-height 1.1: the theme fonts' glyphs reach a few pixels past the line box.
  it("does not count a single line's glyphs reaching past its line box", () => {
    expect(overflowsBox({ scrollHeight: 92, clientHeight: 88, fontSizePx: 80 })).toBe(false);
    expect(overflowsBox({ scrollHeight: 55, clientHeight: 53, fontSizePx: 48 })).toBe(false);
    // Fonts with taller letters reach further: Sunset's title by 20px at 80px.
    expect(overflowsBox({ scrollHeight: 108, clientHeight: 88, fontSizePx: 80 })).toBe(false);
    expect(overflowsBox({ scrollHeight: 88, clientHeight: 88, fontSizePx: 80 })).toBe(false);
  });

  it("counts a line that wrapped below the box", () => {
    expect(overflowsBox({ scrollHeight: 180, clientHeight: 88, fontSizePx: 80 })).toBe(true);
    expect(overflowsBox({ scrollHeight: 130, clientHeight: 88, fontSizePx: 80 })).toBe(true);
  });

  it("counts a part of the box reaching past its top or bottom, as a tile's text centred in it does", () => {
    const tile = { scrollHeight: 150, clientHeight: 140, fontSizePx: 52 };
    // Three lines of 62px centred in a 140px tile reach 23px past both its edges.
    expect(overflowsBox(tile, [{ top: -23, bottom: 163 }])).toBe(true);
    expect(overflowsBox(tile, [{ top: 8, bottom: 132 }])).toBe(false);
    expect(overflowsBox(tile, [{ top: -0.5, bottom: 140.5 }])).toBe(false);
  });

  it("counts a box whose content is wider than it, as one long word that does not wrap is", () => {
    // An 80-character word at 110px in a title 1640px wide.
    expect(overflowsBox({ scrollHeight: 121, clientHeight: 121, fontSizePx: 110, scrollWidth: 4700, clientWidth: 1640 })).toBe(true);
    // An italic letter's overhang is not a word that does not fit.
    expect(overflowsBox({ scrollHeight: 121, clientHeight: 121, fontSizePx: 110, scrollWidth: 1644, clientWidth: 1640 })).toBe(false);
    expect(overflowsBox({ scrollHeight: 121, clientHeight: 121, fontSizePx: 110, scrollWidth: 1640, clientWidth: 1640 })).toBe(false);
  });

  it("counts a part of the box reaching past its padding at either side, as an answer's long word does", () => {
    // A tile 868px wide with its text between 110px and 798px (its padding keeps the letter and the tick clear).
    const tile = { scrollHeight: 170, clientHeight: 170, fontSizePx: 52, clientWidth: 868, paddingLeft: 110, paddingRight: 70 };
    expect(overflowsBox(tile, [{ top: 50, bottom: 120, left: 110, right: 2380 }])).toBe(true);
    expect(overflowsBox(tile, [{ top: 50, bottom: 120, left: 110, right: 798 }])).toBe(false);
    expect(overflowsBox(tile, [{ top: 50, bottom: 120, left: 300, right: 600 }])).toBe(false);
    expect(overflowsBox(tile, [{ top: 50, bottom: 120, left: 40, right: 600 }])).toBe(true);
  });

  it("leaves a one-line title at its size", () => {
    // The title's box and content both grow with the scale; the glyphs overflow by about 4% of the font size.
    const title = (scale: number) => ({ scrollHeight: Math.ceil(92 * scale), clientHeight: Math.round(88 * scale), fontSizePx: 80 * scale });
    expect(fitScale((scale) => overflowsBox(title(scale)))).toBe(1);
  });
});

describe("widerThanBox", () => {
  it("counts a word wider than its box, not a box too tall", () => {
    expect(widerThanBox({ scrollHeight: 121, clientHeight: 121, fontSizePx: 110, scrollWidth: 4700, clientWidth: 1640 })).toBe(true);
    expect(widerThanBox({ scrollHeight: 400, clientHeight: 121, fontSizePx: 110, scrollWidth: 1640, clientWidth: 1640 })).toBe(false);
    const tile = { scrollHeight: 170, clientHeight: 170, fontSizePx: 52, clientWidth: 868, paddingLeft: 110, paddingRight: 70 };
    expect(widerThanBox(tile, [{ top: 50, bottom: 120, left: 110, right: 2380 }])).toBe(true);
    expect(widerThanBox(tile, [{ top: -40, bottom: 210, left: 110, right: 798 }])).toBe(false);
  });
});

describe("drawnScale", () => {
  // The floor is a share of the theme's size, not of the size the author chose (AD-36).
  it("lets a text the author made larger shrink below its chosen size, down to the floor of the theme's size", () => {
    expect(MIN_FIT).toBe(FIT_FLOOR / (MAX_TEXT_SIZE / 100));
    expect(drawnScale(2, 1)).toBe(2);
    expect(drawnScale(2, MIN_FIT)).toBeCloseTo(FIT_FLOOR);
    expect(drawnScale(2, 0.5)).toBe(1);
  });

  it("stops a text at the theme's size at the floor", () => {
    expect(drawnScale(1, 0.8)).toBe(0.8);
    expect(drawnScale(1, MIN_FIT)).toBe(FIT_FLOOR);
  });

  it("keeps a text the author made smaller than the floor at its size", () => {
    expect(drawnScale(0.5, 1)).toBe(0.5);
    expect(drawnScale(0.5, MIN_FIT)).toBe(0.5);
    expect(drawnScale(0.8, MIN_FIT)).toBe(FIT_FLOOR);
  });
});

describe("fitScale with a floor", () => {
  it("tries down to the floor it is given", () => {
    expect(fitScale(() => true, MIN_FIT)).toBe(MIN_FIT);
    expect(fitScale((scale) => scale > 0.45, MIN_FIT)).toBe(0.45);
  });
});

describe("fitInSteps", () => {
  /** A part of a screen whose fit is `scale` and that overflows while `overflows` says so. */
  const part = (overflows: (self: number) => boolean) => {
    const it = { scale: 1, set: (scale: number) => (it.scale = scale), overflows: () => overflows(it.scale) };
    return it;
  };

  it("shrinks answers that do not fit their tiles and leaves a question that fits", () => {
    const answers = part((scale) => scale > 0.5);
    const screen = part(() => false);
    expect(fitInSteps([answers], screen)).toEqual({ boxes: [0.5], screen: 1, overflows: false });
    expect([answers.scale, screen.scale]).toEqual([0.5, 1]);
  });

  it("shrinks a question that does not fit the screen and leaves answers that fit", () => {
    const answers = part(() => false);
    const screen = part((scale) => scale > 0.7);
    expect(fitInSteps([answers], screen)).toEqual({ boxes: [1], screen: 0.7, overflows: false });
  });

  it("gives the answers back the room the screen made", () => {
    // The answers' rows take room the question leaves: at the question's full size they fit only at 0.6, once it is smaller at 0.8.
    const screen = part((scale) => scale > 0.75);
    const answers = part((scale) => scale > (screen.scale < 1 ? 0.8 : 0.6));
    expect(fitInSteps([answers], screen)).toEqual({ boxes: [0.8], screen: 0.75, overflows: false });
  });

  it("fits boxes apart from each other", () => {
    const heading = part((scale) => scale > 0.9);
    const footer = part((scale) => scale > 0.65);
    expect(fitInSteps([heading, footer], part(() => false)).boxes).toEqual([0.9, 0.65]);
  });

  it("says when even the floor does not fit", () => {
    const answers = part(() => true);
    const screen = part(() => false);
    expect(fitInSteps([answers], screen)).toEqual({ boxes: [MIN_FIT], screen: 1, overflows: true });
    expect(fitInSteps([], part(() => true))).toEqual({ boxes: [], screen: MIN_FIT, overflows: true });
  });
});

describe("fitScreen", () => {
  /** Answers with one word too wide for its tile while words are kept whole, and too tall for it at a scale (`tooTall`) once it may break. */
  const answers = (tooTall: (scale: number) => boolean) => {
    const it = { scale: 1, whole: false, set: (scale: number) => (it.scale = scale), overflows: () => it.whole || tooTall(it.scale) };
    return it;
  };
  const screen = () => ({ set: () => {}, overflows: () => false });

  it("does not tell a word that breaks inside its tile at the floor as not fitting", () => {
    // AD-36: a 54-character URL answer is drawn on two lines inside its tile.
    const part = answers(() => false);
    const told = fitScreen([part], screen(), (whole) => (part.whole = whole), () => part.overflows());
    expect([told, part.scale, part.whole]).toEqual([false, MIN_FIT, false]);
  });

  it("tells a text that does not fit its box even with its words broken", () => {
    const part = answers(() => true);
    expect(fitScreen([part], screen(), (whole) => (part.whole = whole), () => part.overflows())).toBe(true);
  });

  it("draws a part whose word does not fit at any size as large as it fits with the word broken", () => {
    // AD-5: one URL answer among four no longer draws them all at the floor; it breaks, and the answers fit at 0.85.
    let broken = false;
    const part = {
      scale: 1,
      set: (scale: number) => (part.scale = scale),
      overflows: () => (whole && !broken) || part.scale > 0.85,
      breakWords: () => (broken = true),
    };
    let whole = false;
    expect(fitScreen([part], screen(), (keep) => (whole = keep), () => part.overflows())).toBe(false);
    expect([part.scale, broken]).toEqual([0.85, true]);
  });

  it("lets a question's long word break and draws it larger than the floor", () => {
    let broken = false;
    let whole = false;
    const question = { scale: 1, set: (scale: number) => (question.scale = scale), overflows: () => (whole && !broken) || question.scale > 0.7, breakWords: () => (broken = true) };
    expect(fitScreen([], question, (keep) => (whole = keep), () => question.overflows())).toBe(false);
    expect(question.scale).toBe(0.7);
  });

  it("keeps the floor where no word is too long, as a text too tall for the screen", () => {
    const question = { scale: 1, set: (scale: number) => (question.scale = scale), overflows: () => true, breakWords: () => false };
    expect(fitScreen([], question, () => {}, () => question.overflows())).toBe(true);
    expect(question.scale).toBe(MIN_FIT);
  });

  it("fits with words kept whole", () => {
    const part = answers(() => false);
    const seen: boolean[] = [];
    fitScreen([{ set: (scale) => part.set(scale), overflows: () => (seen.push(part.whole), part.overflows()) }], screen(), (whole) => (part.whole = whole), () => false);
    expect(seen.length).toBeGreaterThan(0);
    expect(seen.every(Boolean)).toBe(true);
  });
});

describe("squeezedMedia", () => {
  // A slide's picture keeps at least its least height (AD-35: 432px, 40 % of the stage) while the text can shrink.
  const least = 432;
  it("counts a picture drawn lower than its least height", () => {
    expect(squeezedMedia({ height: 189, least, natural: { width: 840, height: 560 }, room: 1640, maxHeight: 560 })).toBe(true);
    expect(squeezedMedia({ height: 432, least, natural: { width: 840, height: 560 }, room: 1640, maxHeight: 560 })).toBe(false);
    expect(squeezedMedia({ height: 560, least, natural: { width: 840, height: 560 }, room: 1640, maxHeight: 560 })).toBe(false);
  });

  it("does not ask a smaller picture to grow", () => {
    // 300x200 drawn at its size.
    expect(squeezedMedia({ height: 200, least, natural: { width: 300, height: 200 }, room: 1640, maxHeight: Infinity })).toBe(false);
    expect(squeezedMedia({ height: 150, least, natural: { width: 300, height: 200 }, room: 1640, maxHeight: Infinity })).toBe(true);
    // A wide picture as high as the stage's width lets it be: 3000x600 in 1640px is 328px high.
    expect(squeezedMedia({ height: 328, least, natural: { width: 3000, height: 600 }, room: 1640, maxHeight: Infinity })).toBe(false);
  });

  it("does not count a picture not loaded yet", () => {
    expect(squeezedMedia({ height: 0, least, natural: null, room: 1640, maxHeight: 560 })).toBe(false);
  });
});

describe("a free box's word as wide as its box", () => {
  it("counts a word past the box by more than a pixel where words are drawn unbroken, not by a letter's overhang elsewhere", () => {
    // A 48 px word 3 px wider than its 750 px box.
    const box = { scrollHeight: 52, clientHeight: 300, fontSizePx: 48, scrollWidth: 753, clientWidth: 750 };
    expect(widerThanBox(box)).toBe(false);
    expect(widerThanBox(box, [], 0)).toBe(true);
    expect(widerThanBox({ ...box, scrollWidth: 751 }, [], 0)).toBe(false);
  });
});

describe("fitApart", () => {
  /** A free layout's box whose word is wider than the box while words are kept whole until `wholeFrom`, and whose text is taller than it above `tallFrom`. */
  const box = (wholeFrom: number | null, tallFrom = 1, whole: { on: boolean }) => {
    const part = {
      scale: 1,
      broken: false,
      set: (scale: number) => (part.scale = scale),
      overflows: () => (whole.on && !part.broken && (wholeFrom === null || part.scale > wholeFrom)) || part.scale > tallFrom,
      breakWords: () => (part.broken = true),
    };
    return part;
  };

  it("draws a box with a long word smaller with the word whole, each box at its own scale", () => {
    const whole = { on: false };
    const word = box(0.75, 1, whole);
    const fits = box(null, 1, whole);
    fits.overflows = () => false;
    const told: boolean[] = [];
    expect(fitApart([word, fits], (keep) => told.push((whole.on = keep)))).toEqual([0.75, 1]);
    expect([word.scale, word.broken, fits.scale, told]).toEqual([0.75, false, 1, [true, false]]);
  });

  it("lets a word too long for its box at the floor break, and draws the box as large as it fits so", () => {
    const whole = { on: false };
    const word = box(null, 0.85, whole);
    expect(fitApart([word], (keep) => (whole.on = keep))).toEqual([0.85]);
    expect([word.scale, word.broken, whole.on]).toEqual([0.85, true, false]);
  });
});
