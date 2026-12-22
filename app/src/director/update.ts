// What the Director says of a newer version of the app (`UpdateBanner`, Settings).

import type { UpdateCheck } from "../hooks";
import type { Lang, Translate } from "../i18n";
import { errorText, isAppError } from "../messages";
import type { AvailableUpdate, UpdateProgress } from "../types";

/**
 * The question that confirms installing `update`, with what its release says
 * changed in the quizmaster's language `lang`, and that connected AI apps
 * must be opened again to use the new version's AI tools.
 */
export function installQuestion(t: Translate, lang: Lang, update: AvailableUpdate): string {
  const confirm = t("updateConfirm", { version: update.version });
  const question = update.aiApps ? `${confirm} ${t("updateRestartAiApps")}` : confirm;
  const notes = update.notes[lang];
  return notes ? `${question}\n\n${t("updateNotes")}\n${notes}` : question;
}

/**
 * How installing `version` goes, given how much of it has been downloaded:
 * null before the first progress report.
 */
export function installStatus(t: Translate, version: string, progress: UpdateProgress | null): string {
  const total = progress?.total;
  if (!progress || !total) return t("updateDownloading", { version });
  if (progress.downloaded >= total) return t("updateInstalling", { version });
  return t("updateDownloadingPercent", { version, percent: Math.floor((progress.downloaded * 100) / total) });
}

/**
 * Whether installing was refused because a show began during the download:
 * the update then waits until the show ends, when the banner offers it again.
 */
export function waitsForShow(error: unknown): boolean {
  return isAppError(error) && error.code === "showRunning";
}

/** Where the newest version can be downloaded by hand when the app cannot ask for it (`plugins.updater.endpoints` names its `latest.json`). */
export const RELEASES_PAGE = "https://github.com/jakubkodajek/Buzzdome/releases/latest";

/**
 * What Settings says of the last check for a newer version, given whether a
 * show runs (`showRunning`), when the banner that offers it stays hidden.
 */
export function updateCheckText(t: Translate, check: UpdateCheck, showRunning: boolean): string {
  if (check.checking || (check.update === undefined && check.error === null)) return t("updateChecking");
  if (check.error !== null) return errorText(t, check.error);
  if (!check.update) return t("updateCurrent");
  const version = check.update.version;
  return showRunning ? t("updateWaitsForShow", { version }) : t("updateOffered", { version });
}
