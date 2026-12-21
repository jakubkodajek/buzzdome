import { describe, expect, it } from "vitest";
import { createStepGuard, FIRST_STEP_PAUSE_MS, STEP_PAUSE_MS } from "./step-guard";
import type { Command } from "./types";

/** A guard on a clock the test moves, and the commands it let through. */
function guarded() {
  let ms = 1_000;
  const guard = createStepGuard(() => ms);
  const sent: Command["type"][] = [];
  const seen: (number | null)[] = [];
  const answers: (() => void)[] = [];
  const send = (command: Command) =>
    guard.send(command, (step) => {
      sent.push(command.type);
      seen.push(step);
      return new Promise<void>((resolve) => answers.push(resolve));
    });
  return { send, sent, seen, answer: () => answers.shift()?.(), wait: (by: number) => (ms += by), shown: (step: number | null = 1) => guard.shown(step) };
}

describe("step guard", () => {
  it("drops a second step sent too soon after the first, also once it was answered", async () => {
    const show = guarded();
    expect(show.send({ type: "next" })).not.toBeNull();
    expect(show.send({ type: "next" })).toBeNull();
    show.answer();
    await Promise.resolve();
    show.wait(STEP_PAUSE_MS - 1);
    expect(show.send({ type: "closeQuestion" })).toBeNull();
    show.wait(1);
    expect(show.send({ type: "next" })).not.toBeNull();
    expect(show.sent).toEqual(["next", "next"]);
  });

  it("holds the next step until the last one is answered, however long that takes", async () => {
    const show = guarded();
    const first = show.send({ type: "judgeWrong" });
    show.wait(5 * STEP_PAUSE_MS);
    expect(show.send({ type: "judgeWrong" })).toBeNull();
    show.answer();
    await first;
    show.wait(STEP_PAUSE_MS);
    expect(show.send({ type: "judgeWrong" })).not.toBeNull();
    expect(show.sent).toEqual(["judgeWrong", "judgeWrong"]);
  });

  it("counts the pause from the answer, so a slow answer does not use it up", async () => {
    const show = guarded();
    const first = show.send({ type: "next" });
    show.wait(2 * STEP_PAUSE_MS);
    show.answer();
    await first;
    expect(show.send({ type: "next" })).toBeNull();
    show.wait(STEP_PAUSE_MS);
    expect(show.send({ type: "next" })).not.toBeNull();
    expect(show.sent).toEqual(["next", "next"]);
  });

  it("drops a step sent right after one the show took by itself, meant for the step before", () => {
    const show = guarded();
    show.shown();
    expect(show.send({ type: "next" })).toBeNull();
    show.wait(STEP_PAUSE_MS);
    expect(show.send({ type: "next" })).not.toBeNull();
    expect(show.sent).toEqual(["next"]);
  });

  it("holds a step longer after a show's first view, so a slow double click on Resume does not take the step after it", () => {
    const show = guarded();
    // No show on screen, as before Resume is clicked.
    show.shown(null);
    show.shown(12);
    // The second click of a double click, past the usual pause but within the system's double-click time.
    show.wait(450);
    expect(show.send({ type: "next" })).toBeNull();
    show.wait(FIRST_STEP_PAUSE_MS - 450);
    expect(show.send({ type: "next" })).not.toBeNull();
    expect(show.sent).toEqual(["next"]);
  });

  it("holds the first view of every show longer, also of one started after another ended", async () => {
    const show = guarded();
    show.shown(null);
    show.shown(3);
    show.wait(FIRST_STEP_PAUSE_MS);
    const step = show.send({ type: "next" });
    show.shown(4);
    show.answer();
    await step;
    // The show ends, and another one starts.
    show.shown(null);
    show.wait(STEP_PAUSE_MS);
    show.shown(1);
    show.wait(STEP_PAUSE_MS);
    expect(show.send({ type: "next" })).toBeNull();
    show.wait(FIRST_STEP_PAUSE_MS - STEP_PAUSE_MS);
    expect(show.send({ type: "next" })).not.toBeNull();
    expect(show.sent).toEqual(["next", "next"]);
  });

  it("sends a step with the step on screen, so the show drops it once it took another", async () => {
    const show = guarded();
    const first = show.send({ type: "next" });
    show.shown(7);
    show.answer();
    await first;
    show.wait(STEP_PAUSE_MS);
    show.send({ type: "next" });
    show.send({ type: "press", buzzer: 1, button: "a" });
    expect(show.seen).toEqual([null, 7, null]);
  });

  it("lets presses and score changes through at any rate", () => {
    const show = guarded();
    show.send({ type: "next" });
    for (const buzzer of [1, 2, 3]) expect(show.send({ type: "press", buzzer, button: "big" })).not.toBeNull();
    expect(show.send({ type: "adjustScore", buzzer: 1, delta: 10 })).not.toBeNull();
    expect(show.send({ type: "adjustScore", buzzer: 1, delta: 10 })).not.toBeNull();
    expect(show.sent).toEqual(["next", "press", "press", "press", "adjustScore", "adjustScore"]);
  });

  it("lets a confirmed restart through right after the clock was paused for its question", async () => {
    const show = guarded();
    const paused = show.send({ type: "pauseClock" });
    show.answer();
    await paused;
    expect(show.send({ type: "restartQuestion" })).not.toBeNull();
    expect(show.sent).toEqual(["pauseClock", "restartQuestion"]);
  });

  it("lets the next step through once the last one was refused", async () => {
    let ms = 0;
    const guard = createStepGuard(() => ms);
    await expect(guard.send({ type: "next" }, () => Promise.reject(new Error("notNow")))).rejects.toThrow("notNow");
    ms += STEP_PAUSE_MS;
    expect(guard.send({ type: "next" }, () => Promise.resolve())).not.toBeNull();
  });
});

