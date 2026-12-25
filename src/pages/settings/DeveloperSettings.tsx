import { useEffect, useState } from "react";
import { getEscapeShortcut, setEscapeShortcut } from "../../api/commands/frontend";
import { openFolder as openFolderCommand, readLog as readLogCommand } from "../../api/commands/settings";
import { isTauri } from "../../api/invoke";
import { AppTextarea } from "../../components/AppInput";
import {
  setVanillaReleaseTimeShown,
  useVanillaReleaseTimeShown,
} from "../../shell/releaseTimePreference";
import { setJavaArchShown, useJavaArchShown } from "../../shell/javaDisplayPreference";
import {
  setAlwaysShowTasksButton,
  useAlwaysShowTasksButton,
} from "../../shell/tasksButtonPreference";
import {
  setPluginDetailsShown,
  usePluginDetailsShown,
} from "../../shell/pluginDisplayPreference";
import { useI18n } from "../../i18n";
import SettingRow from "./SettingRow";
import SettingsCard from "./SettingsCard";
import { useSettingsStatus } from "./useSettingsStatus";

interface DeveloperSettingsProps {
  active: boolean;
}

const DEFAULT_ESCAPE_SHORTCUT = "Ctrl+Alt+C";
const MODIFIER_KEYS = new Set(["Control", "Alt", "Shift", "Meta"]);

function formatKeyEvent(e: KeyboardEvent): string | null {
  if (MODIFIER_KEYS.has(e.key)) return null;
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Meta");
  if (mods.length === 0) return null;

  let main = "";
  if (e.code.startsWith("Key") && e.code.length === 4) {
    main = e.code.slice(3).toUpperCase();
  } else if (e.code.startsWith("Digit") && e.code.length === 6) {
    main = e.code.slice(5);
  } else if (e.code === "Slash" || e.code === "NumpadDivide" || e.key === "/") {
    main = "/";
  } else if (e.code === "Space" || e.key === " ") {
    main = "Space";
  } else if (/^F([1-9]|1[0-9]|2[0-4])$/.test(e.key)) {
    main = e.key;
  } else if (e.key.length === 1) {
    main = e.key.toUpperCase();
  } else {
    main = e.key;
  }

  if (!main) return null;
  return [...mods, main].join("+");
}

function setHostRecordingFlag(recording: boolean) {
  (window as Window & { __MCUGL_RECORDING_SHORTCUT__?: boolean }).__MCUGL_RECORDING_SHORTCUT__ =
    recording;
}

