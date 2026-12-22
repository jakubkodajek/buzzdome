// The buzzer receiver in the real app, simulated: the debug build talks to a
// fake Enjoy 303S receiver (crates/buzzers/src/fake_receiver.rs) that this
// test serves over TCP (`BUZZDOME_FAKE_RECEIVER`). Everything above the USB
// device is real: automatic detection, the receiver thread, the 303S
// protocol, the show. The test plugs the receiver in and out, presses
// buttons with the buzzers' own timers, presses the quizmaster's remote, picks
// the buzzers' colours, and reads the colours the app sends.

import { createServer, type Server, type Socket } from "node:net";
import { createInterface } from "node:readline";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import type { Button, GameView, ReceiverInfo, RemoteKey } from "../src/types";
import { App, sleep, t, waitFor } from "./harness";

/** How long a key of the remote sent again counts as the same press (crates/buzzers/src/edge.rs). */
const REMOTE_REPEAT_MS = 700;

/** The fake receiver's other end: commands to it, and the colours the app wrote. */
class FakeReceiver {
  private socket: Socket | null = null;
  /** Each buzzer's colour as the app last wrote it (the `Light` whose default colour it is, or null). */
  readonly lights = new Map<number, string | null>();
  /** Each buzzer's colour as the app last wrote it, as `#rrggbb`. */
  readonly colours = new Map<number, string>();
  /** Every light the app wrote to each buzzer, in order. */
  readonly written = new Map<number, (string | null)[]>();
  readonly errors: string[] = [];
  private constructor(private readonly server: Server) {
    server.on("connection", (socket) => {
      this.socket = socket;
      // An app that quits or restarts resets the connection (ECONNRESET on Windows); it connects again.
      // readline passes the socket's errors on to its own listeners, so both take them.
      socket.on("error", () => socket.destroy());
      const lines = createInterface({ input: socket });
      lines.on("error", () => lines.close());
      lines.on("line", (line) => {
        const message = JSON.parse(line) as { lights?: { buzzer: number; light: string | null; colour: string }[]; error?: string };
        for (const lit of message.lights ?? []) {
          this.lights.set(lit.buzzer, lit.light);
          this.colours.set(lit.buzzer, lit.colour);
          this.written.set(lit.buzzer, [...(this.written.get(lit.buzzer) ?? []), lit.light]);
        }
        if (message.error) this.errors.push(message.error);
      });
    });
  }

  static async open(): Promise<FakeReceiver> {
    const server = createServer();
    await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
    return new FakeReceiver(server);
  }

  get address(): string {
    const address = this.server.address();
    if (!address || typeof address !== "object") throw new Error("not listening");
    return `127.0.0.1:${address.port}`;
  }

  /** Sends `commands` in one write, so the fake receiver takes them at the same moment. */
  private async send(...commands: object[]): Promise<void> {
    // The app connects a moment after it starts, and again after a restart.
    const socket = await waitFor("the app to connect to the fake receiver", async () => (this.socket && !this.socket.destroyed ? this.socket : null));
    socket.write(commands.map((command) => `${JSON.stringify(command)}\n`).join(""));
  }

  plug(on: boolean): Promise<void> {
    return this.send({ plug: on });
  }

  /** A press of `button` on `buzzer`, `timer` being the buzzer's own response time. */
  press(buzzer: number, button: Button, timer = 0): Promise<void> {
    return this.send({ press: { buzzer, button, timer } });
  }

  /** Presses made at the same moment, in the order the radio delivers them. */
  pressTogether(...presses: { buzzer: number; button: Button; timer: number }[]): Promise<void> {
    return this.send(...presses.map((press) => ({ press })));
  }

  /** A press of `key` on the quizmaster's remote (`RemoteKey`). */
  remote(key: RemoteKey): Promise<void> {
    return this.send({ remote: key });
  }

  close(): Promise<void> {
    this.socket?.destroy();
    return new Promise((done) => this.server.close(() => done()));
  }
}

let fake: FakeReceiver;
let app: App;

const info = () => app.invoke<ReceiverInfo>("receiver_info");
const connected = async () => (await info()).status?.kind === "connected";
const player = (view: GameView, buzzer: number) => view.players.find((p) => p.buzzer === buzzer);
/**
 * Lets a fastest-finger round run for `timer` ms and a little more: the app drops a buzz whose own timer
 * is longer than the round has run, give or take `ROUND_SLACK_MS`, as one pressed before the round
 * (crates/buzzers receiver.rs `is_stale`).
 */
const roundRuns = (timer: number) => sleep(timer + 100);

/**
 * Waits until `buzzers` light ready. The app sends the receiver thread the round's mode before the
 * lights (lib.rs `light_buzzers`), so from then on it takes the round's presses: one sent as soon as
 * the view says the clock runs can reach it before, in the step before's mode.
 */
