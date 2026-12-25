import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { isGuideMode, useGuideMode } from "./guideModePreference";

type TipSide = "top" | "bottom" | "left" | "right";
type TipVariant = "dark" | "light" | "card";
type TipAnchor = "element" | "cursor";

interface GuideHintItem {
  icons: string[];
  label: string;
}

interface ActiveTip {
  el: HTMLElement;
  text: string;
  guideItems: GuideHintItem[] | null;
  preferredSide: TipSide;
  variant: TipVariant;
  anchor: TipAnchor;
  cursor?: { x: number; y: number };
}

interface TipLayout {
  left: number;
  top: number;
  side: TipSide;
}

const GAP = 7;
const VIEWPORT_MARGIN = 8;
const NATIVE_TITLE_ATTR = "data-mcugl-native-title";

function parseSide(value: string | null): TipSide {
  if (value === "bottom" || value === "left" || value === "right" || value === "top") {
    return value;
  }
  return "top";
}

function parseGuideTip(raw: string | null): GuideHintItem[] | null {
  if (!raw || raw.trim().length === 0) return null;
  const items: GuideHintItem[] = [];
  for (const segment of raw.split("|")) {
    const trimmed = segment.trim();
    if (!trimmed) continue;
    const colonIdx = trimmed.indexOf(":");
    const iconPart = colonIdx >= 0 ? trimmed.slice(0, colonIdx) : trimmed;
    const label = colonIdx >= 0 ? trimmed.slice(colonIdx + 1).trim() : "";
    const icons = iconPart
      .split("+")
      .map((s) => s.trim())
      .filter(Boolean);
    if (icons.length > 0 || label.length > 0) {
      items.push({ icons, label });
    }
  }
  return items.length > 0 ? items : null;
}

