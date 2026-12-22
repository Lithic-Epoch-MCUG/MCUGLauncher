import { useEffect, useState } from "react";

const GUIDE_MODE_KEY = "mcugl.ui.guideMode";
const listeners = new Set<() => void>();

/** 读取是否处于引导模式（默认开启，方便首次使用发现快捷操作）。 */
export function isGuideMode(): boolean {
  const raw = window.localStorage.getItem(GUIDE_MODE_KEY);
  return raw !== "0";
}

/** 切换引导模式并通知所有订阅组件。 */
export function setGuideMode(enabled: boolean): void {
  window.localStorage.setItem(GUIDE_MODE_KEY, enabled ? "1" : "0");
  listeners.forEach((listener) => listener());
}

/** 订阅引导模式状态。 */
export function useGuideMode(): boolean {
  const [enabled, setEnabled] = useState<boolean>(isGuideMode);

  useEffect(() => {
    const listener = () => setEnabled(isGuideMode());
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }, []);

  return enabled;
}
