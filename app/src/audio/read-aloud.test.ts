import { describe, expect, it } from "vitest";
import { DEFAULT_QUIZ_SETTINGS } from "../bindings/Constants";
import { translator } from "../i18n";
import { settingsOf } from "../quiz";
import type { GameView, Quiz, QuizSettings, ReadAloud, Slide } from "../types";
import {
  answerLine,
  cueAtMoment,
  infoLine,
  lineText,
  mayTakeVoice,
  momentOf,
  pickSystemVoice,
  READ_ALOUD_CHOICES,
  readTexts,
  readingSwitchedOn,
  readingTapped,
  sampleUrl,
  showLines,
  showReading,
  soundsAtAnswer,
  soundsItself,
  VOICE_SPEEDS,
  VOICES,
  voiceLine,
  voiceName,
  type SystemVoice,
} from "./read-aloud";

const settings: QuizSettings = {
  ...DEFAULT_QUIZ_SETTINGS,
  readAloud: "questionAndAnswers",
  voice: 3,
};

function question(text: string, answers: string[]): Slide {
  return {
    id: text,
    notes: "",
    picture: null,
    video: null,
    sound: null,
    background: null,
    type: "question",
    text,
    mode: "everyone",
    answers,
    correct: [],
    timeLimitS: 20,
    points: 100,
    pointsEnd: null,
    penalty: 0,
  };
}

describe("voiceLine", () => {
  // How the words are said (letters, numbers, pauses) is the app's: `voice::Line::parts`.
  it("reads the question as its read-as text says, or as written, and the answers when asked", () => {
    const q = { ...question(" Kolik nohou má pavouk? ", ["Šest", "", "Osm!"]), readAs: "" } as Slide;
    expect(voiceLine(q, settings)).toEqual({
      title: "",
      question: "Kolik nohou má pavouk?",
      answers: ["Šest", "", "Osm!"],
      correct: false,
      language: "cs",
      voice: 3,
      speed: 100,
    });
    expect(voiceLine(q, settings, "question")?.answers).toEqual([]);
    expect(voiceLine(q, settings, "off")).toBeNull();
    expect(voiceLine({ ...q, readAs: " Kolik noh má pavůk? " } as Slide, settings)?.question).toBe("Kolik noh má pavůk?");
    expect(voiceLine(q, { ...settings, voiceSpeed: 90 })?.speed).toBe(90);
    expect(voiceLine(question(" ", [" ", ""]), settings)).toBeNull();
  });

  it("offers the speeds from slow to fast, the voice's own pace among them", () => {
    expect(VOICE_SPEEDS).toEqual([80, 90, 100, 110, 120]);
  });
});

/** A section slide with `title` and `text`. */
function billboard(title: string, text: string): Slide {
  return { ...question("x", []), type: "billboard", title, text } as Slide;
}

/** An explanation slide with `text`. */
function explanation(text: string): Slide {
  return { ...question("x", []), type: "explanation", text } as Slide;
}

/** `question` with the answers at `right` marked right, each with its share. */
function withRight(slide: Slide, right: [number, number][]): Slide {
  return { ...slide, correct: right.map(([answer, share]) => ({ answer, share })) } as Slide;
}

const said = { title: "", question: "", answers: [], correct: false, language: "cs" as const, voice: 3, speed: 100 };

