import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import {
  getActivePluginContributions,
  type ActivePluginContributions,
  type ActivePluginExtension,
  type ActivePluginLocale,
  type ActivePluginLoginSource,
  type ActivePluginTheme,
} from "../api/commands/frontend";
import { isTauri } from "../api/invoke";

const EMPTY_CONTRIBUTIONS: ActivePluginContributions = {
  locales: [],
  themes: [],
  loginSources: [],
  extensions: [],
};

interface PluginContributionsValue {
  ready: boolean;
  locales: ActivePluginLocale[];
  themes: ActivePluginTheme[];
  loginSources: ActivePluginLoginSource[];
  extensions: ActivePluginExtension[];
  refreshPluginContributions: () => Promise<void>;
}

const PluginContributionsContext = createContext<PluginContributionsValue>({
  ready: true,
  locales: [],
  themes: [],
  loginSources: [],
  extensions: [],
  refreshPluginContributions: async () => {},
});

const THEME_STYLE_ATTR = "data-mcugl-plugin-theme";

/**
 * 加载并应用已启用插件的声明式贡献点：
 * - `themes`: 自动在 `document.head` 注入/更新/卸载 `<style data-mcugl-plugin-theme="...">`；
 * - `locales`: 供 `I18nProvider` 动态合并到语言列表；
 * - `loginSources`: 供账户页合并到外置登录来源列表。
 */
export function PluginContributionsProvider({ children }: { children: ReactNode }) {
  const [data, setData] = useState<ActivePluginContributions>(EMPTY_CONTRIBUTIONS);
  const [ready, setReady] = useState<boolean>(() => !isTauri());

  const refreshPluginContributions = useCallback(async () => {
    if (!isTauri()) {
      setReady(true);
      return;
    }
    try {
      const next = await getActivePluginContributions();
      setData({
        locales: Array.isArray(next.locales) ? next.locales : [],
        themes: Array.isArray(next.themes) ? next.themes : [],
        loginSources: Array.isArray(next.loginSources) ? next.loginSources : [],
        extensions: Array.isArray(next.extensions) ? next.extensions : [],
      });
    } catch {
      /* 插件贡献读取失败时不阻断主界面 */
    } finally {
      setReady(true);
    }
  }, []);

  useEffect(() => {
    void refreshPluginContributions();
  }, [refreshPluginContributions]);

  // 同步已启用插件贡献的主题 CSS 到 <head>
  useEffect(() => {
    if (typeof document === "undefined") return;
    const head = document.head;
    const existing = new Map<string, HTMLStyleElement>();
    for (const node of head.querySelectorAll<HTMLStyleElement>(`style[${THEME_STYLE_ATTR}]`)) {
      const key = node.getAttribute(THEME_STYLE_ATTR);
      if (key) existing.set(key, node);
    }

    const wantedKeys = new Set<string>();
    for (const theme of data.themes) {
      const key = `${theme.pluginId}:${theme.id}`;
      wantedKeys.add(key);
      let el = existing.get(key);
      if (!el) {
        el = document.createElement("style");
        el.setAttribute(THEME_STYLE_ATTR, key);
        head.appendChild(el);
      }
      if (el.textContent !== theme.css) {
        el.textContent = theme.css;
      }
    }

    for (const [key, el] of existing.entries()) {
      if (!wantedKeys.has(key)) {
        el.remove();
      }
    }
  }, [data.themes]);

  const value = useMemo<PluginContributionsValue>(
    () => ({
      ready,
      locales: data.locales,
      themes: data.themes,
      loginSources: data.loginSources,
      extensions: data.extensions,
      refreshPluginContributions,
    }),
    [ready, data.locales, data.themes, data.loginSources, data.extensions, refreshPluginContributions],
  );

  return (
    <PluginContributionsContext.Provider value={value}>
      {children}
    </PluginContributionsContext.Provider>
  );
}

export function usePluginContributions() {
  return useContext(PluginContributionsContext);
}
