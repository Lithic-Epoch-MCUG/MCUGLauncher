import { translate } from "../i18n";

const ORDER_STORAGE_KEY = "mcugl.gameRootOrder.v1";
const ALIAS_STORAGE_KEY = "mcugl.gameRootAliases.v1";

/** 归一化目录路径，用于跨目录分组、排序与别名键匹配（忽略末尾斜杠与大小写差异）。 */
export function normalizeRootKey(path: string): string {
  return path.trim().replace(/[\\/]+$/, "").toLowerCase();
}

/** 判断是否为官方 Minecraft 启动器默认游戏目录。 */
export function isOfficialLauncherRoot(path: string): boolean {
  const normalized = path.trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  if (!normalized) return false;
  if (normalized.endsWith("/appdata/roaming/.minecraft")) return true;
  if (normalized.endsWith("/library/application support/minecraft")) return true;
  return /^\/(home\/[^/]+|root)\/\.minecraft$/.test(normalized);
}

/** 提取目录默认显示名：官方启动器目录默认显示「官方启动器文件夹」，其余取末级文件夹名。 */
export function defaultRootName(path: string): string {
  if (isOfficialLauncherRoot(path)) return translate("shell.defaultOfficialRoot");
  const cleaned = path.trim().replace(/[\\/]+$/, "");
  if (!cleaned) return translate("shell.defaultRoot");
  const parts = cleaned.split(/[\\/]+/).filter(Boolean);
  return parts[parts.length - 1] ?? cleaned;
}

function readJson<T>(key: string, fallback: T): T {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function writeJson(key: string, value: unknown): void {
  try {
    window.localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // 忽略受限环境下的存储异常
  }
}

/**
 * 稳定化游戏目录展示顺序：
 * 后端会把当前选中目录放到 game_roots[0]，前端通过持久化顺序表固定展示位置，
 * 选中已有目录时不改变其位置，仅将新添加的目录追加到末尾。
 */
export function orderGameRoots(roots: readonly string[]): string[] {
  const byKey = new Map<string, string>();
  const incomingKeys: string[] = [];
  for (const raw of roots) {
    const trimmed = raw.trim();
    if (!trimmed) continue;
    const key = normalizeRootKey(trimmed);
    if (byKey.has(key)) continue;
    byKey.set(key, trimmed);
    incomingKeys.push(key);
  }

  const stored = readJson<string[]>(ORDER_STORAGE_KEY, []);
  const nextKeys: string[] = [];
  const seen = new Set<string>();

  for (const key of stored) {
    if (byKey.has(key) && !seen.has(key)) {
      seen.add(key);
      nextKeys.push(key);
    }
  }
  for (const key of incomingKeys) {
    if (!seen.has(key)) {
      seen.add(key);
      nextKeys.push(key);
    }
  }

  if (nextKeys.length !== stored.length || nextKeys.some((k, i) => k !== stored[i])) {
    writeJson(ORDER_STORAGE_KEY, nextKeys);
  }

  return nextKeys.map((key) => byKey.get(key)!);
}

/** 读取所有已保存的游戏目录自定义别名。 */
export function loadGameRootAliases(): Record<string, string> {
  const raw = readJson<Record<string, unknown>>(ALIAS_STORAGE_KEY, {});
  const result: Record<string, string> = {};
  for (const [key, value] of Object.entries(raw)) {
    if (typeof value === "string" && value.trim().length > 0) {
      result[key] = value.trim();
    }
  }
  return result;
}

/** 保存或清除某个游戏目录的自定义名称（留空则恢复默认文件夹名）。 */
export function saveGameRootAlias(path: string, alias: string): Record<string, string> {
  const key = normalizeRootKey(path);
  const current = loadGameRootAliases();
  const trimmed = alias.trim();
  if (!key) return current;
  if (trimmed.length === 0) {
    delete current[key];
  } else {
    current[key] = trimmed;
  }
  writeJson(ALIAS_STORAGE_KEY, current);
  return current;
}

/** 返回游戏目录展示名称：优先自定义别名，否则回退到末级文件夹名。 */
export function resolveGameRootName(path: string, aliases: Record<string, string>): string {
  const key = normalizeRootKey(path);
  const custom = key ? aliases[key] : undefined;
  return custom && custom.length > 0 ? custom : defaultRootName(path);
}
