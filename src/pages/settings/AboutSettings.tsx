import { useI18n } from "../../i18n";
import SettingsCard from "./SettingsCard";
import { useSettingsData } from "./SettingsData";

interface AboutSettingsProps {
  active: boolean;
}

/** 关于与许可。 */
export default function AboutSettings({ active }: AboutSettingsProps) {
  const { t } = useI18n();
  const { overview } = useSettingsData();
  if (!active) return null;

  return (
    <SettingsCard title={t("settings.about.cardTitle")}>
      <span className="about-version">MCUG Launcher {overview.appVersion}</span>
      <p className="muted">{t("settings.about.repoText")}</p>
      <p className="muted">{t("settings.about.licenseText")}</p>
    </SettingsCard>
  );
}
