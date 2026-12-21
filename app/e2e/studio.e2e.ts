// Studio's newest parts end to end in the real app: a text box placed in a
// slide's free layout (spec QZ-15) is saved in the draft and drawn where it
// was placed on the projector; a word of the pronunciation list is said as
// the list says when the show reads it; a spreadsheet imported through the
// system's file picker adds its questions, which the show plays.

import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import type { StringKey } from "../src/i18n";
import type { LayoutItem, Pronunciation, Quiz, VoiceLine } from "../src/types";
import { App, dataFolder, sleep, t, waitFor } from "./harness";
import { Key } from "./webdriver";

const data = dataFolder();
let app: App;

beforeAll(async () => {
  app = await App.launch(data);
  await app.openEditor("Studio z E2E");
  await app.$(".ribbon");
});

afterAll(async () => {
  await app?.quit();
  app?.forget();
});

/** The app's editor draft as it is on disk (`quiz.json` in a `draft-*` folder, editor.rs); null while there is none. */
function draft(): Quiz | null {
  for (const folder of app.storage.filter((f) => existsSync(f))) {
    for (const entry of readdirSync(folder, { recursive: true, encoding: "utf8" })) {
      if (!/(^|[\\/])draft-[^\\/]+[\\/]quiz\.json$/.test(entry)) continue;
      try {
        return JSON.parse(readFileSync(join(folder, entry), "utf8"));
      } catch {
        // Being written right now.
      }
    }
  }
  return null;
}

const slideCount = () => app.count(".thumbnails .thumbnail-number");

async function ribbonTab(label: StringKey): Promise<void> {
  const [tab] = await app.page.findAllXPath(`//nav[contains(@class, 'ribbon-tabs')]/button[normalize-space(.) = "${t(label)}"]`);
  if (!tab) throw new Error(`no ribbon tab ${t(label)}`);
  await app.page.click(tab);
}

/**
 * A field of the properties panel, by its label, on whichever of the
 * panel's pages has it; the ribbon's View tab shows the panel when an
 * earlier step hid it.
 */
async function property(label: StringKey): Promise<ReturnType<App["$"]>> {
  if ((await app.count(".properties-panel")) === 0) {
    await ribbonTab("ribbonView");
    await app.press("viewProperties");
  }
  const css = `.properties-panel [aria-label="${t(label)}"]`;
  return waitFor(`the property ${t(label)}`, async () => {
    if ((await app.count(css)) > 0) return app.$(css);
    for (const page of await app.page.findAll(".properties-panel .props-pages [role=tab]")) {
      await app.page.click(page);
      if ((await app.count(css)) > 0) return app.$(css);
    }
    return null;
  });
}

/** Adds a question slide (Home › Add question) and gives it `text`; it stays selected. */
async function addQuestion(text: string): Promise<void> {
  // Back from a test run, the thumbnails draw a moment after the editor shows: count the draft's slides.
  const before = draft()?.slides.length ?? 0;
  await waitFor(`${before} slides`, async () => (await slideCount()) === before);
  await ribbonTab("ribbonHome");
  await app.press("addQuestion");
  await waitFor(`${before + 1} slides`, async () => (await slideCount()) === before + 1);
  const field = await property("questionField");
  await app.page.clear(field);
  await app.page.type(field, text);
  await waitFor(`"${text}" in the draft`, async () => draft()?.slides.some((s) => s.type === "question" && s.text === text));
}

/** Ends the test run and waits for the editor. */
async function backToEditor(): Promise<void> {
  await app.press("backToEditor");
  await app.$(".studio");
}

