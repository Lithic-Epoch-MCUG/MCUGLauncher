import { UpdateList } from "./instances/UpdateList";
import { useDependencyCheck } from "../shell/DependencyCheck";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  applyUninstall as applyUninstallCommand,
  applyUpdates as applyUpdatesCommand,
  checkUpdates as checkUpdatesCommand,
  cloneInstance as cloneInstanceCommand,
  deleteMod as deleteModCommand,
  exportInstance as exportInstanceCommand,
  previewUninstall as previewUninstallCommand,
  previewUpdates as previewUpdatesCommand,
  readLaunchOptions as readLaunchOptionsCommand,
  saveLaunchOptions as saveLaunchOptionsCommand,
  toggleMod as toggleModCommand,
} from "../api/commands/instances";
import { launchGame } from "../api/commands/launch";
import { pickSave } from "../api/commands/pathPicker";
import { openFolder as openFolderCommand } from "../api/commands/settings";
import { listInstanceMods, selectInstance as selectInstanceCommand } from "../api/commands/state";
import { onInstanceModsPatch } from "../api/shellBridge";
import banIcon from "../assets/icons/ui/ban.svg";
import checkIcon from "../assets/icons/ui/check.svg";
import cubeIcon from "../assets/icons/ui/cube.svg";
import trashIcon from "../assets/icons/ui/trash.svg";
import { AppInput, AppSelect } from "../components/AppInput";
import SvgIcon from "../components/SvgIcon";
import { LIMITS } from "../constants";
import { useI18n } from "../i18n";
import { useFadeSwap } from "../shell/fade";
import { cleanJavaPath } from "../shell/javaDisplayPreference";
import { useToast } from "../shell/toast";
import { useLauncher } from "../state/launcher";
import { getCachedModIcon, resolveModIcon } from "../utils/modIconSearch";
import type {
  ContentUpdatePreviewInfo,
  ContentUpdatesInfo,
  InstanceInfo,
  LaunchOptionsInfo,
  ModInfo,
  UninstallPreviewInfo,
} from "../types/launcher";
import InstanceLaunchSettings, { type InstanceLaunchForm } from "./instances/InstanceLaunchSettings";
import "./InstancesPage.css";

const EMPTY_FORM: InstanceLaunchForm = {
  displayName: "",
  java: "",
  autoMemory: true,
  ram: "4096",
  width: "1280",
  height: "720",
  fullScreen: false,
  autoChinese: true,
  windowTitle: "",
  server: "",
  jvmArguments: "",
};

const TAB_KEYS = ["content", "launch", "maintenance"] as const;

function validInstances(items: InstanceInfo[]): InstanceInfo[] {
  return items.filter((item) => item.name.length > 0 && !item.isPlaceholder);
}

