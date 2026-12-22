import { useEffect, useMemo, useRef, useState } from "react";
import { openPathInExplorer } from "../../api/commands/pathPicker";
import { getCachedJava, openFolder as openFolderCommand, scanJava as scanJavaCommand } from "../../api/commands/settings";
import { AppInput, AppSelect, AppTextarea } from "../../components/AppInput";
import FadeScrollbar from "../../components/FadeScrollbar";
import { LIMITS } from "../../constants";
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

const RANGE_INPUT_TIP = [
  "输入允许的 Java 版本区间，例如 [17.0.1, 25.0)。",
  "方括号代表包含，圆括号代表不包含。不写其中一侧代表不限制。",
  "",
  "例如：",
  "[21.0, ) 代表至少需要 Java 21。",
  "(, 18.0) 代表允许 Java 17-，但不允许 Java 18+（圆括号代表不包含）。",
  "[8.0.81, 8.0.141] 则代表仅允许 Java 8u81 ~ 8u141。",
  "",
  "你可以在左侧选择“使用指定的 Java”来查看你电脑中已有的 Java 的版本号。",
].join("\n");

const MODE_RANGE_TIP = [
  "手动输入一个 Java 版本范围，启动器将选择符合该范围的 Java，如果没有合适的 Java 则自动下载。",
  "适合部分 Mod 需要特定 Java 版本才能启动的情况。",
].join("\n");

const MODE_FOLDER_TIP = [
  "手动在当前版本的文件夹中放置 Java 后，启动器将自动搜索并使用该 Java。",
  "适合整合包自带 Java 的情况。",
].join("\n");

