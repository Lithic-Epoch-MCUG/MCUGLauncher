import type { CSSProperties } from 'react';
import checkIcon from '../../assets/icons/ui/check.svg';
import downloadIcon from '../../assets/icons/ui/download.svg';
import heartIcon from '../../assets/icons/ui/heart.svg';
import historyIcon from '../../assets/icons/ui/history.svg';
import plusIcon from '../../assets/icons/ui/plus.svg';
import starFilledIcon from '../../assets/icons/ui/star-filled.svg';
import starIcon from '../../assets/icons/ui/star.svg';
import SvgIcon from '../../components/SvgIcon';
import { useI18n } from '../../i18n';
import type { ContentItem } from '@mcugl/plugin-sdk/generated';
import { formatTagLabel, getTagIcon } from './modIcons';

function formatStatCount(
    raw: string | undefined,
    locale: string,
    t: (key: string, vars?: Record<string, string | number>) => string,
): string {
    const trimmed = raw?.trim() ?? '';
    if (!trimmed) return '';
    if (!/^\d+$/.test(trimmed)) return trimmed;
    const value = Number(trimmed);
    if (!Number.isFinite(value)) return trimmed;
    if (locale.toLowerCase().startsWith('zh')) {
        if (value >= 100_000_000) {
            return t('download.detail.countBillion', {
                n: (value / 100_000_000).toFixed(2).replace(/\.?0+$/, ''),
            });
        }
        if (value >= 10_000) {
            return t('download.detail.countTenThousand', {
                n: (value / 10_000).toFixed(1).replace(/\.0$/, ''),
            });
        }
        return value.toLocaleString();
    }
    if (value >= 1_000_000_000) {
        return `${(value / 1_000_000_000).toFixed(2).replace(/\.?0+$/, '')}B`;
    }
    if (value >= 1_000_000) {
        return `${(value / 1_000_000).toFixed(1).replace(/\.0$/, '')}M`;
    }
    if (value >= 1_000) {
        return `${(value / 1_000).toFixed(1).replace(/\.0$/, '')}K`;
    }
    return value.toLocaleString();
}

function formatRelativeTime(
    iso: string | undefined,
    t: (key: string, vars?: Record<string, string | number>) => string,
): string {
    if (!iso) return '';
    const ms = Date.parse(iso);
    if (Number.isNaN(ms)) return '';
    const diffSec = Math.max(0, Math.floor((Date.now() - ms) / 1000));
    if (diffSec < 60) return t('download.card.timeJustNow');
    if (diffSec < 3600) return t('download.card.timeMinutesAgo', { count: Math.floor(diffSec / 60) });
    if (diffSec < 86_400) return t('download.card.timeHoursAgo', { count: Math.floor(diffSec / 3600) });
    if (diffSec < 86_400 * 30) return t('download.card.timeDaysAgo', { count: Math.floor(diffSec / 86_400) });
    if (diffSec < 86_400 * 365) {
        return t('download.card.timeMonthsAgo', { count: Math.floor(diffSec / (86_400 * 30)) });
    }
    return t('download.card.timeYearsAgo', { count: Math.floor(diffSec / (86_400 * 365)) });
}

interface ContentCardProps {
    item: ContentItem;
    bookmarked: boolean;
    /** 列表中的序号，用于自上而下波状显现的错峰延迟 */
    waveIndex?: number;
    /** 卡片右上角主动作（模组/资源包/光影包为添加到实例，整合包为直接安装） */
    onAddToInstance?: () => void;
    /** 按钮展示样式：默认添加到实例；整合包显示「安装」并附带直装提示 */
    actionMode?: 'addToInstance' | 'installModpack';
    /** 当前卡片主动作的即时状态 */
    addState?: 'idle' | 'loading' | 'done';
    onOpen: () => void;
    onToggleBookmark: () => void;
}

