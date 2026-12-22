import { LOGIN_SOURCES, type LoginSource } from "../config/loginSources";
import { yggdrasilApiUrlKey } from "../utils/yggdrasilDrop";
import { useCallback, useEffect, useRef, useState } from "react";
import navAccount from "../assets/icons/nav/nav-account.svg";
import navMicrosoft from "../assets/icons/nav/nav-microsoft.svg";
import navServers from "../assets/icons/nav/nav-servers.svg";
import navOffline from "../assets/icons/nav/nav-offline.svg";
import closeIcon from "../assets/icons/ui/close.svg";
import copyIcon from "../assets/icons/ui/copy.svg";
import eyeIcon from "../assets/icons/ui/eye.svg";
import refreshIcon from "../assets/icons/ui/refresh.svg";
import shirtIcon from "../assets/icons/ui/shirt.svg";
import trashIcon from "../assets/icons/ui/trash.svg";
import * as accounts from "../api/commands/accounts";
import { pickFile } from "../api/commands/pathPicker";
import { openExternalUrl } from "../api/shellBridge";
import { AppInput, AppSelect } from "../components/AppInput";
import Modal from "../components/Modal";
import SkinAvatar from "../components/SkinAvatar";
import SkinPreviewModal from "../components/SkinPreviewModal";
import SplitPage from "../components/SplitPage";
import SvgIcon from "../components/SvgIcon";
import type { NavItem } from "../components/SectionNav";
import { useI18n } from "../i18n";
import { useToast } from "../shell/toast";
import { useLauncher } from "../state/launcher";
import { usePluginContributions } from "../state/pluginContributions";
import type { AccountInfo, AvatarInfo, LoginSessionInfo } from "../types/launcher";
import { resolveAccountUuid } from "../utils/playerUuid";
import {
  getAllCachedAccountAvatars,
  loadAccountAvatar,
  setCachedAccountAvatar,
} from "../utils/accountAvatarCache";
import LoginSourceManager, { type LoginSourceLibrary } from "./LoginSourceManager";
import "./AccountPage.css";

type AccountSource = "all" | "microsoft" | "offline" | "external";
type AddAccountTab = "offline" | "microsoft" | "external";
type AccountView = "grid" | "list";
type LoginAttempt = { sessionId?: string; source: "microsoft" | "external" };
type LoginProfile = { id: string; name: string };
type DeviceCode = Extract<LoginSessionInfo, { state: "awaitingAuthorization" }>;

const SOURCES: { key: AccountSource; labelKey: string; icon: string }[] = [
  { key: "all", labelKey: "account.sources.all", icon: navAccount },
  { key: "offline", labelKey: "account.sources.offline", icon: navOffline },
  { key: "microsoft", labelKey: "account.sources.microsoft", icon: navMicrosoft },
  { key: "external", labelKey: "account.sources.external", icon: navServers },
];

const ADD_TABS: { key: AddAccountTab; labelKey: string; icon: string }[] = [
  { key: "offline", labelKey: "account.sources.offline", icon: navOffline },
  { key: "microsoft", labelKey: "account.sources.microsoft", icon: navMicrosoft },
  { key: "external", labelKey: "account.sources.external", icon: navServers },
];