const MODE_SPECIFIC_TIP = [
  "手动指定所使用的 Java 的绝对路径。",
  "若将该版本打包到其他电脑，此设置可能会失效。",
].join("\n");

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
        onStatusChange(found.length === 0 ? "没有找到可用的 Java。" : `已扫描到 ${found.length} 个 Java。`);
      }
    } catch (error) {
      onStatusChange(error instanceof Error ? error.message : "扫描 Java 失败。");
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
          <SettingsCard title="常规">
            <SettingRow
              title="实例显示名"
              control={
                <AppInput
                  className="setting-control-input-wide"
                  placeholder="1–120 个字符"
                  value={form.displayName}
                  onChange={(event) => onFormChange({ ...form, displayName: event.target.value })}
                />
              }
            >
              <span className="setting-subtitle">用于启动页与实例列表展示的名称</span>
            </SettingRow>

            <SettingRow
              title="启动时自动设置简体中文"
              control={
                <button
                  type="button"
                  role="switch"
                  aria-checked={form.autoChinese}
                  aria-label="启动时自动设置简体中文"
                  className={`switch${form.autoChinese ? " on" : ""}`}
                  onClick={() => updateLaunchField({ autoChinese: !form.autoChinese })}
                >
                  <span className="switch-thumb" />
                </button>
              }
            >
              <span className="setting-subtitle">仅在实例缺少语言选项时生效</span>
            </SettingRow>
          </SettingsCard>

          <SettingsCard title="Java 与内存">
            {/* PCL 风格 4 模式 Java 选择器 */}
            <div className="inst-java-block" style={{ paddingTop: 0, borderTop: 0 }}>
              <div className="setting-row">
                <div className="setting-copy">
                  <span className="setting-title">Java</span>
                  <span className="setting-subtitle">选择此实例启动时使用的 Java</span>
                </div>
                <div className="setting-control inst-java-controls">
                  <AppSelect
                    className="inst-java-mode-select"
                    value={javaMode}
                    onChange={(event) => handleModeChange(event.target.value as InstanceJavaMode)}
                  >
                    <option value="auto">自动选择</option>
                    <option
                      value="version_range"
                      data-tip={MODE_RANGE_TIP}
                      data-tip-variant="card"
                      data-tip-anchor="cursor"
                    >
                      自动选择指定版本的 Java
                    </option>
                    <option
                      value="instance_folder"
                      data-tip={MODE_FOLDER_TIP}
                      data-tip-variant="card"
                      data-tip-anchor="cursor"
                    >
                      使用版本文件夹中的 Java
                    </option>
                    <option
                      value="specific"
                      data-tip={MODE_SPECIFIC_TIP}
                      data-tip-variant="card"
                      data-tip-anchor="cursor"
                    >
                      使用指定的 Java
                    </option>
                  </AppSelect>
                  {javaMode === "version_range" ? (
                    <AppInput
                      className="inst-java-range-input"
                      aria-label="Java 版本区间"
                      placeholder="[21.0, )"
                      data-tip={RANGE_INPUT_TIP}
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
                    版本区间格式无效，请使用类似 [17, 25) 或 [21, ) 的区间表达式。
                  </div>
                ) : rangeMatchedJava ? (
                  <div className="inst-java-notice is-info">
                    将会使用：{formatJavaLabel(rangeMatchedJava, showJavaArch)}：{cleanJavaPath(rangeMatchedJava.path)}
                  </div>
                ) : (
                  <div className="inst-java-notice is-danger">
                    本机未找到符合区间 {versionRange.trim()} 的 Java，请调整区间或手动导入 Java。
                  </div>
                )
              ) : null}

              {javaMode === "instance_folder" ? (
                folderMatchedJava ? (
                  <div className="inst-java-notice is-info">
                    将会使用：{formatJavaLabel(folderMatchedJava, showJavaArch)}：{cleanJavaPath(folderMatchedJava.path)}
                  </div>
                ) : (
                  <button
                    type="button"
                    className="inst-java-notice is-danger is-clickable"
                    onClick={() => void openInstanceFolder()}
                  >
                    该版本的版本文件夹中没有发现任何 Java！
                    {"\n"}
                    请点击此处打开版本文件夹，然后将 Java 文件夹复制进去。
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
                    placeholder="点击选择 Java…"
                    onSelect={(nextPath) => {
                      updateLaunchField({ java: cleanJavaPath(nextPath) });
                      onStatusChange("已选择 Java，保存后生效。");
                    }}
                    onRescan={() => void scanJava(true)}
                    onMessage={onStatusChange}
                  />
                </div>
              ) : null}
            </div>

            <SettingRow
              title="自动分配内存"
              control={
                <button
                  type="button"
                  role="switch"
                  aria-checked={form.autoMemory}
                  aria-label="自动分配内存"
                  className={`switch${form.autoMemory ? " on" : ""}`}
                  onClick={() => updateLaunchField({ autoMemory: !form.autoMemory })}
                >
                  <span className="switch-thumb" />
                </button>
              }
            >
              <span className="setting-subtitle">根据系统可用内存自动计算分配大小</span>
            </SettingRow>

            <SettingRow
              title="最大内存"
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
                允许范围 {LIMITS.ramMin}–{LIMITS.ramMax} MB
              </span>
            </SettingRow>
          </SettingsCard>

          <SettingsCard title="游戏窗口">
            <SettingRow
              title="游戏分辨率"
              control={
                <div className="setting-control">
                  <AppInput
                    className="setting-control-num"
                    aria-label="游戏窗口宽"
                    value={form.width}
                    onChange={(event) => updateLaunchField({ width: event.target.value })}
                  />
                  <span className="setting-control-x">×</span>
                  <AppInput
                    className="setting-control-num"
                    aria-label="游戏窗口高"
                    value={form.height}
                    onChange={(event) => updateLaunchField({ height: event.target.value })}
                  />
                </div>
              }
            >
              <span className="setting-subtitle">启动游戏时的默认窗口宽高</span>
            </SettingRow>

            <SettingRow
              title="全屏启动"
              control={
                <button
                  type="button"
                  role="switch"
                  aria-checked={form.fullScreen}
                  aria-label="全屏启动"
                  className={`switch${form.fullScreen ? " on" : ""}`}
                  onClick={() => updateLaunchField({ fullScreen: !form.fullScreen })}
                >
                  <span className="switch-thumb" />
                </button>
              }
            >
              <span className="setting-subtitle">启动游戏后直接进入全屏模式</span>
            </SettingRow>

            <SettingRow
              title="窗口标题"
              control={
                <AppInput
                  className="setting-control-input"
                  placeholder="可留空"
                  value={form.windowTitle}
                  onChange={(event) => updateLaunchField({ windowTitle: event.target.value })}
                />
              }
            >
              <span className="setting-subtitle">留空则使用游戏默认标题</span>
            </SettingRow>
          </SettingsCard>

          <SettingsCard title="高级与联机">
            <SettingRow
              title="自动进入服务器"
              control={
                <AppInput
                  className="setting-control-input"
                  placeholder="例如 play.example.com"
                  value={form.server}
                  onChange={(event) => updateLaunchField({ server: event.target.value })}
                />
              }
            >
              <span className="setting-subtitle">留空则正常进入游戏主界面</span>
            </SettingRow>

            <div className="setting-row-block">
              <div className="setting-copy">
                <span className="setting-title">额外 JVM 参数</span>
                <span className="setting-subtitle">只接受 - 开头的参数；内存请使用上方设置</span>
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
              保存此实例设置
            </button>
            <button
              type="button"
              className="btn ghost"
              disabled={inherit}
              onClick={onResetGlobal}
            >
              恢复全局选项
            </button>
            <button type="button" className="btn ghost" onClick={onReload}>
              重新读取
            </button>
          </div>
        </div>
      </div>
      <FadeScrollbar targetRef={scrollRef} />
    </div>
  );
}
