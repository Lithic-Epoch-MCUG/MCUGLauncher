import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";

const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
const PACK_IMPORT_WINDOW = "pack-import";

export function mainWindowAcceptsPackDrops(): boolean {
  return inTauri && /Linux/i.test(navigator.userAgent);
}

export async function listenForFileDrops(onDrop: (paths: string[]) => void): Promise<() => void> {
  if (!inTauri) return () => {};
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
};
