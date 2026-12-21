// @vitest-environment jsdom
// A slide's background video with its sound on, against the quizmaster's Volume and Music levels.

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AppProvider } from "./app-context";
import { StageBackground, type ScreenMode } from "./slide-media";
import type { BackgroundLayer } from "./theme/background";
import type { Background, SoundLevels } from "./types";

let levels: SoundLevels;
let volume: number;
/** Each backend command asked. */
const asked: string[] = [];

vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: vi.fn(), message: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (path: string) => `asset://${path}`,
  invoke: (command: string) => {
    asked.push(command);
    return Promise.resolve(command === "sound_levels" ? levels : command === "media_volume" ? volume : undefined);
  },
}));
vi.mock("./media", async (original) => ({
  ...(await original<typeof import("./media")>()),
  useMediaUrl: () => (reference: string | null) => (reference ? `asset://${reference}` : null),
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
beforeEach(() => {
  levels = { voice: 100, effects: 100, music: 100 };
  volume = 100;
  asked.length = 0;
  // jsdom plays no media.
  vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(() => Promise.resolve());
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => undefined);
  root = createRoot(document.body.appendChild(document.createElement("div")));
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

const background: Background = { file: "media/ambience.mp4", repeat: true, muted: false, sync: false };

/** The background video drawn for `layers` in `mode`, once the levels have loaded. */
async function drawn(layers: BackgroundLayer[], mode: ScreenMode = "show"): Promise<HTMLVideoElement> {
  act(() => root.render(createElement(AppProvider, { show: () => undefined, children: createElement(StageBackground, { layers, mode }) })));
  await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
  const video = document.querySelector("video");
  if (!video) throw new Error("no video drawn");
  return video;
}

describe("a slide's background video", () => {
  it("plays its sound at the player's volume times the Music level", async () => {
    volume = 50;
    levels = { ...levels, music: 40 };
    expect((await drawn([{ level: "slide", background }])).volume).toBeCloseTo(0.2);
  });

  it("is silent with the Music level muted", async () => {
    levels = { ...levels, music: 0 };
    expect((await drawn([{ level: "slide", background }])).volume).toBe(0);
  });

  it("stays muted when its Silent option is on, and away from the projector", async () => {
    expect((await drawn([{ level: "slide", background: { ...background, muted: true } }])).muted).toBe(true);
    expect((await drawn([{ level: "slide", background }], "preview")).muted).toBe(true);
  });

  it("asks for no sound level where it is silent, as in the editor's thumbnails", async () => {
    await drawn([{ level: "slide", background }], "preview");
    await drawn([{ level: "slide", background: { ...background, muted: true } }]);
    expect(asked.filter((command) => command === "sound_levels" || command === "media_volume")).toEqual([]);
  });
});
