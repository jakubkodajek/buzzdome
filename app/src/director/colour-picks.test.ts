import { describe, expect, it } from "vitest";
import type { LightColours } from "../types";
import { createColourPicks } from "./colour-picks";

const DEFAULTS: LightColours = {
  off: "#000000",
  ready: "#0000ff",
  answered: "#2a2a2a",
  waiting: "#ffff00",
  locked: "#2a2a2a",
  first: "#ffffff",
  correct: "#00ff00",
  wrong: "#ff0000",
};

/** A backend that answers each set when the test says so, refusing it with `refuse`. */
function backend() {
  const sets: LightColours[] = [];
  const answers: ((refused?: Error) => void)[] = [];
  const send = (colours: LightColours) =>
    new Promise<void>((resolve, reject) => {
      sets.push(colours);
      answers.push((refused) => (refused ? reject(refused) : resolve()));
    });
  const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
  /** Answers the oldest set sent, once it was sent. */
  const answer = async (refused?: Error) => {
    await settle();
    answers.shift()!(refused);
    await settle();
  };
  return { sets, send, answer };
}

describe("light colour picks", () => {
  it("keeps a pick made while the one before it is on its way", async () => {
    const server = backend();
    const picks = createColourPicks(server.send);
    // Both picked from the set on screen, before the first one's answer and reload.
    const first = picks.pick(DEFAULTS, "wrong", "#aa00ff");
    const second = picks.pick(DEFAULTS, "correct", "#00ffff");
    await server.answer();
    await server.answer();
    await Promise.all([first, second]);
    expect(server.sets).toEqual([
      { ...DEFAULTS, wrong: "#aa00ff" },
      { ...DEFAULTS, wrong: "#aa00ff", correct: "#00ffff" },
    ]);
  });

  it("keeps a pick answered but not yet shown when the next one is made", async () => {
    const server = backend();
    const picks = createColourPicks(server.send);
    const first = picks.pick(DEFAULTS, "wrong", "#aa00ff");
    await server.answer();
    await first;
    // The window has not loaded the colours again yet: the set on screen is the old one.
    const second = picks.pick(DEFAULTS, "ready", "#ffaa00");
    await server.answer();
    await second;
    expect(server.sets[1]).toEqual({ ...DEFAULTS, wrong: "#aa00ff", ready: "#ffaa00" });
  });

  it("does not carry a refused pick into the next one", async () => {
    const server = backend();
    const picks = createColourPicks(server.send);
    const refused = picks.pick(DEFAULTS, "ready", "#2a2a2a");
    const next = picks.pick(DEFAULTS, "wrong", "#aa00ff");
    await server.answer(new Error("colourClash"));
    await expect(refused).rejects.toThrow("colourClash");
    await server.answer();
    await next;
    expect(server.sets[1]).toEqual({ ...DEFAULTS, wrong: "#aa00ff" });
  });

  it("puts a light back to its old colour picked before the screen shows the change", async () => {
    const server = backend();
    const picks = createColourPicks(server.send);
    // Both picked from the set on screen, where wrong is still red.
    const first = picks.pick(DEFAULTS, "wrong", "#aa00ff");
    const back = picks.pick(DEFAULTS, "wrong", "#ff0000");
    await server.answer();
    await server.answer();
    await Promise.all([first, back]);
    expect(server.sets).toEqual([{ ...DEFAULTS, wrong: "#aa00ff" }, DEFAULTS]);
  });

  it("sends nothing for the colour a light already has", async () => {
    const server = backend();
    const picks = createColourPicks(server.send);
    await picks.pick(DEFAULTS, "wrong", "#FF0000");
    expect(server.sets).toEqual([]);
  });

  it("starts from the set the reset left, not the old one still on screen", async () => {
    const server = backend();
    const picks = createColourPicks(server.send);
    const first = picks.pick(DEFAULTS, "wrong", "#aa00ff");
    await server.answer();
    await first;
    const customised: LightColours = { ...DEFAULTS, wrong: "#aa00ff" };
    await picks.replace(() => Promise.resolve(DEFAULTS));
    // Picked before the window has loaded the colours again.
    const after = picks.pick(customised, "correct", "#00ffff");
    await server.answer();
    await after;
    expect(server.sets[1]).toEqual({ ...DEFAULTS, correct: "#00ffff" });
  });

  it("starts from the set on screen again after a reset", async () => {
    const server = backend();
    const picks = createColourPicks(server.send);
    const first = picks.pick(DEFAULTS, "wrong", "#aa00ff");
    await server.answer();
    await first;
    await picks.replace(() => Promise.resolve());
    const after = picks.pick(DEFAULTS, "correct", "#00ffff");
    await server.answer();
    await after;
    expect(server.sets[1]).toEqual({ ...DEFAULTS, correct: "#00ffff" });
  });
});
