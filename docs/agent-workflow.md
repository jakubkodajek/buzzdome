# Agent workflow

How the Claude Code agents working on Buzzdome divide work, hand it off and
check each other. The files are the source of truth: one subagent per file
in `.claude/agents/`, one skill per folder in `.claude/skills/`. This page
says how they fit together and why; ADR-0001 records the decision.

## Principles

1. **Match the effort to the task.** A multi-agent run uses several times
   the tokens of one session (Anthropic measured about 15x a chat for its
   research system,
   https://www.anthropic.com/engineering/multi-agent-research-system).
   Small fixes skip the pipeline (below).
2. **Separation of duties.** Planning, testing, implementing, reviewing and
   verifying are done by different agents, each in a fresh context. A
   reviewer that has not seen the conversation that wrote the code is not
   biased toward it (Claude Code best practices,
   https://code.claude.com/docs/en/best-practices).
3. **Test-first, by a different agent.** `test-engineer` writes failing
   tests from the acceptance criteria; `implementer` makes them pass and
   may not edit tests.
4. **Find, verify, rank.** Reviewers look for problems in parallel; an
   independent `verifier` rejects false positives before anyone fixes
   anything.
5. **A fix loop with a budget.** Fix, re-review the fix, re-verify: at most
   3 rounds, then Jakub decides (the evaluator-optimizer workflow,
   https://www.anthropic.com/engineering/building-effective-agents).
6. **Evidence, not claims.** Every report carries the commands run and
   their output.
7. **Deterministic guardrails.** Instructions are context, not enforcement
   (https://code.claude.com/docs/en/memory), so what must never break is
   held by tests, CI, `.gitignore` and the `release` approval; the hooks
   are a speed bump in front of those. Most invariants already have a test:
   the window capabilities, the journal contract, stale bindings,
   `controls` against `apply`, the soak and the crash drills.
8. **State on disk.** Plans and findings live in `.work/<task-slug>/`,
   progress in `docs/memory/` and git, so a fresh session can resume.
9. **The hardware is Jakub's.** No agent can press a real buzzer. Hardware
   criteria end as a section in `docs/hardware-test.md`; Jakub runs it and
   writes the result back (`buzzdome-hardware` skill).

## How much process a task gets

| Task | Do this |
| --- | --- |
| Docs, comments, agent files | Edit, run `make agents` if `.claude/` changed. No review agents. |
| Small fix: one layer, a few files, no invariant of `docs/architecture.md` touched | A failing test, the fix by the `buzzdome-*` skill, the `buzzdome-verify` checks that apply, then `/review` (one `code-reviewer` for such a diff). |
| Feature: several layers, or game rules, the journal, the quiz format, hardware | `/feature` |
| "Is this area solid?" | `/bug-hunt` (runs things) or `/ux-audit` (looks at windows) |

`/review` picks its reviewers from the diff (the table in
`.claude/skills/review/SKILL.md`) and skips the verifier when nothing was
found.

## Roles

| Agent | Model | May write | Job |
| --- | --- | --- | --- |
| `planner` | opus | `.work/`, `docs/adr/` | Plan, acceptance criteria, test plan, review scope, risks |
| `test-engineer` | sonnet | test code | Failing tests first; a regression test per confirmed bug |
| `implementer` | opus | code | Make the tests pass by the `buzzdome-*` skills; fix CONFIRMED findings; commit |
| `code-reviewer` | opus | `.work/` | Correctness, invariants, conventions, test quality of a diff |
| `security-reviewer` | opus | `.work/` | Files and ZIPs, IPC, child processes, MCP roots, updates, CI |
| `ux-ui-reviewer` | sonnet | `.work/` | The windows in the browser preview: show flow, readability, layout, copy |
| `bug-hunter` | opus | `.work/` | Breaks the change by running it; every bug has a reproduction |
| `verifier` | opus | `.work/` | Confirms or rejects every finding, merges duplicates, ranks |
| `docs-keeper` | haiku | `docs/memory/`, feature matrix, spec status | Progress log, lessons, feature status; reports missing docs |

Why these settings (Claude Code subagents,
https://code.claude.com/docs/en/sub-agents):

- **Model.** The `model` field takes `sonnet`, `opus`, `haiku`, `fable`, a
  full model ID or `inherit`. `opus` goes where a wrong judgment is
  expensive: the plan everyone builds on, the code, the reviews, the
  verdicts. `sonnet` does the well-scoped work (tests from written
  criteria, walking screens), `haiku` the bookkeeping. Change a role's
  model in its file; `fable` is the alias for the hardest and longest
  tasks (https://code.claude.com/docs/en/model-config) if a role proves
  too weak.
- **Tools.** Each agent lists only the tools its job needs. Reviewers,
  the bug-hunter, the verifier and the planner have `Write` for their own
  report and a `PreToolUse` hook in their frontmatter that refuses a write
  outside `.work/` (and `docs/adr/` for the planner). They keep `Bash` to
  run tests and reproductions. `ux-ui-reviewer` inherits the session's
  tools minus `Edit`, so it can use the Playwright MCP tools, and has the
  `buzzdome-ui-change` skill preloaded for its word table.
- **Context.** A subagent starts with its own file as the system prompt
  plus the project instructions (`CLAUDE.md`, so `AGENTS.md` and the
  always-loaded memory), not the conversation. The delegation message must
  carry the slug, the files, the criteria and the skill to follow.

## Pipeline (`/feature`)

```mermaid
flowchart TD
    U[Request: spec ID or feature-matrix row] --> S{size}
    S -->|small fix| Q[test, fix, checks, /review]
    S -->|feature| P[planner<br/>plan.md + acceptance criteria]
    P --> T[test-engineer<br/>failing tests]
    T --> I[implementer<br/>buzzdome-* skill, make check green]
    I --> R{/review: reviewers by diff}
    R --> CR[code-reviewer]
    R --> BH[bug-hunter*]
    R --> SR[security-reviewer*]
    R --> UX[ux-ui-reviewer*]
    CR & BH & SR & UX --> V[verifier<br/>CONFIRMED / PLAUSIBLE / REJECTED]
    V -->|CONFIRMED critical or major<br/>round < 3| F[test-engineer: regression test<br/>implementer: fix<br/>code-reviewer: the fix only]
    F --> V
    V -->|clean or round = 3| D[handoff: docs-keeper]
    D --> PR[PR: Jakub reviews and merges]
    D -.->|hardware criteria| H[docs/hardware-test.md<br/>Jakub on the event laptop]
```

`*` only when the diff touches that reviewer's field.

CI runs the checks again (`.github/workflows/build.yml`). Agents never
approve their own work. Merging, the version and tags: `AGENTS.md`, Rules,
and `docs/releasing.md`.

## Files in `.work/<task-slug>/`

| File | Written by | Read by |
| --- | --- | --- |
| `plan.md` | planner | everyone |
| `findings-code.md`, `findings-security.md`, `findings-ux.md`, `findings-bugs.md` | reviewers, bug-hunter | verifier |
| `repro/` | bug-hunter | verifier, test-engineer |
| `screens/` | ux-ui-reviewer, `make layout` | verifier, Jakub |
| `verified-findings.md` | verifier | implementer, test-engineer, Jakub |

`.work/` is gitignored scratch space. What is worth keeping goes to
`docs/memory/` or `docs/` at handoff.

The finding format and the severities are in `docs/review-guide.md`. Each
agent's file ends with the report it returns: a status (`done`, `blocked`,
`needs-decision`), what it wrote, and the commands with their output. The
orchestrator keeps the reports, not the transcripts.

## Tools

- **Checks:** `make check` (what CI's check job runs) and `make agents`
  (settings JSON and hook tests); the `buzzdome-verify` skill says what
  each step catches.
- **Browser:** the preview with a mocked backend (`make preview`,
  `/preview.html?window=<director|host>&scene=<name>`). `.mcp.json`
  registers Playwright MCP (https://github.com/microsoft/playwright-mcp);
  the layout check (`make layout`) is the one Playwright script kept in
  the repository.
- **The real app:** `make e2e` on Linux (WebDriver through `tauri-driver`);
  Windows E2E only on CI.
- **Hooks** (`.claude/hooks/`, wired in `.claude/settings.json`): a speed
  bump, not a sandbox. A `PreToolUse` hook blocks a call by exiting 2
  (https://code.claude.com/docs/en/hooks), and hooks from settings run
  inside subagents too. `guard_bash.py` reads the words of each command
  and blocks destructive deletes, force pushes, pushing tags, making
  releases, force-adding ignored files and piping a download into a shell.
  `protect_files.py` blocks edits to secrets, lockfiles, `app/src/bindings`
  and the local third-party material `.gitignore` lists; with
  `--only <folder>...` (the read-only agents' frontmatter) it also refuses
  any path in the project outside those folders. Frontmatter hooks of a
  project agent run only in a trusted workspace, and no hook sees a write
  made through `Bash`. Both scripts need `python3` and block the call
  without it. `test_hooks.py` lists what each must block and let through;
  a hook change adds its case there.
- **Path rules** (`.claude/rules/`): the UI conventions, game-core and
  testing rules load only when an agent works with matching files, which
  keeps the always-loaded instructions short.

## Changing this setup

Edit the agent or skill file, keep its `description` saying when to use it
(Claude picks agents and skills by description), run `make agents`, and
update the tables above if a role, model or tool changed. A fact lives in
one place: rules in `AGENTS.md`, invariants in `docs/architecture.md`,
what to flag in `docs/review-guide.md`, steps in the skill; the others
link to it.
