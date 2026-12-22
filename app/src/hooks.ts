import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, type BackendEvents } from "./api";
import { mediaLevel } from "./audio/clip-player";
import { MAX_PLAYER_VOLUME } from "./bindings/Constants";
import { heardNow, type HeardMedia } from "./media-player";
import { thrownText } from "./messages";
import { createStore, useStore } from "./store";
import type {
  AppError,
  AvailableUpdate,
  ClockView,
  GameView,
  IconColor,
  LearnProgress,
  LightsStatus,
  MediaLibrary,
  ProjectorWindow,
  Quiz,
  ReceiverInfo,
  SessionSummary,
  SettingsLost,
  ShowResults,
  SoundBoard,
  SoundLevels,
} from "./types";

/** A ref that always holds the latest `value`, for callbacks that outlive a render. */
export function useLatest<T>(value: T): { readonly current: T } {
  const ref = useRef(value);
  useLayoutEffect(() => {
    ref.current = value;
  });
  return ref;
}

/**
 * Calls `handler` for every `event` from the backend while mounted, and
 * `listening` once it is registered: no event after that is missed. If it
 * cannot be registered, the error is logged and `listening` runs anyway.
 */
export function useBackendEvent<E extends keyof BackendEvents>(event: E, handler: (payload: BackendEvents[E]) => void, listening?: () => void) {
  // The latest handlers run without re-subscribing on every render.
  const latest = useLatest(handler);
  const latestListening = useLatest(listening);
  useEffect(() => {
    let alive = true;
    let stop: (() => void) | null = null;
    listen<BackendEvents[E]>(event, (e) => latest.current(e.payload)).then(
      (unlisten) => {
        if (alive) {
          stop = unlisten;
          latestListening.current?.();
        } else unlisten();
      },
      (e) => {
        console.error(e);
        if (alive) latestListening.current?.();
      },
    );
    return () => {
      alive = false;
      stop?.();
    };
  }, [event, latest, latestListening]);
}

/**
 * A value loaded whenever the returned `reload` is called, `initial` until
 * then. A load that finishes after a newer one started, or after unmount,
 * is dropped.
 */
function useLoader<T>(load: () => Promise<T>, initial: T): [T, () => void] {
  const [value, setValue] = useState<T>(initial);
  const generation = useRef(0);
  const latestLoad = useLatest(load);
  const reload = useCallback(() => {
    const mine = ++generation.current;
    latestLoad
      .current()
      .then((v) => {
        if (generation.current === mine) setValue(v);
      })
      .catch((e) => console.error(e));
  }, [latestLoad]);
  useEffect(
    () => () => {
      generation.current += 1;
    },
    [],
  );
  return [value, reload];
}

/** `useLoader`, loading once on mount too. */
function useLoadedValue<T>(load: () => Promise<T>, initial: T): [T, () => void] {
  const [value, reload] = useLoader(load, initial);
  useEffect(reload, [reload]);
  return [value, reload];
}

/**
 * `useLoader`, loading again on every `refreshOn` event. The first load
 * waits until the event is listened to, as `usePushedValue` does, so a
 * change made while the window registers for it is not missed.
 */
function useBackendValue<T>(load: () => Promise<T>, initial: T, refreshOn: keyof BackendEvents): T {
  const [value, reload] = useLoader(load, initial);
  useBackendEvent(refreshOn, reload, reload);
  return value;
}

/** `useLoadedValue`, loading again every `everyMs`: for what the backend does not push. */
function usePolledValue<T>(load: () => Promise<T>, initial: T, everyMs: number): [T, () => void] {
  const [value, reload] = useLoadedValue(load, initial);
  useEffect(() => {
    const timer = setInterval(reload, everyMs);
    return () => clearInterval(timer);
  }, [reload, everyMs]);
  return [value, reload];
}

/**
 * A value the backend sends with `event` whenever it changes. The first value
 * comes from `load`, unless a push already arrived; null until then. It loads
 * once the push is listened to, so a change made meanwhile is not missed.
 */
function usePushedValue<E extends keyof BackendEvents>(event: E, load: () => Promise<BackendEvents[E]>): BackendEvents[E] | null {
  return useReceivedValue(event, load, (value) => value);
}

