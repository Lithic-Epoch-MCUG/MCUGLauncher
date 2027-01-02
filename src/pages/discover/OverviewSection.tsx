import { openExternalUrl } from "../../api/shellBridge";
import modpackIcon from "../../assets/icons/download/modpack.svg";
import navAccount from "../../assets/icons/nav/nav-account.svg";
import navAnnouncement from "../../assets/icons/nav/nav-announcement.svg";
import navBookmarks from "../../assets/icons/nav/nav-bookmarks.svg";
import navRecommend from "../../assets/icons/nav/nav-recommend.svg";
import navServers from "../../assets/icons/nav/nav-servers.svg";
import jumpIcon from "../../assets/icons/ui/jump.svg";
import playIcon from "../../assets/icons/ui/play.svg";
import plusIcon from "../../assets/icons/ui/plus.svg";
import SvgIcon from "../../components/SvgIcon";
import { useI18n } from "../../i18n";
import { useMcugAccount } from "../../state/mcugAccount";
import type {
  AnnouncementInfo,
  InstanceInfo,
  RecommendationInfo,
  SavedServerInfo,
  ServerPingInfo,
} from "../../types/launcher";
import type { DiscoverSectionKey } from "../DiscoverPage";

interface OverviewSectionProps {
  servers: SavedServerInfo[];
  instances: InstanceInfo[];
  pings: Record<string, ServerPingInfo>;
  announcements: AnnouncementInfo[];
  recommendations: RecommendationInfo[];
  onNavigate: (section: DiscoverSectionKey) => void;
  onOpenAnnouncement: (item: AnnouncementInfo) => void;
  onLaunchServer: (server: SavedServerInfo) => void;
  onAddServer: () => void;
}

type HeroModel = {
  bannerUrl: string;
  icon: string;
  iconAccent?: boolean;
  title: string;
  badge: string;
  badgeTone: "accent" | "success" | "neutral";
  subtitle: string;
  actionIcon: string;
  actionLabel: string;
  isPlay?: boolean;
  onAction: () => void;
  featuredAnnouncementId?: string;
};

