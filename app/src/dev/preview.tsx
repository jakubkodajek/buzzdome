// Dev-only preview: renders a window with a mocked backend so screens can be
// checked in a normal browser. Open /preview.html?window=host&scene=running
// (add &theme=builtin.neon for another look).

import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import React from "react";
import ReactDOM from "react-dom/client";
import demoQuiz from "../../../samples/demo-quiz.json";
import csInstructions from "../../../crates/quiz-ai/src/instructions/cs.md?raw";
import enInstructions from "../../../crates/quiz-ai/src/instructions/en.md?raw";
import { installBrowserGuard } from "../browser-guard";
import { setBodyText } from "../editor/slides";
import { rightAnswers } from "../quiz";
import { answerShares, NO_CONTROLS } from "../host/preview";
import { ANSWER_BUTTONS, DEFAULT_QUIZ_SETTINGS, DEFAULT_WELCOME, MAX_BOARD_COLUMNS, MAX_BOARD_ROWS, MAX_NAME_CHARS, MAX_PLAYER_VOLUME, MAX_POINTS, MAX_TEXT_SIZE, MAX_TIME_LIMIT_S, TEXT_LIMITS } from "../bindings/Constants";
import type {
  Background,
  BoardChange,
  Checked,
  Command,
  GameView,
  HostProblem,
  IconColor,
  LayoutItem,
  LightColours,
  LightsSetup,
  MediaLibrary,
  MediaNow,
  NextStep,
  NowPlaying,
  Pad,
  PlayerCommand,
  PlayerView,
  QuestionSlide,
  Quiz,
  SheetImport,
  ShowResults,
  SlideStyle,
  SoundBoard,
  SoundChannel,
  SoundClip,
  SoundLevels,
  TimerDesign,
  ValidationError,
  VideoClip,
  Welcome,
} from "../types";
import "../styles.css";
import { BUILTIN_THEMES } from "../bindings/BuiltinThemes";

// The backend fills serde defaults; the raw JSON file leaves them out.
const quiz = {
  ...demoQuiz,
  slides: demoQuiz.slides.map((slide) => ({
    notes: "",
    answers: [],
    correct: [],
    pointsEnd: null,
    penalty: 0,
    picture: null,
    video: null,
    sound: null,
    background: null,
    text: "",
    ...slide,
  })),
} as unknown as Quiz;
const params = new URLSearchParams(location.search);
const windowLabel = params.get("window") === "host" ? "host" : "director";
const scene = params.get("scene") ?? "running";
/** What the media player plays at first: `picture`, `video` or `broken`, a picture that does not load (for the projector's overlay). */
const playing = params.get("media");
/** A theme id to draw the screens in; the default when missing. */
const theme = params.get("theme");
/** A design to draw the scene's question clock in (`TimerDesign`); the slide's own when missing. */
const timer = params.get("timer") as TimerDesign | null;
/** `damaged`: the last show's journal does not read; `failing`: resuming the last show fails; `none`: there is no last show. */
const resume = params.get("resume");
/** `full`: the running show's journal refuses writes, as on a full disk; `broken`: it cannot be repaired; `hangs`: a write does not finish. */
const saving = params.get("saving");
/** `unreadable`: the editor's draft does not read; `failing`: writing it fails, as on a full disk; `busy`: a sheet import does not finish; `unsaved`: it has changes its quiz file does not have; `changed`: it has, and its quiz file changed on disk since, so Save asks until a save renews it. */
const draft = params.get("draft");
/** `long`: the draft's quiz file is deep in a synced folder with long names, as on OneDrive (the editor's status bar). */
const sourcePath = params.get("path") === "long" ? "C:\\Users\\Moderator\\OneDrive - Spolek přátel hospodských kvízů\\Dokumenty\\Kvízy 2026\\Prosinec\\Vánoční hospodský kvíz – finální verze pro tisk a projektor (opravená).quiz" : "C:\\Kvizy\\hospodsky-kviz.quiz";
/** Whether the draft's changed quiz file (`draft=changed`) was saved over or away from, so Save no longer asks. */
let changedFileSaved = false;
/** The AI assistant's model: `none` is not chosen yet; `offline`: its server does not answer; `slow`: asking it never ends; `fail`: its answer is not changes; `webpartly`: some web pages could not be read. */
const aiModel = params.get("ai");
/** `found=none|empty|one`: the model servers the AI settings find on this computer (default: Ollama with three models and LM Studio with one). */
const aiFound = params.get("found");
/** Whether the speech recognition model is downloaded in the preview (`listener=missing` for not). */
let listenerInstalled = params.get("listener") !== "missing";
/** `problems=warnings`: the editor's quiz has warnings only (it plays); `both`: a problem to fix too. */
const quizChecks = params.get("problems");
/** `recent=gone`: the recent quiz files are no longer where they were, as after they were deleted. */
const recentGone = params.get("recent") === "gone";
/** `available`: the update server offers a newer version; `installing`: it also downloads without end once asked; `unreachable`: the server cannot be asked. */
const update = params.get("update");
/** `slide`: the fourth slide has no answers list, so it fails to render; `view`: the show's view has no players, so the Director's screen does. */
const broken = params.get("broken");
/** `refused`: the backend refuses every lights setup the Lights tab stores; `refusedAtStart`: the setup kept was refused at start and copied aside. */
const lightsStore = params.get("lights");
/** `one`: only the laptop's screen, the Director's, is connected. */
const oneMonitor = params.get("monitors") === "one";
/** `stalls`: the voices download connects without end, as on a captive network. */
const voicesStall = params.get("voices") === "stalls";
/** `rawOnly`: a chosen device is connected that the app reads raw reports only from, so it reads no buzzer. */
const receiverRawOnly = params.get("receiver") === "rawOnly";
/** The slides, the fourth broken when asked (`broken`). */
const maybeBroken = (slides: Quiz["slides"]): Quiz["slides"] =>
  broken === "slide" ? slides.map((slide, i) => (i === 3 ? ({ ...slide, answers: null } as unknown as Quiz["slides"][number]) : slide)) : slides;
/** The editor's drafts are numbered as the backend names their folders. */
let drafts = 1;
/** What the editor last wrote into the first draft, which it loads again when it opens again. */
let firstDraft: { quiz: Quiz; unsaved: boolean } | null = null;
/** The quizmaster's own AI instructions; null while they are the default ones. */
let aiInstructions: string | null = null;

const NAMES = ["Kvízožrouti", "U Tří Lvů", "Mozkovna", "Hospodští géniové", "Tým Rychlík", "Bezejmenní", "Šprti", "Lvíčata"];

function players(overrides: Partial<PlayerView>[] = []): PlayerView[] {
  const list = NAMES.map((name, i) => ({
    buzzer: i + 1,
    name,
    score: [420, 395, 395, 310, 280, 150, 95, 40][i],
    enabled: true,
    totalAnswerMs: 30_000 + i * 1_700,
    rank: i + 1,
    answered: false,
    answer: null,
    answerCorrect: null,
    answerMs: null,
    lockedOut: false,
    joinsNext: false,
    delta: null,
    joker: { on: false, chosen: false, left: 0, canChange: false },
    ...overrides[i],
  }));
  return list;
}

/** A team name as long as a name may be, for the projector's scenes with long names. */
const LONG_NAME = "Hospodští géniové z Dolní Lhoty nad Vltavou a okolí, z.s.";

/** A word with no place to break it, for the projector's scenes with long words. */
const LONG_WORD = "Donaudampfschiffahrtselektrizitätenhauptbetriebswerkbauunterbeamtengesellschaft";

/** Czech words up to `n` characters, for the scenes with texts as long as the quiz format allows. */
const words = (n: number) => "Pražský hrad a Karlův most patří mezi nejnavštěvovanější památky v celé republice ".repeat(Math.ceil(n / 80)).slice(0, n).trimEnd();

/** A slide's style with every text at the largest size the editor allows. */
const LARGEST: SlideStyle = { headline: { size: MAX_TEXT_SIZE }, text: { size: MAX_TEXT_SIZE }, answers: { size: MAX_TEXT_SIZE } };

/**
 * A full event: `n` teams, ranked by falling score, the first `answeredBy`
 * of them having answered, for the projector's scenes with many teams.
 */
function crowd(n: number, answeredBy = 0): PlayerView[] {
  const [first] = players();
  return Array.from({ length: n }, (_, i) => ({
    ...first,
    buzzer: i + 1,
    name: i < NAMES.length ? NAMES[i] : `Tým ${i + 1}`,
    score: 900 - i * 17,
    totalAnswerMs: 30_000 + i * 900,
    rank: i + 1,
    answered: i < answeredBy,
  }));
}

/** Twenty team names as long as Czech clubs, schools and pubs write them, for the scenes of a December show. */
const LONG_TEAMS = [
  "Hospodští géniové z Dolní Lhoty nad Vltavou a okolí, z.s.",
  "Sdružení přátel kvízů a dobrého piva Říčany",
  "Žluťoučcí koníčci z Příbramě",
  "Čtvrtek večer u Šárky, Břetislava a ostatních",
  "Kulturní spolek Třebíč – mladší dorost",
  "Ředitelství pro nepřetržitou zábavu Šumperk",
  "Šestnáctá základní škola, 9.B, třída profesora Čermáka",
  "Dobrovolní hasiči Horní Dolní Újezd nad Lesy",
  "Zlatá Čeština — Špičkoví Přemýšlivci Žďár nad Sázavou",
  "Úplně všichni dohromady a ještě trochu víc, spolek",
  "Ústav pro studium záhad a hádanek, Ostrava-Poruba",
  "Čeští Ježci",
  "Fanklub Václava Žižky z Trocnova",
  "Přátelé Černého Pivovaru, pobočka Hřensko",
  "Ďábelská Šestka",
  "Rodina Nováků-Dvořáků z Úpice",
  "Řezníci a pekaři, spol. s r.o. v likvidaci",
  "Dívčí válka — Nová generace (ž. 18+)",
  "Ostravští ježibaby a čarodějové",
  "Tým Číslo Dvacet",
];

/** A December show: 20 teams with those names, the first `answeredBy` of them having answered. */
const longCrowd = (answeredBy = 0): PlayerView[] => crowd(20, answeredBy).map((p, i) => ({ ...p, name: LONG_TEAMS[i] }));

/** A song for the scenes with media: played on demand, its chorus only. */
const SONG: SoundClip = {
  file: "media/song.mp3",
  start: "onDemand",
  repeat: false,
  volume: 80,
  part: { fromMs: 15_000, toMs: 45_000 },
  gainDb: -2.5,
  replay: { part: { fromMs: 45_000, toMs: null }, delayMs: 1_000 },
};

/**
 * A video for the scenes with one (a file generated locally, see
 * .gitignore): its part from 0:05 to 0:20 at 150 %, under a mosaic, and
 * from 0:25 again after the reveal.
 */
const VIDEO: VideoClip = {
  file: "media/clip.webm",
  autoplay: true,
  introPauseMs: 0,
  muted: false,
  repeat: false,
  volume: 60,
  speed: 150,
  part: { fromMs: 5_000, toMs: 20_000 },
  effect: "mosaic",
  replay: { part: { fromMs: 25_000, toMs: null }, delayMs: 0 },
};

/** A slide's own look: a gradient behind it, a left-aligned serif headline, see-through answers. */
const STYLE: SlideStyle = {
  fill: { from: "#0B1E3F", to: "#3A6EA5CC", kind: "diagonal" },
  headline: { color: "#FFCC00", font: "Georgia", size: 80, italic: true, align: "left", shadowColor: "#FF000080" },
  text: { underline: true, fill: { from: "#00000099", to: "#00000033", kind: "horizontal" } },
  answers: { fill: { from: "#FFFFFF", to: "#B8C8D8", kind: "vertical" }, color: "#102030", transparency: 20, align: "left", bold: false },
};

