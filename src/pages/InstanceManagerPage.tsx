import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { pickFolder } from "../api/commands/pathPicker";
import { removeGameRoot, saveSettings } from "../api/commands/settings";
import { selectInstance as selectInstanceCommand } from "../api/commands/state";
import FadeScrollbar from "../components/FadeScrollbar";
import SvgIcon from "../components/SvgIcon";
import chevronDownIcon from "../assets/icons/ui/chevron-down.svg";
import closeIcon from "../assets/icons/ui/close.svg";
import cubeIcon from "../assets/icons/ui/cube.svg";
import editIcon from "../assets/icons/ui/edit.svg";
import gearIcon from "../assets/icons/ui/gear.svg";
import trashIcon from "../assets/icons/ui/trash.svg";
import { useI18n } from "../i18n";
import { useFadeSwap } from "../shell/fade";
import {
  defaultRootName,
  loadGameRootAliases,
  normalizeRootKey,
  orderGameRoots,
  resolveGameRootName,
  saveGameRootAlias,
} from "../shell/gameRootPrefs";
import { useNavigation } from "../shell/navigation";
import { useToast } from "../shell/toast";
import { useLauncher } from "../state/launcher";
import type { InstanceInfo } from "../types/launcher";
import InstancesPage from "./InstancesPage";
import { getPinnedInstanceTabs, setPinnedInstanceTabs, type PinnedInstanceTab } from "./instanceTabs";
import "../components/SectionNav.css";
import "../components/SplitPage.css";
import "./InstanceManagerPage.css";

function validInstances(items: InstanceInfo[]): InstanceInfo[] {
  return items.filter((item) => item.name.length > 0 && !item.isPlaceholder);
}

/**
 * 实例管理器：左栏提供「游戏目录」下拉选择与按目录分组的实例设置标签下拉栏，
 * 右栏展示当前目录的实例清单或所选实例的详细设置。
 */
interface InstanceManagerPageProps {
  /** 进入页面时直接展开设置的实例；不传则显示当前游戏目录的实例列表。 */
  initialInstanceId?: string;
}