function isAccountSource(value: string): value is AccountSource {
  return SOURCES.some((source) => source.key === value);
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export interface PendingExternalSource {
  apiUrl: string;
}

interface AccountPageProps {
  pendingExternalSource?: PendingExternalSource | null;
  onExternalSourceConsumed: (request: PendingExternalSource) => void;
}

/** 账户页：左侧按来源筛选，右侧以网格/列表管理本机保存的账号。 */
export default function AccountPage({ pendingExternalSource, onExternalSourceConsumed }: AccountPageProps) {
  const { overview, accounts: accountList, avatar, refreshState, refreshAvatar } = useLauncher();
  const { loginSources: pluginLoginSources } = usePluginContributions();
  const { notify } = useToast();
  const { t } = useI18n();
  const navGroups: NavItem[][] = [
    SOURCES.map(({ key, labelKey, icon }) => ({ key, label: t(labelKey), icon })),
  ];
  const sourceLabel = (s: AccountSource) => t(`account.sources.${s}`);
  const modeLabel = (mode: string) =>
    mode === "microsoft"
      ? t("account.mode.microsoft")
      : mode === "external"
        ? t("account.mode.external")
        : t("account.mode.offline");
  const [source, setSource] = useState<AccountSource>("all");
  const [view, setView] = useState<AccountView>("grid");
  const [modalStatus, setModalStatus] = useState("");
  const [addOpen, setAddOpen] = useState(false);
  const [addTab, setAddTab] = useState<AddAccountTab>("offline");
  const [offlinePlayer, setOfflinePlayer] = useState("");
  const [offlineBusy, setOfflineBusy] = useState(false);
  const [externalAccount, setExternalAccount] = useState("");
  const [externalPassword, setExternalPassword] = useState("");
  const [loginSourceId, setLoginSourceId] = useState("");
  const [droppedApiUrl, setDroppedApiUrl] = useState<string | null>(null);
  const [savingSource, setSavingSource] = useState(false);
  const [sourceLibrary, setSourceLibrary] = useState<LoginSourceLibrary>({ status: "loading" });
  const [sourceLoadVersion, setSourceLoadVersion] = useState(0);
  const [manageSourcesOpen, setManageSourcesOpen] = useState(false);
  const loginSources: (LoginSource & { sourceKind: "saved" | "preset" | "plugin" })[] = sourceLibrary.status === "ready"
    ? (() => {
      const saved = sourceLibrary.sources.map((item) => ({ ...item, sourceKind: "saved" as const }));
      const seen = new Set(saved.map((item) => `${item.authType}:${yggdrasilApiUrlKey(item.apiUrl) ?? item.apiUrl}`));
      const fromPlugins = pluginLoginSources
        .map((item) => ({
          id: item.id,
          name: item.name,
          apiUrl: item.apiUrl,
          authType: (item.authType === "oauth" ? "oauth" : "yggdrasil") as "yggdrasil" | "oauth",
          sourceKind: "plugin" as const,
        }))
        .filter((item) => {
          const key = `${item.authType}:${yggdrasilApiUrlKey(item.apiUrl) ?? item.apiUrl}`;
          if (seen.has(key)) return false;
          seen.add(key);
          return true;
        });
      const presets = LOGIN_SOURCES
        .filter((preset) => {
          const key = `${preset.authType}:${yggdrasilApiUrlKey(preset.apiUrl) ?? preset.apiUrl}`;
          if (seen.has(key)) return false;
          seen.add(key);
          return true;
        })
        .map((item) => ({ ...item, sourceKind: "preset" as const }));
      return [...saved, ...fromPlugins, ...presets];
    })()
    : [];
  const droppedSource = droppedApiUrl ? loginSources.find(
    (item) => item.authType === "yggdrasil" && yggdrasilApiUrlKey(item.apiUrl) === yggdrasilApiUrlKey(droppedApiUrl),
  ) : undefined;
  const temporarySource: (LoginSource & { sourceKind: "saved" | "preset" | "plugin" }) | undefined =
    droppedApiUrl && !droppedSource
      ? { id: `drop:${droppedApiUrl}`, apiUrl: droppedApiUrl, name: new URL(droppedApiUrl).hostname, authType: "yggdrasil", sourceKind: "saved" }
      : undefined;
  const loginSource = temporarySource ?? droppedSource ?? loginSources.find((item) => item.id === loginSourceId) ?? loginSources[0];
  const [profiles, setProfiles] = useState<LoginProfile[]>([]);
  const [selectingProfile, setSelectingProfile] = useState(false);
  const [deviceCode, setDeviceCode] = useState<DeviceCode | null>(null);
  const [loginBusy, setLoginBusy] = useState(false);
  const [refreshingId, setRefreshingId] = useState<string | null>(null);
  const [accountAvatars, setAccountAvatars] = useState<Record<string, AvatarInfo>>(() =>
    getAllCachedAccountAvatars(),
  );
  const [deleteTarget, setDeleteTarget] = useState<AccountInfo | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [skinModal, setSkinModal] = useState<{
    account: AccountInfo;
    avatar: AvatarInfo | null;
    cape: string | null;
    loading: boolean;
  } | null>(null);
  const attempt = useRef<LoginAttempt | null>(null);

  const reloadLoginSources = () => {
    setSourceLibrary({ status: "loading" });
    setSourceLoadVersion((version) => version + 1);
  };

  const cancelAddLogin = useCallback((showCancelled = false) => {
    const current = attempt.current;
    attempt.current = null;
    setProfiles([]);
    setSelectingProfile(false);
    setDeviceCode(null);
    setLoginBusy(false);
    if (current?.sessionId) {
      void accounts.cancelLogin(current.sessionId).then(async (session) => {
        if (showCancelled && session.state === "cancelled") {
          notify(current.source === "external" ? t("account.modal.externalCancelled") : t("account.modal.microsoftCancelled"));
        }
        if (session.state === "succeeded") await refreshState();
      }).catch((error: unknown) => notify(errorText(error)));
    }
  }, [notify, refreshState, t]);

  useEffect(() => {
    if (!pendingExternalSource || !overview || offlineBusy || savingSource) return;
    cancelAddLogin();
    onExternalSourceConsumed(pendingExternalSource);
    setSource("external");
    setModalStatus("");
    setExternalAccount("");
    setExternalPassword("");
    setDroppedApiUrl(pendingExternalSource.apiUrl);
    setAddTab("external");
    setAddOpen(true);
    setManageSourcesOpen(false);
  }, [cancelAddLogin, offlineBusy, onExternalSourceConsumed, overview, pendingExternalSource, savingSource]);

  useEffect(() => {
    if (!addOpen || addTab !== "external") return;
    let cancelled = false;
    void accounts.listLoginSources().then(
      (sources) => {
        if (!cancelled) setSourceLibrary({ status: "ready", sources });
      },
      (error: unknown) => {
        if (!cancelled) setSourceLibrary({ status: "error", message: errorText(error) });
      },
    );
    return () => { cancelled = true; };
  }, [addOpen, addTab, sourceLoadVersion]);

  const storeAccountAvatar = (accountId: string, info: AvatarInfo) => {
    setCachedAccountAvatar(accountId, info);
    setAccountAvatars((previous) =>
      previous[accountId]?.image === info.image && previous[accountId]?.fallback === info.fallback
        ? previous
        : { ...previous, [accountId]: info },
    );
  };

  useEffect(() => () => {
    const sessionId = attempt.current?.sessionId;
    attempt.current = null;
    if (sessionId) void accounts.cancelLogin(sessionId).catch(() => {});
  }, []);

  // 将当前激活账号的头像同步写入共享缓存，切走当前账号时不会丢失其皮肤。
  useEffect(() => {
    if (!overview || !accountList || !avatar) return;
    const active = accountList.find((account) => account.id === overview.activeAccountId);
    if (!active) return;
    if (avatar.account !== active.kind || avatar.player !== active.player) return;
    setCachedAccountAvatar(active.id, avatar);
    setAccountAvatars((previous) =>
      previous[active.id]?.image === avatar.image && previous[active.id]?.fallback === avatar.fallback
        ? previous
        : { ...previous, [active.id]: avatar },
    );
  }, [overview, accountList, avatar]);

  // 自动从后端缓存读取尚未缓存头像的账号（包括非当前激活的微软/离线账号）。
  useEffect(() => {
    if (!accountList || accountList.length === 0) return;
    let cancelled = false;
    for (const account of accountList) {
      void loadAccountAvatar(account.id)
        .then((info) => {
          if (!cancelled) {
            setAccountAvatars((previous) =>
              previous[account.id]?.image === info.image && previous[account.id]?.fallback === info.fallback
                ? previous
                : { ...previous, [account.id]: info },
            );
          }
        })
        .catch(() => {});
    }
    return () => {
      cancelled = true;
    };
  }, [accountList]);


  if (!overview || !accountList) {
    return (
      <div className="subpage">
        <div className="empty">{t("account.loading")}</div>
      </div>
    );
  }

  const activeAccount = accountList.find((account) => account.id === overview.activeAccountId) ?? null;

  const openAdd = () => {
    setModalStatus("");
    setOfflinePlayer("");
    setExternalAccount("");
    setDroppedApiUrl(null);
    setSourceLibrary({ status: "loading" });
    setAddTab(source === "all" ? "offline" : source);
    setAddOpen(true);
  };

  const selectAccount = async (account: AccountInfo): Promise<boolean> => {
    notify(t("account.switchingTo", { name: account.player || t("account.thatAccount") }));
    try {
      const result = await accounts.selectAccount(account.id);
      await Promise.all([refreshState(), refreshAvatar()]);
      notify(result.message);
      return true;
    } catch (error) {
      notify(errorText(error));
      return false;
    }
  };

  const forget = async (account: AccountInfo): Promise<boolean> => {
    notify(t("account.removing", { name: account.player || t("account.thatAccount") }));
    try {
      const result = await accounts.forgetAccount(account.id);
      await Promise.all([refreshState(), refreshAvatar()]);
      notify(result.message);
      return true;
    } catch (error) {
      notify(errorText(error));
      return false;
    }
  };

  const confirmDeleteAccount = async (close: () => void) => {
    if (!deleteTarget || deleting) return;
    setDeleting(true);
    try {
      const removed = await forget(deleteTarget);
      if (removed) close();
    } finally {
      setDeleting(false);
    }
  };

  const closeAdd = () => {
    cancelAddLogin(true);
    setAddOpen(false);
    setDroppedApiUrl(null);
    setExternalPassword("");
  };

  const saveDroppedSource = async () => {
    if (!temporarySource || savingSource) return;
    setSavingSource(true);
    setModalStatus("");
    try {
      const { apiUrl, name, authType } = temporarySource;
      const saved = await accounts.addLoginSource({ apiUrl, name, authType });
      setLoginSourceId(saved.id);
      reloadLoginSources();
    } catch (error) {
      setModalStatus(errorText(error));
    } finally {
      setSavingSource(false);
    }
  };

  const login = async (mode: LoginAttempt["source"], close: () => void) => {
    if (attempt.current) return;
    const external = mode === "external";
    const externalSource = external ? loginSource : undefined;
    if (external && !externalSource) return;
    const usesPassword = externalSource?.authType === "yggdrasil";
    if (usesPassword && (!externalAccount.trim() || !externalPassword)) {
      setModalStatus(t("account.modal.fillAccountAndPassword"));
      return;
    }
    const current: LoginAttempt = { source: mode };
    attempt.current = current;
    setLoginBusy(true);
    setModalStatus(
      external
        ? (usesPassword ? t("account.modal.verifyingExternal") : t("account.modal.requestingDeviceCode"))
        : t("account.modal.requestingMicrosoftCode"),
    );
    try {
      let request: Promise<LoginSessionInfo>;
      if (externalSource) {
        const { id: _id, sourceKind: _sourceKind, ...sourceInput } = externalSource;
        request = accounts.startThirdPartyLogin(sourceInput, usesPassword ? externalAccount.trim() : undefined, usesPassword ? externalPassword : undefined);
      } else {
        request = accounts.startLogin("microsoft");
      }
      if (usesPassword) setExternalPassword("");
      let session = await request;
      const sessionId = session.authSessionId;
      if (attempt.current !== current) {
        const cancelled = await accounts.cancelLogin(sessionId);
        if (cancelled.state === "succeeded") await refreshState();
        return;
      }
      current.sessionId = sessionId;
      if (session.state === "awaitingAuthorization") {
        setDeviceCode(session);
        setModalStatus(t("account.modal.waitingBrowserAuth"));
      }
      let showedProfiles = false;
      while (session.state === "awaitingAuthorization" || session.state === "awaitingProfile") {
        if (external && !showedProfiles && session.state === "awaitingProfile") {
          showedProfiles = true;
          setModalStatus("");
          setDeviceCode(null);
          const choices = session.profiles.filter((profile): profile is LoginProfile =>
            typeof profile === "object" && profile !== null
            && "id" in profile && typeof profile.id === "string"
            && "name" in profile && typeof profile.name === "string",
          );
          if (choices.length === 0) throw new Error(t("account.modal.noExternalProfiles"));
          setProfiles(choices);
        }
        await new Promise<void>((resolve) => window.setTimeout(resolve, 3000));
        if (attempt.current !== current) return;
        session = await accounts.getLoginSession(sessionId);
        if (attempt.current !== current) return;
      }

      current.sessionId = undefined;
      setDeviceCode(null);
      setProfiles([]);
      setSelectingProfile(false);
      switch (session.state) {
        case "succeeded":
          try {
            await accounts.selectAccount(session.accountId);
          } finally {
            await Promise.all([refreshState(), refreshAvatar()]);
          }
          if (attempt.current !== current) return;
          setSource(mode);
          notify(external ? t("account.modal.externalAdded") : t("account.modal.microsoftAdded"));
          close();
          break;
        case "failed":
          setModalStatus(session.error.message);
          break;
        case "cancelled":
          setModalStatus(external ? t("account.modal.externalCancelled") : t("account.modal.microsoftCancelled"));
          break;
        case "expired":
          setModalStatus(external ? t("account.modal.externalExpired") : t("account.modal.microsoftExpired"));
          break;
      }
    } catch (error) {
      if (attempt.current !== current) return;
      if (current.sessionId) void accounts.cancelLogin(current.sessionId).catch(() => {});
      setDeviceCode(null);
      setProfiles([]);
      setSelectingProfile(false);
      setModalStatus(errorText(error));
    } finally {
      if (attempt.current === current) {
        attempt.current = null;
        setLoginBusy(false);
      }
    }
  };

  const selectExternalProfile = async (profileId: string) => {
    const current = attempt.current;
    if (!current?.sessionId || selectingProfile) return;
    setSelectingProfile(true);
    setModalStatus(t("account.modal.savingProfile"));
    try {
      await accounts.selectLoginProfile(current.sessionId, profileId);
    } catch (error) {
      if (attempt.current !== current) return;
      setSelectingProfile(false);
      setModalStatus(errorText(error));
    }
  };

  const createOfflineAccount = async (close: () => void) => {
    const trimmed = offlinePlayer.trim();
    if (trimmed.length === 0) {
      setModalStatus(t("account.modal.offlineNameRequired"));
      return;
    }
    if (offlineBusy) return;
    setOfflineBusy(true);
    setModalStatus(t("account.modal.offlineCreatingStatus"));
    try {
      const result = await accounts.addOfflineAccount(trimmed);
      await Promise.all([refreshState(), refreshAvatar()]);
      setSource("offline");
      notify(result.message);
      close();
    } catch (error) {
      setModalStatus(errorText(error));
    } finally {
      setOfflineBusy(false);
    }
  };

  const chooseSkin = async () => {
    try {
      const path = await pickFile({ title: t("account.chooseLocalSkinTitle") });
      if (path) await applySkin(path);
    } catch (error) {
      notify(errorText(error));
    }
  };

  const applySkin = async (path: string) => {
    notify(t("account.applyingSkin"));
    try {
      const updated = await accounts.setOfflineSkin(path);
      await refreshAvatar();
      setSkinModal((previous) =>
        previous && previous.account.kind === "offline"
          ? { ...previous, avatar: updated, loading: false }
          : previous,
      );
      setAccountAvatars((previous) => {
        const next = { ...previous };
        for (const item of accountList) {
          if (item.kind === "offline") {
            setCachedAccountAvatar(item.id, updated);
            next[item.id] = updated;
          }
        }
        return next;
      });
      notify(path.length === 0 ? t("account.skinReset") : t("account.skinApplied"));
    } catch (error) {
      notify(errorText(error));
    }
  };

  const copyUuid = async (account: AccountInfo) => {
    const uuid = resolveAccountUuid(account);
    if (!uuid) {
      notify(t("account.noCopyableUuid"));
      return;
    }
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(uuid);
      } else {
        const textarea = document.createElement("textarea");
        textarea.value = uuid;
        textarea.style.position = "fixed";
        textarea.style.opacity = "0";
        document.body.appendChild(textarea);
        textarea.select();
        document.execCommand("copy");
        document.body.removeChild(textarea);
      }
      notify(t("account.uuidCopied", { uuid }));
    } catch {
      notify(t("account.clipboardFailed"));
    }
  };

  const refreshAccountSkin = async (account: AccountInfo) => {
    if (refreshingId) return;
    setRefreshingId(account.id);
    try {
      const updated = await accounts.readAvatar({ accountId: account.id, refresh: true });
      const updatedCape =
        account.kind === "microsoft"
          ? await accounts.readCape(account.id).catch(() => null)
          : null;
      storeAccountAvatar(account.id, updated);
      if (account.id === activeAccount?.id) {
        await refreshAvatar();
      }
      setSkinModal((previous) =>
        previous && previous.account.id === account.id
          ? { ...previous, avatar: updated, cape: updatedCape, loading: false }
          : previous,
      );
      notify(updated.fallback ? t("account.skinFallbackUsed") : t("account.skinRefreshed"));
    } catch (error) {
      notify(errorText(error));
    } finally {
      setRefreshingId(null);
    }
  };

  const openSkinModal = async (account: AccountInfo) => {
    const initial =
      accountAvatars[account.id] ?? (account.id === activeAccount?.id ? avatar : null);
    setSkinModal({ account, avatar: initial, cape: null, loading: !initial });
    try {
      const [latest, cape] = await Promise.all([
        accounts.readAvatar({ accountId: account.id }),
        account.kind === "microsoft"
          ? accounts.readCape(account.id).catch(() => null)
          : Promise.resolve(null),
      ]);
      storeAccountAvatar(account.id, latest);
      setSkinModal((previous) =>
        previous && previous.account.id === account.id
          ? { ...previous, avatar: latest, cape, loading: false }
          : previous,
      );
    } catch {
      setSkinModal((previous) =>
        previous && previous.account.id === account.id
          ? { ...previous, loading: false }
          : previous,
      );
    }
  };

  const currentSource = source;

  return (
    <>
      <SplitPage
        title={t("account.title")}
        navLabel={t("account.navLabel")}
        groups={navGroups}
        active={source}
        onSelect={(key) => {
          if (isAccountSource(key)) setSource(key);
        }}
        contentClassName="account-scroll"
      >
        {(shown) => {
          const shownSource = isAccountSource(shown) ? shown : currentSource;
          const list = accountList.filter((account) => shownSource === "all" || account.kind === shownSource);
          const empty = shownSource === "all" ? t("account.emptyAll") : t("account.emptyCategory");
          return (
            <div className="account-page">
              <header className="account-head">
                <div className="account-head-copy">
                  <h2 className="h2">{sourceLabel(shownSource)}</h2>
                  <span className="muted">{t("account.count", { count: list.length })}</span>
                </div>
                <div className="account-head-actions">
                  <div className="account-view-toggle" role="group" aria-label={t("account.viewModeAria")}>
                    <button
                      type="button"
                      className={view === "grid" ? "is-active" : ""}
                      aria-pressed={view === "grid"}
                      onClick={() => setView("grid")}
                    >
                      {t("account.viewGrid")}
                    </button>
                    <button
                      type="button"
                      className={view === "list" ? "is-active" : ""}
                      aria-pressed={view === "list"}
                      onClick={() => setView("list")}
                    >
                      {t("account.viewList")}
                    </button>
                  </div>
                  <button type="button" className="btn primary" onClick={openAdd}>
                    {t("account.addAccountBtn")}
                  </button>
                </div>
              </header>

              {list.length === 0 ? (
                <div className="empty account-empty">
                  <span>{empty}</span>
                  <button type="button" className="btn ghost" onClick={openAdd}>
                    {t("account.addAccount")}
                  </button>
                </div>
              ) : (
                <div className={`account-list is-${view}`}>
                  {list.map((account) => {
                    const isActive = account.id === activeAccount?.id;
                    const cardAvatar = accountAvatars[account.id] ?? (isActive ? avatar : null);
                    const isRefreshing = refreshingId === account.id;
                    return (
                      <article
                        key={account.id}
                        role="button"
                        tabIndex={0}
                        aria-pressed={isActive}
                        className={`card account-card${isActive ? " is-active" : ""}`}
                        onClick={() => {
                          if (!isActive) void selectAccount(account);
                        }}
                        onKeyDown={(event) => {
                          if (event.target !== event.currentTarget) return;
                          if (event.key === "Enter" || event.key === " ") {
                            event.preventDefault();
                            if (!isActive) void selectAccount(account);
                          }
                        }}
                      >
                        <div className="account-card-top">
                          <SkinAvatar
                            className="account-card-avatar"
                            skin={cardAvatar?.image}
                            fallback={cardAvatar ? cardAvatar.fallback : true}
                            seed={account.id || account.player}
                          />
                          {isActive ? <span className="account-card-current">{t("account.currentBadge")}</span> : null}
                        </div>
                        <div className="account-card-info">
                          <span className="account-card-name">{account.player || t("account.unnamed")}</span>
                          <span className="muted">{modeLabel(account.kind)}</span>
                        </div>
                        <div className="account-card-actions" onClick={(event) => event.stopPropagation()}>
                          <div className="account-card-icon-actions">
                            {account.kind === "microsoft" ? (
                              <>
                                <button
                                  type="button"
                                  className={`account-icon-btn${isRefreshing ? " is-spinning" : ""}`}
                                  data-tip={t("account.refreshSkin")}
                                  aria-label={t("account.refreshSkin")}
                                  disabled={refreshingId !== null}
                                  onClick={() => void refreshAccountSkin(account)}
                                >
                                  <SvgIcon src={refreshIcon} />
                                </button>
                                <button
                                  type="button"
                                  className="account-icon-btn"
                                  data-tip={t("account.copyUuid")}
                                  aria-label={t("account.copyUuid")}
                                  onClick={() => void copyUuid(account)}
                                >
                                  <SvgIcon src={copyIcon} />
                                </button>
                                <button
                                  type="button"
                                  className="account-icon-btn"
                                  data-tip={t("account.viewSkin")}
                                  aria-label={t("account.viewSkin")}
                                  onClick={() => void openSkinModal(account)}
                                >
                                  <SvgIcon src={eyeIcon} />
                                </button>
                              </>
                            ) : null}
                            {account.kind === "offline" ? (
                              <>
                                <button
                                  type="button"
                                  className="account-icon-btn"
                                  data-tip={t("account.copyUuid")}
                                  aria-label={t("account.copyUuid")}
                                  onClick={() => void copyUuid(account)}
                                >
                                  <SvgIcon src={copyIcon} />
                                </button>
                                <button
                                  type="button"
                                  className="account-icon-btn"
                                  data-tip={t("account.manageSkin")}
                                  aria-label={t("account.manageSkin")}
                                  onClick={() => void openSkinModal(account)}
                                >
                                  <SvgIcon src={shirtIcon} />
                                </button>
                              </>
                            ) : null}
                            <button
                              type="button"
                              className="account-icon-btn is-danger"
                              data-tip={t("account.deleteAccount")}
                              aria-label={t("account.deleteAccount")}
                              onClick={() => setDeleteTarget(account)}
                            >
                              <SvgIcon src={trashIcon} />
                            </button>
                          </div>
                        </div>
                      </article>
                    );
                  })}
                </div>
              )}
            </div>
          );
        }}
      </SplitPage>

      {addOpen && !manageSourcesOpen ? (
        <Modal width={460} onClose={closeAdd}>
          {(close) => (
            <div className="account-add-modal">
              <div className="account-add-head">
                <h2 className="account-add-heading">
                  {deviceCode
                    ? (addTab === "external" ? t("account.modal.externalDeviceTitle") : t("account.modal.microsoftDeviceTitle"))
                    : t("account.addAccount")}
                </h2>
                <button
                  type="button"
                  className="account-add-close"
                  aria-label={t("common.close")}
                  onClick={() => close()}
                >
                  <SvgIcon src={closeIcon} />
                </button>
              </div>

              {deviceCode ? (
                <section className="account-add-panel">
                  <p className="muted">{t("account.modal.deviceCodeHint")}</p>
                  <p className="account-add-code">
                    <strong><code>{deviceCode.userCode}</code></strong>
                  </p>
                  <div className="account-add-actions">
                    <button
                      type="button"
                      className="btn ghost"
                      onClick={() => {
                        void Promise.resolve()
                          .then(() => navigator.clipboard.writeText(deviceCode.userCode))
                          .then(() => notify(t("account.modal.deviceCodeCopied")))
                          .catch(() => notify(t("account.modal.deviceCodeCopyFailed")));
                      }}
                    >
                      {t("account.modal.copyDeviceCode")}
                    </button>
                    <button
                      type="button"
                      className="btn primary"
                      onClick={() => {
                        void openExternalUrl(deviceCode.authorizationUrl)
                          .then((opened) => {
                            if (!opened) notify(t("account.modal.openBrowserFailed"));
                          })
                          .catch((error: unknown) => notify(errorText(error)));
                      }}
                    >
                      {t("account.modal.openBrowser")}
                    </button>
                  </div>
                </section>
              ) : profiles.length > 0 ? (
                <section className="account-add-panel" aria-label={t("account.modal.selectProfileAria")}>
                  <p>{t("account.modal.selectProfileHint")}</p>
                  {profiles.map((profile) => (
                    <button
                      key={profile.id}
                      type="button"
                      className="btn ghost"
                      disabled={selectingProfile}
                      onClick={() => void selectExternalProfile(profile.id)}
                    >
                      {profile.name}
                    </button>
                  ))}
                </section>
              ) : (
                <div className="account-add-form">
                  <div className="account-add-field">
                    <span className="account-add-label">{t("account.modal.accountType")}</span>
                    <div className="account-add-tabs" role="tablist" aria-label={t("account.modal.accountType")}>
                      {ADD_TABS.map((tab) => (
                        <button
                          key={tab.key}
                          type="button"
                          role="tab"
                          aria-selected={addTab === tab.key}
                          className={`account-add-tab${addTab === tab.key ? " is-active" : ""}`}
                          disabled={loginBusy}
                          onClick={() => {
                            if (tab.key === "external" && addTab !== "external") {
                              setSourceLibrary({ status: "loading" });
                              setExternalAccount("");
                              setExternalPassword("");
                            }
                            setAddTab(tab.key);
                            setModalStatus("");
                          }}
                        >
                          <SvgIcon src={tab.icon} />
                          <span>{t(tab.labelKey)}</span>
                        </button>
                      ))}
                    </div>
                  </div>

                  {addTab === "offline" ? (
                    <section className="account-add-panel" role="tabpanel">
                      <div className="account-add-field">
                        <label className="account-add-label" htmlFor="offline-account-name">
                          {t("account.modal.offlineNameLabel")} <span className="account-add-required">*</span>
                        </label>
                        <AppInput
                          id="offline-account-name"
                          placeholder={t("account.modal.offlineNamePlaceholder")}
                          value={offlinePlayer}
                          maxLength={16}
                          autoFocus
                          onChange={(event) => setOfflinePlayer(event.target.value)}
                          onKeyDown={(event) => {
                            if (event.key === "Enter") {
                              event.preventDefault();
                              void createOfflineAccount(close);
                            }
                          }}
                        />
                      </div>
                      <p className="muted">{t("account.modal.offlineHint")}</p>
                      <div className="account-add-actions">
                        <button
                          type="button"
                          className="btn primary"
                          disabled={loginBusy || offlineBusy}
                          onClick={() => void createOfflineAccount(close)}
                        >
                          {offlineBusy ? t("account.modal.offlineCreating") : t("account.modal.offlineAddBtn")}
                        </button>
                      </div>
                    </section>
                  ) : null}

                  {addTab === "microsoft" ? (
                    <section className="account-add-panel" role="tabpanel">
                      <p className="muted">{t("account.modal.microsoftHint")}</p>
                      <div className="account-add-actions">
                        <button
                          type="button"
                          className="btn primary"
                          disabled={loginBusy}
                          onClick={() => void login("microsoft", close)}
                        >
                          {loginBusy ? t("account.modal.requestingDeviceCode") : t("account.modal.signInMicrosoft")}
                        </button>
                      </div>
                    </section>
                  ) : null}

                  {addTab === "external" ? (
                    <section className="account-add-panel" role="tabpanel">
                      <div className="account-add-head">
                        <label className="account-add-label" htmlFor={loginSource ? "external-login-source" : undefined}>
                          {t("account.modal.loginSource")}
                        </label>
                        <button
                          type="button"
                          className="btn ghost"
                          disabled={loginBusy}
                          onClick={() => {
                            setExternalAccount("");
                            setExternalPassword("");
                            setModalStatus("");
                            setManageSourcesOpen(true);
                          }}
                        >
                          {t("account.modal.manageSources")}
                        </button>
                      </div>
                      {sourceLibrary.status === "loading" ? <p className="muted" role="status">{t("account.modal.loadingSources")}</p> : null}
                      {sourceLibrary.status === "error" ? (
                        <>
                          <p className="status" role="alert">{t("account.modal.loadSourcesFailed", { message: sourceLibrary.message })}</p>
                          <div className="account-add-actions">
                            <button type="button" className="btn ghost" onClick={reloadLoginSources}>{t("common.retry")}</button>
                          </div>
                        </>
                      ) : null}
                      {loginSource ? (
                        <div className="login-source-picker-row">
                          <AppSelect
                            id="external-login-source"
                            aria-label={t("account.modal.loginSource")}
                            value={loginSource.id}
                            disabled={loginBusy || savingSource}
                            onChange={(event) => {
                              setLoginSourceId(event.target.value);
                              setDroppedApiUrl(null);
                              setExternalAccount("");
                              setExternalPassword("");
                              setModalStatus("");
                            }}
                          >
                            {[...(temporarySource ? [temporarySource] : []), ...loginSources].map((item) => (
                              <option key={item.id} value={item.id} data-sublabel={item.apiUrl}>
                                {item.name}
                                {item.id === temporarySource?.id
                                  ? t("account.modal.tagTemporary")
                                  : item.sourceKind === "preset"
                                    ? t("account.modal.tagPreset")
                                    : item.sourceKind === "plugin"
                                      ? t("account.modal.tagPlugin")
                                      : ""}
                              </option>
                            ))}
                          </AppSelect>
                          <button
                            type="button"
                            className="btn ghost login-source-alias-btn"
                            disabled={loginBusy || savingSource || sourceLibrary.status === "loading"}
                            onClick={() => {
                              if (temporarySource) {
                                void saveDroppedSource();
                                return;
                              }
                              setExternalAccount("");
                              setExternalPassword("");
                              setModalStatus("");
                              setManageSourcesOpen(true);
                            }}
                          >
                            {temporarySource ? t("account.modal.saveSource") : t("account.modal.setAlias")}
                          </button>
                        </div>
                      ) : null}
                      {droppedApiUrl ? <p className="muted" style={{ overflowWrap: "anywhere" }}>{droppedApiUrl}</p> : null}
                      {loginSource?.authType === "yggdrasil" ? (
                        <>
                          <AppInput
                            aria-label={t("account.modal.externalAccountLabel")}
                            placeholder={t("account.modal.externalAccountPlaceholder")}
                            autoComplete="username"
                            value={externalAccount}
                            disabled={loginBusy}
                            onChange={(event) => setExternalAccount(event.target.value)}
                          />
                          <AppInput
                            aria-label={t("account.modal.passwordLabel")}
                            type="password"
                            placeholder={t("account.modal.passwordPlaceholder")}
                            autoComplete="current-password"
                            value={externalPassword}
                            disabled={loginBusy}
                            onChange={(event) => setExternalPassword(event.target.value)}
                          />
                        </>
                      ) : null}
                      <div className="account-add-actions">
                        <button
                          type="button"
                          className="btn primary"
                          disabled={loginBusy || savingSource || !loginSource}
                          onClick={() => void login("external", close)}
                        >
                          {loginSource?.authType === "oauth" ? t("account.modal.getDeviceCode") : t("account.modal.signIn")}
                        </button>
                      </div>
                    </section>
                  ) : null}
                </div>
              )}

              {modalStatus ? <p className="status">{modalStatus}</p> : null}
            </div>
          )}
        </Modal>
      ) : null}

      {manageSourcesOpen ? (
        <LoginSourceManager
          library={sourceLibrary}
          onReload={reloadLoginSources}
          onClose={() => setManageSourcesOpen(false)}
        />
      ) : null}

      {deleteTarget ? (
        <Modal
          title={t("account.deleteModal.title")}
          width={380}
          onClose={() => {
            if (!deleting) setDeleteTarget(null);
          }}
          footer={(close) => (
            <>
              <button
                type="button"
                className="btn ghost"
                disabled={deleting}
                onClick={() => close()}
              >
                {t("common.cancel")}
              </button>
              <button
                type="button"
                className="btn account-delete-confirm"
                disabled={deleting}
                onClick={() => void confirmDeleteAccount(close)}
              >
                {deleting ? t("account.deleteModal.deleting") : t("account.deleteModal.confirm")}
              </button>
            </>
          )}
        >
          <p className="account-delete-copy">
            {deleteTarget.kind === "offline"
              ? t("account.deleteModal.offlineBody", { name: deleteTarget.player || t("account.unnamed") })
              : t("account.deleteModal.onlineBody", { name: deleteTarget.player || t("account.unnamed") })}
          </p>
        </Modal>
      ) : null}

      {skinModal ? (
        <SkinPreviewModal
          title={skinModal.account.kind === "offline" ? t("account.manageSkin") : t("account.viewSkin")}
          playerName={skinModal.account.player || t("account.unnamed")}
          skin={skinModal.avatar?.image}
          cape={skinModal.cape}
          fallback={skinModal.avatar ? skinModal.avatar.fallback : true}
          seed={skinModal.account.id || skinModal.account.player}
          loading={skinModal.loading}
          manageable={skinModal.account.kind === "offline"}
          onChooseSkin={skinModal.account.kind === "offline" ? chooseSkin : undefined}
          onClearSkin={skinModal.account.kind === "offline" ? () => applySkin("") : undefined}
          onClose={() => setSkinModal(null)}
        />
      ) : null}
    </>
  );
}