describe("answerLine", () => {
  it("says the answers that give all the points, at their places among the whole list", () => {
    const q = withRight(question("Kde?", ["Brno", " Praha ", "Ostrava"]), [[1, 100], [2, 50]]);
    expect(answerLine(q, settings)).toEqual({ ...said, question: "Kde?", answers: ["Brno", "Praha", "Ostrava"], right: [1], correct: true });
  });

  it("sends the question as read, so that the voice reads the answers as the question's clip does", () => {
    const q = withRight(question("V kolik začíná koncert?", ["19.30", "20.15", "21.00"]), [[1, 100]]);
    expect(answerLine(q, settings)?.question).toBe("V kolik začíná koncert?");
    expect(answerLine({ ...q, readAs: " Kdy začíná koncert? " } as Slide, settings)?.question).toBe("Kdy začíná koncert?");
  });

  it("sends the whole list, so that an answer typed with its letter or of a letter series reads as among the others", () => {
    const lettered = withRight(question("Kde?", ["A. Praha", "B. Brno", "C. Ostrava"]), [[1, 100]]);
    expect(answerLine(lettered, settings)).toMatchObject({ answers: ["A. Praha", "B. Brno", "C. Ostrava"], right: [1] });
    const series = withRight(question("Která?", ["Série M", "Série X", "Série Z"]), [[1, 100]]);
    expect(answerLine(series, settings)).toMatchObject({ answers: ["Série M", "Série X", "Série Z"], right: [1] });
  });

  it("says every right answer when none gives all the points, and nothing without one", () => {
    const q = withRight(question("Kde?", ["Brno", "Praha"]), [[0, 50], [1, 30]]);
    expect(answerLine(q, settings)?.answers).toEqual(["Brno", "Praha"]);
    expect(answerLine(q, settings)?.right).toEqual([0, 1]);
    expect(answerLine(question("Kde?", ["Brno"]), settings)).toBeNull();
    expect(answerLine(withRight(question("Kdo?", []), [[0, 100]]), settings)).toBeNull();
    expect(answerLine(billboard("Kolo", ""), settings)).toBeNull();
  });
});

describe("infoLine", () => {
  it("says a section's title and text, and an explanation's text", () => {
    expect(infoLine(billboard(" Kolo 2 ", " Zeměpis "), settings)).toEqual({ ...said, title: "Kolo 2", question: "Zeměpis" });
    expect(infoLine(explanation("Praha leží na Vltavě."), settings)).toEqual({ ...said, question: "Praha leží na Vltavě." });
    expect(infoLine(billboard(" ", ""), settings)).toBeNull();
    expect(infoLine(question("Kdo?", []), settings)).toBeNull();
  });

  it("reads a free layout's text boxes after the text, in the layout's order, passing over empty ones", () => {
    const box = (text: string) => ({ kind: "text" as const, text, x: 0, y: 0, w: 200, h: 100 });
    const laidOut: Slide = {
      ...billboard("Kolo 2", "Zeměpis"),
      layout: [box("Hory"), { kind: "part", part: "title", x: 0, y: 0, w: 900, h: 200 }, box("  "), box("A řeky!"), { kind: "picture", file: "media/a.png", x: 0, y: 0, w: 100, h: 100 }],
    };
    expect(infoLine(laidOut, settings)).toEqual({ ...said, title: "Kolo 2", question: "Zeměpis. Hory. A řeky!" });
    // A slide whose own text is empty starts with its first text box.
    expect(infoLine({ ...explanation(""), layout: [box("Vltava")] }, settings)).toEqual({ ...said, question: "Vltava" });
  });

  it("says each line of a text as a sentence, and text boxes from the top, then from the left", () => {
    expect(infoLine(explanation("Kolo 2\nZeměpis"), settings)).toEqual({ ...said, question: "Kolo 2. Zeměpis" });
    const box = (text: string, x: number, y: number) => ({ kind: "text" as const, text, x, y, w: 200, h: 100 });
    const laidOut: Slide = { ...explanation(""), layout: [box("Dole", 0, 500), box("Vpravo", 600, 0), box("Vlevo", 0, 0)] };
    expect(infoLine(laidOut, settings)).toEqual({ ...said, question: "Vlevo. Vpravo. Dole" });
  });

  it("goes on over a line broken by hand in the middle of a sentence", () => {
    expect(infoLine(explanation("Hlavní město\nčeské republiky"), settings)?.question).toBe("Hlavní město české republiky");
    expect(infoLine(explanation("Nejdelší řeka\nprotéká Prahou\n- Vltava"), settings)?.question).toBe("Nejdelší řeka protéká Prahou. - Vltava");
    expect(infoLine(explanation("Bitva na\nBílé hoře\nV roce\n1620"), settings)?.question).toBe("Bitva na Bílé hoře. V roce 1620");
    expect(infoLine(explanation("Kolo 2\nZeměpis"), settings)?.question).toBe("Kolo 2. Zeměpis");
  });

  it("says nothing for a text with no letter or digit", () => {
    expect(infoLine(explanation(" – "), settings)).toBeNull();
  });

  it("says a right answer that is only a sign the voice says in words", () => {
    const signs = withRight(question("Znak?", ["%", "§"]), [[0, 100]]);
    expect(answerLine(signs, settings)).toMatchObject({ answers: ["%", "§"], right: [0] });
    expect(answerLine(withRight(question("Znak?", ["?", "§"]), [[0, 100]]), settings)).toBeNull();
  });
});

