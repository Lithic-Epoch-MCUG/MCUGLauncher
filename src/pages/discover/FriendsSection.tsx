import { useMemo, useState } from "react";
import {
  actMcugFriend,
  deleteMcugFriend,
  searchMcugUsers,
  sendMcugFriendRequest,
  type McugFriendEntryInfo,
  type McugPresenceInfo,
  type McugSearchUserInfo,
} from "../../api/commands/mcugAuth";
import navAccount from "../../assets/icons/nav/nav-account.svg";
import refreshIcon from "../../assets/icons/ui/refresh.svg";
import { AppSearchInput } from "../../components/AppInput";
import SvgIcon from "../../components/SvgIcon";
import { useI18n } from "../../i18n";
import { useToast } from "../../shell/toast";
import { useMcugAccount } from "../../state/mcugAccount";
import "./FriendsSection.css";

type FriendSubTab = "friends" | "requests" | "blocked";

function presenceRank(p: McugPresenceInfo | null): number {
  if (!p) return 2;
  const s = p.status.toUpperCase();
  if (s === "PLAYING" && p.isOnline) return 0;
  if (p.isOnline || s === "ONLINE") return 1;
  return 2;
}

function presenceTone(p: McugPresenceInfo | null): "playing" | "online" | "offline" {
  if (!p) return "offline";
  const s = p.status.toUpperCase();
  if (s === "PLAYING" && p.isOnline) return "playing";
  if (p.isOnline || s === "ONLINE") return "online";
  return "offline";
}

function presenceText(
  p: McugPresenceInfo | null,
  t: (key: string, params?: Record<string, string | number>) => string,
): string {
  const tone = presenceTone(p);
  if (tone === "playing") {
    const target = [p?.serverName ?? "", p?.gameVersion ?? ""]
      .filter((s) => s.length > 0)
      .join(" · ");
    return t("discover.friends.statusPlaying", { target: target || "Minecraft" });
  }
  if (tone === "online") return t("discover.friends.statusOnline");
  return t("discover.friends.statusOffline");
}

function initialChar(name: string): string {
  return (name.trim() || "M").slice(0, 1).toUpperCase();
}

function UserAvatar({
  avatarUrl,
  nickname,
  presence,
}: {
  avatarUrl: string;
  nickname: string;
  presence: McugPresenceInfo | null;
}) {
  const [broken, setBroken] = useState(false);
  const tone = presenceTone(presence);
  return (
    <div className="fr-avatar-wrap">
      <div className="fr-avatar">
        {avatarUrl && !broken ? (
          <img
            src={avatarUrl}
            alt={nickname}
            draggable={false}
            onError={() => setBroken(true)}
          />
        ) : (
          <span className="fr-avatar-initial">{initialChar(nickname)}</span>
        )}
      </div>
      <span className={`fr-status-dot is-${tone}`} aria-hidden="true" />
    </div>
  );
}

