import { describe, expect, it } from "vitest";
import { MIN_FRAME_SIDE, STAGE_HEIGHT, STAGE_WIDTH } from "../bindings/Constants";
import { clampFrame } from "../host/layout";
import { wholeOnStage } from "./layout-edits";
import { KEPT_ON_STAGE, keptOnStage, moveFrame, nudgeFrame, resizeFrame } from "./snapping";

const box = { x: 100, y: 100, w: 400, h: 200 };

describe("moving an object", () => {
  it("goes where the pointer took it without the guides", () => {
    expect(moveFrame(box, 13.4, -7.6, [], null)).toEqual({ frame: { x: 113, y: 92, w: 400, h: 200 }, guides: { x: [], y: [] } });
  });

  it("comes to the stage's middle when its middle is near it, and shows the guide", () => {
    // Its middle would be at 961: the stage's is 960.
    const moved = moveFrame(box, STAGE_WIDTH / 2 - 300 + 1, 0, [], 8);
    expect(moved.frame.x + moved.frame.w / 2).toBe(STAGE_WIDTH / 2);
    expect(moved.guides.x).toContain(STAGE_WIDTH / 2);
  });

  it("comes to another object's edge, and not from beyond its reach", () => {
    const other = { x: 700, y: 600, w: 300, h: 100 };
    // The left edge 6 px right of the other's: it comes to it.
    expect(moveFrame(box, 606, 0, [other], 8).frame.x).toBe(700);
    // 20 px away: it stays where it was taken.
    expect(moveFrame(box, 620, 0, [other], 8).frame.x).toBe(720);
  });
});

describe("resizing an object", () => {
  it("keeps the side across from the handle", () => {
    expect(resizeFrame(box, "w", -50, 30, false, [], null).frame).toEqual({ x: 50, y: 100, w: 450, h: 200 });
    expect(resizeFrame(box, "se", 20, 40, false, [], null).frame).toEqual({ x: 100, y: 100, w: 420, h: 240 });
  });

  it("is never smaller than the least side", () => {
    const small = resizeFrame(box, "nw", 1000, 1000, false, [], null).frame;
    expect([small.w, small.h]).toEqual([MIN_FRAME_SIDE, MIN_FRAME_SIDE]);
    expect([small.x + small.w, small.y + small.h]).toEqual([500, 300]);
  });

  it("keeps its shape with Shift, from a corner by the larger change and from a side round its middle", () => {
    const corner = resizeFrame(box, "se", 200, 10, true, [], 8).frame;
    expect(corner).toEqual({ x: 100, y: 100, w: 600, h: 300 });
    const side = resizeFrame(box, "e", 100, 0, true, [], 8).frame;
    expect(side).toEqual({ x: 100, y: 75, w: 500, h: 250 });
  });

  it("keeps its shape down to the least side", () => {
    const small = resizeFrame(box, "se", -1000, -1000, true, [], null).frame;
    expect(small).toEqual({ x: 100, y: 100, w: 2 * MIN_FRAME_SIDE, h: MIN_FRAME_SIDE });
  });

  it("brings the edge it moves to a guide", () => {
    const resized = resizeFrame(box, "e", 296, 0, false, [{ x: 800, y: 0, w: 100, h: 100 }], 8);
    expect(resized.frame.x + resized.frame.w).toBe(800);
    expect(resized.guides.x).toEqual([800]);
  });
});

