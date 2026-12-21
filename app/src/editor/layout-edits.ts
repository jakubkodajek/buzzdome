// Changes to a slide's free layout (quiz-core layout.rs), pure so they are
// tested without a screen: placing a part or an object, adding pictures
// and text boxes, bringing one to the front, and going back to the
// slide's own layout.

import { MAX_LAYOUT_ITEMS, STAGE_HEIGHT, STAGE_WIDTH } from "../bindings/Constants";
import { answersClearOf, clampFrame, clearOfBand, frameOf, layoutItem, partElement, partsOf, placedObjects, takesLayout } from "../host/layout";
import type { Frame, LayoutItem, Slide, SlidePart, TextStyle } from "../types";
import { answerIndex, itemIndex, partOfElement, type ElementId } from "./elements";

/** An object a free layout places: a part of the slide, or one of the layout's own by its place in it. */
export type LayoutTarget = { part: SlidePart } | { item: number };

/** Where the parts of a slide are drawn now, as measured on the canvas; a part not measured takes its default frame. */
export type DrawnParts = Partial<Record<SlidePart, Frame>>;

/** The object the selected element is moved as on the canvas; null for one that cannot be (the slide, its sound, a ranking's title). */
export function targetOf(slide: Slide, element: ElementId): LayoutTarget | null {
  if (!takesLayout(slide.type)) return null;
  const item = itemIndex(element);
  if (item !== null) return slide.layout?.[item] && slide.layout[item].kind !== "part" ? { item } : null;
  const part = partOfElement(element);
  return part !== null && partsOf(slide.type).some((p) => p.part === part) ? { part } : null;
}

/**
 * The frame an object is drawn in now: in the slide's free layout (a
 * question's answers clear of `band`, as they are drawn), else as `drawn`
 * measured it (its default frame when not).
 */
export function frameOfTarget(slide: Slide, target: LayoutTarget, drawn: DrawnParts = {}, band: Frame | null = null): Frame | null {
  const laidOut = placedObjects(slide);
  const placed = laidOut && answersClearOf(laidOut, band);
  if (placed === null) return "part" in target ? (drawn[target.part] ?? partsOf(slide.type).find((p) => p.part === target.part)?.frame ?? null) : null;
  const found = placed.find((object) => ("part" in target ? object.kind === "part" && object.part === target.part : object.item === target.item));
  return found ? found.frame : null;
}

/**
 * The slide's free layout, made from where its parts are drawn now when it
 * has none yet: each of its type's parts in its frame (`drawn`, else its
 * default), in the order the type draws them. A layout made so looks as
 * the slide did, so the first move of a part moves only that part.
 */
export function freeLayout(slide: Slide, drawn: DrawnParts): LayoutItem[] {
  if (slide.layout) return slide.layout;
  return partsOf(slide.type).map(({ part, frame }) => layoutItem(drawn[part] ?? frame, { kind: "part", part }));
}

/** The slide with this free layout, or with none (drawn as its type lays it out). */
export function withLayout(slide: Slide, layout: LayoutItem[] | null): Slide {
  if (layout !== null) return { ...slide, layout };
  const own = { ...slide };
  delete own.layout;
  return own;
}

/**
 * Puts `target` in `frame` (kept on the stage, `clampFrame`; a question's
 * answers clear of `band`, so it stores where they are drawn). A slide
 * without a free layout gets one first (`freeLayout`); a part the layout
 * leaves out is added behind the rest, where it was drawn, while the
 * layout has room (`MAX_LAYOUT_ITEMS`).
 */
export function placeTarget(slide: Slide, target: LayoutTarget, frame: Frame, drawn: DrawnParts = {}, band: Frame | null = null): Slide {
  if (!takesLayout(slide.type)) return slide;
  const layout = [...freeLayout(slide, drawn)];
  const at = indexOf(layout, target);
  const clamped = clampFrame(frame);
  const placed = "part" in target && target.part === "answers" ? clearOfBand(clamped, band) : clamped;
  if (at === null) {
    if (!("part" in target) || layout.length >= MAX_LAYOUT_ITEMS) return slide;
    return withLayout(slide, [layoutItem(placed, { kind: "part", part: target.part }), ...layout]);
  }
  layout[at] = { ...layout[at], ...placed };
  return withLayout(slide, layout);
}

/** Whether the editor keeps all of `target` on the stage as it moves: the clock's bar, whose scores would be cut off (`keptOnStage`). */
export function wholeOnStage(target: LayoutTarget): boolean {
  return "part" in target && target.part === "timer";
}

/**
 * Whether `now` is still the slide `pressed` and its objects are where they
 * were (each object of its free layout, or none, in its place and frame):
 * an object dragged on the canvas is let go when not, as Escape does, so
 * its release moves nothing on another slide or another object that took
 * its place.
 */
