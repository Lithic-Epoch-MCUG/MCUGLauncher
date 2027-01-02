import { useEffect, useMemo, useState } from "react";
import { openExternalUrl } from "../../api/shellBridge";
import appLogoMark from "../../assets/icons/app-logo-mark.svg";
import editIcon from "../../assets/icons/ui/edit.svg";
import jumpIcon from "../../assets/icons/ui/jump.svg";
import Markdown, { extractMarkdownHeadings } from "../../components/Markdown";
import SvgIcon from "../../components/SvgIcon";
import { useI18n } from "../../i18n";
import type { AnnouncementInfo } from "../../types/launcher";
import "./AnnouncementsSection.css";

interface AnnouncementsSectionProps {
  announcements: AnnouncementInfo[];
  selected: AnnouncementInfo | null;
  onSelect: (item: AnnouncementInfo | null) => void;
  onSubmitAnnouncement: () => void;
}

function tagTone(tag: string): "blue" | "slate" | "green" | "amber" {
  const lower = tag.trim().toLowerCase();
  if (lower.includes("活动") || lower.includes("event") || lower.includes("招募")) return "green";
  if (lower.includes("维护") || lower.includes("提醒") || lower.includes("warning")) return "amber";
  if (lower.includes("杂谈") || lower.includes("社团") || lower.includes("归档") || lower.includes("chat")) {
    return "slate";
  }
  return "blue";
}

function initialChar(name: string): string {
  return (name.trim() || "M").slice(0, 1).toUpperCase();
}

function CalendarGlyph() {
  return (
    <svg
      className="ann-meta-cal"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <rect x="2.2" y="3.2" width="11.6" height="10.6" rx="2" />
      <path d="M5.2 1.8v2.6M10.8 1.8v2.6M2.2 6.6h11.6" />
    </svg>
  );
}

