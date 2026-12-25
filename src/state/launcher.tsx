import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import * as accountCommands from "../api/commands/accounts";
import * as communityCommands from "../api/commands/community";
import * as gameCommands from "../api/commands/games";
import * as stateCommands from "../api/commands/state";
import * as taskCommands from "../api/commands/tasks";
import { backendAvailable } from "../api/invoke";
import { translate } from "../i18n";
import { useToast } from "../shell/toast";
import type {
  AccountInfo,
  AvatarInfo,
  CommunityData,
  FavoriteInfo,
  GameSessionInfo,
  InstanceCatalogInfo,
  LauncherOverview,
  ModInfo,
  ResourceKeyInfo,
  ResourceSnapshot,
  SavedServerInfo,
  SettingsInfo,
  TaskInfo,
} from "../types/launcher";

type LoadStatus = "idle" | "loading" | "ready" | "error";

interface ResourceLoadState {
  status: LoadStatus;
  refreshing: boolean;
  error: string;
}

type CoreResource = "overview" | "settings" | "accounts" | "instances" | "mods" | "servers" | "bookmarks";
type RuntimeResource = "tasks" | "games" | "community" | "avatar";
type ResourceKey = CoreResource | RuntimeResource;
type ResourceStatus = Record<ResourceKey, ResourceLoadState>;
export type ResourceVersion = { epoch: string; revision: number };

const TERMINAL_TASK_STATUSES = new Set(["succeeded", "failed", "cancelled"]);

export interface LauncherCoreStore {
  overview: LauncherOverview | null;
  settings: SettingsInfo | null;
  accounts: AccountInfo[] | null;
  instances: InstanceCatalogInfo | null;
  mods: ModInfo[] | null;
  servers: SavedServerInfo[] | null;
  bookmarks: FavoriteInfo[] | null;
  stateEpoch: string;
  resourceVersions: Partial<Record<ResourceKey, ResourceVersion>>;
  community: CommunityData | null;
  avatar: AvatarInfo | null;
  ready: boolean;
  error: string;
  resourceStatus: Partial<ResourceStatus>;
  refreshState: () => Promise<void>;
  refreshSettingsResources: (changed: readonly ResourceKeyInfo[]) => Promise<void>;
  refreshTasks: () => Promise<void>;
  refreshGames: () => Promise<void>;
  refreshCommunity: () => Promise<void>;
  refreshAvatar: () => Promise<void>;
}

export interface LauncherRuntimeStore {
  tasks: TaskInfo[];
  games: GameSessionInfo[];
  refreshTasks: () => Promise<void>;
  refreshGames: () => Promise<void>;
}

export type LauncherStore = LauncherCoreStore & LauncherRuntimeStore;

const LauncherCoreContext = createContext<LauncherCoreStore | null>(null);
const LauncherRuntimeContext = createContext<LauncherRuntimeStore | null>(null);

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function terminalTaskSignature(items: readonly TaskInfo[]): string {
  return items
    .filter((item) => TERMINAL_TASK_STATUSES.has(item.status))
    .map((item) => `${item.id}:${item.status}`)
    .sort()
    .join("|");
}

/**
 * 命令驱动的状态容器：所有数据来自 Tauri 命令。
 * 将低频核心状态（LauncherCoreContext）与高频轮询状态（LauncherRuntimeContext）隔离，
 * 避免后台任务进度轮询触发无关页面重渲染。
 */
