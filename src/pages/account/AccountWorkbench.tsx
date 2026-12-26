import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import copyIcon from "../../assets/icons/ui/copy.svg";
import refreshIcon from "../../assets/icons/ui/refresh.svg";
import saveIcon from "../../assets/icons/ui/save.svg";
import shirtIcon from "../../assets/icons/ui/shirt.svg";
import trashIcon from "../../assets/icons/ui/trash.svg";
import * as accountsApi from "../../api/commands/accounts";
import { pickSave } from "../../api/commands/pathPicker";
import OnlineSkinDialog from "./OnlineSkinDialog";
import { ModrinthSkinRenderer, type PlayerVariant } from "../../components/modrinthSkinRenderer";
import SkinAvatar from "../../components/SkinAvatar";
import SvgIcon from "../../components/SvgIcon";
import { useI18n } from "../../i18n";
import { useToast } from "../../shell/toast";
import { usePresence } from "../../shell/usePresence";
import type { AccountInfo, AvatarInfo } from "../../types/launcher";
import { getDefaultSkinUrl, pickDefaultSkinVariant } from "../../utils/defaultSkin";
import { resolveAccountUuid } from "../../utils/playerUuid";
import { isSkinTextureUrl } from "../../utils/skinAvatar";

interface AccountWorkbenchProps {
  list: AccountInfo[];
  activeAccountId: string | null;
  accountAvatars: Record<string, AvatarInfo>;
  activeAvatar: AvatarInfo | null;
  refreshingId: string | null;
  modeLabel: (kind: string) => string;
  onSelectAccount: (account: AccountInfo) => Promise<boolean>;
  onSkinChanged: (account: AccountInfo) => Promise<void>;
  onRefreshSkin: (account: AccountInfo) => Promise<void>;
  onCopyUuid: (account: AccountInfo) => Promise<void>;
  onDeleteAccount: (account: AccountInfo) => void;
  onChooseOfflineSkin: () => Promise<void>;
  onResetOfflineSkin: () => Promise<void>;
}

interface ContextMenuState {
  account: AccountInfo;
  x: number;
  anchorY: number;
  cardRect: { left: number; top: number; width: number; height: number };
  isCentered: boolean;
}

type SkinSlidePhase = "idle" | "out-left" | "out-right" | "prep-left" | "prep-right" | "in";

function safeSkinFileName(playerName: string): string {
  const cleaned = (playerName || "skin").trim().replace(/[\\/:*?"<>|]/g, "_");
  return `${cleaned || "skin"}.png`;
}

/** 裁切 64×32 披风贴图的正面（10×16 像素区域）以清晰预览。 */
function CapeFrontPreview({ src }: { src: string }) {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    let alive = true;
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      if (!alive || !canvasRef.current) return;
      const ctx = canvasRef.current.getContext("2d");
      if (!ctx) return;
      const unit = Math.max(1, Math.floor(img.naturalWidth / 64));
      ctx.imageSmoothingEnabled = false;
      ctx.clearRect(0, 0, canvasRef.current.width, canvasRef.current.height);
      ctx.drawImage(
        img,
        unit,
        unit,
        10 * unit,
        16 * unit,
        0,
        0,
        canvasRef.current.width,
        canvasRef.current.height,
      );
    };
    img.src = src;
    return () => {
      alive = false;
    };
  }, [src]);

  return <canvas ref={canvasRef} width={60} height={96} className="account-cape-preview-canvas" />;
}

/**
 * 账户页三栏工作区：
 * - 左栏：无卡片边框的 3D 皮肤模型舞台
 * - 中栏：无卡片边框的披风切换区
 * - 右栏：边缘渐隐的卡片滚轮账户切换器（中间停驻即选中；右键卡片呼出竖向菜单并模糊其余区域）
 */
