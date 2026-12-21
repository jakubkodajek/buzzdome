import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { api } from "./api";
import { translator, useLang, type Lang, type Translate } from "./i18n";
import { errorNotice, type Notice } from "./messages";
import type { Tone, TonedNotice } from "./notice";
import { createStepGuard, type StepGuard } from "./step-guard";
import type { Command, GameView } from "./types";

interface AppContextValue {
  lang: Lang;
  setLang: (lang: Lang) => void;
  t: Translate;
  /** Tells the quizmaster what was done (green). */
  notify: (text: string) => void;
  /** Tells the quizmaster what to look at: done only in part, or not done though nothing broke (amber). */
  caution: (notice: string | Notice) => void;
  /** Tells the quizmaster what failed (red). */
  fail: (notice: string | Notice) => void;
  /** Lets one show step through per press or click, for the whole window (`useDispatch`). */
  steps: StepGuard;
}

const AppContext = createContext<AppContextValue | null>(null);

/** Language, translations and messages for one window, which shows them for a while by `show`. */
export function AppProvider({ show, children }: { show: (notice: TonedNotice) => void; children: ReactNode }) {
  const [lang, setLang] = useLang();
  const [steps] = useState(createStepGuard);
  const value = useMemo(() => {
    const toned = (tone: Tone) => (notice: string | Notice) => show({ tone, ...(typeof notice === "string" ? { text: notice } : notice) });
    return { lang, setLang, t: translator(lang), notify: toned("info"), caution: toned("warn"), fail: toned("error"), steps };
  }, [lang, setLang, show, steps]);
  return <AppContext.Provider value={value}>{children}</AppContext.Provider>;
}

export function useApp(): AppContextValue {
  const value = useContext(AppContext);
  if (!value) throw new Error("useApp() needs an <AppProvider> above it");
  return value;
}

/** Shows a failed backend call to the quizmaster, in their language. */
export function useReport(): (error: unknown) => void {
  const { t, fail } = useApp();
  return useCallback((error) => fail(errorNotice(t, error)), [t, fail]);
}

/** Runs a backend call; a failure is reported to the quizmaster, not thrown. */
export function useRun(): (call: Promise<unknown>) => void {
  const report = useReport();
  return useCallback((call) => void call.catch(report), [report]);
}

/**
 * Tells the window's step guard whenever the show's step changes, or that no
 * show is on screen (`StepGuard.shown`). True while the step on screen is
 * the first of a show that came where none was, which the guard holds
 * longer (`FIRST_STEP_PAUSE_MS`).
 */
export function useStepShown(view: GameView | null): boolean {
  const { steps } = useApp();
  const step = view?.stepNo ?? null;
  // The step last rendered (undefined before the first render) and the first step of the show on screen.
  const [shown, setShown] = useState<{ step: number | null | undefined; first: number | null }>({ step: undefined, first: null });
  if (shown.step !== step) setShown({ step, first: shown.step === null ? step : shown.first });
  useEffect(() => {
    steps.shown(step);
  }, [step, steps]);
  return step !== null && shown.first === step;
}

/**
 * Sends a game command, the same way for every button, key and buzzer. A
 * command that moves the show on is dropped when it comes too soon after
 * the last one (`StepGuard`).
 */
export function useDispatch(): (command: Command) => void {
  const run = useRun();
  const { steps } = useApp();
  return useCallback(
    (command) => {
      const sent = steps.send(command, (seen) => api.dispatch(command, seen));
      if (sent) run(sent);
    },
    [run, steps],
  );
}