const buzzersReady = (...buzzers: number[]) =>
  waitFor(`buzzers ${buzzers.join(", ")} ready`, async () => buzzers.every((buzzer) => fake.lights.get(buzzer) === "ready"));

beforeAll(async () => {
  fake = await FakeReceiver.open();
  // Only the debug build reads it (hardware.rs); the E2E tests run that one.
  process.env.BUZZDOME_FAKE_RECEIVER = fake.address;
  app = await App.launch();
});

afterAll(async () => {
  await app?.quit();
  app?.forget();
  delete process.env.BUZZDOME_FAKE_RECEIVER;
  await fake?.close();
});

describe("a simulated buzzer receiver", () => {
  test("is found by itself once plugged in, and the Receiver tab says so", async () => {
    expect(await connected()).toBe(false);
    await fake.plug(true);
    await waitFor("the receiver found", connected, 15_000);
    const status = (await info()).status;
    expect(status).toMatchObject({ kind: "connected", device: { vendorId: 0x10c4, productId: 0x1819 } });
    // Set up, the receiver gets every buzzer dark.
    await waitFor("all 64 buzzers set to off", async () => fake.lights.size === 64 && [...fake.lights.values()].every((light) => light === "off"));
    await app.tab("tabReceiver");
    await app.seeText("Fake 303S receiver");
    await app.assertHealthy();
  });

  test("its buzzers join the show, answer, and are listed as heard", async () => {
    await app.press("demoQuiz");
    await app.waitView("the lobby", (v) => v.phase.phase === "lobby");
    for (const buzzer of [3, 7, 12]) await fake.press(buzzer, "big");
    await app.waitView("three players from the receiver", (v) => [3, 7, 12].every((buzzer) => player(v, buzzer)));
    expect((await info()).buzzers.map((seen) => seen.buzzer)).toEqual(expect.arrayContaining([3, 7, 12]));

    await app.step("next");
    await app.waitView("the first slide", (v) => v.slideIndex === 0);
    // One Next shows the question with its clock running.
    await app.step("next");
    await app.waitView("the first question running", (v) => v.slideIndex === 1 && v.phase.phase === "question" && v.phase.step === "running");
    // Everyone may answer: their buzzers light up as ready.
    await waitFor("the players' buzzers ready", async () => [3, 7, 12].every((buzzer) => fake.lights.get(buzzer) === "ready"));
    await fake.press(3, "b");
    await fake.press(7, "a");
    await app.waitView("two answers", (v) => v.answeredCount === 2);
    await fake.press(12, "b");
    await app.waitView("the question closed by the last answer", (v) => v.phase.phase === "question" && v.phase.step === "closed");
    await app.step("next");
    // The reveal shows each player right or wrong on their buzzer.
    await waitFor("right and wrong on the buzzers", async () => fake.lights.get(3) === "correct" && fake.lights.get(7) === "wrong" && fake.lights.get(12) === "correct");
    expect(fake.errors).toEqual([]);
  });

  test("fastest finger goes by the buzzers' own timers, not by when the presses arrive", async () => {
    // Slide 8 of the demo quiz is a fastest-finger question for the big button.
    await app.tab("tabQuestions");
    await app.clickInView(".slide-grid tbody tr:nth-child(8) td:nth-child(1)");
    await app.answerQuestions(true);
    // The jump shows the question with its clock running; the buzzers go dark, then ready, so their timers start together.
    await app.step("goToSelected");
    await app.waitView("slide 8 running", (v) => v.slideIndex === 7 && v.phase.phase === "question" && v.phase.step === "running");
    await buzzersReady(7, 12);
    // Buzzer 7 delivered second, but pressed sooner by its own clock. The receiver delivers presses made
    // at the same moment within the app's timer window (`ReceiverConfig::timer_window`), so they go together.
    await roundRuns(400);
    await fake.pressTogether({ buzzer: 12, button: "big", timer: 400 }, { buzzer: 7, button: "big", timer: 150 });
    const buzzed = await app.waitView("a buzz", (v) => v.phase.phase === "question" && v.phase.step === "buzzed");
    expect(buzzed.buzzed).toBe(7);
    await waitFor("buzzer 7 lit as first", async () => fake.lights.get(7) === "first");

    // Buzzer 12 pressed with it, so it waits its turn (BZ-23), lit as waiting: yellow by default.
    await waitFor("buzzer 12 waiting its turn", async () => fake.lights.get(12) === "waiting" && fake.colours.get(12) === "#ffff00");
    expect((await app.view())!.buzzes.map((b) => [b.buzzer, b.state])).toEqual([
      [7, "answering"],
      [12, "waiting"],
    ]);

    // Wrong: buzzer 7 shows it (until the question ends, game.rs `light_of`) and buzzer 12 answers, the clock still stopped.
    await app.step("wrong");
    const turn = await app.waitView("buzzer 12's turn", (v) => v.phase.phase === "question" && v.phase.step === "buzzed" && v.buzzed === 12);
    expect(turn.clock?.running).toBe(false);
    await waitFor("buzzer 7 shown wrong and 12 first", async () => fake.lights.get(7) === "wrong" && fake.lights.get(12) === "first");
    // Wrong again: nobody waits, so the clock goes on, and buzzer 7's next press does nothing.
    await app.step("wrong");
    await app.waitView("the clock running again", (v) => v.phase.phase === "question" && v.phase.step === "running");
    await fake.press(7, "big", 10);
    await roundRuns(500);
    await fake.press(3, "big", 500);
    const next = await app.waitView("the next buzz", (v) => v.phase.phase === "question" && v.phase.step === "buzzed");
    expect(next.buzzed).toBe(3);
    await app.step("right");
    await app.waitView("the answer revealed", (v) => v.phase.phase === "question" && v.phase.step === "revealed");
    await app.assertHealthy();
  });

  test("pulled out mid-show and plugged in again, it gets its colours back and plays on", async () => {
    // The lights reach the receiver a moment after the view: these are the revealed question's, buzzer 3 having won it.
    const revealed = () => fake.lights.get(3) === "correct" && [7, 12].every((buzzer) => fake.lights.get(buzzer) === "locked");
    await waitFor("the result's colours", async () => revealed());
    await fake.plug(false);
    await waitFor("the receiver gone", async () => !(await connected()), 15_000);
    const players = (await app.view())!.players.length;
    // A press while it is out reaches no one.
    await fake.press(40, "big");
    fake.lights.clear();
    await fake.plug(true);
    await waitFor("the receiver back", connected, 15_000);
    // The receiver forgot its colours: the app sets them again.
    await waitFor("the colours back", async () => revealed(), 15_000);
    expect((await app.view())!.players.length).toBe(players);
    await app.step("next");
    await app.waitView("the show going on", (v) => v.slideIndex > 7);
    expect(fake.errors).toEqual([]);
    await app.assertHealthy();
  });

  test("the quizmaster's remote steps the show, judges a fastest finger and shows the leaderboard", async () => {
    // Slide 9 started as it was shown, and a question in play cannot be left: restarted, it waits for Next.
    await app.answerQuestions(true);
    await app.step("restartQuestion");
    await app.waitView("slide 9 waiting", (v) => v.slideIndex === 8 && v.phase.phase === "question" && v.phase.step === "ready");
    // Back from the slide after the fastest finger: it comes back answered, keeps its scores and takes no presses.
    const before = await app.waitView("a way back to slide 8", (v) => v.previousSlide === 7);
    const scores = before.players.map((p) => [p.buzzer, p.score]);
    await app.stepPause();
    await fake.remote("back");
    const back = await app.waitView("slide 8 again, answered", (v) => v.slideIndex === 7 && v.phase.phase === "question" && v.phase.step === "revealed");
    expect(back.players.map((p) => [p.buzzer, p.score])).toEqual(scores);
    await fake.press(12, "big", 100);
    // Power does nothing unless the quizmaster chooses otherwise.
    await fake.remote("power");
    await app.stepPause();
    expect(await app.view()).toMatchObject({ slideIndex: 7, buzzed: back.buzzed, phase: { phase: "question", step: "revealed" } });
    await fake.remote("forward");
    await app.waitView("slide 9 again, running", (v) => v.slideIndex === 8 && v.phase.phase === "question" && v.phase.step === "running");

    // A new show, for a fastest finger nobody has answered yet.
    await app.press("endShow");
    await waitFor("the show ended", async () => (await app.view()) === null);
    await app.press("demoQuiz");
    await app.waitView("the lobby", (v) => v.phase.phase === "lobby");
    for (const buzzer of [3, 7]) await fake.press(buzzer, "big");
    await app.waitView("two players from the receiver", (v) => [3, 7].every((buzzer) => player(v, buzzer)));
    await buzzersReady(3, 7);
    // Straight from the lobby, where the buzzers are lit ready.
    await app.tab("tabQuestions");
    await app.clickInView(".slide-grid tbody tr:nth-child(8) td:nth-child(1)");
    fake.written.clear();
    await app.step("goToSelected");
    // The question's clock starts as the jump shows it.
    await app.waitView("slide 8 running", (v) => v.slideIndex === 7 && v.phase.phase === "question" && v.phase.step === "running");
    // Dark first, as the lobby lit them ready, so that ready is the round's and starts their timers. They
    // were ready before the jump, so wait for the writes, never for the light.
    const writes = () => [3, 7].map((buzzer) => JSON.stringify(fake.written.get(buzzer) ?? []));
    await waitFor("buzzers 3 and 7 dark, then ready", async () => writes().every((w) => w === JSON.stringify(["off", "ready"])));
    // Next on the remote does not end the running question, as a second press by mistake would.
    await app.stepPause();
    await fake.remote("centre");
    await app.stepPause();
    expect(await app.view()).toMatchObject({ phase: { phase: "question", step: "running" } });
    // ...and says so, rather than doing nothing; the notes are closed so they cover no button later.
    await app.seeText(t("remoteNextNoEnd"));
    while ((await app.count(".toast-close")) > 0) await app.page.click(await app.$(".toast-close"));

    await roundRuns(150);
    await fake.press(7, "big", 150);
    await app.waitView("buzzer 7 buzzed", (v) => v.phase.phase === "question" && v.phase.step === "buzzed" && v.buzzed === 7);
    await app.stepPause();
    await fake.remote("cross");
    await app.waitView("the clock running again", (v) => v.phase.phase === "question" && v.phase.step === "running");
    await waitFor("buzzer 7 shown wrong", async () => fake.lights.get(7) === "wrong");
    await roundRuns(300);
    await fake.press(3, "big", 300);
    await app.waitView("buzzer 3 buzzed", (v) => v.phase.phase === "question" && v.phase.step === "buzzed" && v.buzzed === 3);
    await app.stepPause();
    await fake.remote("tick");
    const judged = await app.waitView("the answer revealed", (v) => v.phase.phase === "question" && v.phase.step === "revealed");
    expect(player(judged, 3)!.score).toBeGreaterThan(0);
    await waitFor("buzzer 3 shown correct", async () => fake.lights.get(3) === "correct");

    await app.stepPause();
    await fake.remote("trophy");
    await app.waitView("the leaderboard shown", (v) => v.leaderboardVisible);
    // The same key again within REMOTE_REPEAT_MS counts once, as the receiver resends keys.
    await sleep(REMOTE_REPEAT_MS + 100);
    await fake.remote("trophy");
    await app.waitView("the leaderboard hidden", (v) => !v.leaderboardVisible);
    expect(fake.errors).toEqual([]);
    await app.assertHealthy();
  });

  test("the quizmaster's colours reach the buzzers: black turns off a buzzer that answered", async () => {
    await app.press("endShow");
    await waitFor("the show ended", async () => (await app.view()) === null);
    // Picked in the Receiver tab, for every quiz: a colour from the row is chosen at once.
    await app.tab("tabReceiver");
    const pick = async (light: "lightAnswered" | "lightReady", colour: "colorBlack") => {
      await app.page.click(await app.$(`button[aria-label="${t(light)}: ${t("chooseColor")}"]`));
      await app.page.click(await app.$(`.color-picker button[aria-label="${t(colour)}"]`));
    };
    await pick("lightAnswered", "colorBlack");
    await waitFor("answered saved as black", async () => (await info()).colours.answered === "#000000");
    // Ready cannot be dark: the app tells by it that a press counts. The colours stay as they were.
    await pick("lightReady", "colorBlack");
    await app.seeText(t("coloursReadyDark", { ready: t("lightReady") }));
    expect((await info()).colours).toMatchObject({ ready: "#0000ff", answered: "#000000" });

    await app.press("demoQuiz");
    await app.waitView("the lobby", (v) => v.phase.phase === "lobby");
    for (const buzzer of [3, 7]) await fake.press(buzzer, "big");
    await app.waitView("two players from the receiver", (v) => [3, 7].every((buzzer) => player(v, buzzer)));
    await app.step("next");
    await app.waitView("the first slide", (v) => v.slideIndex === 0);
    await app.step("next");
    await app.waitView("the first question running", (v) => v.slideIndex === 1 && v.phase.phase === "question" && v.phase.step === "running");
    await buzzersReady(3, 7);
    await fake.press(3, "b");
    await app.waitView("one answer", (v) => v.answeredCount === 1);
    await waitFor("buzzer 3 off once it answered", async () => fake.lights.get(3) === "off" && fake.colours.get(3) === "#000000");
    expect(fake.lights.get(7)).toBe("ready");

    // Back to the defaults: the buzzers show them at once, mid-question.
    await app.press("buzzerColoursReset");
    await waitFor("buzzer 3 dim white again", async () => fake.lights.get(3) === "locked" && fake.colours.get(3) === "#2a2a2a");
    expect((await info()).colours.answered).toBe("#2a2a2a");
    expect(fake.lights.get(7)).toBe("ready");
    expect(fake.errors).toEqual([]);
    await app.assertHealthy();
  });

  test("the Receiver tab's buttons all work with a receiver connected", async () => {
    await app.tab("tabReceiver");
    await app.clickEverything(".tab-body", ["exportLog"]);
    await app.assertHealthy();
  });
});