describe("showReading", () => {
  const q = withRight(question("Kde?", ["Brno", "Praha"]), [[1, 100]]);
  const base = { slide: q, settings, readAloud: "question", readCorrectAnswer: true, readInfoSlides: true } as const;
  const at = (phase: GameView["phase"], change: Partial<GameView> = {}) => showReading({ ...base, phase, ...change } as GameView);

  it("reads the question while it is asked, and its right answer once shown", () => {
    expect(at({ phase: "question", step: "ready" })).toEqual({ kind: "question", line: { ...said, question: "Kde?" } });
    expect(at({ phase: "question", step: "running", clock: {} } as GameView["phase"])?.kind).toBe("question");
    expect(at({ phase: "question", step: "closed" })).toBeNull();
    expect(at({ phase: "question", step: "revealed", winner: null })).toEqual({ kind: "answer", line: { ...said, question: "Kde?", answers: ["Brno", "Praha"], right: [1], correct: true } });
  });

  it("reads info slides, each part only while switched on", () => {
    expect(at({ phase: "billboard" }, { slide: billboard("Kolo 2", "") })?.kind).toBe("info");
    expect(at({ phase: "explanation" }, { slide: explanation("Proto."), readInfoSlides: false })).toBeNull();
    expect(at({ phase: "question", step: "revealed", winner: null }, { readCorrectAnswer: false })).toBeNull();
    expect(at({ phase: "question", step: "ready" }, { readAloud: "off" })).toBeNull();
    expect(at({ phase: "endOfRound" })).toBeNull();
  });
});

describe("momentOf", () => {
  const at = (phase: GameView["phase"]) => momentOf({ phase } as GameView);

  it("keeps one moment for a question while it is asked, whatever its step", () => {
    expect(at({ phase: "question", step: "ready" })).toBe("question");
    expect(at({ phase: "question", step: "closed" })).toBe("question");
    expect(at({ phase: "question", step: "revealed", winner: null })).toBe("answer");
  });

  it("has a moment for an info slide and none for the rest", () => {
    expect(at({ phase: "billboard" })).toBe("info");
    expect(at({ phase: "explanation" })).toBe("info");
    expect(at({ phase: "endOfRound" })).toBeNull();
    expect(momentOf(null)).toBeNull();
  });
});

describe("cueAtMoment", () => {
  const at = (phase: GameView["phase"]) => cueAtMoment({ phase } as GameView);
  const clock = { kind: "running", startedAtMs: 0, durationMs: 30000 } as unknown as Extract<GameView["phase"], { step: "running" }>["clock"];

  it("waits out the reveal's cue before a right answer", () => {
    expect(at({ phase: "question", step: "revealed", winner: null })).toBe(true);
  });

  it("waits out the clock's start cue before a question that shows already running", () => {
    expect(at({ phase: "question", step: "running", clock })).toBe(true);
  });

  it("reads at once a question waiting for its clock, an info slide and nothing", () => {
    expect(at({ phase: "question", step: "ready" })).toBe(false);
    expect(at({ phase: "billboard" })).toBe(false);
    expect(at({ phase: "explanation" })).toBe(false);
    expect(cueAtMoment(null)).toBe(false);
  });
});

