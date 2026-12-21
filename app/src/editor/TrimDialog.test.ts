// @vitest-environment jsdom

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { AppProvider } from "../app-context";
import type { Loudness } from "../audio/loudness";
import { measureCopy } from "../audio/measure";
import { translator } from "../i18n";
import type { SoundClip } from "../types";
import { TrimDialog } from "./TrimDialog";

// The system's question whether to discard the edits (`confirmAction`).
const { ask } = vi.hoisted(() => ({ ask: vi.fn<() => Promise<boolean>>() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ ask, message: vi.fn() }));
vi.mock("../api", () => ({ api: {} }));
// Ten seconds of quiet sound, read at once.
vi.mock("../audio/decode", () => ({ MAX_DECODED_MINUTES: 10, decodeAudioFile: () => Promise.resolve({ sampleRate: 1000, channels: [new Float32Array(10_000)] }) }));
vi.mock("../audio/measure", () => ({ measureCopy: vi.fn() }));
vi.mock("../audio/clip-player", async (original) => ({
  ...(await original<typeof import("../audio/clip-player")>()),
  ClipPlayer: class {
    playing = false;
    positionMs = 0;
    onChange = () => undefined;
    play() {}
    stop() {}
    dispose() {}
  },
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

beforeAll(() => {
  vi.spyOn(HTMLElement.prototype, "getClientRects").mockReturnValue([{}] as unknown as DOMRectList);
  HTMLCanvasElement.prototype.getContext = (() => null) as never;
  globalThis.ResizeObserver ??= class {
    observe() {}
    disconnect() {}
    unobserve() {}
  } as unknown as typeof ResizeObserver;
});

/** A promise and the function that settles it. */
function pending<T>(): { promise: Promise<T>; settle: (value: T) => void } {
  let settle: (value: T) => void = () => undefined;
  const promise = new Promise<T>((resolve) => (settle = resolve));
  return { promise, settle };
}

const LOUDNESS: Loudness = { lufs: -30, peakDb: -12, durationMs: 10_000 };
/** A normalized sound that plays a part of its file. */
const SOUND: SoundClip = { file: "media/song.mp3", start: "onSlide", repeat: false, volume: 100, part: { fromMs: 1000, toMs: 5000 }, gainDb: -4, replay: null };

let root: Root;
beforeEach(() => {
  const box = document.createElement("div");
  document.body.append(box);
  root = createRoot(box);
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
  ask.mockReset();
  vi.mocked(measureCopy).mockReset();
});

/** The button labelled with `key` in either language. */
function button(key: "ok" | "cancel" | "wholeTrack"): HTMLButtonElement {
  const labels = [translator("cs")(key), translator("en")(key)];
  const found = [...document.querySelectorAll("button")].find((b) => labels.includes(b.textContent ?? ""));
  if (!found) throw new Error(`no button ${key}`);
  return found;
}

async function settled() {
  await act(async () => {
    for (let i = 0; i < 5; i++) await Promise.resolve();
  });
}

describe("the trim window measuring a new part", () => {
  async function opened() {
    const onApply = vi.fn();
    const onClose = vi.fn();
    act(() =>
      root.render(
        createElement(AppProvider, {
          show: () => undefined,
          children: createElement(TrimDialog, { url: "asset://song.mp3", name: "song.mp3", sound: SOUND, canReplay: false, onApply, onClose }),
        }),
      ),
    );
    await settled();
    // The whole file in place of its part: measured again for its gain as OK is pressed.
    act(() => button("wholeTrack").click());
    const measured = pending<Loudness>();
    vi.mocked(measureCopy).mockReturnValueOnce(measured.promise);
    act(() => button("ok").click());
    expect(measureCopy).toHaveBeenCalledTimes(1);
    return { onApply, onClose, measured };
  }

  it("changes nothing once Cancel was pressed meanwhile, and closes when the edits are discarded", async () => {
    const { onApply, onClose, measured } = await opened();
    const asked = pending<boolean>();
    ask.mockReturnValueOnce(asked.promise);
    act(() => button("cancel").click());
    expect(ask).toHaveBeenCalledTimes(1);
    // The measurement ends while the question is still on the screen.
    measured.settle(LOUDNESS);
    await settled();
    expect(onApply).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    asked.settle(true);
    await settled();
    expect(onApply).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("keeps the edits when the quizmaster goes back to them, and OK then sets the part", async () => {
    const { onApply, onClose, measured } = await opened();
    const asked = pending<boolean>();
    ask.mockReturnValueOnce(asked.promise);
    act(() => button("cancel").click());
    measured.settle(LOUDNESS);
    await settled();
    asked.settle(false);
    await settled();
    expect(onApply).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    vi.mocked(measureCopy).mockResolvedValueOnce(LOUDNESS);
    act(() => button("ok").click());
    await settled();
    expect(onApply).toHaveBeenCalledTimes(1);
    expect(onApply.mock.calls[0][0]).toMatchObject({ part: { fromMs: 0, toMs: null } });
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
