import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { pickFile } from "../../api/commands/pathPicker";
import {
  detectJavaRuntime,
  getCachedJava,
  getJavaVersions,
  installJavaRuntime,
  scanJava as scanJavaCommand,
  setJavaVersion,
} from "../../api/commands/settings";
import checkIcon from "../../assets/icons/ui/check.svg";
import chevronDownIcon from "../../assets/icons/ui/chevron-down.svg";
import closeIcon from "../../assets/icons/ui/close.svg";
import downloadIcon from "../../assets/icons/ui/download.svg";
import editIcon from "../../assets/icons/ui/edit.svg";
import plusIcon from "../../assets/icons/ui/plus.svg";
import Modal from "../../components/Modal";
import SvgIcon from "../../components/SvgIcon";
import { useI18n } from "../../i18n";
import {
  cleanJavaPath,
  formatJavaLabel,
  useJavaArchShown,
} from "../../shell/javaDisplayPreference";
import { normalizeJavaKey } from "../../shell/javaListPreference";
import { useToast } from "../../shell/toast";
import type { JavaInfo } from "../../types/launcher";
import "./JavaSettings.css";

interface JavaSettingsProps {
  active: boolean;
}

const JAVA_MAJORS = [25, 21, 17, 8] as const;

type SlotValidation =
  | { kind: "empty" }
  | { kind: "checking" }
  | { kind: "valid"; info: JavaInfo }
  | { kind: "mismatch"; info: JavaInfo }
  | { kind: "invalid"; error: string };