/** 列表 / 网格里的一张资源卡：整卡可点进详情，右侧按 Modrinth App 布局三行右对齐。 */
export default function ContentCard({
    item,
    bookmarked,
    waveIndex = 0,
    onAddToInstance,
    actionMode = 'addToInstance',
    addState = 'idle',
    onOpen,
    onToggleBookmark,
}: ContentCardProps) {
    const { locale, t } = useI18n();
    const waveStyle = { '--wave-index': Math.min(waveIndex, 12) } as CSSProperties;
    const downloadsText = formatStatCount(item.downloads, locale, t) || '—';
    const followersText = formatStatCount(item.followers, locale, t);
    const updatedText = formatRelativeTime(item.dateModified, t);

    return (
        <article
            className="dl-card dl-wave-item"
            style={waveStyle}
            role="button"
            tabIndex={0}
            onClick={onOpen}
            onKeyDown={(event) => {
                if (event.key === 'Enter' || event.key === ' ') {
                    event.preventDefault();
                    onOpen();
                }
            }}
        >
            <div className="dl-icon" aria-hidden="true">
                {item.icon ? <img src={item.icon} alt="" /> : <span>{item.name.slice(0, 1)}</span>}
            </div>

            <div className="dl-card-main">
                <h3 className="dl-card-title">
                    <button
                        type="button"
                        className="dl-link"
                        onClick={(event) => {
                            event.stopPropagation();
                            onOpen();
                        }}
                    >
                        {item.name}
                    </button>
                    {item.author.length > 0 ? <span className="dl-by">by {item.author}</span> : null}
                </h3>
                <p className="dl-desc">{item.description}</p>
                {item.tags.length > 0 ? (
                    <div className="dl-tags">
                        {item.tags.slice(0, 3).map((tag) => {
                            const icon = getTagIcon(tag);
                            return (
                                <span key={tag} className="dl-tag">
                                    {icon ? (
                                        <span className="dl-tag-icon" style={icon.color ? { color: icon.color } : undefined}>
                                            <SvgIcon src={icon.src} />
                                        </span>
                                    ) : null}
                                    {formatTagLabel(tag)}
                                </span>
                            );
                        })}
                        {item.tags.length > 3 ? <span className="dl-tag more">+{item.tags.length - 3}</span> : null}
                    </div>
                ) : null}
            </div>

            <div className="dl-stats">
                {onAddToInstance ? (
                    <button
                        type="button"
                        className={`dl-add-inst${addState === 'done' ? ' is-done' : ''}`}
                        disabled={addState === 'loading'}
                        data-tip={
                            actionMode === 'installModpack' ? t('download.card.installModpackTip') : undefined
                        }
                        data-tip-side="left"
                        onClick={(event) => {
                            event.stopPropagation();
                            onAddToInstance();
                        }}
                    >
                        {addState === 'idle' ? (
                            <SvgIcon
                                src={actionMode === 'installModpack' ? downloadIcon : plusIcon}
                                className="dl-add-inst-icon"
                            />
                        ) : null}
                        {addState === 'done' ? <SvgIcon src={checkIcon} className="dl-add-inst-icon" /> : null}
                        <span>
                            {addState === 'loading'
                                ? t('download.card.installing')
                                : addState === 'done'
                                  ? actionMode === 'installModpack'
                                      ? t('download.card.installQueued')
                                      : t('download.card.added')
                                  : actionMode === 'installModpack'
                                    ? t('download.card.install')
                                    : t('download.card.addToInstance')}
                        </span>
                    </button>
                ) : null}

                <div className="dl-stats-meta">
                    <div className="dl-metrics-row">
                        <span className="dl-stat">
                            <SvgIcon src={downloadIcon} />
                            <span>{downloadsText}</span>
                        </span>
                        {followersText ? (
                            <span className="dl-stat">
                                <SvgIcon src={heartIcon} />
                                <span>{followersText}</span>
                            </span>
                        ) : null}
                    </div>

                    <div className="dl-time-row">
                        {updatedText ? (
                            <span className="dl-stat">
                                <SvgIcon src={historyIcon} />
                                <span>{updatedText}</span>
                            </span>
                        ) : null}
                        <button
                            type="button"
                            className={`dl-fav${bookmarked ? ' on' : ''}`}
                            aria-label={bookmarked ? t('download.detail.unbookmark') : t('download.detail.bookmark')}
                            aria-pressed={bookmarked}
                            data-tip={bookmarked ? t('download.detail.unbookmark') : t('download.detail.bookmark')}
                            data-tip-side="left"
                            onClick={(event) => {
                                event.stopPropagation();
                                onToggleBookmark();
                            }}
                        >
                            <SvgIcon src={bookmarked ? starFilledIcon : starIcon} className="dl-fav-icon" />
                        </button>
                    </div>
                </div>
            </div>
        </article>
    );
}