describe("lineText", () => {
  it("says a right answer with its letter, as the app's voice does", () => {
    expect(lineText({ ...said, answers: ["", "Praha"], correct: true })).toBe("Správná odpověď je za Bé. Praha.");
    expect(lineText({ ...said, answers: ["Brno", "", "Praha"], correct: true })).toBe("Správné odpovědi jsou: Á: Brno. Cé: Praha.");
    expect(lineText({ ...said, language: "en", answers: ["", "Paris"], correct: true })).toBe("The right answer is B. Paris.");
    expect(lineText({ ...said, answers: ["", " "], correct: true })).toBe("");
  });

  it("says only the right answers of a line that sends the whole list", () => {
    expect(lineText({ ...said, question: "Kde?", answers: ["Brno", "Praha", "Ostrava"], right: [1], correct: true })).toBe("Správná odpověď je za Bé. Praha.");
    expect(lineText({ ...said, question: "Kde?", answers: ["Brno", "Praha", "Ostrava"], right: [0, 2], correct: true })).toBe("Správné odpovědi jsou: Á: Brno. Cé: Ostrava.");
  });

  it("joins the title, the question and the answers a system voice reads instead", () => {
    expect(lineText({ ...said, title: "Kolo 2", question: "Kde?", answers: ["Brno", "", "Praha"] })).toBe("Kolo 2. Kde? Brno. Praha.");
    expect(lineText({ ...said, question: "Hlavní město –", answers: ["Brno,", "Řekl „Ahoj!“", "x;"] })).toBe("Hlavní město. Brno. Řekl „Ahoj!“ x;");
  });
});

describe("showLines", () => {
  it("prepares what the show reads, each once, in slide order", () => {
    const quiz = {
      slides: [question("Kdo?", ["Já"]), billboard("Kolo 1", ""), withRight(question("Kdo?", ["Já"]), [[0, 100]]), question("Kde?", []), explanation("Proto.")],
      settings,
    } as unknown as Quiz;
    const switches = { readAloud: "questionAndAnswers", readCorrectAnswer: false, readInfoSlides: false } as const;
    expect(showLines(quiz, switches)).toEqual([
      { ...said, question: "Kdo?", answers: ["Já"] },
      { ...said, question: "Kde?" },
    ]);
    expect(showLines(quiz, { ...switches, readAloud: "off", readCorrectAnswer: true, readInfoSlides: true })).toEqual([
      { ...said, title: "Kolo 1" },
      { ...said, question: "Kdo?", answers: ["Já"], right: [0], correct: true },
      { ...said, question: "Proto." },
    ]);
    expect(voiceLine(question("  ", []), settings)).toBeNull();
    expect(voiceLine(null, settings)).toBeNull();
  });
});

describe("the pronunciation list", () => {
  const dictionary = [{ word: "Connery", sayAs: "Koneri" }, { word: "Bond", sayAs: "Bont" }];
  const film = withRight(question("Kdo hrál Bonda po Connerym?", ["Connery", "Moore"]), [[0, 100]]);

  it("applies to every line the voice reads: questions, read-as texts, answers, right answers and info slides", () => {
    expect(voiceLine(film, settings, "questionAndAnswers", dictionary)?.answers).toEqual(["Koneri", "Moore"]);
    expect(voiceLine({ ...film, readAs: "Kdo je Connery?" } as Slide, settings, "question", dictionary)?.question).toBe("Kdo je Koneri?");
    expect(answerLine(film, settings, dictionary)?.answers).toEqual(["Koneri", "Moore"]);
    expect(infoLine(billboard("Bond", "Sean Connery"), settings, dictionary)).toEqual({ ...said, title: "Bont", question: "Sean Koneri" });
    const view = { slide: film, settings, readAloud: "question", readCorrectAnswer: true, readInfoSlides: true, pronunciations: dictionary };
    expect(showReading({ ...view, phase: { phase: "question", step: "ready" } } as unknown as GameView)?.line.question).toBe("Kdo hrál Bonda po Connerym?");
    expect(showReading({ ...view, phase: { phase: "question", step: "revealed", winner: null } } as unknown as GameView)?.line.answers).toEqual(["Koneri", "Moore"]);
    expect(lineText(answerLine(film, settings, dictionary)!)).toBe("Správná odpověď je za Á. Koneri.");
  });

  it("is what the show's clips are prepared with", () => {
    const quiz = { slides: [film], settings, pronunciations: dictionary } as unknown as Quiz;
    const switches = { readAloud: "questionAndAnswers", readCorrectAnswer: false, readInfoSlides: false } as const;
    expect(showLines(quiz, switches)[0].answers).toEqual(["Koneri", "Moore"]);
  });

  it("is looked up in every text the voice can read, as written", () => {
    const quiz = { slides: [{ ...film, readAs: "Kdo?" }, billboard("Kolo", "Bond"), explanation("Proto.")], settings, pronunciations: dictionary } as unknown as Quiz;
    expect(readTexts(quiz.slides, settingsOf(quiz))).toEqual(["", "Kdo?", "Connery", "Moore", "Kolo", "Bond", "", "Proto."]);
  });
});

