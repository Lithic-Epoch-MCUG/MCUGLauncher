import { LOGIN_SOURCES } from "../config/loginSources";

const AUTHLIB_PREFIX = "authlib-injector:yggdrasil-server:";
const METADATA_TIMEOUT_MS = 4000;

/**
 * 规范化 Yggdrasil API 根地址，与后端 `external_auth::normalize_root` 保持一致：
 * - 允许缺省协议（默认补全 `https://`）
 * - 仅允许 http/https，拒绝凭据、查询参数与片段
 * - 去掉末尾多余的 `/`
 */
export function normalizeYggdrasilApiUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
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

function decodePayload(encoded: string): string {
  const trimmed = encoded.trim();
  try {
    return decodeURIComponent(trimmed);
  } catch {
    return trimmed;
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
    const normalized = normalizeYggdrasilApiUrl(decoded);
    if (normalized) return normalized;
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
  return types.includes("text/uri-list") || types.includes("text/plain");
}

function fallbackServerName(apiUrl: string): string {
  const key = yggdrasilApiUrlKey(apiUrl);
  if (key) {
    const preset = LOGIN_SOURCES.find((item) => yggdrasilApiUrlKey(item.apiUrl) === key);
    if (preset) return preset.name;
  }
  try {
    return new URL(apiUrl).hostname;
  } catch {
    return "Yggdrasil";
  }
}

async function fetchJsonWithTimeout(url: string): Promise<Response> {
  const controller = new AbortController();
  const timer = window.setTimeout(() => controller.abort(), METADATA_TIMEOUT_MS);
  try {
    return await fetch(url, {
      method: "GET",
      headers: { Accept: "application/json" },
      signal: controller.signal,
    });
  } finally {
    window.clearTimeout(timer);
  }
}

function readServerName(payload: unknown): string | null {
  if (!payload || typeof payload !== "object") return null;
  const meta = (payload as { meta?: unknown }).meta;
  if (!meta || typeof meta !== "object") return null;
  const name = (meta as { serverName?: unknown }).serverName;
  if (typeof name === "string" && name.trim()) return name.trim();
  return null;
}

/**
 * 按 authlib-injector ALI（API Location Indication）规范探测服务器元数据：
 * 1. 请求 `apiUrl`，如响应头含 `X-Authlib-Injector-API-Location` 则解析并跟踪一次；
 * 2. 读取 JSON 里的 `meta.serverName` 作为显示名；
 * 3. 若因跨域（CORS）或网络原因无法读取，平滑降级为规范化后的 `apiUrl` 与预设名/域名。
 */
export async function resolveYggdrasilServerMetadata(
  initialApiUrl: string,
): Promise<{ apiUrl: string; name: string }> {
  let apiUrl = initialApiUrl;
  try {
    let response = await fetchJsonWithTimeout(apiUrl);
    const ali = response.headers.get("X-Authlib-Injector-API-Location");
    if (ali && ali.trim()) {
      const resolved = new URL(ali.trim(), apiUrl.endsWith("/") ? apiUrl : `${apiUrl}/`).toString();
      const normalizedAli = normalizeYggdrasilApiUrl(resolved);
      if (normalizedAli && yggdrasilApiUrlKey(normalizedAli) !== yggdrasilApiUrlKey(apiUrl)) {
        apiUrl = normalizedAli;
        response = await fetchJsonWithTimeout(apiUrl);
      }
    }
    if (response.ok) {
      const payload: unknown = await response.json();
      const serverName = readServerName(payload);
      if (serverName) {
        return { apiUrl, name: serverName };
      }
    }
  } catch {
    // 跨域或离线时回退到初始 URL 与预设/域名
  }
  return { apiUrl, name: fallbackServerName(apiUrl) };
}
