import { useCallback, useEffect, useRef, useState } from "react";
import { confirmPack, previewPack } from "../api/commands/content";
import { pickFile, pickFolder } from "../api/commands/pathPicker";
import { appWindow, listenForFileDrops, mainWindowAcceptsPackDrops } from "../api/window";
import appLogo from "../assets/icons/app-logo.png";
import { AppInput } from "../components/AppInput";
import Modal from "../components/Modal";
import { useI18n } from "../i18n";
import type { PackPreviewInfo } from "../types/launcher";
import { useToast } from "./toast";
import { useWindowChrome, WindowControls, windowDragProps } from "./WindowControls";
import "./PackImport.css";

interface PackImportProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  standalone?: boolean;
  onQueued?: () => void;
}

const errorText = (error: unknown) => error instanceof Error ? error.message : String(error);

export default function PackImport({ open, onOpenChange, standalone, onQueued }: PackImportProps) {
  const { notify } = useToast();
  const { t } = useI18n();
  const [preview, setPreview] = useState<PackPreviewInfo | null>(null);
  const [name, setName] = useState("");
  const [directory, setDirectory] = useState("");
  const [selectedOptional, setSelectedOptional] = useState<string[]>([]);
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const working = useRef(false);

  const run = useCallback(async (operation: () => Promise<void>) => {
    if (working.current) return;
    working.current = true;
    setBusy(true);
    setMessage("");
    try {
      await operation();
    } catch (error) {
      setMessage(errorText(error));
    } finally {
      working.current = false;
      setBusy(false);
    }
  }, []);

  const readPreview = useCallback(async (path: string) => {
    setPreview(null);
    setSelectedOptional([]);
    const result = await previewPack(path);
    setPreview(result);
    setName(result.name);
    setDirectory(result.root);
  }, []);

  useEffect(() => {
    if (!standalone && !mainWindowAcceptsPackDrops()) return;
    let active = true;
    const listener = listenForFileDrops((paths) => {
      if (!active || working.current) return;
      onOpenChange(true);
      if (paths.length === 1) {
        void run(() => readPreview(paths[0]));
      } else {
        setPreview(null);
        setMessage(paths.length ? t("packImport.dropOneOnly") : t("packImport.dropReadFailed"));
      }
    });
    void listener.catch(() => {
      if (active) notify(t("packImport.dropListenFailed"));
    });
    return () => {
      active = false;
      void listener.then((unlisten) => unlisten(), () => {});
    };
  }, [notify, onOpenChange, readPreview, run, standalone, t]);

  const close = () => {
    setPreview(null);
    setSelectedOptional([]);
    setMessage("");
    onOpenChange(false);
  };

  const chooseArchive = () => run(async () => {
    const path = await pickFile({ title: t("packImport.chooseArchiveTitle") });
    if (path) await readPreview(path);
  });

  const chooseDirectory = () => run(async () => {
    const path = await pickFolder({ title: t("packImport.chooseDirTitle"), defaultDirectory: directory });
    if (path) setDirectory(path);
  });

  const install = () => run(async () => {
    if (!preview || !name.trim() || !directory.trim()) return;
    const result = await confirmPack(preview.planId, name.trim(), directory.trim(), selectedOptional);
    close();
    notify(result.message);
    onQueued?.();
  });

  const optionalFiles = preview?.optionalFiles ?? [];
  const toggleOptional = (path: string) => {
    setSelectedOptional((prev) =>
      prev.includes(path) ? prev.filter((item) => item !== path) : [...prev, path],
    );
  };
  const formatBytes = (size: number) =>
    size >= 1024 * 1024 ? `${(size / (1024 * 1024)).toFixed(1)} MiB` : `${Math.max(1, Math.round(size / 1024))} KiB`;

  const content = (
    <section className="pack-import-form">
      <p className="muted">{t("packImport.hint")}</p>
      <div className="pack-import-actions">
        <button className="btn ghost" disabled={busy} onClick={() => void chooseArchive()}>{t("packImport.chooseFile")}</button>
      </div>
      {preview ? (
        <>
          <p>{preview.name} · Minecraft {preview.game} · {preview.loader}</p>
          <label className="pack-import-field">
            <span>{t("packImport.instanceName")}</span>
            <AppInput value={name} disabled={busy} onChange={(event) => setName(event.target.value)} />
          </label>
          <div className="pack-import-field">
            <span>{t("packImport.installLocation")}</span>
            <p className="muted" style={{ overflowWrap: "anywhere" }}>{directory}</p>
            <button className="btn ghost" disabled={busy} onClick={() => void chooseDirectory()}>{t("packImport.chooseDir")}</button>
          </div>
          {optionalFiles.length > 0 ? (
            <div className="pack-import-field">
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
                <span>{t("packImport.optionalFilesTitle", { count: optionalFiles.length })}</span>
                <div style={{ display: "flex", gap: 6 }}>
                  <button
                    type="button"
                    className="btn ghost"
                    disabled={busy}
                    onClick={() => setSelectedOptional(optionalFiles.map((f) => f.path))}
                  >
                    {t("packImport.optionalFilesSelectAll")}
                  </button>
                  <button
                    type="button"
                    className="btn ghost"
                    disabled={busy}
                    onClick={() => setSelectedOptional([])}
                  >
                    {t("packImport.optionalFilesClear")}
                  </button>
                </div>
              </div>
              <div style={{ maxHeight: 160, overflowY: "auto", display: "grid", gap: 6, padding: "4px 0" }}>
                {optionalFiles.map((file) => (
                  <label
                    key={file.path}
                    style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 13, cursor: "pointer" }}
                  >
                    <input
                      type="checkbox"
                      disabled={busy}
                      checked={selectedOptional.includes(file.path)}
                      onChange={() => toggleOptional(file.path)}
                    />
                    <span style={{ flex: 1, overflowWrap: "anywhere" }}>{file.path}</span>
                    <span className="muted" style={{ whiteSpace: "nowrap" }}>{formatBytes(file.fileSize)}</span>
                  </label>
                ))}
              </div>
            </div>
          ) : null}
          <div className="pack-import-actions">
            <button className="btn primary" disabled={busy || !name.trim() || !directory} onClick={() => void install()}>
              {t("packImport.install")}
            </button>
          </div>
        </>
      ) : null}
      {busy ? <p className="muted" role="status">{t("packImport.processing")}</p> : null}
      {message ? <p className="status" role="alert">{message}</p> : null}
    </section>
  );

  if (standalone) {
    return <main className="pack-import-window">{content}</main>;
  }
  return open ? (
    <Modal
      title={t("packImport.title")}
      onClose={close}
      dismissOnEscape={!busy}
      footer={(dismiss) => <button className="btn ghost" disabled={busy} onClick={() => dismiss()}>{t("common.close")}</button>}
    >
      {content}
    </Modal>
  ) : null;
}

