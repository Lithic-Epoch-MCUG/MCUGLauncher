import { useEffect, useState } from "react";

export type AvatarHatMode = "flat" | "expanded";

const AVATAR_HAT_KEY = "mcugl.ui.avatarHatMode";
const listeners = new Set<() => void>();

/** 读取头像帽子层显示方式（默认 `flat` 贴合里层，不放大处理）。 */
export function getAvatarHatMode(): AvatarHatMode {
  const raw = window.localStorage.getItem(AVATAR_HAT_KEY);
  return raw === "expanded" ? "expanded" : "flat";
}

/** 切换头像帽子层显示方式并通知订阅组件。 */
export function setAvatarHatMode(mode: AvatarHatMode): void {
  window.localStorage.setItem(AVATAR_HAT_KEY, mode);
  listeners.forEach((listener) => listener());
}

/** 订阅头像帽子层显示方式。 */
export function useAvatarHatMode(): AvatarHatMode {
  const [mode, setMode] = useState<AvatarHatMode>(getAvatarHatMode);

  useEffect(() => {
    const listener = () => setMode(getAvatarHatMode());
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }, []);

  return mode;
}
