// @vitest-environment jsdom
// The hooks that load a value and load it again on a backend event: the first load waits for the event to be heard.

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Quiz } from "./types";

/** The `listen` calls not answered yet, and the handlers of those answered. */
const listening: { event: string; ready: () => void }[] = [];
const handlers = new Map<string, (payload: unknown) => void>();

vi.mock("@tauri-apps/api/event", () => ({
  listen: (event: string, handler: (e: { payload: unknown }) => void) =>
    new Promise<() => void>((resolve) =>
      listening.push({
        event,
        ready: () => {
          handlers.set(event, (payload) => handler({ payload }));
          resolve(() => handlers.delete(event));
        },
      }),
    ),
}));

const quizzes: Quiz[] = [];
vi.mock("./api", () => ({ api: { getQuiz: vi.fn(() => Promise.resolve(quizzes[quizzes.length - 1] ?? null)) } }));

const { api } = await import("./api");
const { useQuiz } = await import("./hooks");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const quiz = (title: string): Quiz => ({ schemaVersion: 1, title, theme: null, slides: [] });

let root: Root;
/** The quiz's title the window shows, or nothing before a quiz is loaded. */
function Projector() {
  return useQuiz()?.title ?? null;
}
const shown = () => document.body.textContent;

beforeEach(() => {
  listening.length = 0;
  handlers.clear();
  quizzes.length = 0;
  vi.mocked(api.getQuiz).mockClear();
  const box = document.createElement("div");
  document.body.append(box);
  root = createRoot(box);
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

describe("useQuiz", () => {
  it("loads once the show change is listened to, so a show started meanwhile is not missed", async () => {
    quizzes.push(quiz("Old"));
    await act(async () => root.render(createElement(Projector)));
    // A show starts while the window is still registering for the event: the event is not heard.
    quizzes.push(quiz("New"));
    await act(async () => listening.find((l) => l.event === "show-changed")!.ready());
    expect(shown()).toBe("New");
  });

  it("loads again on every show change once it listens", async () => {
    await act(async () => root.render(createElement(Projector)));
    await act(async () => listening.find((l) => l.event === "show-changed")!.ready());
    quizzes.push(quiz("Second"));
    await act(async () => handlers.get("show-changed")!(null));
    expect(api.getQuiz).toHaveBeenCalledTimes(2);
    expect(shown()).toBe("Second");
  });
});
