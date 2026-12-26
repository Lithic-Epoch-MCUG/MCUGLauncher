import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { pickFolder } from "../api/commands/pathPicker";
import { removeGameRoot, saveSettings } from "../api/commands/settings";
import { listAllInstances, selectInstance as selectInstanceCommand } from "../api/commands/state";
import { AppSelect } from "../components/AppInput";
import FadeScrollbar from "../components/FadeScrollbar";
import SvgIcon from "../components/SvgIcon";
import checkIcon from "../assets/icons/ui/check.svg";
import chevronDownIcon from "../assets/icons/ui/chevron-down.svg";
import closeIcon from "../assets/icons/ui/close.svg";
import cubeIcon from "../assets/icons/ui/cube.svg";
import editIcon from "../assets/icons/ui/edit.svg";
import gearIcon from "../assets/icons/ui/gear.svg";
import listIcon from "../assets/icons/ui/list.svg";
import plusIcon from "../assets/icons/ui/plus.svg";
import trashIcon from "../assets/icons/ui/trash.svg";
import { useI18n } from "../i18n";
import {
  defaultRootName,
  loadGameRootAliases,
  normalizeRootKey,
  orderGameRoots,
  resolveGameRootName,
  saveGameRootAlias,
} from "../shell/gameRootPrefs";
import {
  loadRootGroupState,
  saveRootGroupState,
  type InstanceGroup,
  type RootGroupState,
} from "../shell/instanceGroupsPrefs";
import { useNavigation } from "../shell/navigation";
import { useToast } from "../shell/toast";
import { usePresence } from "../shell/usePresence";
import { useLauncher } from "../state/launcher";
import type { InstanceInfo } from "../types/launcher";
import InstancesPage from "./InstancesPage";
import { getPinnedInstanceTabs, setPinnedInstanceTabs, type PinnedInstanceTab } from "./instanceTabs";
import "./InstanceManagerPage.css";

type SortBy = "name" | "version" | "loader";
type GroupBy = "custom" | "loader" | "version" | "none";
type LibraryScope = "all" | "root";
type TabSlidePhase = "idle" | "out-left" | "out-right" | "prep-left" | "prep-right" | "in";

const UNGROUPED_ID = "__ungrouped__";
const ALL_SCOPE_KEY = "__all_instances__";
const INSTANCE_DRAG_MIME = "application/x-mcugl-instance";

interface RootContextMenuState {
  root: string;
  x: number;
  y: number;
}

function validInstances(items: InstanceInfo[]): InstanceInfo[] {
  return items.filter((item) => item.name.length > 0 && !item.isPlaceholder);
}

function loaderHead(loader: string): string {
  const head = loader.trim().split(/[\s_/]+/)[0] ?? "";
  return head || "Vanilla";
}

function loaderToneClass(loader: string): string {
  const low = loader.toLowerCase();
  if (low.includes("fabric")) return "is-fabric";
  if (low.includes("neoforge")) return "is-neoforge";
  if (low.includes("forge")) return "is-forge";
  if (low.includes("quilt")) return "is-quilt";
  return "is-vanilla";
}

function compareVersionsDesc(a: string, b: string): number {
  const pa = a.split(/[^0-9]+/).map((n) => Number.parseInt(n, 10) || 0);
  const pb = b.split(/[^0-9]+/).map((n) => Number.parseInt(n, 10) || 0);
  const len = Math.max(pa.length, pb.length);
  for (let i = 0; i < len; i += 1) {
    const diff = (pb[i] ?? 0) - (pa[i] ?? 0);
    if (diff !== 0) return diff;
  }
  return b.localeCompare(a);
}

