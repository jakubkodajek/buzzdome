import { describe, expect, it } from "vitest";
import { translator } from "../i18n";
import type { Slide } from "../types";
import { addObject, NEW_TEXT_BOX } from "./layout-edits";
import { canReset, commonRows, copiedValue, pasteAction, resetValue, type PropertyRow } from "./property-rows";
import { newSlide, setTimer } from "./slides";
import { styleProperties } from "./style-properties";

const t = translator("en");

describe("a question's clock design", () => {
  it("is chosen from every design through its row, the default stored as none", () => {
    let slide: Slide = newSlide("question", "q");
    const choice = () => {
      const value = styleProperties(t, { slide, update: (change) => (slide = change(slide)) }).timer.value;
      if (value?.kind !== "choice") throw new Error("the clock design is a choice");
      return value;
    };
    expect(choice()).toMatchObject({ value: "ring", initial: "ring", options: ["ring", "bar", "digital", "hourglass", "stopwatch"] });
    choice().set("digital");
    expect(slide.style).toEqual({ timer: "digital" });
    expect(choice().value).toBe("digital");
    choice().set("ring");
    expect(slide.style).toBeUndefined();
    expect(styleProperties(t, { slide: setTimer(slide, "bar"), update: () => {} }).timer.value?.value).toBe("bar");
  });
});

describe("a heading's level and size on several slides", () => {
  it("are set for each slide's text at its own size, so each is drawn as the panel says", () => {
    let slides: Slide[] = [newSlide("billboard", "b"), newSlide("question", "q")];
    const rows = () => styleProperties(t, { slide: slides[0], update: (change) => (slides = slides.map(change)) }).look("headline");
    const level = rows().find((row) => row.id === "headline.level")?.value;
    if (level?.kind !== "choice") throw new Error("the level is a choice");
    level.set("h2");
    // 160 % of a slide's 48 px text: 77 px, a 110 px title at 70 %, a 66 px question at 116 %.
    expect(slides.map((s) => s.style?.headline?.size)).toEqual([70, 116]);
    expect(slides.map((s) => styleProperties(t, { slide: s, update: () => {} }).look("headline").find((row) => row.id === "headline.level")?.value?.value)).toEqual(["h2", "h2"]);
  });

  it("offer normal text only where it differs from the theme's look", () => {
    const options = (slide: Slide, part: "headline" | "text") => {
      const value = styleProperties(t, { slide, update: () => {} }).look(part).find((row) => row.id === `${part}.level`)?.value;
      return value?.kind === "choice" ? value.options : [];
    };
    expect(options(newSlide("billboard", "b"), "text")).not.toContain("normal");
    expect(options(newSlide("question", "q"), "headline")).toContain("normal");
  });
});

