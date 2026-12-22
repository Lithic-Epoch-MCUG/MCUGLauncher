import type { JavaInfo } from "../types/launcher";
import { cleanJavaPath } from "./javaDisplayPreference";

const PREFS_KEY = "mcugl.launch.javaListPrefs";

export interface JavaListPrefs {
  /** 用户调整后的路径顺序（归一化小写键） */
  order: string[];
  /** 用户手动导入的自定义 Java 路径 */
  customPaths: string[];
  /** 用户从列表移除（隐藏）的 Java 路径（归一化小写键） */
  hiddenKeys: string[];
}

export function normalizeJavaKey(path: string): string {
  return cleanJavaPath(path).replace(/\//g, "\\").toLowerCase();
}

export function loadJavaListPrefs(): JavaListPrefs {
  try {
    const raw = window.localStorage.getItem(PREFS_KEY);
    if (!raw) return { order: [], customPaths: [], hiddenKeys: [] };
    const parsed = JSON.parse(raw) as Partial<JavaListPrefs>;
    return {
      order: Array.isArray(parsed.order) ? parsed.order.filter((v): v is string => typeof v === "string") : [],
      customPaths: Array.isArray(parsed.customPaths)
        ? parsed.customPaths.filter((v): v is string => typeof v === "string")
        : [],
      hiddenKeys: Array.isArray(parsed.hiddenKeys)
        ? parsed.hiddenKeys.filter((v): v is string => typeof v === "string")
        : [],
    };
  } catch {
    return { order: [], customPaths: [], hiddenKeys: [] };
  }
}

export function saveJavaListPrefs(prefs: JavaListPrefs): void {
  window.localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
}

/** 合并扫描到的 Java 与手动导入的 Java，过滤隐藏项，并按用户自定义顺序排列。 */
export function buildVisibleJavaList(scanned: JavaInfo[], prefs: JavaListPrefs): JavaInfo[] {
  const hidden = new Set(prefs.hiddenKeys);
  const byKey = new Map<string, JavaInfo>();

  for (const item of scanned) {
    const cleaned = cleanJavaPath(item.path);
    const key = normalizeJavaKey(cleaned);
    if (!key || hidden.has(key) || byKey.has(key)) continue;
    byKey.set(key, { ...item, path: cleaned });
  }

  for (const rawCustom of prefs.customPaths) {
    const cleaned = cleanJavaPath(rawCustom);
    const key = normalizeJavaKey(cleaned);
    if (!key || hidden.has(key) || byKey.has(key)) continue;
    byKey.set(key, {
      path: cleaned,
      major: 0,
      arch: "",
      vendor: "自定义",
      error: "",
    });
  }

  const ordered: JavaInfo[] = [];
  for (const key of prefs.order) {
    const found = byKey.get(key);
    if (found) {
      ordered.push(found);
      byKey.delete(key);
    }
  }
  for (const remaining of byKey.values()) {
    ordered.push(remaining);
  }
  return ordered;
}
