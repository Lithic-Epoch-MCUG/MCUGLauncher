import { useDependencyCheck } from "../shell/DependencyCheck";
import { useEffect, useState } from "react";
import { launchToServer } from "../api/commands/launch";
import {
  deleteServer as deleteServerCommand,
  pingServer,
  saveServer as saveServerCommand,
} from "../api/commands/servers";
import { openCommunitySubmitWindow } from "../api/window";
import type { AnnouncementInfo, RecommendationInfo, SavedServerInfo, ServerPingInfo } from "../types/launcher";
import navAccount from "../assets/icons/nav/nav-account.svg";
import navAnnouncement from "../assets/icons/nav/nav-announcement.svg";
import navBookmarks from "../assets/icons/nav/nav-bookmarks.svg";
import navRecommend from "../assets/icons/nav/nav-recommend.svg";
import navServers from "../assets/icons/nav/nav-servers.svg";
import editIcon from "../assets/icons/ui/edit.svg";
import gridIcon from "../assets/icons/ui/grid.svg";
import playIcon from "../assets/icons/ui/play.svg";
import refreshIcon from "../assets/icons/ui/refresh.svg";
import trashIcon from "../assets/icons/ui/trash.svg";
import Field from "../components/Field";
import { AppInput, AppSelect } from "../components/AppInput";
import type { NavGroup } from "../components/SectionNav";
import SplitPage from "../components/SplitPage";
import SvgIcon from "../components/SvgIcon";
import Markdown from "../components/Markdown";
import Modal from "../components/Modal";
import { useI18n } from "../i18n";
import { useToast } from "../shell/toast";
import { useLauncher } from "../state/launcher";
import { useMcugAccount } from "../state/mcugAccount";
import BookmarksSection from "./discover/BookmarksSection";
import CommunitySubmitModal, { type CommunitySubmitKind } from "./discover/CommunitySubmitModal";
import FriendsSection from "./discover/FriendsSection";
import OverviewSection from "./discover/OverviewSection";
import "./DiscoverPage.css";

interface ServerDraft {
  name: string;
  address: string;
  instanceId: string | null;
}

interface DialogState {
  editing: SavedServerInfo | null;
  draft: ServerDraft;
  status: string;
}

interface MenuState {
  item: RecommendationInfo;
  x: number;
  y: number;
}

const EMPTY_DRAFT: ServerDraft = { name: "", address: "", instanceId: null };

export type DiscoverSectionKey =
  | "overview"
  | "announcements"
  | "recommendations"
  | "friends"
  | "servers"
  | "bookmarks";

const NAV_GROUPS_DEF: {
  titleKey?: string;
  items: { key: DiscoverSectionKey; labelKey: string; icon: string }[];
}[] = [
  {
    items: [
      { key: "overview", labelKey: "discover.sections.overview", icon: gridIcon },
    ],
  },
  {
    titleKey: "discover.navGroups.community",
    items: [
      { key: "announcements", labelKey: "discover.sections.announcements", icon: navAnnouncement },
      { key: "recommendations", labelKey: "discover.sections.recommendations", icon: navRecommend },
      { key: "friends", labelKey: "discover.sections.friends", icon: navAccount },
    ],
  },
  {
    titleKey: "discover.navGroups.saved",
    items: [
      { key: "servers", labelKey: "discover.sections.servers", icon: navServers },
      { key: "bookmarks", labelKey: "discover.sections.bookmarks", icon: navBookmarks },
    ],
  },
];