/** 发现页「概览」：根据当前重点（在线服务器 → 最新公告 → 群友推荐 → 离线服 → 欢迎态）动态展示主卡。 */
export default function OverviewSection({
  servers,
  instances,
  pings,
  announcements,
  recommendations,
  onNavigate,
  onOpenAnnouncement,
  onLaunchServer,
  onAddServer,
}: OverviewSectionProps) {
  const { t } = useI18n();
  const { user, friends, openAccountModal } = useMcugAccount();

  const onlineFriends = friends.friends.filter((f) => {
    const p = f.user.presence;
    if (!p) return false;
    const s = p.status.toUpperCase();
    return p.isOnline || s === "ONLINE" || s === "PLAYING";
  });

  const onlineServer = servers.find((server) => pings[server.address]?.online) ?? null;
  const fallbackBanner =
    announcements.find((item) => item.imageUrl.trim().length > 0)?.imageUrl ?? "";

  const hero: HeroModel = (() => {
    // 1. 优先展示当前在线的收藏服务器
    if (onlineServer) {
      const ping = pings[onlineServer.address];
      const boundInstance = onlineServer.instanceId
        ? instances.find((item) => item.id === onlineServer.instanceId) ?? null
        : null;
      const badge = boundInstance?.minecraft
        ? `${boundInstance.minecraft} · ${t("discover.overview.onlineBadge", { count: ping.players })}`
        : t("discover.overview.onlineBadge", { count: ping.players });
      return {
        bannerUrl: fallbackBanner,
        icon: navServers,
        iconAccent: true,
        title: onlineServer.name.trim() || onlineServer.address,
        badge,
        badgeTone: "success",
        subtitle: ping.motd.trim() || onlineServer.address,
        actionIcon: playIcon,
        actionLabel: t("discover.overview.launchGame"),
        isPlay: true,
        onAction: () => onLaunchServer(onlineServer),
      };
    }

    // 2. 无在线服务器时，重点展示最新社区公告
    if (announcements.length > 0) {
      const latest = announcements[0];
      const meta = [latest.author, latest.publishedAt?.slice(0, 10) ?? ""]
        .filter((v) => v.length > 0)
        .join(" · ");
      return {
        bannerUrl: latest.imageUrl || fallbackBanner,
        icon: navAnnouncement,
        iconAccent: true,
        title: latest.title,
        badge: latest.tag || t("discover.overview.latestAnnouncementBadge"),
        badgeTone: "accent",
        subtitle: latest.body || meta,
        actionIcon: jumpIcon,
        actionLabel: t("discover.overview.readAnnouncement"),
        onAction: () => onOpenAnnouncement(latest),
        featuredAnnouncementId: latest.id,
      };
    }

    // 3. 无公告时，重点展示精选推荐
    if (recommendations.length > 0) {
      const rec = recommendations[0];
      const typeLabel =
        rec.type === "material"
          ? t("discover.recommendations.typeMaterial")
          : rec.type === "shader"
            ? t("discover.recommendations.typeShader")
            : t("discover.recommendations.typeServer");
      return {
        bannerUrl: fallbackBanner,
        icon: navRecommend,
        iconAccent: true,
        title: rec.name,
        badge: typeLabel,
        badgeTone: "accent",
        subtitle: rec.description || t("discover.recommendations.byAuthor", { author: rec.author }),
        actionIcon: jumpIcon,
        actionLabel: t("discover.overview.viewRecommendation"),
        onAction: () => onNavigate("recommendations"),
      };
    }

    // 4. 仅有离线收藏服务器
    if (servers.length > 0) {
      const first = servers[0];
      return {
        bannerUrl: fallbackBanner,
        icon: navServers,
        title: first.name.trim() || first.address,
        badge: t("discover.ping.offline"),
        badgeTone: "neutral",
        subtitle: first.address,
        actionIcon: playIcon,
        actionLabel: t("discover.overview.launchGame"),
        isPlay: true,
        onAction: () => onLaunchServer(first),
      };
    }

    // 5. 全空兜底：社团概览欢迎卡
    return {
      bannerUrl: fallbackBanner,
      icon: navServers,
      iconAccent: true,
      title: t("discover.overview.welcomeTitle"),
      badge: t("discover.overview.welcomeBadge"),
      badgeTone: "accent",
      subtitle: t("discover.overview.welcomeDesc"),
      actionIcon: plusIcon,
      actionLabel: t("discover.servers.addBtn"),
      onAction: onAddServer,
    };
  })();

  // 右上「近期动态」避免和左上主卡重复展示同一条公告
  const sideAnnouncements = announcements
    .filter((item) => item.id !== hero.featuredAnnouncementId)
    .slice(0, 2);
  const sideRecommendations =
    sideAnnouncements.length < 2
      ? recommendations.slice(0, 2 - sideAnnouncements.length)
      : [];

  return (
    <section className="discover-overview">
      <div className="ov-top">
        {/* 左上动态主推卡 */}
        <article className="ov-hero">
          <div className="ov-hero-banner">
            {hero.bannerUrl ? (
              <img className="ov-hero-img" src={hero.bannerUrl} alt="" loading="lazy" />
            ) : (
              <div className="ov-hero-fallback" aria-hidden="true" />
            )}
            <div className="ov-hero-scrim" aria-hidden="true" />
          </div>

          <div className="ov-hero-body">
            <div className="ov-hero-info">
              <div className={`ov-hero-icon${hero.iconAccent ? " is-accent" : ""}`} aria-hidden="true">
                <SvgIcon src={hero.icon} className="ov-tile-glyph" />
              </div>
              <div className="ov-hero-copy">
                <div className="ov-hero-title-row">
                  <h2 className="ov-hero-title">{hero.title}</h2>
                  {hero.badge ? (
                    <span className={`ov-version-pill is-${hero.badgeTone}`}>{hero.badge}</span>
                  ) : null}
                </div>
                <p className="ov-hero-desc">{hero.subtitle}</p>
              </div>
            </div>

            <div className="ov-hero-action">
              <button
                type="button"
                className={`ov-play-tile${hero.isPlay ? " is-play" : ""}`}
                aria-label={hero.actionLabel}
                onClick={hero.onAction}
              >
                <SvgIcon src={hero.actionIcon} className="ov-play-icon" />
              </button>
              <span className="ov-play-label">{hero.actionLabel}</span>
            </div>
          </div>
        </article>

        {/* 右侧两张叠放卡片：近期动态 + 在线成员（敬请期待） */}
        <div className="ov-side">
          <article className="ov-card ov-events">
            <div className="ov-card-head">
              <h3 className="ov-card-title">{t("discover.overview.recentEvents")}</h3>
              <button
                type="button"
                className="ov-card-meta-btn"
                onClick={() => onNavigate("announcements")}
              >
                {t("discover.overview.viewAll")}
              </button>
            </div>

            <div className="ov-event-list">
              {sideAnnouncements.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className="ov-event-item"
                  onClick={() => onOpenAnnouncement(item)}
                >
                  <span className="ov-event-dot" aria-hidden="true" />
                  <span className="ov-event-copy">
                    {item.publishedAt ? (
                      <span className="ov-event-date">{item.publishedAt.slice(0, 10)}</span>
                    ) : null}
                    <span className="ov-event-title">{item.title}</span>
                    <span className="ov-event-sub">
                      {item.body || item.author}
                    </span>
                  </span>
                </button>
              ))}

              {sideRecommendations.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className="ov-event-item"
                  onClick={() => onNavigate("recommendations")}
                >
                  <span className="ov-event-dot is-secondary" aria-hidden="true" />
                  <span className="ov-event-copy">
                    <span className="ov-event-title">{item.name}</span>
                    <span className="ov-event-sub">
                      {item.description || t("discover.recommendations.byAuthor", { author: item.author })}
                    </span>
                  </span>
                </button>
              ))}

              {sideAnnouncements.length === 0 && sideRecommendations.length === 0 ? (
                <button
                  type="button"
                  className="ov-event-item"
                  onClick={() => onNavigate("announcements")}
                >
                  <span className="ov-event-dot is-muted" aria-hidden="true" />
                  <span className="ov-event-copy">
                    <span className="ov-event-title">{t("discover.overview.noMoreEventsTitle")}</span>
                    <span className="ov-event-sub">{t("discover.overview.noMoreEventsSub")}</span>
                  </span>
                </button>
              ) : null}
            </div>
          </article>

          <article className="ov-card ov-members">
            <div className="ov-card-head">
              <h3 className="ov-card-title">{t("discover.overview.onlineMembers")}</h3>
              {user ? (
                <button
                  type="button"
                  className="ov-card-meta-btn"
                  onClick={() => onNavigate("friends")}
                >
                  {t("discover.overview.onlineMembersCount", { count: onlineFriends.length })}
                </button>
              ) : (
                <button
                  type="button"
                  className="ov-card-meta-btn"
                  onClick={openAccountModal}
                >
                  {t("discover.overview.loginToView")}
                </button>
              )}
            </div>

            {user ? (
              onlineFriends.length > 0 ? (
                <div className="ov-members-live">
                  <div className="ov-members-slots">
                    {onlineFriends.slice(0, 6).map((entry) => {
                      const p = entry.user.presence;
                      const playing = p?.status.toUpperCase() === "PLAYING" && p.isOnline;
                      const target = [p?.serverName ?? "", p?.gameVersion ?? ""]
                        .filter((v) => v.length > 0)
                        .join(" · ");
                      const tip = playing
                        ? `${entry.user.nickname} · ${t("discover.friends.statusPlaying", {
                            target: target || "Minecraft",
                          })}`
                        : `${entry.user.nickname} · ${t("discover.friends.statusOnline")}`;
                      return (
                        <button
                          key={entry.friendshipId}
                          type="button"
                          className="ov-member-avatar-btn"
                          data-tip={tip}
                          onClick={() => onNavigate("friends")}
                        >
                          <span className="ov-member-avatar-frame">
                            {entry.user.avatarUrl ? (
                              <img src={entry.user.avatarUrl} alt={entry.user.nickname} draggable={false} />
                            ) : (
                              <span className="ov-member-initial">
                                {(entry.user.nickname || "M").slice(0, 1).toUpperCase()}
                              </span>
                            )}
                          </span>
                          <span
                            className={`ov-member-dot${playing ? " is-playing" : ""}`}
                            aria-hidden="true"
                          />
                        </button>
                      );
                    })}
                  </div>
                  <p className="ov-members-hint">
                    {friends.incoming.length > 0
                      ? t("discover.overview.pendingFriendRequests", {
                          count: friends.incoming.length,
                        })
                      : t("discover.overview.onlineMembersHint", {
                          total: friends.friends.length,
                        })}
                  </p>
                </div>
              ) : (
                <div className="ov-members-soon">
                  <div className="ov-members-slots" aria-hidden="true">
                    {[0, 1, 2, 3, 4].map((slot) => (
                      <span key={slot} className="ov-member-slot">
                        <SvgIcon src={navAccount} className="ov-member-slot-icon" />
                      </span>
                    ))}
                  </div>
                  <p className="ov-members-hint">
                    {friends.incoming.length > 0
                      ? t("discover.overview.pendingFriendRequests", {
                          count: friends.incoming.length,
                        })
                      : t("discover.overview.noOnlineFriends")}
                  </p>
                </div>
              )
            ) : (
              <div className="ov-members-soon">
                <div className="ov-members-slots" aria-hidden="true">
                  {[0, 1, 2, 3, 4].map((slot) => (
                    <span key={slot} className="ov-member-slot">
                      <SvgIcon src={navAccount} className="ov-member-slot-icon" />
                    </span>
                  ))}
                </div>
                <p className="ov-members-hint">{t("discover.overview.onlineMembersLoginHint")}</p>
              </div>
            )}
          </article>
        </div>
      </div>

      {/* 底部四格快捷入口栏（统一使用启动器线性图标） */}
      <div className="ov-bottom-bar">
        <button
          type="button"
          className="ov-shortcut"
          onClick={() => onNavigate("recommendations")}
        >
          <div className="ov-shortcut-icon" aria-hidden="true">
            <SvgIcon src={modpackIcon} className="ov-shortcut-glyph" />
          </div>
          <div className="ov-shortcut-copy">
            <span className="ov-shortcut-title">{t("discover.overview.shortcutModsTitle")}</span>
            <span className="ov-shortcut-sub">{t("discover.overview.shortcutModsSub")}</span>
          </div>
        </button>

        <button
          type="button"
          className="ov-shortcut"
          onClick={() => onNavigate("announcements")}
        >
          <div className="ov-shortcut-icon" aria-hidden="true">
            <SvgIcon src={navAnnouncement} className="ov-shortcut-glyph" />
          </div>
          <div className="ov-shortcut-copy">
            <span className="ov-shortcut-title">{t("discover.overview.shortcutEventsTitle")}</span>
            <span className="ov-shortcut-sub">{t("discover.overview.shortcutEventsSub")}</span>
          </div>
        </button>

        <button
          type="button"
          className="ov-shortcut"
          onClick={() => onNavigate("bookmarks")}
        >
          <div className="ov-shortcut-icon" aria-hidden="true">
            <SvgIcon src={navBookmarks} className="ov-shortcut-glyph" />
          </div>
          <div className="ov-shortcut-copy">
            <span className="ov-shortcut-title">{t("discover.overview.shortcutBookmarksTitle")}</span>
            <span className="ov-shortcut-sub">{t("discover.overview.shortcutBookmarksSub")}</span>
          </div>
        </button>

        <button
          type="button"
          className="ov-shortcut is-accent"
          onClick={() => void openExternalUrl("https://www.mcug.cn/")}
        >
          <div className="ov-shortcut-copy is-centered">
            <span className="ov-shortcut-title">
              {t("discover.overview.shortcutMoreTitle")}
              <SvgIcon src={jumpIcon} className="ov-shortcut-jump" />
            </span>
            <span className="ov-shortcut-sub">{t("discover.overview.shortcutMoreSub")}</span>
          </div>
        </button>
      </div>
    </section>
  );
}