export function PackImportWindow() {
  const { t } = useI18n();
  const { style: windowControlsStyle, maximized, focused: windowFocused } = useWindowChrome();
  const [open, setOpen] = useState(true);

  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    if (params.get("corners") === "custom") {
      document.documentElement.dataset.windowCorners = "custom";
    }
  }, []);

  const handleOpenChange = (next: boolean) => {
    setOpen(next);
    if (!next) {
      void appWindow.close();
    }
  };

  return (
    <div className="shell pack-import-shell">
      <header className={`shell-topbar${windowControlsStyle === "mac" ? " is-mac-controls" : ""}`}>
        {windowControlsStyle === "mac" ? (
          <>
            <WindowControls style="mac" maximized={maximized} focused={windowFocused} />
            <span className="pack-import-topbar-title" {...windowDragProps}>
              {t("packImport.title")}
            </span>
          </>
        ) : (
          <div className="pack-import-topbar-brand" {...windowDragProps}>
            <img className="shell-brand-icon" src={appLogo} alt="" aria-hidden="true" draggable={false} />
            <span className="pack-import-topbar-title">{t("packImport.title")}</span>
          </div>
        )}

        <div className="shell-drag-region" {...windowDragProps} />

        <div className="shell-topbar-actions">
          {windowControlsStyle === "mac" ? (
            <div className="shell-brand is-mac-right" {...windowDragProps}>
              <img className="shell-brand-icon" src={appLogo} alt="" aria-hidden="true" draggable={false} />
            </div>
          ) : (
            <WindowControls style="win" maximized={maximized} focused={windowFocused} />
          )}
        </div>
      </header>

      <div className="pack-import-stage">
        <PackImport open={open} onOpenChange={handleOpenChange} standalone />
      </div>
    </div>
  );
}
