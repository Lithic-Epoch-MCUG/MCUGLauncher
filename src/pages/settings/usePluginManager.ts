import { useCallback, useEffect, useState } from "react";
import {
  installPlugin,
  listPlugins,
  readPluginIcon,
  reloadFrontend,
  removePlugin,
  setPluginEnabled,
  useFrontend,
  type PluginContributions,
  type PluginSummary,
} from "../../api/commands/frontend";
import { pickFile } from "../../api/commands/pathPicker";
import { translate, useI18n } from "../../i18n";
import { usePluginContributions } from "../../state/pluginContributions";
import { useSettingsData } from "./SettingsData";
import { useSettingsStatus } from "./useSettingsStatus";

export type PluginPendingAction =
  | { kind: "install"; path: string }
  | { kind: "remove"; item: PluginSummary }
  | null;

export type PluginCapabilityScope = "all" | "frontend" | "themes" | "locales";

export interface OfficialFrontendManifest {
  identifier: string;
  name: string;
  version: string;
  kernelApi: string;
  author?: string;
  description?: string;
  icon?: string;
}

export const DEFAULT_OFFICIAL_MANIFEST: OfficialFrontendManifest = {
  identifier: "cn.mcug.official",
  name: "MCUG Launcher 官方界面",
  version: "0.1.0",
  kernelApi: "^1.0.0",
  author: "MCUG Launcher",
  description: "MCUG Launcher 默认官方前端包（内置）",
  icon: "MCUGLogo.svg",
};

export function fileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

export function hasAdditiveContributions(contributes: PluginContributions): boolean {
  return Boolean(
    (contributes.locales && contributes.locales.length > 0) ||
      (contributes.themes && contributes.themes.length > 0) ||
      (contributes.loginSources && contributes.loginSources.length > 0) ||
      contributes.extension,
  );
}

export function contributionLabels(item: PluginSummary, showDetails: boolean): string[] {
  const tags: string[] = [];
  if (item.contributes.frontend) tags.push(translate("settings.extensions.tagFrontend"));
  if (item.contributes.locales && item.contributes.locales.length > 0) {
    tags.push(translate("settings.extensions.tagLocales", { count: item.contributes.locales.length }));
  }
  if (item.contributes.themes && item.contributes.themes.length > 0) {
    tags.push(translate("settings.extensions.tagThemes", { count: item.contributes.themes.length }));
  }
  if (item.contributes.loginSources && item.contributes.loginSources.length > 0) {
    tags.push(
      translate("settings.extensions.tagLoginSources", { count: item.contributes.loginSources.length }),
    );
  }
  if (item.contributes.extension) tags.push(translate("settings.extensions.tagExtension"));
  if (showDetails && item.legacyFrontend) tags.push(translate("settings.extensions.tagLegacyFrontend"));
  return tags;
}

/** 在单类二级管理页中，返回该插件除当前分类之外还提供的其它功能标签。 */
export function otherCapabilityLabels(
  item: PluginSummary,
  currentScope: Exclude<PluginCapabilityScope, "all">,
): string[] {
  const others: string[] = [];
  if (currentScope !== "frontend" && item.contributes.frontend) {
    others.push(translate("settings.extensions.tagFrontend"));
  }
  if (currentScope !== "locales" && item.contributes.locales && item.contributes.locales.length > 0) {
    others.push(translate("settings.extensions.tagLocales", { count: item.contributes.locales.length }));
  }
  if (currentScope !== "themes" && item.contributes.themes && item.contributes.themes.length > 0) {
    others.push(translate("settings.extensions.tagThemes", { count: item.contributes.themes.length }));
  }
  if (item.contributes.loginSources && item.contributes.loginSources.length > 0) {
    others.push(
      translate("settings.extensions.tagLoginSources", { count: item.contributes.loginSources.length }),
    );
  }
  if (item.contributes.extension) {
    others.push(translate("settings.extensions.tagExtension"));
  }
  return others;
}

export function resolveOfficialCopy(official: OfficialFrontendManifest) {
  const isDefaultName =
    official.identifier === DEFAULT_OFFICIAL_MANIFEST.identifier &&
    official.name === DEFAULT_OFFICIAL_MANIFEST.name;
  const isDefaultDesc =
    official.identifier === DEFAULT_OFFICIAL_MANIFEST.identifier &&
    official.description === DEFAULT_OFFICIAL_MANIFEST.description;
  return {
    name: isDefaultName ? translate("settings.extensions.officialName") : official.name,
    description: isDefaultDesc ? translate("settings.extensions.officialDesc") : official.description,
  };
}

/**
 * 共享插件管理状态与操作：供「设置 → 插件」以及语言包 / 主题包 / 前端包三个二级界面复用。
 */
