import { useState } from "react";
import { saveRecommendations } from "../../api/commands/community";
import { verifyKey } from "../../api/commands/settings";
import Markdown from "../../components/Markdown";
import { AppInput } from "../../components/AppInput";
import Modal from "../../components/Modal";
import { useI18n } from "../../i18n";
import { useToast } from "../../shell/toast";
import { useLauncher } from "../../state/launcher";
import type { AnnouncementInfo } from "../../types/launcher";
import SettingHint from "./SettingHint";
import SettingRow from "./SettingRow";
import SettingsCard from "./SettingsCard";

interface CommunityManagementSettingsProps {
  active: boolean;
}

/** 社区管理分区：公告来自后端事件，推荐维护通过命令提交。 */
export default function CommunityManagementSettings({ active }: CommunityManagementSettingsProps) {
  const { t } = useI18n();
  const { settings, community, refreshCommunity } = useLauncher();
  const { notify } = useToast();
  const [adminKey, setAdminKey] = useState("");
  const [verified, setVerified] = useState(false);
  const [announcement, setAnnouncement] = useState<AnnouncementInfo | null>(null);

  if (!active) return null;
  if (!settings || !community) {
    return <div className="empty">{t("discover.loading")}</div>;
  }

  const canManage = verified || settings.hasAdminKey;

  const verifyAdmin = async () => {
    if (adminKey.trim().length === 0) {
      notify(t("settings.communityManage.enterAdminKey"));
      return;
    }
    notify(t("settings.community.verifying"));
    const result = await verifyKey("admin", adminKey.trim());
    notify(result.message);
    if (!result.ok) return;
    setAdminKey("");
    setVerified(true);
  };

  const removeRecommendation = async (index: number) => {
    if (!canManage || index < 0 || index >= community.recommendations.length) return;
    notify(t("settings.communityManage.savingRecommendations"));
    const remaining = community.recommendations.filter((_, position) => position !== index);
    const result = await saveRecommendations(remaining);
    await refreshCommunity();
    notify(result.message);
  };

  return (
    <div className="settings-cards">
      <SettingsCard
        title={
          <>
            {t("settings.communityManage.adminCard")}
            <SettingHint tip={t("settings.communityManage.adminTip")} />
          </>
        }
      >
        <SettingRow
          title={t("settings.community.adminKey")}
          control={
            <div className="setting-control">
              <AppInput
                className="setting-control-input"
                type="password"
                placeholder={t("settings.community.adminKeyPlaceholder")}
                value={adminKey}
                onChange={(event) => setAdminKey(event.target.value)}
              />
              <button type="button" className="btn ghost" onClick={() => void verifyAdmin()}>
                {t("settings.community.verifyBtn")}
              </button>
            </div>
          }
        >
          <span className="setting-subtitle">
            {canManage
              ? t("settings.communityManage.adminSet")
              : t("settings.communityManage.adminUnset")}
          </span>
        </SettingRow>
      </SettingsCard>

      <SettingsCard title={t("settings.communityManage.announcementsCard")}>
        {community.announcements.length === 0 ? (
          <p className="muted">{t("settings.communityManage.noAnnouncements")}</p>
        ) : (
          community.announcements.slice(0, 10).map((item) => (
            <div className="community-item" key={item.id}>
              <span className="community-title">
                {item.tag.length > 0 ? `[${item.tag}] ${item.title}` : item.title}
              </span>
              <span className="muted">{item.body}</span>
              <span className="muted">
                {[
                  item.author,
                  item.publishedAt?.slice(0, 10) ?? "",
                  item.imageUrl.length > 0 ? t("discover.announcements.hasImage") : "",
                ]
                  .filter((value) => value.length > 0)
                  .join(" · ")}
              </span>
              {item.markdown.length > 0 ? (
                <button
                  type="button"
                  className="btn link"
                  style={{ alignSelf: "flex-start" }}
                  onClick={() => setAnnouncement(item)}
                >
                  {t("settings.communityManage.viewFullAnnouncement")}
                </button>
              ) : null}
            </div>
          ))
        )}
      </SettingsCard>

      <SettingsCard
        title={
          <>
            {t("settings.communityManage.manageRecommendationsCard")}
            <SettingHint tip={t("settings.communityManage.manageRecommendationsTip")} />
          </>
        }
      >
        {community.recommendations.length === 0 ? (
          <p className="muted">{t("settings.communityManage.noRecommendations")}</p>
        ) : (
          community.recommendations.map((item, index) => (
            <div className="community-row" key={item.id}>
              <div className="stack" style={{ gap: 2 }}>
                <span className="community-title">{item.name}</span>
                <span className="muted">
                  {item.type} · {item.author}
                </span>
              </div>
              <button
                type="button"
                className="btn ghost"
                disabled={!canManage}
                onClick={() => void removeRecommendation(index)}
              >
                {t("common.delete")}
              </button>
            </div>
          ))
        )}
      </SettingsCard>

      {announcement ? (
        <Modal
          title={announcement.title}
          width={640}
          onClose={() => setAnnouncement(null)}
          footer={(close) => (
            <button type="button" className="btn primary" onClick={() => close()}>
              {t("common.close")}
            </button>
          )}
        >
          <p className="muted">
            {[announcement.tag, announcement.author, announcement.publishedAt?.slice(0, 10) ?? ""]
              .filter((value) => value.length > 0)
              .join(" · ")}
          </p>
          {announcement.imageUrl.length > 0 ? (
            <img className="announcement-image" src={announcement.imageUrl} alt="" />
          ) : null}
          <Markdown text={announcement.markdown.length > 0 ? announcement.markdown : announcement.body} />
        </Modal>
      ) : null}
    </div>
  );
}