/** 开发者选项：调试显示偏好、前端包逃生快捷键与运行日志。 */
export default function DeveloperSettings({ active }: DeveloperSettingsProps) {
  const { t } = useI18n();
  const showReleaseTime = useVanillaReleaseTimeShown();
  const showJavaArch = useJavaArchShown();
  const alwaysShowTasksButton = useAlwaysShowTasksButton();
  const showPluginDetails = usePluginDetailsShown();
  const { say } = useSettingsStatus();
  const [log, setLog] = useState("");
  const [escapeEnabled, setEscapeEnabled] = useState(false);
  const [escapeShortcut, setEscapeShortcutState] = useState(DEFAULT_ESCAPE_SHORTCUT);
  const [recordingShortcut, setRecordingShortcut] = useState(false);
  const [shortcutHint, setShortcutHint] = useState("");

  const readLog = async () => {
    setLog(await readLogCommand().catch((error: unknown) => String(error)));
    say("developer:logs", "");
  };

  useEffect(() => {
    if (!active) return;
    void readLogCommand().then(setLog).catch((error: unknown) => setLog(String(error)));
    if (isTauri()) {
      void getEscapeShortcut()
        .then((cfg) => {
          setEscapeEnabled(cfg.enabled);
          setEscapeShortcutState(cfg.shortcut || DEFAULT_ESCAPE_SHORTCUT);
        })
        .catch(() => {});
    }
  }, [active]);

  const persistEscapeShortcut = async (nextEnabled: boolean, nextShortcut: string) => {
    setEscapeEnabled(nextEnabled);
    setEscapeShortcutState(nextShortcut);
    if (!isTauri()) return;
    try {
      const saved = await setEscapeShortcut(nextEnabled, nextShortcut);
      setEscapeEnabled(saved.enabled);
      setEscapeShortcutState(saved.shortcut);
    } catch {
      setShortcutHint(t("settings.developer.saveShortcutFailed"));
    }
  };

  useEffect(() => {
    if (!recordingShortcut) {
      setHostRecordingFlag(false);
      return;
    }
    setHostRecordingFlag(true);
    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape" && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
        setRecordingShortcut(false);
        setShortcutHint("");
        return;
      }
      if (MODIFIER_KEYS.has(e.key)) return;
      const combo = formatKeyEvent(e);
      if (!combo) {
        setShortcutHint(t("settings.developer.shortcutNeedModifier"));
        return;
      }
      setRecordingShortcut(false);
      setShortcutHint("");
      void persistEscapeShortcut(escapeEnabled, combo);
    };
    const onBlur = () => {
      setRecordingShortcut(false);
      setShortcutHint("");
    };
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("blur", onBlur);
    return () => {
      setHostRecordingFlag(false);
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("blur", onBlur);
    };
  }, [recordingShortcut, escapeEnabled]);

  useEffect(() => {
    if (!active && recordingShortcut) {
      setRecordingShortcut(false);
      setShortcutHint("");
    }
  }, [active, recordingShortcut]);

  if (!active) return null;

  const escapeSubtitle = recordingShortcut
    ? shortcutHint || t("settings.developer.shortcutRecordingHint")
    : shortcutHint || t("settings.developer.shortcutDefaultHint");

  return (
    <div className="settings-cards">
      <SettingsCard title={t("settings.developer.cardTitle")}>
        <SettingRow
          title={t("settings.developer.showReleaseTime")}
          control={
            <button
              type="button"
              role="switch"
              aria-checked={showReleaseTime}
              aria-label={t("settings.developer.showReleaseTime")}
              className={`switch${showReleaseTime ? " on" : ""}`}
              onClick={() => setVanillaReleaseTimeShown(!showReleaseTime)}
            >
              <span className="switch-thumb" />
            </button>
          }
        />
        <SettingRow
          title={t("settings.developer.showJavaArch")}
          control={
            <button
              type="button"
              role="switch"
              aria-checked={showJavaArch}
              aria-label={t("settings.developer.showJavaArch")}
              className={`switch${showJavaArch ? " on" : ""}`}
              onClick={() => setJavaArchShown(!showJavaArch)}
            >
              <span className="switch-thumb" />
            </button>
          }
        />
        <SettingRow
          title={t("settings.developer.alwaysShowTasksButton")}
          control={
            <button
              type="button"
              role="switch"
              aria-checked={alwaysShowTasksButton}
              aria-label={t("settings.developer.alwaysShowTasksButton")}
              className={`switch${alwaysShowTasksButton ? " on" : ""}`}
              onClick={() => setAlwaysShowTasksButton(!alwaysShowTasksButton)}
            >
              <span className="switch-thumb" />
            </button>
          }
        />
        <SettingRow
          title={t("settings.developer.showPluginDetails")}
          control={
            <button
              type="button"
              role="switch"
              aria-checked={showPluginDetails}
              aria-label={t("settings.developer.showPluginDetails")}
              className={`switch${showPluginDetails ? " on" : ""}`}
              onClick={() => setPluginDetailsShown(!showPluginDetails)}
            >
              <span className="switch-thumb" />
            </button>
          }
        />
        <SettingRow
          title={t("settings.developer.escapeShortcutTitle")}
          control={
            <div className="shortcut-control">
              <button
                type="button"
                className={`btn ghost shortcut-bind-btn${recordingShortcut ? " recording" : ""}`}
                data-tip={t("settings.developer.escapeShortcutTip")}
                onClick={() => {
                  setShortcutHint("");
                  setRecordingShortcut((prev) => !prev);
                }}
              >
                {recordingShortcut ? t("settings.developer.escapeShortcutRecording") : escapeShortcut}
              </button>
              <button
                type="button"
                role="switch"
                aria-checked={escapeEnabled}
                aria-label={t("settings.developer.escapeShortcutToggleAria")}
                className={`switch${escapeEnabled ? " on" : ""}`}
                onClick={() => void persistEscapeShortcut(!escapeEnabled, escapeShortcut)}
              >
                <span className="switch-thumb" />
              </button>
            </div>
          }
        >
          <span className="setting-subtitle">{escapeSubtitle}</span>
        </SettingRow>
      </SettingsCard>

      <SettingsCard title={t("settings.developer.logsCard")}>
        <SettingRow
          title={t("settings.developer.launcherLogTitle")}
          control={
            <div className="setting-control">
              <button type="button" className="btn primary" onClick={() => void readLog()}>
                {t("common.refresh")}
              </button>
              <button
                type="button"
                className="btn ghost"
                onClick={() =>
                  void openFolderCommand("config").then((result) =>
                    say("developer:logs", result.message),
                  )
                }
              >
                {t("settings.maintenance.openBtn")}
              </button>
            </div>
          }
        >
          <span className="setting-subtitle">{t("settings.developer.launcherLogHint")}</span>
        </SettingRow>
        <AppTextarea className="log-box" readOnly value={log} />
      </SettingsCard>
    </div>
  );
}
