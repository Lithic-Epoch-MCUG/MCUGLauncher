import { useEffect, useRef, useState } from "react";
import {
  getMcugAccount,
  submitMcugAnnouncement,
  submitMcugQuote,
  submitMcugRecommendation,
  submitMcugServer,
  type McugAccountInfo,
} from "../../api/commands/mcugAuth";
import { openExternalUrl } from "../../api/shellBridge";
import {
  appWindow,
  listenCommunitySubmitKind,
  type CommunitySubmitWindowKind,
} from "../../api/window";
import appLogo from "../../assets/icons/app-logo.png";
import closeIcon from "../../assets/icons/ui/close.svg";
import jumpIcon from "../../assets/icons/ui/jump.svg";
import { AppInput } from "../../components/AppInput";
import FadeScrollbar from "../../components/FadeScrollbar";
import SvgIcon from "../../components/SvgIcon";
import { useI18n } from "../../i18n";
import { useToast } from "../../shell/toast";
import { useWindowChrome, WindowControls, windowDragProps } from "../../shell/WindowControls";
import { isMcugAdminRole } from "../../state/mcugAccount";
import { RichMarkdownEditor } from "./RichMarkdownEditor";
import "./CommunitySubmitWindow.css";

const SITE_ORIGIN = "https://www.mcug.cn";

const TAG_PRESETS: Array<{ label: string; variant: "red" | "blue" | "slate" }> = [
  { label: "通知", variant: "blue" },
  { label: "活动", variant: "red" },
  { label: "更新", variant: "blue" },
  { label: "维护", variant: "red" },
  { label: "招新", variant: "blue" },
  { label: "规章", variant: "slate" },
];

const SERVER_OPTIONS = [
  "全服",
  "Relief 服务器",
  "26.2 原版优化服",
  "香草纪元·食旅纪行",
  "校园复刻服",
];

const IMAGE_PRESETS = [
  { label: "无封面", value: "" },
  { label: "校园广场", value: `${SITE_ORIGIN}/res/2022-11-07_10.02.40.png` },
  { label: "建筑主景", value: `${SITE_ORIGIN}/bg.jpg` },
  { label: "社团夜景", value: `${SITE_ORIGIN}/res/2022-11-29_15.24.12.png` },
];

const EXPIRY_PRESETS = [
  { label: "长期", days: 0 },
  { label: "7天", days: 7 },
  { label: "30天", days: 30 },
  { label: "90天", days: 90 },
];

const RUN_STATUS_OPTIONS = [
  { value: "online", shortLabel: "运行中", dot: "emerald" },
  { value: "event", shortLabel: "活动服", dot: "amber" },
  { value: "maintenance", shortLabel: "维护中", dot: "amber-deep" },
  { value: "planned", shortLabel: "筹备中", dot: "muted" },
  { value: "archived", shortLabel: "已归档", dot: "muted" },
] as const;

const LOADER_PRESETS = ["原版", "Fabric", "Forge", "NeoForge", "混合/整合包"] as const;
const AUTH_PRESETS = ["正版验证", "正版、离线均可", "外置登录", "见服务器指南"] as const;
const REC_TYPE_OPTIONS = ["整合包", "模组", "服务器", "光影", "资源包", "地图", "其他"] as const;
const QUOTE_TYPE_OPTIONS = ["语录", "名场面", "开发手记", "社团梗", "其他"] as const;

function splitTags(raw: string): string[] {
  return raw
    .split(/[,，、/\s\n]+/)
    .map((s) => s.trim())
    .filter((s) => s.length > 0)
    .slice(0, 8);
}

function resolveSiteUrl(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";
  if (trimmed.startsWith("http://") || trimmed.startsWith("https://")) return trimmed;
  if (trimmed.startsWith("/")) return `${SITE_ORIGIN}${trimmed}`;
  return trimmed;
}

function parseInitialKind(): CommunitySubmitWindowKind {
  const raw = new URLSearchParams(window.location.search).get("community-submit");
  if (raw === "server" || raw === "recommendation" || raw === "quote") return raw;
  return "announcement";
}

function offsetDateStr(days: number): string {
  if (days <= 0) return "";
  return new Date(Date.now() + days * 86_400_000).toISOString().slice(0, 10);
}

/* ---------- Lucide 风格矢量图标（对齐 MCUG-Website） ---------- */

function MegaphoneIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="m3 11 18-5v12L3 14v-3z" />
      <path d="M11.6 16.8a3 3 0 1 1-5.8-1.6" />
    </svg>
  );
}

function ServerIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect width="20" height="8" x="2" y="2" rx="2" ry="2" />
      <rect width="20" height="8" x="2" y="14" rx="2" ry="2" />
      <line x1="6" x2="6.01" y1="6" y2="6" />
      <line x1="6" x2="6.01" y1="18" y2="18" />
    </svg>
  );
}

function SparklesIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z" />
      <path d="M20 3v4" />
      <path d="M22 5h-4" />
      <path d="M4 17v2" />
      <path d="M5 18H3" />
    </svg>
  );
}

function QuoteIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
      <path d="M8 12a2 2 0 0 0 2-2V8H8" />
      <path d="M14 12a2 2 0 0 0 2-2V8h-2" />
    </svg>
  );
}

function SendIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M14.536 21.686a.5.5 0 0 0 .937-.024l6.5-19a.496.496 0 0 0-.635-.635l-19 6.5a.5.5 0 0 0-.024.937l7.93 3.18a2 2 0 0 1 1.112 1.11z" />
      <path d="m21.854 2.147-10.94 10.939" />
    </svg>
  );
}

function CalendarIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M8 2v4" />
      <path d="M16 2v4" />
      <rect width="18" height="18" x="3" y="4" rx="2" />
      <path d="M3 10h18" />
    </svg>
  );
}

function ImagePlusIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M16 5h6" />
      <path d="M19 2v6" />
      <path d="M21 11.5V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h7.5" />
      <path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21" />
      <circle cx="9" cy="9" r="2" />
    </svg>
  );
}

function WrenchIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z" />
    </svg>
  );
}

function ShieldCheckIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z" />
      <path d="m9 12 2 2 4-4" />
    </svg>
  );
}

function GlobeIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <circle cx="12" cy="12" r="10" />
      <path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20" />
      <path d="M2 12h20" />
    </svg>
  );
}

function ArrowRightIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M5 12h14" />
      <path d="m12 5 7 7-7 7" />
    </svg>
  );
}

/** 独立自绘 Shell 子窗口：1:1 对齐 MCUG-Website 社团投稿（群公告 / 服务器 / 群友推荐 / 群友语录）。 */
export function CommunitySubmitWindow() {
  const { t } = useI18n();
  const { notify } = useToast();
  const { style: windowControlsStyle, maximized, focused: windowFocused } = useWindowChrome();

  const [kind, setKind] = useState<CommunitySubmitWindowKind>(parseInitialKind);
  const [user, setUser] = useState<McugAccountInfo | null>(null);
  const [loadingAccount, setLoadingAccount] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [errorMsg, setErrorMsg] = useState("");
  const [doneMsg, setDoneMsg] = useState("");
  const [publishNow, setPublishNow] = useState(true);

  // 1. 公告字段（对齐 AnnouncementsSubmitPanel + RichMarkdownEditor）
  const [annTitle, setAnnTitle] = useState("");
  const [annTag, setAnnTag] = useState("通知");
  const [annTagVariant, setAnnTagVariant] = useState<"red" | "blue" | "slate">("blue");
  const [annSummary, setAnnSummary] = useState("");
  const [annContent, setAnnContent] = useState("");
  const [annServers, setAnnServers] = useState<string[]>(["全服"]);
  const [annImageUrl, setAnnImageUrl] = useState("");
  const [annExpiresAt, setAnnExpiresAt] = useState("");
  const [annFeatured, setAnnFeatured] = useState(false);
  const annCoverInputRef = useRef<HTMLInputElement>(null);

  // 2. 服务器字段（对齐 ServersSubmitPanel）
  const [srvName, setSrvName] = useState("");
  const [srvVersion, setSrvVersion] = useState("");
  const [srvAddress, setSrvAddress] = useState("");
  const [srvAuth, setSrvAuth] = useState<string>("正版验证");
  const [srvLoader, setSrvLoader] = useState<string>("原版");
  const [srvClientInfo, setSrvClientInfo] = useState("");
  const [srvDownloadUrl, setSrvDownloadUrl] = useState("");
  const [srvSummary, setSrvSummary] = useState("");
  const [srvAudience, setSrvAudience] = useState("");
  const [srvNote, setSrvNote] = useState("");
  const [srvWikiSlug, setSrvWikiSlug] = useState("");
  const [srvRunStatus, setSrvRunStatus] = useState<string>("online");

  // 3. 推荐字段（对齐 RecommendationsSubmitPanel）
  const [recType, setRecType] = useState<string>("整合包");
  const [recName, setRecName] = useState("");
  const [recAuthor, setRecAuthor] = useState("");
  const [recDesc, setRecDesc] = useState("");
  const [recTags, setRecTags] = useState("");
  const [recVersion, setRecVersion] = useState("");
  const [recSize, setRecSize] = useState("");
  const [recUrl, setRecUrl] = useState("");

  // 4. 语录字段（对齐 QuotesSubmitPanel）
  const [quoteType, setQuoteType] = useState<string>("语录");
  const [quoteText, setQuoteText] = useState("");
  const [quoteAuthor, setQuoteAuthor] = useState("");
  const [quoteSource, setQuoteSource] = useState("");

  const scrollRef = useRef<HTMLDivElement>(null);
  const todayStr = new Date().toISOString().slice(0, 10);

  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    if (params.get("corners") === "custom") {
      document.documentElement.dataset.windowCorners = "custom";
    }

    let alive = true;
    let unlistenKind: (() => void) | undefined;

    void listenCommunitySubmitKind((nextKind) => {
      if (!alive) return;
      setKind(nextKind);
      setErrorMsg("");
      setDoneMsg("");
      scrollRef.current?.scrollTo({ top: 0 });
    }).then((fn) => {
      if (alive) unlistenKind = fn;
      else fn();
    });

    void getMcugAccount(false)
      .then((state) => {
        if (!alive) return;
        setUser(state.loggedIn ? state.user : null);
      })
      .catch(() => undefined)
      .finally(() => {
        if (alive) setLoadingAccount(false);
      });

    return () => {
      alive = false;
      unlistenKind?.();
    };
  }, []);

  const isAdmin = isMcugAdminRole(user?.role);

  const toggleServer = (name: string) => {
    setAnnServers((prev) => {
      if (name === "全服") return ["全服"];
      const withoutAll = prev.filter((s) => s !== "全服");
      if (withoutAll.includes(name)) {
        const next = withoutAll.filter((s) => s !== name);
        return next.length > 0 ? next : ["全服"];
      }
      return [...withoutAll, name];
    });
  };

  const focusCoverInput = () => {
    annCoverInputRef.current?.focus();
    annCoverInputRef.current?.scrollIntoView({ behavior: "smooth", block: "center" });
  };

  const resetForm = () => {
    setDoneMsg("");
    setErrorMsg("");
    if (kind === "announcement") {
      setAnnTitle("");
      setAnnTag("通知");
      setAnnTagVariant("blue");
      setAnnSummary("");
      setAnnContent("");
      setAnnServers(["全服"]);
      setAnnImageUrl("");
      setAnnExpiresAt("");
      setAnnFeatured(false);
    } else if (kind === "server") {
      setSrvName("");
      setSrvVersion("");
      setSrvAddress("");
      setSrvAuth("正版验证");
      setSrvLoader("原版");
      setSrvClientInfo("");
      setSrvDownloadUrl("");
      setSrvSummary("");
      setSrvAudience("");
      setSrvNote("");
      setSrvWikiSlug("");
      setSrvRunStatus("online");
    } else if (kind === "recommendation") {
      setRecType("整合包");
      setRecName("");
      setRecAuthor("");
      setRecDesc("");
      setRecTags("");
      setRecVersion("");
      setRecSize("");
      setRecUrl("");
    } else {
      setQuoteType("语录");
      setQuoteText("");
      setQuoteAuthor("");
      setQuoteSource("");
    }
  };

  const handleSubmit = async () => {
    if (submitting || !user) return;
    setErrorMsg("");
    setDoneMsg("");

    if (kind === "announcement") {
      if (annTitle.trim().length < 2) {
        setErrorMsg("请填写至少 2 个字的公告标题");
        return;
      }
      if (annContent.trim().length < 10) {
        setErrorMsg("请填写至少 10 个字的公告正文");
        return;
      }
    } else if (kind === "server") {
      if (srvName.trim().length < 2) {
        setErrorMsg("请填写至少 2 个字的服务器名称");
        return;
      }
      if (!srvVersion.trim()) {
        setErrorMsg("请填写游戏版本");
        return;
      }
      if (srvSummary.trim().length < 4) {
        setErrorMsg("请填写至少 4 个字的玩法简介");
        return;
      }
    } else if (kind === "recommendation") {
      if (!recName.trim()) {
        setErrorMsg(t("discover.submit.recNameRequired"));
        return;
      }
      if (recDesc.trim().length < 4) {
        setErrorMsg("请填写至少 4 个字的推荐理由或简介");
        return;
      }
    } else if (quoteText.trim().length < 2) {
      setErrorMsg("请填写至少 2 个字的语录内容");
      return;
    }

    setSubmitting(true);
    try {
      const resolvedCover = resolveSiteUrl(annImageUrl);
      const result =
        kind === "announcement"
          ? await submitMcugAnnouncement({
              title: annTitle.trim(),
              content: annContent.trim(),
              ...(annSummary.trim() ? { summary: annSummary.trim() } : {}),
              tag: annTag,
              tagVariant: annTagVariant,
              servers: annServers,
              ...(resolvedCover ? { imageUrl: resolvedCover } : {}),
              ...(annExpiresAt.trim() ? { expiresAt: annExpiresAt.trim() } : {}),
              ...(isAdmin && publishNow ? { publishNow: true, featured: annFeatured } : {}),
            })
          : kind === "server"
            ? await submitMcugServer({
                name: srvName.trim(),
                version: srvVersion.trim(),
                summary: srvSummary.trim(),
                ...(srvAddress.trim() ? { address: srvAddress.trim() } : {}),
                authentication: srvAuth,
                loader: srvLoader,
                ...(srvClientInfo.trim() ? { clientInfo: srvClientInfo.trim() } : {}),
                ...(srvDownloadUrl.trim() ? { downloadUrl: srvDownloadUrl.trim() } : {}),
                ...(srvAudience.trim() ? { audience: srvAudience.trim() } : {}),
                ...(srvNote.trim() ? { note: srvNote.trim() } : {}),
                ...(srvWikiSlug.trim() ? { wikiSlug: srvWikiSlug.trim() } : {}),
                runStatus: srvRunStatus,
                ...(isAdmin && publishNow ? { publishNow: true } : {}),
              })
            : kind === "recommendation"
              ? await submitMcugRecommendation({
                  type: recType,
                  name: recName.trim(),
                  ...(recAuthor.trim() ? { author: recAuthor.trim() } : {}),
                  description: recDesc.trim(),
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

  const openSubmissionsHistory = () => {
    const tab =
      kind === "announcement"
        ? "announcements"
        : kind === "server"
          ? "servers"
          : kind === "recommendation"
            ? "recommendations"
            : "quotes";
    void openExternalUrl(`${SITE_ORIGIN}/user/submissions?tab=${tab}`);
  };

  const resolvedCoverPreview = resolveSiteUrl(annImageUrl);
  const parsedRecTags = splitTags(recTags).slice(0, 6);
  const avatarInitial = (user?.nickname?.trim() || "M").slice(0, 1).toUpperCase();
  const activeRunStatus =
    RUN_STATUS_OPTIONS.find((opt) => opt.value === srvRunStatus) ?? RUN_STATUS_OPTIONS[0];

  const historyLabel =
    kind === "announcement"
      ? "查看我的投稿记录"
      : kind === "server"
        ? "查看我的服务器记录"
        : kind === "recommendation"
          ? "查看我的推荐记录"
          : "查看我的语录记录";

  const submitLabel =
    isAdmin && publishNow
      ? kind === "announcement"
        ? "立即发布公告"
        : kind === "server"
          ? "立即发布服务器"
          : kind === "recommendation"
            ? "立即发布推荐"
            : "立即发布语录"
      : t("discover.submit.submitBtn");

  return (
    <div className="shell submit-shell">
      {/* 与主窗口完全对齐的自绘全宽顶栏（三列栅格确保中间 Tab 在 Win / macOS 模式下均严格居中） */}
      <header className={`shell-topbar submit-topbar${windowControlsStyle === "mac" ? " is-mac-controls" : ""}`}>
        <div className="submit-topbar-left">
          {windowControlsStyle === "mac" ? (
            <>
              <WindowControls style="mac" maximized={maximized} focused={windowFocused} />
              <span className="submit-topbar-title" {...windowDragProps}>
                {t("discover.submit.windowTitle")}
              </span>
            </>
          ) : (
            <div className="submit-topbar-brand" {...windowDragProps}>
              <img className="shell-brand-icon" src={appLogo} alt="" aria-hidden="true" draggable={false} />
              <span className="submit-topbar-title">{t("discover.submit.windowTitle")}</span>
            </div>
          )}
          <div className="shell-drag-region submit-drag-spacer" {...windowDragProps} />
        </div>

        <div className="submit-win-tabs" role="tablist" aria-label={t("discover.submit.windowTitle")}>
          {(
            [
              ["announcement", t("discover.sections.announcements")],
              ["server", "服务器"],
              ["recommendation", t("discover.sections.recommendations")],
              ["quote", t("discover.submit.quoteTab")],
            ] as const
          ).map(([tab, label]) => (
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
                scrollRef.current?.scrollTo({ top: 0 });
              }}
            >
              {label}
            </button>
          ))}
        </div>

        <div className="submit-topbar-right">
          <div className="shell-drag-region submit-drag-spacer" {...windowDragProps} />
          <div className="shell-topbar-actions">
            {windowControlsStyle === "mac" ? (
              <div className="shell-brand is-mac-right" {...windowDragProps}>
                <img className="shell-brand-icon" src={appLogo} alt="" aria-hidden="true" draggable={false} />
              </div>
            ) : (
              <WindowControls style="win" maximized={maximized} focused={windowFocused} />
            )}
          </div>
        </div>
      </header>

      {/* 圆角内容宿主（与主窗口 .split-body 对齐） */}
      <div className="submit-shell-stage">
        <div className="fade-scroll-shell">
          <main ref={scrollRef} className="submit-win-scroll fade-scroll-target">
            {loadingAccount ? (
              <div className="submit-win-empty">{t("common.loading")}</div>
            ) : !user ? (
              <div className="submit-win-empty-card">
                <h2 className="h2">{t("discover.submit.loginRequired")}</h2>
                <p className="muted">
                  请先在启动器主窗口左下角登录 MCUG 社团账号，普通成员投稿经管理员审核通过后即刻上线。
                </p>
                <button type="button" className="btn primary" onClick={() => void appWindow.close()}>
                  {t("common.close")}
                </button>
              </div>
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
              <form
                autoComplete="off"
                className="submit-editorial-grid"
                onSubmit={(event) => {
                  event.preventDefault();
                  void handleSubmit();
                }}
              >
                {/* 左侧：MCUG-Website 1:1 所编即所得主画布 */}
                <div className="submit-canvas">
                  {kind === "announcement" ? (
                    <>
                      {resolvedCoverPreview ? (
                        <div className="submit-ann-hero">
                          <img
                            src={resolvedCoverPreview}
                            alt={annTitle || "公告封面预览"}
                            className="submit-ann-hero-img"
                          />
                          <div className="submit-ann-hero-scrim" aria-hidden="true" />
                          <div className="submit-ann-hero-actions">
                            <button
                              type="button"
                              className="submit-ann-hero-replace"
                              onClick={focusCoverInput}
                            >
                              <ImagePlusIcon className="submit-ann-hero-replace-ico" />
                              <span>更换封面</span>
                            </button>
                            <button
                              type="button"
                              className="submit-ann-hero-remove"
                              aria-label="移除封面图"
                              data-tip="移除封面图"
                              onClick={() => setAnnImageUrl("")}
                            >
                              <SvgIcon src={closeIcon} className="submit-ann-hero-remove-icon" />
                            </button>
                          </div>
                          <div className="submit-ann-hero-overlay">
                            <div className="submit-ann-hero-badges">
                              <span className="submit-hero-pill is-strong">{annTag}</span>
                              {annServers.map((srv) => (
                                <span key={srv} className="submit-hero-pill">
                                  适用：{srv}
                                </span>
                              ))}
                            </div>
                            <input
                              type="text"
                              name="announcement_title_editor"
                              autoComplete="off"
                              className="submit-ann-hero-title"
                              value={annTitle}
                              maxLength={80}
                              placeholder="在此输入公告标题..."
                              onChange={(event) => setAnnTitle(event.target.value)}
                            />
                            <div className="submit-ann-hero-meta">
                              <span className="submit-meta-author">
                                {user.avatarUrl ? (
                                  <img src={user.avatarUrl} alt={user.nickname} className="submit-meta-avatar is-hero" />
                                ) : (
                                  <span className="submit-meta-avatar-fallback is-hero">{avatarInitial}</span>
                                )}
                                <span>{user.nickname}</span>
                              </span>
                              <span className="submit-meta-dot">·</span>
                              <span className="submit-meta-date">
                                <CalendarIcon className="submit-meta-cal" />
                                <span>发布于 {todayStr}</span>
                              </span>
                              {annExpiresAt ? (
                                <span className="submit-meta-mono is-dim">有效期至 {annExpiresAt}</span>
                              ) : null}
                            </div>
                          </div>
                        </div>
                      ) : (
                        <div className="submit-ann-plain-head">
                          <div>
                            <button
                              type="button"
                              className="submit-add-cover-pill"
                              onClick={focusCoverInput}
                            >
                              <ImagePlusIcon className="submit-add-cover-icon" />
                              <span>添加封面图</span>
                            </button>
                          </div>

                          <input
                            type="text"
                            name="announcement_title_editor"
                            autoComplete="off"
                            className="submit-ann-plain-title"
                            value={annTitle}
                            maxLength={80}
                            placeholder="在此输入公告标题..."
                            onChange={(event) => setAnnTitle(event.target.value)}
                          />

                          <div className="submit-ann-plain-meta">
                            <span className={`submit-tag-soft is-${annTagVariant}`}>{annTag}</span>
                            {annServers.map((srv) => (
                              <span key={srv} className="submit-server-badge">
                                适用：{srv}
                              </span>
                            ))}
                            <span className="submit-meta-author">
                              {user.avatarUrl ? (
                                <img src={user.avatarUrl} alt={user.nickname} className="submit-meta-avatar" />
                              ) : (
                                <span className="submit-meta-avatar-fallback">{avatarInitial}</span>
                              )}
                              <span>{user.nickname}</span>
                            </span>
                            <span className="submit-meta-date">
                              <CalendarIcon className="submit-meta-cal" />
                              <span>{todayStr}</span>
                            </span>
                            {annExpiresAt ? (
                              <span className="submit-meta-mono is-dim">有效期至 {annExpiresAt}</span>
                            ) : null}
                          </div>
                        </div>
                      )}

                      {/* 官网同款：Tiptap Word 风格真所见即所得编辑器 + Markdown 源码切换 */}
                      <RichMarkdownEditor value={annContent} onChange={setAnnContent} />
                    </>
                  ) : null}

                  {kind === "server" ? (
                    <>
                      <section className="submit-canvas-section">
                        <p className="submit-canvas-kicker">实时卡片效果（与官网首页展示一致）</p>
                        <div className="submit-tonal-card submit-live-card">
                          <div className="submit-live-card-head">
                            <div className="submit-live-title-wrap">
                              <ServerIcon className="submit-live-icon" />
                              <input
                                type="text"
                                name="server_name_editor"
                                autoComplete="off"
                                className="submit-live-title-input"
                                maxLength={50}
                                value={srvName}
                                placeholder="在此输入服务器名称（如：地大元镜生存服）..."
                                onChange={(event) => setSrvName(event.target.value)}
                              />
                            </div>
                            <span className="submit-status-pill-white">
                              <span className={`submit-status-dot is-${activeRunStatus.dot}`} />
                              <span>{activeRunStatus.shortLabel}</span>
                            </span>
                          </div>

                          <textarea
                            className="submit-live-desc-input"
                            rows={2}
                            maxLength={200}
                            value={srvSummary}
                            placeholder="在此输入一句话玩法简介，让萌新一眼看懂你的服务器特色..."
                            onChange={(event) => setSrvSummary(event.target.value)}
                          />

                          <div className="submit-live-card-foot">
                            <div className="submit-rec-chips">
                              <span className="submit-chip-white is-mono is-strong">
                                {srvVersion.trim() || "版本未填"}
                              </span>
                              <span className="submit-chip-white is-with-icon">
                                <WrenchIcon className="submit-chip-ico" />
                                <span>{srvLoader || "原版"}</span>
                              </span>
                              <span className="submit-chip-white is-with-icon">
                                <ShieldCheckIcon className="submit-chip-ico" />
                                <span>{srvAuth || "正版验证"}</span>
                              </span>
                              {srvAddress.trim() ? (
                                <span className="submit-chip-white is-with-icon is-mono">
                                  <GlobeIcon className="submit-chip-ico" />
                                  <span>{srvAddress.trim()}</span>
                                </span>
                              ) : null}
                            </div>
                            <span className="submit-srv-detail-hint">
                              <span>查看详情</span>
                              <ArrowRightIcon className="submit-detail-arrow" />
                            </span>
                          </div>
                        </div>
                      </section>

                      <section className="submit-tonal-card submit-meta-panel">
                        <h3 className="submit-panel-title">连接与详细说明</h3>
                        <div className="submit-two-col">
                          <label className="submit-field">
                            <span className="submit-field-label">游戏版本 *</span>
                            <AppInput
                              className="submit-white-input is-mono"
                              maxLength={32}
                              value={srvVersion}
                              placeholder="如：1.21.4 / 1.20.1 Fabric"
                              onChange={(event) => setSrvVersion(event.target.value)}
                            />
                          </label>
                          <label className="submit-field">
                            <span className="submit-field-label">连接地址 / 端口（可选）</span>
                            <AppInput
                              className="submit-white-input is-mono"
                              maxLength={120}
                              value={srvAddress}
                              placeholder="如：play.mcug.cn 或留空提示进群获取"
                              onChange={(event) => setSrvAddress(event.target.value)}
                            />
                          </label>
                          <label className="submit-field">
                            <span className="submit-field-label">客户端 / 整合包说明（可选）</span>
                            <AppInput
                              className="submit-white-input"
                              maxLength={200}
                              value={srvClientInfo}
                              placeholder="如：需安装指定整合包或原版直连"
                              onChange={(event) => setSrvClientInfo(event.target.value)}
                            />
                          </label>
                          <label className="submit-field">
                            <span className="submit-field-label">整合包下载链接（可选）</span>
                            <AppInput
                              className="submit-white-input"
                              maxLength={400}
                              value={srvDownloadUrl}
                              placeholder="https://..."
                              onChange={(event) => setSrvDownloadUrl(event.target.value)}
                            />
                          </label>
                          <label className="submit-field">
                            <span className="submit-field-label">适合人群（可选）</span>
                            <AppInput
                              className="submit-white-input"
                              maxLength={120}
                              value={srvAudience}
                              placeholder="如：建筑党、生电玩家、养老萌新"
                              onChange={(event) => setSrvAudience(event.target.value)}
                            />
                          </label>
                          <label className="submit-field">
                            <span className="submit-field-label">关联 Wiki 词条名（可选）</span>
                            <AppInput
                              className="submit-white-input"
                              maxLength={80}
                              value={srvWikiSlug}
                              placeholder="留空默认跳转到服务器列表"
                              onChange={(event) => setSrvWikiSlug(event.target.value)}
                            />
                          </label>
                        </div>
                        <label className="submit-field">
                          <span className="submit-field-label">补充备注（可选）</span>
                          <textarea
                            className="submit-white-textarea-field"
                            rows={3}
                            maxLength={200}
                            value={srvNote}
                            placeholder="如白名单申请方式、QQ 群号、开服时间段等"
                            onChange={(event) => setSrvNote(event.target.value)}
                          />
                        </label>
                      </section>
                    </>
                  ) : null}

                  {kind === "recommendation" ? (
                    <>
                      <section className="submit-canvas-section">
                        <p className="submit-canvas-kicker">
                          实时推荐卡片预览（同步至个人主页与 MCUGLauncher）
                        </p>
                        <div className="submit-tonal-card submit-live-card">
                          <div className="submit-live-card-head">
                            <div className="submit-live-title-wrap">
                              <SparklesIcon className="submit-live-icon" />
                              <input
                                type="text"
                                name="rec_name_editor"
                                autoComplete="off"
                                className="submit-live-title-input"
                                maxLength={60}
                                value={recName}
                                placeholder="在此输入推荐项目名称（如：Create 机械动力整合包）..."
                                onChange={(event) => setRecName(event.target.value)}
                              />
                            </div>
                            <span className="submit-rec-type-pill">{recType}</span>
                          </div>

                          <textarea
                            className="submit-live-desc-input"
                            rows={4}
                            maxLength={400}
                            value={recDesc}
                            placeholder="写下你的推荐理由、核心亮点或避坑提示..."
                            onChange={(event) => setRecDesc(event.target.value)}
                          />

                          <div className="submit-live-card-foot">
                            <div className="submit-rec-chips">
                              {recVersion.trim() ? (
                                <span className="submit-chip-white is-mono">{recVersion.trim()}</span>
                              ) : null}
                              {recSize.trim() ? (
                                <span className="submit-chip-white is-mono">{recSize.trim()}</span>
                              ) : null}
                              {recAuthor.trim() ? (
                                <span className="submit-chip-white">作者：{recAuthor.trim()}</span>
                              ) : null}
                              {parsedRecTags.map((tag) => (
                                <span key={tag} className="submit-chip-white">
                                  #{tag}
                                </span>
                              ))}
                            </div>
                            {recUrl.trim() ? (
                              <span className="submit-rec-link-hint">
                                <span>资源链接</span>
                                <SvgIcon src={jumpIcon} className="submit-inline-jump" />
                              </span>
                            ) : null}
                          </div>
                        </div>
                      </section>

                      <section className="submit-tonal-card submit-meta-panel">
                        <h3 className="submit-panel-title">补充信息（可选）</h3>
                        <div className="submit-two-col">
                          <label className="submit-field">
                            <span className="submit-field-label">原作者 / 团队</span>
                            <AppInput
                              className="submit-white-input"
                              maxLength={40}
                              value={recAuthor}
                              placeholder="如：Modrinth / CurseForge 作者名"
                              onChange={(event) => setRecAuthor(event.target.value)}
                            />
                          </label>
                          <label className="submit-field">
                            <span className="submit-field-label">适配版本</span>
                            <AppInput
                              className="submit-white-input is-mono"
                              value={recVersion}
                              placeholder="如：1.20.1 / 1.21.4"
                              onChange={(event) => setRecVersion(event.target.value)}
                            />
                          </label>
                          <label className="submit-field">
                            <span className="submit-field-label">文件体积</span>
                            <AppInput
                              className="submit-white-input is-mono"
                              value={recSize}
                              placeholder="如：120 MB"
                              onChange={(event) => setRecSize(event.target.value)}
                            />
                          </label>
                          <label className="submit-field">
                            <span className="submit-field-label">标签（逗号分隔）</span>
                            <AppInput
                              className="submit-white-input"
                              value={recTags}
                              placeholder="如：生电, 优化, 建筑"
                              onChange={(event) => setRecTags(event.target.value)}
                            />
                          </label>
                        </div>
                        <label className="submit-field">
                          <span className="submit-field-label">下载 / 主页链接</span>
                          <AppInput
                            className="submit-white-input"
                            value={recUrl}
                            placeholder={recType === "服务器" ? "play.mcug.cn" : "https://modrinth.com/..."}
                            onChange={(event) => setRecUrl(event.target.value)}
                          />
                        </label>
                      </section>
                    </>
                  ) : null}

                  {kind === "quote" ? (
                    <>
                      <section className="submit-canvas-section">
                        <p className="submit-canvas-kicker">
                          语录卡片所编即所得（同步至 MCUGLauncher 每日语录）
                        </p>
                        <div className="submit-tonal-card submit-quote-canvas">
                          <div className="submit-quote-head">
                            <span className="submit-quote-type-pill">
                              <QuoteIcon className="submit-quote-pill-ico" />
                              <span>{quoteType}</span>
                            </span>
                            <span className="submit-quote-count">{quoteText.length} / 300</span>
                          </div>

                          <div className="submit-quote-body">
                            <span className="submit-quote-mark" aria-hidden="true">
                              “
                            </span>
                            <textarea
                              className="submit-quote-textarea"
                              rows={4}
                              maxLength={300}
                              value={quoteText}
                              placeholder="在此直接输入群友金句、名场面或开发手记..."
                              onChange={(event) => setQuoteText(event.target.value)}
                            />
                          </div>

                          <div className="submit-quote-foot">
                            <span>—</span>
                            <span className="submit-quote-author">
                              {quoteAuthor.trim() || "匿名群友"}
                            </span>
                            {quoteSource.trim() ? (
                              <>
                                <span className="submit-meta-dot">·</span>
                                <span className="submit-quote-source">{quoteSource.trim()}</span>
                              </>
                            ) : null}
                          </div>
                        </div>
                      </section>

                      <section className="submit-tonal-card submit-two-col">
                        <label className="submit-field">
                          <span className="submit-field-label">发言人（可选）</span>
                          <AppInput
                            className="submit-white-input"
                            maxLength={40}
                            value={quoteAuthor}
                            placeholder="如：某位不愿透露姓名的服主"
                            onChange={(event) => setQuoteAuthor(event.target.value)}
                          />
                        </label>
                        <label className="submit-field">
                          <span className="submit-field-label">出处 / 场景（可选）</span>
                          <AppInput
                            className="submit-white-input"
                            maxLength={60}
                            value={quoteSource}
                            placeholder="如：社团 QQ 群 / 周目开荒夜"
                            onChange={(event) => setQuoteSource(event.target.value)}
                          />
                        </label>
                      </section>
                    </>
                  ) : null}
                </div>

                {/* 右侧：MCUG-Website 1:1 淡灰属性与发布侧栏 */}
                <aside className="submit-rail">
                  <div className="submit-tonal-card submit-rail-card">
                    <div className="submit-rail-head">
                      <span className="submit-rail-title-wrap">
                        {kind === "announcement" ? (
                          <MegaphoneIcon className="submit-rail-title-ico" />
                        ) : kind === "server" ? (
                          <ServerIcon className="submit-rail-title-ico" />
                        ) : kind === "recommendation" ? (
                          <SparklesIcon className="submit-rail-title-ico" />
                        ) : (
                          <QuoteIcon className="submit-rail-title-ico" />
                        )}
                        <span className="submit-rail-title">发布设置</span>
                      </span>
                    </div>

                    {isAdmin ? (
                      <div className="submit-rail-check-box">
                        <label className="submit-rail-check">
                          <input
                            type="checkbox"
                            checked={publishNow}
                            onChange={(event) => setPublishNow(event.target.checked)}
                          />
                          <span>管理员直发（立即上线）</span>
                        </label>
                        {kind === "announcement" && publishNow ? (
                          <label className="submit-rail-check is-sub is-red-check">
                            <input
                              type="checkbox"
                              checked={annFeatured}
                              onChange={(event) => setAnnFeatured(event.target.checked)}
                            />
                            <span>设为首页置顶公告</span>
                          </label>
                        ) : null}
                      </div>
                    ) : (
                      <p className="submit-rail-note">{t("discover.submit.reviewHint")}</p>
                    )}

                    {errorMsg ? <p className="submit-win-error">{errorMsg}</p> : null}

                    <button
                      type="submit"
                      className="submit-rail-submit-btn"
                      disabled={submitting}
                    >
                      <SendIcon className="submit-send-ico" />
                      <span>{submitting ? t("common.loading") : submitLabel}</span>
                    </button>

                    <button
                      type="button"
                      className="submit-rail-history"
                      onClick={openSubmissionsHistory}
                    >
                      <span>{historyLabel}</span>
                      <SvgIcon src={jumpIcon} className="submit-inline-jump" />
                    </button>
                  </div>

                  {kind === "announcement" ? (
                    <div className="submit-tonal-card submit-rail-card">
                      <div className="submit-rail-block">
                        <span className="submit-rail-label">分类标签</span>
                        <div className="submit-pill-group">
                          {TAG_PRESETS.map((opt) => {
                            const active = annTag === opt.label;
                            return (
                              <button
                                key={opt.label}
                                type="button"
                                className={`submit-pill${active ? ` is-active is-${opt.variant}` : ""}`}
                                onClick={() => {
                                  setAnnTag(opt.label);
                                  setAnnTagVariant(opt.variant);
                                }}
                              >
                                {opt.label}
                              </button>
                            );
                          })}
                        </div>
                      </div>

                      <div className="submit-rail-block">
                        <span className="submit-rail-label">适用服务器</span>
                        <div className="submit-pill-group">
                          {SERVER_OPTIONS.map((srv) => {
                            const active = annServers.includes(srv);
                            return (
                              <button
                                key={srv}
                                type="button"
                                className={`submit-pill${active ? " is-soft-active" : ""}`}
                                onClick={() => toggleServer(srv)}
                              >
                                {srv}
                              </button>
                            );
                          })}
                        </div>
                      </div>

                      <div className="submit-rail-block">
                        <span className="submit-rail-label">封面图</span>
                        <div className="submit-cover-input-row">
                          <AppInput
                            ref={annCoverInputRef}
                            className="submit-white-input is-compact"
                            value={annImageUrl}
                            placeholder="粘贴封面图链接或选下方预设"
                            onChange={(event) => setAnnImageUrl(event.target.value)}
                          />
                          {annImageUrl.trim() ? (
                            <button
                              type="button"
                              className="submit-cover-clear-btn"
                              aria-label="清空封面图"
                              data-tip="清空封面图"
                              onClick={() => setAnnImageUrl("")}
                            >
                              <SvgIcon src={closeIcon} className="submit-cover-clear-ico" />
                            </button>
                          ) : null}
                        </div>
                        <div className="submit-pill-group">
                          {IMAGE_PRESETS.map((preset) => (
                            <button
                              key={preset.label}
                              type="button"
                              className={`submit-pill is-small${annImageUrl === preset.value ? " is-dark-active" : ""}`}
                              onClick={() => setAnnImageUrl(preset.value)}
                            >
                              {preset.label}
                            </button>
                          ))}
                        </div>
                      </div>

                      <div className="submit-rail-block">
                        <span className="submit-rail-label">有效期至（可选）</span>
                        <AppInput
                          type="date"
                          className="submit-white-input is-compact is-mono is-date"
                          value={annExpiresAt}
                          onChange={(event) => setAnnExpiresAt(event.target.value)}
                        />
                        <div className="submit-pill-group">
                          {EXPIRY_PRESETS.map((opt) => {
                            const target = offsetDateStr(opt.days);
                            const active = opt.days === 0 ? !annExpiresAt : annExpiresAt === target;
                            return (
                              <button
                                key={opt.label}
                                type="button"
                                className={`submit-pill is-small${active ? " is-dark-active" : ""}`}
                                onClick={() => setAnnExpiresAt(target)}
                              >
                                {opt.label}
                              </button>
                            );
                          })}
                        </div>
                      </div>

                      <div className="submit-rail-block">
                        <span className="submit-rail-label">公告摘要（可选）</span>
                        <textarea
                          className="submit-rail-summary"
                          rows={3}
                          maxLength={200}
                          value={annSummary}
                          placeholder="留空自动从正文截取，展示在首页与列表卡片中"
                          onChange={(event) => setAnnSummary(event.target.value)}
                        />
                      </div>
                    </div>
                  ) : null}

                  {kind === "server" ? (
                    <div className="submit-tonal-card submit-rail-card">
                      <div className="submit-rail-block">
                        <span className="submit-rail-label">运行状态</span>
                        <div className="submit-pill-group">
                          {RUN_STATUS_OPTIONS.map((opt) => (
                            <button
                              key={opt.value}
                              type="button"
                              className={`submit-pill${srvRunStatus === opt.value ? " is-active is-blue" : ""}`}
                              onClick={() => setSrvRunStatus(opt.value)}
                            >
                              {opt.shortLabel}
                            </button>
                          ))}
                        </div>
                      </div>

                      <div className="submit-rail-block">
                        <span className="submit-rail-label">加载器</span>
                        <div className="submit-pill-group">
                          {LOADER_PRESETS.map((opt) => (
                            <button
                              key={opt}
                              type="button"
                              className={`submit-pill${srvLoader === opt ? " is-dark-active" : ""}`}
                              onClick={() => setSrvLoader(opt)}
                            >
                              {opt}
                            </button>
                          ))}
                        </div>
                      </div>

                      <div className="submit-rail-block">
                        <span className="submit-rail-label">认证方式</span>
                        <div className="submit-pill-group">
                          {AUTH_PRESETS.map((opt) => (
                            <button
                              key={opt}
                              type="button"
                              className={`submit-pill${srvAuth === opt ? " is-dark-active" : ""}`}
                              onClick={() => setSrvAuth(opt)}
                            >
                              {opt}
                            </button>
                          ))}
                        </div>
                      </div>
                    </div>
                  ) : null}

                  {kind === "recommendation" ? (
                    <div className="submit-tonal-card submit-rail-card">
                      <div className="submit-rail-block">
                        <span className="submit-rail-label">推荐分类</span>
                        <div className="submit-pill-group">
                          {REC_TYPE_OPTIONS.map((opt) => (
                            <button
                              key={opt}
                              type="button"
                              className={`submit-pill${recType === opt ? " is-active is-blue" : ""}`}
                              onClick={() => setRecType(opt)}
                            >
                              {opt}
                            </button>
                          ))}
                        </div>
                      </div>
                    </div>
                  ) : null}

                  {kind === "quote" ? (
                    <div className="submit-tonal-card submit-rail-card">
                      <div className="submit-rail-block">
                        <span className="submit-rail-label">语录分类</span>
                        <div className="submit-pill-group">
                          {QUOTE_TYPE_OPTIONS.map((opt) => (
                            <button
                              key={opt}
                              type="button"
                              className={`submit-pill${quoteType === opt ? " is-active is-blue" : ""}`}
                              onClick={() => setQuoteType(opt)}
                            >
                              {opt}
                            </button>
                          ))}
                        </div>
                      </div>
                    </div>
                  ) : null}
                </aside>
              </form>
            )}
          </main>
          <FadeScrollbar targetRef={scrollRef} />
        </div>
      </div>
    </div>
  );
}
