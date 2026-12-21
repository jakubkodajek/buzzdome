// Moving and resizing an object on the editor's canvas, with smart guides
// as in a presentation program: an edge or the middle of the object comes
// to the stage's edges and middle and to the other objects' edges and
// middles when it is near them. Pure, in stage pixels.

import { MIN_FRAME_SIDE, STAGE_HEIGHT, STAGE_WIDTH } from "../bindings/Constants";
import type { Frame } from "../types";

/** A handle of a selected object's frame: its sides and corners, by compass point. */
export type Handle = "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw";

export const HANDLES: readonly Handle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

/** The lines an object came to, drawn while it moves: x across the stage, y down it. */
export interface Guides {
  x: number[];
  y: number[];
}

export const NO_GUIDES: Guides = { x: [], y: [] };

/** Where the lines an object may come to are: the stage's edges and middle, and each other object's. */
function targets(others: readonly Frame[]): { x: number[]; y: number[] } {
  return {
    x: [0, STAGE_WIDTH / 2, STAGE_WIDTH, ...others.flatMap((f) => [f.x, f.x + f.w / 2, f.x + f.w])],
    y: [0, STAGE_HEIGHT / 2, STAGE_HEIGHT, ...others.flatMap((f) => [f.y, f.y + f.h / 2, f.y + f.h])],
  };
}

/** The shift that brings the nearest of `lines` to a target within `reach`, with that target; none when none is near. */
function nearest(lines: readonly number[], at: readonly number[], reach: number): { shift: number; line: number } | null {
  let best: { shift: number; line: number } | null = null;
  for (const line of lines) {
    for (const target of at) {
      const shift = target - line;
      if (Math.abs(shift) <= reach && (best === null || Math.abs(shift) < Math.abs(best.shift))) best = { shift, line: target };
    }
  }
  return best;
}

/** The guides at the lines `xs` and `ys` of an object that lie on a target. */
function guidesOf(at: { x: number[]; y: number[] }, xs: readonly number[], ys: readonly number[]): Guides {
  const on = (lines: readonly number[], targets: readonly number[]) => [...new Set(lines.filter((line) => targets.some((target) => Math.abs(target - line) <= 0.5)))];
  return { x: on(xs, at.x), y: on(ys, at.y) };
}

/**
 * `start` moved by `dx`, `dy`; with `reach` (stage pixels, null for no
 * snapping) its left edge, middle or right edge comes to the nearest
 * target line within reach, and so down the stage, and says the guides.
 */
export function moveFrame(start: Frame, dx: number, dy: number, others: readonly Frame[], reach: number | null): { frame: Frame; guides: Guides } {
  let frame = { ...start, x: Math.round(start.x + dx), y: Math.round(start.y + dy) };
  if (reach === null) return { frame, guides: NO_GUIDES };
  const at = targets(others);
  const sx = nearest([frame.x, frame.x + frame.w / 2, frame.x + frame.w], at.x, reach);
  const sy = nearest([frame.y, frame.y + frame.h / 2, frame.y + frame.h], at.y, reach);
  frame = { ...frame, x: Math.round(frame.x + (sx?.shift ?? 0)), y: Math.round(frame.y + (sy?.shift ?? 0)) };
  return { frame, guides: guidesOf(at, [frame.x, frame.x + frame.w / 2, frame.x + frame.w], [frame.y, frame.y + frame.h / 2, frame.y + frame.h]) };
}

/**
 * `start` resized by dragging `handle` by `dx`, `dy`: the opposite side or
 * corner stays. With `keepRatio` (Shift) it keeps its shape: a corner
 * scales it by the larger change, a side the other way round its middle.
 * Without it, with `reach`, the edges the handle moves come to the
 * nearest target line within reach. Never smaller than `MIN_FRAME_SIDE`.
 * With `limit` (a question's answers above the bar's band) its bottom
 * stops there: it is drawn no larger, in its shape with `keepRatio`, and
 * lifted only where it cannot be smaller. It grows no larger than the
 * stage, so the side across from the handle stays where it is
 * (`clampFrame` would cut it from that side); with `whole` (the clock's
 * bar, `keptOnStage`) the edges it moves stop at the stage's edges. One
 * exception: with `limit` and `keepRatio`, a handle that moves the right
 * edge and also the bottom ("se", or "e" round its middle) grows it until
 * its bottom reaches the limit, wider than the stage if it must, and
 * `clampFrame` then cuts its width.
 * Its edges are rounded, not its size, so the side that stays never moves.
 */
