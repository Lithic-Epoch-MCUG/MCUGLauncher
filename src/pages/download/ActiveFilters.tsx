import banIcon from '../../assets/icons/ui/ban.svg';
import closeIcon from '../../assets/icons/ui/close.svg';
import SvgIcon from '../../components/SvgIcon';
import { useI18n } from '../../i18n';
import { formatTagLabel } from './modIcons';

interface ActiveFiltersProps {
    gameVersions?: string[];
    tags: string[];
    excludedTags: string[];
    onRemoveGameVersion?: (version: string) => void;
    onRemoveTag: (tag: string) => void;
    onRemoveExcludedTag: (tag: string) => void;
    onClear: () => void;
}

/** 已选筛选条件的横条：一键清除 + 每个游戏版本与包含/排除条件可单独去掉。 */
export default function ActiveFilters({
    gameVersions = [],
    tags,
    excludedTags,
    onRemoveGameVersion,
    onRemoveTag,
    onRemoveExcludedTag,
    onClear,
}: ActiveFiltersProps) {
    const { t } = useI18n();
    return (
        <div className="dl-active">
            <button type="button" className="dl-clear" onClick={onClear}>
                <span className="dl-clear-x" aria-hidden="true">
                    <SvgIcon src={closeIcon} className="dl-clear-x-icon" />
                </span>
                <span>{t('download.filters.clearAll')}</span>
            </button>
            {gameVersions.map((ver) => (
                <button
                    key={`gv-${ver}`}
                    type="button"
                    className="dl-active-chip"
                    onClick={() => onRemoveGameVersion?.(ver)}
                >
                    <span>{ver}</span>
                    <SvgIcon src={closeIcon} className="dl-active-x" />
                </button>
            ))}
            {tags.map((tag) => (
                <button key={tag} type="button" className="dl-active-chip" onClick={() => onRemoveTag(tag)}>
                    <span>{formatTagLabel(tag)}</span>
                    <SvgIcon src={closeIcon} className="dl-active-x" />
                </button>
            ))}
            {excludedTags.map((tag) => (
                <button
                    key={`ex-${tag}`}
                    type="button"
                    className="dl-active-chip is-excluded"
                    onClick={() => onRemoveExcludedTag(tag)}
                >
                    <SvgIcon src={banIcon} className="dl-active-ban" />
                    <span>{formatTagLabel(tag)}</span>
                    <SvgIcon src={closeIcon} className="dl-active-x" />
                </button>
            ))}
        </div>
    );
}
