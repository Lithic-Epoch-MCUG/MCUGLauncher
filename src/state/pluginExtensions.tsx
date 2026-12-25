import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  createKernel,
  createScopedKernel,
  type PluginExtensionContext,
  type PluginExtensionModule,
  type PluginHookMap,
  type PluginNavPageContribution,
  type PluginStorage,
  type PluginWidgetContribution,
  type PluginWidgetSlot,
} from "@mcugl/plugin-sdk";
import ErrorBoundary from "../shell/ErrorBoundary";
import { translate, useI18n } from "../i18n";
import { useToast } from "../shell/toast";
import { usePluginContributions } from "./pluginContributions";

export interface RegisteredPluginPage extends PluginNavPageContribution {
  pluginId: string;
  pluginName: string;
  fullKey: string;
}

export interface RegisteredPluginWidget extends PluginWidgetContribution {
  pluginId: string;
  pluginName: string;
  fullKey: string;
}

interface PluginExtensionsValue {
  pages: RegisteredPluginPage[];
  widgets: RegisteredPluginWidget[];
  extensionErrors: Record<string, string>;
  emitHook: <K extends keyof PluginHookMap>(event: K, payload: PluginHookMap[K]) => void;
  setNavigator: (fn: ((page: string) => void) | null) => void;
}

const PluginExtensionsContext = createContext<PluginExtensionsValue>({
  pages: [],
  widgets: [],
  extensionErrors: {},
  emitHook: () => {},
  setNavigator: () => {},
});

const MAX_PLUGIN_STORAGE_BYTES = 512 * 1024;

function createPluginStorage(pluginId: string): PluginStorage {
  const prefix = `mcugl.plugin.${pluginId}.`;
  return {
    get: (key) => {
      try {
        return window.localStorage.getItem(`${prefix}${key}`);
      } catch {
        return null;
      }
    },
    set: (key, value) => {
      try {
        if (value.length * 2 > MAX_PLUGIN_STORAGE_BYTES) return;
        let used = 0;
        for (let i = 0; i < window.localStorage.length; i += 1) {
          const existing = window.localStorage.key(i);
          if (existing && existing.startsWith(prefix) && existing !== `${prefix}${key}`) {
            used += (window.localStorage.getItem(existing)?.length ?? 0) * 2;
          }
        }
        if (used + value.length * 2 > MAX_PLUGIN_STORAGE_BYTES) return;
        window.localStorage.setItem(`${prefix}${key}`, value);
      } catch {
        /* 忽略存储配额异常 */
      }
    },
    remove: (key) => {
      try {
        window.localStorage.removeItem(`${prefix}${key}`);
      } catch {
        /* 忽略存储异常 */
      }
    },
  };
}

/** 隔离挂载单个插件 UI 节点，捕获同步挂载与清理异常，防止插件拖垮宿主界面。 */
export function PluginMountView({
  mount,
  pluginName,
  className,
}: {
  mount: (container: HTMLElement) => void | (() => void);
  pluginName: string;
  className?: string;
}) {
  const { t } = useI18n();
  const hostRef = useRef<HTMLDivElement>(null);
  const [mountError, setMountError] = useState<string | null>(null);

  useEffect(() => {
    const el = hostRef.current;
    if (!el) return;
    el.innerHTML = "";
    setMountError(null);
    let cleanup: void | (() => void);
    try {
      cleanup = mount(el);
    } catch (error) {
      setMountError(error instanceof Error ? error.message : String(error));
    }
    return () => {
      try {
        if (typeof cleanup === "function") cleanup();
      } catch {
        /* 忽略插件卸载清理异常 */
      }
      el.innerHTML = "";
    };
  }, [mount]);

  return (
    <ErrorBoundary>
      {mountError ? (
        <div className={className} style={{ padding: 12 }}>
          <span className="status">
            {t("settings.extensions.mountFailed", { name: pluginName, error: mountError })}
          </span>
        </div>
      ) : (
        <div ref={hostRef} className={className} />
      )}
    </ErrorBoundary>
  );
}

/**
 * 可执行前端插件运行时宿主：
 * - 监听已启用的 `extensions`，通过 `mcugl-host://plugins/<id>/<entry>` 动态 `import()`；
 * - 为每个插件注入受控 `PluginExtensionContext`（`@mcugl/plugin-sdk` 内核实例、命名空间存储、Toast、槽位与钩子）；
 * - 插件停用或卸载时自动清理其注册的所有页面、小组件与事件钩子，并调用 `deactivate()`。
 */