export default function AccountWorkbench({
  list,
  activeAccountId,
  accountAvatars,
  activeAvatar,
  refreshingId,
  modeLabel,
  onSelectAccount,
  onRefreshSkin,
  onSkinChanged,
  onCopyUuid,
  onDeleteAccount,
  onChooseOfflineSkin,
  onResetOfflineSkin,
}: AccountWorkbenchProps) {
  const { t } = useI18n();
  const { notify } = useToast();

  const initialFocusedId = useMemo(() => {
    if (activeAccountId && list.some((a) => a.id === activeAccountId)) return activeAccountId;
    return list[0]?.id ?? null;
  }, [activeAccountId, list]);

  const [focusedId, setFocusedId] = useState<string | null>(initialFocusedId);
  const focusedAccount = useMemo(
    () => list.find((a) => a.id === focusedId) ?? list[0] ?? null,
    [list, focusedId],
  );
  const activeAccount = useMemo(
    () => list.find((a) => a.id === activeAccountId) ?? list[0] ?? null,
    [list, activeAccountId],
  );

  // 3D 渲染器与交互状态
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const rendererRef = useRef<ModrinthSkinRenderer | null>(null);
  const dragStateRef = useRef({ dragging: false, lastX: 0, moved: false });
  const [savingSkin, setSavingSkin] = useState(false);
  const [skinTarget, setSkinTarget] = useState<AccountInfo | null>(null);
  const modelOverrides = useRef(new Map<string, { dataUrl: string; variant: PlayerVariant }>());
  const [skinActionBusy, setSkinActionBusy] = useState(false);
  const [headTopPx, setHeadTopPx] = useState<number | null>(null);

  // 舞台实际展示的账号（用于与左右滑动切换动画同步更新皮肤与名牌）
  const [displayedAccount, setDisplayedAccount] = useState<AccountInfo | null>(activeAccount);
  const [slidePhase, setSlidePhase] = useState<SkinSlidePhase>("idle");
  const slideSeqRef = useRef(0);
  const lastDisplayedIdRef = useRef<string | null>(activeAccount?.id ?? null);
  const lastDisplayedIndexRef = useRef<number>(
    activeAccount ? list.findIndex((a) => a.id === activeAccount.id) : -1,
  );

  // 披风数据按账号缓存 + 开关状态
  const [capeCache, setCapeCache] = useState<Record<string, string | null>>({});
  const [capeLoadingId, setCapeLoadingId] = useState<string | null>(null);
  const [showCape, setShowCape] = useState(true);

  // 卡片右键菜单状态（带退场动画）
  const [ctxMenu, setCtxMenu] = useState<ContextMenuState | null>(null);
  const lastCtxMenuRef = useRef<ContextMenuState | null>(null);
  if (ctxMenu) lastCtxMenuRef.current = ctxMenu;
  const ctxPresence = usePresence(ctxMenu !== null, 160);
  const activeCtxMenu = ctxMenu ?? lastCtxMenuRef.current;

  // 卡片滚轮 Refs
  const wheelRef = useRef<HTMLDivElement>(null);
  const cardRefs = useRef<Map<string, HTMLElement>>(new Map());
  const wheelAnimFrameRef = useRef<number | null>(null);
  const wheelDeltaAccumRef = useRef(0);
  const wheelDeltaResetTimerRef = useRef<number | null>(null);
  const focusedIdRef = useRef<string | null>(initialFocusedId);
  focusedIdRef.current = focusedId;
  const settleTimerRef = useRef<number | null>(null);
  const lastCenteredIdRef = useRef<string | null>(null);

  const animateWheelToCard = useCallback((id: string, instant: boolean) => {
    const viewport = wheelRef.current;
    const card = cardRefs.current.get(id);
    if (!viewport || !card) return;

    if (wheelAnimFrameRef.current !== null) {
      window.cancelAnimationFrame(wheelAnimFrameRef.current);
      wheelAnimFrameRef.current = null;
    }

    const targetTop = Math.max(
      0,
      card.offsetTop - viewport.clientHeight / 2 + card.offsetHeight / 2,
    );

    if (instant || Math.abs(viewport.scrollTop - targetTop) < 1) {
      viewport.scrollTop = targetTop;
      return;
    }

    const startTop = viewport.scrollTop;
    const distance = targetTop - startTop;
    const duration = 220;
    const startTime = performance.now();

    const step = (now: number) => {
      const elapsed = now - startTime;
      const t = Math.min(1, elapsed / duration);
      // 单段 easeOutCubic 曲线，彻底消除滚轮与对齐速度不一致的段落感
      const eased = 1 - (1 - t) ** 3;
      viewport.scrollTop = startTop + distance * eased;
      if (t < 1) {
        wheelAnimFrameRef.current = window.requestAnimationFrame(step);
      } else {
        wheelAnimFrameRef.current = null;
      }
    };

    wheelAnimFrameRef.current = window.requestAnimationFrame(step);
  }, []);

  const listKey = useMemo(() => list.map((a) => a.id).join("|"), [list]);

  useEffect(() => {
    const nextId =
      activeAccountId && list.some((a) => a.id === activeAccountId)
        ? activeAccountId
        : (list[0]?.id ?? null);
    if (!nextId) {
      setFocusedId(null);
      return;
    }
    const shouldInstant = lastCenteredIdRef.current === null;
    if (!shouldInstant && lastCenteredIdRef.current === nextId) {
      return;
    }
    setFocusedId(nextId);
    lastCenteredIdRef.current = nextId;
    window.requestAnimationFrame(() => {
      animateWheelToCard(nextId, shouldInstant);
    });
    // 仅在激活账号或账号列表成员真正变化时重新对齐
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeAccountId, listKey, animateWheelToCard]);

  // 统一接管滚轮事件：每格滚轮以单段平滑曲线直接滚到下一张/上一张卡片正中
  useEffect(() => {
    const viewport = wheelRef.current;
    if (!viewport) return;

    const onWheel = (event: WheelEvent) => {
      if (latestStageRef.current.list.length <= 1) return;
      event.preventDefault();

      wheelDeltaAccumRef.current += event.deltaY;
      if (wheelDeltaResetTimerRef.current !== null) {
        window.clearTimeout(wheelDeltaResetTimerRef.current);
      }
      wheelDeltaResetTimerRef.current = window.setTimeout(() => {
        wheelDeltaAccumRef.current = 0;
        wheelDeltaResetTimerRef.current = null;
      }, 140);

      const threshold = 32;
      if (Math.abs(wheelDeltaAccumRef.current) < threshold) return;

      const dir = wheelDeltaAccumRef.current > 0 ? 1 : -1;
      wheelDeltaAccumRef.current = 0;

      const currentList = latestStageRef.current.list;
      const curId = focusedIdRef.current ?? currentList[0]?.id ?? null;
      const curIndex = Math.max(0, currentList.findIndex((a) => a.id === curId));
      const nextIndex = Math.max(0, Math.min(currentList.length - 1, curIndex + dir));
      const target = currentList[nextIndex];
      if (!target || target.id === curId) return;

      setFocusedId(target.id);
      lastCenteredIdRef.current = target.id;
      animateWheelToCard(target.id, false);

      if (settleTimerRef.current !== null) {
        window.clearTimeout(settleTimerRef.current);
      }
      settleTimerRef.current = window.setTimeout(() => {
        settleTimerRef.current = null;
        void onSelectAccount(target);
      }, 150);
    };

    viewport.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      viewport.removeEventListener("wheel", onWheel);
    };
  }, [animateWheelToCard, onSelectAccount]);

  useEffect(() => {
    return () => {
      if (settleTimerRef.current !== null) {
        window.clearTimeout(settleTimerRef.current);
      }
      if (wheelAnimFrameRef.current !== null) {
        window.cancelAnimationFrame(wheelAnimFrameRef.current);
      }
      if (wheelDeltaResetTimerRef.current !== null) {
        window.clearTimeout(wheelDeltaResetTimerRef.current);
      }
    };
  }, []);

  // Esc 关闭右键菜单
  useEffect(() => {
    if (!ctxMenu) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        setCtxMenu(null);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [ctxMenu]);

  // 初始化 3D GLTF 皮肤渲染器
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let instance: ModrinthSkinRenderer | null = null;
    try {
      instance = new ModrinthSkinRenderer(canvas, {
        topPadding: 0.22,
        onHeadTopChange: (px) => setHeadTopPx(px),
      });
      rendererRef.current = instance;
      lastLoadedSkinRef.current = null;
      const initialSkin = latestStageRef.current.skinSource;
      if (initialSkin) {
        lastLoadedSkinRef.current = initialSkin;
        void instance.setSkin(initialSkin).catch(() => {
          const fallbackUrl = getDefaultSkinUrl();
          if (fallbackUrl !== initialSkin) {
            lastLoadedSkinRef.current = fallbackUrl;
            void instance?.setSkin(fallbackUrl).catch(() => {});
          }
        });
      }
    } catch {
      rendererRef.current = null;
    }
    return () => {
      instance?.dispose();
      rendererRef.current = null;
      lastLoadedSkinRef.current = null;
    };
  }, []);

  const getAccountAvatar = useCallback(
    (account: AccountInfo): AvatarInfo | null =>
      accountAvatars[account.id] ?? (account.id === activeAccountId ? activeAvatar : null),
    [accountAvatars, activeAccountId, activeAvatar],
  );

  const getAccountSeed = useCallback(
    (account: AccountInfo): string => resolveAccountUuid(account) ?? account.player ?? account.id,
    [],
  );

  const getAccountSkinUrl = useCallback(
    (account: AccountInfo): string => {
      const av = getAccountAvatar(account);
      if (av && !av.fallback && isSkinTextureUrl(av.image)) return av.image;
      return getDefaultSkinUrl(pickDefaultSkinVariant(getAccountSeed(account)));
    },
    [getAccountAvatar, getAccountSeed],
  );

  const activeSkinSource = useMemo(() => {
    if (!activeAccount) return getDefaultSkinUrl();
    return getAccountSkinUrl(activeAccount);
  }, [activeAccount, getAccountSkinUrl]);

  const activeCapeUrl =
    activeAccount && activeAccount.kind === "microsoft"
      ? (capeCache[activeAccount.id] ?? null)
      : null;

  const displayedCapeUrl =
    displayedAccount && displayedAccount.kind === "microsoft"
      ? (capeCache[displayedAccount.id] ?? null)
      : null;

  const latestStageRef = useRef({
    account: activeAccount,
    skinSource: activeSkinSource,
    capeUrl: activeCapeUrl,
    showCape,
    list,
  });
  latestStageRef.current = {
    account: activeAccount,
    skinSource: activeSkinSource,
    capeUrl: activeCapeUrl,
    showCape,
    list,
  };
  const lastLoadedSkinRef = useRef<string | null>(null);
  const slidingRef = useRef(false);

  const applySkinToRenderer = useCallback(async (src: string) => {
    const instance = rendererRef.current;
    if (!instance || !src) return;
    lastLoadedSkinRef.current = src;
    try {
      const model = modelOverrides.current.get(latestStageRef.current.account?.id ?? "");
      await instance.setSkin(src, model?.dataUrl === src ? model.variant : undefined);
    } catch {
      const fallbackUrl = getDefaultSkinUrl();
      if (fallbackUrl !== src) {
        lastLoadedSkinRef.current = fallbackUrl;
        await instance.setSkin(fallbackUrl).catch(() => {});
      }
    }
  }, []);

  // 仅在 activeAccountId 真正变化时触发左右滑动切换动画，避免 refreshState / refreshAvatar
  // 产生的对象引用更新提前清理定时器导致舞台停在透明状态。
  const currentActiveId = activeAccount?.id ?? null;

  useEffect(() => {
    const { account: nextAccount, skinSource, list: currentList } = latestStageRef.current;
    const prevId = lastDisplayedIdRef.current;
    const nextIndex = nextAccount ? currentList.findIndex((a) => a.id === nextAccount.id) : -1;

    if (!nextAccount || !currentActiveId) {
      slidingRef.current = false;
      lastDisplayedIdRef.current = null;
      lastDisplayedIndexRef.current = -1;
      lastLoadedSkinRef.current = null;
      setDisplayedAccount(null);
      setSlidePhase("idle");
      return;
    }

    // 首次挂载：直接渲染，不播放滑出动画
    if (prevId === null || prevId === currentActiveId) {
      slidingRef.current = false;
      lastDisplayedIdRef.current = currentActiveId;
      if (nextIndex >= 0) lastDisplayedIndexRef.current = nextIndex;
      setDisplayedAccount(nextAccount);
      setSlidePhase("idle");
      if (lastLoadedSkinRef.current !== skinSource) {
        void applySkinToRenderer(skinSource);
      }
      return;
    }

    const prevIndex = lastDisplayedIndexRef.current;
    const goingForward = prevIndex < 0 || nextIndex < 0 || nextIndex >= prevIndex;
    lastDisplayedIdRef.current = currentActiveId;
    if (nextIndex >= 0) lastDisplayedIndexRef.current = nextIndex;

    const seq = ++slideSeqRef.current;
    slidingRef.current = true;
    setSlidePhase(goingForward ? "out-left" : "out-right");

    let raf1: number | null = null;
    let raf2: number | null = null;
    let settleTimer: number | null = null;

    const outTimer = window.setTimeout(() => {
      if (slideSeqRef.current !== seq) return;
      void (async () => {
        const latest = latestStageRef.current;
        await applySkinToRenderer(latest.skinSource);
        if (slideSeqRef.current !== seq) return;
        const instance = rendererRef.current;
        if (instance) {
          await instance.setCape(latest.capeUrl && latest.showCape ? latest.capeUrl : null);
        }
        if (slideSeqRef.current !== seq) return;
        setDisplayedAccount(latest.account);
        setSlidePhase(goingForward ? "prep-right" : "prep-left");

        raf1 = window.requestAnimationFrame(() => {
          if (slideSeqRef.current !== seq) return;
          raf2 = window.requestAnimationFrame(() => {
            if (slideSeqRef.current !== seq) return;
            setSlidePhase("in");
            settleTimer = window.setTimeout(() => {
              if (slideSeqRef.current === seq) {
                slidingRef.current = false;
                setSlidePhase("idle");
              }
            }, 220);
          });
        });
      })();
    }, 135);

    return () => {
      window.clearTimeout(outTimer);
      if (raf1 !== null) window.cancelAnimationFrame(raf1);
      if (raf2 !== null) window.cancelAnimationFrame(raf2);
      if (settleTimer !== null) window.clearTimeout(settleTimer);
    };
  }, [currentActiveId, applySkinToRenderer]);

  // 同一账号更新皮肤（如本地换肤、微软刷新皮肤或异步加载出缓存头像）时直接同步到画布
  useEffect(() => {
    if (!currentActiveId || slidingRef.current) return;
    if (lastDisplayedIdRef.current !== currentActiveId) return;
    if (lastLoadedSkinRef.current === activeSkinSource) return;
    void applySkinToRenderer(activeSkinSource);
  }, [currentActiveId, activeSkinSource, applySkinToRenderer]);

  // 读取当前账号的披风（微软正版账号）
  useEffect(() => {
    if (!activeAccount) return;
    if (activeAccount.kind !== "microsoft") return;
    if (activeAccount.id in capeCache) return;

    let cancelled = false;
    setCapeLoadingId(activeAccount.id);
    void accountsApi
      .readCape(activeAccount.id)
      .then((url) => {
        if (!cancelled) {
          setCapeCache((prev) => ({
            ...prev,
            [activeAccount.id]: isSkinTextureUrl(url) ? url : null,
          }));
        }
      })
      .catch(() => {
        if (!cancelled) {
          setCapeCache((prev) => ({ ...prev, [activeAccount.id]: null }));
        }
      })
      .finally(() => {
        if (!cancelled) {
          setCapeLoadingId((cur) => (cur === activeAccount.id ? null : cur));
        }
      });

    return () => {
      cancelled = true;
    };
  }, [activeAccount, capeCache]);

  const currentCapeUrl = displayedCapeUrl;

  useEffect(() => {
    const instance = rendererRef.current;
    if (!instance) return;
    void instance.setCape(currentCapeUrl && showCape ? currentCapeUrl : null);
  }, [currentCapeUrl, showCape]);

  const handleCardClick = (account: AccountInfo) => {
    setFocusedId(account.id);
    lastCenteredIdRef.current = account.id;
    animateWheelToCard(account.id, false);
    if (account.id !== activeAccountId) {
      void onSelectAccount(account);
    }
  };

  const handleCardContextMenu = (
    event: React.MouseEvent<HTMLElement>,
    account: AccountInfo,
  ) => {
    event.preventDefault();
    event.stopPropagation();

    const menuWidth = 48;
    const halfMenuGuard = 104;
    const margin = 12;
    const rect = event.currentTarget.getBoundingClientRect();

    // 优先紧贴卡片左侧展开，竖向与卡片中心对齐
    let x = rect.left - menuWidth - 10;
    if (x < margin) {
      x = Math.min(rect.right + 10, window.innerWidth - menuWidth - margin);
    }
    const cardCenterY = rect.top + rect.height / 2;
    const anchorY = Math.max(
      52 + halfMenuGuard,
      Math.min(cardCenterY, window.innerHeight - margin - halfMenuGuard),
    );

    setCtxMenu({
      account,
      x,
      anchorY,
      cardRect: {
        left: rect.left,
        top: rect.top,
        width: rect.width,
        height: rect.height,
      },
      isCentered: account.id === focusedAccount?.id,
    });
  };

  // 3D 画布鼠标交互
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

  const handleWheelZoom = (event: React.WheelEvent<HTMLCanvasElement>) => {
    event.preventDefault();
    rendererRef.current?.zoomBy(event.deltaY);
  };

  const saveSkinToLocal = async (account: AccountInfo) => {
    if (savingSkin) return;
    const targetSkin = getAccountSkinUrl(account);
    if (!targetSkin) return;
    setSavingSkin(true);
    const fileName = safeSkinFileName(account.player);
    try {
      const targetPath = await pickSave({
        title: t("skinPreview.saveDialogTitle"),
        defaultPath: fileName,
        filters: [{ name: t("skinPreview.pngFilter"), extensions: ["png"] }],
      });
      if (!targetPath) return;
      const message = await accountsApi.exportSkin(targetPath, targetSkin);
      notify(message);
    } catch {
      try {
        const link = document.createElement("a");
        link.href = targetSkin;
        link.download = fileName;
        document.body.appendChild(link);
        link.click();
        document.body.removeChild(link);
        notify(t("skinPreview.savedLocal"));
      } catch {
        notify(t("skinPreview.saveFailed"));
      }
    } finally {
      setSavingSkin(false);
    }
  };

  const runOfflineSkinAction = async (fn: () => Promise<void>) => {
    if (skinActionBusy) return;
    setSkinActionBusy(true);
    try {
      await fn();
    } finally {
      setSkinActionBusy(false);
    }
  };

  const handleRefreshTarget = async (account: AccountInfo) => {
    await onRefreshSkin(account);
    if (account.kind === "microsoft") {
      const latestCape = await accountsApi.readCape(account.id, true).catch(() => null);
      setCapeCache((prev) => ({
        ...prev,
        [account.id]: isSkinTextureUrl(latestCape) ? latestCape : null,
      }));
    }
  };

  const ctxAccount = activeCtxMenu?.account ?? null;
  const ctxAvatar = ctxAccount ? getAccountAvatar(ctxAccount) : null;
  const ctxIsFallback = !ctxAvatar || ctxAvatar.fallback;
  const ctxIsRefreshing = ctxAccount !== null && refreshingId === ctxAccount.id;

  return (
    <div className="account-workbench">
      {skinTarget && createPortal(
        <OnlineSkinDialog account={skinTarget} current={getAccountSkinUrl(skinTarget)}
          defaultSkin={getDefaultSkinUrl(pickDefaultSkinVariant(getAccountSeed(skinTarget)))}
          onClose={() => setSkinTarget(null)}
          onChanged={async (selection) => {
            if (selection) modelOverrides.current.set(skinTarget.id, selection);
            else modelOverrides.current.delete(skinTarget.id);
            if (skinTarget.id === activeAccountId && selection?.dataUrl === activeSkinSource) {
              await applySkinToRenderer(activeSkinSource);
            }
            await onSkinChanged(skinTarget);
          }} />, document.body)}

      {/* 左栏：无卡片边框的 3D 皮肤模型舞台（含头顶名牌，切换角色时整体左右滑动） */}
      <section className="account-skin-panel" aria-label={t("account.viewSkin")}>
        <div className="account-skin-stage">
          <div className={`account-skin-stage-inner is-${slidePhase}`}>
            {displayedAccount ? (
              <div
                className="account-skin-nametag"
                aria-live="polite"
                style={
                  headTopPx !== null
                    ? { top: `${Math.max(32, headTopPx - 28)}px` }
                    : undefined
                }
              >
                {displayedAccount.player || t("account.unnamed")}
              </div>
            ) : null}
            <canvas
              ref={canvasRef}
              className="account-skin-canvas"
              onPointerDown={handlePointerDown}
              onPointerMove={handlePointerMove}
              onPointerUp={handlePointerUp}
              onPointerCancel={handlePointerUp}
              onWheel={handleWheelZoom}
            />
          </div>
        </div>
      </section>

      {/* 中栏：无卡片边框的披风切换区 */}
      <section className="account-cape-panel" aria-label={t("account.capePanel.title")}>
        <header className="account-panel-head">
          <h3 className="account-panel-title">{t("account.capePanel.title")}</h3>
        </header>

        <div className="account-cape-body">
          <div className="account-cape-grid" role="radiogroup" aria-label={t("account.capePanel.title")}>
            <button
              type="button"
              role="radio"
              aria-checked={!showCape || !currentCapeUrl}
              className={`account-cape-option${!showCape || !currentCapeUrl ? " is-selected" : ""}`}
              onClick={() => setShowCape(false)}
            >
              <div className="account-cape-thumb is-none" aria-hidden="true">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round">
                  <circle cx="12" cy="12" r="8" />
                  <path d="M6.5 17.5 17.5 6.5" />
                </svg>
              </div>
              <span className="account-cape-name">{t("account.capePanel.none")}</span>
            </button>

            {currentCapeUrl ? (
              <button
                type="button"
                role="radio"
                aria-checked={showCape}
                className={`account-cape-option${showCape ? " is-selected" : ""}`}
                onClick={() => setShowCape(true)}
              >
                <div className="account-cape-thumb">
                  <CapeFrontPreview src={currentCapeUrl} />
                </div>
                <span className="account-cape-name">{t("account.capePanel.equipped")}</span>
              </button>
            ) : null}
          </div>

          {capeLoadingId === focusedAccount?.id ? (
            <p className="muted account-cape-hint">{t("account.capePanel.loading")}</p>
          ) : !currentCapeUrl ? (
            <p className="muted account-cape-hint">
              {focusedAccount?.kind === "offline"
                ? t("account.capePanel.offlineHint")
                : t("account.capePanel.emptyHint")}
            </p>
          ) : null}
        </div>
      </section>

      {/* 右栏：卡片式滚轮账户切换器（边缘渐隐，中间停驻即选中，右键呼出菜单） */}
      <aside className="account-wheel-panel" aria-label={t("account.wheel.ariaLabel")}>
        <div
          ref={wheelRef}
          className="account-wheel-viewport"
        >
          <div className="account-wheel-track">
            {list.map((account) => {
              const isCentered = account.id === focusedAccount?.id;
              const cardAvatar = getAccountAvatar(account);
              return (
                <article
                  key={account.id}
                  ref={(el) => {
                    if (el) cardRefs.current.set(account.id, el);
                    else cardRefs.current.delete(account.id);
                  }}
                  role="button"
                  tabIndex={0}
                  aria-pressed={isCentered}
                  data-guide-tip="scroll+user|rmb+menu"
                  data-tip-side="left"
                  className={`account-wheel-card${isCentered ? " is-centered" : ""}`}
                  onClick={() => handleCardClick(account)}
                  onContextMenu={(event) => handleCardContextMenu(event, account)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      event.preventDefault();
                      handleCardClick(account);
                    }
                  }}
                >
                  <SkinAvatar
                    className="account-wheel-avatar"
                    skin={cardAvatar?.image}
                    fallback={cardAvatar ? cardAvatar.fallback : true}
                    seed={getAccountSeed(account)}
                  />
                  <span className="account-wheel-name">
                    {account.player || t("account.unnamed")}
                  </span>
                  <span className="muted account-wheel-kind">{modeLabel(account.kind)}</span>
                </article>
              );
            })}
          </div>
        </div>
      </aside>

      {/* 账户卡片右键菜单：全屏模糊（除三键与当前卡片外），竖向纯图标菜单（文字在悬浮提示中） */}
      {ctxPresence.mounted && activeCtxMenu && ctxAccount
        ? createPortal(
            <div
              className={`account-ctx-backdrop${ctxPresence.closing ? " is-closing" : ""}`}
              role="presentation"
              onClick={() => setCtxMenu(null)}
              onContextMenu={(event) => {
                event.preventDefault();
                setCtxMenu(null);
              }}
            >
              {/* 原位高亮当前右键的卡片，使其不受背景模糊影响 */}
              <article
                className={`account-wheel-card account-ctx-spotlight-card${activeCtxMenu.isCentered ? " is-centered" : ""}${ctxPresence.closing ? " is-closing" : ""}`}
                style={{
                  left: activeCtxMenu.cardRect.left,
                  top: activeCtxMenu.cardRect.top,
                  width: activeCtxMenu.cardRect.width,
                  height: activeCtxMenu.cardRect.height,
                }}
                onClick={(event) => event.stopPropagation()}
                aria-hidden="true"
              >
                <SkinAvatar
                  className="account-wheel-avatar"
                  skin={ctxAvatar?.image}
                  fallback={ctxIsFallback}
                  seed={getAccountSeed(ctxAccount)}
                />
                <span className="account-wheel-name">
                  {ctxAccount.player || t("account.unnamed")}
                </span>
                <span className="muted account-wheel-kind">{modeLabel(ctxAccount.kind)}</span>
              </article>

              <div
                className="account-ctx-menu-anchor"
                style={{ left: activeCtxMenu.x, top: activeCtxMenu.anchorY }}
                onClick={(event) => event.stopPropagation()}
              >
                <div
                  className={`account-ctx-menu${ctxPresence.closing ? " is-closing" : ""}`}
                  role="menu"
                  aria-label={ctxAccount.player || t("account.unnamed")}
                >
                {ctxAccount.kind === "microsoft" ? (
                  <>
                    <button type="button" role="menuitem" className="account-ctx-item"
                      aria-label={t("account.onlineSkin")} data-tip={t("account.onlineSkin")} data-tip-side="left"
                      disabled={refreshingId !== null}
                      onClick={() => {
                        setCtxMenu(null);
                        setSkinTarget(ctxAccount);
                      }}>
                      <SvgIcon src={shirtIcon} />
                    </button>
                    <button
                      type="button"
                      role="menuitem"
                      aria-label={t("account.refreshSkin")}
                      data-tip={t("account.refreshSkin")}
                      data-tip-side="left"
                      className={`account-ctx-item${ctxIsRefreshing ? " is-spinning" : ""}`}
                      disabled={refreshingId !== null}
                      onClick={() => {
                        setCtxMenu(null);
                        void handleRefreshTarget(ctxAccount);
                      }}
                    >
                      <SvgIcon src={refreshIcon} />
                    </button>
                  </>
                ) : null}

                {ctxAccount.kind === "offline" ? (
                  <>
                    <button
                      type="button"
                      role="menuitem"
                      aria-label={t("skinPreview.chooseLocalSkin")}
                      data-tip={t("skinPreview.chooseLocalSkin")}
                      data-tip-side="left"
                      className="account-ctx-item"
                      disabled={skinActionBusy}
                      onClick={() => {
                        setCtxMenu(null);
                        void runOfflineSkinAction(onChooseOfflineSkin);
                      }}
                    >
                      <SvgIcon src={shirtIcon} />
                    </button>
                    {!ctxIsFallback ? (
                      <button
                        type="button"
                        role="menuitem"
                        aria-label={t("skinPreview.resetDefault")}
                        data-tip={t("skinPreview.resetDefault")}
                        data-tip-side="left"
                        className="account-ctx-item"
                        disabled={skinActionBusy}
                        onClick={() => {
                          setCtxMenu(null);
                          void runOfflineSkinAction(onResetOfflineSkin);
                        }}
                      >
                        <SvgIcon src={refreshIcon} />
                      </button>
                    ) : null}
                  </>
                ) : null}

                <button
                  type="button"
                  role="menuitem"
                  aria-label={t("account.copyUuid")}
                  data-tip={t("account.copyUuid")}
                  data-tip-side="left"
                  className="account-ctx-item"
                  onClick={() => {
                    setCtxMenu(null);
                    void onCopyUuid(ctxAccount);
                  }}
                >
                  <SvgIcon src={copyIcon} />
                </button>

                <button
                  type="button"
                  role="menuitem"
                  aria-label={t("skinPreview.saveLocal")}
                  data-tip={t("skinPreview.saveLocal")}
                  data-tip-side="left"
                  className="account-ctx-item"
                  disabled={savingSkin}
                  onClick={() => {
                    setCtxMenu(null);
                    void saveSkinToLocal(ctxAccount);
                  }}
                >
                  <SvgIcon src={saveIcon} />
                </button>

                <div className="account-ctx-divider" />

                <button
                  type="button"
                  role="menuitem"
                  aria-label={t("account.deleteAccount")}
                  data-tip={t("account.deleteAccount")}
                  data-tip-side="left"
                  className="account-ctx-item is-danger"
                  onClick={() => {
                    setCtxMenu(null);
                    onDeleteAccount(ctxAccount);
                  }}
                >
                  <SvgIcon src={trashIcon} />
                </button>
                </div>
              </div>
            </div>,
            document.body,
          )
        : null}
    </div>
  );
}
