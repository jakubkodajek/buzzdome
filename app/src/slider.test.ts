import { describe, expect, it } from "vitest";
import { sliderLevel } from "./slider";

describe("sliderLevel", () => {
  it("is how far along the range the value stands", () => {
    expect(sliderLevel(0, 0, 200)).toBe(0);
    expect(sliderLevel(50, 0, 200)).toBe(0.25);
    expect(sliderLevel(200, 0, 200)).toBe(1);
    expect(sliderLevel(1500, 1000, 3000)).toBe(0.25);
  });

  it("stays within 0 and 1 for a value outside the range", () => {
    expect(sliderLevel(-5, 0, 100)).toBe(0);
    expect(sliderLevel(150, 0, 100)).toBe(1);
  });

  it("is 0 for an empty range, as a trim scroll bar has with nothing to pan", () => {
    expect(sliderLevel(0, 0, 0)).toBe(0);
    expect(sliderLevel(3, 5, 2)).toBe(0);
  });
});
