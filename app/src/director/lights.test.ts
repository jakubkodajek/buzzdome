import { describe, expect, it } from "vitest";
import type { Fixture, LightsSetup } from "../types";
import {
  addFixture,
  channelOf,
  addLook,
  changeFixture,
  fixtureColor,
  followsLooks,
  FIXTURE_PRESETS,
  formatChannelValues,
  freeAddress,
  lookUses,
  outputOfKind,
  overlapping,
  parseChannelValues,
  removeFixture,
  removeLook,
  tickLookFixture,
} from "./lights";

const rgb = FIXTURE_PRESETS.find((preset) => preset.id === "rgb")!.channels;
const dimmerRgb = FIXTURE_PRESETS.find((preset) => preset.id === "dimmerRgb")!.channels;

const empty: LightsSetup = {
  output: { kind: "none" },
  fixtures: [],
  looks: [],
  stages: {},
  flashes: {},
  master: 100,
  messages: { osc: null, midi: null },
};

const fixture = (id: number, address: number, channels = rgb): Fixture => ({ id, name: `F${id}`, address, channels, labels: [] });

describe("lights setup", () => {
  it("puts a new fixture after the others, with an id of its own", () => {
    const one = addFixture(empty, "Par", rgb);
    const two = addFixture(one, "Par", dimmerRgb);
    expect(two.fixtures.map((f) => [f.id, f.address])).toEqual([
      [1, 1],
      [2, 4],
    ]);
    expect(two.fixtures[0].labels).toEqual([]);
    const named = addFixture(empty, "Par", rgb, ["Red", "Green", "Blue"]);
    expect(named.fixtures[0].labels).toEqual(["Red", "Green", "Blue"]);
  });

  it("starts a fixture that no longer fits after the others at channel 1", () => {
    expect(freeAddress([fixture(1, 510)], 3)).toBe(1);
    expect(freeAddress([fixture(1, 507)], 3)).toBe(510);
  });

  it("finds fixtures that share a channel", () => {
    expect(overlapping([fixture(1, 1), fixture(2, 3), fixture(3, 10)])).toEqual(new Set([1, 2]));
    expect(overlapping([fixture(1, 1), fixture(2, 4)]).size).toBe(0);
  });

  it("takes a removed fixture out of the looks", () => {
    let setup = addLook(addFixture(addFixture(empty, "A", rgb), "B", rgb), "Look");
    setup = { ...setup, looks: [{ ...setup.looks[0], fixtures: [1, 2] }] };
    expect(removeFixture(setup, 1).looks[0].fixtures).toEqual([2]);
    expect(changeFixture(setup, 2, { address: 100 }).fixtures[1].address).toBe(100);
  });

  it("ticks a look's fixtures as they show, never flipping to every fixture", () => {
    const three = [fixture(1, 1), fixture(2, 4), fixture(3, 7)];
    const look = addLook(empty, "Look").looks[0];
    // Every fixture shines: unticking one lists the others.
    expect(tickLookFixture(look, three, 2, false)).toEqual([1, 3]);
    const two = { ...look, fixtures: [1, 3] };
    expect(tickLookFixture(two, three, 1, false)).toEqual([3]);
    // The last one stays ticked.
    expect(tickLookFixture({ ...look, fixtures: [3] }, three, 3, false)).toEqual([3]);
    // Ticking every fixture lists none, so that new ones shine too.
    expect(tickLookFixture(two, three, 2, true)).toEqual([]);
    expect(tickLookFixture(look, [fixture(1, 1)], 1, false)).toEqual([]);
  });

  it("takes a removed look out of the stages and flashes", () => {
    let setup = addLook(addLook(empty, "A"), "B");
    setup = { ...setup, stages: { lobby: 1, answering: 2 }, flashes: { correct: { look: 1, ms: 1000 }, wrong: { look: 2, ms: 1000 } } };
    const removed = removeLook(setup, 1);
    expect(removed.looks.map((look) => look.id)).toEqual([2]);
    expect(removed.stages).toEqual({ answering: 2 });
    expect(removed.flashes).toEqual({ wrong: { look: 2, ms: 1000 } });
  });

  it("finds the stages and flashes a look is used by", () => {
    let setup = addLook(addLook(empty, "A"), "B");
    setup = { ...setup, stages: { lobby: 1, answering: 2, winner: 1 }, flashes: { correct: { look: 1, ms: 1000 }, wrong: { look: 2, ms: 1000 } } };
    expect(lookUses(setup, 1)).toEqual({ stages: ["lobby", "winner"], cues: ["correct"] });
    expect(lookUses(removeLook(setup, 1), 1)).toEqual({ stages: [], cues: [] });
  });

  it("keeps a port when the output changes between the two Enttec kinds", () => {
    expect(outputOfKind("openDmx", { kind: "enttecPro", port: "COM3" })).toEqual({ kind: "openDmx", port: "COM3" });
    expect(outputOfKind("sacn", { kind: "none" })).toEqual({ kind: "sacn", universe: 1, host: null });
  });

  it("shows a fixture's colour dimmed by its dimmer, white added", () => {
    const slots = new Array<number>(512).fill(0);
    slots.splice(0, 4, 128, 255, 0, 0);
    expect(fixtureColor(fixture(1, 1, dimmerRgb), slots)).toBe("rgb(128, 0, 0)");
    slots.splice(9, 4, 0, 100, 50, 50);
    expect(fixtureColor(fixture(2, 10, [...rgb, { kind: "white" }]), slots)).toBe("rgb(50, 150, 100)");
    expect(fixtureColor(fixture(3, 20, [{ kind: "strobe" }]), slots)).toBeNull();
  });

  it("dims a fixture's colour by a dimmer over a range, as the backend sends it", () => {
    const slots = new Array<number>(512).fill(0);
    // At 25 %: the range channel carries the level, the colours go out at full.
    slots.splice(0, 4, 50, 255, 255, 255);
    expect(fixtureColor(fixture(1, 1, [{ kind: "dimmerRange", dark: 0, bright: 200 }, ...rgb]), slots)).toBe("rgb(64, 64, 64)");
    // An inverted range at 10 %: darker as its value rises.
    slots.splice(9, 4, 230, 255, 0, 0);
    expect(fixtureColor(fixture(2, 10, [{ kind: "dimmerRange", dark: 255, bright: 0 }, ...rgb]), slots)).toBe("rgb(25, 0, 0)");
    // A value outside the range is held to its ends.
    slots.splice(19, 4, 250, 0, 255, 0);
    expect(fixtureColor(fixture(3, 20, [{ kind: "dimmerRange", dark: 10, bright: 99 }, ...rgb]), slots)).toBe("rgb(0, 255, 0)");
  });

  it("shows a fixture with only a dimmer over a range as grey at its level, and a range with no width as lit", () => {
    const slots = new Array<number>(512).fill(0);
    slots.splice(0, 1, 100);
    expect(fixtureColor(fixture(1, 1, [{ kind: "dimmerRange", dark: 0, bright: 200 }]), slots)).toBe("rgb(128, 128, 128)");
    expect(fixtureColor(fixture(2, 10, [{ kind: "dimmerRange", dark: 7, bright: 7 }]), slots)).toBe("rgb(255, 255, 255)");
  });

  it("reads channels typed as address=value and refuses anything else", () => {
    expect(parseChannelValues("100=255, 101=0;7=1")).toEqual([
      { address: 100, value: 255 },
      { address: 101, value: 0 },
      { address: 7, value: 1 },
    ]);
    expect(parseChannelValues("  ")).toEqual([]);
    for (const wrong of ["100", "0=1", "513=1", "1=256", "a=1"]) expect(parseChannelValues(wrong)).toBeNull();
    expect(formatChannelValues([{ address: 3, value: 9 }, { address: 4, value: 0 }])).toBe("3=9, 4=0");
  });
});

describe("channels", () => {
  it("tells whether a look can light a fixture", () => {
    expect(followsLooks([{ kind: "fixed", value: 10 }, { kind: "shutter", open: 8, closed: 0 }])).toBe(true);
    expect(followsLooks([{ kind: "dimmerRange", dark: 255, bright: 0 }])).toBe(true);
    expect(followsLooks([{ kind: "fixed", value: 10 }, { kind: "unused" }, { kind: "strobe" }])).toBe(false);
  });

  it("starts a shutter open at 255 and closed at 0, a dimmer range from 0 to 255, and a fixed one at 0", () => {
    expect(channelOf("shutter")).toEqual({ kind: "shutter", open: 255, closed: 0 });
    expect(channelOf("dimmerRange")).toEqual({ kind: "dimmerRange", dark: 0, bright: 255 });
    expect(channelOf("fixed")).toEqual({ kind: "fixed", value: 0 });
    expect(channelOf("red")).toEqual({ kind: "red" });
  });
});
