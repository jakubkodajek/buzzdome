import { useEffect, useRef } from "react";
import { useDispatch } from "./app-context";
import { PROJECTOR_COMMANDS } from "./bindings/ProjectorCommands";
import { useBackendEvent } from "./hooks";
import type { StringKey, Translate } from "./i18n";
import type { Command, GameView, RemoteAction } from "./types";

/** What a quizmaster's key or a key of the remote does in a show: a `RemoteAction` but nothing. */
export type ShowAction = Exclude<RemoteAction, "nothing">;

/** The quizmaster's keys, as `KeyboardEvent.key` in lower case. Digits 1-0 are the keyboard buzzers. */
export const KEYS = {
  next: " ",
  previous: "arrowleft",
  right: "y",
  wrong: "n",
  clock: "p",
  leaderboard: "s",
  projector: "m",
} as const;

/** Keys that also go to the next step. */
const NEXT_KEYS: readonly string[] = [KEYS.next, "arrowright", "pagedown"];

/** Keys that go back to the previous slide, as a presenter's clicker sends them. */
const PREVIOUS_KEYS: readonly string[] = [KEYS.previous, "pageup"];

/**
 * The key a show key press stands for: a top-row key that types a character
 * is its digit, since on a Czech layout the top row types ě, š, č... without
 * Shift; a keypad key is a digit only when it types that digit, because with
 * NumLock off it is an arrow or Page key; any other key as typed.
 */
export function showKey(event: Pick<KeyboardEvent, "key" | "code">): string {
  const digit = /^(Digit|Numpad)([0-9])$/.exec(event.code ?? "");
  if (!digit) return event.key;
  const [, row, number] = digit;
  const typesDigit = row === "Digit" ? event.key.length === 1 : event.key === number;
  return typesDigit ? number : event.key;
}

/** The keys written with a word or sign rather than as typed. */
const KEY_NAMES: Partial<Record<string, StringKey>> = {
  " ": "keySpace",
  arrowright: "keyArrowRight",
  arrowleft: "keyArrowLeft",
  pagedown: "keyPageDown",
  pageup: "keyPageUp",
};

/** How a key is written on the button it stands for. */
export function keyHint(t: Translate, key: string): string {
  const name = KEY_NAMES[key];
  return name ? t(name) : key.toUpperCase();
}

/** The Director's keys in one line, made from the keys themselves so it cannot leave one out. */
export function keyboardHelp(t: Translate): string {
  const keys = (list: readonly string[]) => list.map((key) => keyHint(t, key)).join(", ");
  return [
    t("keyHelpBuzzers"),
    t("keyHelpNext", { keys: keys(NEXT_KEYS) }),
    t("keyHelpPrevious", { keys: keys(PREVIOUS_KEYS) }),
    t("keyHelpJudge", { right: keyHint(t, KEYS.right), wrong: keyHint(t, KEYS.wrong) }),
    t("keyHelpClock", { key: keyHint(t, KEYS.clock) }),
    t("keyHelpRanking", { key: keyHint(t, KEYS.leaderboard) }),
    t("keyHelpProjector", { key: keyHint(t, KEYS.projector) }),
  ].join(" · ");
}

/**
 * Whether M (or the remote's projector key) opens or closes the projector
 * now: always without a show, but during one it only opens it, so a stray
 * press beside N never takes the hall's screen away.
 */
export function projectorKeyActs(showRunning: boolean, projectorOpen: boolean): boolean {
  return !(showRunning && projectorOpen);
}

/** Input types that take typed text; the others (sliders, checkboxes, colours) take none. */
const TEXT_INPUT_TYPES: readonly string[] = ["text", "search", "email", "url", "tel", "password", "number"];

/** What a key press's target says about the keys it takes. */
type KeyTarget = Partial<Pick<HTMLInputElement, "tagName" | "type" | "isContentEditable">>;

/**
 * True when a key press is typed text: in a text field, a text area or
 * editable text. A slider, checkbox or list takes no typing, so the show's
 * keys still work after the quizmaster touched one.
 */
export function isTypingTarget(target: EventTarget | null): boolean {
  const element = target as KeyTarget | null;
  switch (element?.tagName) {
    case "INPUT":
      return TEXT_INPUT_TYPES.includes(element.type ?? "text");
    case "TEXTAREA":
      return true;
    default:
      return element?.isContentEditable === true;
  }
}

/** True when a key press goes to any form field, which keeps its keys (arrows in a list or on a slider). */
export function isFieldTarget(target: EventTarget | null): boolean {
  const tag = (target as KeyTarget | null)?.tagName;
  return tag === "INPUT" || tag === "SELECT" || isTypingTarget(target);
}

/**
 * The control a pointer pick (`pointerup` on `target`) leaves focused that
 * would take the keys a clicker sends: a slider, or a choice of a radio
 * group, whose arrows choose another; or a control that is a button by its
 * role only (a buzzer chip), which takes Space itself. While a show runs
 * it lets go of focus, so the keys move the show and not the control
 * unseen; a keyboard user who tabbed into one keeps its keys. Null for any
 * other target.
 */