/** `usePushedValue`, keeping what `receive` makes of each value as it arrives. */
function useReceivedValue<E extends keyof BackendEvents, T>(event: E, load: () => Promise<BackendEvents[E]>, receive: (value: BackendEvents[E]) => T): T | null {
  const [value, setValue] = useState<T | null>(null);
  const pushed = useRef(false);
  const initial = useRef(load);
  const latestReceive = useLatest(receive);
  useBackendEvent(
    event,
    (next) => {
      pushed.current = true;
      setValue(latestReceive.current(next));
    },
    () => {
      initial
        .current()
        .then((first) => {
          if (!pushed.current) setValue(latestReceive.current(first));
        })
        .catch((e) => console.error(e));
    },
  );
  return value;
}

/** The latest game state, pushed by the backend after every change. */
export function useGameView(): GameView | null {
  return usePushedValue("game-state", api.getView);
}

/**
 * The show's results (spec SF-11), loaded again whenever the show changes
 * (`view`). A change while a load is under way loads once more after it,
 * so a burst of answers costs two loads, not one each, and the loads come
 * back in order. `results` is null until the first load; `problem` is why
 * the last load failed, null once one succeeds.
 */
export function useShowResults(view: GameView): { results: ShowResults | null; problem: unknown } {
  const [results, setResults] = useState<ShowResults | null>(null);
  const [problem, setProblem] = useState<unknown>(null);
  const loads = useRef({ busy: false, again: false, alive: true });
  useEffect(() => {
    const state = loads.current;
    state.alive = true;
    const load = () => {
      state.busy = true;
      api
        .showResults()
        .then(
          (next) => {
            if (!state.alive) return;
            setResults(next);
            setProblem(null);
          },
          (error: unknown) => {
            if (state.alive) setProblem(error);
          },
        )
        .finally(() => {
          state.busy = false;
          if (state.again && state.alive) {
            state.again = false;
            load();
          }
        });
    };
    if (state.busy) state.again = true;
    else load();
    return () => {
      state.alive = false;
    };
  }, [view]);
  return { results, problem };
}

/** Whether the projector window is open, however it was opened or closed. */
export function useHostWindowOpen(): boolean {
  return usePushedValue("host-window", api.hostWindowOpen) ?? false;
}

/** How often the projector window is read again: it can be dragged to another screen, or leave full screen. */
const PROJECTOR_WINDOW_POLL_MS = 2000;

/** Where the projector window is, null while it is closed; undefined until loaded. Read while in use. */
export function useProjectorWindow(): ProjectorWindow | null | undefined {
  const [projector, reload] = usePolledValue<ProjectorWindow | null | undefined>(api.projectorWindow, undefined, PROJECTOR_WINDOW_POLL_MS);
  useBackendEvent("host-window", reload);
  return projector;
}

/** How often the free space on the shows' disk gets read again. */
const DISK_SPACE_POLL_MS = 10_000;

/** Free space in bytes on the disk the shows are saved to, null when the system does not say; undefined until loaded. Read while in use. */
export function useShowDiskSpace(): number | null | undefined {
  return usePolledValue<number | null | undefined>(api.showDiskSpace, undefined, DISK_SPACE_POLL_MS)[0];
}

/** The app's version; null until loaded. */
export function useAppVersion(): string | null {
  return useLoadedValue<string | null>(api.appVersion, null)[0];
}

/** How often the update server is asked again while it has not answered, such as before the venue's network is up. */
const UPDATE_RECHECK_MS = 5 * 60_000;

/**
 * What the Director knows of a newer version of the app: the update
 * server's last answer (`update`: the newer version, null when there is
 * none, undefined until it answers), whether it is being asked, and why the
 * last check failed (null when it did not). Shared by the update banner and
 * Settings.
 */
export interface UpdateCheck {
  update: AvailableUpdate | null | undefined;
  checking: boolean;
  error: unknown;
}

const updateCheck = createStore<UpdateCheck>({ update: undefined, checking: false, error: null });

/** The checks asked for so far, and how many of them have not finished. */
const updateChecks = { asked: 0, running: 0 };

