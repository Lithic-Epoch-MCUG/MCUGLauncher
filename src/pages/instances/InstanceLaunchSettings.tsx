import { useEffect, useMemo, useRef, useState } from "react";
import { openPathInExplorer } from "../../api/commands/pathPicker";
import { getCachedJava, openFolder as openFolderCommand, scanJava as scanJavaCommand } from "../../api/commands/settings";
import { AppInput, AppSelect, AppTextarea } from "../../components/AppInput";
import FadeScrollbar from "../../components/FadeScrollbar";
import { LIMITS } from "../../constants";
import { useI18n } from "../../i18n";
import { cleanJavaPath, formatJavaLabel, useJavaArchShown } from "../../shell/javaDisplayPreference";
import { buildVisibleJavaList, loadJavaListPrefs, normalizeJavaKey } from "../../shell/javaListPreference";
import type { JavaInfo } from "@mcugl/plugin-sdk/generated";
import JavaListPicker from "../settings/JavaListPicker";
import SettingRow from "../settings/SettingRow";
import SettingsCard from "../settings/SettingsCard";
import "../SettingsPage.css";

export interface InstanceLaunchForm {
  displayName: string;
  java: string;
  autoMemory: boolean;
  ram: string;
  width: string;
  height: string;
  fullScreen: boolean;
  autoChinese: boolean;
  windowTitle: string;
  server: string;
  jvmArguments: string;
}

interface InstanceLaunchSettingsProps {
  instanceId?: string;
  form: InstanceLaunchForm;
  inherit: boolean;
  onFormChange: (next: InstanceLaunchForm) => void;
  onInheritChange: (next: boolean) => void;
  onStatusChange: (message: string) => void;
  onSave: () => void;
  onResetGlobal: () => void;
  onReload: () => void;
}

type InstanceJavaMode = "auto" | "version_range" | "instance_folder" | "specific";

/** 解析 PCL 风格的 Java 版本区间表达式，例如 `[17, 25)`、`[21, )`、`(, 18)`。 */
function matchJavaVersionRange(major: number, expr: string): boolean | null {
  const trimmed = expr.trim();
  if (!trimmed) return null;
  const match = /^([[(])\s*(\d+(?:\.\d+)*)?\s*,\s*(\d+(?:\.\d+)*)?\s*([\])])$/.exec(trimmed);
  if (!match) return null;
  const [, leftBracket, rawMin, rawMax, rightBracket] = match;
  if (major <= 0) return false;
  if (rawMin) {
    const minMajor = Number.parseInt(rawMin.split(".")[0], 10);
    if (!Number.isFinite(minMajor)) return null;
    if (leftBracket === "[" ? major < minMajor : major <= minMajor) return false;
  }
  if (rawMax) {
    const maxMajor = Number.parseInt(rawMax.split(".")[0], 10);
    if (!Number.isFinite(maxMajor)) return null;
    if (rightBracket === "]" ? major > maxMajor : major >= maxMajor) return false;
  }
  return true;
}

function isValidRangeExpr(expr: string): boolean {
  return matchJavaVersionRange(21, expr) !== null;
}

/**
 * 单个实例的启动设置：集成 PCL 风格 4 模式 Java 选择器与启动参数配置。
 */
