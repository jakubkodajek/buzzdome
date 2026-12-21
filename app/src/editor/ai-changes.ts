// The changes the AI assistant's model made to the quiz (`AiChanges`), as
// the editor's edits: one batch, so one undo step takes them all back.

import type { Category, Quiz, QuizChange } from "../types";
import { applyEdit, type Edit } from "./history";
import { selectIds, type SlideSelection } from "./selection";
import { forgetCategory, withFreshIds } from "./slides";

/** What the changes did, for the note in the panel. */
export interface ChangeCounts {
  added: number;
  changed: number;
  removed: number;
  moved: number;
  /** Changes of the quiz's own fields (title, theme, settings, sounds, welcome screen, categories). */
  quiz: number;
  /** Changes not made because the quizmaster changed the same slide or field while the model wrote. */
  skipped: number;
}

export interface ChangeEdits {
  edit: Edit;
  counts: ChangeCounts;
  /** The ids of the slides added, in order, to select them. */
  added: string[];
}

/**
 * The selection of the first slide `made` added to `quiz`, by its id, so
 * it selects that slide whichever render (before or after the edit lands)
 * reads it; null when none was added.
 */
export function addedSelection(quiz: Quiz, made: ChangeEdits): SlideSelection | null {
  const [first] = made.added;
  if (first === undefined) return null;
  const index = applyEdit(quiz, made.edit).slides.findIndex((slide) => slide.id === first);
  return index < 0 ? null : selectIds([first], index);
}

/** What became of the model's changes: made (how many, how many skipped, what to select), or not made and why. */
export type AskedResult = { made: number; skipped: number; selection: SlideSelection | null } | { notMade: "otherQuiz" | "closed" | "cancelled" };

/** What `makeAsked` needs of the editor (`QuizEditor`). */
export interface AskedEditor {
  edit: (edit: Edit) => boolean;
  whenEditable: () => Promise<string | null>;
}

/**
 * Makes the model's `changes`, written for the quiz `asked` in the draft
 * `draft`, in that draft as one undo step, from the quiz as `latest` gives
 * it. A reply that comes while File › New, Open or Close runs is held until
 * it ends and made only if the same draft is still open and the reply is
 * still `wanted` (not stopped meanwhile), so the panel never says changes
 * were made that were not. One that comes once the editor is gone (the
 * quizmaster left Studio) is not made either: its `edit` is not taken and
 * `whenEditable` gives no draft, so it is reported "closed".
 */
export async function makeAsked(
  editor: AskedEditor,
  latest: () => { quiz: Quiz | null; draftId: string | null },
  draft: string,
  asked: Quiz,
  changes: readonly QuizChange[],
  wanted: () => boolean = () => true,
): Promise<AskedResult> {
  for (;;) {
    const { quiz, draftId } = latest();
    if (draftId !== draft || !quiz) return { notMade: draftId === null ? "closed" : "otherQuiz" };
    const made = changeEdits(quiz, asked, changes);
    if (editor.edit(made.edit)) return { made: changeCount(made.counts), skipped: made.counts.skipped, selection: addedSelection(quiz, made) };
    const open = await editor.whenEditable();
    if (open !== draft) return { notMade: open === null ? "closed" : "otherQuiz" };
    if (!wanted()) return { notMade: "cancelled" };
  }
}

/**
 * The edits that make `changes` in `quiz`, as one batch. The model wrote
 * them for `asked`, the quiz as it was when it was asked: a slide or a
 * field of the quiz that has changed since keeps the quizmaster's change
 * and the model's is skipped. Slides are found by id as the quiz has them
 * now: a change of a slide deleted meanwhile does nothing. Added slides get
 * ids no slide has (`withFreshIds`). Slides come as they are to be: the
 * backend gave them their category's look (`quiz_edits::resolve`). The
 * changes are made in order, as `quiz_edits::apply` makes them for the MCP
 * server; `quiz-changes.json` holds the cases both must make alike.
 */