export default function InstanceManagerPage({ initialInstanceId }: InstanceManagerPageProps) {
  const { instances: instanceCatalog, overview, settings, resourceVersions, refreshState, refreshSettingsResources } =
    useLauncher();
  const { notify } = useToast();
  const { goHome } = useNavigation();
  const { t } = useI18n();
  const instances = useMemo(
    () => (instanceCatalog ? validInstances(instanceCatalog.items) : []),
    [instanceCatalog],
  );
  const currentId = overview?.selectedInstanceId ?? "";
  const activeRoot = settings?.root ?? "";
  const activeRootKey = normalizeRootKey(activeRoot);

  /** 去重并固定顺序后的游戏目录列表，切换选中目录时不改变其位置 */
  const gameRoots = useMemo(
    () => orderGameRoots([...(settings?.gameRoots ?? []), activeRoot]),
    [settings?.gameRoots, activeRoot],
  );
  /** 游戏目录自定义名称映射 */
  const [rootAliases, setRootAliases] = useState<Record<string, string>>(() => loadGameRootAliases());
  const [renamingRoot, setRenamingRoot] = useState(false);
  const [renameDraft, setRenameDraft] = useState("");
  const [confirmRemoveRoot, setConfirmRemoveRoot] = useState(false);
  const [removingRoot, setRemovingRoot] = useState(false);
  const skipBlurCommitRef = useRef(false);

  useEffect(() => {
    setRenamingRoot(false);
    setConfirmRemoveRoot(false);
  }, [activeRootKey]);

  const startRenameRoot = () => {
    if (!activeRoot) return;
    skipBlurCommitRef.current = false;
    setRenameDraft(resolveGameRootName(activeRoot, rootAliases));
    setRenamingRoot(true);
  };

  const commitRenameRoot = () => {
    skipBlurCommitRef.current = true;
    if (!activeRoot) {
      setRenamingRoot(false);
      return;
    }
    const trimmed = renameDraft.trim();
    const isDefault = trimmed === defaultRootName(activeRoot);
    const next = saveGameRootAlias(activeRoot, isDefault ? "" : trimmed);
    setRootAliases(next);
    setRenamingRoot(false);
  };

  const cancelRenameRoot = () => {
    skipBlurCommitRef.current = true;
    setRenamingRoot(false);
  };

  /** 固定到左栏的实例标签，跨目录保留；重新进入页面时从模块级 store 恢复 */
  const [pinned, setPinned] = useState<PinnedInstanceTab[]>(() => {
    const stored = [...getPinnedInstanceTabs()];
    if (!initialInstanceId) return stored;
    if (stored.some((tab) => tab.id === initialInstanceId)) return stored;
    const found = instances.find((entry) => entry.id === initialInstanceId);
    return [
      ...stored,
      {
        id: initialInstanceId,
        displayName: found?.displayName ?? initialInstanceId,
        root: activeRoot,
      },
    ];
  });

  /** 当前目录实例列表刷新后，同步更新同目录已固定标签的显示名（兼容改名与初始补全） */
  useEffect(() => {
    if (instances.length === 0) return;
    setPinned((current) => {
      let changed = false;
      const next = current.map((tab) => {
        const matched = instances.find((entry) => entry.id === tab.id);
        if (!matched) return tab;
        const nextRoot = tab.root || activeRoot;
        if (tab.displayName === matched.displayName && tab.root === nextRoot) return tab;
        changed = true;
        return { ...tab, displayName: matched.displayName, root: nextRoot };
      });
      return changed ? next : current;
    });
  }, [instances, activeRoot]);

  /** 离开页面后仍保留已打开的标签，下次进入继续显示 */
  useEffect(() => {
    setPinnedInstanceTabs(pinned);
  }, [pinned]);

  /** 左栏「游戏目录」下拉开关（默认展开，方便直接切目录） */
  const [rootsOpen, setRootsOpen] = useState(true);
  /** 左栏各目录「实例设置标签页」下拉开关；未记录的目录默认展开当前目录 */
  const [pinnedGroupOpen, setPinnedGroupOpen] = useState<Record<string, boolean>>({});
  /** 切换目录时，自动展开新选中目录对应的实例设置标签页栏 */
  useEffect(() => {
    if (!activeRootKey) return;
    setPinnedGroupOpen((current) => (current[activeRootKey] ? current : { ...current, [activeRootKey]: true }));
  }, [activeRootKey]);

  /** 正在播放移除动画的标签；动画结束后才真正从 pinned 里移除 */
  const [closing, setClosing] = useState<string[]>([]);
  const closingTimers = useRef<number[]>([]);
  /** 正在切换启动实例的 id，切换期间禁用列表避免连点 */
  const [switching, setSwitching] = useState("");
  const [switchingRoot, setSwitchingRoot] = useState(false);
  /** 切换游戏目录时驱动右栏先淡出、新目录数据就绪后再淡入 */
  const [rootFading, setRootFading] = useState(false);

  useEffect(
    () => () => {
      closingTimers.current.forEach((timer) => window.clearTimeout(timer));
    },
    [],
  );

  const [active, setActive] = useState<string>(initialInstanceId ?? "all");
  /** 右栏内容跟随 fade 后的 shown，切换才有淡出淡入 */
  const { shown, out } = useFadeSwap(active);
  const contentOut = out || rootFading;
  const contentRef = useRef<HTMLDivElement>(null);
  const isListView = shown === "all";

  useLayoutEffect(() => {
    contentRef.current?.scrollTo({ top: 0 });
  }, [shown, activeRootKey]);

  /** 切换游戏目录：先等旧内容完全淡出，再刷新前端目录与实例列表，渲染就绪后平滑淡入 */
  const openGameRoot = async (path: string, targetActive = "all") => {
    if (switchingRoot) return;
    if (normalizeRootKey(path) === activeRootKey) {
      setActive(targetActive);
      return;
    }
    setSwitchingRoot(true);
    setRootFading(true);
    try {
      const fadeOutDone = new Promise<void>((resolve) => {
        window.setTimeout(resolve, 140);
      });
      // 后端保存配置与淡出并行，但必须等淡出结束后再刷新状态，避免淡出途中内容突然跳变
      const [result] = await Promise.all([
        saveSettings({ root: path }, resourceVersions.settings?.revision ?? 0),
        fadeOutDone,
      ]);
      await refreshSettingsResources(result.changed);
      setActive(targetActive);
      await new Promise<void>((resolve) => {
        window.requestAnimationFrame(() => resolve());
      });
    } catch (error) {
      notify(error instanceof Error ? error.message : String(error));
    } finally {
      setRootFading(false);
      setSwitchingRoot(false);
    }
  };

  /** 添加新游戏目录并立即切换到该目录 */
  const addGameDirectory = async () => {
    try {
      const path = await pickFolder({ title: t("home.pickRootTitle") });
      if (path) await openGameRoot(path, "all");
    } catch (error) {
      notify(error instanceof Error ? error.message : t("home.pickRootFailed"));
    }
  };

  /** 从已登记列表移除当前游戏目录（不删除磁盘文件） */
  const handleRemoveActiveRoot = async () => {
    if (!activeRoot || removingRoot || gameRoots.length <= 1) return;
    if (!confirmRemoveRoot) {
      setConfirmRemoveRoot(true);
      return;
    }
    setRemovingRoot(true);
    try {
      const result = await removeGameRoot(activeRoot, resourceVersions.settings?.revision ?? 0);
      setPinned((current) => current.filter((tab) => normalizeRootKey(tab.root) !== activeRootKey));
      await refreshSettingsResources(result.changed);
      setActive("all");
      setConfirmRemoveRoot(false);
      notify(t("instances.removedRootNotify"));
    } catch (error) {
      notify(error instanceof Error ? error.message : String(error));
    } finally {
      setRemovingRoot(false);
    }
  };

  /** 把实例固定到左栏（归入当前目录分组）并打开它的设置 */
  const openInstance = (id: string) => {
    const found = instances.find((entry) => entry.id === id);
    setPinned((current) => {
      if (current.some((tab) => tab.id === id)) return current;
      return [
        ...current,
        {
          id,
          displayName: found?.displayName ?? id,
          root: activeRoot,
        },
      ];
    });
    if (activeRootKey) {
      setPinnedGroupOpen((current) => ({ ...current, [activeRootKey]: true }));
    }
    setActive(id);
  };

  /** 点击左栏已固定的实例标签：若属于其它游戏目录，先切回该目录再打开设置 */
  const selectPinnedTab = async (tab: PinnedInstanceTab) => {
    if (tab.root && normalizeRootKey(tab.root) !== activeRootKey) {
      await openGameRoot(tab.root, tab.id);
      return;
    }
    setActive(tab.id);
  };

  /** 点实例框本身：切换启动页的当前实例，并退回启动页 */
  const chooseInstance = async (item: InstanceInfo) => {
    if (switching.length > 0) return;
    if (item.id === currentId) {
      goHome();
      return;
    }
    setSwitching(item.id);
    try {
      await selectInstanceCommand(item.id);
      await refreshState();
      goHome();
    } catch (error) {
      notify(error instanceof Error ? error.message : String(error));
    } finally {
      setSwitching("");
    }
  };

  /** × 取消固定：标签先播移除动画，结束后才真正移除；当前页立即回当前目录实例列表 */
  const unpin = (id: string) => {
    if (closing.includes(id)) return;
    setActive((current) => (current === id ? "all" : current));
    setClosing((current) => (current.includes(id) ? current : [...current, id]));
    const timer = window.setTimeout(() => {
      setPinned((current) => current.filter((entry) => entry.id !== id));
      setClosing((current) => current.filter((entry) => entry !== id));
    }, 200);
    closingTimers.current.push(timer);
  };

  /** 右栏实例设置内部切换了实例（下拉）：保持固定列表与右栏一致 */
  const handleInnerSelect = (id: string) => {
    openInstance(id);
  };

  /** 按目录分组已打开的实例设置标签页，当前选中的游戏目录始终优先排在最前 */
  const pinnedGroups = useMemo(() => {
    const map = new Map<string, { key: string; root: string; tabs: PinnedInstanceTab[] }>();
    for (const tab of pinned) {
      const key = normalizeRootKey(tab.root);
      const existing = map.get(key);
      if (existing) {
        existing.tabs.push(tab);
      } else {
        map.set(key, { key, root: tab.root, tabs: [tab] });
      }
    }
    const groups = [...map.values()];
    groups.sort((a, b) => {
      const aActive = a.key === activeRootKey ? 0 : 1;
      const bActive = b.key === activeRootKey ? 0 : 1;
      return aActive - bActive;
    });
    return groups;
  }, [pinned, activeRootKey]);

  const current = instances.find((item) => item.id === currentId);

  return (
    <div className="extras split-page">
      <aside className="extras-nav">
        <nav className="section-nav" aria-label={t("instances.managerNavAria")}>
          {/* 统一后的「游戏目录」下拉框：点击展开具体目录，点击目录在右栏显示该目录实例列表 */}
          <div className="section-group im-dropdown-group">
            <button
              type="button"
              className={`section-item im-dropdown-head${active === "all" && !rootsOpen ? " selected" : ""}`}
              aria-expanded={rootsOpen}
              onClick={() => setRootsOpen((open) => !open)}
            >
              <span className="section-label">{t("instances.gameRoots")}</span>
              <span className={`im-dropdown-caret${rootsOpen ? " is-open" : ""}`} aria-hidden="true">
                <SvgIcon src={chevronDownIcon} />
              </span>
            </button>

            <div className={`im-dropdown-collapse${rootsOpen ? " is-open" : ""}`} aria-hidden={!rootsOpen}>
              <div className="im-dropdown-inner">
                <div className="im-dropdown-list">
                  {gameRoots.length === 0 ? (
                    <span className="im-dropdown-empty">{t("instances.noGameRoots")}</span>
                  ) : (
                    gameRoots.map((path) => {
                      const isCurrentRoot = normalizeRootKey(path) === activeRootKey;
                      const isSelected = isCurrentRoot && active === "all";
                      return (
                        <button
                          key={path}
                          type="button"
                          className={`section-item im-dir-item${isSelected ? " selected" : ""}${
                            isCurrentRoot && !isSelected ? " is-active-root" : ""
                          }`}
                          disabled={switchingRoot}
                          data-tip={path}
                          data-tip-side="right"
                          onClick={() => void openGameRoot(path, "all")}
                        >
                          <span className="section-label">{resolveGameRootName(path, rootAliases)}</span>
                          {isCurrentRoot ? <span className="im-root-dot" aria-hidden="true" /> : null}
                        </button>
                      );
                    })
                  )}
                  <button
                    type="button"
                    className="section-item im-dir-add"
                    disabled={switchingRoot || !settings}
                    onClick={() => void addGameDirectory()}
                  >
                    <span className="section-label">{t("instances.addGameRoot")}</span>
                  </button>
                </div>
              </div>
            </div>
          </div>

          {/* 按目录分组的实例设置标签页下拉栏：当前目录优先显示，切目录不消失 */}
          {pinnedGroups.map((group) => {
            const isCurrentRootGroup = group.key === activeRootKey;
            const isOpen = pinnedGroupOpen[group.key] ?? isCurrentRootGroup;
            const groupTitle = group.root ? resolveGameRootName(group.root, rootAliases) : t("instances.instanceSettings");
            return (
              <div
                key={group.key || "__default__"}
                className={`section-group im-pinned-group${isCurrentRootGroup ? " is-current-root" : ""}`}
              >
                <button
                  type="button"
                  className="section-item im-dropdown-head im-pinned-head"
                  aria-expanded={isOpen}
                  data-tip={group.root || undefined}
                  data-tip-side="right"
                  onClick={() =>
                    setPinnedGroupOpen((current) => ({
                      ...current,
                      [group.key]: !isOpen,
                    }))
                  }
                >
                  <span className="section-label">{groupTitle}</span>
                  <span className="im-dropdown-count">{group.tabs.length}</span>
                  <span className={`im-dropdown-caret${isOpen ? " is-open" : ""}`} aria-hidden="true">
                    <SvgIcon src={chevronDownIcon} />
                  </span>
                </button>

                <div className={`im-dropdown-collapse${isOpen ? " is-open" : ""}`} aria-hidden={!isOpen}>
                  <div className="im-dropdown-inner">
                    <div className="im-dropdown-list">
                      {group.tabs.map((tab) => {
                        const isClosing = closing.includes(tab.id);
                        return (
                          <div
                            key={tab.id}
                            className={`section-item im-tab${active === tab.id && !isClosing ? " selected" : ""}${
                              isClosing ? " is-closing" : ""
                            }`}
                          >
                            <button
                              type="button"
                              className="im-tab-main"
                              disabled={switchingRoot}
                              data-tip={tab.displayName}
                              data-tip-side="right"
                              onClick={() => void selectPinnedTab(tab)}
                            >
                              <span className="section-label">{tab.displayName}</span>
                            </button>
                            {isClosing ? null : (
                              <button
                                type="button"
                                className="im-close"
                                aria-label={t("instances.unpinAria", { name: tab.displayName })}
                                onClick={() => unpin(tab.id)}
                              >
                                <SvgIcon src={closeIcon} />
                              </button>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  </div>
                </div>
              </div>
            );
          })}
        </nav>
      </aside>

      <div className="split-body">
        <div className="fade-scroll-shell">
          <div
            ref={contentRef}
            className={`split-content${contentOut ? " is-out" : ""}${isListView ? " fade-scroll-target im-scroll" : ""}`}
          >
            {shown === "all" ? (
              <div className="im-all">
                <div className="im-directory-header">
                  <div className="im-directory-title-row">
                    {renamingRoot && activeRoot ? (
                      <input
                        type="text"
                        className="page-title im-directory-rename-input"
                        value={renameDraft}
                        placeholder={defaultRootName(activeRoot)}
                        aria-label={t("instances.renameRootAria")}
                        autoFocus
                        onFocus={(event) => event.currentTarget.select()}
                        onChange={(event) => setRenameDraft(event.target.value)}
                        onBlur={() => {
                          if (skipBlurCommitRef.current) {
                            skipBlurCommitRef.current = false;
                            return;
                          }
                          commitRenameRoot();
                        }}
                        onKeyDown={(event) => {
                          if (event.key === "Enter") {
                            event.preventDefault();
                            commitRenameRoot();
                          } else if (event.key === "Escape") {
                            event.preventDefault();
                            cancelRenameRoot();
                          }
                        }}
                      />
                    ) : (
                      <h1 className="page-title">
                        {activeRoot ? resolveGameRootName(activeRoot, rootAliases) : t("instances.gameRoots")}
                      </h1>
                    )}
                  </div>
                  {activeRoot && !renamingRoot ? (
                    <div className="im-directory-actions">
                      <button
                        type="button"
                        className="im-rename-btn"
                        aria-label={t("instances.renameDirAria")}
                        data-tip={t("common.rename")}
                        data-tip-side="left"
                        onClick={startRenameRoot}
                      >
                        <SvgIcon src={editIcon} />
                      </button>
                      {gameRoots.length > 1 ? (
                        confirmRemoveRoot ? (
                          <div className="im-remove-confirm">
                            <button
                              type="button"
                              className="btn ghost im-remove-confirm-btn is-danger"
                              disabled={removingRoot}
                              onClick={() => void handleRemoveActiveRoot()}
                            >
                              {removingRoot ? t("instances.removing") : t("instances.confirmRemove")}
                            </button>
                            <button
                              type="button"
                              className="btn ghost im-remove-confirm-btn"
                              disabled={removingRoot}
                              onClick={() => setConfirmRemoveRoot(false)}
                            >
                              {t("common.cancel")}
                            </button>
                          </div>
                        ) : (
                          <button
                            type="button"
                            className="im-rename-btn is-danger"
                            aria-label={t("instances.removeRootAria")}
                            data-tip={t("instances.removeRootTip")}
                            data-tip-side="left"
                            disabled={removingRoot}
                            onClick={() => void handleRemoveActiveRoot()}
                          >
                            <SvgIcon src={trashIcon} />
                          </button>
                        )
                      ) : null}
                    </div>
                  ) : null}
                </div>
                {activeRoot ? <p className="muted im-directory-path">{activeRoot}</p> : null}
                {instances.length > 0 ? (
                  <p className="muted">
                    {t("instances.summaryCount", {
                      count: instances.length,
                      current: current?.displayName ?? t("instances.notSelected"),
                    })}
                  </p>
                ) : null}
                {instances.length === 0 ? (
                  <div className="empty">{t("instances.emptyInRoot")}</div>
                ) : (
                <div className="im-all-list">
                  {instances.map((item) => {
                    const isCurrent = item.id === currentId;
                    return (
                      <div
                        key={item.id}
                        className={`im-all-item${isCurrent ? " is-current" : ""}${
                          switching === item.id ? " is-switching" : ""
                        }`}
                      >
                        <button
                          type="button"
                          className="im-all-main"
                          aria-current={isCurrent}
                          disabled={switching.length > 0}
                          data-guide-tip="lmb+cube|rmb+gear"
                          data-tip-side="top"
                          onClick={() => void chooseInstance(item)}
                          onContextMenu={(event) => {
                            event.preventDefault();
                            openInstance(item.id);
                          }}
                        >
                          <SvgIcon src={cubeIcon} className="im-all-icon" />
                          <span className="im-all-text">
                            <span className="im-all-name">{item.displayName}</span>
                            <span className="im-all-sub">
                              {item.minecraft} · {item.loader}
                            </span>
                          </span>
                        </button>

                        <button
                          type="button"
                          className="im-all-settings"
                          aria-label={t("instances.openSettingsAria", { name: item.displayName })}
                          onClick={() => openInstance(item.id)}
                        >
                          <SvgIcon src={gearIcon} />
                        </button>
                      </div>
                    );
                  })}
                </div>
                )}
              </div>
            ) : (
              <InstancesPage selectedId={shown} onSelectInstance={handleInnerSelect} />
            )}
          </div>
          {isListView ? <FadeScrollbar targetRef={contentRef} /> : null}
        </div>
      </div>
    </div>
  );
}
