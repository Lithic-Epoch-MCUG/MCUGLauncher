import { useEffect, useState } from "react";
import {
  getMcugAccount,
  submitMcugAnnouncement,
  submitMcugQuote,
  submitMcugRecommendation,
  type McugAccountInfo,
} from "../../api/commands/mcugAuth";
import { appWindow, type CommunitySubmitWindowKind } from "../../api/window";
import { AppInput, AppSelect } from "../../components/AppInput";
import Field from "../../components/Field";
import { useI18n } from "../../i18n";
import { useToast } from "../../shell/toast";
import { isMcugAdminRole } from "../../state/mcugAccount";
import "./CommunitySubmitWindow.css";

function splitTags(raw: string): string[] {
  return raw
    .split(/[,，/\n]+/)
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
}

function parseInitialKind(): CommunitySubmitWindowKind {
  const raw = new URLSearchParams(window.location.search).get("community-submit");
  if (raw === "recommendation" || raw === "quote") return raw;
  return "announcement";
}

/** 独立子窗口：社区公告 / 群友推荐 / 群友语录投稿编辑器。 */
export function CommunitySubmitWindow() {
  const { t } = useI18n();
  const { notify } = useToast();

  const [kind, setKind] = useState<CommunitySubmitWindowKind>(parseInitialKind);
  const [user, setUser] = useState<McugAccountInfo | null>(null);
  const [loadingAccount, setLoadingAccount] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [errorMsg, setErrorMsg] = useState("");
  const [doneMsg, setDoneMsg] = useState("");
  const [publishNow, setPublishNow] = useState(false);

  // 公告字段
  const [annTitle, setAnnTitle] = useState("");
  const [annTag, setAnnTag] = useState("");
  const [annTagVariant, setAnnTagVariant] = useState("info");
  const [annSummary, setAnnSummary] = useState("");
  const [annContent, setAnnContent] = useState("");
  const [annServers, setAnnServers] = useState("");
  const [annImageUrl, setAnnImageUrl] = useState("");
  const [annExpiresAt, setAnnExpiresAt] = useState("");

  // 推荐字段
  const [recType, setRecType] = useState<"server" | "material" | "shader">("server");
  const [recName, setRecName] = useState("");
  const [recAuthor, setRecAuthor] = useState("");
  const [recDesc, setRecDesc] = useState("");
  const [recTags, setRecTags] = useState("");
  const [recVersion, setRecVersion] = useState("");
  const [recSize, setRecSize] = useState("");
  const [recUrl, setRecUrl] = useState("");

  // 语录字段
  const [quoteType, setQuoteType] = useState<"text" | "image">("text");
  const [quoteText, setQuoteText] = useState("");
  const [quoteAuthor, setQuoteAuthor] = useState("");
  const [quoteSource, setQuoteSource] = useState("");
  const [quoteImageUrl, setQuoteImageUrl] = useState("");

  useEffect(() => {
    const theme = new URLSearchParams(window.location.search).get("theme");
    if (theme === "dark" || theme === "light") {
      document.documentElement.dataset.theme = theme;
    }
    let alive = true;
    void getMcugAccount(false)
      .then((state) => {
        if (!alive) return;
        setUser(state.loggedIn ? state.user : null);
        if (state.user?.nickname) {
          setRecAuthor((prev) => prev || state.user!.nickname);
        }
      })
      .catch(() => undefined)
      .finally(() => {
        if (alive) setLoadingAccount(false);
      });
    return () => {
      alive = false;
    };
  }, []);

  const isAdmin = isMcugAdminRole(user?.role);

  const resetForm = () => {
    setDoneMsg("");
    setErrorMsg("");
    if (kind === "announcement") {
      setAnnTitle("");
      setAnnSummary("");
      setAnnContent("");
      setAnnServers("");
      setAnnImageUrl("");
      setAnnExpiresAt("");
    } else if (kind === "recommendation") {
      setRecName("");
      setRecDesc("");
      setRecTags("");
      setRecVersion("");
      setRecSize("");
      setRecUrl("");
    } else {
      setQuoteText("");
      setQuoteAuthor("");
      setQuoteSource("");
      setQuoteImageUrl("");
    }
  };

  const handleSubmit = async () => {
    if (submitting || !user) return;
    setErrorMsg("");
    setDoneMsg("");

    if (kind === "announcement") {
      if (!annTitle.trim()) {
        setErrorMsg(t("discover.submit.annTitleRequired"));
        return;
      }
      if (!annContent.trim()) {
        setErrorMsg(t("discover.submit.annContentRequired"));
        return;
      }
    } else if (kind === "recommendation") {
      if (!recName.trim()) {
        setErrorMsg(t("discover.submit.recNameRequired"));
        return;
      }
    } else if (!quoteText.trim()) {
      setErrorMsg(t("discover.submit.quoteTextRequired"));
      return;
    }

    setSubmitting(true);
    try {
      const result =
        kind === "announcement"
          ? await submitMcugAnnouncement({
              title: annTitle.trim(),
              content: annContent.trim(),
              ...(annSummary.trim() ? { summary: annSummary.trim() } : {}),
              ...(annTag.trim() ? { tag: annTag.trim() } : {}),
              ...(annTag.trim() ? { tagVariant: annTagVariant } : {}),
              ...(splitTags(annServers).length > 0 ? { servers: splitTags(annServers) } : {}),
              ...(annImageUrl.trim() ? { imageUrl: annImageUrl.trim() } : {}),
              ...(annExpiresAt.trim() ? { expiresAt: annExpiresAt.trim() } : {}),
              ...(isAdmin && publishNow ? { publishNow: true } : {}),
            })
          : kind === "recommendation"
            ? await submitMcugRecommendation({
                type: recType,
                name: recName.trim(),
                ...(recAuthor.trim() ? { author: recAuthor.trim() } : {}),
                ...(recDesc.trim() ? { description: recDesc.trim() } : {}),
                ...(splitTags(recTags).length > 0 ? { tags: splitTags(recTags) } : {}),
                ...(recVersion.trim() ? { version: recVersion.trim() } : {}),
                ...(recSize.trim() ? { size: recSize.trim() } : {}),
                ...(recUrl.trim() ? { url: recUrl.trim() } : {}),
                ...(isAdmin && publishNow ? { publishNow: true } : {}),
              })
            : await submitMcugQuote({
                type: quoteType,
                text: quoteText.trim(),
                ...(quoteAuthor.trim() ? { author: quoteAuthor.trim() } : {}),
                ...(quoteSource.trim() ? { source: quoteSource.trim() } : {}),
                ...(quoteImageUrl.trim() ? { imageUrl: quoteImageUrl.trim() } : {}),
                ...(isAdmin && publishNow ? { publishNow: true } : {}),
              });

      notify(result.message);
      setDoneMsg(result.message);
    } catch (error) {
      setErrorMsg(error instanceof Error ? error.message : String(error));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="submit-win">
      <header className="submit-win-header">
        <div className="submit-win-title-row">
          <h1 className="h2">{t("discover.submit.windowTitle")}</h1>
          {user ? <span className="submit-win-user">{user.nickname}</span> : null}
        </div>
        <div className="submit-win-tabs" role="tablist">
          {(["announcement", "recommendation", "quote"] as const).map((tab) => (
            <button
              key={tab}
              type="button"
              role="tab"
              aria-selected={kind === tab}
              className={`submit-win-tab${kind === tab ? " is-active" : ""}`}
              onClick={() => {
                setKind(tab);
                setErrorMsg("");
                setDoneMsg("");
              }}
            >
              {tab === "announcement"
                ? t("discover.sections.announcements")
                : tab === "recommendation"
                  ? t("discover.sections.recommendations")
                  : t("discover.submit.quoteTab")}
            </button>
          ))}
        </div>
      </header>

      <main className="submit-win-body">
        {loadingAccount ? (
          <div className="empty">{t("common.loading")}</div>
        ) : !user ? (
          <div className="empty">{t("discover.submit.loginRequired")}</div>
        ) : doneMsg ? (
          <div className="submit-win-done">
            <h2 className="h2">{t("discover.submit.doneTitle")}</h2>
            <p className="muted">{doneMsg}</p>
            <div className="submit-win-done-actions">
              <button type="button" className="btn ghost" onClick={resetForm}>
                {t("discover.submit.submitAnother")}
              </button>
              <button type="button" className="btn primary" onClick={() => void appWindow.close()}>
                {t("common.close")}
              </button>
            </div>
          </div>
        ) : (
          <div className="stack" style={{ gap: 12 }}>
            <p className="muted">{t("discover.submit.reviewHint")}</p>

            {kind === "announcement" ? (
              <>
                <Field label={t("discover.submit.annTitleLabel")}>
                  <AppInput
                    maxLength={120}
                    value={annTitle}
                    placeholder={t("discover.submit.annTitlePlaceholder")}
                    onChange={(event) => setAnnTitle(event.target.value)}
                  />
                </Field>

                <div className="submit-grid">
                  <Field label={t("discover.submit.annTagLabel")}>
                    <AppInput
                      maxLength={24}
                      value={annTag}
                      placeholder={t("discover.submit.annTagPlaceholder")}
                      onChange={(event) => setAnnTag(event.target.value)}
                    />
                  </Field>
                  <Field label={t("discover.submit.annTagVariantLabel")}>
                    <AppSelect
                      value={annTagVariant}
                      onChange={(event) => setAnnTagVariant(event.target.value)}
                    >
                      <option value="info">{t("discover.submit.variantInfo")}</option>
                      <option value="success">{t("discover.submit.variantSuccess")}</option>
                      <option value="warning">{t("discover.submit.variantWarning")}</option>
                      <option value="default">{t("discover.submit.variantDefault")}</option>
                    </AppSelect>
                  </Field>
                </div>

                <Field label={t("discover.submit.annSummaryLabel")}>
                  <AppInput
                    maxLength={200}
                    value={annSummary}
                    placeholder={t("discover.submit.annSummaryPlaceholder")}
                    onChange={(event) => setAnnSummary(event.target.value)}
                  />
                </Field>

                <Field label={t("discover.submit.annContentLabel")}>
                  <textarea
                    className="input submit-textarea"
                    rows={6}
                    value={annContent}
                    placeholder={t("discover.submit.annContentPlaceholder")}
                    onChange={(event) => setAnnContent(event.target.value)}
                  />
                </Field>

                <div className="submit-grid">
                  <Field label={t("discover.submit.annServersLabel")}>
                    <AppInput
                      value={annServers}
                      placeholder={t("discover.submit.commaSeparatedPlaceholder")}
                      onChange={(event) => setAnnServers(event.target.value)}
                    />
                  </Field>
                  <Field label={t("discover.submit.annExpiresLabel")}>
                    <AppInput
                      value={annExpiresAt}
                      placeholder="2027-01-31"
                      onChange={(event) => setAnnExpiresAt(event.target.value)}
                    />
                  </Field>
                </div>

                <Field label={t("discover.submit.imageUrlLabel")}>
                  <AppInput
                    value={annImageUrl}
                    placeholder="https://..."
                    onChange={(event) => setAnnImageUrl(event.target.value)}
                  />
                </Field>
              </>
            ) : null}

            {kind === "recommendation" ? (
              <>
                <div className="submit-grid">
                  <Field label={t("discover.submit.recTypeLabel")}>
                    <AppSelect
                      value={recType}
                      onChange={(event) =>
                        setRecType(event.target.value as "server" | "material" | "shader")
                      }
                    >
                      <option value="server">{t("discover.recommendations.typeServer")}</option>
                      <option value="material">{t("discover.recommendations.typeMaterial")}</option>
                      <option value="shader">{t("discover.recommendations.typeShader")}</option>
                    </AppSelect>
                  </Field>
                  <Field label={t("discover.submit.recNameLabel")}>
                    <AppInput
                      maxLength={80}
                      value={recName}
                      placeholder={t("discover.submit.recNamePlaceholder")}
                      onChange={(event) => setRecName(event.target.value)}
                    />
                  </Field>
                </div>

                <div className="submit-grid">
                  <Field label={t("discover.submit.authorLabel")}>
                    <AppInput
                      maxLength={40}
                      value={recAuthor}
                      placeholder={user.nickname || "MCUG"}
                      onChange={(event) => setRecAuthor(event.target.value)}
                    />
                  </Field>
                  <Field label={t("discover.submit.recTagsLabel")}>
                    <AppInput
                      value={recTags}
                      placeholder={t("discover.submit.commaSeparatedPlaceholder")}
                      onChange={(event) => setRecTags(event.target.value)}
                    />
                  </Field>
                </div>

                <div className="submit-grid">
                  <Field label={t("discover.submit.recVersionLabel")}>
                    <AppInput
                      value={recVersion}
                      placeholder="1.21.4"
                      onChange={(event) => setRecVersion(event.target.value)}
                    />
                  </Field>
                  <Field label={t("discover.submit.recSizeLabel")}>
                    <AppInput
                      value={recSize}
                      placeholder="12 MB"
                      onChange={(event) => setRecSize(event.target.value)}
                    />
                  </Field>
                </div>

                <Field label={t("discover.submit.recUrlLabel")}>
                  <AppInput
                    value={recUrl}
                    placeholder={
                      recType === "server" ? "play.mcug.cn" : "https://modrinth.com/..."
                    }
                    onChange={(event) => setRecUrl(event.target.value)}
                  />
                </Field>

                <Field label={t("discover.submit.recDescLabel")}>
                  <textarea
                    className="input submit-textarea"
                    rows={4}
                    value={recDesc}
                    placeholder={t("discover.submit.recDescPlaceholder")}
                    onChange={(event) => setRecDesc(event.target.value)}
                  />
                </Field>
              </>
            ) : null}

            {kind === "quote" ? (
              <>
                <Field label={t("discover.submit.quoteTypeLabel")}>
                  <AppSelect
                    value={quoteType}
                    onChange={(event) => setQuoteType(event.target.value as "text" | "image")}
                  >
                    <option value="text">{t("discover.submit.quoteTypeText")}</option>
                    <option value="image">{t("discover.submit.quoteTypeImage")}</option>
                  </AppSelect>
                </Field>

                <Field label={t("discover.submit.quoteTextLabel")}>
                  <textarea
                    className="input submit-textarea"
                    rows={4}
                    maxLength={300}
                    value={quoteText}
                    placeholder={t("discover.submit.quoteTextPlaceholder")}
                    onChange={(event) => setQuoteText(event.target.value)}
                  />
                </Field>

                <div className="submit-grid">
                  <Field label={t("discover.submit.quoteAuthorLabel")}>
                    <AppInput
                      maxLength={40}
                      value={quoteAuthor}
                      placeholder={t("discover.submit.quoteAuthorPlaceholder")}
                      onChange={(event) => setQuoteAuthor(event.target.value)}
                    />
                  </Field>
                  <Field label={t("discover.submit.quoteSourceLabel")}>
                    <AppInput
                      maxLength={60}
                      value={quoteSource}
                      placeholder={t("discover.submit.quoteSourcePlaceholder")}
                      onChange={(event) => setQuoteSource(event.target.value)}
                    />
                  </Field>
                </div>

                {quoteType === "image" ? (
                  <Field label={t("discover.submit.imageUrlLabel")}>
                    <AppInput
                      value={quoteImageUrl}
                      placeholder="https://..."
                      onChange={(event) => setQuoteImageUrl(event.target.value)}
                    />
                  </Field>
                ) : null}
              </>
            ) : null}

            {isAdmin ? (
              <label className="checkbox submit-publish-check">
                <input
                  type="checkbox"
                  checked={publishNow}
                  onChange={(event) => setPublishNow(event.target.checked)}
                />
                <span>{t("discover.submit.publishNowLabel")}</span>
              </label>
            ) : null}

            {errorMsg ? <p className="submit-win-error">{errorMsg}</p> : null}
          </div>
        )}
      </main>

      {!doneMsg ? (
        <footer className="submit-win-footer">
          <button
            type="button"
            className="btn ghost"
            disabled={submitting}
            onClick={() => void appWindow.close()}
          >
            {t("common.cancel")}
          </button>
          <button
            type="button"
            className="btn primary"
            disabled={submitting || !user}
            onClick={() => void handleSubmit()}
          >
            {submitting
              ? t("common.loading")
              : isAdmin && publishNow
                ? t("discover.submit.publishNowBtn")
                : t("discover.submit.submitBtn")}
          </button>
        </footer>
      ) : null}
    </div>
  );
}
