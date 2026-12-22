import { useI18n } from "../../i18n";
import { setPreferReleaseDownload, usePreferReleaseDownload } from "../../shell/downloadPrefs";
import SettingRow from "./SettingRow";
import SettingsCard from "./SettingsCard";

interface DownloadSettingsProps {
  active: boolean;
}

/** 下载设置：控制模组一键添加到实例与快速下载的默认版本通道策略。 */
export default function DownloadSettings({ active }: DownloadSettingsProps) {
  const { t } = useI18n();
  const preferRelease = usePreferReleaseDownload();

  if (!active) return null;

  return (
    <div className="settings-cards">
      <SettingsCard title={t("settings.download.cardTitle")}>
        <SettingRow
          title={t("settings.download.preferRelease")}
          control={
            <button
              type="button"
              role="switch"
              aria-checked={preferRelease}
              aria-label={t("settings.download.preferRelease")}
              className={`switch${preferRelease ? " on" : ""}`}
              onClick={() => setPreferReleaseDownload(!preferRelease)}
            >
              <span className="switch-thumb" />
            </button>
          }
        >
          <span className="setting-subtitle">
            {t("settings.download.preferReleaseHint")}
          </span>
        </SettingRow>
      </SettingsCard>
    </div>
  );
}