export function LauncherProvider({ children }: { children: ReactNode }) {
  const { notify } = useToast();
  const [overview, setOverview] = useState<LauncherOverview | null>(null);
  const [settings, setSettings] = useState<SettingsInfo | null>(null);
  const [accounts, setAccounts] = useState<AccountInfo[] | null>(null);
  const [instances, setInstances] = useState<InstanceCatalogInfo | null>(null);
  const [mods, setMods] = useState<ModInfo[] | null>(null);
  const [servers, setServers] = useState<SavedServerInfo[] | null>(null);
  const [bookmarks, setBookmarks] = useState<FavoriteInfo[] | null>(null);
  const [stateEpoch, setStateEpoch] = useState("");
  const epochRef = useRef("");
  const resourceVersions = useRef<Partial<Record<ResourceKey, { epoch: string; revision: number }>>>({});
  const [tasks, setTasks] = useState<TaskInfo[]>([]);
  const [games, setGames] = useState<GameSessionInfo[]>([]);
  const [community, setCommunity] = useState<CommunityData | null>(null);
  const [avatar, setAvatar] = useState<AvatarInfo | null>(null);
  const mounted = useRef(true);
  const requests = useRef<Partial<Record<ResourceKey, number>>>({});
  const lastTerminalTasksRef = useRef<string | null>(null);
  const [ready, setReady] = useState(false);
  const [error, setError] = useState("");
  const [resourceStatus, setResourceStatus] = useState<Partial<ResourceStatus>>({});

  const markStatus = useCallback((key: ResourceKey, next: ResourceLoadState) => {
    setResourceStatus((previous) => {
      const current = previous[key];
      if (
        current &&
        current.status === next.status &&
        current.refreshing === next.refreshing &&
        current.error === next.error
      ) {
        return previous;
      }
      return { ...previous, [key]: next };
    });
  }, []);

  const resetForEpoch = useCallback((epoch: string) => {
    if (epochRef.current === epoch) return;
    const hadPreviousEpoch = epochRef.current.length > 0;
    epochRef.current = epoch;
    resourceVersions.current = {};
    lastTerminalTasksRef.current = null;
    setResourceStatus({});
    setOverview(null);
    setSettings(null);
    setAccounts(null);
    setInstances(null);
    setMods(null);
    setServers(null);
    setBookmarks(null);
    setTasks([]);
    setGames([]);
    setCommunity(null);
    if (hadPreviousEpoch) {
      setAvatar(null);
    }
    setStateEpoch(epoch);
  }, []);

  const receiveSnapshot = useCallback(<T,>(
    key: ResourceKey,
    next: ResourceSnapshot<T>,
    apply: (value: T) => void,
    silent = false,
  ): boolean => {
    resetForEpoch(next.epoch);
    const current = resourceVersions.current[key];
    if (current && current.epoch === next.epoch && next.revision < current.revision) return false;
    if (silent && current && current.epoch === next.epoch && next.revision === current.revision) return false;
    resourceVersions.current[key] = { epoch: next.epoch, revision: next.revision };
    apply(next.data);
    markStatus(key, { status: "ready", refreshing: false, error: "" });
    return true;
  }, [markStatus, resetForEpoch]);

  const loadCore = useCallback(async <T,>(
    key: CoreResource,
    loader: () => Promise<ResourceSnapshot<T>>,
    apply: (value: T) => void,
  ): Promise<ResourceSnapshot<T> | null> => {
    const sequence = (requests.current[key] ?? 0) + 1;
    requests.current[key] = sequence;
    setResourceStatus((previous) => ({
      ...previous,
      [key]: { status: previous[key]?.status === "ready" ? "ready" : "loading", refreshing: true, error: "" },
    }));
    try {
      const next = await loader();
      if (!mounted.current || requests.current[key] !== sequence) return null;
      receiveSnapshot(key, next, apply);
      return next;
    } catch (failure) {
      const message = messageOf(failure);
      if (mounted.current) {
        markStatus(key, { status: "error", refreshing: false, error: message });
        notify(message);
      }
      return null;
    }
  }, [markStatus, notify, receiveSnapshot]);

  const refreshSettings = useCallback(
    () => loadCore("settings", stateCommands.getSettings, setSettings),
    [loadCore],
  );
  const refreshAccounts = useCallback(
    () => loadCore("accounts", stateCommands.listAccounts, setAccounts),
    [loadCore],
  );

  const refreshState = useCallback(async () => {
    const nextOverview = await loadCore(
      "overview",
      stateCommands.getOverview,
      setOverview,
    );
    const instanceId = nextOverview?.data.selectedInstanceId ?? null;
    await Promise.allSettled([
      refreshSettings(),
      refreshAccounts(),
      loadCore("instances", stateCommands.listInstances, setInstances),
      loadCore("servers", stateCommands.listServers, setServers),
      loadCore("bookmarks", stateCommands.listBookmarks, setBookmarks),
      instanceId
        ? loadCore("mods", () => stateCommands.listInstanceMods(instanceId), setMods)
        : Promise.resolve(null).then(() => setMods([])),
    ]);
  }, [loadCore, refreshSettings, refreshAccounts]);

  const fetchTasks = useCallback(async (silent = false): Promise<TaskInfo[] | null> => {
    const sequence = (requests.current.tasks ?? 0) + 1;
    requests.current.tasks = sequence;
    if (!silent) {
      setResourceStatus((previous) => ({
        ...previous,
        tasks: { status: previous.tasks?.status === "ready" ? "ready" : "loading", refreshing: true, error: "" },
      }));
    }
    try {
      const next = await taskCommands.listTasks();
      if (mounted.current && requests.current.tasks === sequence) {
        receiveSnapshot("tasks", next, setTasks, silent);
        return next.data;
      }
      return null;
    } catch (failure) {
      if (mounted.current) {
        const message = messageOf(failure);
        markStatus("tasks", { status: "error", refreshing: false, error: message });
        if (!silent) notify(message);
      }
      return null;
    }
  }, [markStatus, notify, receiveSnapshot]);

  const fetchGames = useCallback(async (silent = false) => {
    const sequence = (requests.current.games ?? 0) + 1;
    requests.current.games = sequence;
    if (!silent) {
      setResourceStatus((previous) => ({
        ...previous,
        games: { status: previous.games?.status === "ready" ? "ready" : "loading", refreshing: true, error: "" },
      }));
    }
    try {
      const next = await gameCommands.listGameSessions();
      if (mounted.current && requests.current.games === sequence) {
        receiveSnapshot("games", next, setGames, silent);
      }
    } catch (failure) {
      if (mounted.current) {
        const message = messageOf(failure);
        markStatus("games", { status: "error", refreshing: false, error: message });
        if (!silent) notify(message);
      }
    }
  }, [markStatus, notify, receiveSnapshot]);

  const refreshTasks = useCallback(async () => {
    await fetchTasks(false);
  }, [fetchTasks]);

  const refreshGames = useCallback(async () => {
    await fetchGames(false);
  }, [fetchGames]);

  const refreshCommunity = useCallback(async () => {
    const sequence = (requests.current.community ?? 0) + 1;
    requests.current.community = sequence;
    setResourceStatus((previous) => ({
      ...previous,
      community: { status: previous.community?.status === "ready" ? "ready" : "loading", refreshing: true, error: "" },
    }));
    try {
      const next = await communityCommands.refreshCommunity();
      if (mounted.current && requests.current.community === sequence) {
        receiveSnapshot("community", next, setCommunity);
      }
    } catch (failure) {
      if (mounted.current) {
        const message = messageOf(failure);
        markStatus("community", { status: "error", refreshing: false, error: message });
        notify(message);
      }
    }
  }, [markStatus, notify, receiveSnapshot]);

  const refreshAvatar = useCallback(async () => {
    const sequence = (requests.current.avatar ?? 0) + 1;
    requests.current.avatar = sequence;
    setResourceStatus((previous) => ({
      ...previous,
      avatar: { status: previous.avatar?.status === "ready" ? "ready" : "loading", refreshing: true, error: "" },
    }));
    try {
      const next = await accountCommands.readAvatar();
      if (mounted.current && requests.current.avatar === sequence) {
        setAvatar(next);
        markStatus("avatar", { status: "ready", refreshing: false, error: "" });
      }
    } catch (failure) {
      if (mounted.current) {
        const message = messageOf(failure);
        markStatus("avatar", { status: "error", refreshing: false, error: message });
        notify(message);
      }
    }
  }, [markStatus, notify]);

  const refreshSettingsResources = useCallback(async (changed: readonly ResourceKeyInfo[]) => {
    const kinds = new Set(changed.map(({ kind }) => kind));
    const modsChange = changed.find(({ kind }) => kind === "instanceMods");
    const instanceId = modsChange?.instanceId;
    if (modsChange && !instanceId) {
      requests.current.mods = (requests.current.mods ?? 0) + 1;
      setMods([]);
    }
    await Promise.allSettled([
      kinds.has("settings") ? refreshSettings() : undefined,
      kinds.has("accounts") ? refreshAccounts() : undefined,
      kinds.has("avatar") ? refreshAvatar() : undefined,
      kinds.has("overview") ? loadCore("overview", stateCommands.getOverview, setOverview) : undefined,
      kinds.has("instances") ? loadCore("instances", stateCommands.listInstances, setInstances) : undefined,
      instanceId
        ? loadCore("mods", () => stateCommands.listInstanceMods(instanceId), setMods)
        : undefined,
    ]);
  }, [loadCore, refreshSettings, refreshAccounts, refreshAvatar]);

  useEffect(() => {
    if (!backendAvailable()) {
      setError("后端未连接：请使用 npm run tauri dev 启动桌面应用，或用 npm run dev:demo 打开演示模式。");
      setReady(true);
      return;
    }

    mounted.current = true;
    void Promise.allSettled([
      refreshState(),
      fetchTasks(false).then((list) => {
        if (list) lastTerminalTasksRef.current = terminalTaskSignature(list);
      }),
      fetchGames(false),
      refreshCommunity(),
      refreshAvatar(),
    ]).then(() => {
      if (mounted.current) setReady(true);
    });

    // 定时静默轮询仅同步运行态（tasks/games）；仅当有任务完结或窗口重新聚焦时再刷新核心状态。
    let busy = false;
    const pollRuntime = async (forceCore: boolean) => {
      if (busy) return;
      busy = true;
      try {
        const [taskResult] = await Promise.allSettled([fetchTasks(true), fetchGames(true)]);
        const list = taskResult.status === "fulfilled" ? taskResult.value : null;
        let taskCompleted = false;
        if (list) {
          const sig = terminalTaskSignature(list);
          if (lastTerminalTasksRef.current !== null && sig !== lastTerminalTasksRef.current) {
            taskCompleted = true;
          }
          lastTerminalTasksRef.current = sig;
        }
        if (forceCore || taskCompleted) {
          await refreshState();
        }
      } finally {
        busy = false;
      }
    };
    const timer = window.setInterval(() => void pollRuntime(false), 3000);
    const onFocus = () => void pollRuntime(true);
    window.addEventListener("focus", onFocus);
    return () => {
      mounted.current = false;
      window.clearInterval(timer);
      window.removeEventListener("focus", onFocus);
    };
  }, [refreshState, fetchTasks, fetchGames, refreshCommunity, refreshAvatar]);

  const activeAccountId = overview?.activeAccountId ?? null;
  useEffect(() => {
    if (!backendAvailable() || !activeAccountId) return;
    void refreshAvatar();
  }, [activeAccountId, stateEpoch, refreshAvatar]);

  const coreValue = useMemo<LauncherCoreStore>(
    () => ({
      overview,
      settings,
      accounts,
      instances,
      mods,
      servers,
      bookmarks,
      stateEpoch,
      resourceVersions: resourceVersions.current,
      community,
      avatar,
      ready,
      error,
      resourceStatus,
      refreshState,
      refreshSettingsResources,
      refreshTasks,
      refreshGames,
      refreshCommunity,
      refreshAvatar,
    }),
    [
      overview,
      settings,
      accounts,
      instances,
      mods,
      servers,
      bookmarks,
      stateEpoch,
      community,
      avatar,
      ready,
      error,
      resourceStatus,
      refreshState,
      refreshSettingsResources,
      refreshTasks,
      refreshGames,
      refreshCommunity,
      refreshAvatar,
    ],
  );

  const runtimeValue = useMemo<LauncherRuntimeStore>(
    () => ({
      tasks,
      games,
      refreshTasks,
      refreshGames,
    }),
    [tasks, games, refreshTasks, refreshGames],
  );

  return (
    <LauncherCoreContext.Provider value={coreValue}>
      <LauncherRuntimeContext.Provider value={runtimeValue}>{children}</LauncherRuntimeContext.Provider>
    </LauncherCoreContext.Provider>
  );
}

/** 仅订阅低频核心状态（不随后台任务/游戏轮询重渲染）。 */
export function useLauncherCore(): LauncherCoreStore {
  const store = useContext(LauncherCoreContext);
  if (!store) {
    throw new Error(
      translate("errorBoundary.missingProvider", { hook: "useLauncherCore", provider: "LauncherProvider" }),
    );
  }
  return store;
}

/** 仅订阅高频运行态（后台任务与运行中游戏会话）。 */
export function useLauncherRuntime(): LauncherRuntimeStore {
  const store = useContext(LauncherRuntimeContext);
  if (!store) {
    throw new Error(
      translate("errorBoundary.missingProvider", { hook: "useLauncherRuntime", provider: "LauncherProvider" }),
    );
  }
  return store;
}

/** 兼容聚合入口：同时读取核心状态与运行态。 */
export function useLauncher(): LauncherStore {
  const core = useLauncherCore();
  const runtime = useLauncherRuntime();
  return useMemo(() => ({ ...core, ...runtime }), [core, runtime]);
}