/** A welcome screen with everything on it. */
const WELCOME: Welcome = { on: true, heading: "Páteční kvíz", logo: "media/landscape.svg", intro: "media/landscape.svg", introSound: false, footer: "Začínáme ve 20:00, týmy po čtyřech" };
/** A welcome heading and footer as long as the quiz format allows, in Czech with its diacritics. */
const LONG_HEADING = "Vánoční hospodský kvíz Sdružení přátel Říčan a okolí, ročník 2026 – velké finále roku".slice(0, TEXT_LIMITS.welcomeHeading);
const LONG_FOOTER = "Vstupné dobrovolné, výtěžek jde na opravu kostela sv. Petra a Pavla; týmy po čtyřech, začínáme přesně ve 20:00, občerstvení u baru".slice(0, TEXT_LIMITS.welcomeFooter);

/** A billboard laid out freely: its picture at the left, the title and text beside it, a picture and a text box of its own. */
const FREE_BILLBOARD: LayoutItem[] = [
  { kind: "part", part: "media", x: 60, y: 140, w: 860, h: 800 },
  { kind: "part", part: "title", x: 980, y: 140, w: 880, h: 260 },
  { kind: "part", part: "text", x: 980, y: 420, w: 880, h: 200 },
  { kind: "picture", file: "media/landscape.svg", x: 1380, y: 660, w: 480, h: 300 },
  { kind: "text", text: "Kolo 1 ze 4", style: { bold: true, align: "left" }, x: 980, y: 700, w: 380, h: 120 },
];

/** A question laid out freely: a smaller clock bar, the question and answers at the left, the picture at the right. */
const FREE_QUESTION: LayoutItem[] = [
  { kind: "part", part: "timer", x: 0, y: 0, w: 1920, h: 120 },
  { kind: "part", part: "question", x: 60, y: 160, w: 1080, h: 260 },
  { kind: "part", part: "answers", x: 40, y: 440, w: 1120, h: 600 },
  { kind: "part", part: "media", x: 1200, y: 180, w: 680, h: 840 },
];

/** A picture behind a slide, with the options a new background gets. */
const BACKGROUND: Background = { file: "media/landscape.svg", repeat: true, muted: true, sync: false };

/** A scene's view; `nextStep` is what its Next does. */
function view(partial: Partial<GameView>, nextStep: NextStep | null = null): GameView {
  const shown: Omit<GameView, "answerShares"> = {
    quizTitle: quiz.title,
    slideIndex: 1,
    slideCount: quiz.slides.length,
    phase: { phase: "question", step: "ready" },
    slide: quiz.slides[1],
    nextSlide: 2,
    previousSlide: 0,
    clock: null,
    players: players(),
    teams: [],
    enabledCount: 8,
    answeredCount: 0,
    answerCounts: null,
    results: null,
    buzzed: null,
    buzzes: [],
    leaderboardVisible: false,
    controls: { ...NO_CONTROLS, next: true, goTo: true },
    onHold: false,
    videoPlays: 0,
    askings: 0,
    stepNo: 0,
    autoStep: null,
    stepHeld: false,
    settings: DEFAULT_QUIZ_SETTINGS,
    readAloud: DEFAULT_QUIZ_SETTINGS.readAloud,
    readCorrectAnswer: DEFAULT_QUIZ_SETTINGS.readCorrectAnswer,
    readInfoSlides: DEFAULT_QUIZ_SETTINGS.readInfoSlides,
    music: null,
    welcome: null,
    introSound: false,
    buzzersHeld: false,
    ...partial,
  };
  // What Next does, as `Game::controls` says it for the scene (`Game::next_step`); none where Next is not offered.
  // Go to final and Start over as `Game::controls` gives them in the scene's phase (mock data, not a rule the UI uses).
  const phase = shown.phase.phase;
  const before = phase === "welcome" || phase === "lobby";
  const controls = {
    ...shown.controls,
    goToFinal: shown.controls.goTo && phase !== "final",
    startOver: shown.controls.goTo && !before,
    nextStep: shown.controls.next ? nextStep : null,
  };
  return { ...shown, controls, answerShares: answerShares(shown.slide) };
}

const answered: Partial<PlayerView>[] = [
  { answered: true, answer: "b", answerCorrect: true, answerMs: 3200 },
  { answered: true, answer: "b", answerCorrect: true, answerMs: 4100 },
  { answered: true, answer: "a", answerCorrect: false, answerMs: 5200 },
  {},
  { answered: true, answer: "c", answerCorrect: false, answerMs: 7900 },
];

