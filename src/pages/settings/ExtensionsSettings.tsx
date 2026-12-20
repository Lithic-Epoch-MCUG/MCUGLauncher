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
import SettingRow from "./SettingRow";
import SettingsCard from "./SettingsCard";
import { useSettingsData } from "./SettingsData";
import { useSettingsStatus } from "./useSettingsStatus";
import { usePluginContributions } from "../../state/pluginContributions";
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

function contributionLabels(item: PluginSummary): string[] {
  const tags: string[] = [];
  if (item.contributes.frontend) tags.push("前端界面");
  if (item.contributes.locales && item.contributes.locales.length > 0) {
    tags.push(`语言包 ×${item.contributes.locales.length}`);
  }
  if (item.contributes.themes && item.contributes.themes.length > 0) {
    tags.push(`主题 ×${item.contributes.themes.length}`);
  }
  if (item.contributes.loginSources && item.contributes.loginSources.length > 0) {
    tags.push(`登录源 ×${item.contributes.loginSources.length}`);
  }
  if (item.contributes.extension) tags.push("扩展脚本");
  if (item.legacyFrontend) tags.push("兼容 .mcuglf");
  return tags;
}

/** 扩展：统一插件包（`.mcuglp` / `.mcuglf`）管理、前端切换与启停。 */
export default function ExtensionsSettings({ active }: ExtensionsSettingsProps) {
  const { say } = useSettingsStatus();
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
      say("extensions:frontends", error instanceof Error ? error.message : "读取已安装插件失败。");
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
    const path = await pickFile({ title: "选择插件包（.mcuglp / .mcuglf）" });
    if (path) setPending({ kind: "install", path });
  };

  const switchFrontend = async (identifier: string | null) => {
    setBusy(true);
    say("extensions:frontends", "正在切换前端…");
    try {
      const result = await useFrontend(identifier, revision);
      await refreshSettingsResources(result.changed);
      await refreshPlugins();
      say("extensions:frontends", result.message);
    } catch (error) {
      say("extensions:frontends", error instanceof Error ? error.message : "切换前端失败。");
    } finally {
      setBusy(false);
    }
  };

  const togglePlugin = async (item: PluginSummary) => {
    setBusy(true);
    say("extensions:frontends", item.enabled ? "正在停用插件…" : "正在启用插件…");
    try {
      const result = await setPluginEnabled(item.identifier, !item.enabled, revision);
      await refreshSettingsResources(result.changed);
      await refreshPlugins();
      await refreshPluginContributions();
      say("extensions:frontends", result.message);
    } catch (error) {
      say("extensions:frontends", error instanceof Error ? error.message : "更新插件状态失败。");
    } finally {
      setBusy(false);
    }
  };

  const reload = async () => {
    setBusy(true);
    say("extensions:frontends", "正在重启前端包…");
    try {
      const result = await reloadFrontend();
      say("extensions:frontends", result.message);
    } catch (error) {
      say("extensions:frontends", error instanceof Error ? error.message : "重启前端包失败。");
    } finally {
      setBusy(false);
    }
  };

  const removePluginVersion = async (item: PluginSummary) => {
    setBusy(true);
    say("extensions:frontends", "正在卸载…");
    try {
      const result = await removePlugin(item.identifier, item.version, revision);
      await refreshSettingsResources(result.changed);
      await refreshPlugins();
      await refreshPluginContributions();
      say("extensions:frontends", result.message);
    } catch (error) {
      say("extensions:frontends", error instanceof Error ? error.message : "卸载插件失败。");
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
      say("extensions:frontends", "正在导入…");
      try {
        const item = await installPlugin(action.path);
        await refreshPlugins();
        const hint = item.contributes.frontend
          ? "点「使用前端」选中，再点「重启前端」生效。"
          : "点「启用」激活该插件的扩展能力。";
        say("extensions:frontends", `已导入 ${item.name} ${item.version}。${hint}`);
      } catch (error) {
        say("extensions:frontends", error instanceof Error ? error.message : "导入插件失败。");
      } finally {
        setBusy(false);
      }
      return;
    }
    await removePluginVersion(action.item);
  };

  return (
    <div className="settings-cards">
      <SettingsCard
        title={
          <>
            <span>插件与前端包</span>
            <span className="kbd-group">
              <kbd className="kbd">Ctrl</kbd>
              <kbd className="kbd">/</kbd>
            </span>
          </>
        }
      >
        <SettingRow
          title="统一插件管理"
          control={
            <div className="setting-control">
              <button
                type="button"
                className="btn primary"
                disabled={busy}
                onClick={() => void importPlugin()}
              >
                导入插件…
              </button>
              <button
                type="button"
                className="btn ghost"
                disabled={busy}
                onClick={() => void reload()}
              >
                重启前端
              </button>
            </div>
          }
        >
          <span className="setting-subtitle">
            {activeFrontend
              ? `当前界面：${activeFrontend}（支持 .mcuglp 插件包与 .mcuglf 前端包；Ctrl+Alt+C 强制切回官方界面）`
              : "当前界面：官方前端；支持导入 .mcuglp 统一插件包与旧版 .mcuglf 前端包"}
          </span>
        </SettingRow>

        <div className="setting-row" key="__official__">
          <div className="frontend-info">
            {official.icon ? (
              <img className="frontend-icon" src={`./${official.icon}`} alt={`${official.name} 图标`} />
            ) : (
              <span className="frontend-icon fallback" aria-hidden="true">
                <SvgIcon src={cubeIcon} className="frontend-icon-glyph" />
              </span>
            )}
            <div className="setting-copy">
              <span className="setting-title">
                {official.name} <span className="muted">{official.version}</span>
                {activeFrontend === null ? <span className="status"> · 使用中</span> : null}
              </span>
              <span className="muted">
                {official.identifier}
                {official.author ? ` · ${official.author}` : ""} · 内核 {official.kernelApi} · 前端界面
              </span>
              {official.description ? <span className="muted">{official.description}</span> : null}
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
                使用前端
              </button>
            )}
            <button
              type="button"
              className="btn ghost"
              disabled
              data-tip="官方内置界面不可卸载"
              data-tip-side="left"
            >
              卸载
            </button>
          </div>
        </div>

        {plugins === null ? (
          <span className="muted">正在读取已安装插件…</span>
        ) : plugins.length === 0 ? (
          <span className="muted">
            还没有安装第三方插件。支持导入 `.mcuglp`（`plugin.json`）或 `.mcuglf`（`frontend.json`）包。
          </span>
        ) : (
          plugins.map((item) => {
            const key = `${item.identifier}@${item.version}`;
            const icon = icons[key];
            const tags = contributionLabels(item);
            const hasFrontend = Boolean(item.contributes.frontend);
            const hasAdditive = hasAdditiveContributions(item.contributes);
            return (
              <div className="setting-row" key={key}>
                <div className="frontend-info">
                  {icon ? (
                    <img className="frontend-icon" src={icon} alt={`${item.name} 图标`} />
                  ) : (
                    <span className="frontend-icon fallback" aria-hidden="true">
                      <SvgIcon src={cubeIcon} className="frontend-icon-glyph" />
                    </span>
                  )}
                  <div className="setting-copy">
                    <span className="setting-title">
                      {item.name} <span className="muted">{item.version}</span>
                      {item.activeFrontend ? <span className="status"> · 当前前端</span> : null}
                      {item.enabled ? <span className="status"> · 已启用</span> : null}
                    </span>
                    <span className="muted">
                      {item.identifier}
                      {item.author ? ` · ${item.author}` : ""} · 内核 {item.kernelApi}
                      {tags.length > 0 ? ` · ${tags.join(" / ")}` : ""}
                    </span>
                    {item.description ? <span className="muted">{item.description}</span> : null}
                    {extensionErrors[item.identifier] ? (
                      <span className="status">扩展加载失败：{extensionErrors[item.identifier]}</span>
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
                      使用前端
                    </button>
                  ) : null}
                  {hasAdditive ? (
                    <button
                      type="button"
                      className="btn ghost"
                      disabled={busy}
                      onClick={() => void togglePlugin(item)}
                    >
                      {item.enabled ? "停用" : "启用"}
                    </button>
                  ) : null}
                  <button
                    type="button"
                    className="btn ghost"
                    disabled={busy}
                    onClick={() => setPending({ kind: "remove", item })}
                  >
                    卸载
                  </button>
                </div>
              </div>
            );
          })
        )}
      </SettingsCard>

      {settingsWidgets.length > 0 ? (
        <SettingsCard title="插件扩展面板">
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
          title={pending.kind === "install" ? "导入插件包" : "卸载插件"}
          onClose={() => setPending(null)}
          footer={(close) => (
            <>
              <button type="button" className="btn ghost" onClick={() => close()}>
                取消
              </button>
              <button
                type="button"
                className="btn primary"
                onClick={() => close(() => void confirmPending())}
              >
                {pending.kind === "install" ? "确认导入" : "确认卸载"}
              </button>
            </>
          )}
        >
          {pending.kind === "install" ? (
            <div className="stack">
              <span>
                即将导入 <strong>{fileName(pending.path)}</strong>。
              </span>
              <span className="muted">
                插件可能包含界面替换、语言包、主题或扩展脚本，并可调用内核命令。请仅导入信任来源的 `.mcuglp` / `.mcuglf` 文件。
              </span>
            </div>
          ) : (
            <div className="stack">
              <span>
                卸载 <strong>{pending.item.name}</strong> {pending.item.version}？
              </span>
              <span className="muted">
                如果该插件是当前使用的前端，卸载后会自动切回官方界面；改动在重启前端后完全生效。
              </span>
            </div>
          )}
        </Modal>
      ) : null}
    </div>
  );
}
