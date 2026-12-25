import { useMemo, useState } from "react";
import SplitPage from "../components/SplitPage";
import { useI18n } from "../i18n";
import { useLauncher } from "../state/launcher";
import type { NavGroup } from "../components/SectionNav";
import AboutSettings from "./settings/AboutSettings";
import AppearanceSettings from "./settings/AppearanceSettings";
import CommunityManagementSettings from "./settings/CommunityManagementSettings";
import CommunitySettings from "./settings/CommunitySettings";
import DeveloperSettings from "./settings/DeveloperSettings";
import DownloadSettings from "./settings/DownloadSettings";
import ExtensionsSettings from "./settings/ExtensionsSettings";
import LaunchSettings from "./settings/LaunchSettings";
import MaintenanceSettings from "./settings/MaintenanceSettings";
import { SettingsDataProvider } from "./settings/SettingsData";
import navAbout from "../assets/icons/nav/nav-about.svg";
import navAnnouncement from "../assets/icons/nav/nav-announcement.svg";
import navAppearance from "../assets/icons/nav/nav-appearance.svg";
import navCommunity from "../assets/icons/nav/nav-community.svg";
import navDeveloper from "../assets/icons/nav/nav-developer.svg";
import navDownload from "../assets/icons/nav/nav-download.svg";
import navExtensions from "../assets/icons/nav/nav-extensions.svg";
import navLaunch from "../assets/icons/nav/nav-launch.svg";
import navRecovery from "../assets/icons/nav/nav-recovery.svg";
import "./SettingsPage.css";

type SectionKey =
  | "launch"
  | "download"
  | "extensions"
  | "community"
  | "communityManage"
  | "appearance"
  | "maintenance"
  | "developer"
  | "about";

/**
 * 设置页只负责左侧导航与分区切换。
 *
 * 每个分区的状态、请求和界面都在 `./settings/*Settings.tsx` 内；
 * 七个分区常驻挂载、用 active 控制显隐，切换分区时未保存的输入不会丢。
 */
export default function SettingsPage() {
  const { overview, settings, accounts, resourceVersions, refreshSettingsResources } = useLauncher();
  const { t } = useI18n();
  const [section, setSection] = useState<SectionKey>("launch");

  const navGroups = useMemo<NavGroup[]>(
    () => [
      {
        title: t("settings.navGroups.preferences"),
        items: [
          { key: "appearance", label: t("settings.sections.appearance"), icon: navAppearance },
          { key: "launch", label: t("settings.sections.launch"), icon: navLaunch },
          { key: "download", label: t("settings.sections.download"), icon: navDownload },
          { key: "extensions", label: t("settings.sections.extensions"), icon: navExtensions },
        ],
      },
      {
        title: t("settings.navGroups.community"),
        items: [
          { key: "community", label: t("settings.sections.community"), icon: navCommunity },
          { key: "communityManage", label: t("settings.sections.communityManage"), icon: navAnnouncement },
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
    [t],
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
        onSelect={(key) => setSection(key as SectionKey)}
        contentClassName="settings-scroll"
      >
        {(shown) => (
          <>
            <LaunchSettings active={shown === "launch"} />
            <DownloadSettings active={shown === "download"} />
            <ExtensionsSettings active={shown === "extensions"} />
            <CommunitySettings active={shown === "community"} />
            <CommunityManagementSettings active={shown === "communityManage"} />
            <AppearanceSettings active={shown === "appearance"} />
            <MaintenanceSettings active={shown === "maintenance"} />
            <DeveloperSettings active={shown === "developer"} />
            <AboutSettings active={shown === "about"} />
          </>
        )}
      </SplitPage>
    </SettingsDataProvider>
  );
}