const SCENES: Record<string, GameView | null> = {
  none: null,
  // Two buzzers paired with prepared teams, three still without a team.
  lobby: view({
    phase: { phase: "lobby" },
    slide: null,
    nextSlide: 0,
    previousSlide: null,
    players: players([{}, {}, { name: "" }, { name: "" }, { name: "" }]).slice(0, 5),
    teams: [
      { name: NAMES[0], buzzer: 1 },
      { name: "Pivní rytíři", buzzer: null },
      { name: NAMES[1], buzzer: 2 },
      { name: "Sovy", buzzer: null },
    ],
  }, "startQuiz"),
  // A late team on buzzer 150: its cell comes after the first 100 numbers.
  lobbyHighBuzzer: view({
    phase: { phase: "lobby" },
    slide: null,
    nextSlide: 0,
    previousSlide: null,
    players: [...players([{}, {}, { name: "" }, { name: "" }, { name: "" }]).slice(0, 5), { ...players([{}])[0], buzzer: 150, name: "Pozdní tým" }],
  }, "startQuiz"),
  // The screen the show opens on: the logo by the heading, the intro picture, the footer.
  welcome: view({ phase: { phase: "welcome" }, slide: null, welcome: WELCOME, buzzersHeld: true }, "registration"),
  // The same with the intro video, looping without its sound.
  welcomeVideo: view({ phase: { phase: "welcome" }, slide: null, welcome: { ...WELCOME, intro: VIDEO.file, introSound: true }, introSound: true, buzzersHeld: true }, "registration"),
  // A heading and a footer as long as the format allows (AD-33): each on two lines at most, drawn smaller, by the logo and without it.
  welcomeLong: view({ phase: { phase: "welcome" }, slide: null, welcome: { ...WELCOME, heading: LONG_HEADING, footer: LONG_FOOTER }, buzzersHeld: true }, "registration"),
  welcomeLongNoLogo: view({ phase: { phase: "welcome" }, slide: null, welcome: { ...WELCOME, logo: null, heading: LONG_HEADING, footer: LONG_FOOTER }, buzzersHeld: true }, "registration"),
  // A heading that is one long word: it breaks only at the floor.
  welcomeLongWord: view({ phase: { phase: "welcome" }, slide: null, welcome: { ...WELCOME, heading: LONG_WORD, footer: `${LONG_WORD} ${LONG_WORD}`.slice(0, TEXT_LIMITS.welcomeFooter) }, buzzersHeld: true }, "registration"),
  billboard: view({ phase: { phase: "billboard" }, slideIndex: 0, slide: quiz.slides[0] }, "nextSlide"),
  ready: view({}, "startQuestion"),
  running: view({
    phase: { phase: "question", step: "running", clock: { limitMs: 20000, elapsedBeforeMs: 0, runningSinceMs: 0, pressesFromMs: 0 } },
    clock: { limitMs: 20000, remainingMs: 12400, elapsedMs: 7600, running: true, points: 81 },
    players: players(answered),
    answeredCount: 4,
    controls: { ...NO_CONTROLS, next: true, pauseClock: true, closeQuestion: true, restartQuestion: true },
  }, "endQuestion"),
  closed: view({
    phase: { phase: "question", step: "closed" },
    players: players(answered),
    answeredCount: 4,
    answerCounts: [1, 2, 1, 0],
    results: { right: 2, wrong: 2, none: 1 },
    controls: { ...NO_CONTROLS, next: true, goTo: true },
  }, "showAnswer"),
  revealed: view({
    phase: { phase: "question", step: "revealed", winner: null },
    results: { right: 2, wrong: 2, none: 1 },
    players: players(answered.map((a, i) => ({ ...a, delta: [84, 80, 0, 0, 0][i] || null }))),
    answeredCount: 4,
    answerCounts: [1, 2, 1, 0],
  }, "nextSlide"),
  // The same with the answer chart on (quiz setting answerChart).
  chart: view({
    phase: { phase: "question", step: "revealed", winner: null },
    results: { right: 2, wrong: 2, none: 1 },
    players: players(answered.map((a, i) => ({ ...a, delta: [84, 80, 0, 0, 0][i] || null }))),
    answeredCount: 4,
    answerCounts: [1, 2, 1, 0],
    settings: { ...DEFAULT_QUIZ_SETTINGS, answerChart: true },
  }, "nextSlide"),
  buzzed: view({
    phase: { phase: "question", step: "buzzed", buzzer: 3, button: "big", clock: { limitMs: 30000, elapsedBeforeMs: 4300, runningSinceMs: null, pressesFromMs: 0 } },
    slideIndex: 7,
    slide: quiz.slides[7],
    clock: { limitMs: 30000, remainingMs: 25700, elapsedMs: 4300, running: false, points: 129 },
    buzzed: 3,
    buzzes: [{ buzzer: 3, button: "big", state: "answering" }],
    controls: { ...NO_CONTROLS, judge: true, restartQuestion: true },
  }),
  // A fastest-finger question whose time ran out with no buzz judged right: the bar says so, the trophy keeps the points the clock stopped at.
  timeUp: view({
    phase: { phase: "question", step: "closed" },
    slideIndex: 7,
    slide: quiz.slides[7],
    questionEnd: { timedOut: true, points: 48 },
    controls: { ...NO_CONTROLS, next: true, goTo: true },
  }, "showAnswer"),
  // Teams 2, 4 and 7 buzzed in that order; 2 was wrong, 4 answers, 7 waits its turn.
  queue: view({
    phase: { phase: "question", step: "buzzed", buzzer: 4, button: "big", clock: { limitMs: 30000, elapsedBeforeMs: 4300, runningSinceMs: null, pressesFromMs: 0 } },
    slideIndex: 7,
    slide: quiz.slides[7],
    clock: { limitMs: 30000, remainingMs: 25700, elapsedMs: 4300, running: false, points: 129 },
    players: players([{}, { lockedOut: true, delta: -20 }]),
    buzzed: 4,
    buzzes: [
      { buzzer: 2, button: "big", state: "wrong" },
      { buzzer: 4, button: "big", state: "answering" },
      { buzzer: 7, button: "big", state: "waiting" },
    ],
    controls: { ...NO_CONTROLS, judge: true, restartQuestion: true },
  }),
  // Two teams play their joker on the running question; the Director's Teams tab plays them.
  jokers: view({
    phase: { phase: "question", step: "running", clock: { limitMs: 20000, elapsedBeforeMs: 0, runningSinceMs: 0, pressesFromMs: 0 } },
    clock: { limitMs: 20000, remainingMs: 12400, elapsedMs: 7600, running: true, points: 81 },
    players: players(answered.map((a, i) => ({ ...a, joker: { on: i === 1 || i === 3, chosen: i === 1 || i === 3, left: i === 1 || i === 3 ? 1 : 2, canChange: true } }))),
    answeredCount: 4,
    controls: { ...NO_CONTROLS, next: true, pauseClock: true, closeQuestion: true, restartQuestion: true, setJoker: true },
    settings: { ...DEFAULT_QUIZ_SETTINGS, jokers: 2 },
  }, "endQuestion"),
  // The same with two names as long as a name may be (AD-31): the badge stays whole on one line, the names end in an ellipsis.
  jokersLong: view({
    phase: { phase: "question", step: "running", clock: { limitMs: 20000, elapsedBeforeMs: 0, runningSinceMs: 0, pressesFromMs: 0 } },
    clock: { limitMs: 20000, remainingMs: 12400, elapsedMs: 7600, running: true, points: 81 },
    players: players(answered.map((a, i) => ({ ...a, name: i === 1 ? LONG_NAME : i === 3 ? "Zlatá Čeština — Špičkoví Přemýšlivci ze Žďáru nad Sázavou, z.s.".slice(0, MAX_NAME_CHARS) : NAMES[i], joker: { on: i === 1 || i === 3, chosen: i === 1 || i === 3, left: 1, canChange: true } }))),
    answeredCount: 4,
    controls: { ...NO_CONTROLS, next: true, pauseClock: true, closeQuestion: true, restartQuestion: true, setJoker: true },
    settings: { ...DEFAULT_QUIZ_SETTINGS, jokers: 2 },
  }, "endQuestion"),
  ffJoker: view({
    phase: { phase: "question", step: "revealed", winner: 3 },
    slideIndex: 7,
    slide: quiz.slides[7],
    players: players([{}, {}, { delta: 258, joker: { on: true, chosen: true, left: 0, canChange: false } }]),
    settings: { ...DEFAULT_QUIZ_SETTINGS, jokers: 1 },
  }, "nextSlide"),
  ffRevealed: view({
    phase: { phase: "question", step: "revealed", winner: 3 },
    slideIndex: 7,
    slide: quiz.slides[7],
    players: players([{}, {}, { delta: 129 }]),
  }, "nextSlide"),
  sixAnswers: view({
    phase: { phase: "question", step: "revealed", winner: 3 },
    slideIndex: 8,
    slide: quiz.slides[8],
    players: players([{}, {}, { delta: 150 }]),
  }, "nextSlide"),
  sixAnswersPicture: view({ slideIndex: 8, slide: { ...quiz.slides[8], picture: "media/landscape.svg" } }, "startQuestion"),
  explanation: view({ phase: { phase: "explanation" }, slideIndex: 4, slide: quiz.slides[4] }, "nextSlide"),
  leaderboard: view({ phase: { phase: "endOfRound" }, slideIndex: 5, slide: quiz.slides[5] }, "nextSlide"),
  overlay: view({ leaderboardVisible: true }, "startQuestion"),
  // The leaderboard over a slide with its own background picture (DB-24): on a 16:10 or 4:3 projector the bars above
  // and below the stage show the leaderboard's background too, not the slide's.
  overlayOverBackground: view({ leaderboardVisible: true, slide: { ...quiz.slides[1], background: BACKGROUND } as Quiz["slides"][number] }, "startQuestion"),
  final3: view({ phase: { phase: "final", step: 3 }, slideIndex: quiz.slides.length, slide: null, nextSlide: null, previousSlide: quiz.slides.length - 1 }, { finalStep: { place: null } }),
  // The final ranking's first step, before the third place shows.
  final0: view({ phase: { phase: "final", step: 0 }, slideIndex: quiz.slides.length, slide: null, nextSlide: null, previousSlide: quiz.slides.length - 1 }, { finalStep: { place: 3 } }),
  // The last slide of the quiz, from which Next opens the final ranking.
  lastSlide: view({
    phase: { phase: "endOfRound" },
    slideIndex: quiz.slides.length - 1,
    slide: quiz.slides[quiz.slides.length - 1],
    nextSlide: quiz.slides.length,
    previousSlide: quiz.slides.length - 2,
  }, "finalRanking"),
  // A running question with every extra command in the Director: its sound, reading it out, its video, and the step the show takes by itself.
  crowded: view({
    slideIndex: 2,
    slide: { ...quiz.slides[2], video: VIDEO, sound: SONG },
    phase: { phase: "question", step: "running", clock: { limitMs: 20000, elapsedBeforeMs: 0, runningSinceMs: 0, pressesFromMs: 0 } },
    clock: { limitMs: 20000, remainingMs: 12000, elapsedMs: 8000, running: true, points: 81 },
    controls: { ...NO_CONTROLS, next: true, pauseClock: true, closeQuestion: true, playVideo: true, restartQuestion: true },
    autoStep: { action: "reveal", inMs: 3000, totalMs: 5000 },
    settings: { ...DEFAULT_QUIZ_SETTINGS, readAloud: "question" },
    readAloud: "question",
  }, "endQuestion"),
  // Two winners share first place and two teams third (1, 1, 3, 3): no second place.
  finalShared: view({
    phase: { phase: "final", step: 3 },
    slideIndex: quiz.slides.length,
    slide: null,
    players: players([{ score: 420, rank: 1 }, { score: 420, rank: 1 }, { score: 395, rank: 3 }, { score: 395, rank: 3 }]),
  }, { finalStep: { place: null } }),
  // The demo quiz's final slide, with the winners' music to play on demand.
  finalSlide: view({ phase: { phase: "final", step: 3 }, slideIndex: quiz.slides.length - 1, slide: { ...quiz.slides[quiz.slides.length - 1], sound: SONG } }, { finalStep: { place: null } }),
  picture: view({
    phase: { phase: "question", step: "ready" },
    slide: { ...quiz.slides[1], picture: "media/landscape.svg", sound: SONG },
  }, "startQuestion"),
  // The same question revealed: the song's replay part plays after its delay.
  pictureRevealed: view({
    phase: { phase: "question", step: "revealed", winner: null },
    slide: { ...quiz.slides[1], picture: "media/landscape.svg", sound: SONG },
  }, "nextSlide"),
  billboardPicture: view({ phase: { phase: "billboard" }, slideIndex: 0, slide: { ...quiz.slides[0], picture: "media/landscape.svg" } }, "nextSlide"),
  // A title that is a web address, and a text with a word as long as a title may be (AD-29): they wrap on the stage.
  urlBillboard: view({ phase: { phase: "billboard" }, slideIndex: 0, slide: { ...quiz.slides[0], title: "www.hospodskykvizostrava.cz/registrace", text: "Výsledky najdete na https://www.facebook.com/hospodskykvizostravaporuba/posts" } as Quiz["slides"][number] }, "nextSlide"),
  longWordBillboard: view({ phase: { phase: "billboard" }, slideIndex: 0, slide: { ...quiz.slides[0], title: LONG_WORD, text: `${LONG_WORD} ${LONG_WORD}` } as Quiz["slides"][number] }, "nextSlide"),
  // A picture with a text as long as the format allows (AD-35): the picture keeps 40 % of the stage, the text is drawn smaller.
  fullBillboardPicture: view({ phase: { phase: "billboard" }, slideIndex: 0, slide: { ...quiz.slides[0], picture: "media/landscape.svg", text: words(TEXT_LIMITS.text) } as Quiz["slides"][number] }, "nextSlide"),
  fullExplanationPicture: view({ phase: { phase: "explanation" }, slideIndex: 4, slide: { ...quiz.slides[4], picture: "media/landscape.svg", text: words(TEXT_LIMITS.text) } as Quiz["slides"][number] }, "nextSlide"),
  background: view({ phase: { phase: "billboard" }, slideIndex: 0, slide: { ...quiz.slides[0], background: BACKGROUND } }, "nextSlide"),
  // A ring clock with the longest time limit (AD-53): four digits inside the ring.
  ringLongClock: view({ slide: { ...quiz.slides[1], timeLimitS: MAX_TIME_LIMIT_S, style: { timer: "ring" } } as Quiz["slides"][number] }, "startQuestion"),
  // A question's video in each step, with its effect fading over the answer time.
  videoReady: view({ slideIndex: 2, slide: { ...quiz.slides[2], video: VIDEO } }, "startQuestion"),
  videoRunning: view({
    slideIndex: 2,
    slide: { ...quiz.slides[2], video: VIDEO },
    phase: { phase: "question", step: "running", clock: { limitMs: 20000, elapsedBeforeMs: 0, runningSinceMs: 0, pressesFromMs: 0 } },
    clock: { limitMs: 20000, remainingMs: 12000, elapsedMs: 8000, running: true, points: 81 },
    controls: { ...NO_CONTROLS, next: true, pauseClock: true, closeQuestion: true, playVideo: true, restartQuestion: true },
  }, "endQuestion"),
  videoBlur: view({
    slideIndex: 2,
    slide: { ...quiz.slides[2], video: { ...VIDEO, effect: "blur" } },
    phase: { phase: "question", step: "running", clock: { limitMs: 20000, elapsedBeforeMs: 0, runningSinceMs: 0, pressesFromMs: 0 } },
    clock: { limitMs: 20000, remainingMs: 10000, elapsedMs: 10000, running: false, points: 81 },
    controls: { ...NO_CONTROLS, next: true, resumeClock: true, closeQuestion: true, playVideo: true, restartQuestion: true },
  }, "endQuestion"),
  videoClosed: view({
    slideIndex: 2,
    slide: { ...quiz.slides[2], video: VIDEO },
    phase: { phase: "question", step: "closed" },
    onHold: true,
    controls: { ...NO_CONTROLS, next: true, goTo: true, playVideo: true },
  }, "showAnswer"),
  videoRevealed: view({ slideIndex: 2, slide: { ...quiz.slides[2], video: VIDEO }, phase: { phase: "question", step: "revealed", winner: null }, onHold: true }, "nextSlide"),
  // A video that waits for the quizmaster, before and after Play video.
  videoWaiting: view({
    phase: { phase: "billboard" },
    slideIndex: 0,
    slide: { ...quiz.slides[0], video: { ...VIDEO, autoplay: false, effect: null } },
    controls: { ...NO_CONTROLS, next: true, playVideo: true, goTo: true },
  }, "nextSlide"),
  videoPlayed: view({
    phase: { phase: "billboard" },
    slideIndex: 0,
    slide: { ...quiz.slides[0], video: { ...VIDEO, autoplay: false, effect: null } },
    controls: { ...NO_CONTROLS, next: true, playVideo: true, goTo: true },
    videoPlays: 1,
    autoStep: null,
    settings: DEFAULT_QUIZ_SETTINGS,
  }, "nextSlide"),
  brokenBackground: view({ phase: { phase: "billboard" }, slideIndex: 0, slide: { ...quiz.slides[0], background: { ...BACKGROUND, file: "media/missing.png" } } }, "nextSlide"),
  styled: view({ slide: { ...quiz.slides[1], style: STYLE } }, "startQuestion"),
  // A full event: 50 buzzers registered, 46 of them still to answer, a ranking of 47 that pages.
  crowdLobby: view({ phase: { phase: "lobby" }, slide: null, players: crowd(50) }, "startQuiz"),
  // The same with a quiz title as long as a title may be (DB-26) and with one that is one long word: the title is drawn
  // smaller, on two lines at most, so the hint and every row of the grid stay between the header and the footer.
  crowdLobbyLongTitle: view({ phase: { phase: "lobby" }, slide: null, players: crowd(50), quizTitle: "Velký vánoční hospodský kvíz Spolku přátel hospodských kvízů z Ostravy-Poruby 26" }, "startQuiz"),
  lobbyLongWordTitle: view({ phase: { phase: "lobby" }, slide: null, players: crowd(50), quizTitle: LONG_WORD }, "startQuiz"),
  crowd: view({
    phase: { phase: "question", step: "running", clock: { limitMs: 20000, elapsedBeforeMs: 0, runningSinceMs: 0, pressesFromMs: 0 } },
    clock: { limitMs: 20000, remainingMs: 4400, elapsedMs: 15600, running: true, points: 81 },
    players: crowd(50, 4),
    enabledCount: 50,
    answeredCount: 4,
    controls: { ...NO_CONTROLS, next: true, pauseClock: true, closeQuestion: true, restartQuestion: true },
  }, "endQuestion"),
  // The waiting strip's edges: as many waiting as it has cells, and more than that (its last cell counts the rest).
  crowd52: view({
    phase: { phase: "question", step: "running", clock: { limitMs: 20000, elapsedBeforeMs: 0, runningSinceMs: 0, pressesFromMs: 0 } },
    clock: { limitMs: 20000, remainingMs: 4400, elapsedMs: 15600, running: true, points: 81 },
    players: crowd(52),
    enabledCount: 52,
    answeredCount: 0,
    controls: { ...NO_CONTROLS, next: true, pauseClock: true, closeQuestion: true, restartQuestion: true },
  }, "endQuestion"),
  crowd60: view({
    phase: { phase: "question", step: "running", clock: { limitMs: 20000, elapsedBeforeMs: 0, runningSinceMs: 0, pressesFromMs: 0 } },
    clock: { limitMs: 20000, remainingMs: 4400, elapsedMs: 15600, running: true, points: 81 },
    players: crowd(60),
    enabledCount: 60,
    answeredCount: 0,
    controls: { ...NO_CONTROLS, next: true, pauseClock: true, closeQuestion: true, restartQuestion: true },
  }, "endQuestion"),
  // A big show on the bar clock, which leaves the strip the least room: 70 teams on buzzers 60 to 129, so cells of three digits and one counting the rest.
  crowdBar: view({
    phase: { phase: "question", step: "running", clock: { limitMs: 20000, elapsedBeforeMs: 0, runningSinceMs: 0, pressesFromMs: 0 } },
    clock: { limitMs: 20000, remainingMs: 4400, elapsedMs: 15600, running: true, points: 81 },
    slide: { ...quiz.slides[1], style: { timer: "bar" } },
    players: crowd(70).map((player) => ({ ...player, buzzer: player.buzzer + 59 })),
    enabledCount: 70,
    answeredCount: 0,
    controls: { ...NO_CONTROLS, next: true, pauseClock: true, closeQuestion: true, restartQuestion: true },
  }, "endQuestion"),
  // A question with its own answer style, revealed: the wrong answers fade on the slide's own fill.
  styledRevealed: view({ phase: { phase: "question", step: "revealed", winner: null }, slide: { ...quiz.slides[1], style: STYLE } }, "nextSlide"),
  // Answers in a text colour of the slide's own on the theme's fill, revealed: the wrong ones keep that colour under a light veil.
  ownColorRevealed: view({ phase: { phase: "question", step: "revealed", winner: null }, slide: { ...quiz.slides[1], style: { answers: { color: "#FFD54A" } } } }, "nextSlide"),
  // A fill of the slide's own that mostly shows through, no colour of its own, revealed: the theme's faded text under the full veil.
  seeThroughRevealed: view(
    { phase: { phase: "question", step: "revealed", winner: null }, slide: { ...quiz.slides[1], style: { answers: { fill: { from: "#3A1C71", to: "#D76D77", kind: "horizontal" }, transparency: 70 } } } },
    "nextSlide",
  ),
  crowdLeaderboard: view({ phase: { phase: "endOfRound" }, slideIndex: 5, slide: { ...quiz.slides[5], title: "" } as Quiz["slides"][number], players: crowd(47) }, "nextSlide"),
  crowdOverlay: view({ leaderboardVisible: true, players: crowd(47) }, "startQuestion"),
  // An end of round title as long as it may be (TEXT_LIMITS.title) over a full leaderboard.
  longTitleLeaderboard: view({ phase: { phase: "endOfRound" }, slideIndex: 5, slide: { ...quiz.slides[5], title: "Které z následujících měst neleží na řece a přitom má historické centrum zapsané" } as Quiz["slides"][number], players: crowd(47) }, "nextSlide"),
  // Names and texts as long as they may be: the buzz bar, the podium, a question and answers that need smaller text.
  // Scores as large as a score gets (MAX_POINTS) and below zero beside names as long as a name may be (AD-32): every score whole.
  bigScores: view({ phase: { phase: "endOfRound" }, slideIndex: 5, slide: quiz.slides[5], players: players([{ name: LONG_NAME, score: MAX_POINTS }, { score: 99_999 }, { name: LONG_NAME.slice(0, MAX_NAME_CHARS) }, {}, {}, {}, { score: -1_234 }, { name: LONG_NAME, score: -12_345 }]) }, "nextSlide"),
  bigScoresOverlay: view({ leaderboardVisible: true, players: players([{ name: LONG_NAME, score: MAX_POINTS }, { score: 99_999 }, {}, {}, {}, {}, { score: -1_234 }, { name: LONG_NAME, score: -12_345 }]) }, "startQuestion"),
  longName: view({
    phase: { phase: "question", step: "buzzed", buzzer: 1, button: "big", clock: { limitMs: 30000, elapsedBeforeMs: 4300, runningSinceMs: null, pressesFromMs: 0 } },
    slideIndex: 7,
    slide: quiz.slides[7],
    clock: { limitMs: 30000, remainingMs: 25700, elapsedMs: 4300, running: false, points: 129 },
    players: players([{ name: LONG_NAME, delta: 129 }]),
    buzzed: 1,
    buzzes: [{ buzzer: 1, button: "big", state: "answering" }],
    controls: { ...NO_CONTROLS, judge: true, restartQuestion: true },
  }),
  longFinal: view({ phase: { phase: "final", step: 3 }, slideIndex: quiz.slides.length, slide: null, players: players([{ name: LONG_NAME }, { name: "Mozkovna, kterou nikdo nepřekoná" }]) }, { finalStep: { place: null } }),
  // A December show: 20 teams with long names (the lobby, a question running, a long buzz queue, answers in, the ranking, the final).
  longCrowdLobby: view({ phase: { phase: "lobby" }, slide: null, players: longCrowd() }, "startQuiz"),
  longCrowdRunning: view({
    phase: { phase: "question", step: "running", clock: { limitMs: 20000, elapsedBeforeMs: 0, runningSinceMs: 0, pressesFromMs: 0 } },
    clock: { limitMs: 20000, remainingMs: 4400, elapsedMs: 15600, running: true, points: 81 },
    players: longCrowd(8),
    enabledCount: 20,
    answeredCount: 8,
    controls: { ...NO_CONTROLS, next: true, pauseClock: true, closeQuestion: true, restartQuestion: true },
  }, "endQuestion"),
  longCrowdQueue: view({
    phase: { phase: "question", step: "buzzed", buzzer: 4, button: "big", clock: { limitMs: 30000, elapsedBeforeMs: 4300, runningSinceMs: null, pressesFromMs: 0 } },
    slideIndex: 7,
    slide: quiz.slides[7],
    clock: { limitMs: 30000, remainingMs: 25700, elapsedMs: 4300, running: false, points: 129 },
    players: longCrowd().map((p, i) => (i === 1 ? { ...p, lockedOut: true, delta: -20 } : p)),
    buzzed: 4,
    buzzes: Array.from({ length: 20 }, (_, i) => ({ buzzer: i + 2, button: "big" as const, state: i === 0 ? ("wrong" as const) : i === 1 ? ("answering" as const) : ("waiting" as const) })),
    controls: { ...NO_CONTROLS, judge: true, restartQuestion: true },
  }),
  longCrowdRevealed: view({
    phase: { phase: "question", step: "revealed", winner: null },
    players: longCrowd(20).map((p, i) => ({ ...p, answer: (["a", "b", "c", "d"] as const)[i % 4], answerCorrect: i % 4 === 1, answerMs: 2000 + i * 300, delta: i % 4 === 1 ? 80 : -10 })),
    answeredCount: 20,
    answerCounts: [5, 8, 4, 3],
    results: { right: 8, wrong: 12, none: 0 },
  }, "nextSlide"),
  longCrowdLeaderboard: view({ phase: { phase: "endOfRound" }, slideIndex: 5, slide: quiz.slides[5], players: longCrowd() }, "nextSlide"),
  longCrowdOverlay: view({ leaderboardVisible: true, players: longCrowd() }, "startQuestion"),
  longCrowdFinal: view({ phase: { phase: "final", step: 3 }, slideIndex: quiz.slides.length, slide: null, players: longCrowd() }, { finalStep: { place: null } }),
  longQuestion: view({
    phase: { phase: "question", step: "closed" },
    slide: {
      ...quiz.slides[1],
      text: "Které město je hlavním městem Moravskoslezského kraje a zároveň třetím největším městem České republiky, hned po Praze a Brně?",
      answers: ["Opava, historická metropole českého Slezska", "Ostrava", "Frýdek-Místek, dvojměstí na řece Ostravici", "Nový Jičín, město klobouků pod Beskydami a Frenštátu"],
    } as Quiz["slides"][number],
    players: players(answered),
    answeredCount: 4,
    answerCounts: [1, 2, 1, 0],
    results: { right: 2, wrong: 2, none: 1 },
  }, "showAnswer"),
  // Long answers on three lines with the answer chart on: the bars keep room under the text.
  longChart: view({
    phase: { phase: "question", step: "revealed", winner: null },
    slide: {
      ...quiz.slides[1],
      text: "Které město je hlavním městem Moravskoslezského kraje a zároveň třetím největším městem České republiky, hned po Praze a Brně?",
      answers: ["Opava, historická metropole českého Slezska", "Ostrava", "Frýdek-Místek, dvojměstí na řece Ostravici", "Nový Jičín, město klobouků pod Beskydami a Frenštátu"],
    } as Quiz["slides"][number],
    results: { right: 2, wrong: 2, none: 1 },
    players: players(answered.map((a, i) => ({ ...a, delta: [84, 80, 0, 0, 0][i] || null }))),
    answeredCount: 4,
    answerCounts: [1, 2, 1, 0],
    settings: { ...DEFAULT_QUIZ_SETTINGS, answerChart: true },
  }, "nextSlide"),
  // One answer as long as an answer may be and one word (AD-5): both columns keep one width, the word is drawn smaller before it breaks.
  longWordAnswer: view({
    slide: { ...quiz.slides[1], answers: [LONG_WORD.padEnd(TEXT_LIMITS.answer, "s"), "Ano", "Ne", "Možná"] } as Quiz["slides"][number],
  }, "startQuestion"),
  // An answer that is a web address.
  urlAnswer: view({
    slide: { ...quiz.slides[1], answers: ["https://cs.wikipedia.org/wiki/Nejdelší_slovo_v_češtině", "Ano", "Ne", "Možná"] } as Quiz["slides"][number],
  }, "startQuestion"),
  // Text size 200 % (AD-36): answers of 30 characters at 200 % under a question at 100 %; they fit their tiles on their own.
  bigAnswers: view({
    slide: { ...quiz.slides[1], text: "Který panovník založil roku 1348 pražskou univerzitu?", answers: ["Karel IV. Lucemburský 1348", "Václav IV. Lucemburský 1378", "Jan Lucemburský roku 1310", "Zikmund Lucemburský 1419"], style: { answers: { size: MAX_TEXT_SIZE } } } as Quiz["slides"][number],
  }, "startQuestion"),
  // Every text as long as the quiz format allows and at 200 %: drawn as small as the floor allows, never off the stage.
  fullBillboard: view({ phase: { phase: "billboard" }, slideIndex: 0, slide: { ...quiz.slides[0], title: words(TEXT_LIMITS.title), text: words(TEXT_LIMITS.text), style: LARGEST } as Quiz["slides"][number] }, "nextSlide"),
  fullExplanation: view({ phase: { phase: "explanation" }, slideIndex: 4, slide: { ...quiz.slides[4], text: words(TEXT_LIMITS.text), style: LARGEST } as Quiz["slides"][number] }, "nextSlide"),
  fullEndOfRound: view({ phase: { phase: "endOfRound" }, slideIndex: 5, slide: { ...quiz.slides[5], title: words(TEXT_LIMITS.title), style: LARGEST } as Quiz["slides"][number] }, "nextSlide"),
  fullSixAnswers: view({
    slideIndex: 8,
    slide: { ...quiz.slides[8], text: words(TEXT_LIMITS.question), answers: quiz.slides[8].type === "question" ? quiz.slides[8].answers.map(() => words(TEXT_LIMITS.answer)) : [], style: LARGEST } as Quiz["slides"][number],
  }, "startQuestion"),
  // A fastest-finger question with a long question and six long answers while the clock runs (DB-30): the fit keeps the
  // answers above the bar at the screen's foot, which E and F would otherwise run under.
  longFastestFinger: view({
    phase: { phase: "question", step: "running", clock: { limitMs: 30000, elapsedBeforeMs: 0, runningSinceMs: 0, pressesFromMs: 0 } },
    clock: { limitMs: 30000, remainingMs: 21400, elapsedMs: 8600, running: true, points: 129 },
    slideIndex: 8,
    slide: {
      ...quiz.slides[8],
      text: "Který český spisovatel napsal kromě divadelní hry R.U.R., v níž poprvé zaznělo slovo robot, také román Válka s mloky, Krakatit a řadu cestopisů, sloupků a pohádek pro děti?",
      answers: ["Karel Čapek, autor R.U.R. a Krakatitu", "Jaroslav Hašek, autor Švejka a povídek", "Bohumil Hrabal, autor Ostře sledovaných", "Milan Kundera, Nesnesitelná lehkost bytí", "Josef Čapek, malíř a spisovatel pohádek", "Vladislav Vančura, Markéta Lazarová"],
    } as Quiz["slides"][number],
    controls: { ...NO_CONTROLS, next: true, pauseClock: true, closeQuestion: true, restartQuestion: true },
  }, "endQuestion"),
  // The same beside a picture (AD-36): the answers' rows keep their height while their text shrinks, and grow at the floor; the picture gives the room.
  fullSixAnswersPicture: view({
    slideIndex: 8,
    slide: { ...quiz.slides[8], picture: "media/landscape.svg", text: words(TEXT_LIMITS.question), answers: quiz.slides[8].type === "question" ? quiz.slides[8].answers.map(() => words(TEXT_LIMITS.answer)) : [], style: LARGEST } as Quiz["slides"][number],
  }, "startQuestion"),
  // The answer revealed with the quiz set to keep it off the screen: no marks, no counts that give it away, and no answer chart though it is on.
  hiddenAnswer: view({
    phase: { phase: "question", step: "revealed", winner: null },
    results: { right: 2, wrong: 2, none: 1 },
    players: players(answered.map((a, i) => ({ ...a, delta: [84, 80, 0, 0, 0][i] || null }))),
    answeredCount: 4,
    answerCounts: [1, 2, 1, 0],
    settings: { ...DEFAULT_QUIZ_SETTINGS, hideAnswer: true, answerChart: true },
  }, "nextSlide"),
  // A question's video whose file is missing: no empty frame where it would be.
  brokenVideo: view({ slideIndex: 2, slide: { ...quiz.slides[2], video: { ...VIDEO, file: "media/missing.webm" } } }, "startQuestion"),
  // A question's picture that is an empty file (AD-34): the question lays out as without one, and the Director is told.
  brokenPicture: view({ slide: { ...quiz.slides[1], picture: "media/zero.png" } }, "startQuestion"),
  styledBillboard: view({ phase: { phase: "billboard" }, slideIndex: 0, slide: { ...setBodyText(quiz.slides[0], "Zeměpis a historie"), style: STYLE } }, "nextSlide"),
  // A free layout: the picture to the left, the title and text beside it, a second picture and a text box of its own.
  freeBillboard: view({ phase: { phase: "billboard" }, slideIndex: 0, slide: { ...setBodyText(quiz.slides[0], "Zeměpis a historie"), picture: "media/landscape.svg", layout: FREE_BILLBOARD } }, "nextSlide"),
  // A question laid out freely: the picture on the right, the answers under the question at the left, a smaller clock bar.
  freeQuestion: view({ slide: { ...quiz.slides[1], picture: "media/landscape.svg", layout: FREE_QUESTION } }, "startQuestion"),
  // Its reveal: the answers and their chart in their frame.
  freeQuestionRevealed: view({ phase: { phase: "question", step: "revealed", winner: null }, slide: { ...quiz.slides[1], picture: "media/landscape.svg", layout: FREE_QUESTION } }, "nextSlide"),
  // A free fastest-finger question whose answers were placed down to the stage's foot: lifted clear of the buzz bar.
  freeBuzzed: view({
    phase: { phase: "question", step: "buzzed", buzzer: 3, button: "big", clock: { limitMs: 30000, elapsedBeforeMs: 4300, runningSinceMs: null, pressesFromMs: 0 } },
    slideIndex: 1,
    slide: { ...(quiz.slides[1] as QuestionSlide), mode: "fastestFinger", layout: [{ kind: "part", part: "answers", x: 110, y: 760, w: 1700, h: 320 }] },
    clock: { limitMs: 30000, remainingMs: 25700, elapsedMs: 4300, running: false, points: 129 },
    buzzed: 3,
    buzzes: [{ buzzer: 3, button: "big", state: "answering" }],
    controls: { ...NO_CONTROLS, judge: true, restartQuestion: true },
  }),
  // A free title and a text box with one long word in a narrow frame: drawn smaller with the word whole, not broken at
  // full size; a word too long for its box even at the floor (the box at the right) breaks, drawn as large as it fits so.
  freeLongWord: view({
    phase: { phase: "billboard" },
    slideIndex: 0,
    slide: {
      ...quiz.slides[0],
      title: "Nejneobhospodařovávatelnějšími",
      layout: [
        { kind: "part", part: "title", x: 660, y: 200, w: 600, h: 300 },
        { kind: "text", text: "Nejneobhospodařovávatelnějšími", x: 660, y: 600, w: 600, h: 300 },
        { kind: "text", text: LONG_WORD, x: 1400, y: 200, w: 300, h: 300 },
      ],
    } as Quiz["slides"][number],
  }, "nextSlide"),
  // Free answers in a narrow frame, one a long word: the answers drawn smaller with it whole.
  freeLongWordAnswers: view({
    slide: { ...quiz.slides[1], answers: ["Nejneobhospodařovávatelnějšími", "Ano", "Ne", "Možná"], layout: [{ kind: "part", part: "question", x: 60, y: 160, w: 1080, h: 260 }, { kind: "part", part: "answers", x: 40, y: 440, w: 900, h: 400 }] } as Quiz["slides"][number],
  }, "startQuestion"),
  // A text box too small for its text: drawn smaller, down to the floor.
  freeSmallBox: view({ phase: { phase: "billboard" }, slideIndex: 0, slide: { ...quiz.slides[0], layout: [{ kind: "text", text: words(400), x: 700, y: 400, w: 500, h: 200 }] } }, "nextSlide"),
};

