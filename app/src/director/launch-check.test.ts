import { describe, expect, it } from "vitest";
import { NO_CONTROLS, previewView } from "../host/preview";
import { translator } from "../i18n";
import type { GameView, PlayerView, ReceiverInfo, ReceiverStatus } from "../types";
import { launchCheck, projectorScreen, type CheckItem, type LaunchFacts } from "./launch-check";

const t = translator("en");

const slide = { id: "b1", type: "billboard", title: "Welcome", text: "", notes: "", picture: null, video: null, sound: null, background: null } as const;

function lobby(buzzers: number[], teams: { name: string; buzzer: number | null }[] = []): GameView {
  const players = buzzers.map((buzzer) => ({ buzzer }) as PlayerView);
  return { ...previewView({ ...slide }, 0, 1, "Quiz"), phase: { phase: "lobby" }, controls: NO_CONTROLS, players, teams };
}

const device = { path: "/dev/hidraw0", vendorId: 0x10c4, productId: 0x1819, manufacturer: null, product: "CP2110", serialNumber: null, usagePage: 0, usage: 0, interfaceNumber: 0 };

function receiver(status: ReceiverStatus | null): ReceiverInfo {
  return {
    status,
    initError: status ? null : "no HID",
    settingsError: null,
    chosen: null,
    learnedButtons: 0,
    learn: { active: false, buzzer: null, button: null, samples: 0, canSave: false },
    recent: [],
    buzzers: [],
    remote: [],
    colours: { off: "#000000", ready: "#0000ff", answered: "#2a2a2a", waiting: "#ffff00", locked: "#2a2a2a", first: "#ffffff", correct: "#00ff00", wrong: "#ff0000" },
    shownColours: { off: "#000000", ready: "#0000ff", answered: "#2a2a2a", waiting: "#ffff00", locked: "#2a2a2a", first: "#ffffff", correct: "#00ff00", wrong: "#ff0000" },
    coloursRefused: null,
    myColours: [],
    maxMyColours: 16,
    platform: "windows",
  };
}

const connected = receiver({ kind: "connected", device, protocol: { type: "enjoy303s", answered: true }, hasLights: true, learnable: false });

const GB = 1024 ** 3;

/** A show ready in every part. */
const ready: LaunchFacts = {
  receiver: connected,
  view: lobby([1, 2], [{ name: "Owls", buzzer: 1 }, { name: "Foxes", buzzer: 2 }]),
  projector: { onDirectorMonitor: false, monitors: 2, fullscreen: true },
  muted: null,
  sound: "heard",
  freeDiskBytes: 50 * GB,
  voice: { preparing: { state: "off" }, systemVoice: "Microsoft Jakub", language: "Czech", level: 100 },
};

/** The check's item for `part` with `facts` changed from a ready show. */
function item(part: CheckItem["part"], facts: Partial<LaunchFacts>): CheckItem | undefined {
  return launchCheck(t, "en", { ...ready, ...facts }).find((found) => found.part === part);
}