function formatSize(bytes: number): string {
  if (bytes <= 0) return "—";
  return bytes < 1024 * 1024 ? `${(bytes / 1024).toFixed(1)} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/** 仅用于界面展示：去掉禁用模组文件名末尾的 `.disabled` 后缀。 */
function displayModFile(file: string): string {
  return file.replace(/\.disabled$/i, "");
}

interface InstancesPageProps {
  /** 外部控制选中的实例；不传则用页面自己的选择状态（分区页面里这样用） */
  selectedId?: string;
  /** 选中实例变化时回调，供外层同步（例如实例管理器左栏的固定标签） */
  onSelectInstance?: (id: string) => void;
}

/** 实例页：内容（模组）、启动设置与维护（克隆/导出/卸载/更新）。 */
export default function InstancesPage({ selectedId, onSelectInstance }: InstancesPageProps) {
  const { overview, accounts, instances: instanceCatalog, mods: globalMods, refreshState, refreshSettingsResources } = useLauncher();
  const { notify } = useToast();
  const checkDependencies = useDependencyCheck();
  const { t } = useI18n();
  const [internalSelected, setInternalSelected] = useState("");
  const selected = selectedId !== undefined ? selectedId : internalSelected;
  /** 按当前查看的实例独立拉取模组列表，避免在实例管理器查看非当前启动实例时串用全局 mods。 */
  const [instanceMods, setInstanceMods] = useState<ModInfo[] | null>(null);
  const [modsLoading, setModsLoading] = useState(false);
  const modsReqSeq = useRef(0);
  const isGlobalSelected = Boolean(selected) && selected === overview?.selectedInstanceId;
  const mods = isGlobalSelected && instanceMods === null ? globalMods : instanceMods;
  /** 被嵌入左右栏页面（实例管理器）时隐藏实例选择行，标签改为胶囊样式 */
  const embedded = selectedId !== undefined;
  const [tab, setTab] = useState<"content" | "launch" | "maintenance">("content");
  const tabRef = useRef<HTMLDivElement>(null);
  const [indicator, setIndicator] = useState({ left: 0, width: 0 });
  /** 标签内容跟随 fade 后的 shownTab，切换才有淡出淡入 */
  const { shown: shownTab, out: tabOut } = useFadeSwap(tab);

  useLayoutEffect(() => {
    const active = tabRef.current?.querySelector<HTMLButtonElement>(`button[data-tab="${tab}"]`);
    if (!active) return;
    setIndicator({ left: active.offsetLeft, width: active.offsetWidth });
  }, [tab]);
  const [options, setOptions] = useState<LaunchOptionsInfo | null>(null);
  const [form, setForm] = useState<InstanceLaunchForm>(EMPTY_FORM);
  const [inherit, setInherit] = useState(false);
  const [uninstall, setUninstall] = useState<UninstallPreviewInfo | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [updates, setUpdates] = useState<ContentUpdatesInfo | null>(null);
  const [selectedUpdates, setSelectedUpdates] = useState<string[]>([]);
  const [updatePreview, setUpdatePreview] = useState<ContentUpdatePreviewInfo | null>(null);
  const [cloneName, setCloneName] = useState("");
  const [cloneSaves, setCloneSaves] = useState(false);
  const [cloneServers, setCloneServers] = useState(false);
  const [exportSaves, setExportSaves] = useState(false);
  const [exportServers, setExportServers] = useState(false);
  const [busyModId, setBusyModId] = useState<string | null>(null);
  const [optimisticEnabled, setOptimisticEnabled] = useState<Record<string, boolean>>({});
  const [togglingMods, setTogglingMods] = useState<Record<string, boolean>>({});
  const [modIcons, setModIcons] = useState<Record<string, string | null>>({});
  const [failedIconIds, setFailedIconIds] = useState<Record<string, boolean>>({});

  const exportPack = async () => {
    try {
      const path = await pickSave({
        title: t("instances.exportPackTitle"),
        defaultPath: `${current?.name || "instance"}.zip`,
        filters: [{ name: "ZIP", extensions: ["zip"] }],
      });
      if (!path) return;
      const result = await exportInstanceCommand(selected, path, exportServers, exportSaves);
      notify(result.message);
    } catch (error) {
      notify(error instanceof Error ? error.message : t("instances.exportPackFailed"));
    }
  };

  useEffect(() => {
    if (!instanceCatalog || !overview) return;
    const items = validInstances(instanceCatalog.items);
    if (selected.length === 0 || !items.some((item) => item.id === selected)) {
      setInternalSelected(overview.selectedInstanceId ?? items[0]?.id ?? "");
    }
  }, [instanceCatalog, overview, selected]);

  const loadOptions = useCallback(async (instanceId: string, announce = false) => {
    if (instanceId.length === 0) return;
    const info = await readLaunchOptionsCommand(instanceId);
    setOptions(info);
    setInherit(info.inherited);
    setForm({
      displayName: info.displayName.length > 0 ? info.displayName : instanceId,
      java: cleanJavaPath(info.settings.java),
      autoMemory: info.settings.autoMemory,
      ram: String(info.settings.ramMb),
      width: String(info.settings.width),
      height: String(info.settings.height),
      fullScreen: info.settings.fullScreen,
      autoChinese: info.settings.autoChinese,
      windowTitle: info.settings.windowTitle,
      server: info.settings.server,
      jvmArguments: info.settings.jvmArguments,
    });
    if (announce) notify(t("instances.reloadedOptionsNotify"));
  }, [notify, t]);

  const loadInstanceMods = useCallback(async (instanceId: string) => {
    if (instanceId.length === 0) {
      setInstanceMods([]);
      setModsLoading(false);
      return;
    }
    const seq = ++modsReqSeq.current;
    setModsLoading(true);
    try {
      const snapshot = await listInstanceMods(instanceId);
      if (seq !== modsReqSeq.current) return;
      setInstanceMods(snapshot.data);
    } catch (error) {
      if (seq !== modsReqSeq.current) return;
      setInstanceMods([]);
      notify(error instanceof Error ? error.message : t("instances.loadModsFailed"));
    } finally {
      if (seq === modsReqSeq.current) setModsLoading(false);
    }
  }, [notify, t]);

  useEffect(() => {
    if (selected.length === 0) return;
    setInstanceMods(null);
    setOptimisticEnabled({});
    setFailedIconIds({});
    void loadOptions(selected);
    void loadInstanceMods(selected);
  }, [selected, loadOptions, loadInstanceMods]);

  // 订阅后端按 SHA-1 分批从 Modrinth 拉取到的模组图标/标题，增量合并到已渲染的本地列表
  useEffect(() => {
    if (selected.length === 0) return;
    return onInstanceModsPatch(({ instanceId, patches }) => {
      if (instanceId !== selected || patches.length === 0) return;
      const byId = new Map(patches.map((patch) => [patch.id, patch]));
      setInstanceMods((previous) => {
        if (!previous || previous.length === 0) return previous;
        let changed = false;
        const next = previous.map((mod) => {
          const patch = byId.get(mod.id);
          if (!patch) return mod;
          const nextIcon = patch.icon ?? mod.icon;
          const nextName = patch.name ?? mod.name;
          const nextVersion = patch.version ?? mod.version;
          if (nextIcon === mod.icon && nextName === mod.name && nextVersion === mod.version) {
            return mod;
          }
          changed = true;
          return { ...mod, icon: nextIcon, name: nextName, version: nextVersion };
        });
        return changed ? next : previous;
      });
    });
  }, [selected]);

  // 后端已先返回本地元数据并在后台按 SHA-1 增量补齐 Modrinth 图标；
  // 稍作缓冲后仅对仍无图标的模组做前端名称搜索兜底，避免与后端精确查询重复请求
  useEffect(() => {
    if (shownTab !== "content" || !mods?.length) return;
    let cancelled = false;
    const immediate: Record<string, string | null> = {};
    const pending: typeof mods = [];
    for (const mod of mods) {
      if (mod.icon) continue;
      const hit = getCachedModIcon(mod);
      if (hit !== undefined) {
        immediate[mod.id] = hit;
      } else {
        pending.push(mod);
      }
    }
    if (Object.keys(immediate).length > 0) {
      setModIcons((previous) => {
        let changed = false;
        const next = { ...previous };
        for (const [id, url] of Object.entries(immediate)) {
          if (next[id] !== url) {
            next[id] = url;
            changed = true;
          }
        }
        return changed ? next : previous;
      });
    }
    if (pending.length === 0) return;
    const timer = window.setTimeout(() => {
      if (cancelled) return;
      for (const mod of pending) {
        void resolveModIcon(mod).then((url) => {
          if (cancelled) return;
          setModIcons((previous) => (previous[mod.id] === url ? previous : { ...previous, [mod.id]: url }));
        });
      }
    }, 2000);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [shownTab, mods]);

  const refresh = async () => {
    await refreshState();
    notify(t("instances.stateRefreshed"));
  };

  const changeInstance = async (instanceId: string) => {
    setInternalSelected(instanceId);
    onSelectInstance?.(instanceId);
    setUninstall(null);
    setUpdates(null);
    setUpdatePreview(null);
    setConfirmed(false);
    const result = await selectInstanceCommand(instanceId);
    await refreshState();
    notify(result.message);
  };

  const launch = async () => {
    if (selected.length === 0) return;
    if (!await checkDependencies(selected, current?.displayName || current?.name || selected)) return;
    notify(t("instances.preparingLaunch"));
    const result = await launchGame(selected, overview?.activeAccountId ?? accounts?.[0]?.id ?? "");
    notify(t("instances.launchAccepted", { sessionId: result.sessionId }));
  };

  const toggleMod = async (modId: string, file: string, enabled: boolean) => {
    const key = displayModFile(file);
    if (togglingMods[key] || busyModId === modId) return;
    setTogglingMods((previous) => ({ ...previous, [key]: true }));
    setOptimisticEnabled((previous) => ({ ...previous, [key]: enabled }));
    try {
      const result = await toggleModCommand(selected, modId, enabled);
      await Promise.all([refreshSettingsResources(result.changed), loadInstanceMods(selected)]);
    } catch (error) {
      notify(error instanceof Error ? error.message : t("instances.toggleModFailed"));
    } finally {
      setOptimisticEnabled((previous) => {
        if (!(key in previous)) return previous;
        const next = { ...previous };
        delete next[key];
        return next;
      });
      setTogglingMods((previous) => {
        if (!(key in previous)) return previous;
        const next = { ...previous };
        delete next[key];
        return next;
      });
    }
  };

  const deleteMod = async (modId: string, name: string) => {
    if (busyModId) return;
    setBusyModId(modId);
    try {
      const result = await deleteModCommand(selected, modId);
      await Promise.all([refreshSettingsResources(result.changed), loadInstanceMods(selected)]);
      notify(`${result.message} ${name}`);
    } catch (error) {
      notify(error instanceof Error ? error.message : t("instances.deleteModFailed"));
    } finally {
      setBusyModId(null);
    }
  };

  const saveOptions = async (overrideInherit?: boolean) => {
    if (!options) {
      notify(t("instances.validation.reloadFirst"));
      return;
    }
    const nextInherit = overrideInherit ?? inherit;
    const name = form.displayName.trim();
    if (name.length === 0 || name.length > LIMITS.displayNameMax) {
      notify(t("instances.validation.displayNameRange", { max: LIMITS.displayNameMax }));
      return;
    }
    const ram = Number.parseInt(form.ram, 10);
    if (!Number.isFinite(ram) || ram < LIMITS.ramMin || ram > LIMITS.ramMax) {
      notify(t("instances.validation.ramRange", { min: LIMITS.ramMin, max: LIMITS.ramMax }));
      return;
    }
    const width = Number.parseInt(form.width, 10);
    if (!Number.isFinite(width) || width < LIMITS.windowWidthMin || width > LIMITS.windowWidthMax) {
      notify(t("instances.validation.widthRange", { min: LIMITS.windowWidthMin, max: LIMITS.windowWidthMax }));
      return;
    }
    const height = Number.parseInt(form.height, 10);
    if (!Number.isFinite(height) || height < LIMITS.windowHeightMin || height > LIMITS.windowHeightMax) {
      notify(t("instances.validation.heightRange", { min: LIMITS.windowHeightMin, max: LIMITS.windowHeightMax }));
      return;
    }
    const result = await saveLaunchOptionsCommand(
      options.token,
      selected,
      name,
      {
        autoMemory: form.autoMemory,
        fullScreen: form.fullScreen,
        ramMb: ram,
        width,
        height,
        java: form.java.trim(),
        jvmArguments: form.jvmArguments,
        windowTitle: form.windowTitle.trim(),
        server: form.server.trim(),
        autoChinese: form.autoChinese,
      },
      nextInherit,
    );
    await refreshState();
    await loadOptions(selected);
    notify(nextInherit ? t("instances.restoredGlobalLaunch") : result.message);
  };

  const clone = async () => {
    const name = cloneName.trim();
    if (name.length === 0) {
      notify(t("instances.validation.cloneNameRequired"));
      return;
    }
    try {
      const result = await cloneInstanceCommand(selected, name, cloneSaves, cloneServers);
      await refreshState();
      setCloneName("");
      notify(result.message);
    } catch (error) {
      notify(String(error));
    }
  };

  const previewUninstall = async () => {
    const preview = await previewUninstallCommand(selected);
    setUninstall(preview);
    setConfirmed(false);
  };

  const applyUninstall = async () => {
    if (!uninstall) return;
    const planId = uninstall.planId;
    setUninstall(null);
    setConfirmed(false);
    try {
      const result = await applyUninstallCommand(planId);
      await refreshState();
      notify(result.message);
    } catch (error) {
      notify(String(error));
    }
  };

  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const requestId = useRef(0);
  useEffect(() => {
    requestId.current++;
    setCheckingUpdates(false);
    setUpdates(null);
    setSelectedUpdates([]);
    setUpdatePreview(null);
  }, [selected]);

  const checkUpdates = async () => {
    const request = ++requestId.current;
    setCheckingUpdates(true);
    setUpdates(null);
    setUpdatePreview(null);
    try {
      const info = await checkUpdatesCommand(selected);
      if (request !== requestId.current) return;
      setUpdates(info);
      setSelectedUpdates(info.items.filter((item) => item.available).map((item) => item.id));
    } catch (error) {
      if (request === requestId.current) notify(String(error));
    } finally {
      if (request === requestId.current) setCheckingUpdates(false);
    }
  };

  const previewUpdates = async () => {
    if (!updates) return;
    if (selectedUpdates.length === 0) {
      notify(t("instances.maintenance.selectUpdatesFirst"));
      return;
    }
    setUpdatePreview(null);
    notify(t("instances.maintenance.resolvingUpdates"));
    const request = ++requestId.current;
    try {
      const preview = await previewUpdatesCommand(updates.checkId, selectedUpdates);
      if (request === requestId.current) setUpdatePreview(preview);
    } catch (error) {
      if (request === requestId.current) notify(String(error));
    }
  };

  const applyUpdates = async () => {
    if (!updatePreview) return;
    const planId = updatePreview.planId;
    setUpdatePreview(null);
    await applyUpdatesCommand(planId);
    await refreshState();
    notify(t("instances.maintenance.updatesQueued"));
  };

  const instances = instanceCatalog ? validInstances(instanceCatalog.items) : [];
  const current = instances.find((item) => item.id === selected);

  return (
    <div className="subpage">
      {embedded ? null : (
      <div className="stack" style={{ gap: 8 }}>
        <h1 className="page-title">{t("instances.title")}</h1>
        <div className="row" style={{ gap: 8 }}>
          <AppSelect value={selected}
            style={{ flex: 1 }}
            onChange={(event) => void changeInstance(event.target.value)}
          >
            {instances.length === 0 ? <option value="">{t("instances.noneInstalled")}</option> : null}
            {instances.map((item) => (
              <option key={item.id} value={item.id}>
                {item.displayName}
                {item.minecraft.length > 0 ? ` · ${item.minecraft}` : ""} · {item.loader}
              </option>
            ))}
          </AppSelect>
          <button type="button" className="btn primary" disabled={!current} onClick={() => void launch()}>
            {t("nav.home")}
          </button>
          <button
            type="button"
            className="btn ghost"
            disabled={!current}
            onClick={() => void openFolderCommand("version").then((result) => notify(result.message))}
          >
            {t("instances.versionFolder")}
          </button>
          <button type="button" className="btn ghost" style={{ marginRight: 20 }} onClick={() => void refresh()}>
            {t("common.refresh")}
          </button>
        </div>
        <p className="muted">
          {instances.length === 0
            ? t("instances.emptyHint")
            : t("instances.summaryFull", {
                count: instances.length,
                name: current?.displayName ?? selected,
                mc: current?.minecraft ?? "",
                loader: current?.loader ?? "",
              })}
        </p>
      </div>
      )}

      {embedded ? (
        <div className="tab-pill" ref={tabRef}>
          <span
            className="tab-indicator"
            style={{ transform: `translateX(${indicator.left}px)`, width: indicator.width }}
            aria-hidden="true"
          />
          {TAB_KEYS.map((key) => (
            <button
              key={key}
              type="button"
              data-tab={key}
              className={`tab-pill-item${tab === key ? " active" : ""}`}
              onClick={() => setTab(key)}
            >
              {t(`instances.tabs.${key}`)}
            </button>
          ))}
        </div>
      ) : (
        <div className="tabs" style={{ marginTop: 12 }}>
          {TAB_KEYS.map((key) => (
            <button
              key={key}
              type="button"
              className={`tab ${tab === key ? "active" : ""}`}
              onClick={() => setTab(key)}
            >
              {t(`instances.tabs.${key}`)}
            </button>
          ))}
        </div>
      )}

      <div className={`instance-tab-body${tabOut ? " is-fading" : ""}`}>
        {shownTab === "content" ? (
          <section className="card instance-card">
            <div className="instance-scroll">
              <div className="mod-list">
                {mods?.length ? (
                  mods.map((mod) => {
                    const displayFile = displayModFile(mod.file);
                    const effectiveEnabled =
                      displayFile in optimisticEnabled ? optimisticEnabled[displayFile] : mod.enabled;
                    const isBusy = busyModId === mod.id || Boolean(togglingMods[displayFile]);
                    const iconUrl = mod.icon || modIcons[mod.id] || getCachedModIcon(mod) || null;
                    const showImage = Boolean(iconUrl && !failedIconIds[displayFile]);
                    return (
                      <div
                        key={displayFile}
                        className={`mod-row${!effectiveEnabled ? " is-disabled" : ""}`}
                      >
                        <div className="mod-icon" aria-hidden="true">
                          {showImage && iconUrl ? (
                            <img
                              className="mod-icon-img"
                              src={iconUrl}
                              alt=""
                              loading="lazy"
                              onError={() =>
                                setFailedIconIds((previous) =>
                                  previous[displayFile] ? previous : { ...previous, [displayFile]: true },
                                )
                              }
                            />
                          ) : (
                            <SvgIcon src={cubeIcon} className="mod-icon-fallback" />
                          )}
                        </div>
                        <div className="mod-info">
                          <span className="mod-name">{mod.name}</span>
                          <span className="mod-meta">
                            {displayFile}
                            {mod.version.length > 0 ? ` · ${mod.version}` : ""} · {formatSize(mod.size)}
                          </span>
                        </div>
                        <div className="mod-actions">
                          <button
                            type="button"
                            className={`mod-action-btn${effectiveEnabled ? " is-disable" : " is-enable"}`}
                            data-tip={effectiveEnabled ? t("instances.disableMod") : t("instances.enableMod")}
                            aria-label={effectiveEnabled ? t("instances.disableMod") : t("instances.enableMod")}
                            disabled={isBusy}
                            onClick={() => void toggleMod(mod.id, mod.file, !effectiveEnabled)}
                          >
                            <SvgIcon src={effectiveEnabled ? banIcon : checkIcon} />
                          </button>
                          <button
                            type="button"
                            className="mod-action-btn is-delete"
                            data-tip={t("instances.deleteMod")}
                            aria-label={t("instances.deleteMod")}
                            disabled={isBusy}
                            onClick={() => void deleteMod(mod.id, mod.name)}
                          >
                            <SvgIcon src={trashIcon} />
                          </button>
                        </div>
                      </div>
                    );
                  })
                ) : modsLoading ? (
                  <div className="empty">{t("instances.loadingMods")}</div>
                ) : (
                  <div className="empty">{t("instances.noMods")}</div>
                )}
              </div>
            </div>
          </section>
        ) : null}

        {shownTab === "launch" ? (
          <InstanceLaunchSettings
            instanceId={selected}
            form={form}
            inherit={inherit}
            onFormChange={setForm}
            onInheritChange={setInherit}
            onStatusChange={notify}
            onSave={() => void saveOptions()}
            onResetGlobal={() => void saveOptions(true)}
            onReload={() => void loadOptions(selected, true)}
          />
        ) : null}

        {shownTab === "maintenance" ? (
          <section className="card instance-card">
            <div className="instance-scroll">
              <div className="stack" style={{ gap: 10, paddingTop: 8 }}>
                <span className="field-label">{t("instances.maintenance.cloneTitle")}</span>
                <div className="row" style={{ gap: 8 }}>
                  <AppInput placeholder={t("instances.maintenance.clonePlaceholder")}
                    value={cloneName}
                    onChange={(event) => setCloneName(event.target.value)}
                  />
                  <button type="button" className="btn primary" onClick={() => void clone()}>
                    {t("instances.maintenance.cloneBtn")}
                  </button>
                </div>
                <div className="row" style={{ gap: 14 }}>
                  <label className="checkbox">
                    <input type="checkbox" checked={cloneSaves} onChange={(event) => setCloneSaves(event.target.checked)} />
                    {t("instances.maintenance.includeSaves")}
                  </label>
                  <label className="checkbox">
                    <input
                      type="checkbox"
                      checked={cloneServers}
                      onChange={(event) => setCloneServers(event.target.checked)}
                    />
                    {t("instances.maintenance.includeServers")}
                  </label>
                </div>

                <span className="field-label">{t("instances.maintenance.exportTitle")}</span>
                <div className="row" style={{ gap: 14 }}>
                  <label className="checkbox">
                    <input type="checkbox" checked={exportSaves} onChange={(event) => setExportSaves(event.target.checked)} />
                    {t("instances.maintenance.includeSaves")}
                  </label>
                  <label className="checkbox">
                    <input
                      type="checkbox"
                      checked={exportServers}
                      onChange={(event) => setExportServers(event.target.checked)}
                    />
                    {t("instances.maintenance.includeServers")}
                  </label>
                  <button
                    type="button"
                    className="btn ghost"
                    disabled={!current}
                    onClick={() => void exportPack()}
                  >
                    {t("instances.maintenance.chooseExportPath")}
                  </button>
                </div>

                <span className="field-label">{t("instances.maintenance.uninstallTitle")}</span>
                <p className="muted">{t("instances.maintenance.uninstallHint")}</p>
                <button
                  type="button"
                  className="btn ghost"
                  style={{ alignSelf: "flex-start" }}
                  disabled={!current}
                  onClick={() => void previewUninstall().catch((error: unknown) => notify(String(error)))}
                >
                  {t("instances.maintenance.previewUninstall")}
                </button>
                <div className="stack" style={{ gap: 6 }}>
                  {uninstall ? (
                    <div className="stack" style={{ gap: 6 }}>
                      <span className="field-label">{t("instances.maintenance.uninstallTarget", { name: uninstall.name })}</span>
                      <p className="muted">{uninstall.notice}</p>
                      {uninstall.paths.map((path) => (
                        <span className="muted" key={path}>
                          · {path}
                        </span>
                      ))}
                      <label className="checkbox">
                        <input
                          type="checkbox"
                          checked={confirmed}
                          onChange={(event) => setConfirmed(event.target.checked)}
                        />
                        {t("instances.maintenance.confirmBackupCheck")}
                      </label>
                      <button
                        type="button"
                        className="btn ghost"
                        style={{ alignSelf: "flex-start" }}
                        disabled={!confirmed}
                        onClick={() => void applyUninstall()}
                      >
                        {t("instances.maintenance.confirmUninstall")}
                      </button>
                    </div>
                  ) : (
                    <p className="muted">{t("instances.maintenance.noUninstallPreview")}</p>
                  )}
                </div>

                <span className="field-label">{t("instances.maintenance.updatesTitle")}</span>
                <p className="muted">{t("instances.maintenance.updatesHint")}</p>
                <button
                  type="button"
                  className="btn ghost"
                  style={{ alignSelf: "flex-start" }}
                  disabled={!current || checkingUpdates}
                  onClick={() => void checkUpdates()}
                >
                  {checkingUpdates ? t("instances.maintenance.checkingUpdates") : t("instances.maintenance.checkUpdates")}
                </button>
                <div className="stack" style={{ gap: 6 }}>
                  {updates ? (
                    updates.items.length === 0 ? (
                      <p className="muted">{t("instances.maintenance.noManagedContent")}</p>
                    ) : (
                      <>
                        <UpdateList items={updates.items} selected={selectedUpdates}
                          onSelect={(ids) => {
                            requestId.current++;
                            setSelectedUpdates(ids);
                            setUpdatePreview(null);
                          }}
                        />
                        <button
                          type="button"
                          className="btn ghost"
                          style={{ alignSelf: "flex-start" }}
                          disabled={!selectedUpdates.length}
                          onClick={() => void previewUpdates()}
                        >
                          {t("instances.maintenance.previewUpdates")}
                        </button>
                      </>
                    )
                  ) : (
                    <p className="muted">{checkingUpdates ? null : t("instances.maintenance.noUpdatesChecked")}</p>
                  )}
                </div>
                <div className="stack" style={{ gap: 6 }}>
                  {updatePreview ? (
                    <>
                      <span className="field-label">
                        {t("instances.maintenance.updatePreviewTitle", {
                          size: (updatePreview.bytes / 1048576).toFixed(2),
                        })}
                      </span>
                      {updatePreview.changes.map((change) => (
                        <span className="muted" key={`${change.project}-${change.path}`}>
                          {change.project}: {change.before} → {change.after}
                          {"\n"}
                          {change.oldPath !== change.path ? `${change.oldPath} → ` : ""}{change.path}
                        </span>
                      ))}
                      <button
                        type="button"
                        className="btn ghost"
                        style={{ alignSelf: "flex-start" }}
                        onClick={() => void applyUpdates()}
                      >
                        {t("instances.maintenance.queueUpdates")}
                      </button>
                    </>
                  ) : (
                    <p className="muted">{t("instances.maintenance.noUpdatePreview")}</p>
                  )}
                </div>
              </div>
            </div>
          </section>
        ) : null}
      </div>

    </div>
  );
}