describe("pickSystemVoice", () => {
  const voice = (name: string, lang: string, localService = true, isDefault = false): SystemVoice => ({ name, lang, localService, default: isDefault });

  it("prefers a voice on this computer, then the language's own region", () => {
    const online = voice("Online", "cs-CZ", false);
    const jakub = voice("Jakub", "cs-CZ");
    const english = voice("Zira", "en-US", true, true);
    expect(pickSystemVoice([online, english, jakub], "cs")).toBe(jakub);
    expect(pickSystemVoice([online, english], "cs")).toBe(online);
    expect(pickSystemVoice([voice("David", "en-US"), voice("Hazel", "en_GB")], "en")?.name).toBe("Hazel");
    expect(pickSystemVoice([english], "cs")).toBeNull();
  });
});

describe("voices", () => {
  it("names each voice and ships a sample of it in every language", () => {
    const t = translator("en");
    expect(VOICES.map((v) => voiceName(t, v))).toEqual([
      "Female voice 1",
      "Female voice 2",
      "Female voice 3",
      "Female voice 4",
      "Female voice 5",
      "Male voice 1",
      "Male voice 2",
      "Male voice 3",
      "Male voice 4",
      "Male voice 5",
    ]);
    for (const language of ["cs", "en"] as const) for (const v of VOICES) expect(sampleUrl(language, v), `${language}-${v}`).not.toBeNull();
  });

  it("lets a try or a sample stop anything but the show's reading", () => {
    expect(mayTakeVoice(null, "sample cs-0")).toBe(true);
    expect(mayTakeVoice("preview", "sample cs-0")).toBe(true);
    expect(mayTakeVoice("sample cs-0", "preview")).toBe(true);
    expect(mayTakeVoice("sample cs-0", "show")).toBe(true);
    expect(mayTakeVoice("show", "show")).toBe(true);
    expect(mayTakeVoice("show", "preview")).toBe(false);
    expect(mayTakeVoice("show", "sample en-3")).toBe(false);
  });
});

describe("soundsItself", () => {
  const sound = (start: "onSlide" | "withClock" | "onDemand", volume = 80) =>
    ({ file: "a.mp3", start, repeat: false, volume, part: { fromMs: 0, toMs: null } }) as unknown as NonNullable<Slide["sound"]>;
  const video = (autoplay: boolean, muted = false) => ({ file: "v.mp4", autoplay, muted, volume: 80, introPauseMs: 0 }) as unknown as NonNullable<Slide["video"]>;
  const slide = (change: Partial<Slide>) => ({ ...question("Co hraje?", []), ...change }) as Slide;

  it("leaves a slide with its own sound, however it starts, to be read when asked", () => {
    expect(soundsItself(slide({}))).toBe(false);
    for (const start of ["onSlide", "withClock", "onDemand"] as const) expect(soundsItself(slide({ sound: sound(start) })), start).toBe(true);
    expect(soundsItself(slide({ sound: sound("withClock", 0) }))).toBe(false);
  });

  it("counts a video only when it plays by itself and is heard", () => {
    expect(soundsItself(slide({ video: video(true) }))).toBe(true);
    expect(soundsItself(slide({ video: video(false) }))).toBe(false);
    expect(soundsItself(slide({ video: video(true, true) }))).toBe(false);
  });

  it("counts a background video with its sound on, as a slide video with sound", () => {
    const background = { file: "media/ambience.mp4", repeat: true, muted: false, sync: false };
    expect(soundsItself(slide({ background }))).toBe(true);
    expect(soundsItself(slide({ background: { ...background, sync: true } }))).toBe(true);
    expect(soundsItself(slide({ background: { ...background, muted: true } }))).toBe(false);
    expect(soundsItself(slide({ background: { ...background, file: "media/hall.jpg" } }))).toBe(false);
  });
});