export function sameLayout(pressed: Slide, now: Slide): boolean {
  // Where each object is and what it is, not its look or text: a field the press leaves may set those as the drag begins.
  const placed = (slide: Slide) => JSON.stringify(slide.layout?.map((item) => [item.kind, item.kind === "part" ? item.part : null, item.x, item.y, item.w, item.h]) ?? null);
  return pressed.id === now.id && placed(pressed) === placed(now);
}

/** The element a free layout marks the box of `element` with (`FreeSlide`): the answers' box for any answer (`partElement`). */
export function boxElementOf(slide: Slide, element: ElementId): string {
  return answerIndex(element) !== null ? partElement(slide, "answers") : element;
}

/** Where `target` is in `layout`: a part at its first place, an object of the layout's own at its place; null when it is not there. */
function indexOf(layout: LayoutItem[], target: LayoutTarget): number | null {
  if ("item" in target) return layout[target.item] && layout[target.item].kind !== "part" ? target.item : null;
  const at = layout.findIndex((item) => item.kind === "part" && item.part === target.part);
  return at >= 0 ? at : null;
}

/** Where an object of `target` is after `arrange` moved it to the front or the back. */
export type Arrange = "front" | "back";

/**
 * Draws `target` over every other object (`front`) or under them (`back`);
 * the very slide as it was when it is there already. Returns the slide and the
 * place the target is at now, so the selection follows an object of the
 * layout's own.
 */
export function arrangeTarget(slide: Slide, target: LayoutTarget, arrange: Arrange, drawn: DrawnParts = {}): { slide: Slide; item: number } | null {
  if (!takesLayout(slide.type)) return null;
  let layout = [...freeLayout(slide, drawn)];
  let at = indexOf(layout, target);
  const listed = at !== null;
  if (at === null) {
    // A part the layout leaves out is drawn behind the rest: list it there first, while there is room.
    if (!("part" in target) || layout.length >= MAX_LAYOUT_ITEMS) return null;
    const frame = frameOfTarget(slide, target, drawn);
    if (!frame) return null;
    layout = [layoutItem(frame, { kind: "part", part: target.part }), ...layout];
    at = 0;
  }
  const to = arrange === "front" ? layout.length - 1 : 0;
  // There already: the slide as it was (one laid out by its type stays so).
  if (at === to && listed) return { slide, item: at };
  const [moved] = layout.splice(at, 1);
  layout.splice(to, 0, moved);
  return { slide: withLayout(slide, layout), item: to };
}

/** Whether another object can be added to the slide's free layout (`MAX_LAYOUT_ITEMS`). */
export function roomForObject(slide: Slide): boolean {
  return takesLayout(slide.type) && (slide.layout?.length ?? partsOf(slide.type).length) < MAX_LAYOUT_ITEMS;
}

/** A new text box's frame: two lines of a slide's text high, in the middle of the stage (`clearSpot` finds it a free place). */
export const NEW_TEXT_BOX: Frame = { x: (STAGE_WIDTH - 800) / 2, y: (STAGE_HEIGHT - 140) / 2, w: 800, h: 140 };

/**
 * Adds a text box or a picture over the rest of the slide's free layout
 * (made first when the slide has none) and says its place, so it is
 * selected; null when the slide cannot take another.
 */
export function addObject(
  slide: Slide,
  object: { kind: "text"; text: string; style?: TextStyle } | { kind: "picture"; file: string },
  frame: Frame,
  drawn: DrawnParts,
): { slide: Slide; item: number } | null {
  if (!roomForObject(slide)) return null;
  const before = freeLayout(slide, drawn);
  const layout = [...before, layoutItem(freeSpot(before, frame), object)];
  return { slide: withLayout(slide, layout), item: layout.length - 1 };
}

/** How far each new object is set from one already at its place, so new objects do not hide one another. */
const NEW_OBJECT_STEP = 40;

/** `frame`, or set down and right by steps while an object of `layout` is at its place, as far as the stage goes. */
export function freeSpot(layout: readonly LayoutItem[], frame: Frame): Frame {
  const taken = (at: Frame) => layout.some((item) => item.x === at.x && item.y === at.y);
  let spot = frame;
  while (taken(spot)) {
    const next = { ...spot, x: spot.x + NEW_OBJECT_STEP, y: spot.y + NEW_OBJECT_STEP };
    if (next.x + next.w > STAGE_WIDTH || next.y + next.h > STAGE_HEIGHT) break;
    spot = next;
  }
  return spot;
}

/** How far apart, in stage pixels, the places `clearSpot` tries are, and how far from the stage's top and bottom they stay. */
const CLEAR_STEP = 20;
const CLEAR_MARGIN = 40;

