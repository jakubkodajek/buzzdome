// Where the E2E tests may run (harness.ts header). On Windows they use, and
// wipe, the real app data folders, so there only a throwaway GitHub-hosted
// CI machine may run them; never the event laptop or a self-hosted runner.

/** Why the E2E tests must not run on a machine with `platform` and `env`, or null when they may. */
export function refusal(platform: string, env: Record<string, string | undefined>): string | null {
  // Self-hosted runners set GITHUB_ACTIONS too, so ask for a GitHub-hosted (throwaway) one.
  if (platform === "win32") {
    return env.GITHUB_ACTIONS === "true" && env.RUNNER_ENVIRONMENT === "github-hosted"
      ? null
      : "on Windows the E2E tests use the real app data, so they run only on GitHub-hosted CI machines (harness.ts header)";
  }
  if (platform !== "linux") return "the E2E tests run on Linux and, on CI, Windows (harness.ts header)";
  return null;
}

/**
 * Throws, before a test touches anything, on a machine where the E2E tests
 * must not run (`refusal`). Every test file calls it first (setup.ts), and
 * so does each test that writes to the app's folders without starting the
 * app (ai.e2e.ts).
 */
export function assertTestMachine(): void {
  const why = refusal(process.platform, process.env);
  if (why) throw new Error(why);
}