/** 发现页「群公告」：对齐 mcug.cn 的卡片概览网格与图文 Hero + 目录详情页。 */
export default function AnnouncementsSection({
  announcements,
  selected,
  onSelect,
  onSubmitAnnouncement,
}: AnnouncementsSectionProps) {
  const { t } = useI18n();
  const [activeHeading, setActiveHeading] = useState<string>("");

  const detailText = selected
    ? (selected.markdown.trim().length > 0 ? selected.markdown : selected.body)
    : "";

  const headings = useMemo(
    () => (selected ? extractMarkdownHeadings(detailText) : []),
    [selected, detailText],
  );

  useEffect(() => {
    setActiveHeading(headings[0]?.id ?? "");
  }, [selected?.id, headings]);

  const scrollToHeading = (id: string) => {
    setActiveHeading(id);
    const el = document.getElementById(id);
    if (el) {
      el.scrollIntoView({ behavior: "smooth", block: "start" });
    }
  };

  if (selected) {
    const dateStr = selected.publishedAt?.slice(0, 10) ?? "";
    const authorName = selected.author.trim() || "MCUG 社团";
    return (
      <article className="ann-detail">
        <div className="ann-detail-topbar">
          <button
            type="button"
            className="ann-back-btn"
            onClick={() => onSelect(null)}
          >
            <span aria-hidden="true">←</span>
            <span>{t("discover.announcements.backToList")}</span>
          </button>
          <button
            type="button"
            className="btn ghost ann-open-web-btn"
            onClick={() =>
              void openExternalUrl(
                `https://www.mcug.cn/announcements/${encodeURIComponent(selected.id)}`,
              )
            }
          >
            <span>{t("discover.announcements.openOnWeb")}</span>
            <SvgIcon src={jumpIcon} className="ann-btn-icon" />
          </button>
        </div>

        <div className={`ann-detail-layout${headings.length > 0 ? " has-toc" : ""}`}>
          <div className="ann-detail-main">
            {/* 对齐 MCUG-Website：有封面图展示 21:10 暗幕 Hero，无封面图采用干净的 Citizen 标题栏 */}
            {selected.imageUrl ? (
              <header className="ann-detail-hero">
                <img
                  className="ann-detail-hero-img"
                  src={selected.imageUrl}
                  alt={selected.title}
                />
                <div className="ann-detail-hero-scrim" aria-hidden="true" />
                <div className="ann-detail-hero-overlay">
                  <div className="ann-detail-hero-pills">
                    {selected.tag ? (
                      <span className="ann-hero-pill">{selected.tag}</span>
                    ) : null}
                    <span className="ann-hero-pill">
                      {t("discover.announcements.scopeAll")}
                    </span>
                  </div>
                  <h1 className="ann-detail-title">{selected.title}</h1>
                  <div className="ann-detail-meta">
                    <span className="ann-detail-author-badge" aria-hidden="true">
                      {initialChar(authorName)}
                    </span>
                    <span className="ann-detail-author-name">{authorName}</span>
                    {dateStr ? (
                      <>
                        <span className="ann-detail-sep" aria-hidden="true">·</span>
                        <CalendarGlyph />
                        <span className="ann-mono">
                          {t("discover.announcements.publishedOn", { date: dateStr })}
                        </span>
                      </>
                    ) : null}
                  </div>
                </div>
              </header>
            ) : (
              <header className="ann-detail-plain-head">
                <h1 className="ann-detail-plain-title">{selected.title}</h1>
                <div className="ann-detail-plain-meta">
                  {selected.tag ? (
                    <span className={`ann-plain-tag is-${tagTone(selected.tag)}`}>
                      {selected.tag}
                    </span>
                  ) : null}
                  <span className="ann-plain-scope">
                    {t("discover.announcements.scopeAll")}
                  </span>
                  <span className="ann-plain-author">
                    <span className="ann-plain-author-badge" aria-hidden="true">
                      {initialChar(authorName)}
                    </span>
                    <span>{authorName}</span>
                  </span>
                  {dateStr ? (
                    <span className="ann-plain-date ann-mono">
                      <CalendarGlyph />
                      <span>{dateStr}</span>
                    </span>
                  ) : null}
                </div>
              </header>
            )}

            <div className="ann-detail-body">
              <Markdown text={detailText} variant="article" />
            </div>

            <footer className="ann-detail-footer">
              <div className="ann-detail-footer-col">
                <span className="ann-detail-footer-label">
                  {t("discover.announcements.lastUpdated")}
                </span>
                <span className="ann-detail-footer-val">{dateStr || "—"}</span>
              </div>
              <div className="ann-detail-footer-col">
                <span className="ann-detail-footer-label">
                  {t("discover.announcements.sourceLabel")}
                </span>
                <span className="ann-detail-footer-val">MCUG · mcug.cn</span>
              </div>
            </footer>
          </div>

          {headings.length > 0 ? (
            <aside className="ann-detail-toc" aria-label={t("discover.announcements.tocTitle")}>
              <span className="ann-toc-title">{t("discover.announcements.tocTitle")}</span>
              <nav className="ann-toc-list">
                {headings.map((h) => (
                  <button
                    key={h.id}
                    type="button"
                    className={`ann-toc-item level-${h.level}${
                      activeHeading === h.id ? " is-active" : ""
                    }`}
                    onClick={() => scrollToHeading(h.id)}
                  >
                    {h.text}
                  </button>
                ))}
              </nav>
            </aside>
          ) : null}
        </div>
      </article>
    );
  }

  // 图一：社区公告概览（置顶公告 + 近期公告卡片网格 + 发布与投稿说明）
  const pinned = announcements.length > 0 ? [announcements[0]] : [];
  const recent = announcements.length > 1 ? announcements.slice(1) : [];

  const renderCard = (item: AnnouncementInfo) => {
    const dateStr = item.publishedAt?.slice(0, 10) ?? "";
    const tone = tagTone(item.tag);
    return (
      <button
        key={item.id}
        type="button"
        className="ann-card"
        onClick={() => onSelect(item)}
      >
        <div className="ann-card-cover">
          {item.imageUrl ? (
            <img
              className="ann-card-cover-img"
              src={item.imageUrl}
              alt=""
              loading="lazy"
            />
          ) : (
            <div className="ann-card-cover-placeholder" aria-hidden="true">
              <img src={appLogoMark} alt="" className="ann-card-watermark" draggable={false} />
            </div>
          )}
          {item.tag ? (
            <span className={`ann-card-tag is-${tone}`}>{item.tag}</span>
          ) : null}
        </div>

        <div className="ann-card-body">
          <h3 className="ann-card-title">{item.title}</h3>
          {item.body ? <p className="ann-card-summary">{item.body}</p> : null}
          <div className="ann-card-footer">
            <span className="ann-card-scope">
              {item.author.trim() || t("discover.announcements.scopeAllShort")}
            </span>
            <span className="ann-card-date">
              {dateStr ? (
                <>
                  <CalendarGlyph />
                  <span>{dateStr}</span>
                </>
              ) : null}
              <span className="ann-card-arrow" aria-hidden="true">→</span>
            </span>
          </div>
        </div>
      </button>
    );
  };

  return (
    <section className="ann-overview">
      <header className="ann-header">
        <div className="ann-header-titles">
          <h1 className="ann-page-title">{t("discover.announcements.pageTitle")}</h1>
          <span className="ann-page-sub">{t("discover.announcements.pageSub")}</span>
        </div>
        <p className="ann-page-intro">{t("discover.announcements.pageIntro")}</p>
        <div className="ann-header-actions">
          <button
            type="button"
            className="ann-submit-pill"
            onClick={onSubmitAnnouncement}
          >
            <SvgIcon src={editIcon} className="ann-btn-icon" />
            <span>{t("discover.announcements.submitCta")}</span>
          </button>
        </div>
      </header>

      {announcements.length === 0 ? (
        <div className="empty">{t("discover.announcements.empty")}</div>
      ) : (
        <>
          <div className="ann-group">
            <h2 className="ann-group-title">{t("discover.announcements.pinnedGroup")}</h2>
            <div className="ann-card-grid">{pinned.map(renderCard)}</div>
          </div>

          {recent.length > 0 ? (
            <div className="ann-group">
              <h2 className="ann-group-title">{t("discover.announcements.recentGroup")}</h2>
              <div className="ann-card-grid">{recent.map(renderCard)}</div>
            </div>
          ) : null}
        </>
      )}

      {/* 底部发布与投稿说明卡（对齐 mcug.cn） */}
      <aside className="ann-notice-card">
        <h3 className="ann-notice-title">{t("discover.announcements.noticeTitle")}</h3>
        <p className="ann-notice-copy">
          {t("discover.announcements.noticeBody")}{" "}
          <button
            type="button"
            className="ann-inline-link"
            onClick={() => void openExternalUrl("https://www.mcug.cn/wiki")}
          >
            MCUG Wiki
          </button>
          {" · "}
          <button
            type="button"
            className="ann-inline-link"
            onClick={() => void openExternalUrl("https://www.mcug.cn/announcements")}
          >
            {t("discover.announcements.openWebList")}
          </button>
        </p>
      </aside>
    </section>
  );
}