describe("launchCheck", () => {
  it("lists every part in order, all ready, with nothing to fix", () => {
    const items = launchCheck(t, "en", ready);
    expect(items.map((found) => [found.part, found.state, found.fixes])).toEqual([
      ["receiver", "ok", []],
      ["buzzers", "ok", []],
      ["projector", "ok", []],
      ["sound", "ok", ["playSound"]],
      ["voice", "ok", ["readAloudOn"]],
      ["disk", "ok", []],
    ]);
    expect(items[1].text).toBe("Every team has a buzzer. Buzzers registered: 2.");
    expect(items[5].text).toBe("50.0 GB free on the disk.");
  });

  it("warns that only the keyboard plays without a ready receiver, and calls a receiver error a problem", () => {
    const looking = item("receiver", { receiver: receiver({ kind: "looking" }) });
    expect(looking).toMatchObject({ state: "warn", fixes: ["receiverTab"] });
    expect(looking?.text).toContain("Until then only the keyboard and the on-screen buzzers work.");
    const notAnswering = receiver({ kind: "connected", device, protocol: { type: "enjoy303s", answered: false }, hasLights: true, learnable: false });
    expect(item("receiver", { receiver: notAnswering })?.state).toBe("warn");
    expect(item("receiver", { receiver: receiver(null) })).toMatchObject({ state: "warn", text: t("receiverUnavailable") });
    const failed = receiver({ kind: "error", problem: "connectionLost", detail: "unplugged" });
    expect(item("receiver", { receiver: failed })).toMatchObject({ state: "problem", fixes: ["receiverTab"] });
    expect(item("receiver", { receiver: null })).toMatchObject({ state: "todo", text: "Checking…", fixes: [] });
  });

  it("warns of a receiver connected that reads no button, offering to find one automatically when a receiver was chosen", () => {
    const rawOnly = receiver({ kind: "connected", device, protocol: { type: "rawOnly" }, hasLights: false, learnable: true });
    const found = item("receiver", { receiver: rawOnly });
    expect(found).toMatchObject({ state: "warn", fixes: ["receiverTab"] });
    expect(found?.text).toBe(`Connected: CP2110 (10c4:1819), protocol: raw reports only. ${t("receiverNoButtons")} ${t("launchKeyboardOnly")}`);
    expect(found?.text).toContain("Until then only the keyboard and the on-screen buzzers work.");
    const chosen = { ...rawOnly, chosen: { vendorId: 0x1234, productId: 0x5678, usagePage: null, interfaceNumber: null } };
    expect(item("receiver", { receiver: chosen })).toMatchObject({ state: "warn", fixes: ["receiverAuto", "receiverTab"] });
    const noneLearned = receiver({ kind: "connected", device, protocol: { type: "learned", buttons: 0 }, hasLights: false, learnable: true });
    expect(item("receiver", { receiver: noneLearned })?.state).toBe("warn");
  });

  it("names the teams without a buzzer, the first five", () => {
    const names = ["A", "B", "C", "D", "E", "F", "G"];
    const teams = [{ name: "Owls", buzzer: 1 }, ...names.map((name) => ({ name, buzzer: null }))];
    expect(item("buzzers", { view: lobby([1], teams) })).toEqual({
      part: "buzzers",
      state: "warn",
      text: "Teams without a buzzer (7 of 8): A, B, C, D, E and 2 more. Buzzers registered: 1.",
      fixes: ["teamsTab"],
    });
  });

  it("without teams, counts the buzzers registered, and warns while there are none", () => {
    expect(item("buzzers", { view: lobby([1, 2, 3]) })).toMatchObject({ state: "ok", text: "Buzzers registered: 3." });
    expect(item("buzzers", { view: lobby([]) })?.state).toBe("warn");
  });

  it("on a welcome screen that holds the buzzers back, says they register once the registration opens", () => {
    const welcome: GameView = { ...lobby([], [{ name: "Owls", buzzer: null }]), phase: { phase: "welcome" }, buzzersHeld: true };
    expect(item("buzzers", { view: welcome })).toEqual({ part: "buzzers", state: "todo", text: t("launchBuzzersHeld"), fixes: [] });
    // A show begun before the welcome screen held them registers there, as in the lobby.
    expect(item("buzzers", { view: { ...welcome, buzzersHeld: false } })?.state).toBe("warn");
  });

  it("wants the projector open, full screen, on a screen of its own", () => {
    expect(item("projector", { projector: null })).toMatchObject({ state: "problem", fixes: ["openProjector"] });
    expect(item("projector", { projector: { onDirectorMonitor: true, monitors: 1, fullscreen: false } })).toMatchObject({ state: "warn", fixes: [] });
    expect(item("projector", { projector: { onDirectorMonitor: true, monitors: 2, fullscreen: true } })).toMatchObject({ state: "warn", fixes: ["placeProjector"] });
    expect(item("projector", { projector: { onDirectorMonitor: false, monitors: 2, fullscreen: false } })).toMatchObject({ state: "warn", fixes: ["placeProjector"] });
    expect(item("projector", { projector: undefined })?.state).toBe("todo");
  });

  it("puts the projector full screen on the chosen screen only while the Director is not on it", () => {
    const monitor = (id: string, director: boolean) => ({ id, name: null, width: 1920, height: 1080, director });
    const monitors = [monitor("laptop", false), monitor("projector", true)];
    expect(projectorScreen(monitors, "laptop")).toBe("laptop");
    expect(projectorScreen(monitors, "projector")).toBeNull();
    expect(projectorScreen(monitors, "unplugged")).toBeNull();
    expect(projectorScreen(monitors, null)).toBeNull();
  });

  it("asks for a test sound until the quizmaster heard it, and says where the sound is turned down", () => {
    expect(item("sound", { sound: "notPlayed" })).toMatchObject({ state: "todo", fixes: ["playSound"] });
    expect(item("sound", { sound: "played" })).toMatchObject({ state: "todo", fixes: ["soundHeard", "playSound"] });
    expect(item("sound", { muted: "player" })).toMatchObject({ state: "warn", fixes: ["mediaTab"] });
    expect(item("sound", { muted: "quiz" })).toMatchObject({ state: "warn", fixes: [] });
    expect(item("sound", { muted: "level" })).toMatchObject({ state: "warn", text: "The effects are muted in Volume › Effects at the bottom left.", fixes: ["effectsLevelBack"] });
  });

  it("warns below a gigabyte free, calls below 100 MB a problem, and leaves the disk out when the system does not say", () => {
    expect(item("disk", { freeDiskBytes: 600 * 1024 ** 2 })).toMatchObject({ state: "warn", text: "600 MB left on the disk. Enough for the show, but space is running low." });
    expect(item("disk", { freeDiskBytes: 50 * 1024 ** 2 })?.state).toBe("problem");
    expect(item("disk", { freeDiskBytes: undefined })?.state).toBe("todo");
    expect(item("disk", { freeDiskBytes: null })).toBeUndefined();
  });

  it("offers to switch reading out on when the show does not read", () => {
    expect(item("voice", {})).toEqual({ part: "voice", state: "ok", text: "Off: nothing is read aloud.", fixes: ["readAloudOn"] });
  });

  it("checks the clips of a show that reads only right answers or info slides, still offering to read the questions", () => {
    for (const view of [{ ...ready.view, readCorrectAnswer: true }, { ...ready.view, readInfoSlides: true }]) {
      expect(item("voice", { view, voice: { ...ready.voice, preparing: { state: "rendering", done: 1, total: 4 } } })).toMatchObject({ state: "todo", fixes: ["readAloudOn"] });
    }
  });

  it("warns that a reading will not be heard while the voice's level is at zero", () => {
    const view = { ...ready.view, readAloud: "question" } as const;
    expect(item("voice", { view, voice: { ...ready.voice, preparing: { state: "ready", total: 4 }, level: 0 } })).toMatchObject({ state: "warn", fixes: ["voiceLevelBack", "readAloudOff"] });
    expect(item("voice", { voice: { ...ready.voice, level: 0 } })?.state).toBe("ok");
  });

  it("warns that a reading will not be heard while the media player's volume is at zero", () => {
    const view = { ...ready.view, readAloud: "question" } as const;
    const found = item("voice", { view, muted: "player", voice: { ...ready.voice, preparing: { state: "ready", total: 4 } } });
    expect(found).toMatchObject({ state: "warn", text: t("launchVoicePlayerMuted"), fixes: ["mediaTab", "readAloudOff"] });
    expect(item("voice", { muted: "player" })?.state).toBe("ok");
  });

  it("calls clips that failed a problem when no system voice reads them instead", () => {
    const view = { ...ready.view, readAloud: "question" } as const;
    const failed = { state: "failed", failed: 3, total: 40 } as const;
    expect(item("voice", { view, voice: { ...ready.voice, preparing: failed } })).toMatchObject({ state: "warn", text: t("launchVoiceFailed", { failed: 3, total: 40 }) });
    for (const systemVoice of [null, undefined]) {
      expect(item("voice", { view, voice: { ...ready.voice, preparing: failed, systemVoice } })).toMatchObject({
        state: "problem",
        text: t("launchVoiceFailedUnread", { failed: 3, total: 40, language: "Czech" }),
        fixes: ["readAloudOff"],
      });
    }
  });

  it("tells how far the clips are when the show reads, and offers to switch it off", () => {
    const reading = { ...ready.view, readAloud: "question" } as const;
    const voice = (preparing: LaunchFacts["voice"]["preparing"], ...system: [string | null | undefined] | []) =>
      item("voice", { view: reading, voice: { preparing, systemVoice: system.length > 0 ? system[0] : "Microsoft Jakub", language: "Czech", level: 100 } });
    expect(voice({ state: "off" })).toMatchObject({ state: "todo", fixes: ["readAloudOff"] });
    expect(voice({ state: "rendering", done: 3, total: 20 })).toMatchObject({ state: "todo", text: "Preparing the questions to be read: 3 of 20." });
    expect(voice({ state: "ready", total: 20 })?.state).toBe("ok");
    expect(voice({ state: "failed", failed: 3, total: 20 })?.state).toBe("warn");
    expect(voice({ state: "noModel" })).toMatchObject({ state: "warn", fixes: ["readAloudOff"] });
    expect(voice({ state: "noModel" }, null)).toMatchObject({ state: "problem", fixes: ["readAloudOff"] });
    expect(voice({ state: "noModel" }, undefined)?.state).toBe("problem");
  });
});