/** 发现：服务器收藏、群公告、群友推荐与语录（原主页右栏内容）。 */
export default function DiscoverPage({
  section,
  onSectionChange,
}: {
  section: DiscoverSectionKey;
  onSectionChange: (section: DiscoverSectionKey) => void;
}) {
  const { overview, instances: instanceCatalog, servers, community, refreshState, refreshCommunity } = useLauncher();
  const { user: mcugUser, openAccountModal, refreshFriends } = useMcugAccount();
  const { notify } = useToast();
  const checkDependencies = useDependencyCheck();
  const { t } = useI18n();
  const navGroups: NavGroup[] = NAV_GROUPS_DEF.map((group) => ({
    title: group.titleKey ? t(group.titleKey) : undefined,
    items: group.items.map(({ key, labelKey, icon }) => ({ key, label: t(labelKey), icon })),
  }));
  const pingText = (ping: ServerPingInfo | undefined): string => {
    if (!ping) return t("discover.ping.unknown");
    if (!ping.online) return t("discover.ping.offline");
    return t("discover.ping.onlineStats", { players: ping.players, max: ping.max, ping: ping.ping });
  };
  const [pings, setPings] = useState<Record<string, ServerPingInfo>>({});
  const [pinging, setPinging] = useState<Record<string, boolean>>({});
  const [refreshingAll, setRefreshingAll] = useState(false);
  const [quoteIndex, setQuoteIndex] = useState(0);
  const [dialog, setDialog] = useState<DialogState | null>(null);
  const [announcement, setAnnouncement] = useState<AnnouncementInfo | null>(null);
  const [submitKind, setSubmitKind] = useState<CommunitySubmitKind | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);

  useEffect(() => {
    if (!servers) return;
    let alive = true;
    for (const server of servers) {
      void pingServer(server.address).then((info) => {
        if (alive) setPings((previous) => ({ ...previous, [info.id]: info }));
      });
    }
    return () => {
      alive = false;
    };
  }, [servers]);

  useEffect(() => {
    if (!menu) return;
    const close = () => setMenu(null);
    window.addEventListener("click", close);
    return () => window.removeEventListener("click", close);
  }, [menu]);

  if (!overview || !instanceCatalog || !servers || !community) {
    return (
      <div className="page">
        <div className="empty">{t("discover.loading")}</div>
      </div>
    );
  }

  const instances = instanceCatalog.items.filter((item) => item.name.length > 0 && !item.isPlaceholder);
  const quote = community.quotes[quoteIndex];

  const openServerDialog = (server?: SavedServerInfo, message?: string) => {
    setDialog({
      editing: server ?? null,
      draft: server
        ? { name: server.name, address: server.address, instanceId: server.instanceId }
        : { ...EMPTY_DRAFT },
      status: message ?? "",
    });
  };

  const saveServer = async (close?: (after?: () => void) => void) => {
    if (!dialog) return;
    const address = dialog.draft.address.trim();
    if (address.length === 0) {
      setDialog({ ...dialog, status: t("discover.servers.addressRequired") });
      return;
    }
    setDialog({ ...dialog, status: t("discover.servers.saving") });
    const result = await saveServerCommand(
      dialog.draft.name.trim(),
      address,
      dialog.editing?.id ?? "",
      dialog.draft.instanceId
    );
    // 有淡出动画时交给弹层收尾，否则直接关
    if (close) close();
    else setDialog(null);
    await refreshState();
    notify(result.message);
  };

  const deleteServer = async (server: SavedServerInfo) => {
    const result = await deleteServerCommand(server.id);
    setPings((previous) => {
      const next = { ...previous };
      delete next[server.address];
      return next;
    });
    await refreshState();
    notify(result.message);
  };

  const queryServer = async (server: SavedServerInfo) => {
    setPinging((previous) => ({ ...previous, [server.address]: true }));
    try {
      const info = await pingServer(server.address);
      setPings((previous) => ({ ...previous, [info.id]: info }));
      notify(t("discover.ping.refreshed"));
    } finally {
      setPinging((previous) => ({ ...previous, [server.address]: false }));
    }
  };

  const openSubmitModal = (kind: CommunitySubmitKind) => {
    if (!mcugUser) {
      notify(t("discover.submit.loginRequired"));
      openAccountModal();
      return;
    }
    const title =
      kind === "announcement"
        ? t("discover.submit.announcementTitle")
        : kind === "recommendation"
          ? t("discover.submit.recommendationTitle")
          : t("discover.submit.quoteTitle");
    void openCommunitySubmitWindow(kind, title, () => {
      void refreshCommunity();
    })
      .then((opened) => {
        if (!opened) setSubmitKind(kind);
      })
      .catch((error: unknown) => {
        notify(error instanceof Error ? error.message : String(error));
        setSubmitKind(kind);
      });
  };

  const refreshAll = async () => {
    if (refreshingAll) return;
    setRefreshingAll(true);
    try {
      await Promise.all([
        refreshCommunity(),
        mcugUser ? refreshFriends(true) : Promise.resolve(null),
        Promise.all(
          servers.map((server) =>
            pingServer(server.address)
              .then((info) => {
                setPings((previous) => ({ ...previous, [info.id]: info }));
              })
              .catch(() => undefined),
          ),
        ),
      ]);
      notify(t("discover.refreshed"));
    } finally {
      setRefreshingAll(false);
    }
  };

  const openServer = async (server: SavedServerInfo) => {
    if (!server.instanceId) {
      openServerDialog(server, t("discover.servers.bindFirstHint"));
      return;
    }
    const instanceName =
      instanceCatalog.items.find((item) => item.id === server.instanceId)?.displayName ?? server.instanceId;
    if (!await checkDependencies(server.instanceId, instanceName)) return;
    notify(t("discover.servers.openingWith", { instance: instanceName, address: server.address }));
    const result = await launchToServer(server.instanceId, overview.activeAccountId ?? "", server.address);
    notify(t("instances.launchAccepted", { sessionId: result.sessionId }));
  };

  const favorite = async (item: RecommendationInfo) => {
    setMenu(null);
    const address = item.url.trim();
    if (address.length === 0) {
      notify(t("discover.recommendations.noAddress"));
      return;
    }
    if (servers.some((server) => server.address.toLowerCase() === address.toLowerCase())) {
      notify(t("discover.recommendations.alreadyBookmarked", { name: item.name.length > 0 ? item.name : address }));
      return;
    }
    const result = await saveServerCommand(item.name.trim(), address, "");
    await refreshState();
    notify(result.message);
  };

  const quoteCard = (
    <section className="card quote-card discover-quote">
      <span className="quote-mark">“</span>
      <div className="stack" style={{ gap: 4 }}>
        <p className="quote-text">
          {quote
            ? (quote.type === "image" ? t("discover.quote.imagePrefix", { text: quote.text }) : quote.text)
            : t("discover.quote.empty")}
        </p>
        <p className="muted">
          {[quote?.author ?? "", quote?.source ?? ""].filter((value) => value.length > 0).join(" · ")}
        </p>
      </div>
      <div className="quote-actions">
        <button
          type="button"
          className="btn link"
          onClick={() => openSubmitModal("quote")}
        >
          {t("discover.quote.submit")}
        </button>
        <button
          type="button"
          className="btn link"
          disabled={community.quotes.length === 0}
          onClick={() => setQuoteIndex((previous) => (previous + 1) % Math.max(1, community.quotes.length))}
        >
          {t("discover.quote.next")}
        </button>
      </div>
    </section>
  );

  return (
    <>
      <SplitPage
        title={t("discover.title")}
        titleAction={
          <button
            type="button"
            className={`section-head-btn${refreshingAll ? " is-spinning" : ""}`}
            aria-label={t("discover.refreshBtn")}
            data-tip={t("discover.refreshBtn")}
            data-tip-side="right"
            disabled={refreshingAll}
            onClick={() => void refreshAll()}
          >
            <SvgIcon src={refreshIcon} />
          </button>
        }
        navLabel={t("discover.navLabel")}
        groups={navGroups}
        active={section}
        onSelect={(key) => onSectionChange(key as DiscoverSectionKey)}
        contentClassName="discover-content"
        footer={quoteCard}
      >
        {(shown) => (
          <>
            {shown === "overview" ? (
              <OverviewSection
                servers={servers}
                instances={instances}
                pings={pings}
                announcements={community.announcements}
                recommendations={community.recommendations}
                onNavigate={onSectionChange}
                onOpenAnnouncement={setAnnouncement}
                onLaunchServer={(server) => void openServer(server)}
                onAddServer={() => openServerDialog()}
              />
            ) : null}
            {shown === "bookmarks" ? <BookmarksSection /> : null}
            {shown === "friends" ? <FriendsSection /> : null}
            {shown === "servers" ? (
              <section className="stack discover-section" style={{ gap: 10 }}>
                <div className="row" style={{ gap: 8 }}>
                  <h2 className="h2">{t("discover.sections.servers")}</h2>
                  <span className="spacer" />
                  <span className="muted">
                    {servers.length > 0
                      ? t("discover.ping.onlineOfflineSummary", {
                          online: servers.filter((server) => pings[server.address]?.online).length,
                          offline: servers.filter((server) => !pings[server.address]?.online).length,
                        })
                      : ""}
                  </span>
                  <button type="button" className="btn link" onClick={() => openServerDialog()}>
                    {t("discover.servers.addBtn")}
                  </button>
                </div>

                {servers.length === 0 ? (
                  <div className="empty">
                    {t("discover.servers.empty")}
                  </div>
                ) : (
                  <div className="server-grid">
                    {servers.map((server) => {
                      const ping = pings[server.address];
                      const querying = Boolean(pinging[server.address]);
                      return (
                        <article className="server-card" key={server.address}>
                          <div className="server-head">
                            <span className={`server-icon${ping?.online ? " online" : ""}`} aria-hidden="true">
                              <SvgIcon src={navServers} className="server-icon-glyph" />
                            </span>
                            <div className="stack" style={{ gap: 2 }}>
                              <span className="server-name">
                                {server.name.length > 0 ? server.name : server.address}
                              </span>
                              <span className="muted">{pingText(ping)}</span>
                            </div>
                          </div>
                          <span className="muted">{server.address}</span>
                          <span className="muted">
                            {server.instanceId
                              ? t("discover.servers.instanceBound", {
                                  name:
                                    instanceCatalog.items.find((item) => item.id === server.instanceId)?.displayName ??
                                    server.instanceId,
                                })
                              : t("discover.servers.instanceUnbound")}
                          </span>
                          <span className="muted">
                            {ping ? (ping.online ? ping.motd : t("discover.ping.cannotConnect")) : t("discover.ping.waiting")}
                          </span>
                          <div className="server-actions">
                            <button
                              type="button"
                              className="server-action-btn is-primary"
                              aria-label={t("discover.servers.open")}
                              data-tip={t("discover.servers.open")}
                              onClick={() => void openServer(server)}
                            >
                              <SvgIcon src={playIcon} />
                            </button>
                            <button
                              type="button"
                              className={`server-action-btn${querying ? " is-spinning" : ""}`}
                              aria-label={t("discover.servers.query")}
                              data-tip={t("discover.servers.query")}
                              disabled={querying}
                              onClick={() => void queryServer(server)}
                            >
                              <SvgIcon src={refreshIcon} />
                            </button>
                            <button
                              type="button"
                              className="server-action-btn"
                              aria-label={t("discover.servers.edit")}
                              data-tip={t("discover.servers.edit")}
                              onClick={() => openServerDialog(server)}
                            >
                              <SvgIcon src={editIcon} />
                            </button>
                            <button
                              type="button"
                              className="server-action-btn is-danger"
                              aria-label={t("common.delete")}
                              data-tip={t("common.delete")}
                              onClick={() => void deleteServer(server)}
                            >
                              <SvgIcon src={trashIcon} />
                            </button>
                          </div>
                        </article>
                      );
                    })}
                  </div>
                )}
              </section>
            ) : null}

            {shown === "announcements" ? (
              <section className="stack discover-section" style={{ gap: 10 }}>
                <div className="row" style={{ gap: 8 }}>
                  <h2 className="h2">{t("discover.sections.announcements")}</h2>
                  <span className="spacer" />
                  <span className="muted">{t("discover.announcements.count", { count: community.announcements.length })}</span>
                  <button
                    type="button"
                    className="btn link"
                    onClick={() => openSubmitModal("announcement")}
                  >
                    {t("discover.announcements.submitBtn")}
                  </button>
                </div>

                {community.announcements.length === 0 ? (
                  <div className="empty">{t("discover.announcements.empty")}</div>
                ) : (
                  community.announcements.map((item) => (
                    <button key={item.id} type="button" className="ann-row" onClick={() => setAnnouncement(item)}>
                      <span className="ann-title">
                        {item.tag.length > 0 ? `[${item.tag}] ${item.title}` : item.title}
                      </span>
                      {item.body.length > 0 ? <span className="ann-body">{item.body}</span> : null}
                      <span className="muted">
                        {[item.author, item.publishedAt?.slice(0, 10) ?? "", item.imageUrl ? t("discover.announcements.hasImage") : ""]
                          .filter((value) => value.length > 0)
                          .join(" · ")}
                      </span>
                    </button>
                  ))
                )}
              </section>
            ) : null}

            {shown === "recommendations" ? (
              <section className="stack discover-section" style={{ gap: 10 }}>
                <div className="row" style={{ gap: 8 }}>
                  <h2 className="h2">{t("discover.sections.recommendations")}</h2>
                  <span className="spacer" />
                  <button
                    type="button"
                    className="btn link"
                    onClick={() => openSubmitModal("recommendation")}
                  >
                    {t("discover.recommendations.submitBtn")}
                  </button>
                  <button type="button" className="btn link" onClick={() => void refreshCommunity()}>
                    {t("discover.recommendations.refresh")}
                  </button>
                </div>

                {community.recommendations.length === 0 ? (
                  <div className="empty">{t("discover.recommendations.empty")}</div>
                ) : (
                  community.recommendations.slice(0, 5).map((item) => (
                    <div
                      className="rec-row"
                      key={item.id}
                      onContextMenu={(event) => {
                        if (item.type !== "server") return;
                        event.preventDefault();
                        setMenu({ item, x: event.clientX, y: event.clientY });
                      }}
                    >
                      <span className={`rec-icon ${item.type}`}>
                        {item.type === "material" ? "◆" : item.type === "shader" ? "✦" : "▣"}
                      </span>
                      <div className="stack" style={{ gap: 2 }}>
                        <span className="rec-name">{item.name}</span>
                        <span className="muted">
                          {item.type === "material"
                            ? t("discover.recommendations.typeMaterial")
                            : item.type === "shader"
                              ? t("discover.recommendations.typeShader")
                              : t("discover.recommendations.typeServer")}
                          {" · "}
                          {t("discover.recommendations.byAuthor", { author: item.author })}
                          {item.tags.length > 0 ? ` · ${item.tags.join(" / ")}` : ""}
                        </span>
                        {item.description.length > 0 ? <span className="muted">{item.description}</span> : null}
                      </div>
                    </div>
                  ))
                )}
              </section>
            ) : null}
          </>
        )}
      </SplitPage>

      {dialog ? (
        <Modal
          title={dialog.editing ? t("discover.servers.editTitle") : t("discover.servers.addBtn")}
          onClose={() => setDialog(null)}
          footer={(close) => (
            <>
              <button type="button" className="btn ghost" onClick={() => close()}>
                {t("common.cancel")}
              </button>
              <button type="button" className="btn primary" onClick={() => void saveServer(close)}>
                {t("common.save")}
              </button>
            </>
          )}
        >
          <p className="muted">{t("discover.servers.modalHint")}</p>
          <Field label={t("discover.servers.nameLabel")} hint={t("discover.servers.nameHint")}>
            <AppInput maxLength={60}
              placeholder={t("discover.servers.namePlaceholder")}
              value={dialog.draft.name}
              onChange={(event) => setDialog({ ...dialog, draft: { ...dialog.draft, name: event.target.value } })}
              onKeyDown={(event) => {
                if (event.key === "Enter") void saveServer();
              }}
            />
          </Field>
          <Field label={t("discover.servers.addressLabel")} hint={t("discover.servers.addressHint")}>
            <AppInput placeholder="play.example.com:25565"
              value={dialog.draft.address}
              onChange={(event) => setDialog({ ...dialog, draft: { ...dialog.draft, address: event.target.value } })}
              onKeyDown={(event) => {
                if (event.key === "Enter") void saveServer();
              }}
            />
          </Field>
          <Field label={t("discover.servers.instanceLabel")} hint={t("discover.servers.instanceHint")}>
            <AppSelect value={dialog.draft.instanceId ?? ""}
              onChange={(event) =>
                setDialog({
                  ...dialog,
                  draft: {
                    ...dialog.draft,
                    instanceId: event.target.value.length > 0 ? event.target.value : null,
                  },
                })
              }
            >
              <option value="">{t("discover.servers.noInstanceOption")}</option>
              {instances.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.displayName} · {item.loader} · {item.minecraft}
                </option>
              ))}
              {dialog.draft.instanceId && !instances.some((item) => item.id === dialog.draft.instanceId) ? (
                <option value={dialog.draft.instanceId}>
                  {dialog.draft.instanceId}{t("discover.servers.notInstalledSuffix")}
                </option>
              ) : null}
            </AppSelect>
          </Field>
          {dialog.status.length > 0 ? <p className="status">{dialog.status}</p> : null}
        </Modal>
      ) : null}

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
          {announcement.imageUrl.length > 0 &&
          !announcement.markdown.includes(announcement.imageUrl) ? (
            <img className="announcement-image" src={announcement.imageUrl} alt="" />
          ) : null}
          <Markdown text={announcement.markdown.length > 0 ? announcement.markdown : announcement.body} />
        </Modal>
      ) : null}

      {submitKind ? (
        <CommunitySubmitModal
          kind={submitKind}
          onClose={() => setSubmitKind(null)}
          onPublished={async () => {
            await refreshCommunity();
          }}
        />
      ) : null}

      {menu ? (
        <div className="context-menu" style={{ left: menu.x, top: menu.y }}>
          <button type="button" onClick={() => void favorite(menu.item)}>
            {t("discover.recommendations.bookmark")}
          </button>
        </div>
      ) : null}
    </>
  );
}
