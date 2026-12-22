import { useEffect, useState } from "react";
import { getCachedJava, scanJava as scanJavaCommand } from "../api/commands/settings";
import { AppInput } from "./AppInput";
import Field from "./Field";
import Modal from "./Modal";
import { useI18n } from "../i18n";
import { cleanJavaPath, formatJavaLabel, useJavaArchShown } from "../shell/javaDisplayPreference";
import "./JavaPrompt.css";

interface JavaPromptProps {
  initial?: string;
  onCancel: () => void;
  onConfirm: (path: string) => void;
}

/**
 * 选择 Java 的弹层：可手填路径，也可扫描本机并直接使用扫描结果。
 * 原先独立「Java 管理」页里的扫描列表已并到这里。
 */
export default function JavaPrompt({ initial, onCancel, onConfirm }: JavaPromptProps) {
  const { t } = useI18n();
  const showJavaArch = useJavaArchShown();
  const [value, setValue] = useState(() => cleanJavaPath(initial ?? ""));
  const [items, setItems] = useState<Awaited<ReturnType<typeof scanJavaCommand>>>(
    () => getCachedJava() ?? [],
  );
  const [scanning, setScanning] = useState(false);
  const [message, setMessage] = useState(() => {
    const cached = getCachedJava();
    if (!cached) return "";
    return cached.length === 0 ? t("javaPrompt.notFound") : t("javaPrompt.foundCount", { count: cached.length });
  });

  const scan = async (refresh = false) => {
    setScanning(true);
    setMessage(refresh ? t("javaPrompt.rescanningMsg") : t("javaPrompt.readingMsg"));
    try {
      const found = await scanJavaCommand(refresh);
      setItems(found);
      setMessage(found.length === 0 ? t("javaPrompt.notFound") : t("javaPrompt.foundCount", { count: found.length }));
    } catch (error) {
      setMessage(error instanceof Error ? error.message : t("javaPrompt.scanFailed"));
    } finally {
      setScanning(false);
    }
  };

  // 打开弹层就优先读取缓存，避免列表空着或反复全盘扫描。
  useEffect(() => {
    void scan(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <Modal
      title={t("javaPrompt.title")}
      width={560}
      onClose={onCancel}
      footer={(close) => (
        <>
          <button type="button" className="btn ghost" onClick={() => close()}>
            {t("common.cancel")}
          </button>
          <button
            type="button"
            className="btn primary"
            disabled={value.trim().length === 0}
            onClick={() => close(() => onConfirm(value.trim()))}
          >
            {t("common.ok")}
          </button>
        </>
      )}
    >
      {(close) => (
        <div className="stack" style={{ gap: 12 }}>
          <Field label={t("javaPrompt.pathLabel")} hint={t("javaPrompt.pathHint")}>
            <AppInput
              placeholder={t("javaPrompt.pathPlaceholder")}
              value={value}
              autoFocus
              onChange={(event) => setValue(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" && value.trim().length > 0) {
                  close(() => onConfirm(value.trim()));
                }
              }}
            />
          </Field>

          <div className="row" style={{ gap: 8 }}>
            <button type="button" className="btn ghost" disabled={scanning} onClick={() => void scan(true)}>
              {scanning ? t("javaPrompt.scanning") : t("javaPrompt.rescan")}
            </button>
            <span className="muted">{message}</span>
          </div>

          <div className="stack java-prompt-results">
            <span className="field-label">{t("javaPrompt.resultsTitle")}</span>
            {items.length === 0 ? (
              <p className="muted">{scanning ? t("javaPrompt.searching") : t("javaPrompt.noResultsYet")}</p>
            ) : (
              <div className="section-group java-prompt-group">
                {items.map((item) => {
                  const displayPath = cleanJavaPath(item.path);
                  const selected = cleanJavaPath(value) === displayPath;
                  return (
                    <button
                      type="button"
                      key={item.path}
                      className={`section-item java-prompt-item${selected ? " selected" : ""}`}
                      onClick={() => setValue(displayPath)}
                    >
                      <div className="java-prompt-copy">
                        <span className="java-prompt-title">{formatJavaLabel(item, showJavaArch)}</span>
                        <span className="muted java-prompt-path">{displayPath}</span>
                        {item.error.length > 0 ? <span className="badge red">{item.error}</span> : null}
                      </div>
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      )}
    </Modal>
  );
}
