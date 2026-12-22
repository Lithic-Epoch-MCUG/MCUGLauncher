import { useMemo, useState, type RefObject } from 'react';
import banIcon from '../../assets/icons/ui/ban.svg';
import checkIcon from '../../assets/icons/ui/check.svg';
import chevronDownIcon from '../../assets/icons/ui/chevron-down.svg';
import filterIcon from '../../assets/icons/ui/filter.svg';
import trashIcon from '../../assets/icons/ui/trash.svg';
import { AppInput } from '../../components/AppInput';
import SvgIcon from '../../components/SvgIcon';
import { usePresence } from '../../shell/usePresence';
import { useI18n } from '../../i18n';
import type { VanillaVersionInfo } from '@mcugl/plugin-sdk/generated';
import { formatTagLabel, getTagIcon } from './modIcons';

interface FilterRowGroupProps {
    title: string;
    entries: [string, number | undefined][];
    included: string[];
    excluded: string[];
    onToggleInclude: (value: string) => void;
    onToggleExclude: (value: string) => void;
    withIcons?: boolean;
}

/** Modrinth 风格的筛选行组：一行一个，支持点击选中（包含）与右侧禁止按钮（排除）。 */
function FilterRowGroup({
    title,
    entries,
    included,
    excluded,
    onToggleInclude,
    onToggleExclude,
    withIcons,
}: FilterRowGroupProps) {
    const { t } = useI18n();
    return (
        <div className="dl-group">
            <span className="dl-group-title">{title}</span>
            <div className="dl-filter-rows">
                {entries.map(([value, count]) => {
                    const icon = withIcons ? getTagIcon(value) : undefined;
                    const isIncluded = included.includes(value);
                    const isExcluded = excluded.includes(value);
                    const label = formatTagLabel(value);
                    return (
                        <div
                            key={value}
                            className={`dl-filter-row${isIncluded ? ' is-included' : ''}${isExcluded ? ' is-excluded' : ''}`}
                        >
                            <button
                                type="button"
                                className="dl-filter-row-main"
                                aria-pressed={isIncluded}
                                onClick={() => onToggleInclude(value)}
                            >
                                {icon ? (
                                    <span
                                        className="dl-filter-row-icon"
                                        style={!isExcluded && icon.color ? { color: icon.color } : undefined}
                                    >
                                        <SvgIcon src={icon.src} />
                                    </span>
                                ) : null}
                                <span className="dl-filter-row-label">{label}</span>
                                {count !== undefined ? <span className="dl-filter-row-count">{count}</span> : null}
                                {isIncluded ? (
                                    <span className="dl-filter-row-check" aria-hidden="true">
                                        <SvgIcon src={checkIcon} />
                                    </span>
                                ) : null}
                            </button>
                            <button
                                type="button"
                                className="dl-filter-row-exclude"
                                aria-label={isExcluded ? t('download.filters.unexcludeTag', { label }) : t('download.filters.excludeTag', { label })}
                                aria-pressed={isExcluded}
                                data-tip={isExcluded ? t('download.filters.unexcludeTag', { label }) : t('download.filters.excludeTag', { label })}
                                data-tip-side="left"
                                onClick={() => onToggleExclude(value)}
                            >
                                <SvgIcon src={banIcon} />
                            </button>
                        </div>
                    );
                })}
            </div>
        </div>
    );
}

interface GameVersionFilterGroupProps {
    versions: VanillaVersionInfo[];
    selected: string[];
    onToggle: (version: string) => void;
}

