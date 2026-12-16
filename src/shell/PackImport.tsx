import { useCallback, useEffect, useRef, useState } from "react";
import { confirmPack, previewPack } from "../api/commands/content";
import { pickFile, pickFolder } from "../api/commands/pathPicker";
import { listenForFileDrops, mainWindowAcceptsPackDrops } from "../api/window";
import { AppInput } from "../components/AppInput";
import Modal from "../components/Modal";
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
        setMessage(paths.length ? "请一次拖入一个整合包文件或一个文件夹。" : "无法读取拖入的文件路径，请选择要导入的文件。");
      }
    });
    void listener.catch(() => {
      if (active) notify("无法监听文件拖放，仍可通过「选择文件」导入整合包。");
    });
    return () => {
      active = false;
      void listener.then((unlisten) => unlisten(), () => {});
    };
  }, [notify, onOpenChange, readPreview, run, standalone]);

  const close = () => {
    setPreview(null);
    setMessage("");
    onOpenChange(false);
  };

  const chooseArchive = () => run(async () => {
    const path = await pickFile({ title: "选择要导入的 Modrinth 整合包" });
    if (path) await readPreview(path);
  });

  const chooseDirectory = () => run(async () => {
    const path = await pickFolder({ title: "选择整合包安装位置", defaultDirectory: directory });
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
      <p className="muted">拖入 Modrinth 整合包或装有单个整合包的文件夹。</p>
      <div className="pack-import-actions">
        <button className="btn ghost" disabled={busy} onClick={() => void chooseArchive()}>选择文件</button>
      </div>
      {preview ? (
        <>
          <p>{preview.name} · Minecraft {preview.game} · {preview.loader}</p>
          <label className="pack-import-field">
            <span>实例名称</span>
            <AppInput value={name} disabled={busy} onChange={(event) => setName(event.target.value)} />
          </label>
          <div className="pack-import-field">
            <span>安装位置</span>
            <p className="muted" style={{ overflowWrap: "anywhere" }}>{directory}</p>
            <button className="btn ghost" disabled={busy} onClick={() => void chooseDirectory()}>选择安装目录</button>
          </div>
          <div className="pack-import-actions">
            <button className="btn primary" disabled={busy || !name.trim() || !directory} onClick={() => void install()}>
              安装整合包
            </button>
          </div>
        </>
      ) : null}
      {busy ? <p className="muted" role="status">正在处理整合包…</p> : null}
      {message ? <p className="status" role="alert">{message}</p> : null}
    </section>
  );

  if (standalone) {
    return <main className="pack-import-window"><h2>导入整合包</h2>{content}</main>;
  }
  return open ? (
    <Modal
      title="导入整合包"
      onClose={close}
      dismissOnEscape={!busy}
      footer={(dismiss) => <button className="btn ghost" disabled={busy} onClick={() => dismiss()}>关闭</button>}
    >
      {content}
    </Modal>
  ) : null;
}

export function PackImportWindow() {
  const [open, setOpen] = useState(true);
  return <PackImport open={open} onOpenChange={setOpen} standalone />;
}
