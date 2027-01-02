import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./styles/fonts.css";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/components.css";
import "./styles/system.css";
import "./shell/Shell.css";
import { initThemePreference } from "./shell/themePreference";

initThemePreference();

// 禁用 WebView 原生浏览器右键菜单（保留文本输入框内的复制/粘贴右键与组件自定义右键菜单）
document.addEventListener("contextmenu", (event) => {
  const target = event.target;
  if (target instanceof HTMLElement) {
    const tag = target.tagName;
    if (
      tag === "INPUT"
      || tag === "TEXTAREA"
      || target.isContentEditable
      || target.closest('input, textarea, [contenteditable="true"]')
    ) {
      return;
    }
  }
  event.preventDefault();
});

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
