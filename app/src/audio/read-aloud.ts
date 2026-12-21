// Reads out in the quiz's language (spec SN-10) a question, which of its
// answers was right once it is shown, and section and explanation slides:
// the clip the app's offline voice rendered beforehand
// (app/src-tauri/src/read_aloud.rs), or, while there is none, a voice of
// the system (the window's Web Speech API). The Director prepares every
// clip the show reads once it starts, so the show plays them without
// waiting. A clip plays through the window's audio context, which the
// show keeps sounding (`keepOutputAwake`), so the first words are heard.

import { useCallback, useEffect, useMemo, useRef } from "react";
import { api } from "../api";
import { useApp, useDispatch, useReport } from "../app-context";
import { DEFAULT_QUIZ_SETTINGS, FIRST_MALE_VOICE, FULL_SHARE, MAX_PLAYER_VOLUME, MAX_VOICE, MAX_VOICE_SPEED, MIN_VOICE_SPEED, VOICE_SPEED_STEP } from "../bindings/Constants";
import { useLatest, useLoadedPlayerVolume, useLoadedSoundLevels, usePlayerVolume, useSoundLevels } from "../hooks";
import { fileUrl } from "../media";
import { heardBackground } from "../theme/background";
import { rightAnswers, settingsOf } from "../quiz";
import { createStore, useStore } from "../store";
import { ANSWER_LETTERS } from "../answers";
import { translator, type StringKey, type Translate } from "../i18n";
import type { AppError, GameView, Pronunciation, Quiz, QuizLanguage, QuizSettings, ReadAloud, ReadPart, Slide, VoiceLine, VoiceModel } from "../types";
import { ClipPlayer, playerLevel } from "./clip-player";
import { pronounce } from "./pronunciation";
import { audioContext } from "./context";
import { playBundled } from "./show-audio";

/** The language tag a system voice of each quiz language has, region included. */
export const SPEECH_TAGS: Record<QuizLanguage, string> = {
  cs: "cs-CZ",
  en: "en-GB",
};

/** The reading speeds offered, in percent of the voice's own pace. */
export const VOICE_SPEEDS: readonly number[] = Array.from(
  { length: (MAX_VOICE_SPEED - MIN_VOICE_SPEED) / VOICE_SPEED_STEP + 1 },
  (_, i) => MIN_VOICE_SPEED + i * VOICE_SPEED_STEP,
);

/** Every voice of the model, by number. */
export const VOICES: readonly number[] = Array.from({ length: MAX_VOICE + 1 }, (_, voice) => voice);

/** A voice as the quizmaster sees it: "Female voice 2". */
export function voiceName(t: Translate, voice: number): string {
  return voice < FIRST_MALE_VOICE ? t("voiceFemale", { n: voice + 1 }) : t("voiceMale", { n: voice - FIRST_MALE_VOICE + 1 });
}

const SAMPLES = import.meta.glob<string>("./voices/*.mp3", {
  eager: true,
  query: "?url",
  import: "default",
});

/** A short sample of `voice` speaking `language`, shipped with the app (`voices/README.md`). */
export function sampleUrl(language: QuizLanguage, voice: number): string | null {
  return SAMPLES[`./voices/${language}-${voice}.mp3`] ?? null;
}

/** The line said by the quiz's `settings`: its language, voice and speed, nothing else said yet. */
function lineOf(settings: QuizSettings): VoiceLine {
  return { title: "", question: "", answers: [], correct: false, language: settings.language, voice: settings.voice, speed: settings.voiceSpeed };
}

/**
 * `line` as the voice says it, every text of it said as the quiz's
 * pronunciation list says (`pronounce`), when it says anything at all,
 * else null: a text with no letter, digit or sign the voice says in words
 * ("-", "?", but not "%", "§" or "½") says nothing, as the app's voice
 * passes it over (`voice::Line::parts`). Every line the voice reads is made here.
 */
function said(line: VoiceLine, dictionary: readonly Pronunciation[]): VoiceLine | null {
  const say = (text: string) => pronounce(text, dictionary);
  const spoken = dictionary.length === 0 ? line : { ...line, title: say(line.title), question: say(line.question), answers: line.answers.map(say) };
  return heardTexts(spoken).some((text) => /[\p{L}\p{N}%§½⅓¼¾]/u.test(text)) ? spoken : null;
}

/** Whether the `i`th answer of `line` is said: every answer, or of a right-answer line only the right ones (`VoiceLine.right`). */
function answerSaid(line: VoiceLine, i: number): boolean {
  return !line.correct || line.right === undefined || line.right.length === 0 || line.right.includes(i);
}

/** The texts of `line` the voice says: a right-answer line says only its right answers, not its question. */
function heardTexts(line: VoiceLine): string[] {
  const answers = line.answers.filter((_, i) => answerSaid(line, i));
  return line.correct ? answers : [line.title, line.question, ...answers];
}

