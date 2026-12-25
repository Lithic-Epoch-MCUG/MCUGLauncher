import { normalizeRootKey } from "./gameRootPrefs";

export interface InstanceGroup {
  id: string;
  name: string;
}

export interface RootGroupState {
  groups: InstanceGroup[];
  /** instanceId -> groupId */
  assignments: Record<string, string>;
}

const STORAGE_KEY = "mcugl.instances.customGroups.v1";

function loadAll(): Record<string, RootGroupState> {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    if (!parsed || typeof parsed !== "object") return {};
    return parsed as Record<string, RootGroupState>;
  } catch {
    return {};
  }
}

function saveAll(map: Record<string, RootGroupState>): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(map));
  } catch {
    // 忽略配额或隐私模式异常
  }
}

export function loadRootGroupState(root: string): RootGroupState {
  const key = normalizeRootKey(root) || "__default__";
  const found = loadAll()[key];
  if (!found || !Array.isArray(found.groups)) {
    return { groups: [], assignments: {} };
  }
  return {
    groups: found.groups.filter((g) => g && typeof g.id === "string" && typeof g.name === "string"),
    assignments: found.assignments && typeof found.assignments === "object" ? { ...found.assignments } : {},
  };
}

export function saveRootGroupState(root: string, state: RootGroupState): void {
  const key = normalizeRootKey(root) || "__default__";
  const all = loadAll();
  all[key] = state;
  saveAll(all);
}
