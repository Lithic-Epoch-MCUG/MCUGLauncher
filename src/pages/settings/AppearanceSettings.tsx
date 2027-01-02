import { resetWindow as resetWindowCommand } from "../../api/commands/settings";
import { useI18n } from "../../i18n";
import { setAvatarHatMode, useAvatarHatMode } from "../../shell/avatarHatPreference";
import { setGuideMode, useGuideMode } from "../../shell/guideModePreference";
import { useToast } from "../../shell/toast";
import {
  setWindowControlsStyle,
  useWindowControlsStyle,
} from "../../shell/windowControlsPreference";
import SettingRow from "./SettingRow";
import SettingsCard from "./SettingsCard";

interface AppearanceSettingsProps {
  active: boolean;
}

/** 外观：窗口按钮样式、头像帽子层、引导模式与窗口尺寸。 */
export default function AppearanceSettings({ active }: AppearanceSettingsProps) {
  const { t } = useI18n();
  const { notify } = useToast();
  const guideMode = useGuideMode();
  const windowControlsStyle = useWindowControlsStyle();
  const avatarHatMode = useAvatarHatMode();

  if (!active) return null;

  return (
    <div className="settings-cards">
      <SettingsCard title={t("settings.appearance.appearanceCard")}>
        <SettingRow
          title={t("settings.appearance.windowControlsStyle")}
          control={
            <div
              className="segmented"
              role="radiogroup"
              aria-label={t("settings.appearance.windowControlsStyle")}
            >
              {(
                [
                  ["win", t("settings.appearance.windowControlsWin")],
                  ["mac", t("settings.appearance.windowControlsMac")],
                ] as const
              ).map(([value, label]) => (
                <button
                  key={value}
                  type="button"
                  role="radio"
                  aria-checked={windowControlsStyle === value}
                  className={`segmented-option${windowControlsStyle === value ? " is-selected" : ""}`}
                  onClick={() => setWindowControlsStyle(value)}
                >
                  {label}
                </button>
              ))}
            </div>
          }
        >
          <span className="setting-subtitle">{t("settings.appearance.windowControlsStyleHint")}</span>
        </SettingRow>

        <SettingRow
          title={t("settings.appearance.avatarHatMode")}
          control={
            <div
              className="segmented"
              role="radiogroup"
              aria-label={t("settings.appearance.avatarHatMode")}
            >
              {(
                [
                  ["flat", t("settings.appearance.avatarHatFlat")],
                  ["expanded", t("settings.appearance.avatarHatExpanded")],
                ] as const
              ).map(([value, label]) => (
                <button
                  key={value}
                  type="button"
                  role="radio"
                  aria-checked={avatarHatMode === value}
                  className={`segmented-option${avatarHatMode === value ? " is-selected" : ""}`}
                  onClick={() => setAvatarHatMode(value)}
                >
                  {label}
                </button>
              ))}
            </div>
          }
        >
          <span className="setting-subtitle">{t("settings.appearance.avatarHatModeHint")}</span>
        </SettingRow>

        <SettingRow
          title={t("settings.appearance.guideMode")}
          control={
            <button
              type="button"
              role="switch"
              aria-checked={guideMode}
              aria-label={t("settings.appearance.guideMode")}
              className={`switch${guideMode ? " on" : ""}`}
              onClick={() => setGuideMode(!guideMode)}
            >
              <span className="switch-thumb" />
            </button>
          }
        >
          <span className="setting-subtitle">{t("settings.appearance.guideModeHint")}</span>
        </SettingRow>

        <SettingRow
          title={t("settings.appearance.resetWindow")}
          control={
            <button
              type="button"
              className="btn ghost"
              onClick={() =>
                void resetWindowCommand()
                  .then((result) => notify(result.message))
                  .catch((error) =>
                    notify(error instanceof Error ? error.message : t("settings.appearance.resetWindowFailed")),
                  )
              }
            >
              {t("settings.appearance.resetWindowBtn")}
            </button>
          }
        >
          <span className="setting-subtitle">{t("settings.appearance.resetWindowHint")}</span>
        </SettingRow>
      </SettingsCard>
    </div>
  );
}
