// Starts the real Buzzdome app under tauri-driver and drives its windows
// as the quizmaster would. Each `App` gets its own data folder (sessions,
// settings, drafts), so tests never share a show, and a test can kill the
// app and start it again on the same folder to check a resume.
//
// The harness only ever stops processes it started, never a Buzzdome
// someone has open.
//
// Linux: the app's data folders follow the XDG variables, so each test's
// folder is all the app sees; safe on any machine. Needs `tauri-driver` and
// WebKitWebDriver on PATH, a virtual display (`xvfb-run -a npm run e2e`)
// and xdotool for the system's file picker.
//
// Windows: the app finds its folders through the OS, not the environment, so
// tests use the real app data folders (design.md, section 3) and wipe them
// between tests. They therefore run only on a throwaway GitHub-hosted CI
// machine, never on the event laptop or a self-hosted runner: every test
// file checks that first (machine.ts, setup.ts). Needs `tauri-driver` on PATH
// and the msedgedriver matching WebView2 named by NATIVE_DRIVER. The file
// picker test is Linux only.
//
// macOS has no WebDriver for its web view, so no E2E there.
//
// Both need an app built with `npm run tauri build -- --debug --no-bundle`
// (or BUZZDOME_APP naming one).

import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { translator, type StringKey } from "../src/i18n";
import { FIRST_STEP_PAUSE_MS, STEP_PAUSE_MS } from "../src/step-guard";
import type { GameView } from "../src/types";
import { assertTestMachine } from "./machine";
import { Session, WebDriverError, type ElementRef } from "./webdriver";

/** The app's own words for a string key, in the UI's default language. */
export const t = translator("cs");

const WINDOWS = process.platform === "win32";
export const APP = process.env.BUZZDOME_APP ?? fileURLToPath(new URL(`../../target/debug/buzzdome${WINDOWS ? ".exe" : ""}`, import.meta.url));
/** Where the app keeps its data on Windows (tauri.conf.json `identifier`, design.md section 3). */
const WINDOWS_DATA = WINDOWS ? [join(process.env.APPDATA ?? "", "cz.kodajek.quizshow"), join(process.env.LOCALAPPDATA ?? "", "cz.kodajek.quizshow")] : [];

/** How long a step may take to show before a test fails. */
const STEP_TIMEOUT_MS = 10_000;
/**
 * How long the app may take to show its Director once started. A first start
 * on empty app data makes a new web view profile, which a busy CI machine has
 * taken 36 s over (BF35); a step's budget is for an app already running.
 */
const LAUNCH_TIMEOUT_MS = 60_000;

/** Where a failed test keeps what the app showed (setup.ts); CI uploads it. */
export const OUTPUT = fileURLToPath(new URL("../e2e-output/", import.meta.url));

/** Thrown once the app has ended: waiting longer cannot change it. */
export class AppNotRunning extends Error {
  constructor() {
    super("the app is not running");
  }
}

/** The labels of the windows, as `app_windows.rs` names them. */
export type WindowLabel = "director" | "host";

/** A free TCP port on this machine. */
function freePort(): Promise<number> {
  return new Promise((done, fail) => {
    const server = createServer();
    server.unref();
    server.on("error", fail);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      server.close(() => (address && typeof address === "object" ? done(address.port) : fail(new Error("no port"))));
    });
  });
}

export function sleep(ms: number): Promise<void> {
  return new Promise((done) => setTimeout(done, ms));
}

