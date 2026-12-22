import { useEffect, useMemo, useRef, useState } from "react";
import closeIcon from "../assets/icons/ui/close.svg";
import pauseIcon from "../assets/icons/ui/pause.svg";
import playIcon from "../assets/icons/ui/play.svg";
import rotateIcon from "../assets/icons/ui/rotate.svg";
import rotateOffIcon from "../assets/icons/ui/rotate-off.svg";
import saveIcon from "../assets/icons/ui/save.svg";
import { exportSkin } from "../api/commands/accounts";
import { pickSave } from "../api/commands/pathPicker";
import { useI18n } from "../i18n";
import { useToast } from "../shell/toast";
import { getDefaultSkinUrl, pickDefaultSkinVariant } from "../utils/defaultSkin";
import { isSkinTextureUrl } from "../utils/skinAvatar";
import { ModrinthSkinRenderer } from "./modrinthSkinRenderer";
import Modal from "./Modal";
import SvgIcon from "./SvgIcon";
import "./SkinPreviewModal.css";

interface SkinPreviewModalProps {
  title: string;
  playerName: string;
  skin?: string | null;
  cape?: string | null;
  fallback?: boolean;
  seed: string;
  loading?: boolean;
  /** 离线账号管理模式：提供更换与清除本地皮肤回调 */
  manageable?: boolean;
  onChooseSkin?: () => Promise<void> | void;
  onClearSkin?: () => Promise<void> | void;
  onClose: () => void;
}

