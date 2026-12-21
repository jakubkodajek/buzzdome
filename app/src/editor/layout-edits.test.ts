import { describe, expect, it } from "vitest";
import { MAX_LAYOUT_ITEMS } from "../bindings/Constants";
import { bandLimit, footBand, placedObjects } from "../host/layout";
import type { LayoutItem, QuestionSlide, Slide } from "../types";
import { hasElement, type ElementId } from "./elements";
import {
  addObject,
  arrangeTarget,
  boxElementOf,
  changeTextBox,
  clearSpot,
  followItem,
  freeSpot,
  frameOfTarget,
  NEW_TEXT_BOX,
  pictureFrame,
  placeTarget,
  removeObject,
  roomForObject,
  sameLayout,
  setLayoutPicture,
  targetOf,
  withLayout,
} from "./layout-edits";
import { convertSlide, newSlide, setEditedTexts, setPicture } from "./slides";

const question = setPicture(newSlide("question", "q"), "media/a.jpg") as QuestionSlide;
const billboard = newSlide("billboard", "b");
/** Where the canvas drew the question's parts. */
const drawn = { question: { x: 70, y: 190, w: 1780, h: 120 }, answers: { x: 110, y: 700, w: 1700, h: 320 } };

describe("a slide's free layout", () => {
  it("is made from where the parts are drawn as one moves, so the rest stays where it was", () => {
    const moved = placeTarget(question, { part: "media" }, { x: 1200, y: 300, w: 600, h: 400 }, drawn);
    const objects = placedObjects(moved) ?? [];
    expect(objects.map((o) => (o.kind === "part" ? o.part : o.kind))).toEqual(["timer", "question", "media", "answers"]);
    expect(frameOfTarget(moved, { part: "media" })).toEqual({ x: 1200, y: 300, w: 600, h: 400 });
    expect(frameOfTarget(moved, { part: "question" })).toEqual(drawn.question);
  });

  it("keeps a moved object on the stage", () => {
    const moved = placeTarget(question, { part: "media" }, { x: -5000, y: 9000, w: 600, h: 400 }, drawn);
    const frame = frameOfTarget(moved, { part: "media" });
    expect(frame).toEqual({ x: 24 - 600, y: 1080 - 24, w: 600, h: 400 });
  });

  it("takes a text box and a picture over the rest, each selected by its place", () => {
    const boxed = addObject(question, { kind: "text", text: "" }, NEW_TEXT_BOX, drawn);
    expect(boxed?.item).toBe(4);
    const pictured = addObject(boxed!.slide, { kind: "picture", file: "media/b.png" }, pictureFrame(1000, 500), drawn);
    expect(pictured?.item).toBe(5);
    expect(hasElement(pictured!.slide, "item-4")).toBe(true);
    expect(hasElement(pictured!.slide, "item-0")).toBe(false);
    expect(targetOf(pictured!.slide, "item-5")).toEqual({ item: 5 });
    expect(targetOf(pictured!.slide, "answer-2")).toEqual({ part: "answers" });
    expect(targetOf(pictured!.slide, "sound")).toBeNull();
  });

  it("gives a picture its own shape, at most half the stage wide", () => {
    expect(pictureFrame(1000, 500)).toEqual({ x: 480, y: 300, w: 960, h: 480 });
    expect(pictureFrame(200, 100)).toEqual({ x: 860, y: 490, w: 200, h: 100 });
  });

  it("has room for no more than its number of objects", () => {
    let slide: Slide = billboard;
    for (let i = 0; roomForObject(slide); i++) slide = addObject(slide, { kind: "text", text: `${i}` }, NEW_TEXT_BOX, {})!.slide;
    expect(slide.layout).toHaveLength(MAX_LAYOUT_ITEMS);
    expect(addObject(slide, { kind: "text", text: "" }, NEW_TEXT_BOX, {})).toBeNull();
    expect(roomForObject(newSlide("final", "f"))).toBe(false);
  });

  it("brings an object to the front and sends it to the back", () => {
    const { slide } = addObject(question, { kind: "text", text: "Tip" }, NEW_TEXT_BOX, drawn)!;
    const back = arrangeTarget(slide, { item: 4 }, "back", drawn);
    expect(back?.item).toBe(0);
    expect(back!.slide.layout?.[0]).toMatchObject({ kind: "text", text: "Tip" });
    const front = arrangeTarget(back!.slide, { part: "timer" }, "front", drawn);
    expect(front!.slide.layout?.[front!.slide.layout.length - 1]).toMatchObject({ kind: "part", part: "timer" });
    // There already: nothing changes, so no undo step is made.
    expect(arrangeTarget(front!.slide, { part: "timer" }, "front", drawn)!.slide).toBe(front!.slide);
    expect(arrangeTarget(question, { part: "answers" }, "front", drawn)!.slide).toBe(question);
  });

  it("changes, swaps and removes the objects of its own, and goes back to the type's layout", () => {
    const { slide } = addObject(question, { kind: "picture", file: "media/b.png" }, pictureFrame(0, 0), drawn)!;
    const swapped = setLayoutPicture(slide, 4, "media/c.png");
    expect(swapped.layout?.[4]).toMatchObject({ kind: "picture", file: "media/c.png" });
    expect(removeObject(swapped, 4).layout).toHaveLength(4);
    // A part is no object of the layout's own: it stays.
    expect(removeObject(swapped, 0)).toBe(swapped);
    expect(withLayout(swapped, null)).not.toHaveProperty("layout");
  });

  it("keeps a text box's look apart from its text, and an empty look not at all", () => {
    const { slide } = addObject(billboard, { kind: "text", text: "A" }, NEW_TEXT_BOX, {})!;
    const styled = changeTextBox(slide, 3, { style: { color: "#ff0000" } });
    expect(styled.layout?.[3]).toMatchObject({ text: "A", style: { color: "#ff0000" } });
    const plain = changeTextBox(styled, 3, { style: { color: undefined } });
    expect(plain.layout?.[3]).not.toHaveProperty("style");
    expect(changeTextBox(plain, 3, { text: "B" }).layout?.[3]).toMatchObject({ kind: "text", text: "B" });
  });

  it("takes text typed in the Edit dialog into its text boxes", () => {
    const { slide } = addObject(billboard, { kind: "text", text: "A" }, NEW_TEXT_BOX, {})!;
    const edited = changeTextBox(slide, 3, { text: "B" });
    expect(setEditedTexts(slide, slide, edited).layout?.[3]).toMatchObject({ text: "B" });
  });

  it("keeps its own objects and the parts for the same as the slide changes type, the new parts over them, and none on a ranking", () => {
    const { slide } = addObject(placeTarget(billboard, { part: "title" }, { x: 0, y: 0, w: 500, h: 100 }), { kind: "text", text: "A" }, NEW_TEXT_BOX, {})!;
    const asQuestion = convertSlide(slide, "question");
    // The title's frame is the question's; the billboard's text has none on a question; the clock and the answers come over the text box.
    expect(asQuestion.layout?.map((item) => (item.kind === "part" ? item.part : item.kind))).toEqual(["question", "media", "text", "timer", "answers"]);
    expect(frameOfTarget(asQuestion, { part: "question" })).toEqual({ x: 0, y: 0, w: 500, h: 100 });
    // And back: the question is the title again, where it was.
    expect(frameOfTarget(convertSlide(asQuestion, "billboard"), { part: "title" })).toEqual({ x: 0, y: 0, w: 500, h: 100 });
    expect(convertSlide(slide, "endOfRound")).not.toHaveProperty("layout");
  });
});

