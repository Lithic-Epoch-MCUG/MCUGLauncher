import { useEffect, useState } from "react";

const ALWAYS_SHOW_TASKS_BTN_KEY = "mcugl.dev.alwaysShowTasksButton";
const listeners = new Set<() => void>();

/** 读取是否始终显示顶栏下载任务按钮（默认关闭：无任务时自动隐藏）。 */
export function isAlwaysShowTasksButton(): boolean {
  return window.localStorage.getItem(ALWAYS_SHOW_TASKS_BTN_KEY) === "1";
}

/** 更新是否始终显示顶栏下载任务按钮并通知所有订阅组件。 */
export function setAlwaysShowTasksButton(enabled: boolean): void {
  window.localStorage.setItem(ALWAYS_SHOW_TASKS_BTN_KEY, enabled ? "1" : "0");
  listeners.forEach((listener) => listener());
}

/** 订阅顶栏下载任务按钮常驻显示偏好。 */
export function useAlwaysShowTasksButton(): boolean {
  const [enabled, setEnabled] = useState<boolean>(isAlwaysShowTasksButton);

  useEffect(() => {
    const listener = () => setEnabled(isAlwaysShowTasksButton());
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }, []);

  return enabled;
}
