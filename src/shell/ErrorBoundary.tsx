import { Component, type ErrorInfo, type ReactNode } from "react";
import { I18nContext, translate } from "../i18n";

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
    const errorMessage = this.state.error.message || String(this.state.error);
    return (
      <I18nContext.Consumer>
        {(i18n) => {
          const t = i18n?.t ?? translate;
          return (
            <div
              style={{
                minHeight: "100vh",
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                padding: 24,
                background: "var(--app-bg)",
                color: "var(--app-ink)",
              }}
            >
              <div
                style={{
                  maxWidth: 460,
                  width: "100%",
                  padding: 24,
                  borderRadius: "var(--radius-card, 18px)",
                  border: "1px solid var(--app-line)",
                  background: "var(--app-card)",
                  boxShadow: "var(--shadow-dialog)",
                  display: "grid",
                  gap: 12,
                }}
              >
                <strong style={{ fontSize: 16, color: "var(--app-ink)" }}>
                  {t("errorBoundary.title")}
                </strong>
                <p style={{ margin: 0, fontSize: 13, color: "var(--app-ink-2)", overflowWrap: "anywhere" }}>
                  {errorMessage}
                </p>
                <div style={{ display: "flex", gap: 8, justifyContent: "flex-end" }}>
                  <button
                    type="button"
                    className="btn ghost"
                    onClick={() => this.setState({ error: null })}
                  >
                    {t("errorBoundary.retryRender")}
                  </button>
                  <button
                    type="button"
                    className="btn primary"
                    onClick={() => window.location.reload()}
                  >
                    {t("errorBoundary.reloadPage")}
                  </button>
                </div>
              </div>
            </div>
          );
        }}
      </I18nContext.Consumer>
    );
  }
}
