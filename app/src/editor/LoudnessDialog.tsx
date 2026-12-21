import { useEffect, useMemo, useState } from "react";
import { useApp } from "../app-context";
import { decodeAudioFile, MAX_DECODED_MINUTES } from "../audio/decode";
import { LOUDNESS_TARGETS, type Loudness, type LoudnessTarget } from "../audio/loudness";
import { measureParts } from "../audio/measure";
import { decibels } from "../format";
import { mediaFileName, mediaUrl } from "../media";
import { useLatest } from "../hooks";
import type { Quiz, SoundClip } from "../types";
import { Dialog, Select } from "./controls";
import { LOUDNESS_STATUS_KEYS, LOUDNESS_TARGET_KEYS, normalizedGain, playsMeasured, readLoudnessTarget, unreadSound, writeLoudnessTarget, type UnreadSound } from "./normalize";

interface LoudnessDialogProps {
  quiz: Quiz;
  /** Folder the quiz's media references resolve against. */
  mediaRoot: string;
  /** Sets the loudness gain of the sounds on these slides (by id), as one undo step, where each still plays the file and part measured. */
  onApply: (gains: Map<string, { gainDb: number; sound: Measurement["sound"] }>) => void;
  onClose: () => void;
}

/** A measured sound: its loudness, or why it was not measured. */
type Measured = Loudness | UnreadSound;
/** A slide's measured sound, with the file and part it was measured on. */
interface Measurement {
  sound: Pick<SoundClip, "file" | "part">;
  result: Measured;
}

/** What `measurement` says of `sound`: nothing once the slide plays another file or part (an AI reply changed it meanwhile). */
function measuredOf(measurement: Measurement | undefined, sound: SoundClip): Measured | undefined {
  return measurement && playsMeasured(sound, measurement.sound) ? measurement.result : undefined;
}

/**
 * Measures every sound of the quiz and evens them out to one loudness
 * (SN-9): a row per sound with its loudness, peak, the change it needs and
 * why, ticked when it changes. Files are not changed; Apply sets each ticked
 * sound's loudness gain. The chosen target is remembered on this computer.
 */
export function LoudnessDialog({ quiz, mediaRoot, onApply, onClose }: LoudnessDialogProps) {
  const { t, lang } = useApp();
  const rows = useMemo(() => quiz.slides.flatMap((slide, i) => (slide.sound ? [{ id: slide.id, n: i + 1, sound: slide.sound }] : [])), [quiz]);
  const [target, setTarget] = useState<LoudnessTarget>(readLoudnessTarget);
  const [measured, setMeasured] = useState<ReadonlyMap<string, Measurement>>(new Map());
  // What is measured already, so a change of the quiz while the window is open measures only what it changed.
  const latestMeasured = useLatest(measured);
  const [unticked, setUnticked] = useState<ReadonlySet<string>>(new Set());

  // One file at a time, each decoded once however many slides play it, so
  // only one file's samples are in memory.
  useEffect(() => {
    let alive = true;
    void (async () => {
      const waiting = rows.filter((row) => measuredOf(latestMeasured.current.get(row.id), row.sound) === undefined);
      for (const file of new Set(waiting.map((row) => row.sound.file))) {
        const results = new Map<string, Measurement>();
        const playing = waiting.filter((r) => r.sound.file === file);
        try {
          const loudness = await measureParts(await decodeAudioFile(mediaUrl(mediaRoot, file)), playing.map((row) => row.sound.part));
          playing.forEach((row, i) => results.set(row.id, { sound: row.sound, result: loudness[i] }));
        } catch (error) {
          console.error("loudness:", error);
          for (const row of playing) results.set(row.id, { sound: row.sound, result: unreadSound(error) });
        }
        if (!alive) return;
        setMeasured((done) => new Map([...done, ...results]));
      }
    })();
    return () => {
      alive = false;
    };
  }, [rows, mediaRoot, latestMeasured]);

  const results = rows.map((row) => {
    const loudness = measuredOf(measured.get(row.id), row.sound);
    const read = typeof loudness === "object" ? loudness : null;
    const change = read ? normalizedGain(row.sound.gainDb, read, target) : null;
    /** The new gain; null when it stays. */
    const gainDb = change?.gainDb ?? null;
    const status = change?.status ?? (typeof loudness === "string" ? loudness : null);
    return { ...row, loudness, read, change, status, gainDb, ticked: gainDb !== null && !unticked.has(row.id) };
  });
  // Counted by the rows as they are now: a slide removed or given another sound meanwhile counts as it is.
  const measuredCount = results.filter((row) => row.loudness !== undefined).length;
  const done = measuredCount === rows.length;
  const apply = () => {
    writeLoudnessTarget(target);
    onApply(new Map(results.flatMap((row) => (row.ticked && row.gainDb !== null ? [[row.id, { gainDb: row.gainDb, sound: row.sound }]] : []))));
    onClose();
  };

  return (
    <Dialog
      title={t("normalizeAllTitle")}
      className="loudness-dialog"
      onClose={onClose}
      footer={
        <>
          <span className="dialog-status" role="status">{done ? t("loudnessDone", { n: rows.length }) : t("loudnessMeasuring", { done: measuredCount, n: rows.length })}</span>
          <span className="spacer" />
          <button type="button" className="primary" disabled={!done || !results.some((row) => row.ticked)} onClick={apply}>
            {t("apply")}
          </button>
          <button type="button" onClick={onClose}>
            {t("cancel")}
          </button>
        </>
      }
    >
      <label className="loudness-target">
        {t("loudnessTarget")}
        <Select label={t("loudnessTarget")} value={target} options={LOUDNESS_TARGETS.map((value) => [value, t(LOUDNESS_TARGET_KEYS[value])])} onChange={setTarget} />
      </label>
      {rows.length === 0 ? (
        <p className="muted">{t("loudnessNoSounds")}</p>
      ) : (
        <table className="loudness-table">
          <thead>
            <tr>
              <th />
              <th>{t("loudnessSlide")}</th>
              <th>{t("loudnessSound")}</th>
              <th>{t("loudnessLufs")}</th>
              <th>{t("loudnessPeak")}</th>
              <th>{t("loudnessChange")}</th>
              <th>{t("loudnessStatus")}</th>
            </tr>
          </thead>
          <tbody>
            {results.map((row) => (
              <tr key={row.id}>
                <td>
                  <input
                    type="checkbox"
                    aria-label={mediaFileName(row.sound.file)}
                    checked={row.ticked}
                    disabled={row.gainDb === null}
                    onChange={(e) =>
                      setUnticked((current) => {
                        const next = new Set(current);
                        if (e.target.checked) next.delete(row.id);
                        else next.add(row.id);
                        return next;
                      })
                    }
                  />
                </td>
                <td className="tabular">{row.n}</td>
                <td className="loudness-file" title={row.sound.file}>
                  {mediaFileName(row.sound.file)}
                </td>
                <td className="tabular">{row.read && row.read.lufs !== null ? decibels(row.read.lufs, false, lang) : ""}</td>
                <td className="tabular">{row.read && Number.isFinite(row.read.peakDb) ? decibels(row.read.peakDb, false, lang) : ""}</td>
                <td className="tabular">{row.change ? decibels((row.gainDb ?? row.sound.gainDb) - row.sound.gainDb, true, lang) : ""}</td>
                <td>{row.status === null ? t("loudnessWaiting") : t(LOUDNESS_STATUS_KEYS[row.status], { minutes: MAX_DECODED_MINUTES })}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Dialog>
  );
}
