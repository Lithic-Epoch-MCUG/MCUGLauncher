import { useEffect, useMemo, useState } from "react";
import SplitPage from "../components/SplitPage";
import { useI18n } from "../i18n";
import { useLauncher } from "../state/launcher";
import { useMcugAccount } from "../state/mcugAccount";
import type { NavGroup } from "../components/SectionNav";
import AboutSettings from "./settings/AboutSettings";
import AppearanceSettings from "./settings/AppearanceSettings";
import CommunityManagementSettings from "./settings/CommunityManagementSettings";
import DeveloperSettings from "./settings/DeveloperSettings";
import DownloadSettings from "./settings/DownloadSettings";
import ExtensionsSettings from "./settings/ExtensionsSettings";
import JavaSettings from "./settings/JavaSettings";
import LanguageSettings from "./settings/LanguageSettings";
import LaunchSettings from "./settings/LaunchSettings";
import MaintenanceSettings from "./settings/MaintenanceSettings";
import McugAccountSettings from "./settings/McugAccountSettings";
import ThemeSettings from "./settings/ThemeSettings";
import { SettingsDataProvider } from "./settings/SettingsData";
import navAbout from "../assets/icons/nav/nav-about.svg";
import navAccount from "../assets/icons/nav/nav-account.svg";
import navAnnouncement from "../assets/icons/nav/nav-announcement.svg";
import navAppearance from "../assets/icons/nav/nav-appearance.svg";
import navDeveloper from "../assets/icons/nav/nav-developer.svg";
import navDownload from "../assets/icons/nav/nav-download.svg";
import navExtensions from "../assets/icons/nav/nav-extensions.svg";
import navJava from "../assets/icons/nav/nav-java.svg";
import navLanguage from "../assets/icons/nav/nav-language.svg";
import navLaunch from "../assets/icons/nav/nav-launch.svg";
import navRecovery from "../assets/icons/nav/nav-recovery.svg";
import navTheme from "../assets/icons/nav/nav-theme.svg";
import "./SettingsPage.css";

export type SettingsSectionKey =
  | "theme"
  | "appearance"
  | "language"
  | "mcugAccount"
  | "launch"
  | "java"
  | "download"
  | "extensions"
  | "communityManage"
  | "maintenance"
  | "developer"
  | "about";

/**
 * 设置页只负责左侧导航与分区切换。
 *
 * 每个分区的状态、请求和界面都在 `./settings/*Settings.tsx` 内；
 * 各分区常驻挂载、用 active 控制显隐，切换分区时未保存的输入不会丢。
 */
export default function SettingsPage({
  initialSection,
  onInitialSectionConsumed,
}: {
  initialSection?: SettingsSectionKey;
  onInitialSectionConsumed?: () => void;
}) {
  const { overview, settings, accounts, resourceVersions, refreshSettingsResources } = useLauncher();
  const { isAdmin } = useMcugAccount();
  const { t } = useI18n();
  const [section, setSection] = useState<SettingsSectionKey>(initialSection ?? "launch");

  useEffect(() => {
    if (!initialSection) return;
    if (initialSection === "communityManage" && !isAdmin) {
      setSection("mcugAccount");
    } else {
      setSection(initialSection);
    }
    onInitialSectionConsumed?.();
  }, [initialSection, isAdmin, onInitialSectionConsumed]);

  useEffect(() => {
    if (!isAdmin && section === "communityManage") {
      setSection("mcugAccount");
    }
  }, [isAdmin, section]);

  const navGroups = useMemo<NavGroup[]>(
    () => [
      {
        title: t("settings.navGroups.appearance"),
        items: [
          { key: "theme", label: t("settings.sections.theme"), icon: navTheme },
          { key: "appearance", label: t("settings.sections.appearance"), icon: navAppearance },
          { key: "language", label: t("settings.sections.language"), icon: navLanguage },
        ],
      },
      {
        title: t("settings.navGroups.preferences"),
        items: [
          { key: "launch", label: t("settings.sections.launch"), icon: navLaunch },
          { key: "java", label: t("settings.sections.java"), icon: navJava },
          { key: "download", label: t("settings.sections.download"), icon: navDownload },
          { key: "extensions", label: t("settings.sections.extensions"), icon: navExtensions },
        ],
      },
      {
        title: t("settings.navGroups.community"),
        items: [
          { key: "mcugAccount", label: t("settings.sections.mcugAccount"), icon: navAccount },
          ...(isAdmin
            ? [{ key: "communityManage", label: t("settings.sections.communityManage"), icon: navAnnouncement }]
            : []),
        ],
      },
      {
        title: t("settings.navGroups.system"),
        items: [
          { key: "maintenance", label: t("settings.sections.maintenance"), icon: navRecovery },
          { key: "developer", label: t("settings.sections.developer"), icon: navDeveloper },
          { key: "about", label: t("settings.sections.about"), icon: navAbout },
        ],
      },
    ],
    [isAdmin, t],
  );

  if (!overview || !settings || !accounts) {
    return (
      <div className="page">
        <div className="empty">{t("settings.loading")}</div>
      </div>
    );
  }

  return (
    <SettingsDataProvider
      value={{ overview, settings, accounts, resourceVersions, refreshSettingsResources }}
    >
      <SplitPage
        title={t("settings.title")}
        navLabel={t("settings.navLabel")}
        groups={navGroups}
        active={section}
        onSelect={(key) => setSection(key as SettingsSectionKey)}
        contentClassName="settings-scroll"
      >
        {(shown) => (
          <>
            <McugAccountSettings active={shown === "mcugAccount"} />
            <LaunchSettings active={shown === "launch"} />
            <JavaSettings active={shown === "java"} />
            <DownloadSettings active={shown === "download"} />
            <ExtensionsSettings active={shown === "extensions"} />
            {isAdmin ? (
              <CommunityManagementSettings active={shown === "communityManage"} />
            ) : null}
            <ThemeSettings active={shown === "theme"} />
            <AppearanceSettings active={shown === "appearance"} />
            <LanguageSettings active={shown === "language"} />
            <MaintenanceSettings active={shown === "maintenance"} />
            <DeveloperSettings active={shown === "developer"} />
            <AboutSettings active={shown === "about"} />
          </>
        )}
      </SplitPage>
    </SettingsDataProvider>
  );
}
