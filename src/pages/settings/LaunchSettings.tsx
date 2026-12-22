import { useEffect, useRef, useState } from "react";
import {
  getCachedJava,
  saveSettings as saveSettingsCommand,
  scanJava as scanJavaCommand,
} from "../../api/commands/settings";
import { AppInput } from "../../components/AppInput";
import { LIMITS } from "../../constants";
import { cleanJavaPath } from "../../shell/javaDisplayPreference";
import { useI18n } from "../../i18n";
import type { AppSettingsPatch } from "@mcugl/plugin-sdk/generated";
import JavaListPicker from "./JavaListPicker";
import SettingRow from "./SettingRow";
import SettingsCard from "./SettingsCard";
import { useSettingsData } from "./SettingsData";
import { useSettingsStatus } from "./useSettingsStatus";

interface LaunchSettingsProps {
  active: boolean;
}

/** 启动：Java 列表、内存与分辨率，全部更改即刻保存。 */
export default function LaunchSettings({ active }: LaunchSettingsProps) {
  const { settings, resourceVersions, refreshSettingsResources } = useSettingsData();
  const { say } = useSettingsStatus();
  const { t } = useI18n();
  const [java, setJava] = useState("");
  const [ram, setRam] = useState("4096");
  const [width, setWidth] = useState("1280");
  const [height, setHeight] = useState("720");
  const [autoMemory, setAutoMemory] = useState(true);
  const [autoChinese, setAutoChinese] = useState(true);
  const [hydrated, setHydrated] = useState(false);

  const revisionRef = useRef(resourceVersions.settings?.revision ?? 0);
  revisionRef.current = resourceVersions.settings?.revision ?? revisionRef.current;
  const saveChainRef = useRef<Promise<void>>(Promise.resolve());
  const debounceTimerRef = useRef<number | null>(null);

  const [javaItems, setJavaItems] = useState<Awaited<ReturnType<typeof scanJavaCommand>>>(
    () => getCachedJava() ?? [],
  );
  const [javaScanning, setJavaScanning] = useState(false);
  const [javaScannedOnce, setJavaScannedOnce] = useState(false);

  useEffect(() => {
    if (hydrated) return;
    setJava(cleanJavaPath(settings.java));
    setRam(String(settings.ram));
    setWidth(String(settings.width));
    setHeight(String(settings.height));
    setAutoMemory(settings.autoMemory);
    setAutoChinese(settings.autoChinese);
    setHydrated(true);
  }, [hydrated, settings]);

  useEffect(
    () => () => {
      if (debounceTimerRef.current !== null) {
        window.clearTimeout(debounceTimerRef.current);
      }
    },
    [],
  );

  const scanJava = async (refresh = false) => {
    setJavaScanning(true);
    try {
      const found = await scanJavaCommand(refresh);
      setJavaItems(found);
      if (refresh) {
        say(
          "launch:java",
          found.length === 0
            ? t("settings.launch.javaNotFound")
            : t("settings.launch.javaFoundCount", { count: found.length }),
        );
      }
    } catch (error) {
      say("launch:java", error instanceof Error ? error.message : t("settings.launch.javaScanFailed"));
    } finally {
      setJavaScanning(false);
    }
  };

  useEffect(() => {
    if (!active || javaScannedOnce) return;
    setJavaScannedOnce(true);
    void scanJava(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, javaScannedOnce]);

  if (!active) return null;

  /** 串行提交设置补丁，防止快速连续切换时触发版本号冲突。 */
  const persistSettings = (
    channel: "launch:settings" | "launch:java",
    patch: AppSettingsPatch,
    successMessage?: string,
  ) => {
    saveChainRef.current = saveChainRef.current.then(async () => {
      try {
        const result = await saveSettingsCommand(patch, revisionRef.current);
        revisionRef.current += 1;
        await refreshSettingsResources(result.changed);
        if (successMessage) say(channel, successMessage);
      } catch (error) {
        say(channel, error instanceof Error ? error.message : t("settings.launch.saveFailed"));
      }
    });
    return saveChainRef.current;
  };

  const commitRam = (raw: string, announceError = true) => {
    const value = Number.parseInt(raw, 10);
    if (!Number.isFinite(value) || value < LIMITS.ramMin || value > LIMITS.ramMax) {
      if (announceError) {
        say("launch:settings", t("settings.launch.ramRangeError", { min: LIMITS.ramMin, max: LIMITS.ramMax }));
      }
      return;
    }
    if (value === settings.ram) return;
    void persistSettings("launch:settings", { ram: value });
  };

  const commitSize = (rawW: string, rawH: string, announceError = true) => {
    const w = Number.parseInt(rawW, 10);
    const h = Number.parseInt(rawH, 10);
    if (!Number.isFinite(w) || w < LIMITS.windowWidthMin || w > LIMITS.windowWidthMax) {
      if (announceError) {
        say("launch:settings", t("settings.launch.widthRangeError", { min: LIMITS.windowWidthMin, max: LIMITS.windowWidthMax }));
      }
      return;
    }
    if (!Number.isFinite(h) || h < LIMITS.windowHeightMin || h > LIMITS.windowHeightMax) {
      if (announceError) {
        say("launch:settings", t("settings.launch.heightRangeError", { min: LIMITS.windowHeightMin, max: LIMITS.windowHeightMax }));
      }
      return;
    }
    if (w === settings.width && h === settings.height) return;
    void persistSettings("launch:settings", { width: w, height: h });
  };

  const scheduleCommit = (fn: () => void) => {
    if (debounceTimerRef.current !== null) {
      window.clearTimeout(debounceTimerRef.current);
    }
    debounceTimerRef.current = window.setTimeout(() => {
      debounceTimerRef.current = null;
      fn();
    }, 450);
  };

  const handleSelectJava = (nextPath: string) => {
    const cleaned = cleanJavaPath(nextPath);
    setJava(cleaned);
    void persistSettings(
      "launch:java",
      { java: cleaned },
      cleaned ? t("settings.launch.javaSwitched") : t("settings.launch.javaRestoredAuto"),
    );
  };

  return (
    <div className="settings-cards">
      <SettingsCard title={t("settings.launch.cardTitle")}>
        <SettingRow
          title={t("settings.launch.javaList")}
          control={
            <JavaListPicker
              value={java}
              scannedItems={javaItems}
              scanning={javaScanning}
              onSelect={handleSelectJava}
              onRescan={() => void scanJava(true)}
              onMessage={(msg) => say("launch:java", msg)}
            />
          }
        >
          <span className="setting-subtitle">
            {java.trim() || t("settings.launch.javaAutoSubtitle")}
          </span>
        </SettingRow>

        <SettingRow
          title={t("settings.launch.autoMemory")}
          control={
            <button
              type="button"
              role="switch"
              aria-checked={autoMemory}
              aria-label={t("settings.launch.autoMemory")}
              className={`switch${autoMemory ? " on" : ""}`}
              onClick={() => {
                const next = !autoMemory;
                setAutoMemory(next);
                void persistSettings("launch:settings", { autoMemory: next });
              }}
            >
              <span className="switch-thumb" />
            </button>
          }
        >
          <span className="setting-subtitle">{t("settings.launch.autoMemoryHint")}</span>
        </SettingRow>

        <SettingRow
          title={t("settings.launch.maxMemory")}
          control={
            <div className="setting-control">
              <AppInput
                className="setting-control-num"
                value={ram}
                onChange={(event) => {
                  const next = event.target.value;
                  setRam(next);
                  scheduleCommit(() => commitRam(next, false));
                }}
                onBlur={() => commitRam(ram, true)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.currentTarget.blur();
                  }
                }}
              />
              <span className="muted">MB</span>
            </div>
          }
        >
          <span className="setting-subtitle">
            {t("settings.launch.maxMemoryHint", { min: LIMITS.ramMin, max: LIMITS.ramMax })}
          </span>
        </SettingRow>

        <SettingRow
          title={t("settings.launch.resolution")}
          control={
            <div className="setting-control">
              <AppInput
                className="setting-control-num"
                aria-label={t("settings.launch.resolutionWidthAria")}
                value={width}
                onChange={(event) => {
                  const next = event.target.value;
                  setWidth(next);
                  scheduleCommit(() => commitSize(next, height, false));
                }}
                onBlur={() => commitSize(width, height, true)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.currentTarget.blur();
                  }
                }}
              />
              <span className="setting-control-x">×</span>
              <AppInput
                className="setting-control-num"
                aria-label={t("settings.launch.resolutionHeightAria")}
                value={height}
                onChange={(event) => {
                  const next = event.target.value;
                  setHeight(next);
                  scheduleCommit(() => commitSize(width, next, false));
                }}
                onBlur={() => commitSize(width, height, true)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.currentTarget.blur();
                  }
                }}
              />
            </div>
          }
        >
          <span className="setting-subtitle">{t("settings.launch.resolutionHint")}</span>
        </SettingRow>

        <SettingRow
          title={t("settings.launch.autoChinese")}
          control={
            <button
              type="button"
              role="switch"
              aria-checked={autoChinese}
              aria-label={t("settings.launch.autoChinese")}
              className={`switch${autoChinese ? " on" : ""}`}
              onClick={() => {
                const next = !autoChinese;
                setAutoChinese(next);
                void persistSettings("launch:settings", { autoChinese: next });
              }}
            >
              <span className="switch-thumb" />
            </button>
          }
        >
          <span className="setting-subtitle">{t("settings.launch.autoChineseHint")}</span>
        </SettingRow>
      </SettingsCard>
    </div>
  );
}