describe("resizing an object as large as the stage", () => {
  it("stops the edge it moves where the object is as wide or as high as the stage, so the other side stays", () => {
    const bar = { x: 0, y: 0, w: STAGE_WIDTH, h: 160 };
    expect(clampFrame(resizeFrame(bar, "w", -100, 0, false, [], null).frame)).toEqual(bar);
    const wide = { x: 100, y: 100, w: 1700, h: 900 };
    const west = clampFrame(resizeFrame(wide, "w", -500, 0, false, [], null).frame);
    expect([west.x + west.w, west.w]).toEqual([1800, STAGE_WIDTH]);
    const north = clampFrame(resizeFrame(wide, "n", 0, -500, false, [], null).frame);
    expect([north.y + north.h, north.h]).toEqual([1000, STAGE_HEIGHT]);
    expect(resizeFrame(wide, "e", 900, 0, false, [], null).frame).toEqual({ x: 100, y: 100, w: STAGE_WIDTH, h: 900 });
  });

  it("keeps its shape with Shift from a top left corner no larger than the stage, so the corner across stays", () => {
    const { frame } = resizeFrame({ x: 100, y: 100, w: 400, h: 200 }, "nw", -3000, -3000, true, [], null);
    expect(frame.w).toBeLessThanOrEqual(STAGE_WIDTH);
    expect(frame.h).toBeLessThanOrEqual(STAGE_HEIGHT);
    expect([frame.x + frame.w, frame.y + frame.h]).toEqual([500, 300]);
    expect(clampFrame(frame)).toEqual(frame);
  });

  it("keeps its shape with Shift from a side no larger than the stage, round the middle it keeps", () => {
    const picture = { x: 400, y: 500, w: 1200, h: 400 };
    const north = resizeFrame(picture, "n", 0, -500, true, [], null).frame;
    expect(north.w).toBeLessThanOrEqual(STAGE_WIDTH);
    expect(north.w / north.h).toBeCloseTo(3, 1);
    expect([north.x + north.w / 2, north.y + north.h]).toEqual([1000, 900]);
    expect(clampFrame(north)).toEqual(north);
    const tall = { x: 800, y: 300, w: 200, h: 600 };
    const east = resizeFrame(tall, "e", 400, 0, true, [], null).frame;
    expect(east.h).toBeLessThanOrEqual(STAGE_HEIGHT);
    expect(east.w / east.h).toBeCloseTo(1 / 3, 2);
    expect([east.x, east.y + east.h / 2]).toEqual([800, 600]);
    expect(clampFrame(east)).toEqual(east);
    const south = resizeFrame(picture, "s", 0, 400, true, [], null).frame;
    expect(south.w).toBeLessThanOrEqual(STAGE_WIDTH);
    expect([south.x + south.w / 2, south.y]).toEqual([1000, 500]);
  });

  it("keeps its shape with Shift from a right or bottom handle no larger than the stage, so the side across stays", () => {
    const wide = { x: 0, y: 0, w: 1600, h: 400 };
    const corner = resizeFrame(wide, "se", 1000, 600, true, [], null).frame;
    expect(corner.w).toBeLessThanOrEqual(STAGE_WIDTH);
    expect(corner.h).toBeLessThanOrEqual(STAGE_HEIGHT);
    expect(corner.w / corner.h).toBeCloseTo(4, 1);
    expect([corner.x, corner.y]).toEqual([0, 0]);
    expect(clampFrame(corner)).toEqual(corner);
    const east = resizeFrame({ x: 0, y: 400, w: 1600, h: 200 }, "e", 2000, 0, true, [], null).frame;
    expect(east.w).toBeLessThanOrEqual(STAGE_WIDTH);
    expect(east.w / east.h).toBeCloseTo(8, 1);
    expect(east.x).toBe(0);
    expect(clampFrame(east)).toEqual(east);
    const south = resizeFrame({ x: 800, y: 0, w: 200, h: 600 }, "s", 0, 2000, true, [], null).frame;
    expect(south.h).toBeLessThanOrEqual(STAGE_HEIGHT);
    expect(south.w / south.h).toBeCloseTo(1 / 3, 2);
    expect(south.y).toBe(0);
    expect(clampFrame(south)).toEqual(south);
  });

  it("keeps all of the clock's bar on the stage by the edge it moves", () => {
    const bar = { x: 200, y: 0, w: 1500, h: 160 };
    expect(resizeFrame(bar, "e", 400, 0, false, [], null, null, true).frame).toEqual({ x: 200, y: 0, w: STAGE_WIDTH - 200, h: 160 });
    expect(resizeFrame(bar, "w", -300, 0, false, [], null, null, true).frame).toEqual({ x: 0, y: 0, w: 1700, h: 160 });
    expect(resizeFrame({ x: 0, y: 900, w: 1920, h: 160 }, "s", 0, 200, false, [], null, null, true).frame).toEqual({ x: 0, y: 900, w: 1920, h: STAGE_HEIGHT - 900 });
    const shaped = resizeFrame(bar, "se", 600, 600, true, [], null, null, true).frame;
    expect(shaped.x + shaped.w).toBeLessThanOrEqual(STAGE_WIDTH);
    expect(shaped.y + shaped.h).toBeLessThanOrEqual(STAGE_HEIGHT);
    expect([shaped.x, shaped.y]).toEqual([200, 0]);
  });

  it("keeps the side across from the handle where the pointer moves by part of a pixel", () => {
    let frame = { x: 100, y: 100, w: 200, h: 200 };
    for (let i = 0; i < 5; i++) frame = resizeFrame(frame, "w", 10.5, 0, false, [], null).frame;
    expect(frame.x + frame.w).toBe(300);
    for (let i = 0; i < 5; i++) frame = resizeFrame(frame, "n", 0, -10.5, false, [], null).frame;
    expect(frame.y + frame.h).toBe(300);
  });
});