describe("Studio", () => {
  test("a text box placed on a slide and moved with the arrow keys is saved where it was put, and the projector draws it there", async () => {
    await addQuestion("Kde leží Brno?");
    await ribbonTab("ribbonInsert");
    await app.press("textBox");
    // The new box is selected: its text is typed in the properties panel.
    const text = await property("textBox");
    await app.page.type(text, "Nápověda: na Moravě");
    const placed = await waitFor("the text box in the draft", async () => {
      const slide = draft()?.slides.find((s) => s.type === "question" && s.text === "Kde leží Brno?");
      return slide?.layout?.find((item): item is Extract<LayoutItem, { kind: "text" }> => item.kind === "text" && item.text === "Nápověda: na Moravě");
    });
    // The arrow keys move the selected box by 10 stage pixels, once the keys are the slide's (not the field's).
    await app.page.click(await app.$(".design-area .free-text-box"));
    await app.page.keys([Key.ArrowRight, Key.ArrowRight, Key.ArrowRight, Key.ArrowDown, Key.ArrowDown]);
    const moved = { x: placed.x + 30, y: placed.y + 20 };
    await waitFor(`the text box at ${moved.x}, ${moved.y} in the draft`, async () => {
      const slide = draft()?.slides.find((s) => s.type === "question" && s.text === "Kde leží Brno?");
      return slide?.layout?.some((item) => item.kind === "text" && item.x === moved.x && item.y === moved.y && item.w === placed.w && item.h === placed.h);
    });

    // A test run from this slide: the projector draws the box in its frame, in stage pixels.
    await app.page.keys([Key.F5], [Key.Shift]);
    await app.seeText(t("testRunActive"));
    await app.waitView("the question", (v) => v.phase.phase === "question");
    if (await app.hasButton("openProjectorWindow")) await app.press("openProjectorWindow");
    const frame = await app.inWindow("host", async () => {
      const box = await app.$(".free-text-box");
      return {
        text: (await app.page.text(box)).trim(),
        style: await app.page.execute<{ left: string; top: string; width: string; height: string }>(
          "const s = arguments[0].style; return { left: s.left, top: s.top, width: s.width, height: s.height };",
          [box],
        ),
      };
    });
    expect(frame.text).toBe("Nápověda: na Moravě");
    expect(frame.style).toEqual({ left: `${moved.x}px`, top: `${moved.y}px`, width: `${placed.w}px`, height: `${placed.h}px` });
    await app.assertHealthy();
    await backToEditor();
  });

  test("a word of the pronunciation list is said as the list says when the show reads the question", async () => {
    await addQuestion("Kdo namaloval obraz Guernica?");
    await app.press("ribbonFile");
    await app.press("quizSettings");
    await app.page.click(await app.$(`select[aria-label="${t("readAloud")}"] option[value="question"]`));
    // The list's empty row takes a new word; Enter goes on to how to say it.
    await app.clickInView(`.pronunciations input[data-field="word"]`);
    await app.page.type(await app.$(`.pronunciations input[data-field="word"]`), "Guernica");
    await app.page.type(await app.$(`.pronunciations input[data-row="0"][data-field="sayAs"]`), "Gernika");
    const entry: Pronunciation = { word: "Guernica", sayAs: "Gernika" };
    await waitFor("the word in the draft", async () => draft()?.pronunciations?.some((p) => p.word === entry.word && p.sayAs === entry.sayAs));
    // The list finds the word in the question.
    await app.seeText(t("pronunciationCount", { n: 1 }));
    await app.page.click(await app.$(".backstage-back"));

    // What the Director asks the voice to say (`voice_clip`, read-aloud.ts `say`), kept as the page sends it.
    await app.page.execute(`
      if (!window.__voiceLines) {
        window.__voiceLines = [];
        const fetchBefore = window.fetch.bind(window);
        window.fetch = (input, init) => {
          const url = String(input && input.url ? input.url : input);
          if (/voice_clip$/.test(url) && init && typeof init.body === "string") {
            try { window.__voiceLines.push(JSON.parse(init.body)); } catch {}
          }
          return fetchBefore(input, init);
        };
      }
      return true;
    `);
    await app.page.keys([Key.F5], [Key.Shift]);
    await app.seeText(t("testRunActive"));
    const view = await app.waitView("the question read out", (v) => v.phase.phase === "question");
    // The show has the list (`GameView.pronunciations`), for the voice of any window.
    expect(view.pronunciations).toEqual([entry]);
    const said = await waitFor("the question sent to the voice", async () => {
      const sent = await app.page.execute<{ line: VoiceLine; render: boolean }[]>("return window.__voiceLines;");
      return sent.find((call) => !call.render && call.line.question.includes("obraz"));
    }, 30_000);
    expect(said.line.question).toContain("Gernika");
    expect(said.line.question).not.toContain("Guernica");
    await app.assertHealthy();
    await backToEditor();
  });

  // The system's file picker is driven through the X server (`App.pickFile`).
  test.skipIf(process.platform !== "linux")("a spreadsheet imported through the picker adds its questions after the selected slide, and the show plays them", async () => {
    const sheet = join(data, "otazky.csv");
    writeFileSync(sheet, "Question;Answer 1;Answer 2;Points\r\nHlavní město Francie?;[Paříž];Lyon;10\r\nKolik je 2 + 2?;3;[4];5\r\n");
    // A slide that is not the last one is selected, so an import that only appends shows.
    await addQuestion("Kdo napsal Babičku?");
    await addQuestion("Kolik nohou má pavouk?");
    await app.page.click(await app.$(".thumbnails > ol:not(.fixed-items) > li.thumbnail:first-child"));
    await waitFor("the first slide selected", async () => (await app.count(".thumbnails > ol:not(.fixed-items) > li.thumbnail:first-child.selected")) === 1);
    const slidesBefore = draft()?.slides ?? [];
    const before = slidesBefore.length;
    expect(await slideCount()).toBe(before);
    expect(before).toBeGreaterThanOrEqual(2);
    await app.press("ribbonFile");
    await app.press("backstageImport");
    await app.press("importFromSheet");
    await app.pickFile(sheet);
    await app.seeText(t("sheetImported", { n: 2 }));
    await waitFor(`${before + 2} slides`, async () => (await slideCount()) === before + 2);
    const imported = await waitFor("the questions in the draft", async () => {
      const slides = draft()?.slides ?? [];
      const france = slides.find((s) => s.type === "question" && s.text === "Hlavní město Francie?");
      const sum = slides.find((s) => s.type === "question" && s.text === "Kolik je 2 + 2?");
      return slides.length === before + 2 && france && sum ? { france, sum } : null;
    });
    expect(imported.france).toMatchObject({ points: 10 });
    expect(imported.sum).toMatchObject({ points: 5 });
    // In the sheet's order right after the selected slide; the slides after it follow them.
    const ids = (draft()?.slides ?? []).map((s) => s.id);
    expect(ids).toEqual([slidesBefore[0].id, imported.france.id, imported.sum.id, ...slidesBefore.slice(1).map((s) => s.id)]);

    // The show plays the quiz with them.
    if ((await app.count(".backstage")) > 0) await app.page.click(await app.$(".backstage-back"));
    await app.page.keys([Key.F5]);
    await app.seeText(t("testRunActive"));
    const shown = await app.waitView("the test show", (v) => v.slideCount === before + 2);
    expect(shown.slideCount).toBe(before + 2);
    const quiz = await app.invoke<Quiz | null>("get_quiz");
    expect(quiz?.slides.filter((s) => s.type === "question").map((s) => s.text)).toEqual(
      expect.arrayContaining(["Hlavní město Francie?", "Kolik je 2 + 2?"]),
    );
    await sleep(300);
    await app.assertHealthy();
    await backToEditor();
  });
});