/**
 * The results of a show that asked every question of `asked`: each player
 * answers most of them right, a little slower than the player before, and
 * now and then not at all. Ranked by score, as the core ranks them.
 */
function previewResults(shown: GameView, asked: Quiz): ShowResults {
  let round = 0;
  const questions = asked.slides.flatMap((slide, index) => {
    if (slide.type === "endOfRound") round += 1;
    if (slide.type !== "question") return [];
    const rightButton = ANSWER_BUTTONS[rightAnswers(slide)[0]?.answer ?? 0];
    const wrongButton = ANSWER_BUTTONS.find((button) => button !== rightButton) ?? "a";
    return [
      {
        slide: index,
        round,
        marks: (shown.players ?? []).flatMap((player, i): ShowResults["questions"][number]["marks"] => {
          const pick = (i + index) % 4;
          if (pick === 3) return i % 2 === 0 ? [] : [[player.buzzer, { answer: null, right: false, points: -10, joker: false }]];
          const right = pick !== 2;
          const joker = right && i === 0 && index === 1;
          const points = right ? (100 - i * 6) * (joker ? 2 : 1) : -10;
          return [[player.buzzer, { answer: { button: right ? rightButton : wrongButton, elapsedMs: 1800 + 650 * i + 90 * index }, right, points, joker }]];
        }),
      },
    ];
  });
  const rounds = Math.max(0, ...questions.map((question) => question.round)) + 1;
  const players = (shown.players ?? []).map((player) => {
    const marks = questions.flatMap((question) => question.marks.filter(([buzzer]) => buzzer === player.buzzer).map(([, mark]) => ({ round: question.round, mark })));
    const byRound = Array.from({ length: rounds }, (_, r) => marks.filter((m) => m.round === r).reduce((sum, m) => sum + m.mark.points, 0));
    const adjusted = player.buzzer === 3 ? 5 : 0;
    const score = byRound.reduce((sum, points) => sum + points, adjusted);
    const totalAnswerMs = marks.reduce((sum, m) => sum + (m.mark.right ? (m.mark.answer?.elapsedMs ?? 0) : 0), 0);
    return { buzzer: player.buzzer, name: player.name, rank: null as number | null, score, totalAnswerMs, rounds: byRound, adjusted };
  });
  players.sort((a, b) => b.score - a.score || a.totalAnswerMs - b.totalAnswerMs);
  players.forEach((player, i) => (player.rank = i + 1));
  return { questions, rounds, players };
}

