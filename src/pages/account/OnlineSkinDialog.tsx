import { useEffect, useRef, useState } from "react";
import { resetMicrosoftSkin, uploadMicrosoftSkin } from "../../api/commands/accounts";
import Modal from "../../components/Modal";
import { detectArmModel, ModrinthSkinRenderer, type PlayerVariant } from "../../components/modrinthSkinRenderer";
import { useI18n } from "../../i18n";
import { useToast } from "../../shell/toast";
import type { AccountInfo } from "../../types/launcher";

interface Selection {
  dataUrl: string;
  variant: PlayerVariant;
  legacy: boolean;
}

async function readSkin(file: File): Promise<Selection> {
  if (file.size > 1024 * 1024) throw new Error();
  const header = new DataView(await file.slice(0, 24).arrayBuffer());
  const height = header.getUint32(20);
  if (header.getUint32(0) !== 0x89504e47 || header.getUint32(4) !== 0x0d0a1a0a ||
      header.getUint32(16) !== 64 || (height !== 32 && height !== 64)) throw new Error();
  const dataUrl = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reject;
    reader.readAsDataURL(file.slice(0, file.size, "image/png"));
  });
  const image = new Image();
  image.src = dataUrl;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 64;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error();
  ctx.drawImage(image, 0, 0);
  return { dataUrl, legacy: height === 32, variant: height === 32 ? "classic" : detectArmModel(ctx, 64) };
}

function Preview({ src, variant, label }: { src: string; variant?: PlayerVariant; label: string }) {
  const { t } = useI18n();
  const canvas = useRef<HTMLCanvasElement>(null);
  const renderer = useRef<ModrinthSkinRenderer | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    try {
      renderer.current = new ModrinthSkinRenderer(canvas.current!);
    } catch {
      setFailed(true);
    }
    return () => {
      renderer.current?.dispose();
      renderer.current = null;
    };
  }, []);
  useEffect(() => {
    let alive = true;
    void renderer.current?.setSkin(src, variant).catch(() => { if (alive) setFailed(true); });
    return () => { alive = false; };
  }, [src, variant]);
  return (
    <figure>
      {failed ? <img src={src} alt={label} /> : (
        <canvas ref={canvas} title={t("account.rotateSkin")}
          onPointerDown={(event) => event.currentTarget.setPointerCapture(event.pointerId)}
          onPointerMove={(event) => {
            if (event.currentTarget.hasPointerCapture(event.pointerId)) renderer.current?.rotateBy(event.movementX);
          }} />
      )}
      <figcaption>{label}</figcaption>
    </figure>
  );
}

interface Props {
  account: AccountInfo;
  current: string;
  defaultSkin: string;
  onClose: () => void;
  onChanged: (selection: Selection | null) => Promise<void>;
}

export default function OnlineSkinDialog({ account, current, defaultSkin, onClose, onChanged }: Props) {
  const { t } = useI18n();
  const { notify } = useToast();
  const picker = useRef<HTMLInputElement>(null);
  const [selection, setSelection] = useState<Selection | null>(null);
  const [reset, setReset] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function choose(file: File) {
    setBusy(true);
    setReset(false);
    setError("");
    setSelection(null);
    try {
      setSelection(await readSkin(file));
    } catch {
      setError(t("account.skinFormat"));
    } finally {
      setBusy(false);
    }
  }

  async function apply() {
    if (busy || (!selection && !reset)) return;
    setBusy(true);
    setError("");
    try {
      const persisted = selection
        ? await uploadMicrosoftSkin({ accountId: account.id, dataUrl: selection.dataUrl, variant: selection.variant })
        : await resetMicrosoftSkin(account.id);
      const synced = await onChanged(selection).then(() => true, () => false);
      notify(t(persisted && synced ? "account.skinChanged" : "account.skinSyncFailed"));
      onClose();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
      setBusy(false);
    }
  }

  return (
    <Modal title={t("account.onlineSkin")} width={500} onClose={onClose} dismissOnEscape={!busy}
      footer={(close) => <>
        <button className="btn ghost" disabled={busy} onClick={() => close()}>{t("common.cancel")}</button>
        <button className="btn primary" disabled={busy || (!selection && !reset)} onClick={() => void apply()}>
          {t(busy ? "account.savingSkin" : reset ? "skinPreview.resetDefault" : "account.uploadSkin")}
        </button>
      </>}>
      <div className="online-skin">
        <div>{t("account.skinScope", { name: account.player })}</div>
        <div className="online-skin-preview">
          <Preview src={current} label={t("account.currentSkin")} />
          {selection && <Preview src={selection.dataUrl} variant={selection.variant} label={t("account.newSkin")} />}
          {reset && <Preview src={defaultSkin} label={t("account.defaultSkin")} />}
        </div>
        <input ref={picker} hidden type="file" accept="image/png,.png" onChange={(event) => {
          const file = event.target.files?.[0];
          event.target.value = "";
          if (file) void choose(file);
        }} />
        <div className="online-skin-options">
          <button className="btn ghost" disabled={busy} onClick={() => picker.current?.click()}>{t("skinPreview.chooseLocalSkin")}</button>
          <button className="btn ghost" disabled={busy || reset} onClick={() => {
            setReset(true);
            setSelection(null);
            setError("");
          }}>{t("skinPreview.resetDefault")}</button>
        </div>
        {selection && <div className="online-skin-options">
          {(["classic", "slim"] as const).map((variant) => (
            <label key={variant}>
              <input type="radio" name="skin-model" checked={selection.variant === variant}
                disabled={busy || (selection.legacy && variant === "slim")}
                onChange={() => setSelection({ ...selection, variant })} />
              {t(variant === "classic" ? "account.classic" : "account.slim")}
            </label>
          ))}
        </div>}
        {error ? <div role="alert" className="status">{error}</div> : <small className="muted">{t("account.skinFormat")}</small>}
      </div>
    </Modal>
  );
}
