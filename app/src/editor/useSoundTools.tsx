import { useState, type ReactNode } from "react";
import { useApp } from "../app-context";
import { useLatest } from "../hooks";
import { MAX_DECODED_MINUTES } from "../audio/decode";
import { decibels } from "../format";
import { mediaFileName, mediaUrl } from "../media";
import type { Slide } from "../types";
import type { OpenQuiz } from "./editor-state";
import type { Edit } from "./history";
import { LoudnessDialog } from "./LoudnessDialog";
import { gainsStillMeasured, LOUDNESS_STATUS_KEYS, measureSound, normalizedGain, playsMeasured, readLoudnessTarget, unreadSound } from "./normalize";
import { setSoundOptions, setVideoOptions } from "./slides";
import { TrimDialog } from "./TrimDialog";
import { VideoTrimDialog } from "./VideoTrimDialog";
import { useClosedWhenGone } from "./window-gone";

export interface SoundTools {
  /** Opens the trim window for a slide's sound or video. */
  trim: (id: string, media: "sound" | "video") => void;
  /** Measures a slide's sound and sets its loudness gain to the remembered target (SN-9). */
  normalize: (id: string) => void;
  /** Opens the window that evens out every sound of the quiz. */
  normalizeAll: () => void;
  /** Whether one of the windows is open, which then takes the keys. */
  windowOpen: boolean;
  /** The open window, to draw in the editor. */
  windows: ReactNode;
}

/**
 * The editor's tools for a slide's sound and video: the trim windows and
 * evening out loudness, one sound or all of them. It holds which window is
 * open and draws it.
 */
export function useSoundTools(open: OpenQuiz | null, edit: (edit: Edit, mergeKey?: string) => boolean): SoundTools {
  const { t, lang, notify, caution, fail } = useApp();
  const [trimOf, setTrimOf] = useState<{ id: string; media: "sound" | "video" } | null>(null);
  const [loudness, setLoudness] = useState(false);
  const quiz = open?.history.present ?? null;
  // The quiz as it is when a measurement ends, which may be long after it began.
  const latestQuiz = useLatest(quiz);
  const slides = quiz?.slides ?? [];
  const trimSlide = trimOf === null ? undefined : slides.find((s) => s.id === trimOf.id);
  // A change made meanwhile (an AI reply, a picked picture that replaces the video) can take the trimmed sound or video away.
  const trimming = useClosedWhenGone(
    trimOf !== null,
    trimOf !== null && Boolean(trimOf.media === "sound" ? trimSlide?.sound : trimSlide?.video),
    quiz !== null,
    () => setTrimOf(null),
    "trimGone",
  );
  // Whether the editor took the change: not once the quizmaster left Studio, nor while another quiz takes this one's place.
  const updateSlide = (id: string, update: (s: Slide) => Slide) => edit({ type: "updateSlide", id, update });

  const normalize = (id: string) => {
    const sound = slides.find((s) => s.id === id)?.sound;
    if (!open || !sound) return;
    measureSound(mediaUrl(open.mediaRoot, sound.file), sound).then(
      (measured) => {
        // Only while the slide still plays the part that was measured: another file or part picked meanwhile is left as it is.
        const stillMeasured = (s: Slide | undefined) => playsMeasured(s?.sound, sound);
        const now = latestQuiz.current;
        if (now && !stillMeasured(now.slides.find((s) => s.id === id))) return caution(t("normalizeSoundChanged"));
        const change = normalizedGain(sound.gainDb, measured, readLoudnessTarget());
        const { gainDb } = change;
        // Measured once the editor no longer takes it, nothing changed.
        const taken = gainDb === null || updateSlide(id, (s) => (stillMeasured(s) ? setSoundOptions(s, { gainDb }) : s));
        if (!taken) return caution(t("normalizeNotTaken"));
        // Silent, too short or limited: it did not come out as asked.
        const done = change.status === "changed" || change.status === "atTarget";
        (done ? notify : caution)(t(change.message, { gain: decibels(gainDb ?? sound.gainDb, true, lang) }));
      },
      (error: unknown) => {
        console.error("normalize:", error);
        fail(t(LOUDNESS_STATUS_KEYS[unreadSound(error)], { minutes: MAX_DECODED_MINUTES }));
      },
    );
  };

  const windows = open && (
    <>
      {trimOf?.media === "sound" && trimSlide?.sound && (
        <TrimDialog
          key={trimSlide.id}
          url={mediaUrl(open.mediaRoot, trimSlide.sound.file)}
          name={mediaFileName(trimSlide.sound.file)}
          sound={trimSlide.sound}
          canReplay={trimSlide.type === "question"}
          onApply={(trim) => updateSlide(trimSlide.id, (s) => setSoundOptions(s, trim))}
          onClose={() => setTrimOf(null)}
        />
      )}
      {trimOf?.media === "video" && trimSlide?.video && (
        <VideoTrimDialog
          key={trimSlide.id}
          url={mediaUrl(open.mediaRoot, trimSlide.video.file)}
          name={mediaFileName(trimSlide.video.file)}
          video={trimSlide.video}
          canReplay={trimSlide.type === "question"}
          onApply={(trim) => updateSlide(trimSlide.id, (s) => setVideoOptions(s, trim))}
          onClose={() => setTrimOf(null)}
        />
      )}
      {loudness && quiz && (
        <LoudnessDialog
          quiz={quiz}
          mediaRoot={open.mediaRoot}
          onApply={(gains) => {
            // Only where the slide still plays the file and part measured, as for one sound.
            const { kept, changed } = gainsStillMeasured(latestQuiz.current?.slides ?? [], gains);
            const edits: Edit[] = kept.map(([id, { gainDb, sound }]) => ({
              type: "updateSlide",
              id,
              update: (s: Slide) => (playsMeasured(s.sound, sound) ? setSoundOptions(s, { gainDb }) : s),
            }));
            if (edits.length > 0) {
              edit({ type: "batch", edits });
              notify(t("loudnessApplied", { n: edits.length }));
            }
            if (changed > 0) caution(t("loudnessSomeChanged", { n: changed }));
          }}
          onClose={() => setLoudness(false)}
        />
      )}
    </>
  );

  return {
    trim: (id, media) => setTrimOf({ id, media }),
    normalize,
    normalizeAll: () => setLoudness(true),
    windowOpen: trimming || loudness,
    windows,
  };
}