/** Waits until `check` gives a value other than false, null or undefined, and gives it. */
export async function waitFor<T>(what: string, check: () => Promise<T | false | null | undefined>, timeoutMs = STEP_TIMEOUT_MS): Promise<T> {
  const until = Date.now() + timeoutMs;
  let last: unknown = null;
  for (;;) {
    try {
      const value = await check();
      if (value !== false && value !== null && value !== undefined) return value;
    } catch (error) {
      if (error instanceof AppNotRunning) throw error;
      last = error;
    }
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}${last ? `: ${String(last)}` : ""}`);
    await sleep(100);
  }
}

/**
 * A folder for one app's data, kept across a restart of that app. Named by its
 * real path, as the app names folders (`fs::canonicalize`): Windows may give the
 * temp folder by its short 8.3 name (`RUNNER~1`), which the app would write out in full.
 */
export function dataFolder(): string {
  return realpathSync.native(mkdtempSync(join(tmpdir(), "buzzdome-e2e-")));
}

/** Scripts the tests put into a page: catching errors, and answering the app's yes/no questions. */
const PAGE_SETUP = `
  if (!window.__e2e) {
    window.__e2e = { errors: [], answer: true, asked: [] };
    window.addEventListener("error", (event) => window.__e2e.errors.push(String(event.message)));
    window.addEventListener("unhandledrejection", (event) => window.__e2e.errors.push("unhandled: " + String(event.reason && (event.reason.message || JSON.stringify(event.reason)))));
    const consoleError = console.error.bind(console);
    console.error = (...args) => { window.__e2e.errors.push(args.map((a) => a && a.message ? a.message : typeof a === "string" ? a : JSON.stringify(a)).join(" ")); consoleError(...args); };
    // The app asks yes/no through the dialog plugin (confirm.ts): a system
    // dialog WebDriver cannot reach. The page's IPC is locked, but it sends
    // each call with fetch, so the tests answer that call here instead, and
    // keep what was asked.
    const fetchFromPage = window.fetch.bind(window);
    window.fetch = (input, init) => {
      const url = String(input && input.url ? input.url : input);
      if (/plugin%3Adialog%7Cmessage$/.test(url)) {
        const { message, buttons } = JSON.parse(init.body);
        window.__e2e.asked.push(message);
        // The plugin's ask() sends its Yes and No labels and reads back the one chosen.
        // The unsaved-changes question (confirmSave) sends Save, Don't save and Cancel:
        // going on answers Don't save, as the tests never mean to save there; not going on, Cancel.
        const three = buttons && buttons.YesNoCancelCustom;
        const [yes, no] = three ? [three[1], three[2]] : (buttons && buttons.OkCancelCustom) || ["Yes", "No"];
        const chosen = window.__e2e.answer ? yes : no;
        return Promise.resolve(new Response(JSON.stringify(chosen), { headers: { "Tauri-Response": "ok", "Content-Type": "application/json" } }));
      }
      return fetchFromPage(input, init);
    };
  }
  return true;
`;

export class App {
  /** The app a test drives now, for keeping what it showed when the test fails (setup.ts). */
  static running: App | null = null;
  /** The data folders apps were started on. */
  private static readonly launched = new Set<string>();
  private session: Session | null = null;
  private constructor(
    private readonly driver: ChildProcess,
    private readonly base: string,
    readonly data: string,
  ) {}

  /** Starts the app on `data` (a fresh folder unless given) and waits for the Director. */
  static async launch(data = dataFolder()): Promise<App> {
    assertTestMachine();
    // A test's first launch starts from empty app data; a later one on the same folder resumes from it.
    if (!App.launched.has(data)) wipeWindowsData();
    App.launched.add(data);
    const [port, nativePort] = [await freePort(), await freePort()];
    // On Linux the app keeps its data where the XDG variables say (design.md, section 3); point every such folder at `data`.
    const env = WINDOWS ? process.env : {
      ...process.env,
      HOME: data,
      XDG_DATA_HOME: join(data, "share"),
      XDG_CONFIG_HOME: join(data, "config"),
      XDG_CACHE_HOME: join(data, "cache"),
      // Codex's folder, which the app looks in before HOME's (ai.e2e.ts).
      CODEX_HOME: join(data, ".codex"),
      // No session bus: the single-instance check would otherwise hand the
      // launch over to a Buzzdome the user has open, and the test would
      // drive that one.
      DBUS_SESSION_BUS_ADDRESS: `unix:path=${join(data, "no-bus")}`,
    };
    const native = WINDOWS && process.env.NATIVE_DRIVER ? ["--native-driver", process.env.NATIVE_DRIVER] : [];
    const driver = spawn("tauri-driver", ["--port", String(port), "--native-port", String(nativePort), ...native], { env, stdio: ["ignore", "inherit", "inherit"] });
    const app = new App(driver, `http://127.0.0.1:${port}`, data);
    App.running = app;
    try {
      await waitFor("tauri-driver", () => fetch(`${app.base}/status`).then((r) => r.ok), 20_000);
      app.session = await Session.start(app.base, { browserName: "wry", "tauri:options": { application: APP } });
      await app.window("director", LAUNCH_TIMEOUT_MS);
      await app.$("button", LAUNCH_TIMEOUT_MS);
    } catch (error) {
      await app.keepLaunch(error);
      // Nothing of a launch that failed half-way stays running.
      await app.crash();
      throw error;
    }
    return app;
  }

  get page(): Session {
    if (!this.session) throw new AppNotRunning();
    return this.session;
  }

  /** Whether the app's session is still open, so its windows can be read. */
  get alive(): boolean {
    return this.session !== null;
  }

  /**
   * Keeps what a launch that failed got to: each window's handle, URL, title
   * and screenshot, and the app's log file, in OUTPUT. Best effort: whatever
   * cannot be read is noted and the rest kept.
   */
  private async keepLaunch(error: unknown): Promise<void> {
    const folder = join(OUTPUT, `launch-${Date.now()}`);
    mkdirSync(folder, { recursive: true });
    const notes = [`launch failed: ${String(error)}`];
    try {
      const handles = this.session ? await this.session.windowHandles() : [];
      notes.push(this.session ? `windows: ${handles.length}` : "no WebDriver session");
      for (const [index, handle] of handles.entries()) {
        try {
          await this.page.switchToWindow(handle);
          const where = await this.page.execute<string>("return location.href + ' ' + (window.__TAURI_INTERNALS__?.metadata?.currentWindow?.label ?? '?');");
          notes.push(`${handle}: ${where}, title "${await this.page.title()}"`);
          writeFileSync(join(folder, `window-${index}.png`), Buffer.from(await this.page.screenshot(), "base64"));
        } catch (reading) {
          notes.push(`${handle}: ${String(reading)}`);
        }
      }
    } catch (reading) {
      notes.push(`windows: ${String(reading)}`);
    }
    const log = join(appLogFolder(this.data), "buzzdome.log");
    if (existsSync(log)) copyFileSync(log, join(folder, "buzzdome.log"));
    else notes.push(`no log at ${log}`);
    writeFileSync(join(folder, "launch.txt"), `${notes.join("\n")}\n`);
  }

  /** Switches to the window labelled `label` (the Director or the projector), set up for the tests. */
  async window(label: WindowLabel, timeoutMs = STEP_TIMEOUT_MS): Promise<void> {
    const found = await waitFor(`the ${label} window`, async () => {
      for (const handle of await this.page.windowHandles()) {
        await this.page.switchToWindow(handle);
        const current = await this.page.execute<string | null>("return window.__TAURI_INTERNALS__?.metadata?.currentWindow?.label ?? null;");
        if (current === label) return handle;
      }
      return null;
    }, timeoutMs);
    await this.page.switchToWindow(found);
    await this.page.execute(PAGE_SETUP);
  }

  /** Runs `work` in the window `label`, then goes back to the Director. */
  async inWindow<T>(label: WindowLabel, work: () => Promise<T>): Promise<T> {
    await this.window(label);
    try {
      return await work();
    } finally {
      if (label !== "director") await this.window("director");
    }
  }

  /** The first element `css` matches that is shown, waiting for one. */
  $(css: string, timeoutMs = STEP_TIMEOUT_MS): Promise<ElementRef> {
    return waitFor(`an element ${css}`, async () => {
      for (const element of await this.page.findAll(css)) {
        if (await this.page.displayed(element)) return element;
      }
      return null;
    }, timeoutMs);
  }

  /** How many shown elements `css` matches now. */
  async count(css: string): Promise<number> {
    let shown = 0;
    for (const element of await this.page.findAll(css)) if (await this.page.displayed(element)) shown++;
    return shown;
  }

  /** The text of the page's body, as shown. */
  async bodyText(): Promise<string> {
    return this.page.text(await this.$("body"));
  }

  /** Waits until the page shows `text`. */
  async seeText(text: string, timeoutMs = STEP_TIMEOUT_MS): Promise<void> {
    await waitFor(`the text "${text}"`, async () => (await this.bodyText()).includes(text), timeoutMs);
  }

  /** The shown button whose text contains `label` (a string key's text, or text as is). */
  async button(label: StringKey | { text: string }): Promise<ElementRef> {
    const text = typeof label === "string" ? t(label) : label.text;
    const literal = text.includes('"') ? `'${text}'` : `"${text}"`;
    // A button labelled exactly so comes first: "-1" is not "-10".
    const xpaths = [`//button[normalize-space(.) = ${literal}]`, `//button[contains(normalize-space(.), ${literal})]`];
    return waitFor(`a button "${text}"`, async () => {
      for (const xpath of xpaths) {
        for (const element of await this.page.findAllXPath(xpath)) {
          if ((await this.page.displayed(element)) && (await this.page.enabled(element))) return element;
        }
      }
      return null;
    });
  }

  async hasButton(label: StringKey): Promise<boolean> {
    const literal = `"${t(label)}"`;
    for (const element of await this.page.findAllXPath(`//button[contains(normalize-space(.), ${literal})]`)) {
      if (await this.page.displayed(element)) return true;
    }
    return false;
  }

  /** Whether a shown button with `label` can be pressed now: the command panel keeps a step's buttons, greyed out while the step does not offer them. */
  async offersButton(label: StringKey): Promise<boolean> {
    const literal = `"${t(label)}"`;
    for (const element of await this.page.findAllXPath(`//button[contains(normalize-space(.), ${literal})]`)) {
      if ((await this.page.displayed(element)) && (await this.page.enabled(element))) return true;
    }
    return false;
  }

  async press(label: StringKey | { text: string }): Promise<void> {
    await this.page.click(await this.button(label));
  }

  /**
   * Opens the quiz editor from the Director and answers what it asks first:
   * a new quiz called `newTitle` when given, else the quiz left open, or a
   * new untitled one when none is.
   */
  async openEditor(newTitle?: string): Promise<void> {
    await this.press("quizEditor");
    await this.$(".quiz-start-dialog");
    if (newTitle === undefined && (await this.count(".quiz-start-dialog .continue")) > 0) {
      await this.page.click(await this.$(".quiz-start-dialog .continue"));
    } else {
      if (newTitle) await this.page.type(await this.$(".new-quiz-form input"), newTitle);
      await this.press("createQuiz");
    }
    await waitFor("the start dialog to close", async () => (await this.count(".quiz-start-dialog")) === 0);
  }

  /**
   * Presses a step button (Next, Right, ...) as a person would: not within
   * `STEP_PAUSE_MS` of the last step, which the Director drops as a double
   * press (step-guard.ts).
   */
  async step(label: StringKey | { text: string }): Promise<void> {
    await this.stepPause();
    await this.press(label);
  }

  /**
   * Presses a switch (Blackout, Hold, media Pause, a joker) as a person
   * would: not within `STEP_PAUSE_MS` of the last flip, which the Director
   * drops as a double click (step-guard.ts `flip`).
   */
  async flip(label: StringKey | { text: string }): Promise<void> {
    await sleep(STEP_PAUSE_MS + 100);
    await this.press(label);
  }

  /** Presses the quizmaster's `keys` in the Director, after the step pause as `step` does. */
  async stepKeys(...keys: string[]): Promise<void> {
    await this.stepPause();
    await this.page.keys(keys);
  }

  /**
   * Waits until the Director shows the show's current step, then for the
   * step pause: the guard counts the pause from when the window shows a step
   * (`StepGuard.shown`), which on a busy machine can be well after the
   * backend took it, and holds a show's first step longer
   * (`FIRST_STEP_PAUSE_MS`, the Director's `data-first-step`). Before a step
   * that does not come from the Director's buttons or keys too, such as a
   * key of the receiver's remote.
   */
  async stepPause(): Promise<void> {
    const view = await this.view();
    let first = false;
    if (view) {
      await waitFor(`the Director to show step ${view.stepNo}`, async () => {
        const shown = await this.page.execute<{ step: string | null; first: boolean }>(
          "const director = document.querySelector('.director'); return { step: director?.dataset.step ?? null, first: director?.dataset.firstStep !== undefined };",
        );
        first = shown.first;
        return shown.step !== null && Number(shown.step) >= view.stepNo;
      });
    }
    await sleep((first ? FIRST_STEP_PAUSE_MS : STEP_PAUSE_MS) + 100);
  }

  /**
   * Clicks the element `css` finds once it is scrolled to the middle of its
   * scroll box: WebKit's driver does not scroll a box inside the page, so
   * an element at its edge (a row under a tall launch check) is refused.
   */
  async clickInView(css: string): Promise<void> {
    const element = await this.$(css);
    await this.page.execute("arguments[0].scrollIntoView({ block: 'center' });", [element]);
    await this.page.click(element);
  }

  /** Clicks the Director tab named by `label`. */
  async tab(label: StringKey): Promise<void> {
    await this.page.click(await this.$(`[role=tab]:nth-child(${await this.tabIndex(label)})`));
  }

  private async tabIndex(label: StringKey): Promise<number> {
    const tabs = await this.page.findAll("[role=tab]");
    // The setup tabs hide their names in a narrow window but keep them as their aria-label.
    for (let i = 0; i < tabs.length; i++) {
      const name = (await this.page.attribute(tabs[i], "aria-label")) ?? (await this.page.text(tabs[i])).trim();
      if (name === t(label)) return i + 1;
    }
    throw new Error(`no tab ${t(label)}`);
  }

  /** Calls a backend command as the page would, and gives its answer. */
  invoke<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
    return this.page.executeAsync<{ ok: T } | { error: unknown }>(
      `const done = arguments[arguments.length - 1];
       window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1]).then((ok) => done({ ok }), (error) => done({ error }));`,
      [command, args],
    ).then((answer) => {
      if ("error" in answer) throw new Error(`${command}: ${JSON.stringify(answer.error)}`);
      return answer.ok;
    });
  }

  /** The show as the backend has it now (`get_view`). */
  view(): Promise<GameView | null> {
    return this.invoke<GameView | null>("get_view");
  }

  /** Waits until the show's view passes `check`. */
  async waitView(what: string, check: (view: GameView) => boolean, timeoutMs = STEP_TIMEOUT_MS): Promise<GameView> {
    return waitFor(what, async () => {
      const view = await this.view();
      return view && check(view) ? view : null;
    }, timeoutMs);
  }

  /** How the tests answer the app's next yes/no questions. */
  async answerQuestions(yes: boolean): Promise<void> {
    await this.page.execute("window.__e2e.answer = arguments[0]; return true;", [yes]);
  }

  /** The questions the app asked in this window so far. */
  asked(): Promise<string[]> {
    return this.page.execute("return window.__e2e.asked;");
  }

  /** Errors the current window logged or threw since the tests set it up. */
  errors(): Promise<string[]> {
    return this.page.execute("return window.__e2e ? window.__e2e.errors : [];");
  }

  /** Fails if a window logged an error, or a part of it failed to render. */
  async assertHealthy(): Promise<void> {
    for (const label of ["director", "host"] as const) {
      const handles = await this.page.windowHandles();
      if (label === "host" && handles.length < 2) continue;
      await this.inWindow(label, async () => {
        const errors = await this.errors();
        if (errors.length > 0) throw new Error(`the ${label} window logged errors:\n${errors.join("\n")}`);
        const failed = await this.count(".render-failed, .host-failed");
        if (failed > 0) throw new Error(`a part of the ${label} window failed to render:\n${await this.bodyText()}`);
      });
    }
  }

  /**
   * Clicks every shown, enabled button under `scope` once, as a curious
   * quizmaster would, except those whose text or title holds the words of
   * one of `skip`. After each click the Director must still
   * render, log no error and the backend must still answer. Gives what was
   * clicked, by label. Fails when nothing shown matches `scope`: a scope
   * that no longer matches (a class renamed) would otherwise pass without a
   * click. A scope that is there may hold no button to press.
   */
  async clickEverything(scope: string, skip: (StringKey | { text: string })[] = []): Promise<string[]> {
    const skipped = skip.map((label) => (typeof label === "string" ? t(label) : label.text));
    const clicked = new Set<string>();
    // A button drawn anew while the driver lists or reads it (the Receiver tab's list of buzzers heard).
    const redrawn = (error: unknown) => error instanceof WebDriverError && error.error === "stale element reference";
    // A scope may hold no button (a tab with only a hint), but it must be there.
    await waitFor(`the scope ${scope} of the button crawl`, async () => (await this.count(scope)) > 0);
    for (let round = 0; round < 300; round++) {
      let target: { element: ElementRef; label: string } | null = null;
      // A button this round could not read, which the next round lists again.
      let unread = false;
      let buttons: ElementRef[];
      try {
        buttons = await this.page.findAll(`${scope} button`);
      } catch (error) {
        if (!redrawn(error)) throw error;
        continue;
      }
      for (let i = 0; i < buttons.length && !target; i++) {
        const element = buttons[i];
        let text: string;
        let title: string;
        try {
          if (!(await this.page.displayed(element)) || !(await this.page.enabled(element))) continue;
          text = (await this.page.text(element)).trim();
          title = (await this.page.attribute(element, "title")) ?? (await this.page.attribute(element, "aria-label")) ?? "";
        } catch (error) {
          if (!redrawn(error)) throw error;
          unread = true;
          continue;
        }
        const label = `${text || title || "(no label)"} #${i}`;
        if (clicked.has(label) || skipped.some((s) => text.includes(s) || title.includes(s))) continue;
        target = { element, label };
      }
      if (!target && unread) continue;
      if (!target) return [...clicked];
      clicked.add(target.label);
      try {
        await this.page.click(target.element);
      } catch (error) {
        // The page changed under the click (the button went away): try the next one.
        if (!(error instanceof WebDriverError)) throw error;
        continue;
      }
      await sleep(150);
      const errors = await this.errors();
      if (errors.length > 0) throw new Error(`clicking "${target.label}" logged errors:\n${errors.join("\n")}`);
      if ((await this.count(".render-failed")) > 0) throw new Error(`clicking "${target.label}" broke a part of the window:\n${await this.bodyText()}`);
      await waitFor(`the backend after clicking "${target.label}"`, async () => (await this.view(), true), 5_000);
    }
    throw new Error(`more than 300 buttons under ${scope}`);
  }

  /**
   * Answers the system file picker the app opened with `path`, as a person
   * typing it would: the picker is the desktop's own window, so this goes
   * through the X server (`xdotool`).
   */
  async pickFile(path: string): Promise<void> {
    const xdotool = (...args: string[]) => spawnSync("xdotool", args, { encoding: "utf8" });
    const PICKER = "^(Open|Save|Otevřít|Uložit)( File| soubor)?$";
    const open = () => xdotool("search", "--onlyvisible", "--name", PICKER).stdout.trim().split("\n").filter(Boolean).pop() ?? null;
    const picker = await waitFor("the file picker", async () => open());
    // Ctrl+L opens the location field, which takes a whole path. The field
    // appears a moment later, and nothing outside the picker shows when; so
    // each try gives it longer, and a try counts once the picker has closed.
    for (const settle of [300, 1_000, 3_000]) {
      xdotool("windowfocus", "--sync", picker);
      xdotool("key", "--clearmodifiers", "ctrl+l");
      await sleep(settle);
      xdotool("key", "--clearmodifiers", "ctrl+a");
      xdotool("type", "--clearmodifiers", "--delay", "5", path);
      xdotool("key", "--clearmodifiers", "Return");
      try {
        await waitFor("the file picker to close", async () => open() === null, 5_000);
        return;
      } catch {
        // The path went elsewhere: try again, waiting longer for the field.
      }
    }
    throw new Error(`the file picker did not take ${path}`);
  }

  /** Ends the app as the quizmaster would. */
  async quit(): Promise<void> {
    try {
      await this.session?.end();
    } catch (error) {
      if (!(error instanceof WebDriverError)) throw error;
    }
    this.session = null;
    await this.stopDriver();
  }

  /** The folders the app keeps its data in: its sessions, settings and drafts. */
  get storage(): string[] {
    return WINDOWS ? WINDOWS_DATA : [this.data];
  }

  /** Kills the app at once, as a crash or a power cut would; its data stays. */
  async crash(): Promise<void> {
    if (WINDOWS) killWindowsTree(this.driver.pid, "buzzdome.exe");
    else killApp(this.data);
    this.session = null;
    await this.stopDriver();
  }

  private async stopDriver(): Promise<void> {
    // On Windows the driver's children (msedgedriver, the app and its web
    // view) go with it; killing the driver alone would leave them running.
    if (WINDOWS) killWindowsTree(this.driver.pid);
    // A child killed by a signal keeps `exitCode` null.
    if (this.driver.exitCode === null && this.driver.signalCode === null) {
      const exited = new Promise((done) => this.driver.once("exit", done));
      this.driver.kill();
      await exited;
    }
    // The app and its web view processes take a moment to close after the
    // session ends, and write their caches meanwhile; the next launch or
    // `forget` must not race them.
    const until = Date.now() + 15_000;
    while (!WINDOWS && appRunning(this.data) && Date.now() < until) await sleep(200);
    if (!WINDOWS && appRunning(this.data)) killApp(this.data);
  }

  /** Removes the app's data folder; for after the last restart. */
  forget(): void {
    // The web view may still be writing its cache for a moment after the app ended.
    rmSync(this.data, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    wipeWindowsData();
  }
}