// The quiz as the scene's view shows it (scenes may add media to a slide).
const found = SCENES[scene] ?? null;
let current = found && timer && found.slide ? { ...found, slide: { ...found.slide, style: { ...found.slide.style, timer } } } : found;
const sceneQuiz: Quiz = {
  ...quiz,
  theme,
  slides: maybeBroken(quiz.slides.map((slide, i) => (current?.slide && i === current.slideIndex ? current.slide : slide))),
};

// The quiz the editor opens: the demo quiz, with media on its first two questions.
const editorQuiz: Quiz = {
  ...quiz,
  theme,
  slides: maybeBroken(
    quiz.slides.map((slide, i) => (i === 1 ? { ...slide, picture: "media/landscape.svg", sound: SONG } : i === 2 ? { ...slide, video: VIDEO } : slide)),
  ),
  // A category with a looping background video, for the Categories view.
  categories: [
    {
      id: "c-films",
      name: "Filmy",
      background: { file: "media/clip.webm", repeat: true, muted: true, sync: false },
      style: { headline: { color: "#ffd54a", bold: true }, answers: { fill: { from: "#3a1c71", to: "#d76d77", kind: "horizontal" } } },
    },
  ],
  // The pronunciation list in the quiz settings: words found in the quiz, and one that is not (a typo shows as found nowhere).
  pronunciations: [
    { word: "Sněžka", sayAs: "Sněška" },
    { word: "Vltava", sayAs: "Vltava" },
    { word: "Ostrava", sayAs: "Ostrava" },
    { word: "Connery", sayAs: "Koneri" },
  ],
};

/** What the backend's check finds in the editor's quiz, as `quizChecks` asks. */
function editorProblems(): Checked {
  if (quizChecks !== "warnings" && quizChecks !== "both") return { problems: [], warnings: [] };
  const [, second, third] = editorQuiz.slides;
  const warnings: ValidationError[] = [
    { slideId: second.id, welcome: false, problem: { code: "questionTextEmpty" } },
    { slideId: third.id, welcome: false, problem: { code: "answerEmpty", answer: 2 } },
  ];
  // The welcome screen's problem is badged on its item and linked from File › Info.
  const problems: ValidationError[] = [
    { slideId: third.id, welcome: false, problem: { code: "noCorrectAnswer" } },
    { slideId: null, welcome: true, problem: { code: "textTooLong", text: "welcomeHeading", max: TEXT_LIMITS.welcomeHeading } },
  ];
  return { problems: quizChecks === "both" ? problems : [], warnings };
}