describe("a text's font row", () => {
  const rowOf = (rows: PropertyRow[], id: string) => {
    const row = rows.find((r) => r.id === id);
    if (!row) throw new Error(`no row ${id}`);
    return row;
  };
  const setLevel = (slide: Slide, level: string): Slide => {
    let changed = slide;
    const value = rowOf(styleProperties(t, { slide, update: (change) => (changed = change(changed)) }).look("headline"), "headline.level").value;
    if (value?.kind !== "choice") throw new Error("the level is a choice");
    value.set(level);
    return changed;
  };

  it("is pasted on another text at the size and weight it is drawn at", () => {
    const title = setLevel(newSlide("billboard", "b"), "h1");
    // Heading 1 on a title: 200 % of the normal text, stored as 87 % of a title's size, bold as the theme draws a title.
    expect(title.style?.headline).toEqual({ size: 87, bold: undefined });
    const copied = copiedValue(rowOf(styleProperties(t, { slide: title, update: () => {} }).look("headline"), "headline.font"));
    let boxed = addObject(newSlide("billboard", "c"), { kind: "text", text: "Kolo 1" }, NEW_TEXT_BOX, {})!.slide;
    const item = (boxed.layout?.length ?? 0) - 1;
    const boxFont = () => rowOf(styleProperties(t, { slide: boxed, update: (change) => (boxed = change(boxed)) }).boxLook(item), `item${item}.font`);
    pasteAction(boxFont(), copied!)?.();
    const box = boxed.layout?.[item];
    expect(box?.kind === "text" ? box.style : null).toMatchObject({ size: 200, bold: true });
    expect(boxFont().value?.value).toMatchObject({ size: 200, bold: true });
  });

  it("is mixed on several slides where their texts are drawn differently, not where they are drawn alike", () => {
    const rows = (slides: Slide[]) => slides.map((slide) => styleProperties(t, { slide, update: () => {} }).look("headline"));
    const both = [newSlide("billboard", "b"), newSlide("question", "q")];
    // Both at Heading 2: 160 % on each, stored as 70 % of a title's size and 116 % of a question's.
    const h2 = both.map((slide) => setLevel(slide, "h2"));
    expect(h2.map((slide) => slide.style?.headline?.size)).toEqual([70, 116]);
    expect(commonRows(rows(h2)).mixed.has("headline.font")).toBe(false);
    // Both stored at 70 %: 160 % on the title, 96 % on the question.
    const stored = h2.map((slide) => ({ ...slide, style: { headline: { size: 70, bold: true } } }) as Slide);
    expect(commonRows(rows(stored)).mixed.has("headline.font")).toBe(true);
  });

  it("compares and pastes a text at its theme's size by the size it is drawn at", () => {
    const rows = (slides: Slide[]) => slides.map((slide) => styleProperties(t, { slide, update: () => {} }).look("headline"));
    const font = (slide: Slide) => rowOf(styleProperties(t, { slide, update: () => {} }).look("headline"), "headline.font");
    // At the theme's size: a 110 px title is drawn at 230 % of the normal text, a 66 px question at 138 %.
    const [title, question] = [newSlide("billboard", "b"), newSlide("question", "q")];
    expect([font(title).value?.value, font(question).value?.value]).toMatchObject([{ size: 230, bold: true }, { size: 138, bold: true }]);
    expect(commonRows(rows([title, question])).mixed.has("headline.font")).toBe(true);
    // A title stored at 60 % of its size is drawn at 138 %, as the question at its theme's size.
    const smaller = { ...title, style: { headline: { size: 60 } } } as Slide;
    expect(commonRows(rows([smaller, question])).mixed.has("headline.font")).toBe(false);
    // Pasted on a text box: drawn as large and as bold as where it was copied, a title as large as a text box is drawn.
    for (const [from, size] of [[question, 138], [title, 200]] as const) {
      let boxed = addObject(newSlide("billboard", "c"), { kind: "text", text: "Kolo 1" }, NEW_TEXT_BOX, {})!.slide;
      const item = (boxed.layout?.length ?? 0) - 1;
      const boxFont = () => rowOf(styleProperties(t, { slide: boxed, update: (change) => (boxed = change(boxed)) }).boxLook(item), `item${item}.font`);
      pasteAction(boxFont(), copiedValue(font(from))!)?.();
      const box = boxed.layout?.[item];
      expect(box?.kind === "text" ? box.style : null).toMatchObject({ size, bold: true });
    }
    // Pasted on a text of the same kind at its theme's size, nothing of its own is stored.
    let other = newSlide("question", "r");
    const otherFont = rowOf(styleProperties(t, { slide: other, update: (change) => (other = change(other)) }).look("headline"), "headline.font");
    pasteAction(otherFont, copiedValue(font(question))!)?.();
    expect(other.style?.headline ?? {}).toEqual({ font: undefined, size: undefined, bold: undefined, italic: undefined, underline: undefined });
  });

  it("goes back to the theme's look of each text on Reset of several slides", () => {
    let slides: Slide[] = [newSlide("billboard", "b"), newSlide("question", "q")].map((slide) => ({ ...slide, style: { headline: { size: 150, italic: true } } }) as Slide);
    const font = rowOf(styleProperties(t, { slide: slides[0], update: (change) => (slides = slides.map(change)) }).look("headline"), "headline.font");
    resetValue(font);
    expect(slides.map((slide) => slide.style?.headline ?? {})).toEqual([0, 1].map(() => ({ font: undefined, size: undefined, bold: undefined, italic: undefined, underline: undefined })));
  });

  it("goes back to the theme's look on Reset, on every kind of text", () => {
    for (const slide of [newSlide("billboard", "b"), newSlide("question", "q"), newSlide("explanation", "e"), newSlide("endOfRound", "r")]) {
      for (const part of ["headline", "text", "answers"] as const) {
        let changed: Slide = slide;
        const font = () => rowOf(styleProperties(t, { slide: changed, update: (change) => (changed = change(changed)) }).look(part), `${part}.font`);
        expect(canReset(font())).toBe(false);
        changed = { ...changed, style: { [part]: { size: 150, bold: false, italic: true } } } as Slide;
        expect(canReset(font())).toBe(true);
        resetValue(font());
        expect(changed.style?.[part] ?? {}).toEqual({ font: undefined, size: undefined, bold: undefined, italic: undefined, underline: undefined });
        expect(canReset(font())).toBe(false);
      }
    }
  });
});