export function PluginExtensionsProvider({ children }: { children: ReactNode }) {
  const { extensions } = usePluginContributions();
  const { notify } = useToast();
  const [pages, setPages] = useState<RegisteredPluginPage[]>([]);
  const [widgets, setWidgets] = useState<RegisteredPluginWidget[]>([]);
  const [extensionErrors, setExtensionErrors] = useState<Record<string, string>>({});

  const kernelRef = useRef<ReturnType<typeof createKernel> | null>(null);
  const navigatorRef = useRef<((page: string) => void) | null>(null);
  const hooksRef = useRef<Map<string, Set<(payload: unknown) => void>>>(new Map());

  const setNavigator = useCallback((fn: ((page: string) => void) | null) => {
    navigatorRef.current = fn;
  }, []);

  const emitHook = useCallback(
    <K extends keyof PluginHookMap>(event: K, payload: PluginHookMap[K]) => {
      const listeners = hooksRef.current.get(event);
      if (!listeners || listeners.size === 0) return;
      for (const handler of Array.from(listeners)) {
        try {
          handler(payload);
        } catch (error) {
          console.error(`[mcugl:plugin] 钩子 ${event} 执行异常：`, error);
        }
      }
    },
    [],
  );

  useEffect(() => {
    if (!kernelRef.current) {
      kernelRef.current = createKernel();
    }
    const kernel = kernelRef.current;
    let disposed = false;
    const cleanups: (() => void | Promise<void>)[] = [];

    setPages([]);
    setWidgets([]);
    setExtensionErrors({});

    for (const ext of extensions) {
      const pluginCleanups: (() => void)[] = [];
      const scopedKernel = createScopedKernel(kernel, ext.permissions);
      const ctx: PluginExtensionContext = {
        pluginId: ext.pluginId,
        pluginName: ext.pluginName,
        version: ext.version,
        permissions: Object.freeze([...ext.permissions]),
        kernel: scopedKernel,
        storage: createPluginStorage(ext.pluginId),
        notify: (message) => notify(`[${ext.pluginName}] ${message}`),
        navigate: (page) => navigatorRef.current?.(page),
        registerPage: (page) => {
          const fullKey = `plugin:${ext.pluginId}:${page.id}`;
          const entry: RegisteredPluginPage = {
            ...page,
            pluginId: ext.pluginId,
            pluginName: ext.pluginName,
            fullKey,
          };
          setPages((prev) => [...prev.filter((item) => item.fullKey !== fullKey), entry]);
          const unregister = () => {
            setPages((prev) => prev.filter((item) => item.fullKey !== fullKey));
          };
          pluginCleanups.push(unregister);
          return unregister;
        },
        registerWidget: (widget) => {
          const fullKey = `plugin:${ext.pluginId}:${widget.slot}:${widget.id}`;
          const entry: RegisteredPluginWidget = {
            ...widget,
            pluginId: ext.pluginId,
            pluginName: ext.pluginName,
            fullKey,
          };
          setWidgets((prev) => [...prev.filter((item) => item.fullKey !== fullKey), entry]);
          const unregister = () => {
            setWidgets((prev) => prev.filter((item) => item.fullKey !== fullKey));
          };
          pluginCleanups.push(unregister);
          return unregister;
        },
        on: (event, handler) => {
          const bucket = hooksRef.current.get(event) ?? new Set();
          const wrapped = handler as (payload: unknown) => void;
          bucket.add(wrapped);
          hooksRef.current.set(event, bucket);
          const off = () => {
            hooksRef.current.get(event)?.delete(wrapped);
          };
          pluginCleanups.push(off);
          return off;
        },
      };

      void (async () => {
        try {
          const mod = (await import(/* @vite-ignore */ ext.moduleUrl)) as Partial<PluginExtensionModule>;
          if (disposed) return;
          if (typeof mod.activate !== "function") {
            throw new Error(translate("settings.extensions.missingActivateError"));
          }
          const teardown = await mod.activate(ctx);
          if (disposed) {
            if (typeof teardown === "function") teardown();
            await mod.deactivate?.();
            for (const fn of pluginCleanups) fn();
            return;
          }
          cleanups.push(async () => {
            for (const fn of pluginCleanups) fn();
            if (typeof teardown === "function") teardown();
            await mod.deactivate?.();
          });
        } catch (error) {
          if (disposed) return;
          for (const fn of pluginCleanups) fn();
          const message = error instanceof Error ? error.message : String(error);
          console.error(`[mcugl:plugin] 加载扩展 ${ext.pluginId} 失败：`, error);
          setExtensionErrors((prev) => ({ ...prev, [ext.pluginId]: message }));
        }
      })();
    }

    return () => {
      disposed = true;
      for (const cleanup of cleanups) {
        void Promise.resolve(cleanup()).catch(() => {});
      }
      setPages([]);
      setWidgets([]);
    };
  }, [extensions, notify]);

  const value = useMemo<PluginExtensionsValue>(
    () => ({
      pages,
      widgets,
      extensionErrors,
      emitHook,
      setNavigator,
    }),
    [pages, widgets, extensionErrors, emitHook, setNavigator],
  );

  return (
    <PluginExtensionsContext.Provider value={value}>
      {children}
    </PluginExtensionsContext.Provider>
  );
}

export function usePluginExtensions() {
  return useContext(PluginExtensionsContext);
}

export function usePluginWidgets(slot: PluginWidgetSlot): RegisteredPluginWidget[] {
  const { widgets } = usePluginExtensions();
  return useMemo(() => widgets.filter((item) => item.slot === slot), [widgets, slot]);
}