/** Modrinth 风格的游戏版本筛选区块：可折叠 + 搜索框 + 定高滚动列表 + 底部「列出所有版本」勾选框。 */
function GameVersionFilterGroup({ versions, selected, onToggle }: GameVersionFilterGroupProps) {
    const { t } = useI18n();
    const [expanded, setExpanded] = useState(true);
    const [searchText, setSearchText] = useState('');
    const [showAll, setShowAll] = useState(false);

    const visibleVersions = useMemo(() => {
        const keyword = searchText.trim().toLowerCase();
        const base = showAll ? versions : versions.filter((item) => item.type === 'release');
        if (!keyword) return base;
        return base.filter((item) => item.id.toLowerCase().includes(keyword));
    }, [versions, searchText, showAll]);

    return (
        <div className="dl-group dl-gv-group">
            <button
                type="button"
                className="dl-gv-head"
                aria-expanded={expanded}
                onClick={() => setExpanded((current) => !current)}
            >
                <span className="dl-gv-title">{t('download.filters.gameVersion')}</span>
                <span className={`dl-gv-caret${expanded ? ' is-open' : ''}`} aria-hidden="true">
                    <SvgIcon src={chevronDownIcon} />
                </span>
            </button>

            {expanded ? (
                <div className="dl-gv-body">
                    <div className="dl-gv-search-wrap">
                        <svg
                            className="dl-gv-search-icon"
                            viewBox="0 0 20 20"
                            fill="none"
                            stroke="currentColor"
                            strokeWidth="1.8"
                            strokeLinecap="round"
                            strokeLinejoin="round"
                            aria-hidden="true"
                        >
                            <circle cx="9" cy="9" r="5.5" />
                            <path d="M13.5 13.5L17 17" />
                        </svg>
                        <input
                            type="text"
                            className="dl-gv-search"
                            placeholder={t('download.filters.searchPlaceholder')}
                            value={searchText}
                            onChange={(event) => setSearchText(event.target.value)}
                        />
                    </div>

                    <div className="dl-gv-list-wrap">
                        <div className="dl-gv-list">
                            {visibleVersions.length === 0 ? (
                                <span className="dl-gv-empty">
                                    {versions.length === 0 ? t('download.filters.loadingVersions') : t('download.filters.noMatchVersion')}
                                </span>
                            ) : (
                                visibleVersions.map((item) => {
                                    const active = selected.includes(item.id);
                                    return (
                                        <button
                                            key={item.id}
                                            type="button"
                                            className={`dl-gv-item${active ? ' is-selected' : ''}`}
                                            aria-pressed={active}
                                            onClick={() => onToggle(item.id)}
                                        >
                                            <span className="dl-gv-item-label">{item.id}</span>
                                            {active ? (
                                                <span className="dl-filter-row-check" aria-hidden="true">
                                                    <SvgIcon src={checkIcon} />
                                                </span>
                                            ) : null}
                                        </button>
                                    );
                                })
                            )}
                        </div>
                    </div>

                    <label className="dl-gv-all">
                        <input
                            type="checkbox"
                            className="dl-gv-checkbox"
                            checked={showAll}
                            onChange={(event) => setShowAll(event.target.checked)}
                        />
                        <span>{t('download.filters.showAllVersions')}</span>
                    </label>
                </div>
            ) : null}
        </div>
    );
}

export interface ExtraFilterGroup {
    title: string;
    entries: [string, number | undefined][];
    withIcons?: boolean;
}

interface FilterPanelProps {
    open: boolean;
    onToggle: () => void;
    onClose: () => void;
    /** 已选条件数量（游戏版本 + 包含 + 排除），>0 时按钮右上角显示小圆点 */
    activeCount: number;
    railQuery: string;
    onRailQueryChange: (value: string) => void;
    /** 是否展示游戏版本筛选区块（模组 / 资源包 / 光影包 / 数据包未选择实例时，以及整合包分区开启） */
    showGameVersions?: boolean;
    vanillaVersions?: VanillaVersionInfo[];
    selectedGameVersions?: string[];
    onToggleGameVersion?: (version: string) => void;
    envTags: [string, number | undefined][];
    loaderTags: [string, number | undefined][];
    kindTags: [string, number | undefined][];
    extraGroups?: ExtraFilterGroup[];
    activeTags: string[];
    excludedTags: string[];
    onToggleTag: (tag: string) => void;
    onToggleExcludeTag: (tag: string) => void;
    onClear: () => void;
    rootRef: RefObject<HTMLDivElement | null>;
}

