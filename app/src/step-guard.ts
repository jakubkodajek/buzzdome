// One step of the show per key press or click. A double press, a double
// click or a press made before the new step is on screen must not run the
// step after it unseen: a Space too many on a question starts its clock
// and closes it with no answers.

import type { Command } from "./types";

/**
 * Commands that move the show on, each meant for the step the quizmaster
 * saw. Not `restartQuestion`: the quizmaster confirms it first, so no press
 * runs it unseen, and the clock paused just before it does not hold it up.
 */
const STEP_COMMANDS: ReadonlySet<Command["type"]> = new Set([
  "next",
  "goTo",
  "goToFinal",
  "startOver",
  "closeQuestion",
  "judgeRight",
  "judgeWrong",
  "pauseClock",
  "resumeClock",
  "playVideo",
  "showLeaderboard",
]);

/**
 * How long after a step command is answered another one is dropped: less
 * than a person takes to see the new step and react to it. Counted from the
 * answer, so a slow journal write does not use it up.
 */
export const STEP_PAUSE_MS = 300;

/**
 * The pause after the first view of a show that comes on screen where none
 * was: a slow double click on Resume (or on a show's start) lands its second
 * click on the step button that takes the place of the first, up to the
 * system's double-click time after it (500 ms on Windows by default), when
 * the show resumed fast.
 */
export const FIRST_STEP_PAUSE_MS = 800;

export interface StepGuard {
  /**
   * Sends `command` with `send`, unless it moves the show on while the last
   * such command is unanswered or less than `STEP_PAUSE_MS` after its
   * answer: it is dropped then, and the result is null. A command that
   * moves the show on is sent with the step on screen (`seen`), so the show
   * drops it if it took another step before the window showed it.
   */
  send(command: Command, send: (seen: number | null) => Promise<void>): Promise<void> | null;
  /**
   * A new step (`GameView.stepNo`) is on screen, whoever took it: a step
   * command less than `STEP_PAUSE_MS` after it was meant for the step
   * before, as when the show took a step by itself (time up, or everyone
   * answered). Null: no show is on screen; the first step shown after that
   * holds step commands for `FIRST_STEP_PAUSE_MS`.
   */
  shown(step: number | null): void;
  /**
   * Flips the switch named `key` with `flip`, unless that switch was last
   * flipped less than `STEP_PAUSE_MS` ago. For every switch whose next value
   * comes from state the backend pushes back (reading out, a team's joker,
   * blackout, a held look, media pause): the second click of a double click
   * would read the first one's answer and switch it back, and a switch that
   * the show waits on would also take the step after it. Each `key` is
   * guarded on its own, so a joker for one team does not drop the joker for
   * another; steps do not hold it up. Returns whether it flipped.
   */
  flip(key: string, flip: () => void): boolean;
}

// eslint-disable-next-line no-restricted-properties -- the spacing of this window's own presses, not the show clock
export function createStepGuard(now: () => number = () => performance.now()): StepGuard {
  let unanswered = false;
  /** When the last step command was answered. */
  let lastMs = -Infinity;
  /** The step on screen; null until the first view. */
  let seen: number | null = null;
  /** No show was on screen at the last `shown`. */
  let noShow = false;
  /** When each switch was last flipped (`flip`), by its key. */
  const flippedMs = new Map<string, number>();
  return {
    send(command, send) {
      if (!STEP_COMMANDS.has(command.type)) return send(null);
      if (unanswered || now() - lastMs < STEP_PAUSE_MS) return null;
      unanswered = true;
      return send(seen).finally(() => {
        unanswered = false;
        lastMs = now();
      });
    },
    shown(step) {
      const first = noShow;
      noShow = step === null;
      if (step === null) return;
      seen = step;
      // Counted as if a step was answered this much later, so the usual pause after it adds up to the longer one.
      lastMs = Math.max(lastMs, now() + (first ? FIRST_STEP_PAUSE_MS - STEP_PAUSE_MS : 0));
    },
    flip(key, flip) {
      if (now() - (flippedMs.get(key) ?? -Infinity) < STEP_PAUSE_MS) return false;
      flippedMs.set(key, now());
      flip();
      return true;
    },
  };
}