export function pointerFocusToDrop(target: EventTarget | null): HTMLElement | null {
  const element = target as (KeyTarget & { closest?: (selector: string) => Element | null }) | null;
  if (element?.tagName === "INPUT" && element.type === "range") return element as HTMLElement;
  const control = element?.closest?.('[role="radio"]') ?? element?.closest?.('[role="button"]');
  return (control as HTMLElement | null | undefined) ?? null;
}

/** The keys a slider moves by, but for Page Up and Page Down, which a clicker sends to step the show. */
const SLIDER_KEYS: readonly string[] = ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"];

/**
 * True for a key that moves a focused slider: one the quizmaster tabbed
 * into keeps its arrows (a slider picked with the pointer lets go of
 * focus, `pointerFocusToDrop`), so a level is set by the keys too.
 */
export function keyMovesSlider(event: Pick<KeyboardEvent, "key" | "target">): boolean {
  const element = event.target as KeyTarget | null;
  return element?.tagName === "INPUT" && element.type === "range" && SLIDER_KEYS.includes(event.key);
}

/** Whether the app runs on macOS, where Cmd does what Ctrl does elsewhere. */
const IS_MAC = typeof navigator !== "undefined" && /Mac/.test(navigator.userAgent);

/**
 * A key press written as the editor's `Action.keys` are, e.g. "Ctrl+S": modifiers in the order Ctrl, Alt,
 * Shift, then the key. Ctrl stands for Cmd on macOS (`mac`), where Control is written "Control": it moves
 * the caret in text fields there (Control+F, Control+H), so it stands for none of the app's keys.
 */
export function keyCombo(event: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">, mac = IS_MAC): string {
  const parts: string[] = [];
  if (mac ? event.metaKey : event.ctrlKey || event.metaKey) parts.push("Ctrl");
  if (mac && event.ctrlKey) parts.push("Control");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  parts.push(event.key.length === 1 ? event.key.toUpperCase() : event.key);
  return parts.join("+");
}

/**
 * True for a key press the app's own keys may take: no Ctrl, Cmd or Alt, not
 * typed text, and no control took it already (Space on a focused team chip).
 */
export function isPlainKey(event: Pick<KeyboardEvent, "metaKey" | "ctrlKey" | "altKey" | "defaultPrevented" | "target">): boolean {
  return !event.defaultPrevented && !event.metaKey && !event.ctrlKey && !event.altKey && !isTypingTarget(event.target);
}

/** Whether a window may give a command: the Director every one, the projector those Rust lets it (`PROJECTOR_COMMANDS`). */
function mayGive(type: Command["type"], director: boolean): boolean {
  return director || PROJECTOR_COMMANDS.includes(type);
}

/** True for the keys a running show takes, whether or not the current step has a use for them (`director`: in the Director). */
function isShowKey(key: string, director: boolean): boolean {
  const lower = key.toLowerCase();
  return /^[0-9]$/.test(key) || NEXT_KEYS.includes(lower) || (mayGive("goTo", director) && PREVIOUS_KEYS.includes(lower)) || [KEYS.right, KEYS.wrong, KEYS.clock, KEYS.leaderboard].some((k) => k === lower);
}

/** True for Enter held down on a button, which would press it again with every repeat. */
export function isHeldButtonPress(event: Pick<KeyboardEvent, "key" | "repeat" | "target">): boolean {
  return event.repeat && event.key === "Enter" && (event.target as KeyTarget | null)?.tagName === "BUTTON";
}

/**
 * Quizmaster keys, the same in the Director and on the projector window.
 * `onToggleProjector`, given in the Director, adds the Director's own keys:
 * M, which opens or closes the projector (the projector closes itself,
 * `useProjectorCloseKeys`). Left / Page Up go back to the previous slide in
 * every window that may jump to a slide (`mayGive`).
 */
export function useShortcuts(view: GameView | null, onToggleProjector?: () => void) {
  const dispatch = useDispatch();
  useEffect(() => {
    // Before anything else sees it, so no control on the way can let it through.
    const onKeyFirst = (event: KeyboardEvent) => {
      if (isHeldButtonPress(event)) event.preventDefault();
    };
    const onKey = (event: KeyboardEvent) => {
      if (!isPlainKey(event) || keyMovesSlider(event)) return;
      if (event.key.toLowerCase() === KEYS.projector && onToggleProjector) {
        event.preventDefault();
        if (!event.repeat) onToggleProjector();
        return;
      }
      const key = showKey(event);
      const director = onToggleProjector !== undefined;
      if (!view || !isShowKey(key, director)) return;
      // Taken even when the step has no use for it, so Space never presses a focused button mid-show.
      event.preventDefault();
      // A key held down sends one command, not one per repeat.
      if (event.repeat) return;
      const command = commandForKey(key, view, director);
      if (command) dispatch(command);
    };
    // A slider, a radio choice or a buzzer chip keeps no focus once let go, so the show's keys never move it unseen.
    const onPointerUp = (event: PointerEvent) => {
      if (view) pointerFocusToDrop(event.target)?.blur();
    };
    window.addEventListener("keydown", onKeyFirst, true);
    window.addEventListener("keydown", onKey);
    window.addEventListener("pointerup", onPointerUp);
    return () => {
      window.removeEventListener("keydown", onKeyFirst, true);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("pointerup", onPointerUp);
    };
  }, [view, dispatch, onToggleProjector]);
}

