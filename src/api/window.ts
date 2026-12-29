import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";

const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
const PACK_IMPORT_WINDOW = "pack-import";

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
    await existing.setFocus();
    return;
  }
  const importer = new WebviewWindow(PACK_IMPORT_WINDOW, {
    url: "index.html?pack-import=1",
    title: "导入整合包",
    width: 540,
    height: 480,
    center: true,
    parent: getCurrentWindow().label,
  });
  await new Promise<void>((resolve, reject) => {
    void importer.once("tauri://created", () => resolve()).catch(reject);
    void importer.once("tauri://error", ({ payload }) => reject(new Error(String(payload)))).catch(reject);
  });
}

export type CommunitySubmitWindowKind = "announcement" | "recommendation" | "quote";

/** 为社区投稿（公告/推荐/语录）单独开启独立窗口，避免占用启动器主界面。 */
export async function openCommunitySubmitWindow(
  kind: CommunitySubmitWindowKind,
  title: string,
  onClosed?: () => void,
): Promise<boolean> {
  if (!inTauri) return false;
  const label = `community-submit-${kind}`;
  const existing = await WebviewWindow.getByLabel(label);
  if (existing) {
    await existing.setFocus();
    return true;
  }
  const theme = document.documentElement.dataset.theme ?? "";
  const dims =
    kind === "announcement"
      ? { width: 580, height: 660 }
      : kind === "recommendation"
        ? { width: 560, height: 610 }
        : { width: 520, height: 470 };
  const params = new URLSearchParams({ "community-submit": kind });
  if (theme) params.set("theme", theme);

  const child = new WebviewWindow(label, {
    url: `index.html?${params.toString()}`,
    title,
    width: dims.width,
    height: dims.height,
    minWidth: 460,
    minHeight: 420,
    center: true,
    parent: getCurrentWindow().label,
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
