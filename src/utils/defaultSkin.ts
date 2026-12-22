import slimAlex from "../assets/skins/slim/alex.png";
import slimAri from "../assets/skins/slim/ari.png";
import slimEfe from "../assets/skins/slim/efe.png";
import slimKai from "../assets/skins/slim/kai.png";
import slimMakena from "../assets/skins/slim/makena.png";
import slimNoor from "../assets/skins/slim/noor.png";
import slimSteve from "../assets/skins/slim/steve.png";
import slimSunny from "../assets/skins/slim/sunny.png";
import slimZuri from "../assets/skins/slim/zuri.png";
import wideAlex from "../assets/skins/wide/alex.png";
import wideAri from "../assets/skins/wide/ari.png";
import wideEfe from "../assets/skins/wide/efe.png";
import wideKai from "../assets/skins/wide/kai.png";
import wideMakena from "../assets/skins/wide/makena.png";
import wideNoor from "../assets/skins/wide/noor.png";
import wideSteve from "../assets/skins/wide/steve.png";
import wideSunny from "../assets/skins/wide/sunny.png";
import wideZuri from "../assets/skins/wide/zuri.png";
import { offlinePlayerUuid } from "./playerUuid";

/**
 * Minecraft Java Edition 1.19.3+ 官方默认皮肤表（`DefaultPlayerSkin.DEFAULT_SKINS`）。
 * 顺序严格对应原版源码：0..8 为 slim（纤细手臂），9..17 为 wide（经典手臂），按角色名字母序排列。
 */
const DEFAULT_SKIN_ENTRIES = [
  { id: "slim/alex", url: slimAlex },
  { id: "slim/ari", url: slimAri },
  { id: "slim/efe", url: slimEfe },
  { id: "slim/kai", url: slimKai },
  { id: "slim/makena", url: slimMakena },
  { id: "slim/noor", url: slimNoor },
  { id: "slim/steve", url: slimSteve },
  { id: "slim/sunny", url: slimSunny },
  { id: "slim/zuri", url: slimZuri },
  { id: "wide/alex", url: wideAlex },
  { id: "wide/ari", url: wideAri },
  { id: "wide/efe", url: wideEfe },
  { id: "wide/kai", url: wideKai },
  { id: "wide/makena", url: wideMakena },
  { id: "wide/noor", url: wideNoor },
  { id: "wide/steve", url: wideSteve },
  { id: "wide/sunny", url: wideSunny },
  { id: "wide/zuri", url: wideZuri },
] as const;

export type DefaultSkinVariant = (typeof DEFAULT_SKIN_ENTRIES)[number]["id"];

const DEFAULT_SKIN_URL_MAP: Record<DefaultSkinVariant, string> = Object.fromEntries(
  DEFAULT_SKIN_ENTRIES.map((entry) => [entry.id, entry.url]),
) as Record<DefaultSkinVariant, string>;

/**
 * 将输入种子（标准 UUID、`microsoft:<uuid>`、`offline:<玩家名>` 或纯玩家名）
 * 解析为 32 位无连字符十六进制 Minecraft UUID。
 */
function resolveSeedHex32(seed: string): string | null {
  const trimmed = seed.trim();
  if (!trimmed) return null;

  const strippedPrefix = trimmed.startsWith("microsoft:")
    ? trimmed.slice("microsoft:".length)
    : trimmed.startsWith("offline:")
      ? trimmed.slice("offline:".length)
      : trimmed;

  const candidateHex = strippedPrefix.replace(/-/g, "");
  if (/^[0-9a-fA-F]{32}$/.test(candidateHex)) {
    return candidateHex.toLowerCase();
  }

  const playerName = strippedPrefix.trim();
  if (!playerName) return null;
  return offlinePlayerUuid(playerName).replace(/-/g, "").toLowerCase();
}

/** 与 `java.util.UUID.hashCode()` 完全一致的有符号 32 位哈希。 */
function uuidJavaHashCode(hex32: string): number {
  const w0 = parseInt(hex32.slice(0, 8), 16) | 0;
  const w1 = parseInt(hex32.slice(8, 16), 16) | 0;
  const w2 = parseInt(hex32.slice(16, 24), 16) | 0;
  const w3 = parseInt(hex32.slice(24, 32), 16) | 0;
  return (w0 ^ w1 ^ w2 ^ w3) | 0;
}

/**
 * 按 Minecraft 1.19.3+ 原版逻辑（`Math.floorMod(uuid.hashCode(), 18)`）
 * 为指定账号 UUID 或离线玩家名选择对应的默认皮肤（含 slim / wide 变体）。
 */
export function pickDefaultSkinVariant(seed: string): DefaultSkinVariant {
  const hex32 = resolveSeedHex32(seed);
  if (!hex32) return "wide/steve";
  const hash = uuidJavaHashCode(hex32);
  const index = ((hash % DEFAULT_SKIN_ENTRIES.length) + DEFAULT_SKIN_ENTRIES.length) % DEFAULT_SKIN_ENTRIES.length;
  return DEFAULT_SKIN_ENTRIES[index].id;
}

/** 返回指定默认皮肤变体的内置 64×64 PNG 资源地址。 */
export function getDefaultSkinUrl(variant: DefaultSkinVariant = "wide/steve"): string {
  return DEFAULT_SKIN_URL_MAP[variant] ?? wideSteve;
}
