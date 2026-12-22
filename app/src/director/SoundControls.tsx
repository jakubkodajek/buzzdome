// The show's sound at hand in the Director's command panel, also by touch:
// what the voice reads out in the running show (questions with their
// answers, the right answer once shown, info slides), and the levels of
// the voice, the effects and the music on this computer.

import { useState } from "react";
import { api } from "../api";
import { useApp, useRun } from "../app-context";
import { useReadPartSwitch, type ReadAloudSwitch } from "../audio/read-aloud";
import { MAX_PLAYER_VOLUME } from "../bindings/Constants";
import { useSoundLevels } from "../hooks";
import type { StringKey } from "../i18n";
import { CheckIcon, MutedIcon, QuestionIcon, SoundIcon, TextIcon } from "../icons";
import { readPreference, writePreference } from "../preferences";
import { Slider } from "../slider";
import type { GameView, ReadAloud, SoundChannel, SoundLevels } from "../types";
import { CommandButton } from "./CommandButton";
import { levelMemory } from "./sound-levels";

/** How far one step of a level slider moves it, in percent. */
const LEVEL_STEP = 5;

/** Where this computer keeps whether the level sliders show. */
const LEVELS_OPEN_KEY = "quiz-show.director.soundLevels";

/**
 * Whether the level sliders show at first: folded on a window too low for
 * them beside a running question's commands (the height `director.css`
 * lowers the commands at), whatever was left before, as the event laptop
 * is such a window; else as this computer last left them, open at first.
 */
function levelsOpenAtFirst(): boolean {
  if (typeof window !== "undefined" && window.matchMedia?.("(max-height: 800px)").matches) return false;
  return readPreference(LEVELS_OPEN_KEY) !== "false";
}

/** What the show reads out, under the switch's name. */
const READING_NOW: Record<ReadAloud, StringKey> = { off: "readingNowOff", question: "readingNowQuestion", questionAndAnswers: "readingNowQuestionAndAnswers" };

const LEVELS: [SoundChannel, StringKey, StringKey][] = [
  ["voice", "soundLevelVoice", "soundLevelVoiceHint"],
  ["effects", "soundLevelEffects", "soundLevelEffectsHint"],
  ["music", "soundLevelMusic", "soundLevelMusicHint"],
];

export function SoundControls({ view, reading }: { view: GameView; reading: ReadAloudSwitch }) {
  const { t } = useApp();
  const answer = useReadPartSwitch(view, "correctAnswer");
  const info = useReadPartSwitch(view, "infoSlides");
  const levels = useSoundLevels();
  // A muted level shows on the Volume button too, as the sliders may be folded away.
  const muted = LEVELS.filter(([channel]) => levels[channel] === 0).map(([, name]) => t(name));
  const [levelsOpen, setLevelsOpen] = useState(levelsOpenAtFirst);
  const toggleLevels = () => {
    writePreference(LEVELS_OPEN_KEY, String(!levelsOpen));
    setLevelsOpen(!levelsOpen);
  };
  return (
    <div className="sound-controls" role="group" aria-label={t("soundControls")}>
      <div className="command-row">
        <CommandButton
          compact
          icon={<QuestionIcon />}
          label={t("readSwitchQuestions")}
          title={`${t("readSwitchQuestionsHint")} · ${t(READING_NOW[reading.what])}`}
          pressed={reading.what !== "off"}
          onClick={reading.toggle}
        />
        {answer && <CommandButton compact icon={<CheckIcon />} label={t("readSwitchAnswer")} title={t("readSwitchAnswerHint")} pressed={answer.on} onClick={answer.toggle} />}
        {info && <CommandButton compact icon={<TextIcon />} label={t("readSwitchInfo")} title={t("readSwitchInfoHint")} pressed={info.on} onClick={info.toggle} />}
        <CommandButton
          compact
          icon={muted.length > 0 ? <MutedIcon /> : <SoundIcon />}
          label={t("soundLevels")}
          title={muted.length > 0 ? `${t("soundLevelsHint")} · ${t("soundLevelsMuted", { names: muted.join(", ") })}` : t("soundLevelsHint")}
          tone={muted.length > 0 ? "bad" : undefined}
          expanded={levelsOpen}
          onClick={toggleLevels}
        />
      </div>
      {levelsOpen && <SoundLevelSliders levels={levels} />}
    </div>
  );
}

/**
 * The levels of the voice, the effects and the music, each a slider that
 * acts at once; a tap on a level's name mutes it, and a second one brings
 * back the level it had.
 */
function SoundLevelSliders({ levels }: { levels: SoundLevels }) {
  const { t } = useApp();
  const run = useRun();
  const set = (channel: SoundChannel, level: number) => run(api.soundSetLevel(channel, level));
  // The level a change starts from (a press on the slider, or its focus
  // for the keys) is the one heard, not each step of a drag down to zero;
  // a muted channel comes back to it.
  const noteStart = (channel: SoundChannel) => levelMemory.note(channel, levels[channel]);
  const mute = (channel: SoundChannel) => {
    noteStart(channel);
    set(channel, levels[channel] > 0 ? 0 : levelMemory.back(channel));
  };
  return (
    <div className="sound-levels">
      {LEVELS.map(([channel, name, hint]) => (
        <div key={channel} className="sound-level" title={t(hint)}>
          {/* The name and the level over the slider's whole width: a tap mutes it or brings it back. */}
          <button
            className="sound-level-name"
            aria-pressed={levels[channel] === 0}
            aria-label={t(levels[channel] === 0 ? "soundLevelUnmute" : "soundLevelMute", { name: t(name) })}
            onClick={() => mute(channel)}
          >
            <span>{t(name)}</span>
            <span className="sound-level-value">{t("percent", { n: levels[channel] })}</span>
          </button>
          <Slider
            min={0}
            max={MAX_PLAYER_VOLUME}
            step={LEVEL_STEP}
            value={levels[channel]}
            aria-label={t(hint)}
            onPointerDown={() => noteStart(channel)}
            onFocus={() => noteStart(channel)}
            onChange={(e) => set(channel, Number(e.target.value))}
          />
        </div>
      ))}
    </div>
  );
}