describe("nudging an object", () => {
  it("moves it by the arrow's step", () => {
    expect(nudgeFrame(box, -10, 1)).toEqual({ x: 90, y: 101, w: 400, h: 200 });
  });
});

describe("resizing a question's answers above the bar's band", () => {
  const limit = 910;
  const answers = { x: 110, y: 640, w: 1700, h: 200 };

  it("stops the bottom at the limit", () => {
    expect(resizeFrame(answers, "s", 0, 300, false, [], null, limit).frame).toEqual({ x: 110, y: 640, w: 1700, h: limit - 640 });
    expect(resizeFrame(answers, "se", 100, 300, false, [], null, limit).frame).toEqual({ x: 110, y: 640, w: 1800, h: limit - 640 });
  });

  it("keeps the shape with Shift, as large as reaches the limit", () => {
    const { frame } = resizeFrame(answers, "se", 1000, 1000, true, [], null, limit);
    expect(frame.y + frame.h).toBe(limit);
    expect(frame.w / frame.h).toBeCloseTo(answers.w / answers.h, 1);
    expect(frame.x).toBe(answers.x);
  });

  it("keeps the shape with Shift from the top right corner, no wider than the stage", () => {
    const { frame } = resizeFrame(answers, "ne", 1000, -1000, true, [], null, limit);
    expect(frame.w).toBeLessThanOrEqual(STAGE_WIDTH);
    expect(frame.w / frame.h).toBeCloseTo(answers.w / answers.h, 1);
    expect([frame.x, frame.y + frame.h]).toEqual([answers.x, answers.y + answers.h]);
    expect(clampFrame(frame)).toEqual(frame);
  });

  it("is lifted where it cannot be smaller, so it does not jump when let go", () => {
    const low = { x: 110, y: limit - 10, w: 400, h: 40 };
    const { frame } = resizeFrame(low, "s", 0, -100, false, [], null, limit);
    expect(frame).toEqual({ x: 110, y: limit - MIN_FRAME_SIDE, w: 400, h: MIN_FRAME_SIDE });
  });
});

describe("an object moved off the stage", () => {
  it("keeps enough of itself on to be picked up, or all of it when small", () => {
    expect(keptOnStage({ x: -900, y: 2000, w: 400, h: 300 })).toEqual({ x: KEPT_ON_STAGE - 400, y: STAGE_HEIGHT - KEPT_ON_STAGE, w: 400, h: 300 });
    expect(keptOnStage({ x: STAGE_WIDTH, y: -50, w: 40, h: 40 })).toEqual({ x: STAGE_WIDTH - 40, y: 0, w: 40, h: 40 });
    expect(keptOnStage({ x: 100, y: 100, w: 400, h: 300 })).toEqual({ x: 100, y: 100, w: 400, h: 300 });
  });

  it("keeps all of the clock's bar on the stage, so its scores are not cut off", () => {
    expect(keptOnStage({ x: 1500, y: 1000, w: 1072, h: 89 }, true)).toEqual({ x: STAGE_WIDTH - 1072, y: STAGE_HEIGHT - 89, w: 1072, h: 89 });
    expect(keptOnStage({ x: -300, y: -20, w: 1072, h: 89 }, true)).toEqual({ x: 0, y: 0, w: 1072, h: 89 });
    expect(wholeOnStage({ part: "timer" })).toBe(true);
    expect(wholeOnStage({ part: "question" }) || wholeOnStage({ item: 3 })).toBe(false);
  });
});