/** Java 管理：参照 Modrinth 风格，按 Java 25 / 21 / 17 / 8 主版本分别管理；点击「检测」弹窗选择路径，下拉提供安装/浏览/编辑路径。 */
export default function JavaSettings({ active }: JavaSettingsProps) {
  const { t } = useI18n();
  const { notify } = useToast();
  const showJavaArch = useJavaArchShown();

  const [scannedItems, setScannedItems] = useState<JavaInfo[]>(() => getCachedJava() ?? []);
  const [drafts, setDrafts] = useState<Record<number, string>>({});
  const [savedSnapshot, setSavedSnapshot] = useState<Record<number, string>>({});
  const [validations, setValidations] = useState<Record<number, SlotValidation>>({});
  const [installingMajor, setInstallingMajor] = useState<number | null>(null);
  const [scanning, setScanning] = useState(false);
  const [openMenuMajor, setOpenMenuMajor] = useState<number | null>(null);
  const [editingMajor, setEditingMajor] = useState<number | null>(null);
  const [detectModalMajor, setDetectModalMajor] = useState<number | null>(null);
  const hydratedRef = useRef(false);
  const menuWrapRefs = useRef<Record<number, HTMLDivElement | null>>({});
  const inputRefs = useRef<Record<number, HTMLInputElement | null>>({});

  // 点击外部或按 Esc 关闭更多选项下拉菜单
  useEffect(() => {
    if (openMenuMajor === null) return;
    const onDown = (event: MouseEvent) => {
      const wrap = menuWrapRefs.current[openMenuMajor];
      if (wrap && !wrap.contains(event.target as Node)) {
        setOpenMenuMajor(null);
      }
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpenMenuMajor(null);
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [openMenuMajor]);

  const candidatesByMajor = useMemo(() => {
    const map: Record<number, JavaInfo[]> = { 25: [], 21: [], 17: [], 8: [] };
    for (const item of scannedItems) {
      if (item.major in map) {
        map[item.major].push({ ...item, path: cleanJavaPath(item.path) });
      }
    }
    return map;
  }, [scannedItems]);

  const syncFromSources = useCallback(
    async (forceScan: boolean) => {
      setScanning(true);
      try {
        const [saved, scanned] = await Promise.all([
          getJavaVersions().catch(() => ({}) as Record<string, string>),
          scanJavaCommand(forceScan),
        ]);
        setScannedItems(scanned);

        const nextDrafts: Record<number, string> = {};
        const nextValidations: Record<number, SlotValidation> = {};
        const scannedByKey = new Map<string, JavaInfo>();
        for (const item of scanned) {
          const cleaned = cleanJavaPath(item.path);
          scannedByKey.set(normalizeJavaKey(cleaned), { ...item, path: cleaned });
        }

        const toVerify: Array<{ major: number; path: string }> = [];

        for (const major of JAVA_MAJORS) {
          const explicit = cleanJavaPath(saved[String(major)] ?? "");
          const autoMatch = scanned.find((item) => item.major === major);
          const effectivePath = explicit || (autoMatch ? cleanJavaPath(autoMatch.path) : "");
          nextDrafts[major] = effectivePath;

          if (!effectivePath) {
            nextValidations[major] = { kind: "empty" };
            continue;
          }
          const matched = scannedByKey.get(normalizeJavaKey(effectivePath));
          if (matched) {
            nextValidations[major] =
              matched.major === major
                ? { kind: "valid", info: matched }
                : { kind: "mismatch", info: matched };
          } else {
            nextValidations[major] = { kind: "checking" };
            toVerify.push({ major, path: effectivePath });
          }
        }

        setDrafts(nextDrafts);
        setSavedSnapshot(nextDrafts);
        setValidations(nextValidations);

        if (toVerify.length > 0) {
          const results = await Promise.all(
            toVerify.map(async ({ major, path }) => [major, await detectJavaRuntime(path)] as const),
          );
          setValidations((prev) => {
            const updated = { ...prev };
            for (const [major, info] of results) {
              if (info.error || info.major <= 0) {
                updated[major] = { kind: "invalid", error: info.error || t("settings.java.invalidFallback") };
              } else if (info.major !== major) {
                updated[major] = { kind: "mismatch", info };
              } else {
                updated[major] = { kind: "valid", info };
              }
            }
            return updated;
          });
        }
      } catch (error) {
        notify(error instanceof Error ? error.message : t("settings.launch.javaScanFailed"));
      } finally {
        setScanning(false);
      }
    },
    [notify, t],
  );

  useEffect(() => {
    if (!active || hydratedRef.current) return;
    hydratedRef.current = true;
    void syncFromSources(false);
  }, [active, syncFromSources]);

  if (!active) return null;

  const verifyPath = async (major: number, path: string, announce = false) => {
    const cleaned = cleanJavaPath(path);
    if (!cleaned) {
      setValidations((prev) => ({ ...prev, [major]: { kind: "empty" } }));
      return;
    }
    setValidations((prev) => ({ ...prev, [major]: { kind: "checking" } }));
    try {
      const info = await detectJavaRuntime(cleaned);
      if (info.error || info.major <= 0) {
        setValidations((prev) => ({
          ...prev,
          [major]: { kind: "invalid", error: info.error || t("settings.java.invalidFallback") },
        }));
        if (announce) notify(info.error || t("settings.java.invalidFallback"));
      } else if (info.major !== major) {
        setValidations((prev) => ({ ...prev, [major]: { kind: "mismatch", info } }));
        if (announce) {
          notify(t("settings.java.mismatchNotify", { expected: major, actual: info.major }));
        }
      } else {
        setValidations((prev) => ({ ...prev, [major]: { kind: "valid", info } }));
        if (announce) notify(t("settings.java.validNotify", { major }));
      }
    } catch (error) {
      const msg = error instanceof Error ? error.message : t("settings.java.invalidFallback");
      setValidations((prev) => ({ ...prev, [major]: { kind: "invalid", error: msg } }));
      if (announce) notify(msg);
    }
  };

  const commitSlotPath = async (major: number, rawPath: string, announce = false) => {
    const cleaned = cleanJavaPath(rawPath);
    setDrafts((prev) => ({ ...prev, [major]: cleaned }));
    setSavedSnapshot((prev) => ({ ...prev, [major]: cleaned }));

    try {
      await setJavaVersion(major, cleaned);
    } catch (error) {
      notify(error instanceof Error ? error.message : t("settings.launch.saveFailed"));
      return;
    }

    if (!cleaned) {
      setValidations((prev) => ({ ...prev, [major]: { kind: "empty" } }));
      if (announce) notify(t("settings.java.clearedNotify", { major }));
      return;
    }

    await verifyPath(major, cleaned, announce);
  };

  const handleBrowse = async (major: number) => {
    try {
      const picked = await pickFile({ title: t("settings.java.pickTitle", { major }) });
      if (!picked) return;
      await commitSlotPath(major, picked, true);
    } catch (error) {
      notify(error instanceof Error ? error.message : t("settings.javaPicker.importFailed"));
    }
  };

  const handleStartEdit = (major: number) => {
    setEditingMajor(major);
    window.requestAnimationFrame(() => {
      const input = inputRefs.current[major];
      if (input) {
        input.focus();
        input.select();
      }
    });
  };

  const handleOpenDetectModal = (major: number) => {
    setOpenMenuMajor(null);
    setDetectModalMajor(major);
    setScanning(true);
    void scanJavaCommand(true)
      .then((found) => {
        setScannedItems(found);
      })
      .catch((error) => {
        notify(error instanceof Error ? error.message : t("settings.launch.javaScanFailed"));
      })
      .finally(() => {
        setScanning(false);
      });
  };

  const handleInstall = async (major: number) => {
    if (installingMajor !== null) return;
    setInstallingMajor(major);
    notify(t("settings.java.installingNotify", { major }));
    try {
      const installed = await installJavaRuntime(major);
      const cleaned = cleanJavaPath(installed.path);
      setDrafts((prev) => ({ ...prev, [major]: cleaned }));
      setSavedSnapshot((prev) => ({ ...prev, [major]: cleaned }));
      setValidations((prev) => ({
        ...prev,
        [major]: { kind: "valid", info: { ...installed, path: cleaned } },
      }));
      const refreshed = await scanJavaCommand(false).catch(() => null);
      if (refreshed) setScannedItems(refreshed);
      notify(t("settings.java.installedNotify", { major }));
    } catch (error) {
      notify(error instanceof Error ? error.message : t("settings.java.installFailed", { major }));
    } finally {
      setInstallingMajor(null);
    }
  };

  const modalCandidates = detectModalMajor !== null ? (candidatesByMajor[detectModalMajor] ?? []) : [];
  const modalSelectedKey =
    detectModalMajor !== null ? normalizeJavaKey(drafts[detectModalMajor] ?? "") : "";

  return (
    <div className="settings-cards java-page">
      <h2 className="h2 settings-section-title">{t("settings.java.title")}</h2>

      <div className="java-slots">
        {JAVA_MAJORS.map((major) => {
          const draft = drafts[major] ?? "";
          const status: SlotValidation = validations[major] ?? { kind: "empty" };
          const hasValid = status.kind === "valid";
          const isInstalling = installingMajor === major;
          const isMenuOpen = openMenuMajor === major;
          const isEditing = editingMajor === major;

          return (
            <section className="java-slot" key={major}>
              <h3 className="java-slot-title">{t("settings.java.locationTitle", { major })}</h3>

              <div className="card java-slot-card">
                <div className={`java-slot-input-wrap${isEditing ? " is-editing" : ""}`}>
                  <input
                    ref={(node) => {
                      inputRefs.current[major] = node;
                    }}
                    type="text"
                    className="java-slot-input"
                    value={draft}
                    readOnly={!isEditing}
                    placeholder={t("settings.java.placeholder")}
                    aria-label={t("settings.java.locationTitle", { major })}
                    onChange={(event) => {
                      if (!isEditing) return;
                      const next = event.target.value;
                      setDrafts((prev) => ({ ...prev, [major]: next }));
                    }}
                    onBlur={() => {
                      if (!isEditing) return;
                      setEditingMajor(null);
                      const cleaned = cleanJavaPath(draft);
                      if (cleaned !== (savedSnapshot[major] ?? "")) {
                        void commitSlotPath(major, cleaned, false);
                      }
                    }}
                    onKeyDown={(event) => {
                      if (!isEditing) return;
                      if (event.key === "Enter") {
                        setEditingMajor(null);
                        event.currentTarget.blur();
                        void commitSlotPath(major, draft, true);
                      } else if (event.key === "Escape") {
                        setDrafts((prev) => ({ ...prev, [major]: savedSnapshot[major] ?? "" }));
                        setEditingMajor(null);
                        event.currentTarget.blur();
                      }
                    }}
                  />
                  <button
                    type="button"
                    className="java-slot-test"
                    disabled={!draft.trim() || status.kind === "checking"}
                    aria-label={t("settings.java.testBtn")}
                    data-tip={t("settings.java.testBtn")}
                    onClick={() => void verifyPath(major, draft, true)}
                  >
                    <svg
                      viewBox="0 0 18 18"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="1.5"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      aria-hidden="true"
                    >
                      <path d="M5.2 2.5h5.2l3.4 3.4v8.6a1.5 1.5 0 0 1-1.5 1.5H5.2a1.5 1.5 0 0 1-1.5-1.5V4a1.5 1.5 0 0 1 1.5-1.5Z" />
                      <path d="M10.2 2.6v3.4h3.5" />
                      <path d="M8.5 11.4H12m0 0-1.4-1.4M12 11.4l-1.4 1.4" />
                    </svg>
                  </button>
                </div>

                <div className="java-slot-footer">
                  <div className="java-slot-status">
                    {status.kind === "checking" ? (
                      <span className="java-status-pill is-checking">{t("settings.java.checking")}</span>
                    ) : status.kind === "valid" ? (
                      <span
                        className="java-status-pill is-valid"
                        data-tip={formatJavaLabel(status.info, showJavaArch)}
                      >
                        <svg
                          className="java-status-icon"
                          viewBox="0 0 16 16"
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="1.6"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          aria-hidden="true"
                        >
                          <circle cx="8" cy="8" r="6" />
                          <path d="m5.5 8.1 1.7 1.7 3.4-3.6" />
                        </svg>
                        <span>{t("settings.java.valid")}</span>
                      </span>
                    ) : status.kind === "mismatch" ? (
                      <span
                        className="java-status-pill is-warn"
                        data-tip={formatJavaLabel(status.info, showJavaArch)}
                      >
                        <svg
                          className="java-status-icon"
                          viewBox="0 0 16 16"
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="1.6"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          aria-hidden="true"
                        >
                          <circle cx="8" cy="8" r="6" />
                          <path d="M8 5.2v3.3" />
                          <circle cx="8" cy="11" r="0.6" fill="currentColor" stroke="none" />
                        </svg>
                        <span>{t("settings.java.mismatchShort", { actual: status.info.major })}</span>
                      </span>
                    ) : status.kind === "invalid" ? (
                      <span className="java-status-pill is-error" data-tip={status.error}>
                        <svg
                          className="java-status-icon"
                          viewBox="0 0 16 16"
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="1.6"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          aria-hidden="true"
                        >
                          <circle cx="8" cy="8" r="6" />
                          <path d="m5.8 5.8 4.4 4.4M10.2 5.8l-4.4 4.4" />
                        </svg>
                        <span>{t("settings.java.invalid")}</span>
                      </span>
                    ) : null}
                  </div>

                  <div className="java-slot-actions">
                    {!hasValid ? (
                      <button
                        type="button"
                        className="btn primary java-install-btn"
                        disabled={installingMajor !== null}
                        onClick={() => void handleInstall(major)}
                      >
                        <SvgIcon src={downloadIcon} className="java-install-icon" />
                        <span>
                          {isInstalling
                            ? t("settings.java.installing", { major })
                            : t("settings.java.installBtn", { major })}
                        </span>
                      </button>
                    ) : null}

                    <div
                      className="java-detect-wrap"
                      ref={(node) => {
                        menuWrapRefs.current[major] = node;
                      }}
                    >
                      <div className="java-detect-split">
                        <button
                          type="button"
                          className="java-detect-main"
                          onClick={() => handleOpenDetectModal(major)}
                        >
                          <svg
                            className="java-detect-icon"
                            viewBox="0 0 16 16"
                            fill="none"
                            stroke="currentColor"
                            strokeWidth="1.6"
                            strokeLinecap="round"
                            strokeLinejoin="round"
                            aria-hidden="true"
                          >
                            <circle cx="7.2" cy="7.2" r="4.6" />
                            <path d="m10.7 10.7 3 3" />
                          </svg>
                          <span>{t("settings.java.detectBtn")}</span>
                        </button>
                        <button
                          type="button"
                          className={`java-detect-caret${isMenuOpen ? " is-open" : ""}`}
                          aria-label={t("settings.java.moreOptionsTip")}
                          data-tip={t("settings.java.moreOptionsTip")}
                          aria-expanded={isMenuOpen}
                          onClick={() => setOpenMenuMajor((cur) => (cur === major ? null : major))}
                        >
                          <SvgIcon src={chevronDownIcon} className="java-detect-caret-icon" />
                        </button>
                      </div>

                      {isMenuOpen ? (
                        <div
                          className={`java-slot-menu${major === JAVA_MAJORS[JAVA_MAJORS.length - 1] ? " is-up" : ""}`}
                          role="menu"
                        >
                          <button
                            type="button"
                            role="menuitem"
                            className="java-slot-menu-action"
                            disabled={installingMajor !== null}
                            onClick={() => {
                              setOpenMenuMajor(null);
                              void handleInstall(major);
                            }}
                          >
                            <SvgIcon src={downloadIcon} className="java-slot-menu-icon" />
                            <span>{t("settings.java.installBtn", { major })}</span>
                          </button>

                          <button
                            type="button"
                            role="menuitem"
                            className="java-slot-menu-action"
                            onClick={() => {
                              setOpenMenuMajor(null);
                              void handleBrowse(major);
                            }}
                          >
                            <svg
                              className="java-slot-menu-icon"
                              viewBox="0 0 16 16"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="1.5"
                              strokeLinecap="round"
                              strokeLinejoin="round"
                              aria-hidden="true"
                            >
                              <path d="M2 4.5c0-.7.55-1.25 1.25-1.25h2.7l1.2 1.35h5.6c.7 0 1.25.55 1.25 1.25v2.1" />
                              <path d="M2 4.5v6.8c0 .7.55 1.25 1.25 1.25H7.6" />
                              <circle cx="11.2" cy="11.2" r="2.2" />
                              <path d="m12.8 12.8 1.5 1.5" />
                            </svg>
                            <span>{t("settings.java.browseAction")}</span>
                          </button>

                          <button
                            type="button"
                            role="menuitem"
                            className="java-slot-menu-action"
                            onClick={() => {
                              setOpenMenuMajor(null);
                              handleStartEdit(major);
                            }}
                          >
                            <SvgIcon src={editIcon} className="java-slot-menu-icon" />
                            <span>{t("settings.java.editPathAction")}</span>
                          </button>
                        </div>
                      ) : null}
                    </div>
                  </div>
                </div>
              </div>
            </section>
          );
        })}
      </div>

      {detectModalMajor !== null ? (
        <Modal
          width={760}
          dismissOnOverlay
          onClose={() => setDetectModalMajor(null)}
          footer={(close) => (
            <button type="button" className="btn ghost java-modal-cancel" onClick={() => close()}>
              <SvgIcon src={closeIcon} className="java-modal-cancel-icon" />
              <span>{t("common.cancel")}</span>
            </button>
          )}
        >
          {(close) => (
            <div className="java-modal">
              <div className="java-modal-header">
                <h2 className="java-modal-title">{t("settings.java.selectModalTitle")}</h2>
                <button
                  type="button"
                  className="java-modal-close"
                  aria-label={t("common.close")}
                  onClick={() => close()}
                >
                  <SvgIcon src={closeIcon} className="java-modal-close-icon" />
                </button>
              </div>

              <div className="java-modal-table">
                <div className="java-modal-row is-head">
                  <span className="java-modal-col-ver">{t("settings.java.colVersion")}</span>
                  <span className="java-modal-col-path">{t("settings.java.colPath")}</span>
                  <span className="java-modal-col-act">{t("settings.java.colAction")}</span>
                </div>

                {scanning && modalCandidates.length === 0 ? (
                  <div className="java-modal-empty">{t("settings.javaPicker.scanning")}</div>
                ) : modalCandidates.length === 0 ? (
                  <div className="java-modal-empty">
                    {t("settings.java.noDetectedMajor", { major: detectModalMajor })}
                  </div>
                ) : (
                  modalCandidates.map((item) => {
                    const selected = normalizeJavaKey(item.path) === modalSelectedKey;
                    return (
                      <div className="java-modal-row" key={item.path}>
                        <span
                          className="java-modal-col-ver"
                          data-tip={formatJavaLabel(item, showJavaArch)}
                        >
                          {item.major}
                        </span>
                        <span className="java-modal-col-path" title={item.path}>
                          {item.path}
                        </span>
                        <span className="java-modal-col-act">
                          {selected ? (
                            <button
                              type="button"
                              className="btn ghost java-modal-pick is-selected"
                              disabled
                            >
                              <SvgIcon src={checkIcon} className="java-modal-pick-icon" />
                              <span>{t("settings.java.selectedBtn")}</span>
                            </button>
                          ) : (
                            <button
                              type="button"
                              className="btn ghost java-modal-pick"
                              onClick={() => {
                                const targetMajor = detectModalMajor;
                                close(() => {
                                  void commitSlotPath(targetMajor, item.path, true);
                                });
                              }}
                            >
                              <SvgIcon src={plusIcon} className="java-modal-pick-icon" />
                              <span>{t("settings.java.selectBtn")}</span>
                            </button>
                          )}
                        </span>
                      </div>
                    );
                  })
                )}
              </div>
            </div>
          )}
        </Modal>
      ) : null}
    </div>
  );
}
