import { useEffect, useState } from "react";
import {
  broadcastWindowControlsStyle,
  listenWindowControlsStyle,
} from "../api/window";

export type WindowControlsStyle = "win" | "mac";

const WINDOW_CONTROLS_KEY = "mcugl.ui.windowControlsStyle";
const listeners = new Set<() => void>();
let syncBound = false;

function defaultStyle(): WindowControlsStyle {
  if (typeof navigator !== "undefined" && /Mac/i.test(navigator.platform || navigator.userAgent)) {
    return "mac";
  }
  return "win";
}

function notifyAll(): void {
  listeners.forEach((listener) => listener());
}

function ensureCrossWindowSync(): void {
  if (syncBound || typeof window === "undefined") return;
  syncBound = true;

  window.addEventListener("storage", (event) => {
    if (event.key === WINDOW_CONTROLS_KEY || event.key === null) {
      notifyAll();
    }
  });

  void listenWindowControlsStyle((next) => {
    if (window.localStorage.getItem(WINDOW_CONTROLS_KEY) !== next) {
      window.localStorage.setItem(WINDOW_CONTROLS_KEY, next);
    }
    notifyAll();
  });
}

/** 读取标题栏三键样式偏好（Windows / macOS），默认跟随当前平台。 */
export function getWindowControlsStyle(): WindowControlsStyle {
  const raw = window.localStorage.getItem(WINDOW_CONTROLS_KEY);
  if (raw === "mac" || raw === "win") return raw;
  return defaultStyle();
}

/** 切换标题栏三键样式，同步到本窗口与所有已打开子窗口。 */
export function setWindowControlsStyle(style: WindowControlsStyle): void {
  window.localStorage.setItem(WINDOW_CONTROLS_KEY, style);
  notifyAll();
  broadcastWindowControlsStyle(style);
}

/** 订阅标题栏三键样式偏好（自动响应跨窗口实时切换）。 */
export function useWindowControlsStyle(): WindowControlsStyle {
  const [style, setStyle] = useState<WindowControlsStyle>(getWindowControlsStyle);

  useEffect(() => {
    ensureCrossWindowSync();
    const listener = () => setStyle(getWindowControlsStyle());
    listeners.add(listener);
    // 同步一次最新值，避免挂载前刚好发生跨窗口切换
    listener();
    return () => {
      listeners.delete(listener);
    };
  }, []);

  return style;
}
