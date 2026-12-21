import { afterEach, describe, expect, it, vi } from "vitest";
import { MAX_TIMED_BYTES, MAX_UNTIMED_BYTES, readAtMost, readsWhole, SoundTooLong } from "../audio/decode";
import { gainAfterTrim, gainChange, gainsStillMeasured, readLoudnessTarget, unreadSound, writeLoudnessTarget } from "./normalize";

describe("normalize", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("remembers the chosen target and starts at Standard", () => {
    const store = new Map<string, string>();
    vi.stubGlobal("localStorage", { getItem: (key: string) => store.get(key) ?? null, setItem: (key: string, value: string) => store.set(key, value) });
    expect(readLoudnessTarget()).toBe(-16);
    writeLoudnessTarget(-23);
    expect(readLoudnessTarget()).toBe(-23);
    // A value no target has, written by hand or by an older version, falls back.
    store.set("quiz-show.loudness-target", "-99");
    expect(readLoudnessTarget()).toBe(-16);
  });

  it("changes the gain only when it differs from what the measurement asks for", () => {
    expect(gainChange(0, { gainDb: 4.5, status: "changed" })).toEqual({ gainDb: 4.5, status: "changed", message: "normalizeDone" });
    expect(gainChange(0, { gainDb: 2, status: "limited" })).toEqual({ gainDb: 2, status: "limited", message: "normalizeLimited" });
    // A sound already at the target loses a gain it had from before: that is a change.
    expect(gainChange(3, { gainDb: 0, status: "atTarget" })).toEqual({ gainDb: 0, status: "changed", message: "normalizeDone" });
    // One normalized before is at the target now.
    expect(gainChange(4.5, { gainDb: 4.5, status: "changed" })).toEqual({ gainDb: null, status: "atTarget", message: "loudnessAtTarget" });
    expect(gainChange(2, { gainDb: 2, status: "limited" })).toEqual({ gainDb: null, status: "limited", message: "loudnessLimited" });
    expect(gainChange(3, { gainDb: 0, status: "silent" })).toEqual({ gainDb: null, status: "silent", message: "loudnessSilent" });
    expect(gainChange(3, { gainDb: 0, status: "tooShort" })).toEqual({ gainDb: null, status: "tooShort", message: "loudnessTooShort" });
  });

  it("evens out only the sounds the slides still play as measured, and counts the others", () => {
    const whole = { fromMs: 0, toMs: null };
    const measured = (file: string) => ({ gainDb: 2, sound: { file, part: whole } });
    const gains = new Map([
      ["a", measured("a.mp3")],
      ["b", measured("b.mp3")],
      ["c", measured("c.mp3")],
    ]);
    // An AI reply replaced b's sound and removed c's slide while the window was open.
    const slides = [
      { id: "a", sound: { file: "a.mp3", part: whole } },
      { id: "b", sound: { file: "other.mp3", part: whole } },
    ];
    expect(gainsStillMeasured(slides, gains)).toEqual({ kept: [["a", measured("a.mp3")]], changed: 2 });
  });

  it("measures a normalized sound's new part again, keeping its gain where the part cannot be measured", () => {
    expect(gainAfterTrim(3, { lufs: -20, peakDb: -10, durationMs: 5_000 }, -16)).toBe(4);
    expect(gainAfterTrim(3, { lufs: null, peakDb: -Infinity, durationMs: 5_000 }, -16)).toBe(3);
    expect(gainAfterTrim(3, { lufs: null, peakDb: -20, durationMs: 100 }, -16)).toBe(3);
  });

  it("reads a sound whole up to ten minutes and a size, and one that tells no length while it is small", () => {
    expect(readsWhole(10 * 60_000, MAX_TIMED_BYTES)).toBe(true);
    expect(readsWhole(10 * 60_000 + 1, 0)).toBe(false);
    // Ten minutes of a 48 kHz 16-bit stereo WAV is read whole, of a high-resolution one not.
    expect(readsWhole(10 * 60_000, 10 * 60 * 48_000 * 2 * 2)).toBe(true);
    expect(readsWhole(10 * 60_000, 10 * 60 * 48_000 * 3 * 2)).toBe(false);
    expect(readsWhole(10 * 60_000, 10 * 60 * 96_000 * 3 * 2)).toBe(false);
    // A sound that tells no length is read only while it is small.
    expect(readsWhole(Number.NaN, MAX_UNTIMED_BYTES)).toBe(true);
    expect(readsWhole(Number.NaN, MAX_UNTIMED_BYTES + 1)).toBe(false);
    expect(unreadSound(new SoundTooLong("media/long.mp3"))).toBe("tooLong");
    expect(unreadSound(new Error("media/song.mp3: HTTP 404"))).toBe("failed");
  });

  it("reads a file that tells no size only up to the limit, and no further", async () => {
    let pulls = 0;
    let cancelled = false;
    const body = (chunks: number) =>
      new Response(
        new ReadableStream<Uint8Array>({
          pull(controller) {
            pulls += 1;
            if (pulls > chunks) controller.close();
            else controller.enqueue(new Uint8Array(4).fill(pulls));
          },
          cancel: () => {
            cancelled = true;
          },
        }),
      );
    expect([...new Uint8Array((await readAtMost(body(3), 12))!)]).toEqual([1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3]);
    pulls = 0;
    expect(await readAtMost(body(1000), 10)).toBeNull();
    expect(cancelled).toBe(true);
    expect(pulls).toBeLessThan(10);
  });
});