export default function InstanceLaunchSettings({
  instanceId = "",
  form,
  inherit,
  onFormChange,
  onInheritChange,
  onStatusChange,
  onSave,
  onResetGlobal,
  onReload,
}: InstanceLaunchSettingsProps) {
  const { t } = useI18n();
  const showJavaArch = useJavaArchShown();
  const scrollRef = useRef<HTMLDivElement>(null);
  const [javaItems, setJavaItems] = useState<JavaInfo[]>(() => getCachedJava() ?? []);
  const [javaScanning, setJavaScanning] = useState(false);
  const [javaScannedOnce, setJavaScannedOnce] = useState(false);
  const [javaMode, setJavaMode] = useState<InstanceJavaMode>(() =>
    form.java.trim().length > 0 ? "specific" : "auto",
  );
  const [versionRange, setVersionRange] = useState("[21, )");

  const instanceDir = instanceId.startsWith("local:") ? instanceId.slice("local:".length) : "";
  const orderedJavaItems = useMemo(
    () => buildVisibleJavaList(javaItems, loadJavaListPrefs()),
    [javaItems],
  );

  // 切换实例时同步初始化 Java 选择模式
  useEffect(() => {
    setJavaMode(form.java.trim().length > 0 ? "specific" : "auto");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [instanceId]);

  const scanJava = async (refresh = false) => {
    setJavaScanning(true);
    try {
      const found = await scanJavaCommand(refresh);
      setJavaItems(found);
      if (refresh) {
        onStatusChange(
          found.length === 0
            ? t("javaPrompt.notFound")
            : t("instances.launchSettings.javaScanFound", { count: found.length }),
        );
      }
    } catch (error) {
      onStatusChange(error instanceof Error ? error.message : t("instances.launchSettings.javaScanFailed"));
    } finally {
      setJavaScanning(false);
    }
  };

  useEffect(() => {
    if (javaScannedOnce) return;
    setJavaScannedOnce(true);
    void scanJava(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [javaScannedOnce]);

  /** 版本区间模式下的实时匹配结果 */
  const rangeMatchedJava = useMemo(() => {
    if (javaMode !== "version_range" || !isValidRangeExpr(versionRange)) return null;
    return orderedJavaItems.find((item) => matchJavaVersionRange(item.major, versionRange) === true) ?? null;
  }, [javaMode, versionRange, orderedJavaItems]);

  /** 版本文件夹模式下的检测结果 */
  const folderMatchedJava = useMemo(() => {
    if (javaMode !== "instance_folder" || !instanceDir) return null;
    const prefix = normalizeJavaKey(instanceDir).replace(/\\+$/, "") + "\\";
    return orderedJavaItems.find((item) => normalizeJavaKey(item.path).startsWith(prefix)) ?? null;
  }, [javaMode, instanceDir, orderedJavaItems]);

  const ensureIndependent = () => {
    if (inherit) onInheritChange(false);
  };

  const handleModeChange = (nextMode: InstanceJavaMode) => {
    setJavaMode(nextMode);
    if (nextMode === "auto") {
      onFormChange({ ...form, java: "" });
      return;
    }
    ensureIndependent();
    if (nextMode === "version_range") {
      const hit = isValidRangeExpr(versionRange)
        ? orderedJavaItems.find((item) => matchJavaVersionRange(item.major, versionRange) === true) ?? null
        : null;
      if (hit) onFormChange({ ...form, java: cleanJavaPath(hit.path) });
    } else if (nextMode === "instance_folder") {
      const prefix = instanceDir ? normalizeJavaKey(instanceDir).replace(/\\+$/, "") + "\\" : "";
      const hit = prefix
        ? orderedJavaItems.find((item) => normalizeJavaKey(item.path).startsWith(prefix)) ?? null
        : null;
      if (hit) onFormChange({ ...form, java: cleanJavaPath(hit.path) });
    }
  };

  const handleRangeChange = (nextExpr: string) => {
    setVersionRange(nextExpr);
    ensureIndependent();
    if (!isValidRangeExpr(nextExpr)) return;
    const hit = orderedJavaItems.find((item) => matchJavaVersionRange(item.major, nextExpr) === true) ?? null;
    if (hit) {
      onFormChange({ ...form, java: cleanJavaPath(hit.path) });
    }
  };

  const openInstanceFolder = async () => {
    if (instanceDir) {
      const message = await openPathInExplorer(instanceDir);
      onStatusChange(message);
      return;
    }
    const result = await openFolderCommand("version");
    onStatusChange(result.message);
  };

  const updateLaunchField = (patch: Partial<InstanceLaunchForm>) => {
    ensureIndependent();
    onFormChange({ ...form, ...patch });
  };

  return (
    <div className="fade-scroll-shell instance-launch-shell">
      <div ref={scrollRef} className="instance-launch-scroll fade-scroll-target">
        <div className="settings-cards">
          <SettingsCard title={t("instances.launchSettings.cardGeneral")}>
            <SettingRow
              title={t("instances.launchSettings.displayName")}
              control={
                <AppInput
                  className="setting-control-input-wide"
                  placeholder={t("instances.launchSettings.displayNamePlaceholder")}
                  value={form.displayName}
                  onChange={(event) => onFormChange({ ...form, displayName: event.target.value })}
                />
              }
            >
              <span className="setting-subtitle">{t("instances.launchSettings.displayNameSub")}</span>
            </SettingRow>

            <SettingRow
              title={t("instances.launchSettings.autoChinese")}
              control={
                <button
                  type="button"
                  role="switch"
                  aria-checked={form.autoChinese}
                  aria-label={t("instances.launchSettings.autoChinese")}
                  className={`switch${form.autoChinese ? " on" : ""}`}
                  onClick={() => updateLaunchField({ autoChinese: !form.autoChinese })}
                >
                  <span className="switch-thumb" />
                </button>
              }
            >
              <span className="setting-subtitle">{t("instances.launchSettings.autoChineseSub")}</span>
            </SettingRow>
          </SettingsCard>

          <SettingsCard title={t("instances.launchSettings.cardJavaMem")}>
            {/* PCL 风格 4 模式 Java 选择器 */}
            <div className="inst-java-block" style={{ paddingTop: 0, borderTop: 0 }}>
              <div className="setting-row">
                <div className="setting-copy">
                  <span className="setting-title">{t("instances.launchSettings.javaTitle")}</span>
                  <span className="setting-subtitle">{t("instances.launchSettings.javaSub")}</span>
                </div>
                <div className="setting-control inst-java-controls">
                  <AppSelect
                    className="inst-java-mode-select"
                    value={javaMode}
                    onChange={(event) => handleModeChange(event.target.value as InstanceJavaMode)}
                  >
                    <option value="auto">{t("instances.launchSettings.javaModeAuto")}</option>
                    <option
                      value="version_range"
                      data-tip={t("instances.launchSettings.javaModeRangeTip")}
                      data-tip-variant="card"
                      data-tip-anchor="cursor"
                    >
                      {t("instances.launchSettings.javaModeRange")}
                    </option>
                    <option
                      value="instance_folder"
                      data-tip={t("instances.launchSettings.javaModeFolderTip")}
                      data-tip-variant="card"
                      data-tip-anchor="cursor"
                    >
                      {t("instances.launchSettings.javaModeFolder")}
                    </option>
                    <option
                      value="specific"
                      data-tip={t("instances.launchSettings.javaModeSpecificTip")}
                      data-tip-variant="card"
                      data-tip-anchor="cursor"
                    >
                      {t("instances.launchSettings.javaModeSpecific")}
                    </option>
                  </AppSelect>
                  {javaMode === "version_range" ? (
                    <AppInput
                      className="inst-java-range-input"
                      aria-label={t("instances.launchSettings.javaRangeAria")}
                      placeholder="[21.0, )"
                      data-tip={t("instances.launchSettings.javaRangeTip")}
                      data-tip-variant="card"
                      data-tip-anchor="cursor"
                      value={versionRange}
                      onChange={(event) => handleRangeChange(event.target.value)}
                    />
                  ) : null}
                </div>
              </div>

              {javaMode === "version_range" ? (
                !isValidRangeExpr(versionRange) ? (
                  <div className="inst-java-notice is-danger">
                    {t("instances.launchSettings.javaRangeInvalid")}
                  </div>
                ) : rangeMatchedJava ? (
                  <div className="inst-java-notice is-info">
                    {t("instances.launchSettings.javaWillUse", {
                      label: formatJavaLabel(rangeMatchedJava, showJavaArch),
                      path: cleanJavaPath(rangeMatchedJava.path),
                    })}
                  </div>
                ) : (
                  <div className="inst-java-notice is-danger">
                    {t("instances.launchSettings.javaRangeNotFound", { range: versionRange.trim() })}
                  </div>
                )
              ) : null}

              {javaMode === "instance_folder" ? (
                folderMatchedJava ? (
                  <div className="inst-java-notice is-info">
                    {t("instances.launchSettings.javaWillUse", {
                      label: formatJavaLabel(folderMatchedJava, showJavaArch),
                      path: cleanJavaPath(folderMatchedJava.path),
                    })}
                  </div>
                ) : (
                  <button
                    type="button"
                    className="inst-java-notice is-danger is-clickable"
                    onClick={() => void openInstanceFolder()}
                  >
                    {t("instances.launchSettings.javaFolderNotFound")}
                  </button>
                )
              ) : null}

              {javaMode === "specific" ? (
                <div className="inst-java-specific">
                  <JavaListPicker
                    value={form.java}
                    scannedItems={javaItems}
                    scanning={javaScanning}
                    hideAutoOption
                    placeholder={t("instances.launchSettings.javaPickPlaceholder")}
                    onSelect={(nextPath) => {
                      updateLaunchField({ java: cleanJavaPath(nextPath) });
                      onStatusChange(t("instances.launchSettings.javaSelectedHint"));
                    }}
                    onRescan={() => void scanJava(true)}
                    onMessage={onStatusChange}
                  />
                </div>
              ) : null}
            </div>

            <SettingRow
              title={t("instances.launchSettings.autoMemory")}
              control={
                <button
                  type="button"
                  role="switch"
                  aria-checked={form.autoMemory}
                  aria-label={t("instances.launchSettings.autoMemory")}
                  className={`switch${form.autoMemory ? " on" : ""}`}
                  onClick={() => updateLaunchField({ autoMemory: !form.autoMemory })}
                >
                  <span className="switch-thumb" />
                </button>
              }
            >
              <span className="setting-subtitle">{t("instances.launchSettings.autoMemorySub")}</span>
            </SettingRow>

            <SettingRow
              title={t("instances.launchSettings.maxMemory")}
              control={
                <div className="setting-control">
                  <AppInput
                    className="setting-control-num"
                    value={form.ram}
                    onChange={(event) => updateLaunchField({ ram: event.target.value })}
                  />
                  <span className="muted">MB</span>
                </div>
              }
            >
              <span className="setting-subtitle">
                {t("instances.launchSettings.maxMemoryRange", { min: LIMITS.ramMin, max: LIMITS.ramMax })}
              </span>
            </SettingRow>
          </SettingsCard>

          <SettingsCard title={t("instances.launchSettings.cardWindow")}>
            <SettingRow
              title={t("instances.launchSettings.resolution")}
              control={
                <div className="setting-control">
                  <AppInput
                    className="setting-control-num"
                    aria-label={t("instances.launchSettings.windowWidthAria")}
                    value={form.width}
                    onChange={(event) => updateLaunchField({ width: event.target.value })}
                  />
                  <span className="setting-control-x">×</span>
                  <AppInput
                    className="setting-control-num"
                    aria-label={t("instances.launchSettings.windowHeightAria")}
                    value={form.height}
                    onChange={(event) => updateLaunchField({ height: event.target.value })}
                  />
                </div>
              }
            >
              <span className="setting-subtitle">{t("instances.launchSettings.resolutionSub")}</span>
            </SettingRow>

            <SettingRow
              title={t("instances.launchSettings.fullscreen")}
              control={
                <button
                  type="button"
                  role="switch"
                  aria-checked={form.fullScreen}
                  aria-label={t("instances.launchSettings.fullscreen")}
                  className={`switch${form.fullScreen ? " on" : ""}`}
                  onClick={() => updateLaunchField({ fullScreen: !form.fullScreen })}
                >
                  <span className="switch-thumb" />
                </button>
              }
            >
              <span className="setting-subtitle">{t("instances.launchSettings.fullscreenSub")}</span>
            </SettingRow>

            <SettingRow
              title={t("instances.launchSettings.windowTitle")}
              control={
                <AppInput
                  className="setting-control-input"
                  placeholder={t("instances.launchSettings.windowTitlePlaceholder")}
                  value={form.windowTitle}
                  onChange={(event) => updateLaunchField({ windowTitle: event.target.value })}
                />
              }
            >
              <span className="setting-subtitle">{t("instances.launchSettings.windowTitleSub")}</span>
            </SettingRow>
          </SettingsCard>

          <SettingsCard title={t("instances.launchSettings.cardAdvanced")}>
            <SettingRow
              title={t("instances.launchSettings.autoJoinServer")}
              control={
                <AppInput
                  className="setting-control-input"
                  placeholder={t("instances.launchSettings.autoJoinServerPlaceholder")}
                  value={form.server}
                  onChange={(event) => updateLaunchField({ server: event.target.value })}
                />
              }
            >
              <span className="setting-subtitle">{t("instances.launchSettings.autoJoinServerSub")}</span>
            </SettingRow>

            <div className="setting-row-block">
              <div className="setting-copy">
                <span className="setting-title">{t("instances.launchSettings.extraJvmArgs")}</span>
                <span className="setting-subtitle">{t("instances.launchSettings.extraJvmArgsSub")}</span>
              </div>
              <AppTextarea
                rows={3}
                value={form.jvmArguments}
                onChange={(event) => updateLaunchField({ jvmArguments: event.target.value })}
              />
            </div>
          </SettingsCard>

          <div className="settings-actions">
            <button type="button" className="btn primary" onClick={onSave}>
              {t("instances.launchSettings.saveBtn")}
            </button>
            <button
              type="button"
              className="btn ghost"
              disabled={inherit}
              onClick={onResetGlobal}
            >
              {t("instances.launchSettings.resetGlobalBtn")}
            </button>
            <button type="button" className="btn ghost" onClick={onReload}>
              {t("instances.launchSettings.reloadBtn")}
            </button>
          </div>
        </div>
      </div>
      <FadeScrollbar targetRef={scrollRef} />
    </div>
  );
}
