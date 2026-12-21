// @vitest-environment jsdom

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AppProvider } from "../app-context";
import type { TonedNotice } from "../notice";
import type { Quiz } from "../types";
import type { OpenQuiz } from "./editor-state";
import { applyEdit, type Edit } from "./history";
import { newSlide, setSound } from "./slides";
import { useSoundTools, type SoundTools } from "./useSoundTools";

vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: vi.fn(), message: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: (path: string) => `asset://${path}`, invoke: vi.fn() }));
/** The measurement each normalize waits for: at once, unless a test holds it. */
const measuring = vi.hoisted(() => ({ next: () => Promise.resolve({}) }));
vi.mock("./normalize", async (original) => ({
  ...(await original<typeof import("./normalize")>()),
  measureSound: () => measuring.next(),
  normalizedGain: () => ({ gainDb: -3, status: "changed", message: "normalizeDone" }),
}));

// Every sound of the quiz read and measured at once, for evening them all out.
vi.mock("../audio/decode", async (original) => ({ ...(await original<typeof import("../audio/decode")>()), decodeAudioFile: () => Promise.resolve({}) }));
vi.mock("../audio/measure", async (original) => ({
  ...(await original<typeof import("../audio/measure")>()),
  measureParts: (_samples: unknown, parts: unknown[]) => Promise.resolve(parts.map(() => ({ lufs: -30, peakDb: -6, durationMs: 1000 }))),
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let notices: TonedNotice[];
const show = (notice: TonedNotice) => notices.push(notice);
beforeEach(() => {
  notices = [];
  root = createRoot(document.body.appendChild(document.createElement("div")));
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

const slide = setSound(newSlide("question", "s1"), "media/a.mp3");
const open = { draftId: "d", history: { past: [], present: { slides: [slide] } as unknown as Quiz, future: [] }, mediaRoot: "/media" } as unknown as OpenQuiz;

describe("normalizing one sound", () => {
  let tools: SoundTools;
  const normalizeWith = async (taken: boolean) => {
    const edits: Edit[] = [];
    function Harness() {
      tools = useSoundTools(open, (edit) => {
        edits.push(edit);
        return taken;
      });
      return null;
    }
    act(() => root.render(createElement(AppProvider, { show, children: createElement(Harness) })));
    await act(async () => tools.normalize("s1"));
    await act(async () => new Promise((r) => setTimeout(r, 0)));
    return edits;
  };

  it("says it is done once the editor took the new gain", async () => {
    expect(await normalizeWith(true)).toHaveLength(1);
    expect(notices.map((n) => n.tone)).toEqual(["info"]);
  });

  it("does not say it is done when the editor no longer takes edits (Studio left, or another quiz opening)", async () => {
    expect(await normalizeWith(false)).toHaveLength(1);
    expect(notices.map((n) => n.tone)).toEqual(["warn"]);
  });

  it("does not say it is done when the slide's sound changed while it was measured", async () => {
    let measured: (value: object) => void = () => {};
    measuring.next = () => new Promise((resolve) => (measured = resolve));
    const edits: Edit[] = [];
    function Harness({ quiz }: { quiz: OpenQuiz }) {
      tools = useSoundTools(quiz, (edit) => {
        edits.push(edit);
        return true;
      });
      return null;
    }
    const render = (quiz: OpenQuiz) => act(() => root.render(createElement(AppProvider, { show, children: createElement(Harness, { quiz }) })));
    render(open);
    await act(async () => tools.normalize("s1"));
    // Another file picked for the slide before the measurement ends.
    const replaced = setSound(newSlide("question", "s1"), "media/b.mp3");
    render({ ...open, history: { ...open.history, present: { slides: [replaced] } as unknown as Quiz } });
    await act(async () => measured({}));
    await act(async () => new Promise((r) => setTimeout(r, 0)));
    measuring.next = () => Promise.resolve({});
    expect(edits).toHaveLength(0);
    expect(notices.map((n) => [n.tone, n.text])).toEqual([["warn", "Hlasitost zvuku se nezměnila: zvuk snímku se mezitím změnil. Vyrovnejte ho znovu."]]);
  });
});

describe("evening out all sounds", () => {
  it("leaves a slide whose sound changed after it was measured as it is", async () => {
    let tools: SoundTools = undefined as unknown as SoundTools;
    const edits: Edit[] = [];
    function Harness() {
      tools = useSoundTools(open, (edit) => {
        edits.push(edit);
        return true;
      });
      return tools.windows;
    }
    act(() => root.render(createElement(AppProvider, { show, children: createElement(Harness) })));
    act(() => tools.normalizeAll());
    await act(async () => new Promise((r) => setTimeout(r, 0)));
    const labels = ["Použít", "Apply"];
    const apply = [...document.querySelectorAll("button")].find((b) => labels.includes(b.textContent ?? ""));
    act(() => apply?.click());
    expect(edits).toHaveLength(1);
    const quiz = open.history.present;
    expect(applyEdit(quiz, edits[0]).slides[0].sound?.gainDb).toBe(-3);
    // Another file picked for the slide (an AI reply) before the edit lands.
    const replaced = { ...quiz, slides: [setSound(newSlide("question", "s1"), "media/b.mp3")] };
    expect(applyEdit(replaced, edits[0])).toBe(replaced);
  });
});
