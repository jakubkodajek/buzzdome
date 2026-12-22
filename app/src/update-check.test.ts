// @vitest-environment jsdom
// The update check Settings shows and the banner offers from: overlapping checks (the first one and the quizmaster's) end in the answer of the last one asked.

import { act, createElement, useEffect } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AvailableUpdate } from "./types";

/** The checks asked and not answered yet, in order, with whether each was asked `again`. */
const pending: { again: boolean; answer: (update: AvailableUpdate | null) => void; fail: (error: unknown) => void }[] = [];

vi.mock("./api", () => ({
  api: {
    updateCheck: (again: boolean) =>
      new Promise<AvailableUpdate | null>((answer, fail) => {
        pending.push({ again, answer, fail });
      }),
  },
}));

const { useAvailableUpdate, useUpdateCheck } = await import("./hooks");
type Check = ReturnType<typeof useUpdateCheck>;

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const newer = (version: string): AvailableUpdate => ({ version, notes: { cs: "", en: "" }, aiApps: false });

let root: Root;
const seen: { check?: Check; banner?: AvailableUpdate | null } = {};
/** The banner's and Settings' view of the update, as the Director has both. */
function Director() {
  const banner = useAvailableUpdate(false);
  const check = useUpdateCheck();
  useEffect(() => {
    seen.banner = banner;
    seen.check = check;
  });
  return null;
}
const check = () => seen.check![0];
const checkAgain = () => act(() => seen.check![1]());

beforeEach(() => {
  pending.length = 0;
  root = createRoot(document.createElement("div"));
});
afterEach(() => act(() => root.unmount()));

describe("the update check", () => {
  it("asks once on opening, and again when the quizmaster asks", async () => {
    await act(async () => root.render(createElement(Director)));
    expect(pending.map((p) => p.again)).toEqual([false]);
    expect(check().checking).toBe(true);
    await act(async () => pending[0].answer(null));
    expect(check()).toEqual({ update: null, checking: false, error: null });

    checkAgain();
    expect(pending.map((p) => p.again)).toEqual([false, true]);
    await act(async () => pending[1].answer(newer("2.0.0")));
    expect(check()).toEqual({ update: newer("2.0.0"), checking: false, error: null });
    // The banner offers what the quizmaster's check found.
    expect(seen.banner).toEqual(newer("2.0.0"));
  });

  it("keeps the version found when a later check fails, and says why", async () => {
    await act(async () => root.render(createElement(Director)));
    // Answered before: opening asks nothing.
    expect(pending).toHaveLength(0);
    checkAgain();
    const error = { code: "updateCheckFailed", detail: "dns error" };
    await act(async () => pending[0].fail(error));
    expect(check()).toEqual({ update: newer("2.0.0"), checking: false, error });
    expect(seen.banner).toEqual(newer("2.0.0"));
  });

  it("shows the last check asked when checks overlap, and runs until all end", async () => {
    await act(async () => root.render(createElement(Director)));
    checkAgain();
    checkAgain();
    expect(pending).toHaveLength(2);
    // The later check ends first; the earlier one's answer comes after and is not shown.
    await act(async () => pending[1].answer(null));
    expect(check().checking).toBe(true);
    await act(async () => pending[0].fail({ code: "updateCheckFailed", detail: "timed out" }));
    expect(check()).toEqual({ update: null, checking: false, error: null });
  });
});