/**
 * Asks the backend for a newer version, `again` when the server's last
 * answer will not do. A failure is kept for Settings to say. When checks
 * overlap (a timed one and the quizmaster's), only the last one asked
 * decides what is shown, and the check is shown as running until all end.
 */
function checkForUpdate(again: boolean): void {
  const mine = ++updateChecks.asked;
  updateChecks.running += 1;
  updateCheck.set({ ...updateCheck.get(), checking: true });
  const settle = (next: Partial<UpdateCheck>) => {
    updateChecks.running -= 1;
    const latest = mine === updateChecks.asked;
    updateCheck.set({ ...updateCheck.get(), ...(latest ? next : {}), checking: updateChecks.running > 0 });
  };
  api.updateCheck(again).then(
    (update) => settle({ update, error: null }),
    (error: unknown) => settle({ error }),
  );
}

/**
 * The newer version of the app the update server offers; null when there is
 * none or until known. Until the server answers once, it is asked again
 * every few minutes and when the computer comes online (the backend keeps
 * its answer, `update_check`), but not while a show runs
 * (`showRunning`): a show needs no network, and each try may wait and log.
 */
export function useAvailableUpdate(showRunning: boolean): AvailableUpdate | null {
  const { update } = useStore(updateCheck);
  const answered = update !== undefined;
  useEffect(() => {
    if (updateCheck.get().update === undefined) checkForUpdate(false);
  }, []);
  useEffect(() => {
    if (answered || showRunning) return;
    const reload = () => checkForUpdate(false);
    const timer = setInterval(reload, UPDATE_RECHECK_MS);
    window.addEventListener("online", reload);
    return () => {
      clearInterval(timer);
      window.removeEventListener("online", reload);
    };
  }, [answered, showRunning]);
  return update ?? null;
}

/** What is known of a newer version, and the quizmaster's "Check for updates", which asks the server again. */
export function useUpdateCheck(): [UpdateCheck, () => void] {
  return [useStore(updateCheck), useCallback(() => checkForUpdate(true), [])];
}

/** The receiver's state and set-up, loaded again whenever its state changes; null until loaded. */
export function useReceiverInfo(): ReceiverInfo | null {
  return useBackendValue<ReceiverInfo | null>(api.receiverInfo, null, "receiver-status");
}

/** Why the running show cannot be saved, while that lasts; null when it can. */
export function useShowNotSaved(): AppError | null {
  return usePushedValue("show-not-saved", api.showNotSaved);
}

/** Whether a buzzer button is being learned; presses do not play meanwhile. */
export function useLearnProgress(): LearnProgress | null {
  return usePushedValue("receiver-learn", () => api.receiverInfo().then((info) => info.learn));
}

/** The stage lights' status; null until loaded. */
export function useLightsStatus(): LightsStatus | null {
  return usePushedValue("lights-status", () => api.lightsInfo().then((info) => info.status));
}

/** The team names prepared for shows, kept between them; empty until loaded. */
export function usePreparedTeams(): string[] {
  return usePushedValue("teams-changed", api.preparedTeams) ?? [];
}

/** The media player's library; null until loaded. */
export function useMediaLibrary(): MediaLibrary | null {
  return usePushedValue("media-library", api.mediaLibrary);
}

/** The sound board's pads; null until loaded. */
export function useSoundBoard(): SoundBoard | null {
  return usePushedValue("sound-board", api.soundBoard);
}

/** What the media player plays, as this window heard it; null until loaded. */
export function useNowPlaying(): HeardMedia | null {
  return useReceivedValue("media-playing", api.mediaNow, heardNow);
}

/** The colour of the windows' icon; null until loaded. */
export function useAppIcon(): IconColor | null {
  return usePushedValue("app-icon", api.appIcon);
}

/** The player's volume in percent, everything the show plays sounds at; full until loaded. */
export function usePlayerVolume(): number {
  return useLoadedPlayerVolume() ?? MAX_PLAYER_VOLUME;
}

/** `usePlayerVolume`; null until loaded. */
export function useLoadedPlayerVolume(): number | null {
  return usePushedValue("media-volume", api.mediaVolume);
}

