// @vitest-environment jsdom
// The Teams tab's field for a new team name: Enter keeps it during a show only as long as it must.

import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AppProvider } from "../app-context";
import type { PlayerView } from "../types";

vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: vi.fn(), message: vi.fn() }));
vi.mock("../api", () => ({ api: { addTeams: vi.fn(() => Promise.resolve()), dispatch: vi.fn(() => Promise.resolve()) } }));

const { api } = await import("../api");
const { TeamList } = await import("./TeamList");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
beforeEach(() => {
  const box = document.createElement("div");
  document.body.append(box);
  root = createRoot(box);
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
});

/** Shows the team list, in a show when `players` is given, and types `name` into the new team's field. */
async function typeName(players: PlayerView[] | null, name: string): Promise<HTMLInputElement> {
  const list = createElement(TeamList, { teams: [], players, picked: null, onPick: () => undefined });
  await act(async () => root.render(createElement(AppProvider, { show: () => undefined, children: list })));
  const field = document.querySelector<HTMLInputElement>(".team-add input:not([type=file])")!;
  field.focus();
  const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  await act(async () => {
    setValue.call(field, name);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
  return field;
}

const enter = (field: HTMLInputElement) => act(async () => void field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));

/** Pastes `text` into `field`; jsdom's paste events carry no clipboard, so one is put on the event. */
const paste = (field: HTMLInputElement, text: string) =>
  act(async () => {
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { getData: () => text } });
    field.dispatchEvent(event);
  });

describe("the new team's name field", () => {
  it("lets go of focus after Enter adds a team during a show, so the clicker's keys step the show again", async () => {
    const field = await typeName([], "Late team");
    await enter(field);
    expect(document.activeElement).not.toBe(field);
  });

  it("keeps the focus after Enter before a show, where names are typed one after another", async () => {
    const field = await typeName(null, "First team");
    await enter(field);
    expect(document.activeElement).toBe(field);
  });

  it("keeps the focus after an Enter that adds nothing", async () => {
    const field = await typeName([], "   ");
    await enter(field);
    expect(document.activeElement).toBe(field);
  });

  it("lets go of focus after a paste of several names adds them during a show", async () => {
    const field = await typeName([], "");
    await paste(field, "Late team\nLater team");
    expect(api.addTeams).toHaveBeenLastCalledWith(["Late team", "Later team"]);
    expect(document.activeElement).not.toBe(field);
  });

  it("keeps the focus after a paste of several names before a show", async () => {
    const field = await typeName(null, "");
    await paste(field, "First team\nSecond team");
    expect(api.addTeams).toHaveBeenLastCalledWith(["First team", "Second team"]);
    expect(document.activeElement).toBe(field);
  });

  it("keeps the focus after a paste of blank lines during a show", async () => {
    const field = await typeName([], "");
    await paste(field, "  \n  ");
    expect(document.activeElement).toBe(field);
  });
});
