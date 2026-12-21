// The harness's own checks (harness.ts), against the real app: a button
// crawl whose scope is not there fails instead of passing.

import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { App, dataFolder } from "./harness";

let app: App;

beforeAll(async () => {
  app = await App.launch(dataFolder());
});

afterAll(async () => {
  await app?.quit();
  app?.forget();
});

describe("the harness", () => {
  test("the button crawl fails when nothing matches its scope, as after a class is renamed", async () => {
    await expect(app.clickEverything(".no-such-scope")).rejects.toThrow(/the scope \.no-such-scope of the button crawl/);
  });

  test("the button crawl passes, clicking nothing, when it skips every button its scope shows", async () => {
    // The Director's tab bar, every tab skipped by its own name: a tab whose buttons are all left to other tests.
    const tabs = await app.page.findAll("[role=tab]");
    const names = await Promise.all(tabs.map(async (tab) => (await app.page.attribute(tab, "aria-label")) ?? (await app.page.text(tab)).trim()));
    expect(names.length).toBeGreaterThan(0);
    expect(await app.clickEverything("[role=tablist]", names.map((text) => ({ text })))).toEqual([]);
  });
});