/** How soon a second Esc must follow the first to close the projector during a show. */
export const ESC_AGAIN_MS = 2000;

/**
 * True for a key press that closes the projector from itself, plain
 * (`isPlainKey`) and not held down: without a show Esc or M; during one
 * (`showRunning`) only an Esc within `ESC_AGAIN_MS` of the Esc before it
 * (`lastEscape`, that press's `timeStamp`), so one reflexive Esc never takes
 * the hall's screen away.
 */
export function isProjectorCloseKey(
  event: Pick<KeyboardEvent, "key" | "repeat" | "metaKey" | "ctrlKey" | "altKey" | "defaultPrevented" | "target" | "timeStamp">,
  showRunning = false,
  lastEscape: number | null = null,
): boolean {
  if (!isPlainKey(event) || event.repeat) return false;
  if (event.key === "Escape") return !showRunning || (lastEscape !== null && event.timeStamp - lastEscape <= ESC_AGAIN_MS);
  return event.key.toLowerCase() === KEYS.projector && projectorKeyActs(showRunning, true);
}

/**
 * Esc, and M while no show runs, closes the projector from itself (during a
 * show Esc twice, `isProjectorCloseKey`): full screen over the Director, it
 * is the window that has the keys, also once its screen failed.
 */
export function useProjectorCloseKeys(close: () => void, showRunning = false) {
  const lastEscape = useRef<number | null>(null);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const closes = isProjectorCloseKey(event, showRunning, lastEscape.current);
      if (event.key === "Escape" && !event.repeat) lastEscape.current = closes ? null : event.timeStamp;
      if (!closes) return;
      event.preventDefault();
      close();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [close, showRunning]);
}

/**
 * The command a key stands for, or null when the current step does not take it (see `Controls`) or the
 * window may not give it (`director`: in the Director, else on the projector; `mayGive`).
 */
export function commandForKey(key: string, view: GameView, director = false): Command | null {
  if (/^[0-9]$/.test(key)) {
    // Keyboard buzzers: 1..9 and 0 for buzzer 10.
    return { type: "press", buzzer: key === "0" ? 10 : Number(key), button: "big" };
  }
  const action = actionForKey(key.toLowerCase());
  const command = action && commandForAction(action, view);
  return command && mayGive(command.type, director) ? command : null;
}

/** The show action of a key, in lower case; M, the projector's, is the Director's own (`useShortcuts`). */
function actionForKey(lower: string): ShowAction | null {
  if (NEXT_KEYS.includes(lower)) return "next";
  if (PREVIOUS_KEYS.includes(lower)) return "previous";
  switch (lower) {
    case KEYS.right:
      return "judgeRight";
    case KEYS.wrong:
      return "judgeWrong";
    case KEYS.clock:
      return "clock";
    case KEYS.leaderboard:
      return "leaderboard";
    default:
      return null;
  }
}

/**
 * The command an action stands for, or null when the current step does not take it (see `Controls`). Opening
 * or closing the projector is no command: the Director does it (`onToggleProjector`).
 */
export function commandForAction(action: ShowAction, view: GameView): Command | null {
  const { controls } = view;
  switch (action) {
    case "next":
      return controls.next ? { type: "next" } : null;
    case "previous":
      return view.previousSlide === null || !controls.goTo ? null : { type: "goTo", slide: view.previousSlide };
    case "clock":
      if (controls.pauseClock) return { type: "pauseClock" };
      return controls.resumeClock ? { type: "resumeClock" } : null;
    case "closeQuestion":
      return controls.closeQuestion ? { type: "closeQuestion" } : null;
    case "judgeRight":
      return controls.judge ? { type: "judgeRight" } : null;
    case "judgeWrong":
      return controls.judge ? { type: "judgeWrong" } : null;
    case "leaderboard":
      return { type: "showLeaderboard", visible: !view.leaderboardVisible };
    case "playVideo":
      return controls.playVideo ? { type: "playVideo" } : null;
    case "projector":
      return null;
  }
}

/**
 * The command a key of the quizmaster's remote stands for: its action's (`commandForAction`), except that Next
 * applies only when the show says so (`Controls::remote_next`: not while a question runs).
 */
export function commandForRemote(action: ShowAction, view: GameView): Command | null {
  return action === "next" && !view.controls.remoteNext ? null : commandForAction(action, view);
}

/**
 * The quizmaster's remote, in the Director only: a key does its action as the action's key on the keyboard
 * does (`useShortcuts`), but for Next in a running question (`commandForRemote`), one step per press
 * (`useDispatch`), and `projector` opens or closes the projector.
 */
export function useRemote(view: GameView | null, onToggleProjector: () => void) {
  const dispatch = useDispatch();
  useBackendEvent("receiver-remote", ({ action }) => {
    if (action === "nothing") return;
    if (action === "projector") return onToggleProjector();
    const command = view && commandForRemote(action, view);
    if (command) dispatch(command);
  });
}
