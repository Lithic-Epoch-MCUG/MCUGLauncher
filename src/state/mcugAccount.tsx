import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  getMcugAccount,
  listMcugFriends,
  reportMcugPresence,
  type McugAccountInfo,
  type McugFriendsSnapshotInfo,
} from "../api/commands/mcugAuth";
import { useI18n } from "../i18n";
import { useToast } from "../shell/toast";
import { useLauncher } from "./launcher";

const HEARTBEAT_INTERVAL_MS = 60_000;
const FRIENDS_POLL_INTERVAL_MS = 45_000;

const EMPTY_FRIENDS: McugFriendsSnapshotInfo = {
  friends: [],
  incoming: [],
  outgoing: [],
  blocked: [],
};

export function isMcugAdminRole(role: string | undefined | null): boolean {
  const upper = (role ?? "").trim().toUpperCase();
  return upper === "ADMIN" || upper === "SUPER_ADMIN" || upper === "OWNER";
}

export interface ActiveGamePresence {
  serverName: string;
  gameVersion: string;
}

interface McugAccountContextValue {
  user: McugAccountInfo | null;
  isAdmin: boolean;
  activeGame: ActiveGamePresence | null;
  friends: McugFriendsSnapshotInfo;
  friendsLoading: boolean;
  modalOpen: boolean;
  openAccountModal: () => void;
  closeAccountModal: () => void;
  setUser: (user: McugAccountInfo | null) => void;
  refreshAccount: (silent?: boolean) => Promise<McugAccountInfo | null>;
  refreshFriends: (silent?: boolean) => Promise<McugFriendsSnapshotInfo | null>;
  clearOnUnauthorized: () => void;
}

const McugAccountContext = createContext<McugAccountContextValue | null>(null);

export function McugAccountProvider({ children }: { children: ReactNode }) {
  const { t } = useI18n();
  const { notify } = useToast();
  const { games, instances } = useLauncher();

  const [user, setUserState] = useState<McugAccountInfo | null>(null);
  const [friends, setFriends] = useState<McugFriendsSnapshotInfo>(EMPTY_FRIENDS);
  const [friendsLoading, setFriendsLoading] = useState(false);
  const [modalOpen, setModalOpen] = useState(false);

  const activeGame = useMemo<ActiveGamePresence | null>(() => {
    const running = games.find(
      (game) => game.status === "running" || game.status === "starting",
    );
    if (!running) return null;
    const inst = instances?.items.find((item) => item.id === running.instanceId);
    return {
      serverName: inst?.displayName || inst?.name || "",
      gameVersion: inst?.minecraft || "",
    };
  }, [games, instances]);

  const activeGameRef = useRef(activeGame);
  activeGameRef.current = activeGame;

  const setUser = useCallback((next: McugAccountInfo | null) => {
    setUserState(next);
    if (!next) {
      setFriends(EMPTY_FRIENDS);
    }
  }, []);

  const clearOnUnauthorized = useCallback(() => {
    setUserState(null);
    setFriends(EMPTY_FRIENDS);
  }, []);

  const refreshFriends = useCallback(
    async (silent = false): Promise<McugFriendsSnapshotInfo | null> => {
      if (!silent) setFriendsLoading(true);
      try {
        const snapshot = await listMcugFriends();
        setFriends(snapshot);
        return snapshot;
      } catch (error) {
        const code = (error as { code?: string } | null)?.code;
        if (code === "AUTH_REQUIRED") {
          setUserState(null);
          setFriends(EMPTY_FRIENDS);
          if (!silent) notify(t("mcugAuth.sessionExpired"));
        } else if (!silent) {
          notify(error instanceof Error ? error.message : String(error));
        }
        return null;
      } finally {
        if (!silent) setFriendsLoading(false);
      }
    },
    [notify, t],
  );

  const refreshAccount = useCallback(
    async (silent = false): Promise<McugAccountInfo | null> => {
      try {
        const fresh = await getMcugAccount(true);
        if (fresh.loggedIn && fresh.user) {
          setUserState(fresh.user);
          return fresh.user;
        }
        setUserState(null);
        setFriends(EMPTY_FRIENDS);
        if (fresh.expired) {
          notify(t("mcugAuth.sessionExpired"));
        }
        return null;
      } catch (error) {
        if (!silent) {
          notify(error instanceof Error ? error.message : String(error));
        }
        return null;
      }
    },
    [notify, t],
  );

  // 启动时先读本地缓存秒显头像，再静默请求 /v1/auth/me 同步资料或检测失效
  useEffect(() => {
    let alive = true;
    void (async () => {
      try {
        const cached = await getMcugAccount(false);
        if (!alive) return;
        if (cached.loggedIn && cached.user) {
          setUserState(cached.user);
        }
        if (cached.loggedIn) {
          const fresh = await getMcugAccount(true);
          if (!alive) return;
          if (fresh.loggedIn && fresh.user) {
            setUserState(fresh.user);
          } else {
            setUserState(null);
            setFriends(EMPTY_FRIENDS);
            if (fresh.expired) {
              notify(t("mcugAuth.sessionExpired"));
            }
          }
        }
      } catch {
        // 静默忽略启动期网络异常
      }
    })();
    return () => {
      alive = false;
    };
  }, [notify, t]);

  const sendPresenceNow = useCallback(() => {
    const playing = activeGameRef.current;
    if (playing) {
      void reportMcugPresence(
        "PLAYING",
        playing.serverName || undefined,
        playing.gameVersion || undefined,
      ).catch(() => undefined);
    } else {
      void reportMcugPresence("ONLINE").catch(() => undefined);
    }
  }, []);

  // 登录后每 60 秒心跳上报一次，并在游戏启动/退出瞬间立即上报
  useEffect(() => {
    if (!user) return;
    sendPresenceNow();
    const timer = window.setInterval(sendPresenceNow, HEARTBEAT_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [user?.id, activeGame?.serverName, activeGame?.gameVersion, sendPresenceNow]);

  // 登录后拉取好友列表，并定期静默刷新好友实时在线/游玩状态
  useEffect(() => {
    if (!user) return;
    void refreshFriends(true);
    const timer = window.setInterval(() => {
      void refreshFriends(true);
    }, FRIENDS_POLL_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [user?.id, refreshFriends]);

  const openAccountModal = useCallback(() => setModalOpen(true), []);
  const closeAccountModal = useCallback(() => setModalOpen(false), []);

  const value = useMemo<McugAccountContextValue>(
    () => ({
      user,
      isAdmin: isMcugAdminRole(user?.role),
      activeGame,
      friends,
      friendsLoading,
      modalOpen,
      openAccountModal,
      closeAccountModal,
      setUser,
      refreshAccount,
      refreshFriends,
      clearOnUnauthorized,
    }),
    [
      user,
      activeGame,
      friends,
      friendsLoading,
      modalOpen,
      openAccountModal,
      closeAccountModal,
      setUser,
      refreshAccount,
      refreshFriends,
      clearOnUnauthorized,
    ],
  );

  return (
    <McugAccountContext.Provider value={value}>
      {children}
    </McugAccountContext.Provider>
  );
}

export function useMcugAccount(): McugAccountContextValue {
  const ctx = useContext(McugAccountContext);
  if (!ctx) {
    throw new Error("useMcugAccount must be used within McugAccountProvider");
  }
  return ctx;
}
