import { DependencyCheckProvider } from "./DependencyCheck";
import { useCallback, useEffect, useRef, useState } from "react";
import { isTauri } from "../api/invoke";
import { appWindow, mainWindowAcceptsPackDrops, openPackImportWindow, sendWindowsFileDrop } from "../api/window";
import PackImport from "./PackImport";
import type { PendingExternalSource } from "../pages/AccountPage";
import { hasPotentialUriDrop, parseAuthlibInjectorDrop } from "../utils/yggdrasilDrop";
import { useToast } from "./toast";
import SvgIcon from "../components/SvgIcon";
import appLogo from "../assets/icons/app-logo.png";
import DiscoverIcon from "../assets/icons/capsule/DiscoverIcon.svg";
import accountIcon from "../assets/icons/capsule/AccountIcon.svg";
import downloadIcon from "../assets/icons/capsule/DownloadIcon.svg";
import instancesIcon from "../assets/icons/capsule/InstancesIcon.svg";
import launchIcon from "../assets/icons/capsule/LaunchIcon.svg";
import settingsIcon from "../assets/icons/capsule/SettingsIcon.svg";
import cubeIcon from "../assets/icons/ui/cube.svg";
import winCloseIcon from "../assets/icons/ui/win-close.svg";
import winMaximizeIcon from "../assets/icons/ui/win-maximize.svg";
import winMinimizeIcon from "../assets/icons/ui/win-minimize.svg";
import winRestoreIcon from "../assets/icons/ui/win-restore.svg";
import AccountPage from "../pages/AccountPage";
import DiscoverPage, { type DiscoverSectionKey } from "../pages/DiscoverPage";
import DownloadPage from "../pages/DownloadPage";
import HomePage from "../pages/HomePage";
import InstanceManagerPage from "../pages/InstanceManagerPage";
import McugProfilePage from "../pages/McugProfilePage";
import SettingsPage, { type SettingsSectionKey } from "../pages/SettingsPage";
import { PluginMountView, usePluginExtensions } from "../state/pluginExtensions";
import McugAccountButton from "./McugAccountButton";
import TopStatus from "./TopStatusButtons";
import { useLauncherCore } from "../state/launcher";
import { useI18n } from "../i18n";
import { NavigationContext, type DownloadDetailTarget } from "./navigation";

type BuiltInPageKey =
  | "home"
  | "discover"
  | "download"
  | "settings"
  | "account"
  | "instances"
  | "mcugProfile";
type PageKey = BuiltInPageKey | `plugin:${string}`;

const NAV: { key: BuiltInPageKey; labelKey: string; icon: string }[] = [
  { key: "home", labelKey: "nav.home", icon: launchIcon },
  { key: "instances", labelKey: "nav.instances", icon: instancesIcon },
  { key: "discover", labelKey: "nav.discover", icon: DiscoverIcon },
  { key: "download", labelKey: "nav.download", icon: downloadIcon },
  { key: "account", labelKey: "nav.account", icon: accountIcon },
  { key: "settings", labelKey: "nav.settings", icon: settingsIcon },
];