describe("switch guard", () => {
  it("drops a second flip of a switch made too soon after the first, as in a double click", () => {
    let ms = 1_000;
    const guard = createStepGuard(() => ms);
    let flips = 0;
    const flip = () => guard.flip("reading", () => flips++);
    expect(flip()).toBe(true);
    ms += 50;
    expect(flip()).toBe(false);
    expect(flips).toBe(1);
    ms += STEP_PAUSE_MS;
    expect(flip()).toBe(true);
    expect(flips).toBe(2);
  });

  it("does not hold a switch up for a step, nor a step for a switch", async () => {
    let ms = 1_000;
    const guard = createStepGuard(() => ms);
    let flips = 0;
    const next = guard.send({ type: "next" }, () => Promise.resolve());
    expect(guard.flip("reading", () => flips++)).toBe(true);
    await next;
    ms += STEP_PAUSE_MS;
    expect(guard.flip("reading", () => flips++)).toBe(true);
    expect(guard.send({ type: "next" }, () => Promise.resolve())).not.toBeNull();
    expect(flips).toBe(2);
  });

  it("keeps each switch apart: a flip of one does not drop a flip of another", () => {
    let ms = 1_000;
    const guard = createStepGuard(() => ms);
    const flipped: string[] = [];
    expect(guard.flip("joker:1", () => flipped.push("joker:1"))).toBe(true);
    ms += 50;
    expect(guard.flip("joker:2", () => flipped.push("joker:2"))).toBe(true);
    expect(guard.flip("blackout", () => flipped.push("blackout"))).toBe(true);
    ms += 50;
    expect(guard.flip("joker:1", () => flipped.push("joker:1"))).toBe(false);
    expect(guard.flip("blackout", () => flipped.push("blackout"))).toBe(false);
    expect(flipped).toEqual(["joker:1", "joker:2", "blackout"]);
  });

  it("flips a switch again once the pause after its own last flip has passed", () => {
    let ms = 1_000;
    const guard = createStepGuard(() => ms);
    let flips = 0;
    expect(guard.flip("hold:3", () => flips++)).toBe(true);
    ms += STEP_PAUSE_MS - 1;
    expect(guard.flip("hold:3", () => flips++)).toBe(false);
    ms += 1;
    expect(guard.flip("hold:3", () => flips++)).toBe(true);
    expect(flips).toBe(2);
  });
});
