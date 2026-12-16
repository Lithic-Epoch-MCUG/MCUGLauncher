const AUTHLIB_PREFIX = "authlib-injector:yggdrasil-server:";

/**
 * 规范化 Yggdrasil API 根地址，与后端 `external_auth::normalize_root` 保持一致：
 * - 允许缺省协议（默认补全 `https://`）
 * - 仅允许 http/https，拒绝凭据、查询参数与片段
 * - 去掉末尾多余的 `/`
 */
export function normalizeYggdrasilApiUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  if (/^[a-z][a-z\d+.-]*:\/\//i.test(trimmed) && !/^https?:\/\//i.test(trimmed)) return null;
  const withScheme = /^https?:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`;
  let parsed: URL;
  try {
    parsed = new URL(withScheme);
  } catch {
    return null;
  }
  if (
    (parsed.protocol !== "https:" && parsed.protocol !== "http:")
    || !parsed.hostname
    || parsed.username
    || parsed.password
    || parsed.search
    || parsed.hash
  ) {
    return null;
  }
  return parsed.toString().replace(/\/+$/, "");
}

/** 用于去重比对的规范化 key（协议与域名忽略大小写，去掉末尾斜杠）。 */
export function yggdrasilApiUrlKey(raw: string): string | null {
  const normalized = normalizeYggdrasilApiUrl(raw);
  if (!normalized) return null;
  try {
    const parsed = new URL(normalized);
    const pathname = parsed.pathname.replace(/\/+$/, "");
    return `${parsed.origin.toLowerCase()}${pathname}`;
  } catch {
    return normalized.toLowerCase();
  }
}

function decodePayload(encoded: string): string | null {
  const trimmed = encoded.trim();
  try {
    return decodeURIComponent(trimmed);
  } catch {
    return null;
  }
}

/** 从一段文本或 URI 列表中提取 `authlib-injector:yggdrasil-server:...` 并解析为规范化 URL。 */
export function parseAuthlibInjectorUri(text: string): string | null {
  if (!text) return null;
  const lines = text.split(/\r?\n/);
  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    const lower = line.toLowerCase();
    const index = lower.indexOf(AUTHLIB_PREFIX);
    if (index < 0) continue;
    // 截断可能跟在后面的空白、引号或尖括号（例如从 HTML 片段里提取时）
    const rest = line.slice(index + AUTHLIB_PREFIX.length).split(/[\s"'<>]/, 1)[0] ?? "";
    const decoded = decodePayload(rest);
    const normalized = decoded && normalizeYggdrasilApiUrl(decoded);
    if (normalized && normalized.startsWith("https://")) return normalized;
  }
  return null;
}

/** 从浏览器的 `DataTransfer` 中提取 `authlib-injector:yggdrasil-server:...` 链接。 */
export function parseAuthlibInjectorDrop(dataTransfer: DataTransfer | null): string | null {
  if (!dataTransfer) return null;
  const candidates = [
    dataTransfer.getData("text/uri-list"),
    dataTransfer.getData("text/plain"),
    dataTransfer.getData("text/html"),
  ];
  for (const candidate of candidates) {
    const parsed = parseAuthlibInjectorUri(candidate);
    if (parsed) return parsed;
  }
  return null;
}

/**
 * `dragenter`/`dragover` 阶段浏览器不允许读取 `getData()`，
 * 仅能通过 `types` 判断是否可能为来自浏览器的链接/按钮拖拽（排除纯本地文件拖拽）。
 */
export function hasPotentialUriDrop(dataTransfer: DataTransfer | null): boolean {
  if (!dataTransfer) return false;
  const types = Array.from(dataTransfer.types ?? []);
  if (types.includes("Files") && !types.includes("text/uri-list")) {
    return false;
  }
  return types.includes("text/uri-list") || types.includes("text/plain") || types.includes("text/html");
}
