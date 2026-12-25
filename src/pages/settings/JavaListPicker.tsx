import { useEffect, useMemo, useRef, useState } from "react";
import { openPathInExplorer, pickFile } from "../../api/commands/pathPicker";
import checkIcon from "../../assets/icons/ui/check.svg";
import refreshIcon from "../../assets/icons/ui/refresh.svg";
import SvgIcon from "../../components/SvgIcon";
import { cleanJavaPath, formatJavaLabel, useJavaArchShown } from "../../shell/javaDisplayPreference";
import {
  buildVisibleJavaList,
  loadJavaListPrefs,
  normalizeJavaKey,
  saveJavaListPrefs,
  type JavaListPrefs,
} from "../../shell/javaListPreference";
import { usePresence } from "../../shell/usePresence";
import { useI18n } from "../../i18n";
import type { JavaInfo } from "@mcugl/plugin-sdk/generated";

interface JavaListPickerProps {
  /** 当前选中的 Java 路径；空串表示由启动核心自动选择。 */
  value: string;
  scannedItems: JavaInfo[];
  scanning: boolean;
  /** 是否隐藏顶部的「自动选择合适的 Java」选项（用于实例设置中“使用指定的 Java”模式）。 */
  hideAutoOption?: boolean;
  /** 未选择具体 Java 时的占位文案。 */
  placeholder?: string;
  onSelect: (path: string) => void;
  onRescan: () => void;
  onMessage: (message: string) => void;
}