describe("a question's answers and the bar's band", () => {
  const fastest: QuestionSlide = { ...question, mode: "fastestFinger" };
  const band = footBand(fastest, false)!;

  it("are stored where they are drawn, clear of the band, and shown so", () => {
    const placed = placeTarget(fastest, { part: "answers" }, { x: 110, y: 800, w: 1700, h: 280 }, drawn, band);
    const frame = frameOfTarget(placed, { part: "answers" }, drawn, band)!;
    expect(frame.y + frame.h).toBe(bandLimit(band));
    expect(placed.layout?.find((item) => item.kind === "part" && item.part === "answers")).toMatchObject(frame);
    // Other objects may go into the band.
    const media = placeTarget(fastest, { part: "media" }, { x: 0, y: 900, w: 400, h: 180 }, drawn, band);
    expect(frameOfTarget(media, { part: "media" }, drawn, band)).toEqual({ x: 0, y: 900, w: 400, h: 180 });
  });

  it("are shown as drawn when a layout put them into the band", () => {
    const slide: Slide = { ...fastest, layout: [{ kind: "part", part: "answers", x: 110, y: 800, w: 1700, h: 280 }] };
    expect(frameOfTarget(slide, { part: "answers" }, {}, band)).toEqual({ x: 110, y: bandLimit(band) - 280, w: 1700, h: 280 });
  });
});