/** 应用外壳：全宽顶栏导航 + 铺满窗口的页面宿主（去除了背景套悬浮卡片结构）。 */
export default function Shell() {
  const { error, refreshTasks } = useLauncherCore();
  const { pages: pluginPages, emitHook, setNavigator } = usePluginExtensions();
  const { notify } = useToast();
  const { t } = useI18n();

  const [page, setPage] = useState<PageKey>("home");
  /** 实例管理器要直接展开的实例；undefined 表示显示当前游戏目录的实例列表。 */
  const [instanceTarget, setInstanceTarget] = useState<string | undefined>();
  /** 发现页当前分区；由外壳保存，跨页面跳转时才能直接落到「我的收藏」。 */
  const [discoverSection, setDiscoverSection] = useState<DiscoverSectionKey>("overview");
  /** 从外部跳转到设置页时指定的目标分区（例如「社团账号」）。 */
  const [settingsSectionTarget, setSettingsSectionTarget] = useState<SettingsSectionKey | undefined>();
  /** 从「我的收藏」跳到下载页时要直接打开详情的项目。 */
  const [downloadDetailTarget, setDownloadDetailTarget] = useState<DownloadDetailTarget | null>(null);
  /** 全局拖拽 `authlib-injector:yggdrasil-server:...` 后待预选的外置登录来源。 */
  const [pendingExternalSource, setPendingExternalSource] = useState<PendingExternalSource | null>(null);
  const [dragKind, setDragKind] = useState<"pack" | null>(null);
  const [packImportOpen, setPackImportOpen] = useState(false);
  const [maximized, setMaximized] = useState(false);
  const dragDepthRef = useRef(0);
  const openingPackWindow = useRef(false);

  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    const syncMaximized = () => {
      void appWindow.isMaximized().then((value) => {
        if (!alive) return;
        setMaximized(value);
        document.documentElement.dataset.windowMaximized = value ? "true" : "false";
      });
    };
    syncMaximized();
    void appWindow.onResized(syncMaximized).then((fn) => {
      if (alive) unlisten = fn;
      else fn();
    });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []);

  // 页面切换的淡出淡入：page 是选中态，shown 是正在渲染的页
  const [shown, setShown] = useState<PageKey>("home");
  const [phase, setPhase] = useState<"idle" | "out" | "in">("idle");
  const pageRef = useRef<PageKey>("home");

  /** 切页：先淡出旧页，再换页淡入。 */
  const go = useCallback((next: PageKey) => {
    if (next === pageRef.current) return;
    pageRef.current = next;
    setPage(next);
    setPhase("out");
  }, []);

  useEffect(() => {
    if (phase !== "out") return;
    const timer = window.setTimeout(() => {
      setShown(page);
      setPhase("in");
    }, 100);
    return () => window.clearTimeout(timer);
  }, [phase, page]);

  useEffect(() => {
    if (phase !== "in") return;
    const timer = window.setTimeout(() => setPhase("idle"), 180);
    return () => window.clearTimeout(timer);
  }, [phase]);

  const openAccount = useCallback(() => {
    go("account");
  }, [go]);
  const openMcugProfile = useCallback(() => {
    go("mcugProfile");
  }, [go]);
  const openMcugAccountSettings = useCallback(() => {
    setSettingsSectionTarget("mcugAccount");
    go("settings");
  }, [go]);
  const consumeSettingsSectionTarget = useCallback(() => {
    setSettingsSectionTarget(undefined);
  }, []);
  const openDiscoverFriends = useCallback(() => {
    setDiscoverSection("friends");
    go("discover");
  }, [go]);
  const openDiscoverBookmarks = useCallback(() => {
    setDiscoverSection("bookmarks");
    go("discover");
  }, [go]);
  const openInstanceManager = useCallback((instanceId?: string) => {
    setInstanceTarget(instanceId);
    go("instances");
  }, [go]);
  const openDownload = useCallback(() => {
    go("download");
  }, [go]);
  const openDownloadDetail = useCallback((target: DownloadDetailTarget) => {
    setDownloadDetailTarget(target);
    go("download");
  }, [go]);
  const consumeDownloadDetail = useCallback(() => {
    setDownloadDetailTarget(null);
  }, []);
  /** 顶部导航进入发现时回到默认分区；只有下载页的收藏快捷入口会指定分区。 */
  const goTop = useCallback((key: PageKey) => {
    if (key === "discover") setDiscoverSection("overview");
    if (key === "instances") setInstanceTarget(undefined);
    go(key);
  }, [go]);
  const goHome = useCallback(() => go("home"), [go]);

  // 将导航函数与页面切换事件暴露给前端扩展插件
  useEffect(() => {
    setNavigator((target) => {
      if (
        target === "home"
        || target === "discover"
        || target === "download"
        || target === "settings"
        || target === "account"
        || target === "instances"
        || target.startsWith("plugin:")
      ) {
        go(target as PageKey);
      }
    });
    return () => setNavigator(null);
  }, [go, setNavigator]);

  useEffect(() => {
    emitHook("page:change", { page: shown });
  }, [emitHook, shown]);

  useEffect(() => {
    if (
      typeof page === "string"
      && page.startsWith("plugin:")
      && !pluginPages.some((item) => item.fullKey === page)
    ) {
      go("home");
    }
  }, [go, page, pluginPages]);

  const consumeExternalSource = useCallback((request: PendingExternalSource) => {
    setPendingExternalSource((current) => (current === request ? null : current));
  }, []);

  const openPackImport = useCallback(() => {
    if (!isTauri()) {
      notify(t("shell.importDesktopOnly"));
      return;
    }
    if (mainWindowAcceptsPackDrops()) {
      setPackImportOpen(true);
      return;
    }
    if (openingPackWindow.current) return;
    openingPackWindow.current = true;
    void openPackImportWindow()
      .catch((err: unknown) => {
        notify(err instanceof Error ? err.message : String(err));
        setPackImportOpen(true);
      })
      .finally(() => {
        openingPackWindow.current = false;
      });
  }, [notify]);

  useEffect(() => {
    const classify = (data: DataTransfer | null) => {
      if (data?.types.includes("application/x-mcugl-instance")) return null;
      if (data?.types.includes("Files")) return "pack";
      return hasPotentialUriDrop(data) ? "source" : null;
    };
    const onDrag = (event: DragEvent) => {
      const kind = classify(event.dataTransfer);
      if (!kind) return;
      event.preventDefault();
      if (kind !== "pack") return;
      if (event.type === "dragenter") dragDepthRef.current += 1;
      if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
      setDragKind("pack");
    };
    const resetDrag = () => {
      dragDepthRef.current = 0;
      setDragKind(null);
    };
    const onDragLeave = () => {
      if (dragDepthRef.current > 0) dragDepthRef.current -= 1;
      if (dragDepthRef.current === 0) setDragKind(null);
    };
    const onDrop = (event: DragEvent) => {
      resetDrag();
      const kind = classify(event.dataTransfer);
      const apiUrl = kind === "source" ? parseAuthlibInjectorDrop(event.dataTransfer) : null;
      if (apiUrl) {
        event.preventDefault();
        setPendingExternalSource({ apiUrl });
        go("account");
        return;
      }
      const editable = event.target instanceof Element
        && event.target.closest("input, textarea, [contenteditable]");
      if (kind === "pack" || (kind === "source" && !editable)) event.preventDefault();
      if (kind === "pack" && event.dataTransfer) {
        const transfer = event.dataTransfer;
        if (!mainWindowAcceptsPackDrops()) {
          openPackImport();
        } else if (/Windows/i.test(navigator.userAgent)) {
          openPackImport();
          void sendWindowsFileDrop(transfer).then((sent) => {
            if (!sent) {
              notify(t("shell.dropPathReadFailed"));
            }
          });
        }
      }
    };
    window.addEventListener("dragenter", onDrag);
    window.addEventListener("dragover", onDrag);
    window.addEventListener("dragleave", onDragLeave);
    window.addEventListener("dragend", resetDrag);
    window.addEventListener("blur", resetDrag);
    window.addEventListener("drop", onDrop);
    return () => {
      window.removeEventListener("dragenter", onDrag);
      window.removeEventListener("dragover", onDrag);
      window.removeEventListener("dragleave", onDragLeave);
      window.removeEventListener("dragend", resetDrag);
      window.removeEventListener("blur", resetDrag);
      window.removeEventListener("drop", onDrop);
    };
  }, [go, notify, openPackImport]);

  let content;
  switch (shown) {
    case "home":
      content = <HomePage />;
      break;
    case "discover":
      content = <DiscoverPage section={discoverSection} onSectionChange={setDiscoverSection} />;
      break;
    case "download":
      content = (
        <DownloadPage
          onImportPack={openPackImport}
          initialDetail={downloadDetailTarget}
          onInitialDetailConsumed={consumeDownloadDetail}
        />
      );
      break;
    case "settings":
      content = (
        <SettingsPage
          initialSection={settingsSectionTarget}
          onInitialSectionConsumed={consumeSettingsSectionTarget}
        />
      );
      break;
    case "mcugProfile":
      content = <McugProfilePage />;
      break;
    case "account":
      content = (
        <AccountPage
          pendingExternalSource={pendingExternalSource}
          onExternalSourceConsumed={consumeExternalSource}
        />
      );
      break;
    case "instances":
      content = (
        <InstanceManagerPage
          key={instanceTarget ?? "all"}
          initialInstanceId={instanceTarget}
        />
      );
      break;
    default: {
      const pluginPage = pluginPages.find((item) => item.fullKey === shown);
      content = pluginPage ? (
        <div className="subpage" style={{ padding: 20 }}>
          <PluginMountView
            key={pluginPage.fullKey}
            mount={pluginPage.mount}
            pluginName={pluginPage.pluginName}
          />
        </div>
      ) : (
        <HomePage />
      );
      break;
    }
  }

  const stageClass = ["page-stage", shown === "home" ? "plain" : "panel"].join(" ");
  const fadeClass = [
    "page-fade",
    phase === "out" ? "is-out" : "",
    phase === "in" ? "is-in" : "",
  ]
    .filter((value) => value.length > 0)
    .join(" ");

  return (
    <NavigationContext.Provider
      value={{
        goHome,
        openAccount,
        openMcugProfile,
        openMcugAccountSettings,
        openDiscoverFriends,
        openDiscoverBookmarks,
        openInstanceManager,
        openDownload,
        openDownloadDetail,
      }}
    >
      <DependencyCheckProvider>
      <div className="shell">
        <PackImport
          open={packImportOpen}
          onOpenChange={setPackImportOpen}
          onQueued={() => void refreshTasks().catch(() => {})}
        />

        {/* 顶部全宽自绘标题栏：最左侧默认图标 + 中间拖拽区 + 右侧状态入口与自绘三键 */}
        <header className="shell-topbar">
          <div
            className="shell-brand"
            data-tauri-drag-region
            onMouseDown={(event) => {
              if (event.button === 0 && event.detail === 1) void appWindow.startDragging();
            }}
            onDoubleClick={() => void appWindow.toggleMaximize()}
          >
            <img src={appLogo} alt="MCUG Launcher" className="shell-brand-icon" draggable={false} />
          </div>

          <div
            className="shell-drag-region"
            data-tauri-drag-region
            onMouseDown={(event) => {
              if (event.button === 0 && event.detail === 1) void appWindow.startDragging();
            }}
            onDoubleClick={() => void appWindow.toggleMaximize()}
          />

          <div className="shell-topbar-actions">
            <TopStatus />
            <div className="shell-win-controls" aria-label={t("shell.windowControls")}>
              <button
                type="button"
                className="shell-win-btn"
                aria-label={t("shell.minimize")}
                onClick={() => void appWindow.minimize()}
              >
                <SvgIcon src={winMinimizeIcon} className="shell-win-icon" />
              </button>
              <button
                type="button"
                className="shell-win-btn"
                aria-label={maximized ? t("shell.restore") : t("shell.maximize")}
                onClick={() => void appWindow.toggleMaximize()}
              >
                <SvgIcon src={maximized ? winRestoreIcon : winMaximizeIcon} className="shell-win-icon" />
              </button>
              <button
                type="button"
                className="shell-win-btn is-close"
                aria-label={t("shell.closeWindow")}
                onClick={() => void appWindow.close()}
              >
                <SvgIcon src={winCloseIcon} className="shell-win-icon" />
              </button>
            </div>
          </div>
        </header>

        {/* 主体区：左侧圆形图标导航栏 + 右侧铺满内容区 */}
        <div className="shell-body">
          <aside className="shell-rail">
            <nav className="shell-nav" aria-label={t("nav.main")}>
              {NAV.map((item) => {
                const label = t(item.labelKey);
                const isActive = item.key === page;
                return (
                  <button
                    key={item.key}
                    type="button"
                    data-page={item.key}
                    aria-label={label}
                    aria-pressed={isActive}
                    data-tip={label}
                    data-tip-side="right"
                    data-tip-variant="light"
                    className={`shell-nav-btn${isActive ? " active" : ""}`}
                    onClick={() => goTop(item.key)}
                  >
                    <SvgIcon src={item.icon} className="shell-nav-icon" />
                  </button>
                );
              })}
              {pluginPages.map((item) => {
                const isActive = item.fullKey === page;
                return (
                  <button
                    key={item.fullKey}
                    type="button"
                    data-page={item.fullKey}
                    aria-label={item.label}
                    aria-pressed={isActive}
                    data-tip={item.label}
                    data-tip-side="right"
                    data-tip-variant="light"
                    className={`shell-nav-btn${isActive ? " active" : ""}`}
                    onClick={() => goTop(item.fullKey as PageKey)}
                  >
                    <SvgIcon src={cubeIcon} className="shell-nav-icon" />
                  </button>
                );
              })}
            </nav>
            <McugAccountButton />
          </aside>

          <main className="page-host">
            {error.length > 0 ? <div className="backend-error">{error}</div> : null}
            <div className={stageClass}>
              <div className={fadeClass}>{content}</div>
            </div>
            {dragKind === "pack" ? (
              <div className="yggdrasil-drop-overlay" aria-hidden="true">
                <div className="yggdrasil-drop-card">
                  <div className="yggdrasil-drop-title">{t("shell.dropPack")}</div>
                </div>
              </div>
            ) : null}
          </main>
        </div>
      </div>
      </DependencyCheckProvider>
    </NavigationContext.Provider>
  );
}