function safeSkinFileName(playerName: string): string {
  const cleaned = (playerName || "skin").trim().replace(/[\\/:*?"<>|]/g, "_");
  return `${cleaned || "skin"}.png`;
}

/** 交互式 3D 皮肤查看 / 管理弹窗（加载 Modrinth App GLTF 骨骼模型与着色器）。 */
export default function SkinPreviewModal({
  title,
  playerName,
  skin,
  cape = null,
  fallback = false,
  seed,
  loading = false,
  manageable = false,
  onChooseSkin,
  onClearSkin,
  onClose,
}: SkinPreviewModalProps) {
  const { notify } = useToast();
  const { t } = useI18n();
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const rendererRef = useRef<ModrinthSkinRenderer | null>(null);
  const dragStateRef = useRef<{ dragging: boolean; lastX: number; moved: boolean }>({
    dragging: false,
    lastX: 0,
    moved: false,
  });
  const [autoRotate, setAutoRotate] = useState(false);
  const [paused, setPaused] = useState(false);
  const [showCape, setShowCape] = useState(true);
  const [busy, setBusy] = useState(false);
  const [saving, setSaving] = useState(false);

  const skinSource = useMemo(() => {
    if (!fallback && isSkinTextureUrl(skin)) return skin;
    return getDefaultSkinUrl(pickDefaultSkinVariant(seed));
  }, [skin, fallback, seed]);

  const capeSource = useMemo(
    () => (isSkinTextureUrl(cape) ? cape : null),
    [cape],
  );
  const hasCape = capeSource !== null;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let instance: ModrinthSkinRenderer | null = null;
    try {
      instance = new ModrinthSkinRenderer(canvas);
      rendererRef.current = instance;
    } catch {
      rendererRef.current = null;
    }
    return () => {
      instance?.dispose();
      rendererRef.current = null;
    };
  }, []);

  useEffect(() => {
    const instance = rendererRef.current;
    if (!instance || !skinSource) return;
    void instance.setSkin(skinSource).catch(() => {
      const defaultUrl = getDefaultSkinUrl(pickDefaultSkinVariant(seed));
      if (defaultUrl && defaultUrl !== skinSource) {
        void instance.setSkin(defaultUrl);
      }
    });
  }, [skinSource, seed]);

  useEffect(() => {
    const instance = rendererRef.current;
    if (!instance) return;
    void instance.setCape(capeSource && showCape ? capeSource : null);
  }, [capeSource, showCape]);

  useEffect(() => {
    const instance = rendererRef.current;
    if (!instance) return;
    instance.setAutoRotate(autoRotate);
    instance.setPaused(paused);
  }, [autoRotate, paused]);

  const handlePointerDown = (event: React.PointerEvent<HTMLCanvasElement>) => {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    dragStateRef.current = { dragging: true, lastX: event.clientX, moved: false };
  };

  const handlePointerMove = (event: React.PointerEvent<HTMLCanvasElement>) => {
    const drag = dragStateRef.current;
    if (!drag.dragging) return;
    const deltaX = event.clientX - drag.lastX;
    if (Math.abs(deltaX) > 0) {
      drag.moved = true;
      drag.lastX = event.clientX;
      rendererRef.current?.rotateBy(deltaX);
    }
  };

  const handlePointerUp = (event: React.PointerEvent<HTMLCanvasElement>) => {
    const drag = dragStateRef.current;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    if (drag.dragging && !drag.moved && event.button === 0) {
      rendererRef.current?.playClickInteraction();
    }
    drag.dragging = false;
  };

  const handleWheel = (event: React.WheelEvent<HTMLCanvasElement>) => {
    event.preventDefault();
    rendererRef.current?.zoomBy(event.deltaY);
  };

  const handleDoubleClick = () => {
    rendererRef.current?.resetCamera();
  };

  const runAction = async (fn?: () => Promise<void> | void) => {
    if (!fn || busy) return;
    setBusy(true);
    try {
      await fn();
    } finally {
      setBusy(false);
    }
  };

  const saveSkinToLocal = async () => {
    if (saving || !skinSource) return;
    setSaving(true);
    const fileName = safeSkinFileName(playerName);
    try {
      const targetPath = await pickSave({
        title: t("skinPreview.saveDialogTitle"),
        defaultPath: fileName,
        filters: [{ name: t("skinPreview.pngFilter"), extensions: ["png"] }],
      });
      if (!targetPath) return;
      const message = await exportSkin(targetPath, skinSource);
      notify(message);
    } catch {
      try {
        const link = document.createElement("a");
        link.href = skinSource;
        link.download = fileName;
        document.body.appendChild(link);
        link.click();
        document.body.removeChild(link);
        notify(t("skinPreview.savedLocal"));
      } catch {
        notify(t("skinPreview.saveFailed"));
      }
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal width={508} onClose={onClose} dismissOnOverlay>
      {(close) => (
        <div className="skin-modal">
          <div className="skin-modal-head">
            <h2 className="skin-modal-title">{title}</h2>
            <button
              type="button"
              className="skin-modal-close"
              aria-label={t("common.close")}
              onClick={() => close()}
            >
              <SvgIcon src={closeIcon} />
            </button>
          </div>

          <div className="skin-modal-stage">
            <canvas
              ref={canvasRef}
              className="skin-modal-canvas"
              onPointerDown={handlePointerDown}
              onPointerMove={handlePointerMove}
              onPointerUp={handlePointerUp}
              onPointerCancel={handlePointerUp}
              onWheel={handleWheel}
              onDoubleClick={handleDoubleClick}
            />
            {loading ? <div className="skin-modal-loading">{t("skinPreview.loading")}</div> : null}
          </div>

          <div className="skin-modal-toolbar">
            <div className="skin-modal-controls">
              <button
                type="button"
                className={`skin-modal-icon-btn${autoRotate ? " is-active" : ""}`}
                aria-label={autoRotate ? t("skinPreview.stopRotate") : t("skinPreview.startRotate")}
                aria-pressed={autoRotate}
                data-tip={autoRotate ? t("skinPreview.stopRotate") : t("skinPreview.startRotate")}
                onClick={() => setAutoRotate((prev) => !prev)}
              >
                <SvgIcon src={autoRotate ? rotateIcon : rotateOffIcon} />
              </button>
              <button
                type="button"
                className={`skin-modal-icon-btn${paused ? " is-active" : ""}`}
                aria-label={paused ? t("skinPreview.resume") : t("skinPreview.pause")}
                aria-pressed={paused}
                data-tip={paused ? t("skinPreview.resume") : t("skinPreview.pause")}
                onClick={() => setPaused((prev) => !prev)}
              >
                <SvgIcon src={paused ? playIcon : pauseIcon} />
              </button>
            </div>

            <div className="skin-modal-right">
              <div
                className={`skin-modal-cape${!hasCape ? " is-disabled" : ""}`}
                data-tip={hasCape ? t("skinPreview.capeToggleTip") : t("skinPreview.capeNoneTip")}
              >
                <span className="skin-modal-cape-label">{t("skinPreview.cape")}</span>
                <button
                  type="button"
                  role="switch"
                  aria-label={t("skinPreview.cape")}
                  aria-checked={hasCape && showCape}
                  disabled={!hasCape}
                  className={`switch${hasCape && showCape ? " on" : ""}`}
                  onClick={() => setShowCape((prev) => !prev)}
                >
                  <span className="switch-thumb" />
                </button>
              </div>
              <button
                type="button"
                className="skin-modal-icon-btn"
                aria-label={t("skinPreview.saveLocal")}
                data-tip={t("skinPreview.saveLocal")}
                disabled={saving || loading}
                onClick={() => void saveSkinToLocal()}
              >
                <SvgIcon src={saveIcon} />
              </button>
            </div>
          </div>

          {manageable ? (
            <div className="skin-modal-manage">
              <button
                type="button"
                className="btn primary"
                disabled={busy || loading}
                onClick={() => void runAction(onChooseSkin)}
              >
                {t("skinPreview.chooseLocalSkin")}
              </button>
              <button
                type="button"
                className="btn ghost"
                disabled={busy || loading || fallback}
                onClick={() => void runAction(onClearSkin)}
              >
                {t("skinPreview.resetDefault")}
              </button>
            </div>
          ) : null}
        </div>
      )}
    </Modal>
  );
}
