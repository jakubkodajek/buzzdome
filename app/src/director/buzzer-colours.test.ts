// @vitest-environment jsdom
// The Receiver tab's light colours: two picks in a row, before the window loaded the first one back.

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AppProvider } from "../app-context";
import type { LightColours, ReceiverInfo } from "../types";

vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: vi.fn(), message: vi.fn() }));
vi.mock("../api", () => ({ api: { receiverSetColours: vi.fn(), receiverSetMyColours: vi.fn(), receiverResetColours: vi.fn() } }));

const { api } = await import("../api");
const { BuzzerColours } = await import("./BuzzerColours");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const colours: LightColours = {
  off: "#000000",
  ready: "#0000ff",
  answered: "#2a2a2a",
  waiting: "#ffff00",
  locked: "#2a2a2a",
  first: "#ffffff",
  correct: "#00ff00",
  wrong: "#ff0000",
};
const info = { colours, shownColours: colours, myColours: [], maxMyColours: 8, coloursRefused: null } as unknown as ReceiverInfo;

let root: Root;
beforeEach(() => {
  // jsdom lays nothing out, so the picker's box never resizes.
  globalThis.ResizeObserver ??= class {
    observe() {}
    disconnect() {}
    unobserve() {}
  } as unknown as typeof ResizeObserver;
  const box = document.createElement("div");
  document.body.append(box);
  root = createRoot(box);
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

/** Opens the picker of the light in row `row` (in the order the tab lists them) and clicks the tile named `tile`. */
async function pick(row: number, tile: string) {
  const swatches = document.querySelectorAll<HTMLButtonElement>(".buzzer-colours button.swatch");
  await act(async () => swatches[row].click());
  await act(async () => document.querySelector<HTMLButtonElement>(`.color-picker button[title="${tile}"]`)!.click());
}

describe("buzzer colours", () => {
  it("keeps the first of two quick picks: the second carries it, not the colour from before it", async () => {
    // The first pick is answered only after the second was made; the window does not load the colours back meanwhile.
    let answerFirst = () => {};
    vi.mocked(api.receiverSetColours)
      .mockImplementationOnce(() => new Promise<void>((resolve) => (answerFirst = resolve)))
      .mockImplementationOnce(() => Promise.resolve());
    await act(async () => root.render(createElement(AppProvider, { show: () => undefined, children: createElement(BuzzerColours, { info, reload: () => undefined }) })));
    // Rows: ready, answered, waiting, first, locked, correct, wrong, off.
    await pick(6, "Fialová");
    await pick(5, "Tyrkysová");
    await act(async () => answerFirst());
    const sent = vi.mocked(api.receiverSetColours).mock.calls.map(([set]) => set);
    expect(sent).toEqual([
      { ...colours, wrong: "#aa00ff" },
      { ...colours, wrong: "#aa00ff", correct: "#00ffff" },
    ]);
  });

  it("puts a light back to its old colour picked before the window loaded the first pick back", async () => {
    let answerFirst = () => {};
    vi.mocked(api.receiverSetColours)
      .mockReset()
      .mockImplementationOnce(() => new Promise<void>((resolve) => (answerFirst = resolve)))
      .mockImplementationOnce(() => Promise.resolve());
    await act(async () => root.render(createElement(AppProvider, { show: () => undefined, children: createElement(BuzzerColours, { info, reload: () => undefined }) })));
    // Wrong to purple, then straight back to red, which the screen still shows.
    await pick(6, "Fialová");
    await pick(6, "Červená");
    await act(async () => answerFirst());
    const sent = vi.mocked(api.receiverSetColours).mock.calls.map(([set]) => set);
    expect(sent).toEqual([{ ...colours, wrong: "#aa00ff" }, colours]);
  });
});