clearMocks();
mockWindows(windowLabel, windowLabel === "host" ? "director" : "host");
/** The commands the windows sent, for browser checks of the controls (nothing applies them here). */
const dispatched: unknown[] = [];
(window as unknown as { dispatched: unknown[] }).dispatched = dispatched;
/** What the stand-in spreadsheet import gives. */
const SHEET_IMPORT: SheetImport = {
  slides: [
    { id: "import-1", notes: "", picture: null, video: null, sound: null, background: null, type: "billboard", title: "Kolo 2", text: "Filmy" },
    {
      id: "import-2",
      notes: "",
      picture: null,
      video: null,
      sound: null,
      background: null,
      type: "question",
      category: "c-films",
      text: "Kdo natočil Vetřelce?",
      mode: "everyone",
      answers: ["James Cameron", "Ridley Scott", "David Fincher"],
      correct: [{ answer: 1, share: 100 }],
      timeLimitS: 20,
      points: 10,
      pointsEnd: null,
      penalty: 0,
    },
  ],
  notes: [
    { issue: { code: "unknownCategory", name: "Hudba" }, places: [{ sheet: "Kolo 2", row: 1 }] },
    { issue: { code: "fileNotFound", file: "ridley.jpg" }, places: [{ sheet: "Kolo 2", row: 3 }] },
  ],
};

/** Other backend calls that change something, as `{ cmd, ...payload }`, for the same checks. */
const called: unknown[] = [];
(window as unknown as { called: unknown[] }).called = called;
/** A venue's lights for the Lights tab: three fixtures, three looks. */
/** The buzzers' default colours (`colours::LightColours`). */
const BUZZER_COLOURS: LightColours = { off: "#000000", ready: "#0000ff", answered: "#2a2a2a", waiting: "#ffff00", locked: "#2a2a2a", first: "#ffffff", correct: "#00ff00", wrong: "#ff0000" };

const LIGHTS_SETUP: LightsSetup = {
  output: { kind: "artNet", host: "255.255.255.255", universe: 0 },
  fixtures: [
    { id: 1, name: "PAR vlevo", address: 1, channels: [{ kind: "red" }, { kind: "green" }, { kind: "blue" }, { kind: "white" }], labels: [] },
    {
      id: 2,
      name: "PAR vpravo",
      address: 9,
      channels: [{ kind: "dimmer" }, { kind: "red" }, { kind: "green" }, { kind: "blue" }, { kind: "shutter", open: 10, closed: 0 }, { kind: "fixed", value: 0 }, { kind: "unused" }],
      labels: ["Dimmer", "Red", "Green", "Blue", "Shutter", "Mode", "Speed"],
    },
    // A library mode whose dimmer is a range: the colours go out at full, the range carries the level.
    { id: 3, name: "Wash", address: 17, channels: [{ kind: "dimmerRange", dark: 0, bright: 240 }, { kind: "red" }, { kind: "green" }, { kind: "blue" }], labels: [] },
  ],
  looks: [
    { id: 1, name: "Uvítání", colors: ["#FF8800", "#AA00FF"], intensity: 80, effect: "chase", stepMs: 1500, fadeMs: 1000, fixtures: [], strobe: 0, channels: [] },
    { id: 2, name: "Otázka", colors: ["#0050FF"], intensity: 100, effect: "static", stepMs: 1000, fadeMs: 500, fixtures: [], strobe: 0, channels: [] },
    { id: 3, name: "Správně", colors: ["#00FF40"], intensity: 100, effect: "pulse", stepMs: 500, fadeMs: 0, fixtures: [2], strobe: 0, channels: [{ address: 100, value: 255 }] },
  ],
  stages: { lobby: 1, questionReady: 2, answering: 2 },
  flashes: { correct: { look: 3, ms: 1500 } },
  master: 100,
  messages: { osc: { host: "127.0.0.1", port: 7700 }, midi: null },
};

/** The team names prepared before a show (the running show's in a show scene). */
const PREPARED_TEAMS = ["Kvízožrouti", "Pivní rytíři", "U Tří Lvů"];

// The media player's library (files generated locally, see .gitignore) and a board a quizmaster arranged.
const LIBRARY: MediaLibrary = {
  root: "/src/dev/",
  files: [
    { reference: "media/applause.wav", kind: "audio" },
    { reference: "media/clip.webm", kind: "video" },
    { reference: "media/jingle.wav", kind: "audio" },
    { reference: "media/landscape.svg", kind: "image" },
  ],
  settingsError: null,
};
const filePad = (reference: string, label = "", color: Pad["color"] = null): Pad => ({ source: { type: "file", reference }, label, color });
let board: SoundBoard = {
  rows: 3,
  columns: 4,
  click: "stop",
  arranged: true,
  pads: Array.from({ length: MAX_BOARD_ROWS * MAX_BOARD_COLUMNS }, (_, place): Pad => {
    const pads: Record<number, Pad> = {
      0: filePad("media/jingle.wav"),
      1: filePad("media/applause.wav", "Potlesk", "green"),
      2: filePad("media/clip.webm"),
      3: filePad("media/landscape.svg"),
      [MAX_BOARD_COLUMNS]: { source: { type: "slideSound" }, label: "", color: null },
      [MAX_BOARD_COLUMNS + 1]: { source: { type: "slideVideo" }, label: "", color: null },
    };
    return pads[place] ?? { source: null, label: "", color: null };
  }),
};
/** The backend's show clock, which reads nothing like the wall clock, as in the app. */
const showClockMs = () => Math.round(performance.now());
let nowPlaying: NowPlaying | null =
  playing === "picture" ? { id: 1, reference: "media/landscape.svg", kind: "image", positionMs: 0, sinceMs: showClockMs() }
  : playing === "video" ? { id: 1, reference: "media/clip.webm", kind: "video", positionMs: 3_000, sinceMs: showClockMs() }
  : playing === "broken" ? { id: 1, reference: "media/broken.png", kind: "image", positionMs: 0, sinceMs: showClockMs() }
  : null;
const mediaNow = (): MediaNow => ({ now: nowPlaying, atMs: showClockMs() });

/** A rough stand-in for the backend's media player (`quiz_core::MediaPlayer`), enough to click through the tab. */
function control(command: PlayerCommand) {
  const at = showClockMs();
  const start = (reference: string) => {
    const kind = LIBRARY.files.find((file) => file.reference === reference)?.kind ?? "audio";
    nowPlaying = { id: (nowPlaying?.id ?? 0) + 1, reference, kind, positionMs: 0, sinceMs: at };
  };
  const position = (now: NowPlaying) => now.positionMs + (now.sinceMs === null ? 0 : at - now.sinceMs);
  switch (command.type) {
    case "play":
      if (nowPlaying?.reference === command.reference && nowPlaying.sinceMs === null) nowPlaying = { ...nowPlaying, sinceMs: at };
      else start(command.reference);
      break;
    case "pad": {
      const source = board.pads[command.pad].source;
      if (source?.type !== "file") break;
      if (nowPlaying?.reference !== source.reference) start(source.reference);
      else if (nowPlaying.sinceMs === null) nowPlaying = { ...nowPlaying, sinceMs: at };
      else if (board.click === "stop") nowPlaying = null;
      else if (board.click === "restart") start(source.reference);
      else nowPlaying = { ...nowPlaying, positionMs: position(nowPlaying), sinceMs: null };
      break;
    }
    case "pause":
      if (nowPlaying) nowPlaying = { ...nowPlaying, positionMs: position(nowPlaying), sinceMs: null };
      break;
    case "resume":
      if (nowPlaying?.sinceMs === null) nowPlaying = { ...nowPlaying, sinceMs: at };
      break;
    case "rewind":
      if (nowPlaying) nowPlaying = { ...nowPlaying, positionMs: 0, sinceMs: nowPlaying.sinceMs === null ? null : at };
      break;
    case "stop":
      nowPlaying = null;
      break;
    case "ended":
      if (nowPlaying?.id === command.id) nowPlaying = null;
      break;
  }
  void emit("media-playing", mediaNow());
}

let playerVolume = MAX_PLAYER_VOLUME;
let soundLevels: SoundLevels = { voice: MAX_PLAYER_VOLUME, effects: MAX_PLAYER_VOLUME, music: MAX_PLAYER_VOLUME };
let appIcon: IconColor = "orange";

/** The same for the board's changes the preview checks. */
function changeBoard(change: BoardChange) {
  const pads = [...board.pads];
  switch (change.type) {
    case "resize":
      board = { ...board, rows: change.rows, columns: change.columns };
      break;
    case "setClick":
      board = { ...board, click: change.click };
      break;
    case "swap":
      [pads[change.a], pads[change.b]] = [pads[change.b], pads[change.a]];
      board = { ...board, pads, arranged: true };
      break;
    case "setLabel":
      pads[change.pad] = { ...pads[change.pad], label: change.label };
      board = { ...board, pads, arranged: true };
      break;
    case "setColor":
      pads[change.pad] = { ...pads[change.pad], color: change.color };
      board = { ...board, pads, arranged: true };
      break;
    case "setSource":
      pads[change.pad] = { ...pads[change.pad], source: change.source };
      board = { ...board, pads, arranged: true };
      break;
    case "place":
      pads[change.pad] = { ...pads[change.pad], source: { type: "file", reference: change.references[0] } };
      board = { ...board, pads, arranged: true };
      break;
    case "clearPad":
      pads[change.pad] = { source: null, label: "", color: null };
      board = { ...board, pads, arranged: true };
      break;
    default:
      break;
  }
  void emit("sound-board", board);
}

/** What a dialog answers, a check sets as `window.dialogAnswer` (a file picked, or "Yes"); cancelled otherwise. */
const dialogAnswer = () => (window as unknown as { dialogAnswer?: string }).dialogAnswer ?? null;

/** The quiz files the editor opened lately, as the backend keeps them. */
/** The recent quiz files; the quizmaster takes them off (`forget_recent_file`), and gone ones leave by themselves. */
const RECENT_FILES = ["C:\\Kvizy\\hospodsky-kviz.quiz", "C:\\Kvizy\\firemni-vecirek.quiz"];
const forgetRecent = (path: string) => {
  const at = RECENT_FILES.indexOf(path);
  if (at >= 0) RECENT_FILES.splice(at, 1);
};

