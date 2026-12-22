import { Component, type ErrorInfo, type ReactNode } from "react";
import { translate } from "../i18n";

interface ErrorBoundaryProps {
  children: ReactNode;
}

interface ErrorBoundaryState {
  error: Error | null;
}

/** 顶层错误边界：捕获渲染异常或 HMR 状态失配，避免整窗静默白屏。 */
export default class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("[mcugl] 界面渲染异常：", error, info.componentStack);
  }

  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div
        style={{
          minHeight: "100vh",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          padding: 24,
          background: "var(--app-bg, #f4f5f7)",
          color: "var(--app-ink, #1e293b)",
        }}
      >
        <div
          style={{
            maxWidth: 460,
            width: "100%",
            padding: 24,
            borderRadius: 16,
            background: "var(--app-surface, #ffffff)",
            boxShadow: "0 16px 40px rgba(15, 23, 42, 0.12)",
            display: "grid",
            gap: 12,
          }}
        >
          <strong style={{ fontSize: 16 }}>{translate("errorBoundary.title")}</strong>
          <p style={{ margin: 0, fontSize: 13, color: "var(--app-muted, #64748b)", overflowWrap: "anywhere" }}>
            {this.state.error.message || String(this.state.error)}
          </p>
          <div style={{ display: "flex", gap: 8, justifyContent: "flex-end" }}>
            <button
              type="button"
              className="btn ghost"
              onClick={() => this.setState({ error: null })}
            >
              {translate("errorBoundary.retryRender")}
            </button>
            <button
              type="button"
              className="btn primary"
              onClick={() => window.location.reload()}
            >
              {translate("errorBoundary.reloadPage")}
            </button>
          </div>
        </div>
      </div>
    );
  }
}
