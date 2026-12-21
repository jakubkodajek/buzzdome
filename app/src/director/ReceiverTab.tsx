import { useCallback, useEffect, useState } from "react";
import { BUTTONS, buttonName } from "../answers";
import { api } from "../api";
import { useApp, useRun } from "../app-context";
import { MAX_BUZZER_ID } from "../bindings/Constants";
import { timeOfDay } from "../format";
import { useBackendEvent, useGameView, useLearnProgress } from "../hooks";
import type { Translate } from "../i18n";
import { CrossIcon } from "../icons";
import { errorNotice, hex4, receiverStatusText, REMOTE_ACTIONS, remoteActionText, remoteKeyText, settingsLostNotice, vidPid } from "../messages";
import { NoticeBox, ToneDot, type TonedNotice } from "../notice";
import type { Button, BuzzerSeen, DeviceInfo, Press, PressEvent, RawReport, ReceiverInfo, ReceiverStatus, RemoteAction, RemoteKey, RemoteKeyAction } from "../types";
import { confirmAction } from "../confirm";
import { BuzzerColours } from "./BuzzerColours";
import { receiverLook } from "./hardware-status";
import { typedBuzzer } from "./team-selection";

const LOG_LEN = 40;

const hexBytes = (bytes: number[]) => bytes.map((b) => b.toString(16).padStart(2, "0")).join(" ");
/** A press as the logs show it, with the buzzer's own timer when it sends one. */
const pressLabel = (t: Translate, p: Press) =>
  `${p.buzzer} ${buttonName(t, p.button)}${p.timer === null ? "" : ` · ${t("pressTimer", { timer: p.timer })}`}`;
const isKeyboardOrMouse = (d: DeviceInfo) => d.usagePage === 1 && (d.usage === 2 || d.usage === 6);

/**
 * Receiver setup and diagnostics: pick the USB receiver, see which buzzers it hears, choose what the remote's keys
 * do and the buzzers' colours, watch its raw data, teach buttons.
 */
