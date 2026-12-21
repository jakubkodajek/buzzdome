// @vitest-environment jsdom

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AppProvider } from "../app-context";
import type { Loudness } from "../audio/loudness";
import { translator } from "../i18n";
import type { Quiz, SoundClip } from "../types";
import { LoudnessDialog } from "./LoudnessDialog";
import { newSlide, setSound } from "./slides";

vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: vi.fn(), message: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: (path: string) => `asset://${path}`, invoke: vi.fn() }));
vi.mock("../api", () => ({ api: {} }));
/** Each file's loudness, given when its test settles it; read at once unless held. */
const files = vi.hoisted(() => ({ held: new Map<string, (lufs: number) => void>(), hold: new Set<string>() }));
vi.mock("../audio/decode", () => ({ MAX_DECODED_MINUTES: 10, decodeAudioFile: (url: string) => Promise.resolve({ url }) }));
vi.mock("../audio/measure", () => ({
  measureParts: ({ url }: { url: string }, parts: unknown[]) =>
    new Promise<Loudness[]>((resolve) => {
      const give = (lufs: number) => resolve(parts.map(() => ({ lufs, peakDb: -6, durationMs: 10_000 })));
      if ([...files.hold].some((file) => url.endsWith(file))) files.held.set(url, give);
      else give(-30);
    }),
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
beforeEach(() => {
  root = createRoot(document.body.appendChild(document.createElement("div")));
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
  files.held.clear();
  files.hold.clear();
});

const withSound = (id: string, file: string) => setSound(newSlide("question", id), file);
const quizOf = (...slides: ReturnType<typeof withSound>[]) => ({ schemaVersion: 1, title: "Kvíz", theme: "builtin.night", slides }) as unknown as Quiz;

let applied: Map<string, { gainDb: number; sound: Pick<SoundClip, "file" | "part"> }>[];
const render = (quiz: Quiz) =>
  act(() =>
    root.render(
      createElement(AppProvider, {
        show: () => undefined,
        children: createElement(LoudnessDialog, { quiz, mediaRoot: "/media", onApply: (gains) => applied.push(gains), onClose: () => undefined }),
      }),
    ),
  );
async function settled() {
  await act(async () => {
    for (let i = 0; i < 10; i++) await Promise.resolve();
  });
}
/** The Apply button, in either language. */
function apply(): HTMLButtonElement {
  const labels = [translator("cs")("apply"), translator("en")("apply")];
  const found = [...document.querySelectorAll("button")].find((b) => labels.includes(b.textContent ?? ""));
  if (!found) throw new Error("no Apply button");
  return found;
}

describe("evening out all sounds", () => {
  beforeEach(() => {
    applied = [];
  });

  it("can still apply once a slide whose sound was measured is removed while it is open", async () => {
    const a = withSound("s1", "media/a.mp3");
    const b = withSound("s2", "media/b.mp3");
    render(quizOf(a, b));
    await settled();
    expect(apply().disabled).toBe(false);
    render(quizOf(a));
    await settled();
    expect(apply().disabled).toBe(false);
    act(() => apply().click());
    expect([...applied[0].keys()]).toEqual(["s1"]);
  });

  it("does not apply a gain measured on a file the slide no longer plays until the new file is measured", async () => {
    render(quizOf(withSound("s1", "media/a.mp3")));
    await settled();
    expect(apply().disabled).toBe(false);
    files.hold.add("b.mp3");
    render(quizOf(withSound("s1", "media/b.mp3")));
    await settled();
    expect(apply().disabled).toBe(true);
    await act(async () => [...files.held.values()].forEach((give) => give(-10)));
    await settled();
    expect(apply().disabled).toBe(false);
    act(() => apply().click());
    expect(applied[0].get("s1")?.sound.file).toBe("media/b.mp3");
  });
});