/** How loud the voice, the show's effects and its music play, in percent of the player's volume; full until loaded. */
export function useSoundLevels(): SoundLevels {
  return useLoadedSoundLevels() ?? FULL_LEVELS;
}

/** `useSoundLevels`; null until loaded. */
export function useLoadedSoundLevels(): SoundLevels | null {
  return usePushedValue("sound-levels", api.soundLevels);
}

/** What a slide's own sound or video and the media player play at (`mediaLevel`). */
export function useMediaLevel(): number {
  return mediaLevel(usePlayerVolume(), useSoundLevels().music);
}

const FULL_LEVELS: SoundLevels = { voice: MAX_PLAYER_VOLUME, effects: MAX_PLAYER_VOLUME, music: MAX_PLAYER_VOLUME };

/** The clock of the current question: from the game state, then from ticks. */
export function useClock(view: GameView | null): ClockView | null {
  const viewRef = useLatest(view);
  const [tick, setTick] = useState<{ view: GameView | null; clock: ClockView } | null>(null);
  useBackendEvent("clock-tick", (clock) => setTick({ view: viewRef.current, clock }));
  // A tick belongs to the state it arrived in; a newer state replaces it.
  return tick !== null && tick.view === view ? tick.clock : (view?.clock ?? null);
}

/** The quiz of the running show, reloaded when another show starts. */
export function useQuiz(): Quiz | null {
  return useBackendValue(api.getQuiz, null, "show-changed");
}

/** Folder of the running quiz's media (see `media.ts`). */
export function useMediaRoot(): string | null {
  return useBackendValue(api.mediaRoot, null, "show-changed");
}

/** Why the saved team names could not be read when the app started, if so. */
export function useTeamsLost(): SettingsLost | null {
  return useBackendValue(api.teamsLost, null, "teams-changed");
}

/**
 * The last show once `last_session` answered: read (`session`, the show
 * that can be resumed after a crash, or null when there is none), or
 * failed (`problem`, the `AppError` it gave, for `errorText`).
 */
export type ReadLastSession = { state: "read"; session: SessionSummary | null } | { state: "failed"; problem: unknown };

/**
 * The last show, or `loading` until `last_session` answers: after a crash
 * it replays the journal first, and until then the Director does not know
 * whether a new show would replace one that can be resumed.
 */
export type LastSession = { state: "loading" } | ReadLastSession;

const LOADING: LastSession = { state: "loading" };

/** Reads the last show; a failed read is its own state, never a rejection. */
export function readLastSession(): Promise<ReadLastSession> {
  return api.lastSession().then(
    (session): ReadLastSession => ({ state: "read", session }),
    (problem: unknown): ReadLastSession => ({ state: "failed", problem }),
  );
}

export function useLastSession(): LastSession {
  return useBackendValue(readLastSession, LOADING, "show-changed");
}

/** The show Resume offers: null while the last show loads, when there is none, or when it could not be read. */
export function resumableShow(last: LastSession): SessionSummary | null {
  return last.state === "read" ? last.session : null;
}

/**
 * The quiz files opened, saved or played lately, latest first, as the
 * backend keeps them (`RecentFiles`). `reload` reads them again after a
 * call that may have changed them; `forget` takes one off the list.
 */
export interface RecentFiles {
  files: string[];
  reload: () => void;
  forget: (path: string) => Promise<void>;
}

/** The recent quiz files (`RecentFiles`). */
export function useRecentFiles(): RecentFiles {
  const [files, reload] = useLoadedValue(api.recentFiles, []);
  const forget = useCallback((path: string) => api.forgetRecentFile(path).finally(reload), [reload]);
  return { files, reload, forget };
}

/**
 * Names the window in the system's title bar and task bar: `what` (the
 * quiz, the editor's quiz with its unsaved mark) before the app's name.
 */
export function useWindowTitle(what: string, appName: string) {
  useEffect(() => {
    getCurrentWindow()
      .setTitle(`${what} – ${appName}`)
      .catch((error: unknown) => api.logProblem(thrownText(error)).catch(() => undefined));
  }, [what, appName]);
}
