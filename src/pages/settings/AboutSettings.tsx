import type { ReactNode } from "react";
import { openExternalUrl } from "../../api/shellBridge";
import appLogoMark from "../../assets/icons/app-logo-mark.svg";
import antigravityIcon from "../../assets/icons/about/antigravity.svg";
import bangbang93Icon from "../../assets/icons/about/bangbang93.jpg";
import deepseekIcon from "../../assets/icons/about/deepseek.png";
import launcherDevIcon from "../../assets/icons/about/launcher-dev.png";
import mcmodIcon from "../../assets/icons/about/mcmod.png";
import mcugOrgIcon from "../../assets/icons/about/mcug-org.jpg";
import mcwikiIcon from "../../assets/icons/about/mcwiki.png";
import modrinthIcon from "../../assets/icons/about/modrinth.jpg";
import openaiIcon from "../../assets/icons/about/openai.png";
import skinview3dIcon from "../../assets/icons/about/skinview3d.png";
import tauriIcon from "../../assets/icons/about/tauri.png";
import fabricIcon from "../../assets/icons/loaders/fabric.svg";
import forgeIcon from "../../assets/icons/loaders/forge.svg";
import neoforgeIcon from "../../assets/icons/loaders/neoforge.svg";
import quiltIcon from "../../assets/icons/loaders/quilt.svg";
import SvgIcon from "../../components/SvgIcon";
import { useI18n } from "../../i18n";
import SettingsCard from "./SettingsCard";
import { useSettingsData } from "./SettingsData";

interface AboutSettingsProps {
  active: boolean;
}

interface CreditAction {
  label: string;
  url?: string;
  onClick?: () => void;
}

interface CreditRowProps {
  avatar: ReactNode;
  avatarLightBg?: boolean;
  name: string;
  nameClassName?: string;
  badge?: string;
  desc: string;
  actions?: CreditAction[];
}