export function ReceiverTab() {
  const { t, lang, notify, fail } = useApp();
  const run = useRun();
  // The backend refuses to forget learned buttons in a show, and learning would mute its presses.
  const showRunning = useGameView() !== null;
  const [info, setInfo] = useState<ReceiverInfo | null>(null);
  const [status, setStatus] = useState<ReceiverStatus | null>(null);
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [raw, setRaw] = useState<RawReport[]>([]);
  const [presses, setPresses] = useState<(PressEvent & { at: number })[]>([]);
  const [buzzers, setBuzzers] = useState<BuzzerSeen[]>([]);
  const [latest, setLatest] = useState<number | null>(null);
  const [remote, setRemote] = useState<RemoteKeyAction[]>([]);
  const [pressedKey, setPressedKey] = useState<RemoteKey | null>(null);
  // The buzzer to teach as typed, so the field can be cleared before another number; null while it is none.
  const [buzzerText, setBuzzerText] = useState("1");
  const buzzer = typedBuzzer(buzzerText);
  const [button, setButton] = useState<Button>("a");
  // What the last learning came to: the button learned, or why not.
  const [learnt, setLearnt] = useState<TonedNotice | null>(null);
  const [udev, setUdev] = useState("");

  const reload = useCallback(() => {
    run(
      api.receiverInfo().then((i) => {
        setInfo(i);
        setStatus(i.status);
        setRaw([...i.recent].reverse().slice(0, LOG_LEN));
        setBuzzers(i.buzzers);
        setRemote(i.remote);
      }),
    );
  }, [run]);

  const refreshDevices = useCallback(() => run(api.receiverDevices().then(setDevices)), [run]);

  useEffect(() => {
    reload();
    refreshDevices();
  }, [reload, refreshDevices]);

  useBackendEvent("receiver-status", (next) => {
    setStatus(next);
    reload();
    // A receiver found by itself shows in the list.
    refreshDevices();
  });
  useBackendEvent("receiver-buzzer", (seen) => {
    setBuzzers((list) => [...list.filter((b) => b.buzzer !== seen.buzzer), seen].sort((a, b) => a.buzzer - b.buzzer));
    setLatest(seen.buzzer);
  });
  useBackendEvent("receiver-raw", (report) => setRaw((list) => [report, ...list].slice(0, LOG_LEN)));
  useBackendEvent("receiver-remote", ({ key }) => setPressedKey(key));
  // eslint-disable-next-line no-restricted-properties -- the time of day a press came, as the log shows it, not the show clock
  useBackendEvent("receiver-press", (event) => setPresses((list) => [{ ...event, at: Date.now() }, ...list].slice(0, LOG_LEN)));
  const learn = useLearnProgress();
  // Learning stops with the tab, so presses never stay muted in a show.
  useEffect(() => () => void api.receiverLearnCancel().catch((e) => console.error(e)), []);

  useEffect(() => {
    if (info?.platform === "linux") api.receiverUdevRule().then(setUdev).catch(() => setUdev(""));
  }, [info?.platform, status]);

  const connected = status?.kind === "connected" ? status.device : null;
  // A receiver whose protocol the app knows has nothing to teach.
  const teaches = status?.kind !== "connected" || status.learnable;

  const setRemoteAction = (key: RemoteKey, action: RemoteAction) => run(api.receiverSetRemoteAction(key, action).then(reload));
  const resetRemote = () => run(confirmAction(t, t("remoteKeysResetConfirm"), t("remoteKeysReset")).then((yes) => (yes ? api.receiverResetRemote().then(reload) : undefined)));

  const exportLog = () => run(api.receiverExportLog({ filter: t("textFile"), fileName: "receiver-log" }).then((saved) => saved && notify(t("receiverLogSaved"))));
  const copyUdev = () => run(navigator.clipboard.writeText(udev).then(() => notify(t("copied")), () => fail(t("notCopied"))));

  const finishLearn = async () => {
    try {
      const learned = await api.receiverLearnFinish();
      setLearnt({ tone: "info", text: t("learned", { buzzer: learned.buzzer, button: buttonName(t, learned.button) }) });
      // Move on to the next button, then the next buzzer.
      const i = BUTTONS.indexOf(button);
      if (i < BUTTONS.length - 1) setButton(BUTTONS[i + 1]);
      else {
        setButton("a");
        setBuzzerText(String(learned.buzzer + 1));
      }
      reload();
    } catch (e) {
      setLearnt({ tone: "error", ...errorNotice(t, e) });
    }
  };

  return (
    <div className="receiver">
      <fieldset>
        <legend>{t("receiverStatus")}</legend>
        {info && !info.status ? (
          <NoticeBox notice={{ text: t("receiverUnavailable"), detail: info.initError ?? undefined }} />
        ) : (
          <p className={`receiver-state ${receiverLook(status)}`}>
            <ToneDot />
            <span>{status && receiverStatusText(t, status, info?.platform ?? "")}</span>
          </p>
        )}
        {receiverLook(status) === "warn" && <NoticeBox tone="warn" notice={{ text: t("receiverNoButtons") }} />}
        {status?.kind === "connected" && info && !info.chosen && <p className="muted">{t("receiverFoundAutomatically")}</p>}
        {status?.kind === "connected" && !status.hasLights && <p className="muted">{t("receiverNoLights")}</p>}
        {info?.settingsError && (
          <NoticeBox notice={settingsLostNotice(t, t("receiverSettingsLost"), info.settingsError)} />
        )}
        {info?.chosen && (
          <button title={t("findReceiverAutomaticallyHint")} onClick={() => run(api.receiverSelect(null).then(reload))}>
            {t("findReceiverAutomatically")}
          </button>
        )}
        {info?.platform === "linux" && udev && (
          // Open by itself while the receiver cannot be opened, which the rule is for.
          <details open={(status?.kind === "error" && status.problem === "cannotOpen") || undefined}>
            <summary>{t("linuxAccess")}</summary>
            <pre className="code">{udev}</pre>
            <button onClick={copyUdev}>{t("copy")}</button>
          </details>
        )}
      </fieldset>

      <fieldset>
        <legend>{t("buzzersSeen")}</legend>
        <p className="muted">{t("buzzersSeenHint")}</p>
        {buzzers.length > 0 ? (
          <ul className="buzzers-seen">
            {buzzers.map((b) => (
              <li key={b.buzzer} className={b.buzzer === latest ? "latest" : ""}>
                <strong>{b.buzzer}</strong>
                <span>{buttonName(t, b.button)}</span>
                <span className="muted">{timeOfDay(b.atMs, lang)}</span>
              </li>
            ))}
          </ul>
        ) : (
          <p className="muted">{t("noBuzzersSeen")}</p>
        )}
      </fieldset>

      <fieldset>
        <legend>{t("remoteKeys")}</legend>
        <p className="muted">{t("remoteKeysHint")}</p>
        <table className="grid remote-keys">
          <tbody>
            {remote.map(({ key, action }) => (
              <tr key={key} className={key === pressedKey ? "selected" : ""}>
                <th scope="row">{remoteKeyText(t, key)}</th>
                <td>
                  <select aria-label={remoteKeyText(t, key)} value={action} onChange={(e) => setRemoteAction(key, e.target.value as RemoteAction)}>
                    {REMOTE_ACTIONS.map((a) => (
                      <option key={a} value={a}>
                        {remoteActionText(t, a)}
                      </option>
                    ))}
                  </select>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        <div className="row">
          {pressedKey && <span>{t("remoteKeyPressed", { key: remoteKeyText(t, pressedKey) })}</span>}
          <span className="spacer" />
          <button onClick={resetRemote}>{t("remoteKeysReset")}</button>
        </div>
      </fieldset>

      {info && <BuzzerColours info={info} reload={reload} />}

      <fieldset>
        <legend>{t("devices")}</legend>
        <div className="row">
          <button onClick={refreshDevices}>{t("refresh")}</button>
          <span className="muted">{t("devicesHint")}</span>
        </div>
        <table className="grid">
          <thead>
            <tr>
              <th>VID:PID</th>
              <th>{t("colProduct")}</th>
              <th>{t("colManufacturer")}</th>
              <th>{t("colUsage")}</th>
              <th>{t("colInterface")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {devices.map((d) => (
              <tr key={d.path} className={connected?.path === d.path ? "selected" : isKeyboardOrMouse(d) ? "disabled" : ""}>
                <td className="mono">{vidPid(d)}</td>
                <td>{d.product ?? "—"}</td>
                <td>{d.manufacturer ?? "—"}</td>
                <td className="mono">
                  {hex4(d.usagePage)}/{hex4(d.usage)} {isKeyboardOrMouse(d) && <span className="muted">({t("keyboardDevice")})</span>}
                </td>
                <td>{d.interfaceNumber}</td>
                <td>
                  {connected?.path === d.path ? (
                    <>
                      {t("inUse")}{" "}
                      <button title={t("reconnectReceiverHint")} onClick={() => run(api.receiverSelect(info?.chosen ? d : null))}>
                        {t("reconnectReceiver")}
                      </button>
                    </>
                  ) : (
                    <button
                      disabled={isKeyboardOrMouse(d)}
                      title={isKeyboardOrMouse(d) ? t("devicesHint") : undefined}
                      onClick={() => run(api.receiverSelect(d).then(reload))}
                    >
                      {t("useReceiver")}
                    </button>
                  )}
                </td>
              </tr>
            ))}
            {devices.length === 0 && (
              <tr>
                <td colSpan={6} className="muted">
                  {t("noDevices")}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </fieldset>

      {teaches && (
        <fieldset>
          <legend>{t("learnTitle")}</legend>
          <p className="muted">{t("learnHint", { n: info?.learnedButtons ?? 0 })}</p>
          {learn?.active ? (
            <div className="row learn-active">
              <span>{t("learnPress", { button: buttonName(t, learn.button ?? "a"), buzzer: learn.buzzer ?? 0, n: learn.samples })}</span>
              <button disabled={!learn.canSave} onClick={finishLearn}>
                {t("learnSave")}
              </button>
              <button onClick={() => run(api.receiverLearnCancel())}>{t("learnCancel")}</button>
            </div>
          ) : (
            <div className="row">
              <label className="inline">
                {t("learnBuzzer")}
                <input
                  type="number"
                  min={1}
                  max={MAX_BUZZER_ID}
                  step={1}
                  className="narrow"
                  value={buzzerText}
                  onChange={(e) => setBuzzerText(e.target.value)}
                />
              </label>
              <label className="inline">
                {t("learnButton")}
                <select value={button} onChange={(e) => setButton(e.target.value as Button)}>
                  {BUTTONS.map((b) => (
                    <option key={b} value={b}>
                      {buttonName(t, b)}
                    </option>
                  ))}
                </select>
              </label>
              <button
                disabled={!connected || showRunning || buzzer === null}
                title={showRunning ? t("learnDuringShow") : connected ? undefined : t("learnNeedsReceiver")}
                onClick={() => {
                  setLearnt(null);
                  if (buzzer !== null) run(api.receiverLearnStart(buzzer, button));
                }}
              >
                {t("learnStart")}
              </button>
              <span className="spacer" />
              <button
                disabled={!info?.learnedButtons || showRunning}
                title={showRunning ? t("learnDuringShow") : undefined}
                onClick={() => run(confirmAction(t, t("learnForgetConfirm"), t("learnForget")).then((yes) => (yes ? api.receiverForgetLearned().then(reload) : undefined)))}
              >
                {t("learnForget")}
              </button>
            </div>
          )}
          {!learn?.active && (showRunning ? <p className="muted">{t("learnDuringShow")}</p> : !connected && <p className="muted">{t("learnNeedsReceiver")}</p>)}
          {learnt && <NoticeBox notice={learnt} tone={learnt.tone} />}
        </fieldset>
      )}

      <fieldset className="live">
        <legend>{t("liveInput")}</legend>
        <div className="row">
          <span className="muted">{t("liveHint")}</span>
          <span className="spacer" />
          <button onClick={exportLog}>{t("exportLog")}</button>
        </div>
        <div className="live-logs">
          <div>
            <h4>{t("presses")}</h4>
            <ul className="log">
              {presses.length === 0 && <li className="muted">{t("noPresses")}</li>}
              {presses.map((p, i) => (
                <li key={i} className={p.used ? "used" : ""}>
                  {timeOfDay(p.at, lang)} · {pressLabel(t, p.press)}
                  {p.used && ` · ${t("pressUsed")}`}
                </li>
              ))}
            </ul>
          </div>
          <div>
            <h4>{t("rawReports")}</h4>
            <ul className="log mono">
              {raw.length === 0 && <li className="muted">{t("noRawReports")}</li>}
              {raw.map((r, i) => (
                <li key={i}>
                  {hexBytes(r.bytes)}
                  {r.decoded.length > 0 && <span className="decoded"> → {r.decoded.map((p) => pressLabel(t, p)).join(", ")}</span>}
                  {r.remote.length > 0 && (
                    <span className="decoded"> → {t("remoteInLog", { keys: r.remote.map((k) => remoteKeyText(t, k)).join(", ") })}</span>
                  )}
                  {r.dropped.length > 0 && (
                    <span className="muted">
                      {" "}
                      <CrossIcon className="inline-icon" /> {r.dropped.map((p) => pressLabel(t, p)).join(", ")}: {t("droppedNotReady")}
                    </span>
                  )}
                </li>
              ))}
            </ul>
          </div>
        </div>
      </fieldset>
    </div>
  );
}
