// @vitest-environment jsdom
// A window tells its step guard the steps it shows, and that no show is on screen.

import { act, createElement, useEffect } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AppProvider, useApp, useStepShown } from "./app-context";
import type { StepGuard } from "./step-guard";
import type { GameView } from "./types";

vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: vi.fn(), message: vi.fn() }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
const guards: StepGuard[] = [];
beforeEach(() => {
  guards.length = 0;
  const box = document.createElement("div");
  document.body.append(box);
  root = createRoot(box);
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

/** Writes whether the step on screen is a show's first, and hands out the window's guard. */
function Window({ view }: { view: GameView | null }) {
  const first = useStepShown(view);
  const { steps } = useApp();
  useEffect(() => void guards.push(steps), [steps]);
  return first ? "first" : "later";
}

const step = (stepNo: number) => ({ stepNo }) as GameView;
const show = (view: GameView | null) => act(async () => root.render(createElement(AppProvider, { show: () => undefined, children: createElement(Window, { view }) })));

describe("useStepShown", () => {
  it("marks the first step of a show that came where none was, and tells the guard there was none", async () => {
    await show(null);
    const shown = vi.spyOn(guards[0], "shown");
    await show(step(12));
    expect(document.body.textContent).toBe("first");
    await show(step(13));
    expect(document.body.textContent).toBe("later");
    await show(null);
    await show(step(1));
    expect(document.body.textContent).toBe("first");
    expect(shown.mock.calls.map(([n]) => n)).toEqual([12, 13, null, 1]);
  });
});
