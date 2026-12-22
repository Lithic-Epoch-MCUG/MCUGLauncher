import { useCallback, useEffect, useRef, useState } from "react";
import { confirmPack, previewPack } from "../api/commands/content";
import { pickFile, pickFolder } from "../api/commands/pathPicker";
import { listenForFileDrops, mainWindowAcceptsPackDrops } from "../api/window";
import { AppInput } from "../components/AppInput";
import Modal from "../components/Modal";
import { useI18n } from "../i18n";
import type { PackPreviewInfo } from "../types/launcher";
import { useToast } from "./toast";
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
    const result = await confirmPack(preview.planId, name.trim(), directory.trim());
    close();
    notify(result.message);
    onQueued?.();
  });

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
    return <main className="pack-import-window"><h2>{t("packImport.title")}</h2>{content}</main>;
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
  const [open, setOpen] = useState(true);
  return <PackImport open={open} onOpenChange={setOpen} standalone />;
}