describe("a full layout", () => {
  it("takes no part it leaves out, moved or arranged", () => {
    const full: Slide = { ...question, layout: Array.from({ length: MAX_LAYOUT_ITEMS }, (_, i): LayoutItem => ({ kind: "text", text: `${i}`, x: 0, y: 0, w: 100, h: 100 })) };
    expect(placeTarget(full, { part: "answers" }, { x: 0, y: 0, w: 500, h: 300 })).toBe(full);
    expect(arrangeTarget(full, { part: "answers" }, "front")).toBeNull();
  });
});

describe("the selected object of a layout, as the layout changes", () => {
  const a: LayoutItem = { kind: "text", text: "a", x: 0, y: 0, w: 100, h: 100 };
  const b: LayoutItem = { kind: "picture", file: "media/b.png", x: 200, y: 0, w: 100, h: 100 };
  const c: LayoutItem = { kind: "text", text: "c", x: 400, y: 0, w: 100, h: 100 };

  it("stays when it is changed in place", () => {
    expect(followItem([a, b], [{ ...a, text: "ab", x: 50 }, b], 0)).toBe(0);
    expect(followItem([a, b], [a, b], 1)).toBe(1);
  });

  it("follows it to its new place", () => {
    expect(followItem([a, b, c], [b, c, a], 0)).toBe(2);
    expect(followItem([a, b, c], [c, a, b], 2)).toBe(0);
  });

  it("stays on a twin it is typed into, and on that undone", () => {
    const blank: LayoutItem = { ...a, text: "" };
    const typed: LayoutItem = { ...blank, text: "H" };
    expect(followItem([blank, blank], [blank, typed], 1)).toBe(1);
    expect(followItem([blank, typed], [blank, blank], 1)).toBe(1);
    // Typed until it is just like its neighbour.
    const hi: LayoutItem = { ...a, text: "Hi" };
    expect(followItem([b, hi, { ...hi, text: "H" }], [b, hi, hi], 2)).toBe(2);
    // Two copies of a picture, one moved.
    expect(followItem([b, b], [b, { ...b, x: 600 }], 1)).toBe(1);
  });

  it("goes when it is gone rather than passing to another", () => {
    expect(followItem([a, b, c], [a, c], 1)).toBeNull();
    expect(followItem([a, c], [a], 1)).toBeNull();
    // Another text box now at its place is not it.
    expect(followItem([a, c], [c], 0)).toBeNull();
  });
});

describe("an object dragged on the canvas while its slide changes", () => {
  const laidOut = placeTarget(question, { part: "media" }, { x: 1200, y: 300, w: 600, h: 400 }, drawn);
  const boxes = addObject(addObject(laidOut, { kind: "text", text: "A" }, NEW_TEXT_BOX, drawn)!.slide, { kind: "text", text: "B" }, NEW_TEXT_BOX, drawn)!.slide;

  it("is let go when its slide or the slide's layout is no longer the one pressed", () => {
    expect(sameLayout(boxes, boxes)).toBe(true);
    // Its text typed or changed by the AI: the objects are where they were.
    expect(sameLayout(boxes, { ...boxes, text: "Nové" } as Slide)).toBe(true);
    expect(sameLayout(question, { ...question, text: "Nové" })).toBe(true);
    // A text box's colour or text set in the panel as the press takes the focus from its field.
    const restyled = { ...boxes, layout: boxes.layout?.map((item) => (item.kind === "text" ? { ...item, text: "Jiný", style: { color: "#FF0000" } } : item)) } as Slide;
    expect(sameLayout(boxes, restyled)).toBe(true);
    // Two objects swapped in their order, or one of them moved.
    const swapped = { ...boxes, layout: boxes.layout && [...boxes.layout].reverse() } as Slide;
    expect(sameLayout(boxes, swapped)).toBe(false);
    expect(sameLayout(boxes, { ...boxes, layout: boxes.layout?.map((item, i) => (i === 4 ? { ...item, x: item.x + 10 } : item)) } as Slide)).toBe(false);
    // A text box deleted, another slide shown, the layout undone.
    expect(sameLayout(boxes, removeObject(boxes, 4))).toBe(false);
    expect(sameLayout(boxes, { ...boxes, id: "other" })).toBe(false);
    expect(sameLayout(laidOut, question)).toBe(false);
  });

  it("never places a part's frame for an object of the layout's own at its place", () => {
    const frame = { x: 10, y: 20, w: 300, h: 200 };
    // Item 0 of the layout is the clock's bar, a part.
    expect(placeTarget(boxes, { item: 0 }, frame)).toBe(boxes);
    expect(placeTarget(boxes, { item: 9 }, frame)).toBe(boxes);
    expect(frameOfTarget(placeTarget(boxes, { item: 5 }, frame), { item: 5 })).toEqual(frame);
  });
});