describe("soundsAtAnswer", () => {
  const replay = { part: { fromMs: 0, toMs: null }, delayMs: 0 };
  const sound = (change: object = {}) => ({ file: "a.mp3", start: "onSlide", repeat: false, volume: 80, replay: null, ...change }) as unknown as NonNullable<Slide["sound"]>;
  const video = (change: object = {}) => ({ file: "v.mp4", autoplay: true, muted: false, volume: 80, repeat: false, replay: null, ...change }) as unknown as NonNullable<Slide["video"]>;
  const slide = (change: Partial<Slide>) => ({ ...question("Co hraje?", []), ...change }) as Slide;

  it("reads a music round's answer once its song has ended", () => {
    expect(soundsAtAnswer(slide({ sound: sound() }), false)).toBe(false);
    expect(soundsAtAnswer(slide({ video: video() }), false)).toBe(false);
  });

  it("leaves it to be read when asked while the slide still sounds", () => {
    expect(soundsAtAnswer(slide({ sound: sound() }), true)).toBe(true);
    expect(soundsAtAnswer(slide({ sound: sound({ replay }) }), false)).toBe(true);
    expect(soundsAtAnswer(slide({ video: video({ replay }) }), false)).toBe(true);
    expect(soundsAtAnswer(slide({ video: video({ repeat: true }) }), false)).toBe(true);
    expect(soundsAtAnswer(slide({ video: video({ replay, muted: true }) }), false)).toBe(false);
  });

  it("leaves it to be read when asked under a heard background video that repeats and plays on after the question", () => {
    const background = { file: "media/ambience.mp4", repeat: true, muted: false, sync: false };
    expect(soundsAtAnswer(slide({ background }), false)).toBe(true);
    // A synced one pauses once the question is over, and one that does not repeat has ended, as a slide video's.
    expect(soundsAtAnswer(slide({ background: { ...background, sync: true } }), false)).toBe(false);
    expect(soundsAtAnswer(slide({ background: { ...background, repeat: false } }), false)).toBe(false);
    expect(soundsAtAnswer(slide({ background: { ...background, muted: true } }), false)).toBe(false);
  });
});

describe("readingTapped", () => {
  it("turns the question with its answers on from off, and everything off from there", () => {
    expect(readingTapped("off")).toBe("questionAndAnswers");
    expect(readingTapped("questionAndAnswers")).toBe("off");
  });

  it("switches a lit switch off when the show reads the question alone, not adding the answers", () => {
    expect(readingTapped("question")).toBe("off");
    // Two taps still reach the answers of a quiz that reads the question alone.
    expect(readingTapped(readingTapped("question"))).toBe("questionAndAnswers");
  });
});

describe("readingSwitchedOn", () => {
  it("reads the question with its answers when the quiz reads nothing, else what the quiz reads", () => {
    expect(readingSwitchedOn("off")).toBe("questionAndAnswers");
    expect(readingSwitchedOn("question")).toBe("question");
    expect(readingSwitchedOn("questionAndAnswers")).toBe("questionAndAnswers");
  });

  it("offers every choice of what to read out exactly once", () => {
    const every: ReadAloud[] = ["off", "question", "questionAndAnswers"];
    expect([...READ_ALOUD_CHOICES].sort()).toEqual([...every].sort());
    expect(new Set(READ_ALOUD_CHOICES).size).toBe(READ_ALOUD_CHOICES.length);
  });
});