/** 发现页「好友」：好友列表与实时游玩状态、搜索社团玩家、处理好友申请与黑名单。 */
export default function FriendsSection() {
  const { t } = useI18n();
  const { notify } = useToast();
  const {
    user,
    friends,
    friendsLoading,
    openAccountModal,
    refreshFriends,
    clearOnUnauthorized,
  } = useMcugAccount();

  const [subTab, setSubTab] = useState<FriendSubTab>("friends");
  const [query, setQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const [searchResults, setSearchResults] = useState<McugSearchUserInfo[] | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const sortedFriends = useMemo(() => {
    return [...friends.friends].sort((a, b) => {
      const diff = presenceRank(a.user.presence) - presenceRank(b.user.presence);
      if (diff !== 0) return diff;
      return a.user.nickname.localeCompare(b.user.nickname, "zh-CN");
    });
  }, [friends.friends]);

  const onlineCount = useMemo(
    () => friends.friends.filter((f) => presenceTone(f.user.presence) !== "offline").length,
    [friends.friends],
  );

  const handleApiError = (error: unknown) => {
    const code = (error as { code?: string } | null)?.code;
    if (code === "AUTH_REQUIRED") {
      clearOnUnauthorized();
      notify(t("mcugAuth.sessionExpired"));
    } else {
      notify(error instanceof Error ? error.message : String(error));
    }
  };

  const runSearch = async () => {
    const trimmed = query.trim();
    if (!trimmed) {
      setSearchResults(null);
      return;
    }
    setSearching(true);
    try {
      const results = await searchMcugUsers(trimmed);
      setSearchResults(results);
    } catch (error) {
      handleApiError(error);
    } finally {
      setSearching(false);
    }
  };

  const handleSendRequest = async (targetUserId: string) => {
    setBusyId(targetUserId);
    try {
      const res = await sendMcugFriendRequest(targetUserId);
      notify(res.message);
      await refreshFriends(true);
      if (query.trim()) {
        const updated = await searchMcugUsers(query.trim()).catch(() => null);
        if (updated) setSearchResults(updated);
      }
    } catch (error) {
      handleApiError(error);
    } finally {
      setBusyId(null);
    }
  };

  const handleAction = async (
    friendshipId: string,
    action: "accept" | "reject" | "block" | "unblock",
  ) => {
    setBusyId(friendshipId);
    try {
      const res = await actMcugFriend(friendshipId, action);
      notify(res.message);
      await refreshFriends(true);
      if (searchResults && query.trim()) {
        const updated = await searchMcugUsers(query.trim()).catch(() => null);
        if (updated) setSearchResults(updated);
      }
    } catch (error) {
      handleApiError(error);
    } finally {
      setBusyId(null);
    }
  };

  const handleDelete = async (friendshipId: string) => {
    setBusyId(friendshipId);
    try {
      const res = await deleteMcugFriend(friendshipId);
      notify(res.message);
      await refreshFriends(true);
    } catch (error) {
      handleApiError(error);
    } finally {
      setBusyId(null);
    }
  };

  if (!user) {
    return (
      <section className="fr-login-gate">
        <div className="fr-login-icon" aria-hidden="true">
          <SvgIcon src={navAccount} />
        </div>
        <h2 className="h2">{t("discover.friends.loginTitle")}</h2>
        <p className="muted fr-login-desc">{t("discover.friends.loginDesc")}</p>
        <button type="button" className="btn primary" onClick={openAccountModal}>
          {t("discover.friends.loginBtn")}
        </button>
      </section>
    );
  }

  const requestCount = friends.incoming.length + friends.outgoing.length;

  const renderFriendRow = (entry: McugFriendEntryInfo, mode: "friend" | "incoming" | "outgoing" | "blocked") => {
    const tone = presenceTone(entry.user.presence);
    const busy = busyId === entry.friendshipId;
    return (
      <article className="fr-row" key={entry.friendshipId}>
        <UserAvatar
          avatarUrl={entry.user.avatarUrl}
          nickname={entry.user.nickname}
          presence={mode === "friend" ? entry.user.presence : null}
        />
        <div className="fr-row-copy">
          <div className="fr-name-line">
            <span className="fr-name">{entry.user.nickname}</span>
            {entry.user.mcUsername ? (
              <span className="fr-mc-tag">{entry.user.mcUsername}</span>
            ) : null}
          </div>
          {mode === "friend" ? (
            <span className={`fr-presence-line is-${tone}`}>
              {presenceText(entry.user.presence, t)}
            </span>
          ) : entry.user.bio ? (
            <span className="muted fr-bio-line">{entry.user.bio}</span>
          ) : (
            <span className="muted fr-bio-line">
              {mode === "incoming"
                ? t("discover.friends.incomingHint")
                : mode === "outgoing"
                  ? t("discover.friends.outgoingHint")
                  : t("discover.friends.blockedHint")}
            </span>
          )}
        </div>

        <div className="fr-row-actions">
          {mode === "friend" ? (
            <>
              <button
                type="button"
                className="btn ghost fr-btn-sm"
                disabled={busy}
                onClick={() => void handleAction(entry.friendshipId, "block")}
              >
                {t("discover.friends.blockBtn")}
              </button>
              <button
                type="button"
                className="btn ghost fr-btn-sm is-danger"
                disabled={busy}
                onClick={() => void handleDelete(entry.friendshipId)}
              >
                {t("discover.friends.removeBtn")}
              </button>
            </>
          ) : null}

          {mode === "incoming" ? (
            <>
              <button
                type="button"
                className="btn primary fr-btn-sm"
                disabled={busy}
                onClick={() => void handleAction(entry.friendshipId, "accept")}
              >
                {t("discover.friends.acceptBtn")}
              </button>
              <button
                type="button"
                className="btn ghost fr-btn-sm"
                disabled={busy}
                onClick={() => void handleAction(entry.friendshipId, "reject")}
              >
                {t("discover.friends.rejectBtn")}
              </button>
              <button
                type="button"
                className="btn ghost fr-btn-sm is-danger"
                disabled={busy}
                onClick={() => void handleAction(entry.friendshipId, "block")}
              >
                {t("discover.friends.blockBtn")}
              </button>
            </>
          ) : null}

          {mode === "outgoing" ? (
            <button
              type="button"
              className="btn ghost fr-btn-sm"
              disabled={busy}
              onClick={() => void handleDelete(entry.friendshipId)}
            >
              {t("discover.friends.cancelRequestBtn")}
            </button>
          ) : null}

          {mode === "blocked" ? (
            <button
              type="button"
              className="btn ghost fr-btn-sm"
              disabled={busy}
              onClick={() => void handleAction(entry.friendshipId, "unblock")}
            >
              {t("discover.friends.unblockBtn")}
            </button>
          ) : null}
        </div>
      </article>
    );
  };

  return (
    <section className="stack discover-section fr-section" style={{ gap: 12 }}>
      <div className="row" style={{ gap: 8 }}>
        <h2 className="h2">{t("discover.sections.friends")}</h2>
        <span className="fr-online-pill">
          {t("discover.friends.onlineSummary", { online: onlineCount, total: friends.friends.length })}
        </span>
        <span className="spacer" />
        <button
          type="button"
          className={`section-head-btn${friendsLoading ? " is-spinning" : ""}`}
          aria-label={t("discover.friends.refreshBtn")}
          data-tip={t("discover.friends.refreshBtn")}
          disabled={friendsLoading}
          onClick={() => void refreshFriends(false)}
        >
          <SvgIcon src={refreshIcon} />
        </button>
      </div>

      {/* 搜索社团玩家 */}
      <div className="fr-search-bar">
        <AppSearchInput
          value={query}
          placeholder={t("discover.friends.searchPlaceholder")}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") void runSearch();
          }}
        />
        <button
          type="button"
          className="btn primary fr-search-btn"
          disabled={searching || query.trim().length === 0}
          onClick={() => void runSearch()}
        >
          {searching ? t("common.loading") : t("discover.friends.searchBtn")}
        </button>
        {searchResults !== null ? (
          <button
            type="button"
            className="btn ghost fr-search-btn"
            onClick={() => {
              setQuery("");
              setSearchResults(null);
            }}
          >
            {t("discover.friends.clearSearchBtn")}
          </button>
        ) : null}
      </div>

      {/* 搜索结果区 */}
      {searchResults !== null ? (
        <div className="fr-search-panel">
          <div className="fr-search-panel-head">
            <span className="fr-panel-title">
              {t("discover.friends.searchResultTitle", { count: searchResults.length })}
            </span>
          </div>
          {searchResults.length === 0 ? (
            <p className="muted fr-search-empty">{t("discover.friends.searchEmpty")}</p>
          ) : (
            <div className="fr-list">
              {searchResults.map((u) => {
                const rel = u.relation.toLowerCase();
                const isSelf = u.id === user.id || rel === "self";
                const isFriend = rel === "friend" || rel === "accepted";
                const isIncoming = rel === "incoming" || rel === "received";
                const isOutgoing = rel === "outgoing" || rel === "sent" || rel === "pending";
                const isBlocked = rel === "blocked";
                const busy = busyId === u.id || (u.friendshipId && busyId === u.friendshipId);
                return (
                  <article className="fr-row" key={u.id}>
                    <UserAvatar
                      avatarUrl={u.avatarUrl}
                      nickname={u.nickname}
                      presence={u.presence}
                    />
                    <div className="fr-row-copy">
                      <div className="fr-name-line">
                        <span className="fr-name">{u.nickname}</span>
                        {u.mcUsername ? <span className="fr-mc-tag">{u.mcUsername}</span> : null}
                      </div>
                      <span className="muted fr-bio-line">
                        {u.bio || t("discover.friends.noBio")}
                      </span>
                    </div>
                    <div className="fr-row-actions">
                      {isSelf ? (
                        <span className="fr-rel-pill">{t("discover.friends.relSelf")}</span>
                      ) : isFriend ? (
                        <span className="fr-rel-pill is-friend">{t("discover.friends.relFriend")}</span>
                      ) : isOutgoing ? (
                        <span className="fr-rel-pill">{t("discover.friends.relOutgoing")}</span>
                      ) : isBlocked ? (
                        <span className="fr-rel-pill">{t("discover.friends.relBlocked")}</span>
                      ) : isIncoming && u.friendshipId ? (
                        <button
                          type="button"
                          className="btn primary fr-btn-sm"
                          disabled={Boolean(busy)}
                          onClick={() => void handleAction(u.friendshipId, "accept")}
                        >
                          {t("discover.friends.acceptBtn")}
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="btn soft fr-btn-sm"
                          disabled={Boolean(busy)}
                          onClick={() => void handleSendRequest(u.id)}
                        >
                          {t("discover.friends.addBtn")}
                        </button>
                      )}
                    </div>
                  </article>
                );
              })}
            </div>
          )}
        </div>
      ) : null}

      {/* 分组切换 */}
      <div className="fr-tabs" role="tablist">
        <button
          type="button"
          role="tab"
          aria-selected={subTab === "friends"}
          className={`fr-tab${subTab === "friends" ? " is-active" : ""}`}
          onClick={() => setSubTab("friends")}
        >
          {t("discover.friends.tabFriends", { count: friends.friends.length })}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={subTab === "requests"}
          className={`fr-tab${subTab === "requests" ? " is-active" : ""}`}
          onClick={() => setSubTab("requests")}
        >
          {t("discover.friends.tabRequests", { count: requestCount })}
          {friends.incoming.length > 0 ? (
            <span className="fr-badge-dot">{friends.incoming.length}</span>
          ) : null}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={subTab === "blocked"}
          className={`fr-tab${subTab === "blocked" ? " is-active" : ""}`}
          onClick={() => setSubTab("blocked")}
        >
          {t("discover.friends.tabBlocked", { count: friends.blocked.length })}
        </button>
      </div>

      {subTab === "friends" ? (
        sortedFriends.length === 0 ? (
          <div className="empty">{t("discover.friends.emptyFriends")}</div>
        ) : (
          <div className="fr-list">
            {sortedFriends.map((entry) => renderFriendRow(entry, "friend"))}
          </div>
        )
      ) : null}

      {subTab === "requests" ? (
        requestCount === 0 ? (
          <div className="empty">{t("discover.friends.emptyRequests")}</div>
        ) : (
          <div className="stack" style={{ gap: 14 }}>
            {friends.incoming.length > 0 ? (
              <div className="stack" style={{ gap: 6 }}>
                <span className="fr-subhead">
                  {t("discover.friends.incomingGroup", { count: friends.incoming.length })}
                </span>
                <div className="fr-list">
                  {friends.incoming.map((entry) => renderFriendRow(entry, "incoming"))}
                </div>
              </div>
            ) : null}
            {friends.outgoing.length > 0 ? (
              <div className="stack" style={{ gap: 6 }}>
                <span className="fr-subhead">
                  {t("discover.friends.outgoingGroup", { count: friends.outgoing.length })}
                </span>
                <div className="fr-list">
                  {friends.outgoing.map((entry) => renderFriendRow(entry, "outgoing"))}
                </div>
              </div>
            ) : null}
          </div>
        )
      ) : null}

      {subTab === "blocked" ? (
        friends.blocked.length === 0 ? (
          <div className="empty">{t("discover.friends.emptyBlocked")}</div>
        ) : (
          <div className="fr-list">
            {friends.blocked.map((entry) => renderFriendRow(entry, "blocked"))}
          </div>
        )
      ) : null}
    </section>
  );
}