/** 工具栏最右侧的筛选按钮与二级面板（Modrinth 风格：一行一个 + 滚动条 + 包含/排除）。 */
export default function FilterPanel({
    open,
    onToggle,
    activeCount,
    railQuery,
    onRailQueryChange,
    showGameVersions = false,
    vanillaVersions = [],
    selectedGameVersions = [],
    onToggleGameVersion,
    envTags,
    loaderTags,
    kindTags,
    extraGroups = [],
    activeTags,
    excludedTags,
    onToggleTag,
    onToggleExcludeTag,
    onClear,
    rootRef,
}: FilterPanelProps) {
    const { t } = useI18n();
    const { mounted, closing } = usePresence(open, 140);

    return (
        <div className="dl-filter-wrap" ref={rootRef}>
            <button
                type="button"
                className={`dl-icon-btn${open ? ' on' : ''}`}
                aria-label={t('download.filters.filterAria')}
                aria-expanded={open}
                onClick={onToggle}
            >
                <SvgIcon src={filterIcon} />
                {activeCount > 0 ? <span className="dl-filter-dot" /> : null}
            </button>

            {mounted ? (
                <div className={`dl-filter-pop${closing ? ' is-closing' : ''}`}>
                    <AppInput
                        placeholder={t('download.filters.searchNameDesc')}
                        value={railQuery}
                        onChange={(event) => onRailQueryChange(event.target.value)}
                    />

                    <div className="dl-filter-scroll">
                        {showGameVersions && onToggleGameVersion ? (
                            <GameVersionFilterGroup
                                versions={vanillaVersions}
                                selected={selectedGameVersions}
                                onToggle={onToggleGameVersion}
                            />
                        ) : null}
                        {envTags.length > 0 ? (
                            <FilterRowGroup
                                title={t('download.filters.environment')}
                                entries={envTags}
                                included={activeTags}
                                excluded={excludedTags}
                                onToggleInclude={onToggleTag}
                                onToggleExclude={onToggleExcludeTag}
                            />
                        ) : null}
                        {loaderTags.length > 0 ? (
                            <FilterRowGroup
                                title={t('download.filters.loader')}
                                entries={loaderTags}
                                included={activeTags}
                                excluded={excludedTags}
                                onToggleInclude={onToggleTag}
                                onToggleExclude={onToggleExcludeTag}
                                withIcons
                            />
                        ) : null}
                        {kindTags.length > 0 ? (
                            <FilterRowGroup
                                title={t('download.filters.category')}
                                entries={kindTags}
                                included={activeTags}
                                excluded={excludedTags}
                                onToggleInclude={onToggleTag}
                                onToggleExclude={onToggleExcludeTag}
                                withIcons
                            />
                        ) : null}
                        {extraGroups.map((group) =>
                            group.entries.length > 0 ? (
                                <FilterRowGroup
                                    key={group.title}
                                    title={group.title}
                                    entries={group.entries}
                                    included={activeTags}
                                    excluded={excludedTags}
                                    onToggleInclude={onToggleTag}
                                    onToggleExclude={onToggleExcludeTag}
                                    withIcons={group.withIcons}
                                />
                            ) : null,
                        )}
                    </div>

                    <div className="dl-filter-foot">
                        <button
                            type="button"
                            className="dl-filter-clear-btn"
                            aria-label={t('download.filters.clearFilters')}
                            data-tip={t('download.filters.clearFilters')}
                            data-tip-side="left"
                            disabled={activeCount === 0 && railQuery.trim().length === 0}
                            onClick={onClear}
                        >
                            <SvgIcon src={trashIcon} />
                        </button>
                    </div>
                </div>
            ) : null}
        </div>
    );
}
