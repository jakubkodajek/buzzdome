// Where the E2E tests may run (machine.ts): a unit test, run by `npm test`
// on any machine.

import { describe, expect, test } from "vitest";
import { refusal } from "./machine";

const HOSTED = { GITHUB_ACTIONS: "true", RUNNER_ENVIRONMENT: "github-hosted" };

describe("the machines the E2E tests run on", () => {
  test("Linux runs them anywhere: each app gets a data folder of its own", () => {
    expect(refusal("linux", {})).toBeNull();
    expect(refusal("linux", HOSTED)).toBeNull();
  });

  test("Windows runs them only on a GitHub-hosted CI machine, as they use the real app data", () => {
    expect(refusal("win32", HOSTED)).toBeNull();
    // The event laptop, or a developer's Windows machine.
    expect(refusal("win32", {})).toMatch(/real app data/);
    // A self-hosted runner sets GITHUB_ACTIONS too.
    expect(refusal("win32", { GITHUB_ACTIONS: "true", RUNNER_ENVIRONMENT: "self-hosted" })).toMatch(/real app data/);
    expect(refusal("win32", { RUNNER_ENVIRONMENT: "github-hosted" })).toMatch(/real app data/);
  });

  test("macOS and the rest have no WebDriver for the app's web view", () => {
    expect(refusal("darwin", HOSTED)).toMatch(/Linux/);
    expect(refusal("freebsd", {})).toMatch(/Linux/);
  });
});