/** PCL 风格的紧凑 Java 列表选择器：下拉展示全部 Java，每行右侧提供上移、下移、移除、打开文件夹 4 个图标按钮。 */
export default function JavaListPicker({
  value,
  scannedItems,
  scanning,
  hideAutoOption = false,
  placeholder,
  onSelect,
  onRescan,
  onMessage,
}: JavaListPickerProps) {
  const { t } = useI18n();
  const showJavaArch = useJavaArchShown();
  const [open, setOpen] = useState(false);
  const [activeKey, setActiveKey] = useState<string | null>(null);
  const [prefs, setPrefs] = useState<JavaListPrefs>(() => loadJavaListPrefs());
  const wrapRef = useRef<HTMLDivElement>(null);
  const pop = usePresence(open, 140);

  const visibleItems = useMemo(() => buildVisibleJavaList(scannedItems, prefs), [scannedItems, prefs]);
  const selectedKey = value.trim() ? normalizeJavaKey(value) : "";
  const selectedItem = visibleItems.find((item) => normalizeJavaKey(item.path) === selectedKey);

  useEffect(() => {
    if (!open) return;
    const onDown = (event: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const updatePrefs = (updater: (prev: JavaListPrefs) => JavaListPrefs) => {
    setPrefs((prev) => {
      const next = updater(prev);
      saveJavaListPrefs(next);
      return next;
    });
  };

  const moveItem = (index: number, delta: -1 | 1) => {
    const target = index + delta;
    if (target < 0 || target >= visibleItems.length) return;
    const keys = visibleItems.map((item) => normalizeJavaKey(item.path));
    const [moved] = keys.splice(index, 1);
    keys.splice(target, 0, moved);
    updatePrefs((prev) => ({ ...prev, order: keys }));
  };

  const removeItem = (item: JavaInfo) => {
    const key = normalizeJavaKey(item.path);
    updatePrefs((prev) => ({
      order: prev.order.filter((k) => k !== key),
      customPaths: prev.customPaths.filter((p) => normalizeJavaKey(p) !== key),
      hiddenKeys: prev.hiddenKeys.includes(key) ? prev.hiddenKeys : [...prev.hiddenKeys, key],
    }));
    if (key === selectedKey) {
      onSelect("");
    }
    onMessage(t("settings.javaPicker.removedHint"));
  };

  const openFolder = async (path: string) => {
    const msg = await openPathInExplorer(path);
    onMessage(msg);
  };

  const importJava = async () => {
    try {
      const picked = await pickFile({ title: t("settings.javaPicker.importTitle") });
      if (!picked) return;
      const cleaned = cleanJavaPath(picked);
      const key = normalizeJavaKey(cleaned);
      updatePrefs((prev) => ({
        order: [key, ...prev.order.filter((k) => k !== key)],
        customPaths: prev.customPaths.some((p) => normalizeJavaKey(p) === key)
          ? prev.customPaths
          : [cleaned, ...prev.customPaths],
        hiddenKeys: prev.hiddenKeys.filter((k) => k !== key),
      }));
      onSelect(cleaned);
      setOpen(false);
    } catch (error) {
      onMessage(error instanceof Error ? error.message : t("settings.javaPicker.importFailed"));
    }
  };

  const handleRescan = () => {
    updatePrefs((prev) => ({ ...prev, hiddenKeys: [] }));
    onRescan();
  };

  const triggerLabel = scanning
    ? t("settings.javaPicker.scanning")
    : selectedItem
      ? formatJavaLabel(selectedItem, showJavaArch)
      : value.trim()
        ? cleanJavaPath(value)
        : placeholder
          ? placeholder
          : visibleItems.length > 0
            ? t("settings.javaPicker.countSummary", { count: visibleItems.length })
            : t("settings.javaPicker.noneFound");

  return (
    <div className="java-picker-bar" ref={wrapRef}>
      <div className="java-picker-drop-wrap">
        <button
          type="button"
          className={`app-select-trigger java-picker-trigger${open ? " is-open" : ""}`}
          aria-expanded={open}
          aria-haspopup="listbox"
          onClick={() =>
            setOpen((cur) => {
              const next = !cur;
              if (next) setActiveKey(selectedKey);
              return next;
            })
          }
        >
          <span className="app-select-label">{triggerLabel}</span>
          <svg
            className="app-select-caret"
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.75"
            strokeLinecap="round"
            strokeLinejoin="round"
            aria-hidden="true"
          >
            <path d="M5 6.2 8 3.2 11 6.2" />
            <path d="M5 9.8 8 12.8 11 9.8" />
          </svg>
        </button>

        {pop.mounted ? (
          <div
            role="listbox"
            aria-label={t("settings.javaPicker.listAria")}
            className={`java-picker-pop${pop.closing ? " is-closing" : ""}`}
            onMouseLeave={() => setActiveKey(null)}
          >
            {!hideAutoOption ? (
              <button
                type="button"
                role="option"
                aria-selected={selectedKey.length === 0}
                className={`java-picker-auto${selectedKey.length === 0 ? " is-selected" : ""}${activeKey === "" ? " is-active" : ""}`}
                onMouseEnter={() => setActiveKey("")}
                onClick={() => {
                  onSelect("");
                  setOpen(false);
                }}
              >
                <span>{t("settings.javaPicker.autoOption")}</span>
                {selectedKey.length === 0 ? <SvgIcon src={checkIcon} className="java-picker-check" /> : null}
              </button>
            ) : null}

            <div className="java-picker-list">
              {visibleItems.length === 0 ? (
                <div className="java-picker-empty">
                  {scanning ? t("settings.javaPicker.searching") : t("settings.javaPicker.emptyHint")}
                </div>
              ) : (
                visibleItems.map((item, index) => {
                  const key = normalizeJavaKey(item.path);
                  const selected = key === selectedKey;
                  const label = item.major > 0 ? formatJavaLabel(item, showJavaArch) : t("settings.javaPicker.customJava");
                  return (
                    <div
                      key={item.path}
                      role="option"
                      aria-selected={selected}
                      className={`java-picker-row${selected ? " is-selected" : ""}${activeKey === key ? " is-active" : ""}`}
                      onMouseEnter={() => setActiveKey(key)}
                      onClick={() => {
                        onSelect(item.path);
                        setOpen(false);
                      }}
                    >
                      <div className="java-picker-row-copy">
                        <span className="java-picker-row-title">{label}</span>
                        <span className="java-picker-row-path">{item.path}</span>
                      </div>

                      <div className="java-picker-row-actions" onClick={(e) => e.stopPropagation()}>
                        <button
                          type="button"
                          className="java-row-act"
                          aria-label={t("settings.javaPicker.moveUp")}
                          data-tip={t("settings.javaPicker.moveUp")}
                          disabled={index === 0}
                          onClick={() => moveItem(index, -1)}
                        >
                          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                            <path d="M8 12.5V3.5M4.2 7.2 8 3.4l3.8 3.8" />
                          </svg>
                        </button>
                        <button
                          type="button"
                          className="java-row-act"
                          aria-label={t("settings.javaPicker.moveDown")}
                          data-tip={t("settings.javaPicker.moveDown")}
                          disabled={index === visibleItems.length - 1}
                          onClick={() => moveItem(index, 1)}
                        >
                          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                            <path d="M8 3.5v9M4.2 8.8 8 12.6l3.8-3.8" />
                          </svg>
                        </button>
                        <button
                          type="button"
                          className="java-row-act is-danger"
                          aria-label={t("settings.javaPicker.removeAria")}
                          data-tip={t("settings.javaPicker.removeTip")}
                          onClick={() => removeItem(item)}
                        >
                          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden="true">
                            <circle cx="8" cy="8" r="5.6" />
                            <path d="M5.4 8h5.2" />
                          </svg>
                        </button>
                        <button
                          type="button"
                          className="java-row-act"
                          aria-label={t("settings.javaPicker.openFolderAria")}
                          data-tip={t("settings.javaPicker.openFolderTip")}
                          onClick={() => void openFolder(item.path)}
                        >
                          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.45" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                            <path d="M2.2 4.6c0-.7.6-1.3 1.3-1.3h2.6l1.3 1.4h5.1c.7 0 1.3.6 1.3 1.3v5.4c0 .7-.6 1.3-1.3 1.3H3.5c-.7 0-1.3-.6-1.3-1.3V4.6Z" />
                          </svg>
                        </button>
                      </div>
                    </div>
                  );
                })
              )}
            </div>

            <button
              type="button"
              className="java-picker-import"
              onClick={() => void importJava()}
            >
              {t("settings.javaPicker.importBtn")}
            </button>
          </div>
        ) : null}
      </div>

      <button
        type="button"
        className={`java-picker-refresh${scanning ? " is-spinning" : ""}`}
        aria-label={t("settings.javaPicker.rescanAria")}
        data-tip={t("settings.javaPicker.rescanAria")}
        disabled={scanning}
        onClick={handleRescan}
      >
        <SvgIcon src={refreshIcon} />
      </button>
    </div>
  );
}
