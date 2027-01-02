import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";

const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
const PACK_IMPORT_WINDOW = "pack-import";
const WINDOW_CONTROLS_STYLE_EVENT = "mcugl:window-controls-style";
const THEME_PREFERENCE_EVENT = "mcugl:theme-preference";

type WindowsWebView = EventTarget & {
  postMessageWithAdditionalObjects?: (message: string, objects: (File | FileSystemHandle)[]) => void;
};

function windowsWebView(): WindowsWebView | undefined {
  return (window as Window & { chrome?: { webview?: WindowsWebView } }).chrome?.webview;
}

export function mainWindowAcceptsPackDrops(): boolean {
  return inTauri && /Linux|Windows/i.test(navigator.userAgent);
}

export async function sendWindowsFileDrop(transfer: DataTransfer): Promise<boolean> {
  const webview = windowsWebView();
  if (!webview?.postMessageWithAdditionalObjects) return false;
  const items = Array.from(transfer.items).filter((item) => item.kind === "file").slice(0, 2);
  const files = Array.from(transfer.files).slice(0, 2);
  const objects = await Promise.all(items.map(async (item) => {
    const file = item.getAsFile();
    if (!item.webkitGetAsEntry()?.isDirectory && file) return file;
    const directoryItem = item as DataTransferItem & {
      getAsFileSystemHandle?: () => Promise<FileSystemHandle | null>;
    };
    try {
      return await directoryItem.getAsFileSystemHandle?.() ?? file;
    } catch {
      return file;
    }
  }));
  const attachments = objects.every((item): item is File | FileSystemHandle => item !== null)
    && objects.length ? objects : files;
  if (!attachments.length || attachments.length < items.length) return false;
  try {
    webview.postMessageWithAdditionalObjects("mcugl:resolve-dropped-files", attachments);
  } catch {
    if (attachments === files || files.length !== attachments.length) return false;
    try {
      webview.postMessageWithAdditionalObjects("mcugl:resolve-dropped-files", files);
    } catch {
      return false;
    }
  }
  return true;
}

export async function listenForFileDrops(onDrop: (paths: string[]) => void): Promise<() => void> {
  if (!inTauri) return () => {};
  const webview = windowsWebView();
  if (webview) {
    const listener = (event: Event) => {
      const data = (event as MessageEvent<unknown>).data;
      if (!data || typeof data !== "object") return;
      const { kind, paths } = data as { kind?: unknown; paths?: unknown };
      if (kind === "mcugl:dropped-files" && Array.isArray(paths) && paths.every((path) => typeof path === "string")) {
        onDrop(paths);
      }
    };
    webview.addEventListener("message", listener);
    return () => webview.removeEventListener("message", listener);
  }
  return getCurrentWebview().onDragDropEvent(({ payload }) => {
    if (payload.type === "drop") {
      const localPaths = payload.paths.filter((path) => /^(?:\/|[a-z]:[\\/]|\\\\)/i.test(path));
      if (localPaths.length) onDrop(localPaths);
    }
  });
}

export async function openPackImportWindow(): Promise<void> {
  const existing = await WebviewWindow.getByLabel(PACK_IMPORT_WINDOW);
  if (existing) {
    try {
      await existing.unminimize();
    } catch {
      /* 未最小化时忽略 */
    }
    await existing.setFocus();
    return;
  }
  const customCorners = document.documentElement.dataset.windowCorners === "custom";
  const isMac = /Mac/i.test(navigator.platform || navigator.userAgent);
  const params = new URLSearchParams({ "pack-import": "1" });
  if (customCorners) params.set("corners", "custom");

  const importer = new WebviewWindow(PACK_IMPORT_WINDOW, {
    url: `index.html?${params.toString()}`,
    title: "导入整合包",
    width: 580,
    height: 520,
    minWidth: 460,
    minHeight: 400,
    center: true,
    decorations: false,
    skipTaskbar: false,
    ...(customCorners && !isMac ? { transparent: true } : {}),
  });
  await new Promise<void>((resolve, reject) => {
    void importer.once("tauri://created", () => resolve()).catch(reject);
    void importer.once("tauri://error", ({ payload }) => reject(new Error(String(payload)))).catch(reject);
  });
}

/** 跨窗口广播标题栏三键样式切换（Windows / macOS）。 */
export function broadcastWindowControlsStyle(style: "win" | "mac"): void {
  if (!inTauri) return;
  void emit(WINDOW_CONTROLS_STYLE_EVENT, style).catch(() => undefined);
}