function CreditRow({
  avatar,
  avatarLightBg,
  name,
  nameClassName,
  badge,
  desc,
  actions,
}: CreditRowProps) {
  return (
    <div className="about-row">
      <div className={`about-avatar${avatarLightBg ? " is-light-bg" : ""}`} aria-hidden="true">
        {avatar}
      </div>
      <div className="about-row-copy">
        <div className="about-row-head">
          <span className={`about-row-name${nameClassName ? ` ${nameClassName}` : ""}`}>
            {name}
          </span>
          {badge ? <span className="about-badge">{badge}</span> : null}
        </div>
        <span className="about-row-desc">{desc}</span>
      </div>
      {actions && actions.length > 0 ? (
        <div className="about-row-actions">
          {actions.map((action) => (
            <button
              key={action.label}
              type="button"
              className="btn ghost about-action-btn"
              onClick={() => {
                if (action.onClick) {
                  action.onClick();
                } else if (action.url) {
                  void openExternalUrl(action.url);
                }
              }}
            >
              {action.label}
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}

/** 关于与许可：参照 PCL2 的「图标 + 名称 + 简介 + 快捷按钮」卡片排布。 */
export default function AboutSettings({ active }: AboutSettingsProps) {
  const { t } = useI18n();
  const { overview } = useSettingsData();
  if (!active) return null;

  const kernelProtocol = "mcugl.kernel/v1";

  return (
    <div className="settings-cards about-page">
      <SettingsCard title={t("settings.about.aboutCard")}>
        <CreditRow
          avatar={<img src={appLogoMark} alt="" className="about-avatar-img" draggable={false} />}
          avatarLightBg
          name="MCUG Launcher"
          badge="GPL-3.0"
          desc={t("settings.about.versionMeta", {
            version: overview.appVersion,
            protocol: kernelProtocol,
          })}
          actions={[
            {
              label: t("settings.about.githubRepo"),
              url: "https://github.com/Lithic-Epoch-MCUG/MCUGLauncher",
            },
          ]}
        />

        <CreditRow
          avatar={<img src={launcherDevIcon} alt="" className="about-avatar-img" draggable={false} />}
          avatarLightBg
          name={t("settings.about.teamName")}
          desc={t("settings.about.teamDesc")}
          actions={[
            {
              label: t("settings.about.teamPage"),
              url: "https://github.com/orgs/Lithic-Epoch-MCUG/teams/launcher-dev",
            },
          ]}
        />

        <CreditRow
          avatar={<img src={mcugOrgIcon} alt="" className="about-avatar-photo" draggable={false} />}
          name={t("settings.about.communityName")}
          desc={t("settings.about.communityDesc")}
          actions={[
            { label: t("settings.about.communitySite"), url: "https://www.mcug.cn/" },
          ]}
        />
      </SettingsCard>

      <SettingsCard title={t("settings.about.thanksCard")}>
        <CreditRow
          avatar={
            <img
              src={antigravityIcon}
              alt=""
              className="about-avatar-img is-compact"
              draggable={false}
            />
          }
          avatarLightBg
          name={t("settings.about.thanks.antigravityName")}
          desc={t("settings.about.thanks.antigravityDesc")}
          actions={[
            {
              label: t("settings.about.thanks.antigravityBtn"),
              url: "https://antigravity.google/",
            },
          ]}
        />

        <CreditRow
          avatar={<img src={openaiIcon} alt="" className="about-avatar-img" draggable={false} />}
          avatarLightBg
          name={t("settings.about.thanks.codexName")}
          desc={t("settings.about.thanks.codexDesc")}
          actions={[
            {
              label: t("settings.about.thanks.codexBtn"),
              url: "https://openai.com/codex/",
            },
          ]}
        />

        <CreditRow
          avatar={<img src={deepseekIcon} alt="" className="about-avatar-img" draggable={false} />}
          avatarLightBg
          name={t("settings.about.thanks.deepseekName")}
          desc={t("settings.about.thanks.deepseekDesc")}
          actions={[
            {
              label: t("settings.about.thanks.deepseekBtn"),
              url: "https://www.deepseek.com/",
            },
          ]}
        />

        <CreditRow
          avatar={<img src={modrinthIcon} alt="" className="about-avatar-photo" draggable={false} />}
          name={t("settings.about.thanks.modrinthName")}
          desc={t("settings.about.thanks.modrinthDesc")}
          actions={[
            { label: t("settings.about.thanks.modrinthBtn"), url: "https://modrinth.com/" },
          ]}
        />

        <CreditRow
          avatar={<img src={bangbang93Icon} alt="" className="about-avatar-photo" draggable={false} />}
          name={t("settings.about.thanks.bmclapiName")}
          desc={t("settings.about.thanks.bmclapiDesc")}
          actions={[
            {
              label: t("settings.about.thanks.bmclapiBtn"),
              url: "https://bmclapidoc.bangbang93.com/",
            },
          ]}
        />

        <CreditRow
          avatar={<img src={mcmodIcon} alt="" className="about-avatar-photo" draggable={false} />}
          name={t("settings.about.thanks.mcmodName")}
          desc={t("settings.about.thanks.mcmodDesc")}
          actions={[
            { label: t("settings.about.thanks.mcmodBtn"), url: "https://www.mcmod.cn/" },
          ]}
        />

        <CreditRow
          avatar={<img src={mcwikiIcon} alt="" className="about-avatar-img" draggable={false} />}
          name={t("settings.about.thanks.mcwikiName")}
          desc={t("settings.about.thanks.mcwikiDesc")}
          actions={[
            { label: t("settings.about.thanks.mcwikiBtn"), url: "https://zh.minecraft.wiki/" },
          ]}
        />

        <CreditRow
          avatar={
            <span className="about-loader-grid">
              <span style={{ color: "#8b7b6b" }}>
                <SvgIcon src={fabricIcon} />
              </span>
              <span style={{ color: "#d97c46" }}>
                <SvgIcon src={neoforgeIcon} />
              </span>
              <span style={{ color: "#586299" }}>
                <SvgIcon src={forgeIcon} />
              </span>
              <span style={{ color: "#8b5fbf" }}>
                <SvgIcon src={quiltIcon} />
              </span>
            </span>
          }
          name={t("settings.about.thanks.loadersName")}
          desc={t("settings.about.thanks.loadersDesc")}
        />

        <CreditRow
          avatar={<img src={tauriIcon} alt="" className="about-avatar-photo" draggable={false} />}
          name={t("settings.about.thanks.stackName")}
          desc={t("settings.about.thanks.stackDesc")}
          actions={[{ label: t("settings.about.thanks.stackBtn"), url: "https://tauri.app/" }]}
        />

        <CreditRow
          avatar={<img src={skinview3dIcon} alt="" className="about-avatar-img" draggable={false} />}
          avatarLightBg
          name={t("settings.about.thanks.skinviewName")}
          desc={t("settings.about.thanks.skinviewDesc")}
          actions={[
            {
              label: t("settings.about.thanks.skinviewBtn"),
              url: "https://github.com/bs-community/skinview3d",
            },
          ]}
        />

        <CreditRow
          avatar={
            <span className="about-emblem is-misans">
              <span>A</span>
              <span className="is-accent">a</span>
            </span>
          }
          avatarLightBg
          name={t("settings.about.thanks.misansName")}
          nameClassName="is-font-misans"
          desc={t("settings.about.thanks.misansDesc")}
          actions={[
            {
              label: t("settings.about.thanks.misansBtn"),
              url: "https://hyperos.mi.com/font/zh/",
            },
          ]}
        />

        <CreditRow
          avatar={<span className="about-emblem is-maple">Aa</span>}
          name={t("settings.about.thanks.mapleName")}
          nameClassName="is-font-maple"
          desc={t("settings.about.thanks.mapleDesc")}
          actions={[
            {
              label: t("settings.about.thanks.mapleBtn"),
              url: "https://github.com/subframe7536/maple-font",
            },
          ]}
        />

        <CreditRow
          avatar={<span className="about-emblem is-font">M7</span>}
          name={t("settings.about.thanks.m7Name")}
          nameClassName="is-font-m7"
          desc={t("settings.about.thanks.m7Desc")}
        />

        <CreditRow
          avatar={
            <span className="about-emblem is-oss">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <path d="m18 16 4-4-4-4" />
                <path d="m6 8-4 4 4 4" />
                <path d="m14.5 4-5 16" />
              </svg>
            </span>
          }
          name={t("settings.about.thanks.ossName")}
          desc={t("settings.about.thanks.ossDesc")}
        />
      </SettingsCard>

      <SettingsCard title={t("settings.about.licenseCard")}>
        <div className="about-legal-block">
          <div className="about-legal-head">
            <span className="about-row-name">{t("settings.about.licenseTitle")}</span>
            <button
              type="button"
              className="btn ghost about-action-btn"
              onClick={() =>
                void openExternalUrl(
                  "https://github.com/Lithic-Epoch-MCUG/MCUGLauncher/blob/main/LICENSE",
                )
              }
            >
              {t("settings.about.viewLicense")}
            </button>
          </div>
          <p className="about-legal-meta">{t("settings.about.licenseCopyright")}</p>
          <p className="about-legal-text">{t("settings.about.licenseBody")}</p>
        </div>

        <div className="about-legal-block">
          <div className="about-legal-head">
            <span className="about-row-name">{t("settings.about.disclaimerTitle")}</span>
            <div className="about-row-actions">
              <button
                type="button"
                className="btn ghost about-action-btn"
                onClick={() => void openExternalUrl("https://www.minecraft.net/en-us/eula")}
              >
                {t("settings.about.eulaBtn")}
              </button>
              <button
                type="button"
                className="btn ghost about-action-btn"
                onClick={() =>
                  void openExternalUrl("https://www.minecraft.net/en-us/usage-guidelines")
                }
              >
                {t("settings.about.usageBtn")}
              </button>
            </div>
          </div>
          <p className="about-legal-text">{t("settings.about.disclaimerBody")}</p>
          <p className="about-legal-en">{t("settings.about.disclaimerEn")}</p>
        </div>
      </SettingsCard>
    </div>
  );
}
