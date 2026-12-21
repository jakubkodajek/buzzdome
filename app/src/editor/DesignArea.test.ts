// @vitest-environment jsdom

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { STAGE_WIDTH } from "../bindings/Constants";
import { AppProvider } from "../app-context";
import { NO_CONTEXT } from "../quiz";
import type { Quiz, Slide } from "../types";
import { DesignArea } from "./DesignArea";
import type { ElementId } from "./elements";
import { addObject, NEW_TEXT_BOX, placeTarget, removeObject } from "./layout-edits";
import { newSlide } from "./slides";

vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: vi.fn(), message: vi.fn() }));
vi.mock("../api", () => ({ api: {} }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

beforeAll(() => {
  // jsdom lays nothing out: the stage is drawn at its own size, and nothing resizes.
  vi.spyOn(HTMLElement.prototype, "getClientRects").mockReturnValue([{}] as unknown as DOMRectList);
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    return this.classList.contains("stage") ? new DOMRect(0, 0, STAGE_WIDTH, 1080) : new DOMRect(0, 0, 0, 0);
  });
  Element.prototype.setPointerCapture ??= () => undefined;
  globalThis.ResizeObserver ??= class {
    observe() {}
    disconnect() {}
    unobserve() {}
  } as unknown as typeof ResizeObserver;
});

let root: Root;
beforeEach(() => {
  const box = document.createElement("div");
  document.body.append(box);
  root = createRoot(box);
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

/** A billboard with two text boxes of its own, the second one selected. */
function boxes(): { slide: Slide; item: number } {
  const one = addObject(newSlide("billboard", "b"), { kind: "text", text: "Kolo 1" }, NEW_TEXT_BOX, {})!.slide;
  const slide = addObject(one, { kind: "text", text: "Kolo 2" }, { ...NEW_TEXT_BOX, y: NEW_TEXT_BOX.y + 300 }, {})!.slide;
  return { slide, item: (slide.layout?.length ?? 0) - 1 };
}

function draw(slide: Slide, element: ElementId, onPlace: (change: (slide: Slide) => Slide) => void) {
  const quiz: Quiz = { schemaVersion: 1, title: "Quiz", theme: null, slides: [slide] };
  const area = createElement(DesignArea, {
    quiz,
    index: 0,
    slide,
    context: NO_CONTEXT,
    element,
    playingBackground: false,
    onSelect: () => undefined,
    onEdit: () => undefined,
    onMenu: () => undefined,
    onPlace,
  });
  act(() => root.render(createElement(AppProvider, { show: () => undefined, children: area })));
}

/** A pointer event of `type` at `x`, `y` on the screen, with the left button held while it is down. */
function pointer(on: Element, type: string, x: number, y: number) {
  act(() => void on.dispatchEvent(new MouseEvent(type, { bubbles: true, clientX: x, clientY: y, button: 0, buttons: type === "pointerup" ? 0 : 1 })));
}

/** Drags the selected object's east handle 100 px right, with `between` done while the button is held. */
function dragHandle(between: () => void) {
  const handle = document.querySelector('[data-handle="e"]');
  const area = document.querySelector(".design-area");
  if (!handle || !area) throw new Error("no handle drawn for the selected object");
  pointer(handle, "pointerdown", 500, 500);
  pointer(area, "pointermove", 600, 500);
  between();
  pointer(area, "pointerup", 600, 500);
}

describe("an object dragged on the canvas", () => {
  it("is placed where it was dragged when the button is let go", () => {
    const { slide, item } = boxes();
    const onPlace = vi.fn();
    draw(slide, `item-${item}`, onPlace);
    dragHandle(() => undefined);
    expect(onPlace).toHaveBeenCalledTimes(1);
    const placed: Slide = onPlace.mock.calls[0][0](slide);
    expect(placed.layout?.[item]).toMatchObject({ kind: "text", text: "Kolo 2", w: (slide.layout?.[item]?.w ?? 0) + 100 });
  });

  it("moves nothing when the object is deleted while the button is held", () => {
    const { slide, item } = boxes();
    const onPlace = vi.fn();
    draw(slide, `item-${item}`, onPlace);
    dragHandle(() => draw(removeObject(slide, item - 1), `item-${item}`, onPlace));
    expect(onPlace).not.toHaveBeenCalled();
  });

  it("is still placed when a field left at the press sets the object's colour", () => {
    const { slide, item } = boxes();
    const onPlace = vi.fn();
    draw(slide, `item-${item}`, onPlace);
    const coloured = { ...slide, layout: slide.layout?.map((object, i) => (i === item && object.kind === "text" ? { ...object, style: { color: "#FF0000" } } : object)) } as Slide;
    dragHandle(() => draw(coloured, `item-${item}`, onPlace));
    expect(onPlace).toHaveBeenCalledTimes(1);
  });
});

describe("the note under the canvas", () => {
  it("says how much smaller any selected answer is drawn to fit the answers' box", () => {
    const question = newSlide("question", "q");
    const free = placeTarget(question, { part: "answers" }, { x: 110, y: 600, w: 1700, h: 300 }, {});
    draw(free, "answer-0", () => undefined);
    // The answers are fitted in one box, marked as the first answer, here drawn at half their size.
    const fitted = document.querySelector<HTMLElement>('[data-element="answer-0"] > .free-fit');
    if (!fitted) throw new Error("no box the answers are fitted in");
    fitted.dataset.scale = "0.5";
    for (const element of ["answer-2", "answer-0"] as const) {
      draw(free, "question", () => undefined);
      expect(document.querySelector(".fit-warning")).toBeNull();
      draw(free, element, () => undefined);
      expect(document.querySelector(".fit-warning")?.textContent).toContain("50");
    }
  });
});