export function usePluginManager(active: boolean, statusScope: string) {
  const { t } = useI18n();
  const { say } = useSettingsStatus();
  const { resourceVersions, refreshSettingsResources } = useSettingsData();
  const { refreshPluginContributions } = usePluginContributions();
  const [official, setOfficial] = useState<OfficialFrontendManifest>(DEFAULT_OFFICIAL_MANIFEST);
  const [plugins, setPlugins] = useState<PluginSummary[] | null>(null);
  const [icons, setIcons] = useState<Record<string, string | null>>({});
  const [activeFrontend, setActiveFrontend] = useState<string | null>(null);
  const [pending, setPending] = useState<PluginPendingAction>(null);
  const [busy, setBusy] = useState(false);

  const revision = resourceVersions.settings?.revision ?? 0;

  const refreshPlugins = useCallback(async () => {
    try {
      const list = await listPlugins();
      setPlugins(list.items);
      setActiveFrontend(list.activeFrontend);
    } catch (error) {
      setPlugins([]);
      say(statusScope, error instanceof Error ? error.message : t("settings.extensions.loadFailed"));
    }
  }, [say, statusScope, t]);

  useEffect(() => {
    if (!active) return;
    void refreshPlugins();
    let cancelled = false;
    void fetch("./frontend.json")
      .then((res) => (res.ok ? res.json() : null))
      .then((data: Partial<OfficialFrontendManifest> | null) => {
        if (!cancelled && data && typeof data.name === "string" && typeof data.identifier === "string") {
          setOfficial({
            identifier: data.identifier,
            name: data.name,
            version: typeof data.version === "string" ? data.version : DEFAULT_OFFICIAL_MANIFEST.version,
            kernelApi:
              typeof data.kernelApi === "string" ? data.kernelApi : DEFAULT_OFFICIAL_MANIFEST.kernelApi,
            author: typeof data.author === "string" ? data.author : undefined,
            description: typeof data.description === "string" ? data.description : undefined,
            icon: typeof data.icon === "string" ? data.icon : undefined,
          });
        }
      })
      .catch(() => {
        /* 保持内置默认值 */
      });
    return () => {
      cancelled = true;
    };
  }, [active, refreshPlugins]);

  useEffect(() => {
    const wanted = (plugins ?? []).filter((item) => item.hasIcon);
    if (wanted.length === 0) {
      setIcons({});
      return;
    }
    let cancelled = false;
    void Promise.all(
      wanted.map(async (item) => {
        const key = `${item.identifier}@${item.version}`;
        try {
          return [key, await readPluginIcon(item.identifier, item.version)] as const;
        } catch {
          return [key, null] as const;
        }
      }),
    ).then((entries) => {
      if (!cancelled) setIcons(Object.fromEntries(entries));
    });
    return () => {
      cancelled = true;
    };
  }, [plugins]);

  const importPlugin = async (title?: string) => {
    const path = await pickFile({ title: title ?? t("settings.extensions.pickTitle") });
    if (path) setPending({ kind: "install", path });
  };

  const switchFrontend = async (identifier: string | null) => {
    setBusy(true);
    say(statusScope, t("settings.extensions.switchingFrontend"));
    try {
      const result = await useFrontend(identifier, revision);
      await refreshSettingsResources(result.changed);
      await refreshPlugins();
      say(statusScope, result.message);
    } catch (error) {
      say(statusScope, error instanceof Error ? error.message : t("settings.extensions.switchFrontendFailed"));
    } finally {
      setBusy(false);
    }
  };

  const togglePlugin = async (item: PluginSummary) => {
    setBusy(true);
    say(
      statusScope,
      item.enabled ? t("settings.extensions.disablingPlugin") : t("settings.extensions.enablingPlugin"),
    );
    try {
      const result = await setPluginEnabled(item.identifier, !item.enabled, revision);
      await refreshSettingsResources(result.changed);
      await refreshPlugins();
      await refreshPluginContributions();
      say(statusScope, result.message);
    } catch (error) {
      say(statusScope, error instanceof Error ? error.message : t("settings.extensions.togglePluginFailed"));
    } finally {
      setBusy(false);
    }
  };

  const reload = async () => {
    setBusy(true);
    say(statusScope, t("settings.extensions.reloadingFrontend"));
    try {
      const result = await reloadFrontend();
      say(statusScope, result.message);
    } catch (error) {
      say(statusScope, error instanceof Error ? error.message : t("settings.extensions.reloadFrontendFailed"));
    } finally {
      setBusy(false);
    }
  };

  const removePluginVersion = async (item: PluginSummary) => {
    setBusy(true);
    say(statusScope, t("settings.extensions.removingPlugin"));
    try {
      const result = await removePlugin(item.identifier, item.version, revision);
      await refreshSettingsResources(result.changed);
      await refreshPlugins();
      await refreshPluginContributions();
      say(statusScope, result.message);
    } catch (error) {
      say(statusScope, error instanceof Error ? error.message : t("settings.extensions.removePluginFailed"));
    } finally {
      setBusy(false);
    }
  };

  const confirmPending = async () => {
    if (!pending) return;
    const action = pending;
    setPending(null);
    if (action.kind === "install") {
      setBusy(true);
      say(statusScope, t("settings.extensions.importingPlugin"));
      try {
        const item = await installPlugin(action.path);
        await refreshPlugins();
        await refreshPluginContributions();
        const hint = item.contributes.frontend
          ? t("settings.extensions.importFrontendHint")
          : t("settings.extensions.importAdditiveHint");
        say(
          statusScope,
          t("settings.extensions.importedStatus", { name: item.name, version: item.version, hint }),
        );
      } catch (error) {
        say(statusScope, error instanceof Error ? error.message : t("settings.extensions.importPluginFailed"));
      } finally {
        setBusy(false);
      }
      return;
    }
    await removePluginVersion(action.item);
  };

  return {
    official,
    plugins,
    icons,
    activeFrontend,
    busy,
    pending,
    setPending,
    refreshPlugins,
    importPlugin,
    switchFrontend,
    togglePlugin,
    reload,
    confirmPending,
  };
}