/**
 * `text` ending as a sentence ends, as the app's voice ends each part
 * (`voice::sentence`): a comma or dash left at the end dropped, an end
 * inside closing quotes or brackets counted.
 */
function asSentence(text: string): string {
  const kept = text.replace(/[\s,\-–—]+$/u, "");
  return /[.!?…:;]["“”'’)\]»«]*$/u.test(kept) ? kept : `${kept}.`;
}

/** The question of `slide` as the voice reads it: its "read as" text, or as written. */
function questionRead(slide: Extract<Slide, { type: "question" }>): string {
  const readAs = slide.readAs?.trim() ?? "";
  return readAs !== "" ? readAs : slide.text.trim();
}

/**
 * What the voice says for `slide` by the quiz's `settings` (reading as
 * `what`): the question as its "read as" text says or as written, and with
 * the answers. The app says it in words, each answer after its letter
 * (`voice::Line::parts`). Null for nothing.
 */
export function voiceLine(
  slide: Slide | null | undefined,
  settings: QuizSettings,
  what: ReadAloud = settings.readAloud,
  dictionary: readonly Pronunciation[] = [],
): VoiceLine | null {
  if (slide?.type !== "question" || what === "off") return null;
  const question = questionRead(slide);
  const answers = what === "questionAndAnswers" ? slide.answers.map((answer) => answer.trim()) : [];
  return said({ ...lineOf(settings), question, answers }, dictionary);
}

/**
 * Which of `slide`'s answers was right, said once it is shown: "the right
 * answer is B: Paris" (`voice::Line::correct`). The answers that give all
 * the points, or, when none does, every one that gives some, marked
 * (`VoiceLine.right`) among the whole list and with the question as read,
 * so that the voice reads each as the question's clip does (an answer's
 * own letter, a letter series, times after "Kdy?"); neither is said. Null
 * for a question with no answers to choose from, or none marked right.
 */
export function answerLine(slide: Slide | null | undefined, settings: QuizSettings, dictionary: readonly Pronunciation[] = []): VoiceLine | null {
  if (slide?.type !== "question") return null;
  const right = rightAnswers(slide);
  const full = right.filter((answer) => answer.share === FULL_SHARE);
  const told = new Set((full.length > 0 ? full : right).map((answer) => answer.answer));
  const answers = slide.answers.map((answer) => answer.trim());
  const places = answers.flatMap((_, i) => (told.has(i) ? [i] : []));
  if (places.length === 0) return null;
  return said({ ...lineOf(settings), question: questionRead(slide), answers, right: places, correct: true }, dictionary);
}

/**
 * A section slide's title and text, or an explanation's text, as the voice
 * says them, each followed by the text boxes of the slide's free layout in
 * its order (back to front), an empty one passed over. Null for any other slide.
 */
export function infoLine(slide: Slide | null | undefined, settings: QuizSettings, dictionary: readonly Pronunciation[] = []): VoiceLine | null {
  if (slide?.type !== "billboard" && slide?.type !== "explanation") return null;
  // The text boxes as they are read on the slide: top to bottom, then left to right.
  const boxes = (slide.layout ?? [])
    .flatMap((item) => (item.kind === "text" ? [item] : []))
    .sort((a, b) => a.y - b.y || a.x - b.x)
    .map((item) => item.text);
  const text = sentences([slide.text, ...boxes]);
  if (slide.type === "billboard") return said({ ...lineOf(settings), title: slide.title.trim(), question: text }, dictionary);
  return said({ ...lineOf(settings), question: text }, dictionary);
}

/**
 * `texts` said one after another, the empty ones passed over, each but the
 * last ending as a sentence ends, so the voice falls between them. Inside
 * a text, a line ends as a sentence when the next one starts with a
 * capital, a digit or a bullet (a heading on a line of its own would run into the
 * next, as the voice cleans a line break to a space); a sentence broken
 * by hand in its middle goes on.
 */
/** Czech and English words after which a sentence goes on ("Bitva na / Bílé hoře"). */
const GOES_ON = new Set(["a", "i", "v", "ve", "na", "do", "z", "ze", "s", "se", "k", "ke", "o", "u", "po", "při", "za", "pod", "nad", "před", "od", "mezi", "pro", "the", "of", "in", "on", "at", "to", "and", "a", "an"]);

/**
 * Whether a line broken by hand ends a sentence before `next`: when the
 * next starts with a capital, a digit or a bullet, unless the line ends
 * with a word the sentence goes on after ("na / Bílé hoře"), or a word in
 * small letters before a number ("V roce / 1620").
 */
function endsLine(line: string, next: string): boolean {
  if (!/^[\p{Lu}\p{N}•·*\-–—]/u.test(next)) return false;
  const last = line.match(/(\p{L}+)$/u)?.[1];
  if (last === undefined) return true;
  if (GOES_ON.has(last.toLowerCase())) return false;
  return !(/^\p{N}/u.test(next) && /^\p{Ll}/u.test(last));
}

function sentences(texts: readonly string[]): string {
  const said = texts
    .map((text) =>
      text
        .split(/\r?\n/)
        .map((line) => line.trim())
        .filter((line) => line !== "")
        .map((line, i, lines) => (i < lines.length - 1 && endsLine(line, lines[i + 1]) ? asSentence(line) : line))
        .join(" "),
    )
    .filter((text) => text !== "");
  return said.map((text, i) => (i < said.length - 1 ? asSentence(text) : text)).join(" ");
}

/** What the show reads out: a question as it is asked, its right answer once shown, or an info slide. */
export type ReadingKind = "question" | "answer" | "info";

/** What the show reads out now, and the line it says. */
export interface ShowReading {
  kind: ReadingKind;
  line: VoiceLine;
}

/**
 * What the show in `view` reads out now, as its switches say
 * (`GameView.readAloud`, `readCorrectAnswer`, `readInfoSlides`): the
 * question while it is asked, which answer was right once it is shown,
 * and a section or explanation slide while it is up. Null for nothing.
 */
export function showReading(view: GameView): ShowReading | null {
  const { phase, slide, settings } = view;
  const dictionary = view.pronunciations ?? [];
  const reading = (kind: ReadingKind, line: VoiceLine | null): ShowReading | null => line && { kind, line };
  if (phase.phase === "question") {
    if (phase.step === "ready" || phase.step === "running") return reading("question", voiceLine(slide, settings, view.readAloud, dictionary));
    if (phase.step === "revealed" && view.readCorrectAnswer) return reading("answer", answerLine(slide, settings, dictionary));
    return null;
  }
  if ((phase.phase === "billboard" || phase.phase === "explanation") && view.readInfoSlides) return reading("info", infoLine(slide, settings, dictionary));
  return null;
}

/** Every line the show reads out of `quiz` as `view`'s switches say, each once, in slide order. */
export function showLines(quiz: Quiz, view: Pick<GameView, "readAloud" | "readCorrectAnswer" | "readInfoSlides">): VoiceLine[] {
  const settings = settingsOf(quiz);
  const dictionary = quiz.pronunciations ?? [];
  const seen = new Set<string>();
  return quiz.slides.flatMap((slide) => {
    const lines = [
      voiceLine(slide, settings, view.readAloud, dictionary),
      view.readCorrectAnswer ? answerLine(slide, settings, dictionary) : null,
      view.readInfoSlides ? infoLine(slide, settings, dictionary) : null,
    ];
    return lines.filter((line): line is VoiceLine => {
      const key = line && JSON.stringify([line.title, line.question, line.answers, line.correct, line.right ?? []]);
      if (!line || !key || seen.has(key)) return false;
      seen.add(key);
      return true;
    });
  });
}

/**
 * Every text of a quiz's `slides` the voice can read, as written (before its
 * pronunciation list): each question as read (its "read as" text or its
 * text) with its answers, and each section and explanation slide's title,
 * text and text boxes. What the pronunciation list is looked up in.
 */
export function readTexts(slides: readonly Slide[], settings: QuizSettings): string[] {
  return slides.flatMap((slide) => {
    const line = voiceLine(slide, settings, "questionAndAnswers") ?? infoLine(slide, settings);
    return line ? [line.title, line.question, ...line.answers] : [];
  });
}

/** The parts of a system voice the choice looks at. */
export interface SystemVoice {
  name: string;
  lang: string;
  localService: boolean;
  default: boolean;
}

/**
 * The system voice for `language`: one that runs on this computer before
 * one that needs the internet, then one for the language's own region,
 * then the system's default. Null when none speaks it.
 */
export function pickSystemVoice<V extends SystemVoice>(voices: readonly V[], language: QuizLanguage): V | null {
  const tag = SPEECH_TAGS[language].toLowerCase();
  const rank = (voice: V): number | null => {
    const lang = voice.lang.replace("_", "-").toLowerCase();
    const fit = lang === tag ? 0 : lang.split("-")[0] === language ? 1 : null;
    if (fit === null) return null;
    return (voice.localService ? 0 : 4) + fit * 2 + (voice.default ? 0 : 1);
  };
  let best: V | null = null;
  let bestRank = Infinity;
  for (const voice of voices) {
    const r = rank(voice);
    if (r !== null && r < bestRank) [best, bestRank] = [voice, r];
  }
  return best;
}

function speech(): SpeechSynthesis | null {
  return typeof window !== "undefined" && "speechSynthesis" in window ? window.speechSynthesis : null;
}

/** The system's voices, as they load (Chromium lists them only after `voiceschanged`). */
const systemVoices = createStore<readonly SpeechSynthesisVoice[]>([]);
let watchingVoices = false;

function watchVoices() {
  const synth = speech();
  if (watchingVoices || !synth) return;
  watchingVoices = true;
  const load = () => systemVoices.set(synth.getVoices());
  load();
  synth.addEventListener("voiceschanged", load);
}

/** The system voice for `language`; undefined where the system cannot speak at all. */
export function useSystemVoice(language: QuizLanguage): SpeechSynthesisVoice | null | undefined {
  useEffect(watchVoices, []);
  const voices = useStore(systemVoices);
  return useMemo(() => (speech() ? pickSystemVoice(voices, language) : undefined), [voices, language]);
}

/** Whether the voice model is downloaded: null until known. Shared, so a download in the settings shows in the Director. */
const voiceModel = createStore<VoiceModel | null>(null);
let askedModel = false;

export function setVoiceModel(model: VoiceModel) {
  voiceModel.set(model);
}

export function useVoiceModel(): VoiceModel | null {
  const report = useReport();
  useEffect(() => {
    if (askedModel) return;
    askedModel = true;
    // Asked again by the next window or tab that needs it.
    api.voiceModel().then(setVoiceModel, (error: unknown) => {
      askedModel = false;
      report(error);
    });
  }, [report]);
  return useStore(voiceModel);
}

/** How far the clips of the running show's questions are rendered. */
export type Preparing =
  | { state: "off" }
  | { state: "noModel" }
  | { state: "rendering"; done: number; total: number }
  | { state: "ready"; total: number }
  /** Done, but `failed` of the clips could not be rendered: the system voice reads those. */
  | { state: "failed"; failed: number; total: number };

const preparing = createStore<Preparing>({ state: "off" });
/** How often preparing looks again whether the question being asked is over. */
const WAIT_WHILE_ASKING_MS = 500;

export function usePreparing(): Preparing {
  return useStore(preparing);
}

/**
 * Renders the clip of each line the show with `quiz` reads out
 * (`showLines`) that is not kept yet, one after another, while the show
 * runs. A clip that cannot be rendered is read by the system voice.
 */
export function usePrepareVoice(quiz: Quiz | null, view: GameView | null) {
  const model = useVoiceModel();
  const what = view?.readAloud ?? "off";
  const readCorrectAnswer = view?.readCorrectAnswer ?? false;
  const readInfoSlides = view?.readInfoSlides ?? false;
  const on = quiz !== null && (what !== "off" || readCorrectAnswer || readInfoSlides);
  const lines = useMemo(
    () => (on && quiz ? showLines(quiz, { readAloud: what, readCorrectAnswer, readInfoSlides }) : []),
    [on, quiz, what, readCorrectAnswer, readInfoSlides],
  );
  const installed = model?.installed ?? null;
  // Rendering takes CPU the show needs while a question is asked: it waits until the question is over.
  const step = view?.phase.phase === "question" ? view.phase.step : null;
  const asking = useLatest(step === "ready" || step === "running");
  useEffect(() => {
    if (!on) return preparing.set({ state: "off" });
    if (installed === null) return;
    if (!installed) return preparing.set({ state: "noModel" });
    let cancelled = false;
    const total = lines.length;
    void (async () => {
      let failed = 0;
      for (let done = 0; done < total; done++) {
        while (asking.current && !cancelled) await new Promise((resume) => setTimeout(resume, WAIT_WHILE_ASKING_MS));
        if (cancelled) return;
        preparing.set({ state: "rendering", done, total });
        // One clip that fails is read by the system voice; the rest are still rendered.
        await api.voiceClip(lines[done], true).catch(() => failed++);
      }
      if (!cancelled) preparing.set(failed > 0 ? { state: "failed", failed, total } : { state: "ready", total });
    })();
    return () => {
      cancelled = true;
    };
  }, [on, installed, lines, asking]);
}

/** Something that speaks until it ends or is stopped. */
interface Speaking {
  stop(): void;
  /** Speaks at `gain` from now on; a system voice keeps the gain it began with. */
  setGain?(gain: number): void;
}

/**
 * Says `line` with its clip at `gain` if one is kept, else with `system`;
 * `onEnd` hears when it ends. The clip plays through the window's audio
 * context, as the show's sounds do, so that it starts on an output that
 * already sounds (`keepOutputAwake`).
 */
async function say(line: VoiceLine, gain: number, system: SpeechSynthesisVoice | null | undefined, onEnd: () => void): Promise<Speaking | null> {
  const clip = await api.voiceClip(line, false).catch(() => null);
  const path = clip?.path ?? null;
  if (path) {
    const player = new ClipPlayer(fileUrl(path), gain, audioContext().destination);
    // Played to its end, or a file that does not play: either way it is over.
    player.onEnd = () => {
      player.dispose();
      onEnd();
    };
    player.play({ fromMs: 0, toMs: null });
    return {
      stop: () => {
        player.onEnd = null;
        player.dispose();
      },
      setGain: (gain) => player.setGain(gain),
    };
  }
  const synth = speech();
  if (!synth || !system) return null;
  // The words as the app's voice would say them; the line's own texts when even they did not come.
  const utterance = new SpeechSynthesisUtterance(clip?.words ?? lineText(line));
  utterance.voice = system;
  utterance.lang = system.lang;
  utterance.rate = line.speed / 100;
  utterance.volume = Math.min(1, Math.max(0, gain));
  utterance.onend = utterance.onerror = onEnd;
  synth.cancel();
  synth.speak(utterance);
  return {
    stop: () => {
      utterance.onend = utterance.onerror = null;
      synth.cancel();
    },
  };
}

/**
 * Answer letters as the voice says them, so that a Czech "A" is not the
 * word "a"; the same as the app's voice (`voice::speech::letter`), which
 * they must match.
 */
const SPOKEN_LETTERS: Record<QuizLanguage, readonly string[]> = {
  cs: ["Á", "Bé", "Cé", "Dé", "É", "Ef"],
  en: ANSWER_LETTERS,
};

/**
 * The texts of `line` in the order the voice says them, for a system voice
 * without the app's words: a right answer with what it is and its letter,
 * as the app's voice says it (`voice::Line::parts`).
 */
export function lineText(line: VoiceLine): string {
  const letters = SPOKEN_LETTERS[line.language];
  const answers = line.answers.flatMap((text, i) => (text.trim() === "" || i >= letters.length || !answerSaid(line, i) ? [] : [{ letter: letters[i], text: text.trim() }]));
  const t = translator(line.language);
  // A right answer with nothing to say is not read at all, its lead-in neither.
  if (line.correct && answers.length === 0) return "";
  const said = !line.correct
    ? [line.title, line.question, ...answers.map((answer) => answer.text)]
    : answers.length === 1
      ? [t("voiceRightAnswer", { letter: answers[0].letter }), answers[0].text]
      : [t("voiceRightAnswers"), ...answers.map((answer) => `${answer.letter}: ${answer.text}`)];
  const texts = said.map((text) => text.trim()).filter((text) => text !== "");
  // Each a sentence of its own, so that the voice pauses between them.
  return texts.map(asSentence).join(" ");
}

/** What speaks: the show's question, the settings' try of a line, or a voice's sample (`sampleKey`). */
export type Speaker = "show" | "preview" | `sample ${string}`;

/**
 * Whether `who` may start speaking while `now` speaks: anything may stop a
 * try or a sample, but only the show stops the show's reading, so that a
 * try or a sample never cuts a question off in the hall (nor lets its
 * clock start early, `clockAfterReading`).
 */
export function mayTakeVoice(now: Speaker | null, who: Speaker): boolean {
  return now !== "show" || who === "show";
}

/**
 * The window's one voice: a new line or sample stops the one before, but
 * not the show's reading (`mayTakeVoice`).
 * `speaking` holds what speaks now, so the buttons show it and the music
 * makes way.
 */
const speaker = {
  speaking: createStore<Speaker | null>(null),
  /** Who waits for its clip to render before it speaks (`say`); none once it speaks or is stopped. */
  preparing: createStore<Speaker | null>(null),
  current: null as Speaking | null,
  /** The gain set (`setGain`) while what speaks still waits for its clip; it goes on at that once it starts. */
  gain: null as number | null,
  turn: 0,

  /** Makes `who` the one that speaks, stopping what spoke before: its turn, and what to call when it ends. */
  begin(who: Speaker): { mine: number; ended: () => void } {
    this.stop();
    const mine = ++this.turn;
    this.gain = null;
    this.speaking.set(who);
    const ended = () => {
      if (this.turn !== mine) return;
      this.current = null;
      this.speaking.set(null);
    };
    return { mine, ended };
  },

  /** Starts what `start` plays as `who`; `start` is given what to call when it ends. */
  play(who: Speaker, start: (onEnd: () => void) => Speaking | null) {
    if (!mayTakeVoice(this.speaking.get(), who)) return;
    const { ended } = this.begin(who);
    const started = start(ended);
    if (started) this.current = started;
    else ended();
  },

  /**
   * Says `line` as `who`, once `before` (rendering its clip) is done. When
   * `before` fails the line is still said, by the system voice, and the
   * failure is passed on.
   */
  async say(who: "show" | "preview", line: VoiceLine, gain: number, system: SpeechSynthesisVoice | null | undefined, before?: Promise<unknown>) {
    if (!mayTakeVoice(this.speaking.get(), who)) return;
    const { mine, ended } = this.begin(who);
    let failure: unknown = null;
    if (before) this.preparing.set(who);
    try {
      await before;
    } catch (error) {
      // A rejection without a reason is the voice failing all the same.
      failure = error ?? ({ code: "voiceFailed" } satisfies AppError);
    }
    // Stopped meanwhile (`stop`): a later turn's wait is that turn's own.
    if (this.turn !== mine) return;
    this.preparing.set(null);
    const started = await say(line, gain, system, ended);
    if (this.turn !== mine) started?.stop();
    else if (started) {
      this.current = started;
      if (this.gain !== null) started.setGain?.(this.gain);
    } else ended();
    if (failure !== null) throw failure;
  },

  stop() {
    this.turn++;
    this.current?.stop();
    this.current = null;
    this.speaking.set(null);
    this.preparing.set(null);
  },

  /** What `who` reads goes on at `gain`, or starts at it when its clip is still coming. */
  setGain(who: Speaker, gain: number) {
    if (this.speaking.get() !== who) return;
    if (this.current) this.current.setGain?.(gain);
    else this.gain = gain;
  },

  /** Stops what `who` reads, and nothing else. */
  stopIf(who: Speaker) {
    if (this.speaking.get() === who) this.stop();
  },
};

/** Reading out in the Director, for its buttons. */
export interface ReadAloudControl {
  /** What there is to read out now, as the show reads (`showReading`); null for nothing. */
  kind: ReadingKind | null;
  speaking: boolean;
  read: () => void;
  stop: () => void;
}

/**
 * Whether `slide` has sound of its own that the voice would talk over: a
 * sound, however it starts (on the slide, with the clock, which runs as the
 * question shows, or when the quizmaster plays it), a video that plays
 * by itself and is heard, or a background video with its sound on
 * (`heardBackground`). Such a slide is read only when asked.
 */
export function soundsItself(slide: Slide): boolean {
  const video = slide.video;
  return (slide.sound !== null && slide.sound.volume > 0) || (video !== null && video.autoplay && !video.muted && video.volume > 0) || heardBackground(slide) !== null;
}

/**
 * How long a reading waits when its moment came with an effect (the reveal's
 * cue, or the clock's start as a question shows already running), so that
 * the effect is heard to its end first and the voice starts in the clear.
 */
export const READ_AFTER_CUE_MS = 1250;

/**
 * Whether `view`'s moment came with an effect of its own: a right answer
 * comes with the reveal's cue, and a question that shows with its clock
 * already running with the clock's start cue. A question that waits for
 * its clock (`ready`, also while it waits for its reading) and an info
 * slide come without one.
 */
export function cueAtMoment(view: GameView | null): boolean {
  const phase = view?.phase;
  return phase?.phase === "question" && (phase.step === "revealed" || phase.step === "running");
}

/**
 * The moment of the show a reading belongs to: a question asked, its
 * answer shown, or an info slide up. Each is read out once as it comes
 * (a question asked again, again), whatever steps it takes meanwhile.
 */
export function momentOf(view: GameView | null): ReadingKind | null {
  const phase = view?.phase.phase;
  if (view?.phase.phase === "question") return view.phase.step === "revealed" ? "answer" : "question";
  return phase === "billboard" || phase === "explanation" ? "info" : null;
}

/**
 * Whether `slide` sounds itself once its answer is shown, so that its right
 * answer is read only when asked: a replay part of its sound or of a heard
 * video, a heard video that repeats until the slide ends, a heard
 * background video that repeats and is not synced (a synced one pauses once
 * the question is over, BG-4), or its sound still playing (`soundPlays`,
 * which only the Director's player knows). A music round's slide whose
 * song has ended has its answer read as usual.
 */
export function soundsAtAnswer(slide: Slide, soundPlays: boolean): boolean {
  const sound = slide.sound;
  const video = slide.video;
  const heardVideo = video !== null && video.autoplay && !video.muted && video.volume > 0;
  const background = heardBackground(slide);
  const backgroundPlays = background !== null && background.repeat && !background.sync;
  return soundPlays || (sound !== null && sound.volume > 0 && sound.replay !== null) || (heardVideo && (video.replay !== null || video.repeat)) || backgroundPlays;
}

/**
 * Reads out what the show reads (`showReading`) as it comes on: a question
 * as it is asked, its right answer once shown, and a section or
 * explanation slide, as loud as the quizmaster's voice level
 * (`useVoiceGain`), and nothing by itself while that is muted (the
 * quizmaster's Read still reads). A buzz, the question's end or its answer stops a
 * question's reading, switching a reading off stops it, and so does
 * leaving the moment. The settings come with the view (`GameView.settings`),
 * as `controls.readingDone` does: the quiz itself loads after a resumed
 * show's first view.
 */
export function useReadAloud(view: GameView | null, slideSoundPlays = false): ReadAloudControl {
  // `slideSoundPlays`: the slide's own sound plays now (the Director's `useSlideSound`).
  const reading = view ? showReading(view) : null;
  const system = useSystemVoice(view?.settings.language ?? DEFAULT_QUIZ_SETTINGS.language);
  const { gain, known } = useKnownVoiceGain();
  const speaking = useStore(speaker.speaking) === "show";
  useEffect(() => speaker.setGain("show", gain), [gain]);

  // A reading that waits for its moment's effect to end (`READ_AFTER_CUE_MS`):
  // the quizmaster's Read or Stop meanwhile takes its place.
  const pending = useRef<number | undefined>(undefined);
  const cancelPending = () => {
    window.clearTimeout(pending.current);
    pending.current = undefined;
  };
  // The quizmaster's Read reads whatever the levels, as the Director shows it
  // speaking; a muted voice (its level or the player's volume at zero) starts
  // no reading by itself (`arrived`), so nothing waits for a voice nobody
  // hears. A reading under way goes on at the new gain, so unmuting brings it back.
  const read = () => {
    cancelPending();
    if (reading) void speaker.say("show", reading.line, gain, system);
  };
  const stop = useCallback(() => {
    cancelPending();
    speaker.stopIf("show");
  }, []);

  // Until the levels load the gain is full (`useSoundLevels`), so a reading may
  // begin before they say the voice is muted (the view came first): it stops
  // then, as if it had never started, and nothing waits for it.
  const wasKnown = useRef(known);
  useEffect(() => {
    if (known && !wasKnown.current && gain === 0) stop();
    wasKnown.current = known;
  }, [known, gain, stop]);

  // Each moment is read once as it comes, unless its slide sounds itself then.
  const slideIndex = view?.slideIndex ?? null;
  const asked = view?.askings ?? null;
  const moment = momentOf(view);
  const slide = view?.slide ?? null;
  const auto = slide !== null && !(moment === "answer" ? soundsAtAnswer(slide, slideSoundPlays) : soundsItself(slide));
  const arrived = useLatest(() => auto && gain > 0 && read());
  const cued = useLatest(cueAtMoment(view));
  // The slide whose question was read out (or had nothing to read) as it came on.
  const readFor = useRef<number | null>(null);
  useEffect(() => {
    if (moment === null) return;
    // A moment that came with an effect (the reveal's cue, the clock's start) lets it finish first.
    if (cued.current) pending.current = window.setTimeout(() => arrived.current(), READ_AFTER_CUE_MS);
    else arrived.current();
    if (moment === "question") readFor.current = slideIndex;
    return () => {
      readFor.current = null;
      stop();
    };
  }, [slideIndex, asked, moment, arrived, cued, stop]);

  // A question waiting for its reading (`clockAfterReading`) starts once
  // nothing reads it any more: read to its end, stopped, or never read.
  // The store is read, not `speaking`, which this render saw before the
  // reading above began.
  const waiting = view?.controls.readingDone ?? false;
  const dispatch = useDispatch();
  useEffect(() => {
    if (!waiting || slideIndex === null || readFor.current !== slideIndex || speaker.speaking.get() === "show") return;
    readFor.current = null;
    dispatch({ type: "readingDone", slide: slideIndex });
  }, [waiting, slideIndex, speaking, dispatch]);

  // A buzz, the question's end or its answer ends the reading, and so does switching it off.
  const nothing = reading === null;
  useEffect(() => {
    if (nothing) stop();
  }, [nothing, stop]);

  useEffect(() => stop, [stop]);

  return { kind: reading?.kind ?? null, speaking, read, stop };
}

/** What of a question can be read out, in words. */
export const READ_ALOUD_LABEL: Record<ReadAloud, StringKey> = { off: "readAloudOff", question: "readAloudQuestion", questionAndAnswers: "readAloudQuestionAndAnswers" };

/** Every choice of what to read out, in the order the pickers list them. */
export const READ_ALOUD_CHOICES = Object.keys(READ_ALOUD_LABEL) as ReadAloud[];

/**
 * What switching reading questions on reads: what the quiz reads
 * (`quiz`), or the question with its answers when the quiz reads nothing,
 * as the Director's switch says.
 */
export function readingSwitchedOn(quiz: ReadAloud): ReadAloud {
  return quiz === "off" ? "questionAndAnswers" : quiz;
}

/**
 * What a tap on the Director's Questions switch reads next: a lit switch
 * (reading anything) goes off, and a dark one reads the question with its
 * answers. A quiz that reads the question alone reaches its answers with
 * two taps.
 */
export function readingTapped(what: ReadAloud): ReadAloud {
  return what === "off" ? "questionAndAnswers" : "off";
}

/** The quizmaster's switch of reading out in the running show (`Command::SetReadAloud`). */
export interface ReadAloudSwitch {
  /** What the show reads now. */
  what: ReadAloud;
  /** What the quiz's settings read, which each new show starts with. */
  quiz: ReadAloud;
  set: (what: ReadAloud) => void;
  /** The next of `readingTapped`; a second toggle right after one is dropped (`StepGuard.flip`). */
  toggle: () => void;
}

/** The switch of reading out in `view`'s show; null while no show runs. */
export function useReadAloudSwitch(view: GameView | null): ReadAloudSwitch | null {
  const dispatch = useDispatch();
  const { steps } = useApp();
  if (!view) return null;
  const { readAloud: what } = view;
  const quiz = view.settings.readAloud;
  const set = (readAloud: ReadAloud) => {
    if (readAloud !== what) dispatch({ type: "setReadAloud", readAloud });
  };
  return { what, quiz, set, toggle: () => void steps.flip("readAloud", () => set(readingTapped(what))) };
}

/** A switch of what else the running show reads out (`Command::SetReading`). */
export interface ReadPartSwitch {
  on: boolean;
  /** On or off; a second toggle right after one is dropped (`StepGuard.flip`). */
  toggle: () => void;
}

/** Whether `view`'s show reads `part` out, by `GameView`. */
export function readsPart(view: GameView, part: ReadPart): boolean {
  return part === "correctAnswer" ? view.readCorrectAnswer : view.readInfoSlides;
}

/** The switch of reading `part` out in `view`'s show; null while no show runs. */
export function useReadPartSwitch(view: GameView | null, part: ReadPart): ReadPartSwitch | null {
  const dispatch = useDispatch();
  const { steps } = useApp();
  if (!view) return null;
  const on = readsPart(view, part);
  return { on, toggle: () => void steps.flip(`read ${part}`, () => dispatch({ type: "setReading", part, on: !on })) };
}

/**
 * How loud the voice reads: at the player's volume and, `withLevel`, the
 * quizmaster's voice level (`useSoundLevels`), which Studio, without the
 * Director's sliders, leaves out.
 */
export function useVoiceGain(withLevel = true): number {
  const level = useSoundLevels().voice;
  return (withLevel ? playerLevel(level) : 1) * playerLevel(usePlayerVolume());
}

/** `useVoiceGain`, and whether the levels it comes from have loaded (`known`); until then it is full. */
function useKnownVoiceGain(): { gain: number; known: boolean } {
  const levels = useLoadedSoundLevels();
  const volume = useLoadedPlayerVolume();
  const gain = playerLevel(levels?.voice ?? MAX_PLAYER_VOLUME) * playerLevel(volume ?? MAX_PLAYER_VOLUME);
  return { gain, known: levels !== null && volume !== null };
}

/** Whether the window's voice speaks anything now (a question, a try or a sample), so the show's music makes way. */
export function useVoiceSpeaks(): boolean {
  return useStore(speaker.speaking) !== null;
}

function sampleKey(language: QuizLanguage, voice: number): Speaker {
  return `sample ${language}-${voice}`;
}

/** Plays one voice sample at a time, as the window's voice (so it stops a reading), as loud as the player's volume. */
export function useVoiceSample(): {
  /** Some sample plays. */
  playing: boolean;
  plays: (language: QuizLanguage, voice: number) => boolean;
  play: (language: QuizLanguage, voice: number) => void;
  stop: () => void;
} {
  const now = useStore(speaker.speaking);
  const level = useLatest(playerLevel(usePlayerVolume()));
  const plays = (language: QuizLanguage, voice: number) => now === sampleKey(language, voice);
  const play = useCallback(
    (language: QuizLanguage, voice: number) => {
      const url = sampleUrl(language, voice);
      if (url) speaker.play(sampleKey(language, voice), (onEnd) => playBundled(url, level.current, onEnd));
    },
    [level],
  );
  const stop = useCallback(() => {
    const who = speaker.speaking.get();
    if (who?.startsWith("sample ")) speaker.stop();
  }, []);
  useEffect(() => stop, [stop]);
  return { playing: now?.startsWith("sample ") ?? false, plays, play, stop };
}

/** Plays a line once as a show would, rendering its clip first, to try the voice in the settings. */
export function useVoicePreview(): {
  playing: boolean;
  /** Its clip renders before it plays; over once it plays or is stopped. */
  preparing: boolean;
  play: (line: VoiceLine, gain: number) => Promise<void>;
  stop: () => void;
} {
  useEffect(watchVoices, []);
  const voices = useLatest(useStore(systemVoices));
  const playing = useStore(speaker.speaking) === "preview";
  const preparing = useStore(speaker.preparing) === "preview";
  const play = useCallback((line: VoiceLine, gain: number) => speaker.say("preview", line, gain, pickSystemVoice(voices.current, line.language), api.voiceClip(line, true)), [voices]);
  const stop = useCallback(() => speaker.stopIf("preview"), []);
  useEffect(() => stop, [stop]);
  return { playing, preparing, play, stop };
}