describe("the box a selected part is fitted in", () => {
  it("is the answers' box for any answer, the part itself else", () => {
    const freeQuestion = placeTarget(question, { part: "answers" }, drawn.answers, drawn);
    expect(["answer-0", "answer-2", "question", "item-3"].map((element) => boxElementOf(freeQuestion, element as ElementId))).toEqual(["answer-0", "answer-0", "question", "item-3"]);
  });
});

describe("a full layout changing type", () => {
  it("lists the new type's parts only while there is room, so it stays within the most a layout has", () => {
    const full: Slide = { ...billboard, layout: Array.from({ length: MAX_LAYOUT_ITEMS }, (_, i): LayoutItem => ({ kind: "text", text: `${i}`, x: 0, y: 0, w: 100, h: 100 })) };
    const asQuestion = convertSlide(full, "question");
    expect(asQuestion.layout).toHaveLength(MAX_LAYOUT_ITEMS);
    // The parts it does not list are drawn behind the rest, in their default frames.
    expect(placedObjects(asQuestion)?.filter((o) => o.kind === "part").map((o) => (o.kind === "part" ? o.part : ""))).toEqual(["timer", "question", "media", "answers"]);
  });
});

describe("a new object", () => {
  it("is set down and right of one already at its place, so it does not hide it", () => {
    const first = addObject(billboard, { kind: "text", text: "" }, NEW_TEXT_BOX, {})!;
    const second = addObject(first.slide, { kind: "text", text: "" }, NEW_TEXT_BOX, {})!;
    const [a, b] = [first.slide.layout![first.item], second.slide.layout![second.item]];
    expect([b.x - a.x, b.y - a.y]).toEqual([40, 40]);
    // As far as the stage goes.
    const corner = { x: 1900 - 200, y: 1060 - 100, w: 200, h: 100 };
    expect(freeSpot([{ kind: "text", text: "", ...corner }], corner)).toEqual(corner);
  });
});

describe("a new object's place", () => {
  /** Where the canvas drew a billboard's title and text: one over the other in the middle. */
  const titled = { title: { x: 560, y: 400, w: 800, h: 90 }, text: { x: 600, y: 510, w: 720, h: 70 } };

  it("is the nearest one where it covers nothing the slide draws, so it does not lie over the heading", () => {
    const spot = clearSpot(billboard, titled, NEW_TEXT_BOX);
    expect(spot).toEqual({ ...NEW_TEXT_BOX, y: 590 });
    const second = addObject(billboard, { kind: "text", text: "" }, spot, titled)!;
    // The next one goes clear of the first too: above the title, the nearer side.
    expect(clearSpot(second.slide, titled, NEW_TEXT_BOX).y).toBe(250);
  });

  it("leaves out a media part with no picture or video, and keeps clear of a question's foot band", () => {
    const plain: QuestionSlide = { ...(newSlide("question", "q") as QuestionSlide), mode: "fastestFinger" };
    const band = footBand(plain, false);
    expect(band).not.toBeNull();
    const spot = clearSpot(plain, drawn, { x: 0, y: 860, w: 400, h: 100 }, band);
    expect(spot.y + spot.h).toBeLessThanOrEqual(band!.y);
  });

  it("stays where it was asked for when no place is free", () => {
    const full = { x: 0, y: 0, w: 1920, h: 1000 };
    expect(clearSpot(billboard, { title: full }, NEW_TEXT_BOX)).toEqual(NEW_TEXT_BOX);
  });
});
