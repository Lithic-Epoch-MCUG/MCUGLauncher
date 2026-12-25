import { useEffect, useState } from "react";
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
import Modal from "../../components/Modal";
import SvgIcon from "../../components/SvgIcon";
import cubeIcon from "../../assets/icons/ui/cube.svg";
import trashIcon from "../../assets/icons/ui/trash.svg";
import { usePluginDetailsShown } from "../../shell/pluginDisplayPreference";
import SettingRow from "./SettingRow";
import SettingsCard from "./SettingsCard";
import { useSettingsData } from "./SettingsData";
import { useSettingsStatus } from "./useSettingsStatus";
import { usePluginContributions } from "../../state/pluginContributions";
import { translate, useI18n } from "../../i18n";
import {
  PluginMountView,
  usePluginExtensions,
  usePluginWidgets,
} from "../../state/pluginExtensions";

interface ExtensionsSettingsProps {
  active: boolean;
}

type PendingAction =
  | { kind: "install"; path: string }
  | { kind: "remove"; item: PluginSummary }
  | null;

interface OfficialFrontendManifest {
  identifier: string;
  name: string;
  version: string;
  kernelApi: string;
  author?: string;
  description?: string;
  icon?: string;
}

const DEFAULT_OFFICIAL_MANIFEST: OfficialFrontendManifest = {
  identifier: "cn.mcug.official",
  name: "MCUG Launcher 官方界面",
  version: "0.1.0",
  kernelApi: "^1.0.0",
  author: "MCUG Launcher",
  description: "MCUG Launcher 默认官方前端包（内置）",
  icon: "MCUGLogo.svg",
};

function fileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

function hasAdditiveContributions(contributes: PluginContributions): boolean {
  return Boolean(
    (contributes.locales && contributes.locales.length > 0)
      || (contributes.themes && contributes.themes.length > 0)
      || (contributes.loginSources && contributes.loginSources.length > 0)
      || contributes.extension,
  );
}

function contributionLabels(item: PluginSummary, showDetails: boolean): string[] {
  const tags: string[] = [];
  if (item.contributes.frontend) tags.push(translate("settings.extensions.tagFrontend"));
  if (item.contributes.locales && item.contributes.locales.length > 0) {
    tags.push(translate("settings.extensions.tagLocales", { count: item.contributes.locales.length }));
  }
  if (item.contributes.themes && item.contributes.themes.length > 0) {
    tags.push(translate("settings.extensions.tagThemes", { count: item.contributes.themes.length }));
  }
  if (item.contributes.loginSources && item.contributes.loginSources.length > 0) {
    tags.push(translate("settings.extensions.tagLoginSources", { count: item.contributes.loginSources.length }));
  }
  if (item.contributes.extension) tags.push(translate("settings.extensions.tagExtension"));
  if (showDetails && item.legacyFrontend) tags.push(translate("settings.extensions.tagLegacyFrontend"));
  return tags;
}

