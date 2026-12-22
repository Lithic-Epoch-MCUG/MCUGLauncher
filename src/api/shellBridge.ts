import { listen } from "@tauri-apps/api/event";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { isDemoMode, isTauri } from "./invoke";

export interface ModMetadataPatch {
  id: string;
  icon?: string;
  name?: string;
  version?: string;
}

export interface InstanceModsPatchEvent {
  instanceId: string;
  patches: ModMetadataPatch[];
}

/**
 * 订阅实例模组网络元信息（图标/标题）的后台增量补齐推送。
 * 非 Tauri 或演示模式下返回空注销函数。
 */
export function onInstanceModsPatch(
  handler: (payload: InstanceModsPatchEvent) => void,
): () => void {
  if (isDemoMode() || !isTauri()) return () => {};
  let disposed = false;
  let unlisten: (() => void) | null = null;
  void listen<InstanceModsPatchEvent>("launcher://instance-mods-patch", (event) => {
    if (!disposed && event.payload) {
      handler(event.payload);
    }
  }).then((stop) => {
    if (disposed) {
      stop();
    } else {
      unlisten = stop;
    }
  });
  return () => {
    disposed = true;
    unlisten?.();
  };
}

/**
 * 桌面壳本地能力桥接（不在 `mcugl.kernel/v1` 内核方法表内）。
 * 演示模式或非 Tauri 环境下返回 false，由调用方优雅回退。
 */
export async function revealInFileManager(path: string): Promise<boolean> {
  if (isDemoMode() || !isTauri()) return false;
  try {
    await revealItemInDir(path);
    return true;
  } catch {
    return false;
  }
}

/** 用系统默认浏览器打开 http/https 外部链接。 */
export async function openExternalUrl(rawUrl: string): Promise<boolean> {
  let parsed: URL;
  try {
    parsed = new URL(rawUrl);
  } catch {
    return false;
  }
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
    return false;
  }
  if (!isDemoMode() && isTauri()) {
    try {
      await openUrl(parsed.toString());
      return true;
    } catch {
      // 回退到 window.open
    }
  }
  window.open(parsed.toString(), "_blank", "noopener,noreferrer");
  return true;
}