function GuideGlyph({ name }: { name: string }) {
  switch (name) {
    case "lmb":
      return (
        <svg className="app-guide-glyph is-mouse" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <rect x="3.2" y="1.8" width="9.6" height="12.4" rx="4.5" stroke="currentColor" strokeWidth="1.3" />
          <path d="M3.4 6.6H8V2.1C5.4 2.2 3.4 4.1 3.4 6.6Z" fill="currentColor" />
          <path d="M8 2V7M3.4 7H12.6" stroke="currentColor" strokeWidth="1.1" />
        </svg>
      );
    case "rmb":
      return (
        <svg className="app-guide-glyph is-mouse" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <rect x="3.2" y="1.8" width="9.6" height="12.4" rx="4.5" stroke="currentColor" strokeWidth="1.3" />
          <path d="M12.6 6.6H8V2.1C10.6 2.2 12.6 4.1 12.6 6.6Z" fill="currentColor" />
          <path d="M8 2V7M3.4 7H12.6" stroke="currentColor" strokeWidth="1.1" />
        </svg>
      );
    case "scroll":
      return (
        <svg className="app-guide-glyph is-mouse" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <rect x="3.2" y="1.8" width="9.6" height="12.4" rx="4.5" stroke="currentColor" strokeWidth="1.3" />
          <rect x="7" y="3.8" width="2" height="3.6" rx="1" fill="currentColor" />
        </svg>
      );
    case "menu":
      return (
        <svg className="app-guide-glyph" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M3 4.5H13M3 8H13M3 11.5H10" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
        </svg>
      );
    case "goto":
      return (
        <svg className="app-guide-glyph" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M3.2 8H12.5M8.8 4.2L12.6 8L8.8 11.8" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      );
    case "close":
      return (
        <svg className="app-guide-glyph" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M4.2 4.2L11.8 11.8M11.8 4.2L4.2 11.8" stroke="currentColor" strokeWidth="1.45" strokeLinecap="round" />
        </svg>
      );
    case "cube":
      return (
        <svg className="app-guide-glyph" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M8 1.9L13.2 4.9V11.1L8 14.1L2.8 11.1V4.9L8 1.9Z" stroke="currentColor" strokeWidth="1.35" strokeLinejoin="round" />
          <path d="M2.8 4.9L8 7.9L13.2 4.9M8 7.9V14.1" stroke="currentColor" strokeWidth="1.35" strokeLinejoin="round" />
        </svg>
      );
    case "folder":
      return (
        <svg className="app-guide-glyph" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M2 4.4C2 3.6 2.6 3 3.4 3H6.2L7.6 4.5H12.6C13.4 4.5 14 5.1 14 5.9V11.6C14 12.4 13.4 13 12.6 13H3.4C2.6 13 2 12.4 2 11.6V4.4Z" stroke="currentColor" strokeWidth="1.35" strokeLinejoin="round" />
        </svg>
      );
    case "user":
      return (
        <svg className="app-guide-glyph" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <circle cx="8" cy="5.4" r="2.7" stroke="currentColor" strokeWidth="1.35" />
          <path d="M3 13.3C3.6 10.9 5.5 9.6 8 9.6C10.5 9.6 12.4 10.9 13 13.3" stroke="currentColor" strokeWidth="1.35" strokeLinecap="round" />
        </svg>
      );
    case "play":
      return (
        <svg className="app-guide-glyph" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M4.6 3.2L12.6 8L4.6 12.8V3.2Z" stroke="currentColor" strokeWidth="1.35" strokeLinejoin="round" />
        </svg>
      );
    case "stop":
      return (
        <svg className="app-guide-glyph" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <rect x="4" y="4" width="8" height="8" rx="1.6" stroke="currentColor" strokeWidth="1.35" />
        </svg>
      );
    case "gear":
      return (
        <svg className="app-guide-glyph" viewBox="0 0 32 32" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinejoin="round" aria-hidden="true">
          <path d="M22.6669 27.3334 29.3333 16 22.6669 4.6667H9.3335L2.6667 16l6.6668 11.3334z" />
          <path d="M16 19.3334c1.8409 0 3.3333-1.4924 3.3333-3.3334S17.8409 12.6667 16 12.6667 12.6667 14.1591 12.6667 16s1.4923 3.3334 3.3333 3.3334Z" />
        </svg>
      );
    case "filter":
      return (
        <svg className="app-guide-glyph" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M2.5 3.4H13.5L9.4 8.2V12.2L6.6 13.4V8.2L2.5 3.4Z" stroke="currentColor" strokeWidth="1.3" strokeLinejoin="round" />
        </svg>
      );
    default:
      return null;
  }
}

function isTipTargetTruncated(el: HTMLElement): boolean {
  const target = el.querySelector<HTMLElement>("[data-tip-truncate-target]") ?? el;
  return target.scrollWidth > target.clientWidth + 1;
}

function readTipText(el: HTMLElement): string {
  if (el.hasAttribute("data-tip-if-truncated") && !isTipTargetTruncated(el)) {
    return "";
  }
  const dataTip = el.getAttribute("data-tip");
  if (dataTip && dataTip.trim().length > 0) return dataTip;
  const savedTitle = el.getAttribute(NATIVE_TITLE_ATTR);
  if (savedTitle && savedTitle.trim().length > 0) return savedTitle;
  const nativeTitle = el.getAttribute("title");
  if (nativeTitle && nativeTitle.trim().length > 0) return nativeTitle;
  return "";
}

function readGuideTip(el: HTMLElement): GuideHintItem[] | null {
  if (!isGuideMode()) return null;
  return parseGuideTip(el.getAttribute("data-guide-tip"));
}

function hasTip(el: Element): el is HTMLElement {
  if (!(el instanceof HTMLElement)) return false;
  return readTipText(el).length > 0 || readGuideTip(el) !== null;
}

function findTipElementFromEvent(target: EventTarget | null, clientX?: number, clientY?: number): HTMLElement | null {
  // 优先取 elementsFromPoint 最顶层元素（可命中 disabled 按钮），再仅沿该顶层元素的祖先链向上查找，
  // 避免穿透浮层/弹窗空白区域误触发底层被遮挡元素的悬停提示。
  let top: Element | null = null;
  if (typeof clientX === "number" && typeof clientY === "number" && typeof document.elementsFromPoint === "function") {
    const stack = document.elementsFromPoint(clientX, clientY);
    top = stack[0] ?? null;
  }
  if (!top && target instanceof Element) {
    top = target;
  }
  let cur: Element | null = top;
  while (cur) {
    if (hasTip(cur)) return cur;
    cur = cur.parentElement;
  }
  return null;
}

function suppressNativeTitle(el: HTMLElement) {
  const title = el.getAttribute("title");
  if (title !== null) {
    el.setAttribute(NATIVE_TITLE_ATTR, title);
    el.removeAttribute("title");
  }
}

function restoreNativeTitle(el: HTMLElement | null) {
  if (!el) return;
  const saved = el.getAttribute(NATIVE_TITLE_ATTR);
  if (saved !== null) {
    if (!el.hasAttribute("title")) {
      el.setAttribute("title", saved);
    }
    el.removeAttribute(NATIVE_TITLE_ATTR);
  }
}

function parseVariant(value: string | null): TipVariant {
  if (value === "light" || value === "card") return value;
  return "dark";
}

function parseAnchor(value: string | null): TipAnchor {
  return value === "cursor" ? "cursor" : "element";
}

function computeCursorLayout(x: number, y: number, tipWidth: number, tipHeight: number): TipLayout {
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const offsetX = 14;
  const offsetY = 18;
  let left = x + offsetX;
  let top = y + offsetY;
  if (left + tipWidth + VIEWPORT_MARGIN > vw) {
    left = clamp(x - offsetX - tipWidth, VIEWPORT_MARGIN, vw - tipWidth - VIEWPORT_MARGIN);
  } else {
    left = clamp(left, VIEWPORT_MARGIN, vw - tipWidth - VIEWPORT_MARGIN);
  }
  if (top + tipHeight + VIEWPORT_MARGIN > vh) {
    top = clamp(y - offsetY - tipHeight, VIEWPORT_MARGIN, vh - tipHeight - VIEWPORT_MARGIN);
  } else {
    top = clamp(top, VIEWPORT_MARGIN, vh - tipHeight - VIEWPORT_MARGIN);
  }
  return { left, top, side: "bottom" };
}

function clamp(value: number, min: number, max: number): number {
  if (max < min) return min;
  return Math.min(Math.max(value, min), max);
}

function computeLayout(anchor: DOMRect, tipWidth: number, tipHeight: number, preferred: TipSide): TipLayout {
  const vw = window.innerWidth;
  const vh = window.innerHeight;

  const orderMap: Record<TipSide, TipSide[]> = {
    top: ["top", "bottom", "left", "right"],
    bottom: ["bottom", "top", "left", "right"],
    right: ["right", "left", "top", "bottom"],
    left: ["left", "right", "top", "bottom"],
  };

  const space: Record<TipSide, number> = {
    top: anchor.top - VIEWPORT_MARGIN,
    bottom: vh - anchor.bottom - VIEWPORT_MARGIN,
    left: anchor.left - VIEWPORT_MARGIN,
    right: vw - anchor.right - VIEWPORT_MARGIN,
  };

  const fits = (side: TipSide): boolean => {
    if (side === "top" || side === "bottom") {
      return space[side] >= tipHeight + GAP;
    }
    return space[side] >= tipWidth + GAP;
  };

  const candidates = orderMap[preferred];
  let chosen = candidates.find(fits);
  if (!chosen) {
    // 四个方向都略挤时，选择可用空间相对最充裕的方向
    chosen = candidates.reduce((best, side) => (space[side] > space[best] ? side : best), candidates[0]);
  }

  let left: number;
  let top: number;
  if (chosen === "top") {
    left = clamp(anchor.left + anchor.width / 2 - tipWidth / 2, VIEWPORT_MARGIN, vw - tipWidth - VIEWPORT_MARGIN);
    top = clamp(anchor.top - GAP - tipHeight, VIEWPORT_MARGIN, vh - tipHeight - VIEWPORT_MARGIN);
  } else if (chosen === "bottom") {
    left = clamp(anchor.left + anchor.width / 2 - tipWidth / 2, VIEWPORT_MARGIN, vw - tipWidth - VIEWPORT_MARGIN);
    top = clamp(anchor.bottom + GAP, VIEWPORT_MARGIN, vh - tipHeight - VIEWPORT_MARGIN);
  } else if (chosen === "right") {
    left = clamp(anchor.right + GAP, VIEWPORT_MARGIN, vw - tipWidth - VIEWPORT_MARGIN);
    top = clamp(anchor.top + anchor.height / 2 - tipHeight / 2, VIEWPORT_MARGIN, vh - tipHeight - VIEWPORT_MARGIN);
  } else {
    left = clamp(anchor.left - GAP - tipWidth, VIEWPORT_MARGIN, vw - tipWidth - VIEWPORT_MARGIN);
    top = clamp(anchor.top + anchor.height / 2 - tipHeight / 2, VIEWPORT_MARGIN, vh - tipHeight - VIEWPORT_MARGIN);
  }

  return { left, top, side: chosen };
}

/**
 * 全局悬停说明浮层：
 * - 统一以深色圆角胶囊样式渲染所有 `[data-tip]`（以及兜底拦截原生 `[title]`）；
 * - 渲染在 body 顶层，不会被 `overflow: hidden` / 滚动容器裁切；
 * - 支持 `disabled` 按钮悬停；
 * - 尊重 `data-tip-side` 并在视口边界不足时自动翻转与钳位。
 */
export default function GlobalTooltip() {
  const guideMode = useGuideMode();
  const [active, setActive] = useState<ActiveTip | null>(null);
  const [layout, setLayout] = useState<TipLayout | null>(null);
  const [visible, setVisible] = useState(false);

  const activeElRef = useRef<HTMLElement | null>(null);
  const tipRef = useRef<HTMLDivElement | null>(null);

  // 关闭引导模式时立即收起正在展示的引导提示
  useEffect(() => {
    if (!guideMode && active?.guideItems && !active.text) {
      activeElRef.current = null;
      setVisible(false);
      setActive(null);
      setLayout(null);
    }
  }, [guideMode, active]);

  useEffect(() => {
    const clear = () => {
      if (!activeElRef.current) return;
      restoreNativeTitle(activeElRef.current);
      activeElRef.current = null;
      setVisible(false);
      setActive(null);
      setLayout(null);
    };

    const activate = (el: HTMLElement, cursor?: { x: number; y: number }) => {
      suppressNativeTitle(el);
      const text = readTipText(el);
      const guideItems = readGuideTip(el);
      if (!text && !guideItems) {
        clear();
        return;
      }
      const preferredSide = parseSide(el.getAttribute("data-tip-side"));
      const variant = parseVariant(el.getAttribute("data-tip-variant"));
      const anchor = parseAnchor(el.getAttribute("data-tip-anchor"));
      const guideRaw = el.getAttribute("data-guide-tip") ?? "";
      if (activeElRef.current === el) {
        setActive((prev) => {
          const prevRaw = prev?.el.getAttribute("data-guide-tip") ?? "";
          if (
            prev
            && prev.text === text
            && prevRaw === guideRaw
            && Boolean(prev.guideItems) === Boolean(guideItems)
            && prev.preferredSide === preferredSide
            && prev.variant === variant
            && prev.anchor === anchor
            && (anchor !== "cursor" || (prev.cursor?.x === cursor?.x && prev.cursor?.y === cursor?.y))
          ) {
            return prev;
          }
          return { el, text, guideItems, preferredSide, variant, anchor, cursor };
        });
        return;
      }
      if (activeElRef.current) {
        restoreNativeTitle(activeElRef.current);
      }
      activeElRef.current = el;
      setVisible(false);
      setLayout(null);
      setActive({ el, text, guideItems, preferredSide, variant, anchor, cursor });
    };

    const onPointerMove = (e: PointerEvent) => {
      if (e.pointerType === "touch") return;
      const hit = findTipElementFromEvent(e.target, e.clientX, e.clientY);
      if (hit) {
        activate(hit, { x: e.clientX, y: e.clientY });
      } else {
        clear();
      }
    };

    const onFocusIn = (e: FocusEvent) => {
      const target = e.target instanceof HTMLElement ? e.target : null;
      if (!target) return;
      try {
        if (!target.matches(":focus-visible")) return;
      } catch {
        return;
      }
      const hit = findTipElementFromEvent(target);
      if (hit) activate(hit);
    };

    const onFocusOut = () => clear();
    const onPointerDown = () => clear();
    const onScroll = () => clear();
    const onBlur = () => clear();
    const onDocLeave = () => clear();

    document.addEventListener("pointermove", onPointerMove, { passive: true });
    document.addEventListener("focusin", onFocusIn);
    document.addEventListener("focusout", onFocusOut);
    document.addEventListener("pointerdown", onPointerDown, true);
    document.addEventListener("scroll", onScroll, true);
    document.addEventListener("mouseleave", onDocLeave);
    window.addEventListener("blur", onBlur);

    return () => {
      document.removeEventListener("pointermove", onPointerMove);
      document.removeEventListener("focusin", onFocusIn);
      document.removeEventListener("focusout", onFocusOut);
      document.removeEventListener("pointerdown", onPointerDown, true);
      document.removeEventListener("scroll", onScroll, true);
      document.removeEventListener("mouseleave", onDocLeave);
      window.removeEventListener("blur", onBlur);
      restoreNativeTitle(activeElRef.current);
      activeElRef.current = null;
    };
  }, []);

  // 监听当前激活元素的属性变化（例如点击按钮后 data-tip 文案更新或移除）
  useEffect(() => {
    if (!active) return;
    const el = active.el;
    const observer = new MutationObserver(() => {
      if (!el.isConnected) {
        restoreNativeTitle(el);
        activeElRef.current = null;
        setVisible(false);
        setActive(null);
        setLayout(null);
        return;
      }
      const nextText = readTipText(el);
      const nextGuide = readGuideTip(el);
      if (!nextText && !nextGuide) {
        restoreNativeTitle(el);
        activeElRef.current = null;
        setVisible(false);
        setActive(null);
        setLayout(null);
        return;
      }
      const nextSide = parseSide(el.getAttribute("data-tip-side"));
      const nextVariant = parseVariant(el.getAttribute("data-tip-variant"));
      const nextAnchor = parseAnchor(el.getAttribute("data-tip-anchor"));
      setActive((prev) => ({
        el,
        text: nextText,
        guideItems: nextGuide,
        preferredSide: nextSide,
        variant: nextVariant,
        anchor: nextAnchor,
        cursor: prev?.cursor,
      }));
    });

    observer.observe(el, {
      attributes: true,
      attributeFilter: ["data-tip", "data-guide-tip", "data-tip-side", "data-tip-variant", "data-tip-anchor", "title"],
    });
    return () => observer.disconnect();
  }, [active?.el]);

  // 测量浮层尺寸并计算视口内最佳落点
  useLayoutEffect(() => {
    if (!active || !tipRef.current) return;
    if (!active.el.isConnected) {
      setActive(null);
      return;
    }
    const tipRect = tipRef.current.getBoundingClientRect();
    const nextLayout =
      active.anchor === "cursor" && active.cursor
        ? computeCursorLayout(active.cursor.x, active.cursor.y, tipRect.width, tipRect.height)
        : computeLayout(active.el.getBoundingClientRect(), tipRect.width, tipRect.height, active.preferredSide);
    setLayout(nextLayout);
    const raf = window.requestAnimationFrame(() => {
      setVisible(true);
    });
    return () => window.cancelAnimationFrame(raf);
  }, [active]);

  if (!active || typeof document === "undefined") return null;

  const isGuideOnly = Boolean(active.guideItems) && !active.text;
  const variantClass =
    active.variant === "light" ? " is-light" : active.variant === "card" ? " is-card" : "";

  return createPortal(
    <div
      ref={tipRef}
      role="tooltip"
      className={`app-tooltip${variantClass}${isGuideOnly ? " is-guide" : ""}${visible ? " is-visible" : ""}`}
      data-side={layout?.side ?? active.preferredSide}
      style={
        layout
          ? { left: `${Math.round(layout.left)}px`, top: `${Math.round(layout.top)}px` }
          : { left: "-9999px", top: "-9999px" }
      }
    >
      {active.text ? <div className="app-tooltip-text">{active.text}</div> : null}
      {active.guideItems ? (
        <div className={`app-guide-row${active.text ? " has-text-above" : ""}`}>
          {active.guideItems.map((item, idx) => (
            <span key={idx} className="app-guide-chip">
              {item.icons.map((icon, iIdx) => (
                <GuideGlyph key={`${icon}-${iIdx}`} name={icon} />
              ))}
              {item.label ? <span className="app-guide-label">{item.label}</span> : null}
            </span>
          ))}
        </div>
      ) : null}
    </div>,
    document.body,
  );
}
