import { useEffect, useState } from "react";

const SHOW_PLUGIN_DETAILS_KEY = "mcugl.dev.showPluginDetails";
const listeners = new Set<() => void>();

/** 读取插件列表是否显示详细技术信息（标识符、内核兼容版本等，默认关闭）。 */
export function isPluginDetailsShown(): boolean {
  return window.localStorage.getItem(SHOW_PLUGIN_DETAILS_KEY) === "1";
}

/** 更新插件详细信息显示开关并通知所有订阅组件。 */
export function setPluginDetailsShown(enabled: boolean): void {
  if (enabled) window.localStorage.setItem(SHOW_PLUGIN_DETAILS_KEY, "1");
  else window.localStorage.removeItem(SHOW_PLUGIN_DETAILS_KEY);
  listeners.forEach((listener) => listener());
}

/** 订阅插件列表详细信息显示开关。 */
export function usePluginDetailsShown(): boolean {
  const [enabled, setEnabled] = useState<boolean>(isPluginDetailsShown);

  useEffect(() => {
    const listener = () => setEnabled(isPluginDetailsShown());
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }, []);

  return enabled;
}