/** 扩展：统一插件包（`.mcuglp` / `.mcuglf`）管理、前端切换与启停。 */
export default function ExtensionsSettings({ active }: ExtensionsSettingsProps) {
  const { t } = useI18n();
  const { say } = useSettingsStatus();
  const showPluginDetails = usePluginDetailsShown();
  const { resourceVersions, refreshSettingsResources } = useSettingsData();
  const { refreshPluginContributions } = usePluginContributions();
  const { extensionErrors } = usePluginExtensions();
  const settingsWidgets = usePluginWidgets("settings.panel");
  const [official, setOfficial] = useState<OfficialFrontendManifest>(DEFAULT_OFFICIAL_MANIFEST);
  const [plugins, setPlugins] = useState<PluginSummary[] | null>(null);
  const [icons, setIcons] = useState<Record<string, string | null>>({});
  const [activeFrontend, setActiveFrontend] = useState<string | null>(null);
  const [pending, setPending] = useState<PendingAction>(null);
  const [busy, setBusy] = useState(false);

  const revision = resourceVersions.settings?.revision ?? 0;

  const refreshPlugins = async () => {
    try {
      const list = await listPlugins();
      setPlugins(list.items);
      setActiveFrontend(list.activeFrontend);
    } catch (error) {
      setPlugins([]);
      say("extensions:frontends", error instanceof Error ? error.message : t("settings.extensions.loadFailed"));
    }
  };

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
            kernelApi: typeof data.kernelApi === "string" ? data.kernelApi : DEFAULT_OFFICIAL_MANIFEST.kernelApi,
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
  }, [active]);

  // 图标单独按需读取为 data URL。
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

  if (!active) return null;

  const importPlugin = async () => {
    const path = await pickFile({ title: t("settings.extensions.pickTitle") });
    if (path) setPending({ kind: "install", path });
  };

  const switchFrontend = async (identifier: string | null) => {
    setBusy(true);
    say("extensions:frontends", t("settings.extensions.switchingFrontend"));
    try {
      const result = await useFrontend(identifier, revision);
      await refreshSettingsResources(result.changed);
      await refreshPlugins();
      say("extensions:frontends", result.message);
    } catch (error) {
      say("extensions:frontends", error instanceof Error ? error.message : t("settings.extensions.switchFrontendFailed"));
    } finally {
      setBusy(false);
    }
  };

  const togglePlugin = async (item: PluginSummary) => {
    setBusy(true);
    say(
      "extensions:frontends",
      item.enabled ? t("settings.extensions.disablingPlugin") : t("settings.extensions.enablingPlugin"),
    );
    try {
      const result = await setPluginEnabled(item.identifier, !item.enabled, revision);
      await refreshSettingsResources(result.changed);
      await refreshPlugins();
      await refreshPluginContributions();
      say("extensions:frontends", result.message);
    } catch (error) {
      say("extensions:frontends", error instanceof Error ? error.message : t("settings.extensions.togglePluginFailed"));
    } finally {
      setBusy(false);
    }
  };

  const reload = async () => {
    setBusy(true);
    say("extensions:frontends", t("settings.extensions.reloadingFrontend"));
    try {
      const result = await reloadFrontend();
      say("extensions:frontends", result.message);
    } catch (error) {
      say("extensions:frontends", error instanceof Error ? error.message : t("settings.extensions.reloadFrontendFailed"));
    } finally {
      setBusy(false);
    }
  };

  const removePluginVersion = async (item: PluginSummary) => {
    setBusy(true);
    say("extensions:frontends", t("settings.extensions.removingPlugin"));
    try {
      const result = await removePlugin(item.identifier, item.version, revision);
      await refreshSettingsResources(result.changed);
      await refreshPlugins();
      await refreshPluginContributions();
      say("extensions:frontends", result.message);
    } catch (error) {
      say("extensions:frontends", error instanceof Error ? error.message : t("settings.extensions.removePluginFailed"));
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
      say("extensions:frontends", t("settings.extensions.importingPlugin"));
      try {
        const item = await installPlugin(action.path);
        await refreshPlugins();
        const hint = item.contributes.frontend
          ? t("settings.extensions.importFrontendHint")
          : t("settings.extensions.importAdditiveHint");
        say(
          "extensions:frontends",
          t("settings.extensions.importedStatus", { name: item.name, version: item.version, hint }),
        );
      } catch (error) {
        say("extensions:frontends", error instanceof Error ? error.message : t("settings.extensions.importPluginFailed"));
      } finally {
        setBusy(false);
      }
      return;
    }
    await removePluginVersion(action.item);
  };

  const officialName =
    official.identifier === DEFAULT_OFFICIAL_MANIFEST.identifier && official.name === DEFAULT_OFFICIAL_MANIFEST.name
      ? t("settings.extensions.officialName")
      : official.name;
  const officialDesc =
    official.identifier === DEFAULT_OFFICIAL_MANIFEST.identifier &&
    official.description === DEFAULT_OFFICIAL_MANIFEST.description
      ? t("settings.extensions.officialDesc")
      : official.description;
  const officialMeta = showPluginDetails
    ? [
        official.identifier,
        official.author,
        t("settings.extensions.kernelPrefix", { api: official.kernelApi }),
        t("settings.extensions.tagFrontend"),
      ]
        .filter(Boolean)
        .join(" · ")
    : [official.author, t("settings.extensions.tagFrontend")].filter(Boolean).join(" · ");

  return (
    <div className="settings-cards">
      <SettingsCard
        title={
          <>
            <span>{t("settings.extensions.cardTitle")}</span>
            <span className="kbd-group">
              <kbd className="kbd">Ctrl</kbd>
              <kbd className="kbd">/</kbd>
            </span>
          </>
        }
      >
        <SettingRow
          title={t("settings.extensions.manageTitle")}
          control={
            <div className="setting-control">
              <button
                type="button"
                className="btn primary"
                disabled={busy}
                onClick={() => void importPlugin()}
              >
                {t("settings.extensions.importBtn")}
              </button>
              <button
                type="button"
                className="btn ghost"
                disabled={busy}
                onClick={() => void reload()}
              >
                {t("settings.extensions.reloadBtn")}
              </button>
            </div>
          }
        >
          <span className="setting-subtitle">
            {activeFrontend
              ? t("settings.extensions.activeFrontendCustom")
              : t("settings.extensions.activeFrontendOfficial")}
          </span>
        </SettingRow>

        <div className="setting-row" key="__official__">
          <div className="frontend-info">
            {official.icon ? (
              <img
                className="frontend-icon"
                src={`./${official.icon}`}
                alt={t("settings.extensions.iconAlt", { name: officialName })}
              />
            ) : (
              <span className="frontend-icon fallback" aria-hidden="true">
                <SvgIcon src={cubeIcon} className="frontend-icon-glyph" />
              </span>
            )}
            <div className="setting-copy">
              <span className="setting-title">
                {officialName} <span className="muted">{official.version}</span>
                {activeFrontend === null ? <span className="status">{t("settings.extensions.inUse")}</span> : null}
              </span>
              {officialMeta ? <span className="muted">{officialMeta}</span> : null}
              {officialDesc ? <span className="muted">{officialDesc}</span> : null}
            </div>
          </div>
          <div className="settings-actions">
            {activeFrontend === null ? null : (
              <button
                type="button"
                className="btn ghost"
                disabled={busy}
                onClick={() => void switchFrontend(null)}
              >
                {t("settings.extensions.useFrontend")}
              </button>
            )}
            <span
              className="plugin-uninstall-wrap"
              data-tip={t("settings.extensions.officialUninstallTip")}
              data-tip-side="left"
            >
              <button
                type="button"
                className="plugin-uninstall-btn"
                disabled
                aria-label={t("settings.extensions.uninstall")}
              >
                <SvgIcon src={trashIcon} className="plugin-uninstall-icon" />
              </button>
            </span>
          </div>
        </div>

        {plugins === null ? (
          <span className="muted">{t("settings.extensions.loadingList")}</span>
        ) : plugins.length === 0 ? null : (
          plugins.map((item) => {
            const key = `${item.identifier}@${item.version}`;
            const icon = icons[key];
            const tags = contributionLabels(item, showPluginDetails);
            const hasFrontend = Boolean(item.contributes.frontend);
            const hasAdditive = hasAdditiveContributions(item.contributes);
            const itemMeta = showPluginDetails
              ? [
                  item.identifier,
                  item.author,
                  t("settings.extensions.kernelPrefix", { api: item.kernelApi }),
                  tags.join(" / "),
                ]
                  .filter(Boolean)
                  .join(" · ")
              : [item.author, tags.join(" / ")].filter(Boolean).join(" · ");
            return (
              <div className="setting-row" key={key}>
                <div className="frontend-info">
                  {icon ? (
                    <img
                      className="frontend-icon"
                      src={icon}
                      alt={t("settings.extensions.iconAlt", { name: item.name })}
                    />
                  ) : (
                    <span className="frontend-icon fallback" aria-hidden="true">
                      <SvgIcon src={cubeIcon} className="frontend-icon-glyph" />
                    </span>
                  )}
                  <div className="setting-copy">
                    <span className="setting-title">
                      {item.name} <span className="muted">{item.version}</span>
                      {item.activeFrontend ? (
                        <span className="status">{t("settings.extensions.currentFrontend")}</span>
                      ) : null}
                      {item.enabled ? (
                        <span className="status">{t("settings.extensions.enabledBadge")}</span>
                      ) : null}
                    </span>
                    {itemMeta ? <span className="muted">{itemMeta}</span> : null}
                    {item.description ? <span className="muted">{item.description}</span> : null}
                    {extensionErrors[item.identifier] ? (
                      <span className="status">
                        {t("settings.extensions.extensionLoadFailed", {
                          error: extensionErrors[item.identifier],
                        })}
                      </span>
                    ) : null}
                  </div>
                </div>
                <div className="settings-actions">
                  {hasFrontend && !item.activeFrontend ? (
                    <button
                      type="button"
                      className="btn ghost"
                      disabled={busy}
                      onClick={() => void switchFrontend(item.identifier)}
                    >
                      {t("settings.extensions.useFrontend")}
                    </button>
                  ) : null}
                  {hasAdditive ? (
                    <button
                      type="button"
                      className="btn ghost"
                      disabled={busy}
                      onClick={() => void togglePlugin(item)}
                    >
                      {item.enabled ? t("settings.extensions.disable") : t("settings.extensions.enable")}
                    </button>
                  ) : null}
                  <button
                    type="button"
                    className="plugin-uninstall-btn"
                    disabled={busy}
                    aria-label={t("settings.extensions.uninstall")}
                    data-tip={t("settings.extensions.uninstall")}
                    data-tip-side="left"
                    onClick={() => setPending({ kind: "remove", item })}
                  >
                    <SvgIcon src={trashIcon} className="plugin-uninstall-icon" />
                  </button>
                </div>
              </div>
            );
          })
        )}
      </SettingsCard>

      {settingsWidgets.length > 0 ? (
        <SettingsCard title={t("settings.extensions.panelsCardTitle")}>
          {settingsWidgets.map((widget) => (
            <div className="setting-row" key={widget.fullKey} style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}>
              <span className="setting-title">
                {widget.title} <span className="muted">· {widget.pluginName}</span>
              </span>
              <PluginMountView mount={widget.mount} pluginName={widget.pluginName} />
            </div>
          ))}
        </SettingsCard>
      ) : null}

      {pending ? (
        <Modal
          title={
            pending.kind === "install"
              ? t("settings.extensions.modalInstallTitle")
              : t("settings.extensions.modalRemoveTitle")
          }
          onClose={() => setPending(null)}
          footer={(close) => (
            <>
              <button type="button" className="btn ghost" onClick={() => close()}>
                {t("common.cancel")}
              </button>
              <button
                type="button"
                className="btn primary"
                onClick={() => close(() => void confirmPending())}
              >
                {pending.kind === "install"
                  ? t("settings.extensions.confirmInstall")
                  : t("settings.extensions.confirmRemove")}
              </button>
            </>
          )}
        >
          {pending.kind === "install" ? (
            <div className="stack">
              <span>
                {t("settings.extensions.installBodyLead")}
                <strong>{fileName(pending.path)}</strong>
                {t("settings.extensions.installBodyTail")}
              </span>
              <span className="muted">{t("settings.extensions.installBodyWarn")}</span>
            </div>
          ) : (
            <div className="stack">
              <span>
                {t("settings.extensions.removeBodyLead")}
                <strong>{pending.item.name}</strong> {pending.item.version}
                {t("settings.extensions.removeBodyTail")}
              </span>
              <span className="muted">{t("settings.extensions.removeBodyHint")}</span>
            </div>
          )}
        </Modal>
      ) : null}
    </div>
  );
}
