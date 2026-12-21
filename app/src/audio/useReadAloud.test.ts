// @vitest-environment jsdom
// The show's reading against the quizmaster's sound levels: a voice nobody hears does not hold the show.

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AppProvider } from "../app-context";
import { DEFAULT_QUIZ_SETTINGS } from "../bindings/Constants";
import type { GameView, Slide, SoundLevels } from "../types";
import { playerLevel } from "./clip-player";
import { useReadAloud, type ReadAloudControl } from "./read-aloud";

const calls: { command: string; args: unknown }[] = [];
let levels: SoundLevels;
let volume: number;
/** The levels as they load when they come later than the show's view; none loads them at once. */
let levelsLoad: Promise<SoundLevels> | null;
/** The clip the voice gets; none while it is still being looked up. */
let clipPath: string | null;
/** The clip as it comes when it comes later; none gives `clipPath` at once. */
let clipLoad: Promise<{ path: string; words: string }> | null;
/** Each clip played: the gain it started at, then each it was set to. */
const played: number[][] = [];

vi.mock("./context", () => ({ audioContext: () => ({ destination: null }) }));
vi.mock("./clip-player", async (original) => {
  const actual = await original<typeof import("./clip-player")>();
  class ClipPlayer {
    onEnd: (() => void) | null = null;
    private readonly gains: number[];
    constructor(_url: string, gain = 1) {
      this.gains = [gain];
      played.push(this.gains);
    }
    play() {}
    dispose() {}
    setGain(gain: number) {
      this.gains.push(gain);
    }
  }
  return { ...actual, ClipPlayer };
});

vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => undefined) }));
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (path: string) => `asset://${path}`,
  invoke: (command: string, args: unknown) => {
    calls.push({ command, args });
    if (command === "sound_levels") return levelsLoad ?? Promise.resolve(levels);
    if (command === "media_volume") return Promise.resolve(volume);
    // A clip that is still being looked up: the reading goes on until it is stopped.
    if (command === "voice_clip") return clipLoad ?? (clipPath === null ? new Promise(() => undefined) : Promise.resolve({ path: clipPath, words: "" }));
    return Promise.resolve();
  },
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const slide = {
  id: "q",
  notes: "",
  picture: null,
  video: null,
  sound: null,
  background: null,
  type: "question",
  text: "Kolik nohou má pavouk?",
  mode: "everyone",
  answers: ["Šest", "Osm"],
  correct: [],
  timeLimitS: 20,
  points: 100,
  pointsEnd: null,
  penalty: 0,
} as unknown as Slide;

/** A show at `phase`, reading questions with their answers; a question waits for its reading (`clockAfterReading`). */
function viewAt(phase: GameView["phase"]): GameView {
  return {
    phase,
    slide,
    slideIndex: 1,
    askings: 1,
    settings: DEFAULT_QUIZ_SETTINGS,
    readAloud: "questionAndAnswers",
    readCorrectAnswer: false,
    readInfoSlides: false,
    controls: { readingDone: phase.phase === "question" },
  } as unknown as GameView;
}

let root: Root;
let control: ReadAloudControl;

const keep = (seen: ReadAloudControl) => {
  control = seen;
};

function Harness({ view }: { view: GameView }) {
  keep(useReadAloud(view));
  return null;
}

const render = (view: GameView) => act(() => root.render(createElement(AppProvider, { show: () => undefined, children: createElement(Harness, { view }) })));
const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

/** The show's commands sent and the clips asked for once a question comes on with the levels loaded. */
async function questionComesOn() {
  // The levels load while no question is up, as they do long before one in a show.
  await render(viewAt({ phase: "billboard" } as GameView["phase"]));
  await settle();
  calls.length = 0;
  await render(viewAt({ phase: "question", step: "ready" } as GameView["phase"]));
  await settle();
  return {
    clips: calls.filter((call) => call.command === "voice_clip").length,
    readingDone: calls.some((call) => call.command === "dispatch" && (call.args as { command: { type: string } }).command.type === "readingDone"),
  };
}

/** What the show sent once a question came on before the levels, and the levels then loaded as `loaded`. */
async function levelsLoadAfterQuestion(loaded: SoundLevels) {
  let load: (loaded: SoundLevels) => void = () => undefined;
  levelsLoad = new Promise((resolve) => {
    load = resolve;
  });
  await render(viewAt({ phase: "question", step: "ready" } as GameView["phase"]));
  await settle();
  const before = { clips: calls.filter((call) => call.command === "voice_clip").length, speaking: control.speaking };
  await act(async () => load(loaded));
  await settle();
  return {
    before,
    readingDone: calls.some((call) => call.command === "dispatch" && (call.args as { command: { type: string } }).command.type === "readingDone"),
    speaking: control.speaking,
  };
}

beforeEach(() => {
  calls.length = 0;
  played.length = 0;
  levels = { voice: 100, effects: 100, music: 100 };
  volume = 100;
  levelsLoad = null;
  clipPath = null;
  clipLoad = null;
  root = createRoot(document.body.appendChild(document.createElement("div")));
});

afterEach(async () => {
  await act(() => root.unmount());
  document.body.innerHTML = "";
});

describe("useReadAloud", () => {
  it("reads a question as it comes on, and its clock waits for the reading", async () => {
    expect(await questionComesOn()).toEqual({ clips: 1, readingDone: false });
    expect(control.speaking).toBe(true);
  });

  it("starts no reading with the voice level muted, so the clock starts at once", async () => {
    levels = { ...levels, voice: 0 };
    expect(await questionComesOn()).toEqual({ clips: 0, readingDone: true });
    expect(control.speaking).toBe(false);
  });

  it("reads when the quizmaster presses Read even with the voice muted, and shows it speaking", async () => {
    levels = { ...levels, voice: 0 };
    await questionComesOn();
    await act(async () => control.read());
    await settle();
    expect(calls.filter((call) => call.command === "voice_clip")).toHaveLength(1);
    expect(control.speaking).toBe(true);
  });

  it("starts no reading with the player's volume at zero", async () => {
    volume = 0;
    expect(await questionComesOn()).toEqual({ clips: 0, readingDone: true });
  });

  it("stops a reading begun before the levels loaded once they say the voice is muted, so the clock starts", async () => {
    expect(await levelsLoadAfterQuestion({ ...levels, voice: 0 })).toEqual({ before: { clips: 1, speaking: true }, readingDone: true, speaking: false });
  });

  it("stops a clip already playing when the levels load late and say the voice is muted", async () => {
    clipPath = "/clips/q.wav";
    const seen = await levelsLoadAfterQuestion({ ...levels, voice: 0 });
    expect(played).toHaveLength(1);
    expect(seen).toEqual({ before: { clips: 1, speaking: true }, readingDone: true, speaking: false });
  });

  it("keeps a reading begun before the levels loaded when they say the voice is heard", async () => {
    expect(await levelsLoadAfterQuestion({ ...levels, voice: 50 })).toEqual({ before: { clips: 1, speaking: true }, readingDone: false, speaking: true });
  });

  it("plays a clip that comes after the levels loaded at the level they set", async () => {
    let arrive: (clip: { path: string; words: string }) => void = () => undefined;
    clipLoad = new Promise((resolve) => {
      arrive = resolve;
    });
    expect((await levelsLoadAfterQuestion({ ...levels, voice: 50 })).speaking).toBe(true);
    await act(async () => arrive({ path: "/clips/q.wav", words: "" }));
    await settle();
    expect(played.map((gains) => gains[gains.length - 1])).toEqual([playerLevel(50)]);
  });
});