/**
 * Where a new object of `frame` goes on the slide: the nearest place above
 * or below `frame` where it covers nothing the slide draws (its parts as
 * `drawn` measured them, its objects, and `band` at its foot), so it does
 * not lie over a heading and take the presses meant for it; `frame` when
 * no such place is free.
 */
export function clearSpot(slide: Slide, drawn: DrawnParts, frame: Frame, band: Frame | null = null): Frame {
  if (!takesLayout(slide.type)) return frame;
  const objects = placedObjects({ ...slide, layout: freeLayout(slide, drawn) } as Slide) ?? [];
  // A slide without a picture or video draws no media part.
  const taken = objects
    .filter((object) => !(object.kind === "part" && object.part === "media" && !slide.picture && !slide.video))
    .map((object) => object.frame);
  if (band) taken.push(band);
  const covers = (at: Frame) => taken.some((other) => at.x < other.x + other.w && other.x < at.x + at.w && at.y < other.y + other.h && other.y < at.y + at.h);
  const top = CLEAR_MARGIN;
  const bottom = STAGE_HEIGHT - CLEAR_MARGIN - frame.h;
  for (let step = 0; step * CLEAR_STEP <= STAGE_HEIGHT; step++) {
    for (const y of step === 0 ? [frame.y] : [frame.y + step * CLEAR_STEP, frame.y - step * CLEAR_STEP]) {
      if (y < top || y > bottom) continue;
      const at = { ...frame, y };
      if (!covers(at)) return at;
    }
  }
  return frame;
}

/**
 * The frame a picture of `width` by `height` pixels is added in: its own
 * shape, at most half the stage wide and two thirds of it high, in the
 * middle of the stage.
 */
export function pictureFrame(width: number, height: number): Frame {
  const scale = width > 0 && height > 0 ? Math.min(1, (STAGE_WIDTH / 2) / width, ((STAGE_HEIGHT * 2) / 3) / height) : 0;
  const w = scale > 0 ? width * scale : STAGE_WIDTH / 2;
  const h = scale > 0 ? height * scale : STAGE_HEIGHT / 2;
  return clampFrame({ x: (STAGE_WIDTH - w) / 2, y: (STAGE_HEIGHT - h) / 2, w, h });
}

/** Takes the layout's own object at `item` off the slide. */
export function removeObject(slide: Slide, item: number): Slide {
  if (!slide.layout?.[item] || slide.layout[item].kind === "part") return slide;
  return withLayout(slide, slide.layout.filter((_, i) => i !== item));
}

/** Shows the picture `file` in the picture at `item` of the slide's free layout, where it was. */
export function setLayoutPicture(slide: Slide, item: number, file: string): Slide {
  const picture = slide.layout?.[item];
  if (!slide.layout || picture?.kind !== "picture") return slide;
  return withLayout(slide, slide.layout.map((other, i) => (i === item ? { ...frameOf(picture), kind: "picture", file } : other)));
}

/** Changes the text box at `item` (its text, or its style over the theme's look of a slide's text). */
export function changeTextBox(slide: Slide, item: number, change: { text?: string; style?: Partial<TextStyle> }): Slide {
  const box = slide.layout?.[item];
  if (!slide.layout || box?.kind !== "text") return slide;
  const style = change.style ? { ...box.style, ...change.style } : box.style;
  const changed: LayoutItem = { ...frameOf(box), kind: "text", text: change.text ?? box.text, ...(style && Object.values(style).some((v) => v !== undefined) ? { style } : {}) };
  return withLayout(slide, slide.layout.map((other, i) => (i === item ? changed : other)));
}

/**
 * Where the layout's own object selected at `item` of `before` is in
 * `after`, a change of the slide's layout. Objects only reordered (brought
 * to the front or sent to the back, or that undone): at its new place. As
 * many objects as before: at its place while an object of its kind is
 * there (moved, resized, its text typed, that undone). Fewer or more: at
 * the place of an object just like it, else null, so the selection does not
 * pass to another object.
 */
export function followItem(before: readonly LayoutItem[], after: readonly LayoutItem[], item: number): number | null {
  const key = (object: LayoutItem) => JSON.stringify(object);
  const was = before[item];
  const now = after[item];
  if (!was) return now && now.kind !== "part" ? item : null;
  if (before.length === after.length) {
    const reordered = [...before].map(key).sort().join("\n") === [...after].map(key).sort().join("\n");
    if (reordered) {
      if (now && key(now) === key(was)) return item;
      const moved = after.findIndex((other) => key(other) === key(was));
      return moved >= 0 ? moved : null;
    }
    return now && now.kind === was.kind && now.kind !== "part" ? item : null;
  }
  const kept = after.findIndex((other) => key(other) === key(was));
  return kept >= 0 ? kept : null;
}