export function changeEdits(quiz: Quiz, asked: Quiz, changes: readonly QuizChange[], random?: () => string): ChangeEdits {
  const edits: Edit[] = [];
  const counts: ChangeCounts = { added: 0, changed: 0, removed: 0, moved: 0, quiz: 0, skipped: 0 };
  const added: string[] = [];
  let now = quiz;
  const push = (edit: Edit) => {
    const next = applyEdit(now, edit);
    if (next === now) return false;
    edits.push(edit);
    now = next;
    return true;
  };
  const indexOf = (id: string) => now.slides.findIndex((slide) => slide.id === id);
  // Whether the quizmaster changed a value since the model was asked: then it is theirs.
  const changedSince = (then: unknown, current: unknown) => {
    const changed = JSON.stringify(then) !== JSON.stringify(current);
    if (changed) counts.skipped++;
    return changed;
  };
  // The ids the slides this reply added have in the quiz (the reply names them `ai-new-N`).
  const renamed = new Map<string, string>();
  // After the slide `after`: none is the start, one gone meanwhile the end.
  const placeAfter = (after: string | null) => {
    if (after === null) return 0;
    const at = indexOf(renamed.get(after) ?? after);
    return at < 0 ? now.slides.length : at + 1;
  };
  // In order, each on the quiz the ones before left, as the backend worked them out (`quiz_edits::resolve`).
  for (const change of changes) {
    switch (change.type) {
      case "insertSlides": {
        let at = placeAfter(change.after);
        const fresh = withFreshIds(now, change.slides, random);
        fresh.forEach((slide, i) => renamed.set(change.slides[i].id, slide.id));
        for (const slide of fresh) {
          if (push({ type: "insertSlide", index: at, slide })) {
            added.push(slide.id);
            counts.added++;
            at++;
          }
        }
        break;
      }
      case "replaceSlide": {
        const before = now.slides[indexOf(change.slide.id)];
        if (!before || changedSince(asked.slides.find((s) => s.id === before.id), quiz.slides.find((s) => s.id === before.id))) break;
        // A category the quiz no longer has (the quizmaster changed or deleted the categories meanwhile) is left out, as for added slides.
        const known = change.slide.category === undefined || (now.categories ?? []).some((category) => category.id === change.slide.category);
        const slide = known ? change.slide : forgetCategory(change.slide);
        if (push({ type: "updateSlide", id: slide.id, update: () => slide })) counts.changed++;
        break;
      }
      case "removeSlide":
        // A slide the quizmaster changed meanwhile is theirs to delete.
        if (indexOf(change.id) < 0 || changedSince(asked.slides.find((s) => s.id === change.id), quiz.slides.find((s) => s.id === change.id))) break;
        if (push({ type: "removeSlide", index: indexOf(change.id) })) counts.removed++;
        break;
      case "moveSlide": {
        const from = indexOf(change.id);
        if (from < 0) break;
        const after = placeAfter(change.after);
        // Taken out first: a slide that moves down lands one before where it was asked to.
        const to = after > from ? after - 1 : after;
        if (push({ type: "moveSlide", from, to })) counts.moved++;
        break;
      }
      case "setTitle":
        if (!changedSince(asked.title, quiz.title) && push({ type: "setTitle", title: change.title })) counts.quiz++;
        break;
      case "setTheme":
        if (!changedSince(asked.theme, quiz.theme) && push({ type: "setTheme", theme: change.theme })) counts.quiz++;
        break;
      case "setSettings":
        if (!changedSince(asked.settings, quiz.settings) && push({ type: "setSettings", settings: change.settings })) counts.quiz++;
        break;
      case "setSounds":
        if (!changedSince(asked.sounds, quiz.sounds) && push({ type: "setSounds", sounds: change.sounds })) counts.quiz++;
        break;
      case "setWelcome":
        if (!changedSince(asked.welcome, quiz.welcome) && push({ type: "setWelcome", welcome: change.welcome })) counts.quiz++;
        break;
      case "setPronunciations":
        if (!changedSince(asked.pronunciations ?? [], quiz.pronunciations ?? []) && push({ type: "setPronunciations", pronunciations: change.pronunciations })) counts.quiz++;
        break;
      case "setCategories":
        if (!changedSince(asked.categories ?? [], quiz.categories ?? []) && categoryEdits(now.categories ?? [], change.categories).filter(push).length > 0) counts.quiz++;
        break;
    }
  }
  return { edit: { type: "batch", edits }, counts, added };
}

/** The edits that make the categories `before` into `after`, by id. */
function categoryEdits(before: readonly Category[], after: readonly Category[]): Edit[] {
  const kept = new Set(after.map((category) => category.id));
  const had = new Map(before.map((category) => [category.id, category]));
  const removed: Edit[] = before.filter((category) => !kept.has(category.id)).map((category) => ({ type: "removeCategory", id: category.id }));
  let index = before.length - removed.length;
  const changed: Edit[] = after.flatMap((category): Edit[] => {
    const old = had.get(category.id);
    if (!old) return [{ type: "insertCategory", index: index++, category }];
    return JSON.stringify(old) === JSON.stringify(category) ? [] : [{ type: "updateCategory", id: category.id, update: () => category }];
  });
  return [...removed, ...changed];
}

/** How many changes the counts add up to. */
export function changeCount(counts: ChangeCounts): number {
  return counts.added + counts.changed + counts.removed + counts.moved + counts.quiz;
}
