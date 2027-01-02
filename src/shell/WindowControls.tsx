import { useEffect, useState } from "react";
import { appWindow } from "../api/window";
import winCloseIcon from "../assets/icons/ui/win-close.svg";
import winMaximizeIcon from "../assets/icons/ui/win-maximize.svg";
import winMinimizeIcon from "../assets/icons/ui/win-minimize.svg";
import winRestoreIcon from "../assets/icons/ui/win-restore.svg";
import SvgIcon from "../components/SvgIcon";
import { useI18n } from "../i18n";
import {
  useWindowControlsStyle,
  type WindowControlsStyle,
} from "./windowControlsPreference";

/** 统一跟踪当前窗口的三键样式（跨窗口实时同步）、最大化状态与焦点状态。 */
export function useWindowChrome(): {
  style: WindowControlsStyle;
  maximized: boolean;
  focused: boolean;
} {
  const style = useWindowControlsStyle();
  const [maximized, setMaximized] = useState(false);
  const [focused, setFocused] = useState(
    () => typeof document === "undefined" || document.hasFocus(),
  );

  useEffect(() => {
    const onFocus = () => setFocused(true);
    const onBlur = () => setFocused(false);
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);

    let alive = true;
    let unlisten: (() => void) | undefined;
    const syncMaximized = () => {
      void appWindow.isMaximized().then((value) => {
        if (!alive) return;
        setMaximized(value);
        document.documentElement.dataset.windowMaximized = value ? "true" : "false";
      });
    };
    syncMaximized();
    void appWindow.onResized(syncMaximized).then((fn) => {
      if (alive) unlisten = fn;
      else fn();
    });

    return () => {
      alive = false;
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
      unlisten?.();
    };
  }, []);

  return { style, maximized, focused };
}

/** 标题栏拖拽区域通用事件（单击拖动、双击最大化/还原）。 */
export const windowDragProps = {
  "data-tauri-drag-region": true,
  onMouseDown: (event: React.MouseEvent) => {
    if (event.button === 0 && event.detail === 1) {
      void appWindow.startDragging();
    }
  },
  onDoubleClick: () => {
    void appWindow.toggleMaximize();
  },
} as const;

interface WindowControlsProps {
  style: WindowControlsStyle;
  maximized: boolean;
  focused: boolean;
}

/**
 * 全应用统一标题栏三键组件：
 * - `win`：右侧线性图标圆形按钮（最小化 / 最大化还原 / 关闭）
 * - `mac`：左侧纯几何扁平交通灯（无液态玻璃高光，12px 实心圆 + 悬停几何符号 + 失焦灰化）
 */
export function WindowControls({ style, maximized, focused }: WindowControlsProps) {
  const { t } = useI18n();

  if (style === "mac") {
    return (
      <div
        className={`shell-win-controls is-mac${focused ? "" : " is-unfocused"}`}
        aria-label={t("shell.windowControls")}
      >
        <button
          type="button"
          className="shell-mac-btn is-close"
          aria-label={t("shell.closeWindow")}
          onClick={() => void appWindow.close()}
        >
          <svg className="shell-mac-glyph" viewBox="0 0 12 12" aria-hidden="true">
            <path
              d="M3.5 3.5L8.5 8.5M8.5 3.5L3.5 8.5"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
            />
          </svg>
        </button>
        <button
          type="button"
          className="shell-mac-btn is-min"
          aria-label={t("shell.minimize")}
          onClick={() => void appWindow.minimize()}
        >
          <svg className="shell-mac-glyph" viewBox="0 0 12 12" aria-hidden="true">
            <path
              d="M2.8 6H9.2"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
            />
          </svg>
        </button>
        <button
          type="button"
          className="shell-mac-btn is-max"
          aria-label={maximized ? t("shell.restore") : t("shell.maximize")}
          onClick={() => void appWindow.toggleMaximize()}
        >
          <svg className="shell-mac-glyph" viewBox="0 0 12 12" aria-hidden="true">
            {maximized ? (
              <>
                <polygon points="5.4,5.4 2.4,5.4 5.4,2.4" fill="currentColor" />
                <polygon points="6.6,6.6 9.6,6.6 6.6,9.6" fill="currentColor" />
              </>
            ) : (
              <>
                <polygon points="3.1,3.1 7.2,3.1 3.1,7.2" fill="currentColor" />
                <polygon points="8.9,8.9 4.8,8.9 8.9,4.8" fill="currentColor" />
              </>
            )}
          </svg>
        </button>
      </div>
    );
  }

  return (
    <div className="shell-win-controls" aria-label={t("shell.windowControls")}>
      <button
        type="button"
        className="shell-win-btn"
        aria-label={t("shell.minimize")}
        onClick={() => void appWindow.minimize()}
      >
        <SvgIcon src={winMinimizeIcon} className="shell-win-icon" />
      </button>
      <button
        type="button"
        className="shell-win-btn"
        aria-label={maximized ? t("shell.restore") : t("shell.maximize")}
        onClick={() => void appWindow.toggleMaximize()}
      >
        <SvgIcon
          src={maximized ? winRestoreIcon : winMaximizeIcon}
          className="shell-win-icon"
        />
      </button>
      <button
        type="button"
        className="shell-win-btn is-close"
        aria-label={t("shell.closeWindow")}
        onClick={() => void appWindow.close()}
      >
        <SvgIcon src={winCloseIcon} className="shell-win-icon" />
      </button>
    </div>
  );
}