function normalizeFsPath(path: string): string {
  return path
    .trim()
    .replace(/\\/g, "/")
    .replace(/^\/\/\?\//, "")
    .replace(/\/+$/, "")
    .toLowerCase();
}

/** 根据 `local:<路径>` 形式的实例 ID 反推它所属的已登记游戏目录。 */
function resolveInstanceRoot(instanceId: string, roots: string[]): string | null {
  const rawPath = instanceId.startsWith("local:") ? instanceId.slice("local:".length) : instanceId;
  const normPath = normalizeFsPath(rawPath);
  if (!normPath) return null;
  const sorted = [...roots].sort((a, b) => normalizeFsPath(b).length - normalizeFsPath(a).length);
  for (const root of sorted) {
    const normRoot = normalizeFsPath(root);
    if (normRoot && (normPath === normRoot || normPath.startsWith(`${normRoot}/`))) {
      return root;
    }
  }
  return null;
}

interface InstanceManagerPageProps {
  /** 进入页面时直接展开设置的实例；不传则显示实例库。 */
  initialInstanceId?: string;
}

/**
 * 实例库（对齐 Modrinth App Library）：
 * - 顶栏：标题 + 游戏目录分段胶囊栏（首位「全部实例」+ 各目录，右键目录可重命名/移除）+ 新建分组 / 新建实例
 * - 工具栏：搜索框 + 排序下拉 + 分组方式下拉 + 筛选条
 * - 主体：可折叠分组列表（自定义组支持拖拽归组、重命名、删除）+ 竖版大图标实例卡片
 * - 切换目录时仅淡入淡出实例列表区，不闪烁顶栏与工具栏。
 */
export default function InstanceManagerPage({ initialInstanceId }: InstanceManagerPageProps) {
  const {
    instances: instanceCatalog,
    overview,
    settings,
    resourceVersions,
    refreshState,
    refreshSettingsResources,
  } = useLauncher();
  const { notify } = useToast();
  const { goHome, openDownload } = useNavigation();
  const { t } = useI18n();

  const currentRootInstances = useMemo(
    () => (instanceCatalog ? validInstances(instanceCatalog.items) : []),
    [instanceCatalog],
  );
  const currentId = overview?.selectedInstanceId ?? "";
  const activeRoot = settings?.root ?? "";
  const activeRootKey = normalizeRootKey(activeRoot);

  /** 去重并固定顺序后的游戏目录列表 */
  const gameRoots = useMemo(
    () => orderGameRoots([...(settings?.gameRoots ?? []), activeRoot]),
    [settings?.gameRoots, activeRoot],
  );

  /** 当前视图范围：「全部实例」或某个具体游戏目录 */
  const [scope, setScope] = useState<LibraryScope>("all");
  const [allInstances, setAllInstances] = useState<InstanceInfo[]>(() => currentRootInstances);
  const allFetchSeqRef = useRef(0);

  // 游戏目录别名、右键菜单与内联重命名
  const [rootAliases, setRootAliases] = useState<Record<string, string>>(() => loadGameRootAliases());
  const [rootCtxMenu, setRootCtxMenu] = useState<RootContextMenuState | null>(null);
  const [renamingRootPath, setRenamingRootPath] = useState<string | null>(null);
  const [renameRootDraft, setRenameRootDraft] = useState("");
  const [removingRoot, setRemovingRoot] = useState(false);
  const skipRootBlurRef = useRef(false);

  // 已打开的实例设置标签页（圆角矩形条，支持悬停提示实例名与右键直接关闭）
  const [pinnedTabs, setPinnedTabs] = useState<PinnedInstanceTab[]>(() => {
    const stored = [...getPinnedInstanceTabs()];
    if (!initialInstanceId) return stored;
    if (stored.some((tab) => tab.id === initialInstanceId)) return stored;
    const found = currentRootInstances.find((entry) => entry.id === initialInstanceId);
    return [
      ...stored,
      {
        id: initialInstanceId,
        displayName: found?.displayName || found?.name || initialInstanceId,
        root: resolveInstanceRoot(initialInstanceId, gameRoots) ?? activeRoot,
      },
    ];
  });
  const [detailInstanceId, setDetailInstanceId] = useState<string | null>(initialInstanceId ?? null);
  const [displayedDetailId, setDisplayedDetailId] = useState<string | null>(initialInstanceId ?? null);
  const [tabSlidePhase, setTabSlidePhase] = useState<TabSlidePhase>("idle");
  const tabSlideSeqRef = useRef(0);
  const lastTabIndexRef = useRef<number>(
    initialInstanceId ? Math.max(1, pinnedTabs.findIndex((t) => t.id === initialInstanceId) + 1) : 0,
  );
  const pinnedTabsRef = useRef(pinnedTabs);
  pinnedTabsRef.current = pinnedTabs;

  // 目录切换与局部列表淡入淡出
  const [switchingRoot, setSwitchingRoot] = useState(false);
  const [listFading, setListFading] = useState(false);
  const [switchingInstanceId, setSwitchingInstanceId] = useState("");

  // 搜索 / 排序 / 分组 / 筛选（默认按游戏版本从新到旧排序）
  const [searchQuery, setSearchQuery] = useState("");
  const [sortBy, setSortBy] = useState<SortBy>("version");
  const [groupBy, setGroupBy] = useState<GroupBy>("custom");
  const [filterOpen, setFilterOpen] = useState(false);
  const filterPop = usePresence(filterOpen, 140);
  const [filterSubmenu, setFilterSubmenu] = useState<"version" | "loader">("version");
  const [filterLoaders, setFilterLoaders] = useState<string[]>([]);
  const [filterVersions, setFilterVersions] = useState<string[]>([]);
  const filterWrapRef = useRef<HTMLDivElement>(null);

  const groupStorageKey = scope === "all" ? ALL_SCOPE_KEY : activeRoot;
  const [groupState, setGroupState] = useState<RootGroupState>(() => loadRootGroupState(groupStorageKey));
  const [collapsedGroups, setCollapsedGroups] = useState<Record<string, boolean>>({});
  const [renamingGroupId, setRenamingGroupId] = useState<string | null>(null);
  const [renameGroupDraft, setRenameGroupDraft] = useState("");
  const skipGroupBlurRef = useRef(false);

  // 拖拽状态
  const [draggingInstanceId, setDraggingInstanceId] = useState<string | null>(null);
  const [dragOverGroupId, setDragOverGroupId] = useState<string | null>(null);

  const scrollRef = useRef<HTMLDivElement>(null);

  // 处于「全部实例」视图时拉取跨目录合并实例列表
  const gameRootsKey = gameRoots.join("|");
  useEffect(() => {
    if (scope !== "all") return;
    const seq = ++allFetchSeqRef.current;
    void listAllInstances()
      .then((catalog) => {
        if (allFetchSeqRef.current === seq) {
          setAllInstances(validInstances(catalog.items));
        }
      })
      .catch(() => {
        if (allFetchSeqRef.current === seq) {
          setAllInstances(currentRootInstances);
        }
      });
  }, [scope, gameRootsKey, instanceCatalog, currentRootInstances]);

  const instances = scope === "all" ? allInstances : currentRootInstances;

  // 持久化已打开的实例设置标签页，并在实例改名/加载后同步显示名
  useEffect(() => {
    setPinnedInstanceTabs(pinnedTabs);
  }, [pinnedTabs]);

  useEffect(() => {
    if (instances.length === 0) return;
    setPinnedTabs((prev) => {
      let changed = false;
      const next = prev.map((tab) => {
        const matched = instances.find((entry) => entry.id === tab.id);
        if (!matched) return tab;
        const name = matched.displayName || matched.name;
        const root = tab.root || resolveInstanceRoot(tab.id, gameRoots) || activeRoot;
        if (tab.displayName === name && tab.root === root) return tab;
        changed = true;
        return { ...tab, displayName: name, root };
      });
      return changed ? next : prev;
    });
  }, [instances, gameRoots, activeRoot]);

  // 标签页切换时按标签顺序执行固定 ±24px 的轻巧相邻左右滑动动画
  useEffect(() => {
    const targetIdx =
      detailInstanceId === null
        ? 0
        : Math.max(1, pinnedTabsRef.current.findIndex((tab) => tab.id === detailInstanceId) + 1);
    const prevIdx = lastTabIndexRef.current;

    if (detailInstanceId === displayedDetailId) {
      lastTabIndexRef.current = targetIdx;
      setTabSlidePhase("idle");
      return;
    }

    const goingRight = targetIdx >= prevIdx;
    lastTabIndexRef.current = targetIdx;

    const seq = ++tabSlideSeqRef.current;
    setTabSlidePhase(goingRight ? "out-left" : "out-right");

    let raf1: number | null = null;
    let raf2: number | null = null;
    let settleTimer: number | null = null;

    const outTimer = window.setTimeout(() => {
      if (tabSlideSeqRef.current !== seq) return;
      setDisplayedDetailId(detailInstanceId);
      setTabSlidePhase(goingRight ? "prep-right" : "prep-left");
      scrollRef.current?.scrollTo({ top: 0 });

      raf1 = window.requestAnimationFrame(() => {
        if (tabSlideSeqRef.current !== seq) return;
        raf2 = window.requestAnimationFrame(() => {
          if (tabSlideSeqRef.current !== seq) return;
          setTabSlidePhase("in");
          settleTimer = window.setTimeout(() => {
            if (tabSlideSeqRef.current === seq) {
              setTabSlidePhase("idle");
            }
          }, 190);
        });
      });
    }, 110);

    return () => {
      window.clearTimeout(outTimer);
      if (raf1 !== null) window.cancelAnimationFrame(raf1);
      if (raf2 !== null) window.cancelAnimationFrame(raf2);
      if (settleTimer !== null) window.clearTimeout(settleTimer);
    };
    // 仅在目标标签页 ID 真正变化时触发滑动
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [detailInstanceId]);

  /** 若目标实例位于其他游戏目录，先将后端激活目录切换过去，避免报「本地实例不存在。」 */
  const ensureInstanceRoot = async (instanceId: string, preferredRoot?: string): Promise<boolean> => {
    const targetRoot = preferredRoot || resolveInstanceRoot(instanceId, gameRoots);
    if (!targetRoot || normalizeFsPath(targetRoot) === normalizeFsPath(activeRoot)) {
      return true;
    }
    const result = await saveSettings({ root: targetRoot }, resourceVersions.settings?.revision ?? 0);
    await refreshSettingsResources(result.changed);
    return true;
  };

  /** 打开某实例的设置视图并固定为顶部圆角矩形标签 */
  const openInstanceSettings = async (item: Pick<InstanceInfo, "id" | "name" | "displayName">, preferredRoot?: string) => {
    const targetRoot = preferredRoot || resolveInstanceRoot(item.id, gameRoots) || activeRoot;
    try {
      await ensureInstanceRoot(item.id, targetRoot);
    } catch (error) {
      notify(error instanceof Error ? error.message : String(error));
      return;
    }
    const displayName = item.displayName || item.name;
    setPinnedTabs((prev) => {
      if (prev.some((tab) => tab.id === item.id)) return prev;
      return [...prev, { id: item.id, displayName, root: targetRoot }];
    });
    setDetailInstanceId(item.id);
  };

  /** 右键标签直接关闭；若关闭的是当前打开的实例设置，退回实例库 */
  const closePinnedTab = (id: string) => {
    setPinnedTabs((prev) => prev.filter((tab) => tab.id !== id));
    setDetailInstanceId((cur) => (cur === id ? null : cur));
  };

  useEffect(() => {
    setRenamingGroupId(null);
    setFilterLoaders([]);
    setFilterVersions([]);
    setGroupState(loadRootGroupState(groupStorageKey));
  }, [groupStorageKey]);

  // 点击筛选浮层外部（含空白处）或按 Esc 关闭筛选菜单
  useEffect(() => {
    if (!filterOpen) return;
    const onDown = (e: PointerEvent) => {
      if (filterWrapRef.current && !filterWrapRef.current.contains(e.target as Node)) {
        setFilterOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setFilterOpen(false);
    };
    document.addEventListener("pointerdown", onDown, true);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("keydown", onKey);
    };
  }, [filterOpen]);

  // Esc / 点击外部关闭目录右键菜单
  useEffect(() => {
    if (!rootCtxMenu) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setRootCtxMenu(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [rootCtxMenu]);

  const updateGroupState = (updater: (prev: RootGroupState) => RootGroupState) => {
    setGroupState((prev) => {
      const next = updater(prev);
      saveRootGroupState(groupStorageKey, next);
      return next;
    });
  };

  /** 切到「全部实例」 */
  const openAllScope = async () => {
    if (switchingRoot || scope === "all") return;
    setSwitchingRoot(true);
    setListFading(true);
    try {
      const fadeOutDone = new Promise<void>((resolve) => window.setTimeout(resolve, 110));
      const [catalog] = await Promise.all([
        listAllInstances().catch(() => null),
        fadeOutDone,
      ]);
      if (catalog) {
        setAllInstances(validInstances(catalog.items));
      }
      setScope("all");
      setDetailInstanceId(null);
    } finally {
      setListFading(false);
      setSwitchingRoot(false);
    }
  };

  /** 切换具体游戏目录（仅列表区淡入淡出） */
  const openGameRoot = async (path: string) => {
    if (switchingRoot) return;
    const isSameRoot = normalizeRootKey(path) === activeRootKey;
    if (scope === "root" && isSameRoot) return;

    setSwitchingRoot(true);
    setListFading(true);
    try {
      const fadeOutDone = new Promise<void>((resolve) => window.setTimeout(resolve, 110));
      if (!isSameRoot) {
        const [result] = await Promise.all([
          saveSettings({ root: path }, resourceVersions.settings?.revision ?? 0),
          fadeOutDone,
        ]);
        await refreshSettingsResources(result.changed);
      } else {
        await fadeOutDone;
      }
      setScope("root");
      setDetailInstanceId(null);
    } catch (error) {
      notify(error instanceof Error ? error.message : String(error));
    } finally {
      setListFading(false);
      setSwitchingRoot(false);
    }
  };

  /** 添加游戏目录 */
  const addGameDirectory = async () => {
    try {
      const path = await pickFolder({ title: t("home.pickRootTitle") });
      if (path) await openGameRoot(path);
    } catch (error) {
      notify(error instanceof Error ? error.message : t("home.pickRootFailed"));
    }
  };

  /** 右键目录栏：启动内联重命名 */
  const startRenameRoot = (rootPath: string) => {
    setRootCtxMenu(null);
    skipRootBlurRef.current = false;
    setRenameRootDraft(resolveGameRootName(rootPath, rootAliases));
    setRenamingRootPath(rootPath);
  };

  const commitRenameRoot = (rootPath: string) => {
    skipRootBlurRef.current = true;
    const trimmed = renameRootDraft.trim();
    const isDefault = trimmed === defaultRootName(rootPath);
    setRootAliases(saveGameRootAlias(rootPath, isDefault ? "" : trimmed));
    setRenamingRootPath(null);
  };

  /** 右键目录栏：移除指定目录（不删除磁盘文件） */
  const handleRemoveRoot = async (rootPath: string) => {
    setRootCtxMenu(null);
    if (!rootPath || removingRoot || gameRoots.length <= 1) return;
    setRemovingRoot(true);
    try {
      const result = await removeGameRoot(rootPath, resourceVersions.settings?.revision ?? 0);
      await refreshSettingsResources(result.changed);
      if (scope === "all") {
        const catalog = await listAllInstances().catch(() => null);
        if (catalog) setAllInstances(validInstances(catalog.items));
      }
      notify(t("instances.removedRootNotify"));
    } catch (error) {
      notify(error instanceof Error ? error.message : String(error));
    } finally {
      setRemovingRoot(false);
    }
  };

  const handleRootTabContextMenu = (event: React.MouseEvent<HTMLButtonElement>, root: string) => {
    event.preventDefault();
    event.stopPropagation();
    const menuWidth = 156;
    const menuHeight = gameRoots.length > 1 ? 84 : 46;
    const x = Math.min(event.clientX, window.innerWidth - menuWidth - 10);
    const y = Math.min(event.clientY, window.innerHeight - menuHeight - 10);
    setRootCtxMenu({ root, x: Math.max(8, x), y: Math.max(48, y) });
  };

  /** 新建自定义分组 */
  const createCustomGroup = () => {
    setGroupBy("custom");
    const index = groupState.groups.length + 1;
    const newGroup: InstanceGroup = {
      id: `grp-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
      name: t("instances.defaultGroupName", { index }),
    };
    updateGroupState((prev) => ({
      ...prev,
      groups: [...prev.groups, newGroup],
    }));
    setCollapsedGroups((prev) => ({ ...prev, [newGroup.id]: false }));
    skipGroupBlurRef.current = false;
    setRenamingGroupId(newGroup.id);
    setRenameGroupDraft(newGroup.name);
  };

  const commitRenameGroup = (groupId: string) => {
    skipGroupBlurRef.current = true;
    const trimmed = renameGroupDraft.trim();
    if (trimmed) {
      updateGroupState((prev) => ({
        ...prev,
        groups: prev.groups.map((g) => (g.id === groupId ? { ...g, name: trimmed } : g)),
      }));
    }
    setRenamingGroupId(null);
  };

  const deleteCustomGroup = (groupId: string) => {
    updateGroupState((prev) => {
      const nextAssignments: Record<string, string> = {};
      for (const [instId, gid] of Object.entries(prev.assignments)) {
        if (gid !== groupId) nextAssignments[instId] = gid;
      }
      return {
        groups: prev.groups.filter((g) => g.id !== groupId),
        assignments: nextAssignments,
      };
    });
    if (renamingGroupId === groupId) setRenamingGroupId(null);
  };

  const assignInstanceToGroup = (instanceId: string, targetGroupId: string) => {
    updateGroupState((prev) => {
      const nextAssignments = { ...prev.assignments };
      if (targetGroupId === UNGROUPED_ID) {
        delete nextAssignments[instanceId];
      } else {
        nextAssignments[instanceId] = targetGroupId;
      }
      return { ...prev, assignments: nextAssignments };
    });
  };

  /** 点击卡片：自动切到实例所属目录、切换当前启动实例并返回启动页 */
  const chooseInstance = async (item: InstanceInfo) => {
    if (switchingInstanceId.length > 0) return;
    if (item.id === currentId && normalizeFsPath(resolveInstanceRoot(item.id, gameRoots) ?? activeRoot) === normalizeFsPath(activeRoot)) {
      goHome();
      return;
    }
    setSwitchingInstanceId(item.id);
    try {
      await ensureInstanceRoot(item.id);
      await selectInstanceCommand(item.id);
      await refreshState();
      goHome();
    } catch (error) {
      notify(error instanceof Error ? error.message : String(error));
    } finally {
      setSwitchingInstanceId("");
    }
  };

  // 可用筛选选项
  const availableLoaders = useMemo(
    () => Array.from(new Set(instances.map((item) => loaderHead(item.loader)))).sort(),
    [instances],
  );
  const availableVersions = useMemo(
    () => Array.from(new Set(instances.map((item) => item.minecraft))).sort(compareVersionsDesc),
    [instances],
  );

  // 搜索 + 筛选 + 排序后的实例列表
  const filteredInstances = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const rows = instances.filter((item) => {
      if (q) {
        const hay = `${item.displayName} ${item.name} ${item.minecraft} ${item.loader}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      if (filterLoaders.length > 0 && !filterLoaders.includes(loaderHead(item.loader))) {
        return false;
      }
      if (filterVersions.length > 0 && !filterVersions.includes(item.minecraft)) {
        return false;
      }
      return true;
    });

    const sorted = [...rows];
    if (sortBy === "name") {
      sorted.sort((a, b) => (a.displayName || a.name).localeCompare(b.displayName || b.name));
    } else if (sortBy === "version") {
      sorted.sort((a, b) => compareVersionsDesc(a.minecraft, b.minecraft));
    } else if (sortBy === "loader") {
      sorted.sort(
        (a, b) =>
          loaderHead(a.loader).localeCompare(loaderHead(b.loader)) ||
          (a.displayName || a.name).localeCompare(b.displayName || b.name),
      );
    }
    return sorted;
  }, [instances, searchQuery, filterLoaders, filterVersions, sortBy]);

  // 组装分组结构
  const sections = useMemo(() => {
    if (groupBy === "none") {
      return [{ id: "__all__", name: "", items: filteredInstances, isCustom: false, isUngrouped: false }];
    }

    if (groupBy === "loader") {
      const map = new Map<string, InstanceInfo[]>();
      for (const item of filteredInstances) {
        const key = loaderHead(item.loader);
        const list = map.get(key) ?? [];
        list.push(item);
        map.set(key, list);
      }
      return Array.from(map.entries())
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([key, items]) => ({ id: `loader:${key}`, name: key, items, isCustom: false, isUngrouped: false }));
    }

    if (groupBy === "version") {
      const map = new Map<string, InstanceInfo[]>();
      for (const item of filteredInstances) {
        const list = map.get(item.minecraft) ?? [];
        list.push(item);
        map.set(item.minecraft, list);
      }
      return Array.from(map.entries())
        .sort(([a], [b]) => compareVersionsDesc(a, b))
        .map(([ver, items]) => ({ id: `ver:${ver}`, name: ver, items, isCustom: false, isUngrouped: false }));
    }

    const validGroupIds = new Set(groupState.groups.map((g) => g.id));
    const bucketMap = new Map<string, InstanceInfo[]>();
    for (const g of groupState.groups) {
      bucketMap.set(g.id, []);
    }
    const ungrouped: InstanceInfo[] = [];

    for (const item of filteredInstances) {
      const assigned = groupState.assignments[item.id];
      if (assigned && validGroupIds.has(assigned)) {
        bucketMap.get(assigned)?.push(item);
      } else {
        ungrouped.push(item);
      }
    }

    const result = groupState.groups.map((g) => ({
      id: g.id,
      name: g.name,
      items: bucketMap.get(g.id) ?? [],
      isCustom: true,
      isUngrouped: false,
    }));

    result.push({
      id: UNGROUPED_ID,
      name: t("instances.ungrouped"),
      items: ungrouped,
      isCustom: false,
      isUngrouped: true,
    });

    return result;
  }, [groupBy, filteredInstances, groupState, t]);

  const hasActiveFilter = filterLoaders.length > 0 || filterVersions.length > 0;

  const pinnedBar = (
    <div className="inst-lib-pinned-bar" role="tablist" aria-label={t("instances.instanceSettings")}>
      {/* 首位：常驻实例列表入口按钮（不可删除） */}
      <button
        type="button"
        role="tab"
        aria-selected={detailInstanceId === null}
        aria-label={t("instances.libraryTitle")}
        data-tip={t("instances.libraryTitle")}
        data-tip-side="bottom"
        className={`inst-lib-pinned-tab is-library${detailInstanceId === null ? " is-active" : ""}`}
        onClick={() => setDetailInstanceId(null)}
        onContextMenu={(e) => e.preventDefault()}
      >
        <SvgIcon src={listIcon} className="inst-lib-pinned-icon" />
      </button>

      {pinnedTabs.map((tab) => {
        const isOpen = detailInstanceId === tab.id;
        const matched = allInstances.find((i) => i.id === tab.id) ?? currentRootInstances.find((i) => i.id === tab.id);
        const tone = matched ? loaderToneClass(matched.loader) : "is-vanilla";
        return (
          <button
            key={tab.id}
            type="button"
            role="tab"
            aria-selected={isOpen}
            aria-label={tab.displayName}
            data-tip={tab.displayName}
            data-guide-tip="rmb+close"
            data-tip-side="bottom"
            className={`inst-lib-pinned-tab ${tone}${isOpen ? " is-active" : ""}`}
            onClick={() => {
              if (isOpen) return;
              void openInstanceSettings(
                { id: tab.id, name: tab.displayName, displayName: tab.displayName },
                tab.root,
              );
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              e.stopPropagation();
              closePinnedTab(tab.id);
            }}
          >
            <SvgIcon src={cubeIcon} className="inst-lib-pinned-icon" />
          </button>
        );
      })}
    </div>
  );

  return (
    <div className="inst-lib-page">
      <div className="inst-lib-scroll" ref={scrollRef}>
        {/* 顶栏 1：标题 */}
        <header className="inst-lib-header">
          <h1 className="inst-lib-title">{t("instances.libraryTitle")}</h1>
        </header>

        {/* 顶栏 1.5：实例列表按钮 + 已打开的实例设置圆角矩形标签页（悬停显示实例名，右键直接关闭） */}
        {pinnedBar}

        <div className={`inst-lib-view-stage is-${tabSlidePhase}`}>
          {displayedDetailId ? (
            <InstancesPage key={displayedDetailId} selectedId={displayedDetailId} />
          ) : (
            <div className="inst-lib-library-body">

        {/* 顶栏 2：左侧「全部实例」+ 游戏目录分段胶囊栏 + 右侧新建分组/新建实例 */}
        <div className="inst-lib-top-row">
          <div className="inst-lib-roots-wrap">
            <div className="inst-lib-root-tabs" role="tablist" aria-label={t("instances.gameRoots")}>
              <button
                type="button"
                role="tab"
                aria-selected={scope === "all"}
                className={`inst-lib-root-tab${scope === "all" ? " is-active" : ""}`}
                disabled={switchingRoot}
                onClick={() => void openAllScope()}
              >
                {t("instances.allInstances")}
              </button>

              {gameRoots.map((root) => {
                const key = normalizeRootKey(root);
                const isSelected = scope === "root" && key === activeRootKey;
                const isRenaming = renamingRootPath !== null && normalizeRootKey(renamingRootPath) === key;
                const label = resolveGameRootName(root, rootAliases);

                if (isRenaming) {
                  return (
                    <input
                      key={key}
                      type="text"
                      className="inst-lib-root-inline-input"
                      value={renameRootDraft}
                      autoFocus
                      aria-label={t("instances.renameRootAria")}
                      onChange={(e) => setRenameRootDraft(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          commitRenameRoot(root);
                        } else if (e.key === "Escape") {
                          e.preventDefault();
                          skipRootBlurRef.current = true;
                          setRenamingRootPath(null);
                        }
                      }}
                      onBlur={() => {
                        if (skipRootBlurRef.current) {
                          skipRootBlurRef.current = false;
                          return;
                        }
                        commitRenameRoot(root);
                      }}
                    />
                  );
                }

                return (
                  <button
                    key={key}
                    type="button"
                    role="tab"
                    aria-selected={isSelected}
                    className={`inst-lib-root-tab${isSelected ? " is-active" : ""}`}
                    disabled={switchingRoot}
                    onClick={() => void openGameRoot(root)}
                    onContextMenu={(event) => handleRootTabContextMenu(event, root)}
                  >
                    {label}
                  </button>
                );
              })}

              <button
                type="button"
                className="inst-lib-root-add"
                aria-label={t("instances.addGameRootBtn")}
                data-tip={t("instances.addGameRootBtn")}
                data-tip-side="bottom"
                disabled={switchingRoot}
                onClick={() => void addGameDirectory()}
              >
                <SvgIcon src={plusIcon} className="inst-lib-root-add-icon" />
              </button>
            </div>
          </div>

          <div className="inst-lib-top-actions">
            <button
              type="button"
              className="btn ghost inst-lib-pill-btn"
              onClick={createCustomGroup}
            >
              <SvgIcon src={plusIcon} className="inst-lib-plus-icon" />
              <span>{t("instances.newGroup")}</span>
            </button>
            <button
              type="button"
              className="btn primary inst-lib-pill-btn"
              onClick={openDownload}
            >
              <SvgIcon src={plusIcon} className="inst-lib-plus-icon" />
              <span>{t("instances.newInstance")}</span>
            </button>
          </div>
        </div>

        {/* 工具栏：搜索框 + 排序 + 分组方式 */}
        <div className="inst-lib-toolbar">
          <label className="inst-lib-search">
            <svg className="inst-lib-search-icon" viewBox="0 0 16 16" fill="none" aria-hidden="true">
              <circle cx="7.2" cy="7.2" r="4.6" stroke="currentColor" strokeWidth="1.5" />
              <path d="M10.7 10.7L13.8 13.8" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
            </svg>
            <input
              type="text"
              className="inst-lib-search-input"
              value={searchQuery}
              placeholder={t("instances.searchPlaceholder", { count: instances.length })}
              onChange={(e) => setSearchQuery(e.target.value)}
            />
          </label>

          <div className="inst-lib-selects">
            <AppSelect
              value={sortBy}
              aria-label={t("instances.sortVersion")}
              leadingIcon={
                <svg
                  viewBox="0 0 16 16"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.6"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                >
                  <path d="M5.2 12.8V3.2M2.7 5.7 5.2 3.2 7.7 5.7" />
                  <path d="M10.8 3.2v9.6M8.3 10.3l2.5 2.5 2.5-2.5" />
                </svg>
              }
              onChange={(e) => setSortBy(e.target.value as SortBy)}
            >
              <option value="version">{t("instances.sortVersion")}</option>
              <option value="name">{t("instances.sortName")}</option>
              <option value="loader">{t("instances.sortLoader")}</option>
            </AppSelect>

            <AppSelect
              value={groupBy}
              aria-label={t("instances.groupCustom")}
              leadingIcon={
                <svg
                  viewBox="0 0 16 16"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.5"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                >
                  <path d="M2.5 4h11M2.5 8h7M2.5 12h7" />
                  <path d="M11.5 7.5v5M9.8 10.8l1.7 1.7 1.7-1.7" />
                </svg>
              }
              onChange={(e) => setGroupBy(e.target.value as GroupBy)}
            >
              <option value="custom">{t("instances.groupCustom")}</option>
              <option value="loader">{t("instances.groupLoader")}</option>
              <option value="version">{t("instances.groupVersion")}</option>
              <option value="none">{t("instances.groupNone")}</option>
            </AppSelect>
          </div>
        </div>

        {/* 筛选行：Modrinth 风格两级悬浮弹出式筛选菜单 */}
        <div className="inst-lib-filter-row">
          <div className="inst-lib-filter-anchor" ref={filterWrapRef}>
            <button
              type="button"
              className={`inst-lib-filter-trigger${filterOpen || hasActiveFilter ? " is-active" : ""}`}
              aria-expanded={filterOpen}
              onClick={() => setFilterOpen((v) => !v)}
            >
              <svg className="inst-lib-filter-icon" viewBox="0 0 16 16" fill="none" aria-hidden="true">
                <path d="M2 3.2H11.5L7.9 7.6V11.8L5.6 13V7.6L2 3.2Z" stroke="currentColor" strokeWidth="1.3" strokeLinejoin="round" />
                <path d="M12.5 5.2V9.8M10.2 7.5H14.8" stroke="currentColor" strokeWidth="1.35" strokeLinecap="round" />
              </svg>
              <span>{t("instances.addFilter")}</span>
            </button>

            {filterPop.mounted ? (
              <div
                className={`inst-lib-filter-popover${filterPop.closing ? " is-closing" : ""}`}
                role="menu"
              >
                <div className="inst-lib-filter-menu">
                  <button
                    type="button"
                    className={`inst-lib-filter-menu-item${filterSubmenu === "version" ? " is-active" : ""}`}
                    onMouseEnter={() => setFilterSubmenu("version")}
                    onClick={() => setFilterSubmenu("version")}
                  >
                    <span>{t("instances.filterVersion")}</span>
                    <SvgIcon src={chevronDownIcon} className="inst-lib-filter-menu-arrow" />
                  </button>
                  <button
                    type="button"
                    className={`inst-lib-filter-menu-item${filterSubmenu === "loader" ? " is-active" : ""}`}
                    onMouseEnter={() => setFilterSubmenu("loader")}
                    onClick={() => setFilterSubmenu("loader")}
                  >
                    <span>{t("instances.filterLoader")}</span>
                    <SvgIcon src={chevronDownIcon} className="inst-lib-filter-menu-arrow" />
                  </button>
                </div>

                <div className="inst-lib-filter-submenu" data-submenu={filterSubmenu}>
                  {filterSubmenu === "version" ? (
                    <>
                      <div className="inst-lib-filter-sub-head">
                        <span>{t("instances.filterSelectedCount", { count: filterVersions.length })}</span>
                        <button
                          type="button"
                          className="inst-lib-filter-sub-clear"
                          disabled={filterVersions.length === 0}
                          onClick={() => setFilterVersions([])}
                        >
                          {t("instances.clearShort")}
                        </button>
                      </div>
                      <div className="inst-lib-filter-sub-list">
                        {availableVersions.map((ver) => {
                          const selected = filterVersions.includes(ver);
                          return (
                            <button
                              key={ver}
                              type="button"
                              className={`inst-lib-filter-sub-item${selected ? " is-selected" : ""}`}
                              onClick={() =>
                                setFilterVersions((prev) =>
                                  selected ? prev.filter((x) => x !== ver) : [...prev, ver],
                                )
                              }
                            >
                              <span>{ver}</span>
                              {selected ? <SvgIcon src={checkIcon} className="inst-lib-filter-sub-check" /> : null}
                            </button>
                          );
                        })}
                      </div>
                    </>
                  ) : (
                    <>
                      <div className="inst-lib-filter-sub-head">
                        <span>{t("instances.filterSelectedCount", { count: filterLoaders.length })}</span>
                        <button
                          type="button"
                          className="inst-lib-filter-sub-clear"
                          disabled={filterLoaders.length === 0}
                          onClick={() => setFilterLoaders([])}
                        >
                          {t("instances.clearShort")}
                        </button>
                      </div>
                      <div className="inst-lib-filter-sub-list">
                        {availableLoaders.map((loader) => {
                          const selected = filterLoaders.includes(loader);
                          return (
                            <button
                              key={loader}
                              type="button"
                              className={`inst-lib-filter-sub-item${selected ? " is-selected" : ""}`}
                              onClick={() =>
                                setFilterLoaders((prev) =>
                                  selected ? prev.filter((x) => x !== loader) : [...prev, loader],
                                )
                              }
                            >
                              <span>{loader}</span>
                              {selected ? <SvgIcon src={checkIcon} className="inst-lib-filter-sub-check" /> : null}
                            </button>
                          );
                        })}
                      </div>
                    </>
                  )}
                </div>
              </div>
            ) : null}
          </div>

          {filterLoaders.map((loader) => (
            <button
              key={`fl-${loader}`}
              type="button"
              className="inst-lib-filter-chip is-selected"
              onClick={() => setFilterLoaders((prev) => prev.filter((x) => x !== loader))}
            >
              <span>{loader}</span>
              <SvgIcon src={closeIcon} className="inst-lib-chip-close" />
            </button>
          ))}

          {filterVersions.map((ver) => (
            <button
              key={`fv-${ver}`}
              type="button"
              className="inst-lib-filter-chip is-selected"
              onClick={() => setFilterVersions((prev) => prev.filter((x) => x !== ver))}
            >
              <span>{ver}</span>
              <SvgIcon src={closeIcon} className="inst-lib-chip-close" />
            </button>
          ))}

          {hasActiveFilter ? (
            <button
              type="button"
              className="inst-lib-filter-clear"
              onClick={() => {
                setFilterLoaders([]);
                setFilterVersions([]);
              }}
            >
              {t("instances.clearFilter")}
            </button>
          ) : null}
        </div>

        {/* 主体分组与实例卡片（切换目录时仅此处淡入淡出） */}
        <div className={`inst-lib-sections${listFading ? " is-fading" : ""}`}>
          {instances.length === 0 && groupState.groups.length === 0 ? (
            <div className="inst-lib-empty">{t("instances.emptyInRoot")}</div>
          ) : filteredInstances.length === 0 && (searchQuery.trim() || hasActiveFilter) ? (
            <div className="inst-lib-empty">{t("instances.noMatchingInstances")}</div>
          ) : (
            sections.map((section) => {
              const collapsed = Boolean(collapsedGroups[section.id]);
              const isDropTarget = groupBy === "custom" && (section.isCustom || section.isUngrouped);
              const isDragOver = isDropTarget && dragOverGroupId === section.id;

              return (
                <section
                  key={section.id}
                  className={`inst-lib-group${isDragOver ? " is-drag-over" : ""}`}
                  onDragOver={(e) => {
                    if (!isDropTarget || !draggingInstanceId) return;
                    e.preventDefault();
                    e.dataTransfer.dropEffect = "move";
                    if (dragOverGroupId !== section.id) setDragOverGroupId(section.id);
                  }}
                  onDragLeave={(e) => {
                    if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
                      setDragOverGroupId((cur) => (cur === section.id ? null : cur));
                    }
                  }}
                  onDrop={(e) => {
                    if (!isDropTarget) return;
                    e.preventDefault();
                    const droppedId =
                      e.dataTransfer.getData(INSTANCE_DRAG_MIME) || draggingInstanceId;
                    setDragOverGroupId(null);
                    setDraggingInstanceId(null);
                    if (droppedId) {
                      assignInstanceToGroup(droppedId, section.id);
                    }
                  }}
                >
                  {section.name ? (
                    <div className="inst-lib-group-head">
                      <button
                        type="button"
                        className="inst-lib-group-toggle"
                        aria-expanded={!collapsed}
                        onClick={() =>
                          setCollapsedGroups((prev) => ({ ...prev, [section.id]: !collapsed }))
                        }
                      >
                        <SvgIcon
                          src={chevronDownIcon}
                          className={`inst-lib-group-chevron${collapsed ? " is-collapsed" : ""}`}
                        />
                        {renamingGroupId === section.id ? (
                          <input
                            type="text"
                            className="inst-lib-inline-input"
                            value={renameGroupDraft}
                            autoFocus
                            onClick={(e) => e.stopPropagation()}
                            onChange={(e) => setRenameGroupDraft(e.target.value)}
                            onKeyDown={(e) => {
                              e.stopPropagation();
                              if (e.key === "Enter") {
                                e.preventDefault();
                                commitRenameGroup(section.id);
                              } else if (e.key === "Escape") {
                                e.preventDefault();
                                skipGroupBlurRef.current = true;
                                setRenamingGroupId(null);
                              }
                            }}
                            onBlur={() => {
                              if (skipGroupBlurRef.current) {
                                skipGroupBlurRef.current = false;
                                return;
                              }
                              commitRenameGroup(section.id);
                            }}
                          />
                        ) : (
                          <span className="inst-lib-group-name">{section.name}</span>
                        )}
                        {section.items.length > 0 ? (
                          <span className="inst-lib-group-count">{section.items.length}</span>
                        ) : null}
                      </button>

                      {section.isCustom ? (
                        <div className="inst-lib-group-actions">
                          <button
                            type="button"
                            className="inst-lib-icon-btn"
                            aria-label={t("instances.renameGroupAria")}
                            data-tip={t("instances.renameGroupAria")}
                            data-tip-side="top"
                            onClick={() => {
                              skipGroupBlurRef.current = false;
                              setRenamingGroupId(section.id);
                              setRenameGroupDraft(section.name);
                            }}
                          >
                            <SvgIcon src={editIcon} />
                          </button>
                          <button
                            type="button"
                            className="inst-lib-icon-btn is-danger"
                            aria-label={t("instances.deleteGroupAria")}
                            data-tip={t("instances.deleteGroupAria")}
                            data-tip-side="top"
                            onClick={() => deleteCustomGroup(section.id)}
                          >
                            <SvgIcon src={trashIcon} />
                          </button>
                        </div>
                      ) : null}
                    </div>
                  ) : null}

                  {!collapsed ? (
                    section.items.length === 0 ? (
                      section.isCustom ? (
                        <p className="inst-lib-drop-hint">{t("instances.dragToAddHint")}</p>
                      ) : null
                    ) : (
                      <div className="inst-lib-grid">
                        {section.items.map((item) => {
                          const isCurrent = item.id === currentId;
                          const isBusy = switchingInstanceId === item.id;
                          const loaderLabel = loaderHead(item.loader);
                          return (
                            <article
                              key={item.id}
                              role="button"
                              tabIndex={0}
                              draggable={groupBy === "custom"}
                              className={`inst-lib-card${isCurrent ? " is-current" : ""}${
                                draggingInstanceId === item.id ? " is-dragging" : ""
                              }`}
                              aria-busy={isBusy}
                              data-guide-tip="rmb+gear"
                              data-tip-side="top"
                              onDragStart={(e) => {
                                if (groupBy !== "custom") return;
                                setDraggingInstanceId(item.id);
                                e.dataTransfer.effectAllowed = "move";
                                e.dataTransfer.setData(INSTANCE_DRAG_MIME, item.id);
                              }}
                              onDragEnd={() => {
                                setDraggingInstanceId(null);
                                setDragOverGroupId(null);
                              }}
                              onClick={() => void chooseInstance(item)}
                              onContextMenu={(e) => {
                                e.preventDefault();
                                void openInstanceSettings(item);
                              }}
                              onKeyDown={(e) => {
                                if (e.key === "Enter" || e.key === " ") {
                                  e.preventDefault();
                                  void chooseInstance(item);
                                }
                              }}
                            >
                              <div className={`inst-lib-card-art ${loaderToneClass(item.loader)}`}>
                                <SvgIcon src={cubeIcon} className="inst-lib-card-cube" />
                                <button
                                  type="button"
                                  className="inst-lib-card-gear"
                                  aria-label={t("instances.openSettingsAria", {
                                    name: item.displayName || item.name,
                                  })}
                                  data-tip={t("instances.instanceSettings")}
                                  data-tip-side="top"
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    void openInstanceSettings(item);
                                  }}
                                >
                                  <SvgIcon src={gearIcon} />
                                </button>
                              </div>
                              <div className="inst-lib-card-meta">
                                <div className="inst-lib-card-name">
                                  {item.displayName || item.name}
                                </div>
                                <div className="inst-lib-card-sub">
                                  {loaderLabel} {item.minecraft}
                                </div>
                              </div>
                            </article>
                          );
                        })}
                      </div>
                    )
                  ) : null}
                </section>
              );
            })
          )}
        </div>
            </div>
          )}
        </div>
      </div>
      <FadeScrollbar targetRef={scrollRef} />

      {/* 实例目录栏右键菜单（重命名 / 移除目录） */}
      {rootCtxMenu
        ? createPortal(
            <div
              className="inst-lib-ctx-backdrop"
              role="presentation"
              onClick={() => setRootCtxMenu(null)}
              onContextMenu={(e) => {
                e.preventDefault();
                setRootCtxMenu(null);
              }}
            >
              <div
                className="inst-lib-ctx-menu"
                role="menu"
                style={{ left: rootCtxMenu.x, top: rootCtxMenu.y }}
                onClick={(e) => e.stopPropagation()}
              >
                <button
                  type="button"
                  role="menuitem"
                  className="inst-lib-ctx-item"
                  onClick={() => startRenameRoot(rootCtxMenu.root)}
                >
                  <SvgIcon src={editIcon} />
                  <span>{t("instances.renameDirAria")}</span>
                </button>
                {gameRoots.length > 1 ? (
                  <button
                    type="button"
                    role="menuitem"
                    className="inst-lib-ctx-item is-danger"
                    disabled={removingRoot}
                    onClick={() => void handleRemoveRoot(rootCtxMenu.root)}
                  >
                    <SvgIcon src={trashIcon} />
                    <span>{t("instances.removeDir")}</span>
                  </button>
                ) : null}
              </div>
            </div>,
            document.body,
          )
        : null}
    </div>
  );
}