/** 监听来自其他窗口的标题栏三键样式变更。 */
export async function listenWindowControlsStyle(
  onStyle: (style: "win" | "mac") => void,
): Promise<() => void> {
  if (!inTauri) return () => {};
  try {
    return await listen<string>(WINDOW_CONTROLS_STYLE_EVENT, ({ payload }) => {
      if (payload === "win" || payload === "mac") onStyle(payload);
    });
  } catch {
    return () => {};
  }
}

/** 跨窗口广播深浅色与主题色变更。 */
export function broadcastThemePreference(): void {
  if (!inTauri) return;
  void emit(THEME_PREFERENCE_EVENT, null).catch(() => undefined);
}

/** 监听来自其他窗口的深浅色与主题色变更。 */
export async function listenThemePreference(onChange: () => void): Promise<() => void> {
  if (!inTauri) return () => {};
  try {
    return await listen(THEME_PREFERENCE_EVENT, () => onChange());
  } catch {
    return () => {};
  }
}

export type CommunitySubmitWindowKind = "announcement" | "server" | "recommendation" | "quote";

const COMMUNITY_SUBMIT_WINDOW = "community-submit";
const COMMUNITY_SUBMIT_KIND_EVENT = "mcugl:community-submit-kind";

/** 为社区投稿（公告/服务器/推荐/语录）开启独立无边框自绘壳层窗口；若窗口已打开则切换至对应 Tab 并聚焦。 */
export async function openCommunitySubmitWindow(
  kind: CommunitySubmitWindowKind,
  title: string,
  onClosed?: () => void,
): Promise<boolean> {
  if (!inTauri) return false;
  const existing = await WebviewWindow.getByLabel(COMMUNITY_SUBMIT_WINDOW);
  if (existing) {
    try {
      await existing.unminimize();
    } catch {
      /* 未最小化时忽略 */
    }
    try {
      await existing.setTitle(title);
    } catch {
      /* 忽略标题更新异常 */
    }
    try {
      await existing.emit(COMMUNITY_SUBMIT_KIND_EVENT, kind);
    } catch {
      /* 忽略事件派发异常 */
    }
    await existing.setFocus();
    return true;
  }
  const theme = document.documentElement.dataset.theme ?? "";
  const customCorners = document.documentElement.dataset.windowCorners === "custom";
  const isMac = /Mac/i.test(navigator.platform || navigator.userAgent);
  const params = new URLSearchParams({ "community-submit": kind });
  if (theme) params.set("theme", theme);
  if (customCorners) params.set("corners", "custom");

  const child = new WebviewWindow(COMMUNITY_SUBMIT_WINDOW, {
    url: `index.html?${params.toString()}`,
    title,
    width: 1080,
    height: 740,
    minWidth: 780,
    minHeight: 540,
    center: true,
    decorations: false,
    skipTaskbar: false,
    ...(customCorners && !isMac ? { transparent: true } : {}),
  });
  if (onClosed) {
    void child.once("tauri://destroyed", () => onClosed()).catch(() => undefined);
  }
  await new Promise<void>((resolve, reject) => {
    void child.once("tauri://created", () => resolve()).catch(reject);
    void child.once("tauri://error", ({ payload }) => reject(new Error(String(payload)))).catch(reject);
  });
  return true;
}

/** 在投稿子窗口内监听主窗口发来的 Tab 切换事件。 */
export async function listenCommunitySubmitKind(
  onKind: (kind: CommunitySubmitWindowKind) => void,
): Promise<() => void> {
  if (!inTauri) return () => {};
  try {
    return await getCurrentWindow().listen<string>(COMMUNITY_SUBMIT_KIND_EVENT, ({ payload }) => {
      if (
        payload === "announcement" ||
        payload === "server" ||
        payload === "recommendation" ||
        payload === "quote"
      ) {
        onKind(payload);
      }
    });
  } catch {
    return () => {};
  }
}

async function run(action: (win: ReturnType<typeof getCurrentWindow>) => Promise<void>): Promise<void> {
  if (!inTauri) return;
  try {
    await action(getCurrentWindow());
  } catch {
    /* 浏览器预览或权限不足时忽略 */
  }
}

/** 自定义标题栏的窗口操作；非 Tauri 环境下静默降级。 */
export const appWindow = {
  minimize: () => run((win) => win.minimize()),
  toggleMaximize: () => run((win) => win.toggleMaximize()),
  close: () => run((win) => win.close()),
  startDragging: () => run((win) => win.startDragging()),
  isMaximized: async (): Promise<boolean> => {
    if (!inTauri) return false;
    try {
      return await getCurrentWindow().isMaximized();
    } catch {
      return false;
    }
  },
  onResized: async (handler: () => void): Promise<() => void> => {
    if (!inTauri) return () => {};
    try {
      return await getCurrentWindow().onResized(handler);
    } catch {
      return () => {};
    }
  },
};