export function resizeFrame(
  start: Frame,
  handle: Handle,
  dx: number,
  dy: number,
  keepRatio: boolean,
  others: readonly Frame[],
  reach: number | null,
  limit: number | null = null,
  whole = false,
): { frame: Frame; guides: Guides } {
  const west = handle.includes("w");
  const east = handle.includes("e");
  const north = handle.includes("n");
  const south = handle.includes("s");
  let left = start.x + (west ? dx : 0);
  let right = start.x + start.w + (east ? dx : 0);
  let top = start.y + (north ? dy : 0);
  let bottom = start.y + start.h + (south ? dy : 0);
  const at = targets(others);
  if (reach !== null && !keepRatio) {
    const snap = (value: number, lines: number[]) => value + (nearest([value], lines, reach)?.shift ?? 0);
    if (west) left = snap(left, at.x);
    if (east) right = snap(right, at.x);
    if (north) top = snap(top, at.y);
    if (south) bottom = snap(bottom, at.y);
  }
  if (limit !== null && south) bottom = Math.min(bottom, limit);
  // No larger than the stage, and with `whole` no further than its edges.
  if (west) left = Math.max(left, right - STAGE_WIDTH, whole ? 0 : -Infinity);
  if (east) right = Math.min(right, left + STAGE_WIDTH, whole ? STAGE_WIDTH : Infinity);
  if (north) top = Math.max(top, bottom - STAGE_HEIGHT, whole ? 0 : -Infinity);
  if (south) bottom = Math.min(bottom, top + STAGE_HEIGHT, whole ? STAGE_HEIGHT : Infinity);
  // At least the least side, from the side that stays.
  if (right - left < MIN_FRAME_SIDE) {
    if (west) left = right - MIN_FRAME_SIDE;
    else right = left + MIN_FRAME_SIDE;
  }
  if (bottom - top < MIN_FRAME_SIDE) {
    if (north) top = bottom - MIN_FRAME_SIDE;
    else bottom = top + MIN_FRAME_SIDE;
  }
  if (keepRatio && start.w > 0 && start.h > 0) {
    // One scale for both sides: a corner's larger change, a side's own; never below the least side.
    const corner = (west || east) && (north || south);
    const change = corner ? Math.max((right - left) / start.w, (bottom - top) / start.h) : west || east ? (right - left) / start.w : (bottom - top) / start.h;
    const least = Math.max(MIN_FRAME_SIDE / start.w, MIN_FRAME_SIDE / start.h);
    // Below `limit`: from a top that stays, as high as reaches it; round a middle that stays, twice its way to it.
    const room = limit === null || north ? null : south ? limit - top : 2 * (limit - (start.y + start.h / 2));
    // No wider or higher than the stage (`clampFrame` would cut it from one side); with `whole`, within the stage from
    // the sides that stay. Below `limit` a handle that moves both the right and the bottom edge (or the right edge round
    // a middle) grows it until it reaches the limit, wider than the stage if it must, which `clampFrame` then cuts.
    const middle = { x: start.x + start.w / 2, y: start.y + start.h / 2 };
    const across = whole ? (west ? right : east ? STAGE_WIDTH - left : 2 * Math.min(middle.x, STAGE_WIDTH - middle.x)) : east && room !== null ? Infinity : STAGE_WIDTH;
    const down = whole ? (north ? bottom : south ? STAGE_HEIGHT - top : 2 * Math.min(middle.y, STAGE_HEIGHT - middle.y)) : STAGE_HEIGHT;
    const most = Math.min(room === null ? Infinity : room / start.h, across / start.w, down / start.h);
    const scale = Math.max(Math.min(change, most), least);
    const w = start.w * scale;
    const h = start.h * scale;
    // The side across from the handle stays; a side the handle does not move stays round its middle.
    left = west ? right - w : east ? left : middle.x - w / 2;
    right = left + w;
    top = north ? bottom - h : south ? top : middle.y - h / 2;
    bottom = top + h;
  }
  const [x, y] = [Math.round(left), Math.round(top)];
  const frame = { x, y, w: Math.round(right) - x, h: Math.round(bottom) - y };
  // Where it cannot be smaller, lifted to the limit.
  if (limit !== null && frame.y + frame.h > limit) frame.y = Math.max(0, limit - frame.h);
  if (reach === null || keepRatio) return { frame, guides: NO_GUIDES };
  const xs = [west ? frame.x : null, east ? frame.x + frame.w : null].filter((v) => v !== null);
  const ys = [north ? frame.y : null, south ? frame.y + frame.h : null].filter((v) => v !== null);
  return { frame, guides: guidesOf(at, xs, ys) };
}

/** `frame` moved by `dx`, `dy` stage pixels with the arrow keys. */
export function nudgeFrame(frame: Frame, dx: number, dy: number): Frame {
  return { ...frame, x: frame.x + dx, y: frame.y + dy };
}

/** How much of an object the editor keeps on the stage as it is moved: enough to see it and pick it up again. */
export const KEPT_ON_STAGE = 96;

/**
 * `frame` moved no further off the stage than leaves `KEPT_ON_STAGE`
 * pixels of it on (or all of it, when it is smaller); with `whole`, all of
 * it (the clock's bar, whose scores would be cut off). The quiz file allows
 * less (`clampFrame`); the editor keeps an object easy to reach.
 */
export function keptOnStage(frame: Frame, whole = false): Frame {
  const keepX = whole ? Math.min(frame.w, STAGE_WIDTH) : Math.min(frame.w, KEPT_ON_STAGE);
  const keepY = whole ? Math.min(frame.h, STAGE_HEIGHT) : Math.min(frame.h, KEPT_ON_STAGE);
  const x = Math.min(STAGE_WIDTH - keepX, Math.max(keepX - frame.w, frame.x));
  const y = Math.min(STAGE_HEIGHT - keepY, Math.max(keepY - frame.h, frame.y));
  return { ...frame, x, y };
}