mockIPC(
  (cmd, payload) => {
    switch (cmd) {
      case "dispatch": {
        const { command } = payload as { command: Command };
        dispatched.push(command);
        // A journal that refuses writes refuses a rename, so the name cell can be seen showing the old name again.
        if (saving === "full" && command.type === "renamePlayer") throw { code: "showNotSaved", detail: "No space left on device (os error 28)" };
        // The quick switch of reading out shows in the Director as a show would switch it.
        if (command.type === "setReadAloud" && current) {
          current = { ...current, readAloud: command.readAloud };
          void emit("game-state", current);
        }
        if (command.type === "setReading" && current) {
          current = command.part === "correctAnswer" ? { ...current, readCorrectAnswer: command.on } : { ...current, readInfoSlides: command.on };
          void emit("game-state", current);
        }
        return null;
      }
      case "add_teams":
      case "add_team_file":
      case "remove_team":
      case "media_remove":
        called.push({ cmd, ...(payload as object) });
        return null;
      case "media_add":
        called.push({ cmd, ...(payload as object) });
        return [];
      case "media_library":
        return LIBRARY;
      case "sound_board":
        return board;
      case "sound_board_change":
        called.push({ cmd, ...(payload as object) });
        changeBoard((payload as { change: BoardChange }).change);
        return null;
      case "media_now":
        return mediaNow();
      case "media_control":
        called.push({ cmd, ...(payload as object) });
        control((payload as { command: PlayerCommand }).command);
        return null;
      case "media_ended":
        called.push({ cmd, ...(payload as object) });
        control({ type: "ended", id: (payload as { id: number }).id });
        return null;
      case "app_icon":
        return appIcon;
      case "set_app_icon":
        called.push({ cmd, ...(payload as object) });
        appIcon = (payload as { color: IconColor }).color;
        void emit("app-icon", appIcon);
        return null;
      case "media_volume":
        return playerVolume;
      case "sound_levels":
        return soundLevels;
      case "sound_set_level": {
        called.push({ cmd, ...(payload as object) });
        const { channel, level } = payload as { channel: SoundChannel; level: number };
        soundLevels = { ...soundLevels, [channel]: level };
        void emit("sound-levels", soundLevels);
        return null;
      }
      case "media_set_volume":
        called.push({ cmd, ...(payload as object) });
        playerVolume = (payload as { volume: number }).volume;
        void emit("media-volume", playerVolume);
        return null;
      case "prepared_teams":
        return current ? current.teams.map((team) => team.name) : PREPARED_TEAMS;
      case "teams_lost":
        // `?teamsLost` shows the notice for saved names that could not be read.
        return params.has("teamsLost") ? { detail: "expected value at line 1 column 1", keptAs: "C:\\Data\\teams.json.broken" } : null;
      case "get_view":
        return broken === "view" && current ? { ...current, players: null } : current;
      case "get_quiz":
        return sceneQuiz;
      case "show_results":
        return current && previewResults(current, sceneQuiz);
      case "export_results":
        called.push({ cmd, ...(payload as object) });
        return true;
      case "print_window":
        called.push({ cmd });
        window.print();
        return null;
      case "list_monitors":
        return [
          { id: "Built-in Display@0,0", name: "Built-in Display", width: 2560, height: 1600, director: true },
          { id: "Projector@2560,0", name: "Projector", width: 1920, height: 1080, director: false },
        ].slice(0, oneMonitor ? 1 : 2);
      case "quit_app":
      case "close_declined":
        called.push({ cmd });
        return null;
      case "host_window_open":
        return false;
      case "projector_window":
        // Closed, as `host_window_open` says.
        return null;
      case "close_host_window":
        called.push({ cmd });
        return null;
      case "log_problem":
      case "set_menu_words":
        called.push({ cmd, ...(payload as object) });
        return null;
      case "report_host_problem":
        called.push({ cmd, ...(payload as object) });
        void emit("host-problem", (payload as { problem: HostProblem }).problem);
        return null;
      case "list_themes":
        // Their files are served by Vite from src-tauri/themes.
        return BUILTIN_THEMES;
      case "delete_theme":
        called.push({ cmd, ...(payload as object) });
        return null;
      case "installed_fonts":
        return ["Arial", "Courier New", "DejaVu Sans", "Georgia", "Impact", "Times New Roman", "Verdana"];
      case "media_root":
        // Served by Vite from this folder (see the convertFileSrc mock below).
        return "/src/dev/";
      case "show_disk_space":
        return 120 * 1024 ** 3;
      case "show_not_saved":
        if (saving === "full") return { code: "showNotSaved", detail: "No space left on device (os error 28)" };
        if (saving === "hangs") return { code: "saveHangs" };
        return saving === "broken" ? { code: "journalBroken" } : null;
      case "resume_last_session":
        if (resume === "failing") return Promise.reject({ code: "showNotSaved", detail: "No space left on device (os error 28)" });
        return [];
      case "last_session":
        if (resume === "damaged") return Promise.reject({ code: "journalDamaged", line: 58 });
        if (resume === "none") return null;
        return { meta: { quizTitle: quiz.title, sourcePath: null, startedMs: Date.now() - 3_600_000 }, commandCount: 57, position: { at: "question", number: 7, count: 20 } };
      case "editor_load":
        if (draft === "unreadable") return Promise.reject({ code: "draftNotRead", detail: "expected value at line 1 column 1" });
        return { id: "draft-1", quiz: firstDraft?.quiz ?? editorQuiz, sourcePath, savesInPlace: true, unsaved: firstDraft?.unsaved ?? (draft === "unsaved" || draft === "changed"), sourceChanged: draft === "changed" && !changedFileSaved, mediaRoot: "/src/dev/", ...editorProblems(), dropped: [] };
      case "editor_new":
        return { id: `draft-${++drafts}`, quiz: { ...editorQuiz, title: (payload as { title: string }).title, slides: [], welcome: { ...DEFAULT_WELCOME, on: true } }, sourcePath: null, savesInPlace: false, unsaved: false, mediaRoot: "/src/dev/", problems: [], warnings: [], dropped: [] };
      case "recent_files":
        return [...RECENT_FILES];
      case "forget_recent_file":
        forgetRecent((payload as { path: string }).path);
        return null;
      case "pick_quiz_file": {
        // The file picked (see `dialogAnswer`) goes first in the recent files.
        const path = dialogAnswer();
        if (path) RECENT_FILES.splice(0, RECENT_FILES.length, path, ...RECENT_FILES.filter((kept) => kept !== path));
        return path;
      }
      case "start_show_from_recent": {
        called.push({ cmd, ...(payload as object) });
        const path = (payload as { recent: string }).recent;
        if (!RECENT_FILES.includes(path)) return Promise.reject({ code: "notRecent" });
        if (!recentGone) return null;
        forgetRecent(path);
        return Promise.reject({ code: "quizFileGone", name: path.split("\\").pop() });
      }
      case "editor_close":
        called.push({ cmd });
        return null;
      case "editor_open": {
        // As a file from an older version opens: what this one leaves out is listed.
        const [first, , third] = editorQuiz.slides;
        const dropped = [
          { slideId: first.id, welcome: false, problem: { code: "styleUnread", path: "style.headline.color" } },
          { slideId: third.id, welcome: false, problem: { code: "mediaOnRanking" } },
        ];
        // A recent file, else the file picked (see `dialogAnswer`).
        const recent = (payload as { recent: string | null }).recent;
        if (recent !== null && !RECENT_FILES.includes(recent)) return Promise.reject({ code: "notRecent" });
        const path = recent ?? dialogAnswer();
        if (!path) return null;
        return { id: `draft-${++drafts}`, quiz: editorQuiz, sourcePath: path, savesInPlace: path.endsWith(".quiz"), unsaved: true, mediaRoot: "/src/dev/", problems: [], warnings: [], dropped };
      }
      case "editor_pending":
        return null;
      case "editor_update":
        called.push({ cmd, ...(payload as object) });
        if (draft === "failing") return Promise.reject({ code: "file", action: "write", path: "C:\\Users\\q\\AppData\\Local\\cz.kodajek.quizshow\\editor\\draft-1\\quiz.json", reason: "diskFull", detail: "No space left on device (os error 28)" });
        {
          // As the backend gives it back: JSON.
          const written = payload as { draft: string; quiz: Quiz; unsaved: boolean };
          if (written.draft === "draft-1") firstDraft = { quiz: JSON.parse(JSON.stringify(written.quiz)) as Quiz, unsaved: written.unsaved };
        }
        return editorProblems();
      case "editor_save": {
        called.push({ cmd, ...(payload as object) });
        const { saveAs, overwrite } = payload as { saveAs: boolean; overwrite: boolean };
        if (draft === "changed" && !changedFileSaved && !saveAs && !overwrite) return Promise.reject({ code: "quizFileChanged", name: "hospodsky-kviz.quiz" });
        if (draft === "changed") changedFileSaved = true;
        return { path: saveAs && draft === "changed" ? "C:\\Kvizy\\hospodsky-kviz 2.quiz" : "C:\\Kvizy\\hospodsky-kviz.quiz", savesInPlace: true };
      }
      case "plugin:dialog|message": {
        // "Yes" is the first button and "No" the second, which the app words itself.
        const { buttons } = payload as { buttons?: { OkCancelCustom?: [string, string]; YesNoCancelCustom?: [string, string, string] } };
        const custom = buttons?.OkCancelCustom ?? buttons?.YesNoCancelCustom;
        const answer = dialogAnswer();
        if (!custom) return answer;
        return answer === "Yes" ? custom[0] : answer === "No" && buttons?.YesNoCancelCustom ? custom[1] : custom[custom.length - 1];
      }
      case "editor_category_name": {
        // A stand-in: the backend also skips the names taken.
        const { categories, base } = payload as { categories: unknown[]; base: string };
        return `${base} ${categories.length + 1}`;
      }
      case "editor_import_sheet":
        called.push({ cmd, ...(payload as object) });
        return draft === "busy" ? new Promise(() => undefined) : SHEET_IMPORT;
      case "editor_export_sheet":
        called.push({ cmd, ...(payload as object) });
        return { media: 2, missing: ["media/gone.mp3"], refused: [], unmarked: [5] };
      case "ai_page":
        return {
          folder: "C:\\Users\\Eva\\Documents\\Buzzdome",
          instructions: aiInstructions,
          defaultInstructions: (payload as { language: string }).language === "cs" ? csInstructions : enInstructions,
          maxInstructionsChars: 4000,
          assistants: [
            // Not installed: a row without a settings hint, which must not shift the next row.
            { assistant: "claudeDesktop", name: "Claude Desktop", maker: "Claude / Anthropic", state: "notConnected", configFiles: [] },
            { assistant: "antigravity", name: "Antigravity", maker: "Gemini / Google", state: "outdated", configFiles: ["C:\\Users\\Eva\\.gemini\\config\\mcp_config.json"] },
            { assistant: "codex", name: "Codex", maker: "ChatGPT / OpenAI", state: "notConnected", configFiles: ["C:\\Users\\Eva\\.codex\\config.toml"] },
          ],
          settingsError: null,
          platform: "windows",
        };
      case "ai_choose_folder":
        called.push({ cmd });
        return dialogAnswer();
      case "ai_connect":
        called.push({ cmd, ...(payload as object) });
        return { assistant: (payload as { assistant: string }).assistant, name: "Codex", change: "added", folder: "C:\\Users\\Eva\\Documents\\Buzzdome" };
      case "ai_server_config":
        called.push({ cmd, ...(payload as object) });
        return JSON.stringify({ mcpServers: { buzzdome: { command: "C:\\Program Files\\Buzzdome\\buzzdome.exe", args: ["--mcp"] } } }, null, 2);
      case "ai_set_instructions":
        called.push({ cmd, ...(payload as object) });
        aiInstructions = (payload as { instructions: string }).instructions || null;
        return null;
      case "ai_local_model":
        return {
          chosen: aiModel === "none" ? null : { url: "http://localhost:11434/v1", model: "qwen3-vl:8b" },
          defaultUrl: "http://localhost:11434/v1",
          maxPromptChars: 4000,
          maxAttachments: 12,
          maxImages: 16,
          videoFrames: 3,
          imageSidePx: 768,
          maxImageBytes: 3 << 20,
          maxTextChars: 20000,
        };
      case "ai_local_models":
        return aiModel === "offline"
          ? Promise.reject({ code: "localModelUnreachable", url: (payload as { url: string }).url, detail: "Connection refused (os error 111)" })
          : ["gemma3:12b", "llama3.2:3b", "qwen3-vl:8b"];
      case "ai_find_local_models":
        return new Promise((resolve) =>
          setTimeout(
            () =>
              resolve(
                aiFound === "none"
                  ? []
                  : aiFound === "empty"
                    ? [{ name: "Ollama", url: "http://localhost:11434/v1", models: [] }]
                    : aiFound === "one"
                      ? [{ name: "Ollama", url: "http://localhost:11434/v1", models: ["qwen3-vl:8b"] }]
                      : [
                          { name: "Ollama", url: "http://localhost:11434/v1", models: ["gemma3:12b", "llama3.2:3b", "qwen3-vl:8b"] },
                          { name: "LM Studio", url: "http://localhost:1234/v1", models: ["mistral-small-3.2"] },
                        ],
              ),
            400,
          ),
        );
      case "ai_set_local_model":
        called.push({ cmd, ...(payload as object) });
        return { url: (payload as { url: string }).url, model: (payload as { model: string }).model };
      case "editor_add_dropped_media":
        called.push({ cmd });
        return `media/dropped-${called.length}.jpg`;
      case "editor_ask_local_model": {
        called.push({ cmd, ...(payload as object) });
        if (aiModel === "slow") return new Promise(() => undefined);
        if (aiModel === "fail") return Promise.reject({ code: "localModelNotChanges" });
        if (aiModel === "offline") return Promise.reject({ code: "localModelUnreachable", url: "http://localhost:11434/v1", detail: "Connection refused (os error 111)" });
        // The steps of a request that looks up a company on the internet.
        const progress = (payload as { progress?: { onmessage?: (step: unknown) => void } }).progress;
        const steps = [
          { step: "planning" },
          { step: "searching", query: "Pekárna Novák Brno" },
          { step: "reading", url: "https://www.pekarna-novak.cz/o-nas/" },
          { step: "writing", characters: 420, changes: 2 },
        ];
        steps.forEach((step, i) => setTimeout(() => progress?.onmessage?.(step), i * 180));
        const sources = [
          { url: "https://www.pekarna-novak.cz/", title: "Pekárna Novák – pečeme od roku 1921" },
          { url: "https://www.pekarna-novak.cz/o-nas/", title: "O nás" },
        ];
        // The quiz gets a title and the questions after the selected slide; the slides the panel was not given are left out.
        const asked = (payload as { asked: { quiz: Quiz; selected: number | null } }).asked;
        const after = asked.selected === null ? null : (asked.quiz.slides[asked.selected]?.id ?? null);
        const changes = [
          { type: "setTitle", title: "Praha" },
          { type: "insertSlides", after, slides: SHEET_IMPORT.slides },
        ];
        const summary = "Přidal jsem 3 kola o Praze za vybraný snímek a kvíz jsem pojmenoval Praha.";
        return new Promise((resolve) => setTimeout(() => resolve({ changes, leftOut: aiModel === "webpartly" ? 1 : 0, dropped: [], summary, sources, webFailed: aiModel === "webpartly" }), 800));
      }
      case "editor_chat_local_model": {
        called.push({ cmd, ...(payload as object) });
        if (aiModel === "slow") return new Promise(() => undefined);
        if (aiModel === "offline") return Promise.reject({ code: "localModelUnreachable", url: "http://localhost:11434/v1", detail: "Connection refused (os error 111)" });
        // A proposal, said word by word as a model streams it.
        const progress = (payload as { progress?: { onmessage?: (step: unknown) => void } }).progress;
        const later = ((payload as { asked?: { conversation?: unknown[] } }).asked?.conversation?.length ?? 0) > 0;
        const text = later
          ? "Dobře, otázky budou **lehké** a přidám čtvrté kolo:\n\n1. **Památky**: Karlův most, Pražský hrad, orloj.\n2. **Historie**: od Karla IV. po sametovou revoluci.\n3. **Praha dnes**: metro, čtvrti, slavné podniky.\n4. **Pražské mosty**: Karlův, Nuselský, Trojská lávka.\n\nPo 5 otázkách v kole to dá 20 otázek. Mám je vytvořit?"
          : "Navrhuji kvíz o Praze ve **3 kolech po 5 otázkách**:\n\n1. **Památky**: Karlův most, Pražský hrad, orloj.\n2. **Historie**: od Karla IV. po sametovou revoluci.\n3. **Praha dnes**: metro, čtvrti, slavné podniky.\n\nMají být otázky spíš lehké, nebo pro znalce?";
        const words = text.split(/(?<= )/);
        progress?.onmessage?.({ step: "thinking", characters: 600 });
        words.forEach((word, i) => setTimeout(() => progress?.onmessage?.({ step: "said", text: word }), 300 + i * 25));
        return new Promise((resolve) => setTimeout(() => resolve({ text, cutOff: false, sources: [], webFailed: false, notes: null }), 400 + words.length * 25));
      }
      case "editor_read_text":
        return new TextDecoder().decode(payload as Uint8Array);
      case "editor_ask_local_model_cancel":
        return null;
      case "listener_model":
        return { installed: listenerInstalled, bytes: 563_790_207, rate: 16000, maxSeconds: 900 };
      case "listener_install": {
        // A download that reports twice and ends.
        const progress = (payload as { progress?: { onmessage?: (step: unknown) => void } }).progress;
        [120, 400].forEach((mb, i) => setTimeout(() => progress?.onmessage?.({ received: mb * 2 ** 20, total: 563_790_207 }), i * 300));
        return new Promise((resolve) =>
          setTimeout(() => {
            listenerInstalled = true;
            resolve({ installed: true, bytes: 563_790_207, rate: 16000, maxSeconds: 900 });
          }, 900),
        );
      }
      case "listener_install_cancel":
      case "editor_transcribe_cancel":
        return null;
      case "editor_transcribe":
        called.push({ cmd });
        return new Promise((resolve) => setTimeout(() => resolve("Vítejte v pekárně Novák, pečeme od roku 1921."), 500));
      case "receiver_info":
        return {
          status: receiverRawOnly
            ? { kind: "connected", device: { path: "1", vendorId: 0x046d, productId: 0xc52b, manufacturer: "Logitech", product: "USB Receiver", serialNumber: null, usagePage: 1, usage: 6, interfaceNumber: 0 }, protocol: { type: "rawOnly" }, hasLights: false, learnable: true }
            : { kind: "error", problem: "cannotOpen", detail: "access denied" },
          initError: null,
          settingsError: null,
          chosen: receiverRawOnly ? { vendorId: 0x046d, productId: 0xc52b, usagePage: 1, interfaceNumber: 0 } : null,
          learnedButtons: 0,
          learn: { active: false, buzzer: null, button: null, samples: 0, canSave: false },
          recent: [],
          buzzers: [
            { buzzer: 1, button: "big", atMs: 1_792_921_670_000 },
            { buzzer: 2, button: "a", atMs: 1_792_921_675_500 },
          ],
          remote: [
            { key: "back", action: "previous" },
            { key: "forward", action: "next" },
            { key: "power", action: "projector" },
            { key: "grid", action: "nothing" },
            { key: "target", action: "closeQuestion" },
            { key: "playPause", action: "clock" },
            { key: "centre", action: "next" },
            { key: "question", action: "nothing" },
            { key: "trophy", action: "leaderboard" },
            { key: "colourBars", action: "playVideo" },
            { key: "cross", action: "judgeWrong" },
            { key: "tick", action: "judgeRight" },
          ],
          colours: { ...BUZZER_COLOURS, answered: "#000000", locked: "#8040c0" },
          shownColours: { ...BUZZER_COLOURS, answered: "#000000", locked: "#aa55aa" },
          coloursRefused: null,
          myColours: ["#ff8000", "#8040c0"],
          maxMyColours: 16,
          platform: "linux",
        };
      case "lights_info":
        return { setup: LIGHTS_SETUP, status: { output: { kind: "connected", name: "Art-Net 255.255.255.255" }, messages: null, look: 2, hold: null, blackout: false }, settingsError: null, ...(lightsStore === "refusedAtStart" ? { refused: { problem: "pastUniverse", name: "Par vlevo" }, refusedKeptAs: "C:\\Users\\Quiz\\AppData\\Roaming\\cz.kodajek.quizshow\\lights.json.refused" } : { refused: null, refusedKeptAs: null }) };
      case "lights_store": {
        called.push({ cmd, ...(payload as object) });
        if (lightsStore === "refused") return Promise.reject({ code: "lightsRefused", refused: { problem: "pastUniverse", name: "Par vlevo" } });
        // A host with a letter in it stands for any the backend refuses as not IPv4.
        const { setup } = payload as { setup: LightsSetup };
        const host = [setup.output.kind === "artNet" || setup.output.kind === "sacn" ? setup.output.host : null, setup.messages.osc?.host].find((h) => h && /[a-z]/i.test(h));
        return host ? Promise.reject({ code: "lightsRefused", refused: { problem: "notIpv4", host } }) : null;
      }
      case "lights_check_change":
        return null;
      case "lights_universe": {
        // The first fixture in the "Question" blue, the second in red, the third in green at a quarter.
        const slots = new Array<number>(512).fill(0);
        slots.splice(0, 4, 255, 0, 80, 255);
        slots.splice(8, 7, 200, 255, 0, 0, 0, 0, 0);
        slots.splice(16, 4, 60, 0, 255, 0);
        return slots;
      }
      case "lights_library":
        return {
          fixtures: [
            {
              manufacturer: "Example",
              name: "LED Par 7",
              key: "example/led-par-7",
              modes: [
                { name: "3-channel", channels: [{ kind: "red" }, { kind: "green" }, { kind: "blue" }], labels: ["Red", "Green", "Blue"], check: [] },
                {
                  name: "7-channel",
                  channels: [{ kind: "dimmerRange", dark: 0, bright: 240 }, { kind: "red" }, { kind: "green" }, { kind: "blue" }, { kind: "shutter", open: 10, closed: 0 }, { kind: "unused" }, { kind: "unused" }],
                  labels: ["Dimmer / Strobe", "Red", "Green", "Blue", "Shutter", "Program", "Strobe Speed"],
                  check: ["Strobe Speed"],
                },
              ],
            },
          ],
          total: 1,
        };
      case "lights_library_info":
      case "lights_library_update":
      case "lights_library_reset":
        return {
          source: {
            name: "Open Fixture Library (MIT)",
            copyright: "Copyright (c) 2017 Florian & Felix Edelmann",
            url: "https://open-fixture-library.org",
            origin: cmd === "lights_library_update" ? { kind: "downloaded" } : { kind: "builtIn", commit: "66a6843" },
            dateMs: Date.UTC(2026, 9, 20),
            licence: "MIT License\n\nCopyright (c) 2017 Florian & Felix Edelmann\n\nPermission is hereby granted, free of charge, …",
          },
          models: 623,
          modes: 2828,
        };
      case "voice_model":
      case "voice_remove":
        return { installed: false, bytes: 128_774_318, voices: 10 };
      case "voice_install":
        return voicesStall ? new Promise(() => undefined) : { installed: true, bytes: 128_774_318, voices: 10 };
      case "voice_clip":
        return { path: null, words: (payload as { line: { question: string } }).line.question };
      case "voice_install_cancel":
        return null;
      case "lights_devices":
        return { outputs: [{ choice: { kind: "enttecPro", port: "COM4" }, label: "COM4 (FTDI)" }], midiPorts: ["loopMIDI Port"] };
      case "receiver_devices":
        return [];
      case "update_check":
        if (update === "unreachable")
          return Promise.reject({
            code: "updateCheckFailed",
            detail: "error sending request for url (https://github.com/jakubkodajek/Buzzdome/releases/latest/download/latest.json): client error (Connect): invalid peer certificate: UnknownIssuer",
          });
        return update ? { version: "0.2.0", notes: { cs: "Opravuje stupně vítězů pro sdílená místa.\nRežie nabízí novější verze.", en: "Fixes the podium for shared places.\nThe Director offers newer versions." }, aiApps: true } : null;
      case "update_install":
        called.push({ cmd });
        return update === "installing" ? new Promise(() => undefined) : Promise.reject({ code: "updateFailed", detail: "error sending request" });
      case "plugin:app|version":
        return "0.1.0";
      case "receiver_udev_rule":
        return 'SUBSYSTEM=="hidraw", ATTRS{idVendor}=="VVVV", MODE="0660", TAG+="uaccess"';
      default:
        return null;
    }
  },
  // Events the mock emits (the media player's) reach the windows' listeners.
  { shouldMockEvents: true },
);

// The real app loads media through Tauri's asset protocol; here Vite serves them.
(window as unknown as { __TAURI_INTERNALS__: { convertFileSrc: (path: string) => string } }).__TAURI_INTERNALS__.convertFileSrc = (path) => path;

// As `main.tsx` does, so the preview acts as the app does.
installBrowserGuard(window);

const { default: App } = await import("../App");
ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
