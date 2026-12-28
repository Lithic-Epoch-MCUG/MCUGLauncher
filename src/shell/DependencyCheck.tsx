import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { analyzeInstanceDependencies } from "../api/commands/launch";
import Modal from "../components/Modal";
import { useI18n } from "../i18n";
import type { DependencyReportInfo } from "../types/launcher";
import { useNavigation } from "./navigation";
import { useToast } from "./toast";
import "./DependencyCheck.css";

type Check = (id: string, name: string) => Promise<boolean>;
type Pending = { id: string; name: string; resolve: (accepted: boolean) => void };
type Result = { report: DependencyReportInfo; error?: never } | { error: string; report?: never };
const CheckContext = createContext<Check | null>(null);

export function useDependencyCheck() {
  const check = useContext(CheckContext);
  if (!check) throw new Error("DependencyCheckProvider missing");
  return check;
}

function normalizeReport(report: DependencyReportInfo): DependencyReportInfo {
  const issues = report.issues.flatMap((issue) => {
    const files = Array.from(new Set(issue.files));
    if (issue.kind === "duplicate" && files.length <= 1) {
      return [];
    }
    return [{ ...issue, files }];
  });
  return { ...report, issues };
}

async function inspect(id: string): Promise<Result> {
  try {
    return { report: normalizeReport(await analyzeInstanceDependencies(id)) };
  } catch (error) {
    return { error: error instanceof Error ? error.message : String(error) };
  }
}

export function DependencyCheckProvider({ children }: { children: ReactNode }) {
  const { t } = useI18n();
  const { notify } = useToast();
  const { openInstanceManager } = useNavigation();
  const pending = useRef<Pending | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const [busy, setBusy] = useState(false);
  const [changed, setChanged] = useState(false);

  const finish = useCallback((accepted: boolean) => {
    const current = pending.current;
    pending.current = null;
    setBusy(false);
    setResult(null);
    setChanged(false);
    current?.resolve(accepted);
  }, []);

  useEffect(() => () => {
    pending.current?.resolve(false);
    pending.current = null;
  }, []);

  // 在扫描返回前立即取消，避免弹窗淡出期间误启动。
  useEffect(() => {
    if (!busy && !result) return;
    const cancel = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      finish(false);
    };
    window.addEventListener("keydown", cancel, true);
    return () => window.removeEventListener("keydown", cancel, true);
  }, [busy, result, finish]);

  const check = useCallback<Check>((id, name) => {
    if (pending.current) return Promise.resolve(false);
    return new Promise<boolean>((resolve) => {
      const request = { id, name, resolve };
      pending.current = request;
      // 快速检查不闪现弹窗，较慢时允许取消本次启动。
      const timer = window.setTimeout(() => {
        if (pending.current === request) setBusy(true);
      }, 250);
      void inspect(id).then((next) => {
        window.clearTimeout(timer);
        if (pending.current !== request) return;
        if (next.report?.issues.length === 0) return finish(true);
        setBusy(false);
        setResult(next);
      });
    });
  }, [finish]);

  const current = pending.current;
  const proceed = async () => {
    if (!current || busy || !result) return;
    if (!result.report) return finish(true);
    setBusy(true);
    const next = await inspect(current.id);
    if (pending.current !== current) return;
    if (next.report?.issues.length === 0 || JSON.stringify(next) === JSON.stringify(result)) {
      finish(true);
    } else {
      setChanged(true);
      setResult(next);
      setBusy(false);
    }
  };

  const issues = result?.report?.issues ?? [];
  const errors = issues.filter((issue) => issue.severity === "error").length;
  const summary = result?.report
    ? t("instances.preflight.summary", {
        total: result.report.scannedMods,
        count: issues.length,
        errors,
        warnings: issues.length - errors,
      })
    : t("instances.preflight.failed");
  const rows = issues.map((issue) => {
    const level = t(`instances.preflight.${issue.severity}`);
    const detail = t(`instances.preflight.${issue.kind}`, {
      mod: issue.modId, dep: issue.dependencyId, version: issue.installedVersion,
      range: issue.requiredVersions.join(t("instances.preflight.or")) || "*",
    });
    const files = Array.from(new Set(issue.files));
    return { level, detail, files, severity: issue.severity };
  });
  const copy = async () => {
    const lines = rows.map((r) => `[${r.level}] ${r.detail}  ${r.files.join(", ")}`);
    try {
      await navigator.clipboard.writeText([current?.name, summary, result?.error, ...lines].filter(Boolean).join("\n"));
      notify(t("instances.preflight.copied"));
    } catch {
      notify(t("instances.preflight.copyFailed"));
    }
  };

  return (
    <CheckContext.Provider value={check}>
      {children}
      {current && (busy || result) && (
        <Modal dismissOnEscape={false} width={580} title={busy ? t("instances.preflight.checking") : t("instances.preflight.title")}
          onClose={() => finish(false)}
          footer={
            <div className="preflight-actions">
              {result && <button type="button" className="btn ghost" onClick={() => void copy()}>{t("instances.preflight.copy")}</button>}
              <button type="button" className="btn ghost" autoFocus onClick={() => finish(false)}>{t("common.cancel")}</button>
              {result && <>
                <button type="button" className="btn primary" onClick={() => {
                  finish(false);
                  openInstanceManager(current.id);
                }}>{t("instances.preflight.manage")}</button>
                <button type="button" className="btn ghost" disabled={busy} onClick={() => void proceed()}>{t("instances.preflight.proceed")}</button>
              </>}
            </div>
          }>
          <div className="preflight-heading">
            <strong>{current.name}</strong>
            {result && <span className="muted">{summary}</span>}
          </div>
          {changed && <p role="alert">{t("instances.preflight.changed")}</p>}
          {result?.error && <p className="preflight-error">{result.error}</p>}
          {rows.length > 0 && (
            <div className="preflight-issues" tabIndex={0}>
              {rows.map((row, index) => (
                <div className="preflight-issue" key={index}>
                  <strong className={row.severity === "error" ? "preflight-error" : "preflight-warning"}>{row.level}</strong>
                  <div className="preflight-issue-body">
                    <div>{row.detail}</div>
                    <div className="preflight-files muted">
                      {row.files.map((file) => <div key={file}>{file}</div>)}
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}
          {result && <p className="muted">{t("instances.preflight.risk")}</p>}
        </Modal>
      )}
    </CheckContext.Provider>
  );
}
