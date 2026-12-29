import { useEffect, useState } from "react";
import { openExternalUrl } from "../api/shellBridge";
import navAccount from "../assets/icons/nav/nav-account.svg";
import editIcon from "../assets/icons/ui/edit.svg";
import jumpIcon from "../assets/icons/ui/jump.svg";
import refreshIcon from "../assets/icons/ui/refresh.svg";
import SvgIcon from "../components/SvgIcon";
import { useI18n } from "../i18n";
import { useNavigation } from "../shell/navigation";
import { useToast } from "../shell/toast";
import { isMcugAdminRole, useMcugAccount } from "../state/mcugAccount";
import "./McugProfilePage.css";

function initialChar(name: string): string {
  return (name.trim() || "M").slice(0, 1).toUpperCase();
}

/** 独立的 MCUG 社团账号个人主页（从左下角头像弹出菜单的「查看个人主页」进入）。 */
export default function McugProfilePage() {
  const { t } = useI18n();
  const { notify } = useToast();
  const { openMcugAccountSettings, openDiscoverFriends } = useNavigation();
  const { user, activeGame, friends, openAccountModal, refreshAccount, refreshFriends } =
    useMcugAccount();

  const [avatarBroken, setAvatarBroken] = useState(false);
  const [refreshing, setRefreshing] = useState(false);

  useEffect(() => {
    setAvatarBroken(false);
  }, [user?.avatarUrl]);

  const handleRefresh = async () => {
    if (refreshing) return;
    setRefreshing(true);
    try {
      const updated = await refreshAccount(false);
      if (updated) {
        await refreshFriends(true);
        notify(t("mcugAuth.profileRefreshed"));
      }
    } finally {
      setRefreshing(false);
    }
  };

  if (!user) {
    return (
      <div className="mcug-profile-page">
        <div className="mcug-profile-empty card">
          <div className="mcug-profile-empty-icon" aria-hidden="true">
            <SvgIcon src={navAccount} />
          </div>
          <h2 className="h2">{t("mcugAuth.profileLoggedOutTitle")}</h2>
          <p className="muted">{t("mcugAuth.loginDesc")}</p>
          <button type="button" className="btn primary" onClick={openAccountModal}>
            {t("mcugAuth.browserLoginBtn")}
          </button>
        </div>
      </div>
    );
  }

  const onlineFriends = friends.friends.filter((f) => {
    const p = f.user.presence;
    if (!p) return false;
    const s = p.status.toUpperCase();
    return p.isOnline || s === "ONLINE" || s === "PLAYING";
  });

  const showAvatar = Boolean(user.avatarUrl && !avatarBroken);
  const roleText = isMcugAdminRole(user.role)
    ? t("mcugAuth.roleAdmin")
    : t("mcugAuth.roleMember");

  return (
    <div className="mcug-profile-page">
      <div className="mcug-profile-inner">
        {/* 头部个人资料主卡 */}
        <section className="card mcug-prof-hero">
          <div className="mcug-prof-avatar-box">
            <div className="mcug-prof-avatar-frame">
              {showAvatar ? (
                <img
                  src={user.avatarUrl}
                  alt={user.nickname}
                  draggable={false}
                  onError={() => setAvatarBroken(true)}
                />
              ) : (
                <span className="mcug-prof-avatar-initial">{initialChar(user.nickname)}</span>
              )}
            </div>
            <span
              className={`mcug-prof-dot${activeGame ? " is-playing" : ""}`}
              aria-hidden="true"
            />
          </div>

          <div className="mcug-prof-identity">
            <div className="mcug-prof-name-row">
              <h1 className="mcug-prof-name">{user.nickname}</h1>
              <span className="mcug-role-pill">{roleText}</span>
            </div>
            <p className="mcug-prof-presence">
              <span
                className={`mcug-presence-dot${activeGame ? " is-playing" : ""}`}
                aria-hidden="true"
              />
              <span>
                {activeGame
                  ? t("mcugAuth.statusPlaying", {
                      target:
                        [activeGame.serverName, activeGame.gameVersion]
                          .filter((s) => s.length > 0)
                          .join(" · ") || "Minecraft",
                    })
                  : t("mcugAuth.statusOnline")}
              </span>
            </p>
            {user.bio ? (
              <p className="mcug-prof-bio">{user.bio}</p>
            ) : (
              <p className="muted">{t("mcugAuth.profileNoBio")}</p>
            )}
          </div>

          <div className="mcug-prof-actions">
            <button
              type="button"
              className="btn primary"
              onClick={openMcugAccountSettings}
            >
              <SvgIcon src={editIcon} className="mcug-prof-btn-icon" />
              {t("mcugAuth.editInSettingsBtn")}
            </button>
            <button
              type="button"
              className={`btn${refreshing ? " is-spinning" : ""}`}
              disabled={refreshing}
              onClick={() => void handleRefresh()}
            >
              <SvgIcon src={refreshIcon} className="mcug-prof-btn-icon" />
              {t("mcugAuth.refreshProfile")}
            </button>
            <button
              type="button"
              className="btn ghost"
              onClick={() => void openExternalUrl("https://www.mcug.cn/user")}
            >
              {t("mcugAuth.openPortal")}
              <SvgIcon src={jumpIcon} className="mcug-prof-btn-icon" />
            </button>
          </div>
        </section>

        {/* 基本信息网格 */}
        <section className="card mcug-prof-details">
          <h2 className="h2">{t("mcugAuth.profileInfoHeading")}</h2>
          <div className="mcug-prof-grid">
            <div className="mcug-prof-item">
              <span className="mcug-prof-label">{t("mcugAuth.emailLabel")}</span>
              <span className="mcug-prof-value">{user.email || "—"}</span>
            </div>
            <div className="mcug-prof-item">
              <span className="mcug-prof-label">{t("mcugAuth.mcUsernameLabel")}</span>
              <span className="mcug-prof-value">{user.mcUsername || t("mcugAuth.notSet")}</span>
            </div>
            <div className="mcug-prof-item">
              <span className="mcug-prof-label">{t("mcugAuth.qqNumberLabel")}</span>
              <span className="mcug-prof-value">{user.qqNumber || t("mcugAuth.notSet")}</span>
            </div>
            <div className="mcug-prof-item">
              <span className="mcug-prof-label">{t("mcugAuth.roleLabel")}</span>
              <span className="mcug-prof-value">{roleText}</span>
            </div>
          </div>
        </section>

        {/* 好友概览卡片 */}
        <section className="card mcug-prof-friends">
          <div className="row" style={{ gap: 8 }}>
            <h2 className="h2">{t("discover.sections.friends")}</h2>
            <span className="fr-online-pill">
              {t("discover.friends.onlineSummary", {
                online: onlineFriends.length,
                total: friends.friends.length,
              })}
            </span>
            <span className="spacer" />
            <button type="button" className="btn link" onClick={openDiscoverFriends}>
              {t("mcugAuth.manageFriendsBtn")}
            </button>
          </div>

          {friends.friends.length === 0 ? (
            <p className="muted">{t("discover.friends.emptyFriends")}</p>
          ) : (
            <div className="mcug-prof-friend-chips">
              {(onlineFriends.length > 0 ? onlineFriends : friends.friends)
                .slice(0, 8)
                .map((entry) => {
                  const p = entry.user.presence;
                  const playing = p?.status.toUpperCase() === "PLAYING" && p.isOnline;
                  const online = Boolean(p?.isOnline || p?.status.toUpperCase() === "ONLINE");
                  return (
                    <button
                      key={entry.friendshipId}
                      type="button"
                      className="mcug-prof-friend-chip"
                      onClick={openDiscoverFriends}
                    >
                      <span className="mcug-prof-chip-avatar">
                        {entry.user.avatarUrl ? (
                          <img src={entry.user.avatarUrl} alt={entry.user.nickname} draggable={false} />
                        ) : (
                          <span>{initialChar(entry.user.nickname)}</span>
                        )}
                        <span
                          className={`mcug-prof-chip-dot${
                            playing ? " is-playing" : online ? " is-online" : ""
                          }`}
                        />
                      </span>
                      <span className="mcug-prof-chip-name">{entry.user.nickname}</span>
                    </button>
                  );
                })}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
