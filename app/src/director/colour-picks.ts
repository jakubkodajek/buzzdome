// The buzzers' light colours are stored as one whole set (`receiver_set_colours`).
// A pick sent as the set on screen would carry the colours from before a pick
// still on its way, and put them back.

import { sameColor } from "../theme/color";
import type { Light, LightColours, Rgb } from "../types";

export interface ColourPicks {
  /**
   * Sends `colour` for `light` once the picks before it are answered, on
   * top of the last one the backend took; `shown` is the set on screen,
   * used until a pick is taken. Sends nothing when the light already has
   * `colour` there. Rejects as the backend does.
   */
  pick(shown: LightColours, light: Light, colour: Rgb): Promise<void>;
  /**
   * Runs `change` (a reset to the defaults) after the picks before it; once
   * it is done, later picks start from the set it gives, the one the
   * backend holds now, or from the set on screen when it gives none.
   */
  replace(change: () => Promise<LightColours | void>): Promise<void>;
}

/** Light colour picks sent with `send` one after another, each carrying those taken before it. */
export function createColourPicks(send: (colours: LightColours) => Promise<void>): ColourPicks {
  /** The set the backend took last; null until a pick is taken, or after a reset that gave none. */
  let taken: LightColours | null = null;
  let last: Promise<unknown> = Promise.resolve();
  const queue = (turn: () => Promise<void>) => {
    const done = last.then(turn);
    last = done.catch(() => undefined);
    return done;
  };
  return {
    pick: (shown, light, colour) =>
      queue(async () => {
        const base = taken ?? shown;
        if (sameColor(base[light], colour)) return;
        const colours = { ...base, [light]: colour };
        await send(colours);
        taken = colours;
      }),
    replace: (change) =>
      queue(async () => {
        taken = (await change()) ?? null;
      }),
  };
}