/**
 * The app's processes: every process started with this data folder, which
 * includes the web view's own processes (they outlive a killed app and keep
 * writing its caches), and never a Buzzdome the tests did not start.
 */
function appProcesses(data: string): number[] {
  const mark = `XDG_DATA_HOME=${join(data, "share")}\0`;
  const found: number[] = [];
  for (const entry of readdirSync("/proc")) {
    const pid = Number(entry);
    if (!Number.isInteger(pid) || pid === process.pid) continue;
    try {
      if (readFileSync(`/proc/${pid}/environ`, "latin1").includes(mark)) found.push(pid);
    } catch {
      // Gone already, or not ours to read.
    }
  }
  return found;
}

function appRunning(data: string): boolean {
  return appProcesses(data).length > 0;
}

function killApp(data: string): void {
  for (const pid of appProcesses(data)) {
    try {
      process.kill(pid, "SIGKILL");
    } catch {
      // Gone already.
    }
  }
}

/**
 * The folder of the app's log file (`app_log.rs`): Tauri's `app_log_dir`, the
 * app's LocalAppData folder on Windows and its XDG data folder on Linux.
 */
function appLogFolder(data: string): string {
  return join(WINDOWS ? WINDOWS_DATA[1] : join(data, "share", "cz.kodajek.quizshow"), "logs");
}

/** Empties the real app data on Windows, which only a CI machine's tests use (see the header). */
function wipeWindowsData(): void {
  for (const folder of WINDOWS_DATA) rmSync(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

/**
 * Kills, on Windows, the processes started under `root` (the driver this
 * harness spawned) with all their children; with `name`, only the ones of
 * that name. Never a process from outside that tree.
 */
function killWindowsTree(root: number | undefined, name?: string): void {
  if (root === undefined) return;
  const listing = spawnSync("powershell", ["-NoProfile", "-Command", "Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name | ConvertTo-Json -Compress"], { encoding: "utf8" });
  const processes = JSON.parse(listing.stdout || "[]") as { ProcessId: number; ParentProcessId: number; Name: string }[];
  const tree = new Set([root]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const p of processes) {
      if (!tree.has(p.ProcessId) && tree.has(p.ParentProcessId)) {
        tree.add(p.ProcessId);
        grew = true;
      }
    }
  }
  const targets = name ? processes.filter((p) => tree.has(p.ProcessId) && p.Name.toLowerCase() === name).map((p) => p.ProcessId) : [root];
  for (const pid of targets) spawnSync("taskkill", ["/F", "/T", "/PID", String(pid)]);
}
