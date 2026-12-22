import { useState, type FormEvent } from "react";
import { addLoginSource, removeLoginSource, updateLoginSource } from "../api/commands/accounts";
import { AppInput } from "../components/AppInput";
import Modal from "../components/Modal";
import { LOGIN_SOURCES } from "../config/loginSources";
import { useI18n } from "../i18n";
import type { LoginSourceInfo } from "../types/launcher";

export type LoginSourceLibrary =
  | { status: "loading" }
  | { status: "error"; message: string }
  | { status: "ready"; sources: LoginSourceInfo[] };

type SourceInput = Parameters<typeof addLoginSource>[0];
type View =
  | { type: "list" }
  | { type: "add" }
  | { type: "rename"; source: LoginSourceInfo }
  | { type: "delete"; source: LoginSourceInfo };

const AUTH_LABELS = { yggdrasil: "Yggdrasil", oauth: "OAuth" } as const;
const OAUTH_FIELDS = ["clientId", "scope", "deviceCodePath", "tokenPath"] as const;

function isApiUrl(value: string): boolean {
  try {
    const url = new URL(value);
    return (url.protocol === "https:" || url.protocol === "http:")
      && Boolean(url.hostname) && !url.username && !url.password && !/[?#]/.test(url.href);
  } catch {
    return false;
  }
}

interface LoginSourceManagerProps {
  library: LoginSourceLibrary;
  onReload: () => void;
  onClose: () => void;
}

export default function LoginSourceManager({ library, onReload, onClose }: LoginSourceManagerProps) {
  const { t } = useI18n();
  const [view, setView] = useState<View>({ type: "list" });
  const [authType, setAuthType] = useState<SourceInput["authType"]>("yggdrasil");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");

  const changeView = (next: View) => {
    setMessage("");
    setView(next);
  };

  const save = async (operation: () => Promise<unknown>) => {
    if (busy) return;
    setBusy(true);
    setMessage("");
    try {
      await operation();
      onReload();
      changeView({ type: "list" });
    } catch (error) {
      setMessage(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  };

  const submitSource = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const name = String(data.get("name") ?? "").trim();
    const apiUrl = String(data.get("apiUrl") ?? "").trim();
    if (!name) {
      setMessage(t("account.sourceManager.nameRequired"));
      return;
    }
    if (!isApiUrl(apiUrl)) {
      setMessage(t("account.sourceManager.invalidApiUrl"));
      return;
    }
    const preset: NonNullable<SourceInput["preset"]> = {};
    if (authType === "oauth") {
      for (const field of OAUTH_FIELDS) {
        const value = String(data.get(field) ?? "").trim();
        if (value) preset[field] = value;
      }
    }
    void save(() => addLoginSource({
      name, apiUrl, authType, preset: Object.keys(preset).length > 0 ? preset : undefined,
    }));
  };

  if (view.type === "add") {
    return (
      <Modal
        key="add"
        title={t("account.sourceManager.addSource")}
        dismissOnEscape={!busy}
        onClose={() => changeView({ type: "list" })}
        footer={(close) => (
          <>
            <button type="button" className="btn ghost" disabled={busy} onClick={() => close()}>{t("common.cancel")}</button>
            <button type="submit" className="btn primary" form="login-source-form" disabled={busy}>
              {busy ? t("account.sourceManager.adding") : t("account.sourceManager.addBtn")}
            </button>
          </>
        )}
      >
        <form id="login-source-form" className="account-add-panel" onSubmit={submitSource} noValidate>
          <label className="account-add-field">
            <span className="account-add-label">{t("account.sourceManager.aliasOrName")}</span>
            <AppInput name="name" placeholder={t("account.sourceManager.aliasPlaceholder")} required autoFocus disabled={busy} />
          </label>
          <label className="account-add-field">
            <span className="account-add-label">{t("account.sourceManager.apiUrl")}</span>
            <AppInput name="apiUrl" type="url" placeholder="https://example.com/api" required disabled={busy} />
          </label>
          <fieldset className="login-source-types" disabled={busy}>
            <legend className="account-add-label">{t("account.sourceManager.type")}</legend>
            {(["yggdrasil", "oauth"] as const).map((type) => (
              <label key={type}>
                <input type="radio" name="authType" checked={authType === type} onChange={() => setAuthType(type)} />
                {AUTH_LABELS[type]}
              </label>
            ))}
          </fieldset>
          {authType === "oauth" && OAUTH_FIELDS.map((field) => (
            <label key={field} className="account-add-field">
              <span className="account-add-label">{t("account.sourceManager.optionalField", { field })}</span>
              <AppInput name={field} disabled={busy} />
            </label>
          ))}
          {message && <p className="status" role="alert">{message}</p>}
        </form>
      </Modal>
    );
  }

  if (view.type === "rename") {
    const { source } = view;
    const submitRename = (event: FormEvent<HTMLFormElement>) => {
      event.preventDefault();
      const data = new FormData(event.currentTarget);
      const name = String(data.get("name") ?? "").trim();
      if (!name) {
        setMessage(t("account.sourceManager.aliasRequired"));
        return;
      }
      void save(() => updateLoginSource({ id: source.id, name }));
    };
    return (
      <Modal
        key={`rename-${source.id}`}
        title={t("account.sourceManager.renameTitle")}
        width={420}
        dismissOnEscape={!busy}
        onClose={() => changeView({ type: "list" })}
        footer={(close) => (
          <>
            <button type="button" className="btn ghost" disabled={busy} onClick={() => close()}>{t("common.cancel")}</button>
            <button type="submit" className="btn primary" form="login-source-rename-form" disabled={busy}>
              {busy ? t("account.sourceManager.saving") : t("common.save")}
            </button>
          </>
        )}
      >
        <form id="login-source-rename-form" className="account-add-panel" onSubmit={submitRename} noValidate>
          <p className="muted" style={{ overflowWrap: "anywhere" }}>{source.apiUrl}</p>
          <label className="account-add-field">
            <span className="account-add-label">{t("account.sourceManager.aliasLabel")}</span>
            <AppInput name="name" defaultValue={source.name} placeholder={t("account.sourceManager.aliasInputPlaceholder")} required autoFocus disabled={busy} />
          </label>
          {message && <p className="status" role="alert">{message}</p>}
        </form>
      </Modal>
    );
  }

  if (view.type === "delete") {
    const { source } = view;
    return (
      <Modal
        key="delete"
        title={t("account.sourceManager.deleteTitle")}
        width={380}
        dismissOnEscape={!busy}
        onClose={() => changeView({ type: "list" })}
        footer={(close) => (
          <>
            <button type="button" className="btn ghost" disabled={busy} onClick={() => close()}>{t("common.cancel")}</button>
            <button
              type="button"
              className="btn account-delete-confirm"
              disabled={busy}
              onClick={() => void save(() => removeLoginSource(source.id))}
            >
              {busy ? t("account.deleteModal.deleting") : t("account.deleteModal.confirm")}
            </button>
          </>
        )}
      >
        <p className="account-delete-copy">{t("account.sourceManager.deleteConfirmBody", { name: source.name })}</p>
        {message && <p className="status" role="alert">{message}</p>}
      </Modal>
    );
  }

  const sources = library.status === "ready" ? library.sources : [];
  const missingPresets = LOGIN_SOURCES.filter((preset) => !sources.some((source) =>
    source.authType === preset.authType && source.apiUrl.replace(/\/+$/, "") === preset.apiUrl,
  ));
  const renderRow = (
    source: LoginSourceInfo,
    actions: { label: string; onClick: () => void }[],
  ) => (
    <li key={source.id} className="login-source-row">
      <div className="login-source-details">
        <strong>{source.name}</strong>
        <span className="muted">{AUTH_LABELS[source.authType]}</span>
        <span className="muted">{source.apiUrl}</span>
      </div>
      <div className="login-source-row-actions">
        {actions.map((action) => (
          <button
            key={action.label}
            type="button"
            className="btn ghost"
            aria-label={`${action.label} ${source.name}`}
            disabled={busy}
            onClick={action.onClick}
          >
            {action.label}
          </button>
        ))}
      </div>
    </li>
  );

  return (
    <Modal
      key="list"
      title={t("account.sourceManager.title")}
      width={560}
      dismissOnEscape={!busy}
      onClose={onClose}
      footer={(close) => (
        <>
          <button type="button" className="btn ghost" disabled={busy} onClick={() => close()}>{t("account.sourceManager.backToLogin")}</button>
          <button
            type="button"
            className="btn primary"
            disabled={busy || library.status !== "ready"}
            onClick={() => {
              setAuthType("yggdrasil");
              changeView({ type: "add" });
            }}
          >
            {t("account.sourceManager.addSource")}
          </button>
        </>
      )}
    >
      {library.status === "loading" && <p className="muted" role="status">{t("account.modal.loadingSources")}</p>}
      {library.status === "error" && (
        <div className="account-add-panel">
          <p className="status" role="alert">{t("account.modal.loadSourcesFailed", { message: library.message })}</p>
          <div className="account-add-actions">
            <button type="button" className="btn ghost" onClick={onReload}>{t("common.retry")}</button>
          </div>
        </div>
      )}
      {library.status === "ready" && (
        <>
          {sources.length === 0 ? <p className="muted">{t("account.sourceManager.empty")}</p> : (
            <ul className="login-source-list" aria-label={t("account.sourceManager.savedSourcesAria")}>
              {sources.map((source) => renderRow(source, [
                { label: t("account.sourceManager.renameAction"), onClick: () => changeView({ type: "rename", source }) },
                { label: t("common.delete"), onClick: () => changeView({ type: "delete", source }) },
              ]))}
            </ul>
          )}
          {missingPresets.length > 0 && (
            <section className="account-add-panel" aria-labelledby="login-source-presets">
              <h3 id="login-source-presets" className="account-add-label">{t("account.sourceManager.presetsTitle")}</h3>
              <ul className="login-source-list">
                {missingPresets.map((source) => renderRow(source, [
                  {
                    label: t("account.sourceManager.addAsSource"),
                    onClick: () => {
                      const { id: _id, name, apiUrl, authType, ...preset } = source;
                      void save(() => addLoginSource({ name, apiUrl, authType, preset }));
                    },
                  },
                ]))}
              </ul>
            </section>
          )}
        </>
      )}
      {message && <p className="status" role="alert">{message}</p>}
    </Modal>
  );
}
