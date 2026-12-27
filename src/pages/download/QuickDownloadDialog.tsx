import { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { listContentVersions } from '../../api/commands/content';
import { listInstanceSaves } from '../../api/commands/saves';
import SvgIcon from '../../components/SvgIcon';
import checkIcon from '../../assets/icons/ui/check.svg';
import closeIcon from '../../assets/icons/ui/close.svg';
import downloadIcon from '../../assets/icons/ui/download.svg';
import {
    filterVersionsForInstance,
    pickPreferredVersion,
    usePreferReleaseDownload,
} from '../../shell/downloadPrefs';
import { AppInput, AppSelect } from '../../components/AppInput';
import { usePresence } from '../../shell/usePresence';
import { translate, useI18n } from '../../i18n';
import type {
    ContentItem,
    InstanceInfo,
    InstanceSaveInfo,
    ResourceVersionInfo,
    ResourceVersionsInfo,
} from '../../types/launcher';
import { getLoaderIcon } from './modIcons';
import { getCachedVersions, makeVersionsCacheKey, setCachedVersions } from './searchCache';

interface QuickDownloadDialogProps {
    open: boolean;
    item: ContentItem;
    category?: string;
    instances?: InstanceInfo[];
    scopedInstance?: InstanceInfo;
    localOnly: boolean;
    /** 当前页面已加载的版本列表（未选实例时已经是全量） */
    currentVersions: ResourceVersionsInfo | null;
    onDownloadVersion: (
        token: string,
        versionId: string,
        mode: 'instance' | 'local',
        options?: { world?: string; instanceName?: string },
    ) => void;
    onInstallToInstance?: (
        instance: InstanceInfo,
        token: string,
        version: ResourceVersionInfo,
        world?: string,
    ) => Promise<void> | void;
    onOpenAllVersions: () => void;
    onClose: () => void;
}

type ReleaseChannel = 'release' | 'beta' | 'alpha';

interface ChannelEntry {
    channel: ReleaseChannel;
    label: string;
    version: ResourceVersionInfo;
}

const LOADER_DISPLAY: Record<string, string> = {
    neoforge: 'NeoForge',
    fabric: 'Fabric',
    forge: 'Forge',
    quilt: 'Quilt',
    liteloader: 'LiteLoader',
    rift: 'Rift',
    iris: 'Iris',
    optifine: 'OptiFine',
};

const LOADER_RANK: Record<string, number> = {
    fabric: 0,
    neoforge: 1,
    forge: 2,
    quilt: 3,
    iris: 4,
    optifine: 5,
};

function formatLoaderLabel(raw: string): string {
    const key = raw.trim().toLowerCase();
    if (key === 'minecraft' || key === 'vanilla') return translate('download.quickDownload.vanilla');
    return LOADER_DISPLAY[key] ?? (raw.length > 0 ? raw[0].toUpperCase() + raw.slice(1) : translate('download.quickDownload.generic'));
}

function isPureReleaseVersion(gameVersion: string): boolean {
    return /^\d+\.\d+(?:\.\d+)?$/.test(gameVersion.trim());
}

function compareSemverDesc(a: string, b: string): number {
    const pa = a.split('.').map((n) => Number.parseInt(n, 10));
    const pb = b.split('.').map((n) => Number.parseInt(n, 10));
    const len = Math.max(pa.length, pb.length);
    for (let i = 0; i < len; i += 1) {
        const na = Number.isFinite(pa[i]) ? pa[i] : 0;
        const nb = Number.isFinite(pb[i]) ? pb[i] : 0;
        if (na !== nb) return nb - na;
    }
    return b.localeCompare(a, undefined, { numeric: true });
}

function normalizeChannel(versionType?: string): ReleaseChannel {
    const t = (versionType ?? 'release').toLowerCase();
    if (t === 'alpha') return 'alpha';
    if (t === 'beta') return 'beta';
    return 'release';
}

function channelBadgeLabel(channel: ReleaseChannel): string {
    if (channel === 'alpha') return translate('download.quickDownload.channelAlpha');
    if (channel === 'beta') return translate('download.quickDownload.channelBeta');
    return translate('download.quickDownload.channelRelease');
}

/** 提取指定游戏版本 + 加载器下，每个发布通道（正式 / Beta / Alpha）的最新文件。 */
function pickLatestPerChannel(
    items: ResourceVersionInfo[],
    gameVersion: string,
    loader: string,
): ChannelEntry[] {
    const matched = items.filter((v) => {
        const gvs = v.gameVersions ?? [];
        const lds = v.loaders ?? [];
        const gameOk = !gameVersion || gvs.length === 0 || gvs.includes(gameVersion);
        const loaderOk =
            !loader ||
            lds.length === 0 ||
            lds.some((entry) => entry.trim().toLowerCase() === loader.toLowerCase());
        return gameOk && loaderOk;
    });

    const latestByChannel = new Map<ReleaseChannel, ResourceVersionInfo>();
    for (const v of matched) {
        const ch = normalizeChannel(v.versionType);
        if (!latestByChannel.has(ch)) {
            latestByChannel.set(ch, v);
        }
    }

    const order: ReleaseChannel[] = ['release', 'beta', 'alpha'];
    const entries: ChannelEntry[] = [];
    for (const ch of order) {
        const version = latestByChannel.get(ch);
        if (version) {
            entries.push({ channel: ch, label: channelBadgeLabel(ch), version });
        }
    }
    return entries;
}

/**
 * Modrinth 风格快速下载弹窗：
 * - 若已选择实例且兼容，顶部提供一键「安装到实例」主按钮；
 * - 下方「手动下载」区支持按「游戏版本（与下载-模组页过滤器同款搜索/列表/列出所有版本勾选）」+「加载器」
 *   快速定位任意游戏版本的最新正式版及 Beta / Alpha 测试版文件并下载。
 */
export default function QuickDownloadDialog({
    open,
    item,
    category = 'mod',
    instances = [],
    scopedInstance,
    localOnly,
    currentVersions,
    onDownloadVersion,
    onInstallToInstance,
    onOpenAllVersions,
    onClose,
}: QuickDownloadDialogProps) {
    const { t, locale } = useI18n();
    const presence = usePresence(open, 180);
    const [allVersions, setAllVersions] = useState<ResourceVersionsInfo | null>(null);
    const [loadingAll, setLoadingAll] = useState(false);
    const [loadError, setLoadError] = useState('');
    const [pickedInstanceId, setPickedInstanceId] = useState('');
    const [packInstanceName, setPackInstanceName] = useState('');
    const [instanceSaves, setInstanceSaves] = useState<InstanceSaveInfo[]>([]);
    const [loadingSaves, setLoadingSaves] = useState(false);
    const [savesError, setSavesError] = useState('');
    const [selectedWorld, setSelectedWorld] = useState('');

    const [selectedGame, setSelectedGame] = useState('');
    const [selectedLoader, setSelectedLoader] = useState('');
    const [gameMenuOpen, setGameMenuOpen] = useState(false);
    const [loaderMenuOpen, setLoaderMenuOpen] = useState(false);
    const [activeGameId, setActiveGameId] = useState<string | null>(null);
    const [activeLoader, setActiveLoader] = useState<string | null>(null);
    const [gameSearch, setGameSearch] = useState('');
    const [showAllGames, setShowAllGames] = useState(false);

    const gameDropRef = useRef<HTMLDivElement>(null);
    const loaderDropRef = useRef<HTMLDivElement>(null);
    const gamePopPresence = usePresence(gameMenuOpen, 150);
    const loaderPopPresence = usePresence(loaderMenuOpen, 150);
    const preferRelease = usePreferReleaseDownload();

    // 打开弹窗时确保拿到全量版本列表（未选实例时直接复用 currentVersions，选了实例时单独拉全量并缓存）
    useEffect(() => {
        if (!open) return;
        let cancelled = false;
        setLoadError('');

        if (!scopedInstance && currentVersions && currentVersions.items.length > 0) {
            setAllVersions(currentVersions);
            setLoadingAll(false);
            return;
        }

        const cacheKey = makeVersionsCacheKey(item.id, '', '');
        const cached = getCachedVersions(cacheKey);
        if (cached) {
            setAllVersions(cached);
            setLoadingAll(false);
            return;
        }

        setLoadingAll(true);
        void listContentVersions(item.id, {
            requestId: `quick-${item.id}-${Date.now()}`,
            game: '',
            loader: '',
        })
            .then((result) => {
                if (cancelled) return;
                setCachedVersions(cacheKey, result);
                setAllVersions(result);
            })
            .catch((error) => {
                if (cancelled) return;
                setLoadError(error instanceof Error ? error.message : t('download.quickDownload.loadFailed'));
            })
            .finally(() => {
                if (!cancelled) setLoadingAll(false);
            });

        return () => {
            cancelled = true;
        };
    }, [open, item.id, scopedInstance, currentVersions]);

    // 关闭弹窗时重置下拉状态
    useEffect(() => {
        if (!open) {
            setGameMenuOpen(false);
            setLoaderMenuOpen(false);
            setGameSearch('');
        }
    }, [open]);

    // Esc 关闭：优先关闭已展开的下拉浮层，否则关闭整个弹窗
    useEffect(() => {
        if (!open) return;
        const onKeyDown = (event: KeyboardEvent) => {
            if (event.key !== 'Escape') return;
            if (gameMenuOpen || loaderMenuOpen) {
                event.stopPropagation();
                setGameMenuOpen(false);
                setLoaderMenuOpen(false);
                return;
            }
            onClose();
        };
        window.addEventListener('keydown', onKeyDown);
        return () => window.removeEventListener('keydown', onKeyDown);
    }, [open, gameMenuOpen, loaderMenuOpen, onClose]);

    // 点击下拉浮层外部收起
    useEffect(() => {
        if (!gameMenuOpen && !loaderMenuOpen) return;
        const onMouseDown = (event: MouseEvent) => {
            const target = event.target as Node;
            if (gameMenuOpen && gameDropRef.current && !gameDropRef.current.contains(target)) {
                setGameMenuOpen(false);
            }
            if (loaderMenuOpen && loaderDropRef.current && !loaderDropRef.current.contains(target)) {
                setLoaderMenuOpen(false);
            }
        };
        window.addEventListener('mousedown', onMouseDown);
        return () => window.removeEventListener('mousedown', onMouseDown);
    }, [gameMenuOpen, loaderMenuOpen]);

    const versionItems = allVersions?.items ?? [];

    /** 该项目所有出现过的游戏版本（保持：先正式版降序，快照/预览按首次出现顺序穿插或紧跟）。 */
    const allGameOptions = useMemo(() => {
        const seen = new Set<string>();
        const ordered: Array<{ id: string; isRelease: boolean }> = [];
        for (const v of versionItems) {
            for (const raw of v.gameVersions ?? []) {
                const gv = raw.trim();
                if (!gv || seen.has(gv)) continue;
                seen.add(gv);
                ordered.push({ id: gv, isRelease: isPureReleaseVersion(gv) });
            }
        }
        const releases = ordered.filter((g) => g.isRelease).sort((a, b) => compareSemverDesc(a.id, b.id));
        const others = ordered.filter((g) => !g.isRelease);
        return [...releases, ...others];
    }, [versionItems]);

    const hasReleaseGames = useMemo(() => allGameOptions.some((g) => g.isRelease), [allGameOptions]);

    /** 根据「列出所有版本」勾选与搜索关键字过滤后的游戏版本列表。 */
    const visibleGameOptions = useMemo(() => {
        const keyword = gameSearch.trim().toLowerCase();
        const base =
            showAllGames || !hasReleaseGames
                ? allGameOptions
                : allGameOptions.filter((g) => g.isRelease);
        if (!keyword) return base;
        return base.filter((g) => g.id.toLowerCase().includes(keyword));
    }, [allGameOptions, showAllGames, hasReleaseGames, gameSearch]);

    /** 当版本数据就绪时，初始化默认选中的游戏版本。 */
    useEffect(() => {
        if (!open || allGameOptions.length === 0) return;
        setSelectedGame((prev) => {
            if (prev && allGameOptions.some((g) => g.id === prev)) return prev;
            if (scopedInstance?.minecraft) {
                const match = allGameOptions.find((g) => g.id === scopedInstance.minecraft);
                if (match) {
                    if (!match.isRelease) setShowAllGames(true);
                    return match.id;
                }
            }
            const firstRelease = allGameOptions.find((g) => g.isRelease);
            if (firstRelease) return firstRelease.id;
            setShowAllGames(true);
            return allGameOptions[0].id;
        });
    }, [open, allGameOptions, scopedInstance?.minecraft]);

    /** 当前所选游戏版本支持的加载器列表。 */
    const availableLoaders = useMemo(() => {
        const set = new Set<string>();
        for (const v of versionItems) {
            const gvs = v.gameVersions ?? [];
            if (selectedGame && gvs.length > 0 && !gvs.includes(selectedGame)) continue;
            for (const raw of v.loaders ?? []) {
                const key = raw.trim().toLowerCase();
                if (!key || key === 'minecraft' || key === 'vanilla' || key === 'datapack') continue;
                set.add(key);
            }
        }
        return [...set].sort(
            (a, b) => (LOADER_RANK[a] ?? 99) - (LOADER_RANK[b] ?? 99) || a.localeCompare(b),
        );
    }, [versionItems, selectedGame]);

    /** 游戏版本变更后，确保当前加载器有效。 */
    useEffect(() => {
        if (availableLoaders.length === 0) {
            setSelectedLoader('');
            return;
        }
        setSelectedLoader((prev) => {
            if (prev && availableLoaders.includes(prev)) return prev;
            const instLoader =
                scopedInstance?.loader
                    ?.trim()
                    .split(/[\s_/]+/)[0]
                    ?.toLowerCase() ?? '';
            if (instLoader && availableLoaders.includes(instLoader)) return instLoader;
            return availableLoaders[0];
        });
    }, [availableLoaders, scopedInstance?.loader]);

    /** 所选游戏版本 + 加载器下，各通道（正式版 / Beta / Alpha）的最新文件。 */
    const compatibleEntries = useMemo(
        () => pickLatestPerChannel(versionItems, selectedGame, selectedLoader),
        [versionItems, selectedGame, selectedLoader, locale],
    );

    /** 当前选中实例的一键安装推荐版本（遵循设置页「下载偏好」）。 */
    const instanceQuickTarget = useMemo(() => {
        if (!scopedInstance || localOnly || !currentVersions || currentVersions.items.length === 0) {
            return null;
        }
        const preferred = pickPreferredVersion(currentVersions.items, preferRelease);
        return preferred ? { token: currentVersions.token, version: preferred } : null;
    }, [scopedInstance, localOnly, currentVersions, preferRelease]);

    /** 仅数据包在未预选实例时，筛出兼容实例以供选择目标存档。 */
    const canInstallToAnyInstance =
        !scopedInstance &&
        Boolean(onInstallToInstance) &&
        category === 'datapack';

    const compatibleInstances = useMemo(() => {
        if (!canInstallToAnyInstance || !allVersions || allVersions.items.length === 0) return [];
        const entries: Array<{ instance: InstanceInfo; version: ResourceVersionInfo }> = [];
        for (const inst of instances) {
            if (!inst.name || inst.isPlaceholder) continue;
            const matched = filterVersionsForInstance(allVersions.items, inst, category);
            if (matched.length === 0) continue;
            const preferred = pickPreferredVersion(matched, preferRelease);
            if (preferred) entries.push({ instance: inst, version: preferred });
        }
        return entries;
    }, [canInstallToAnyInstance, allVersions, instances, category, preferRelease]);

    useEffect(() => {
        if (!open) return;
        setPickedInstanceId((prev) =>
            compatibleInstances.some((entry) => entry.instance.id === prev)
                ? prev
                : (compatibleInstances[0]?.instance.id ?? ''),
        );
    }, [open, compatibleInstances]);

    const pickedInstanceEntry =
        compatibleInstances.find((entry) => entry.instance.id === pickedInstanceId) ??
        compatibleInstances[0] ??
        null;

    const datapackTarget = useMemo(() => {
        if (category !== 'datapack') return null;
        if (scopedInstance && currentVersions && currentVersions.items.length > 0) {
            const preferred = pickPreferredVersion(currentVersions.items, preferRelease);
            if (preferred) {
                return {
                    instance: scopedInstance,
                    token: currentVersions.token,
                    version: preferred,
                };
            }
        }
        if (pickedInstanceEntry && allVersions) {
            return {
                instance: pickedInstanceEntry.instance,
                token: allVersions.token,
                version: pickedInstanceEntry.version,
            };
        }
        return null;
    }, [category, scopedInstance, currentVersions, preferRelease, pickedInstanceEntry, allVersions]);

    const modpackPreferred = useMemo(() => {
        if (category !== 'modpack' || !allVersions || allVersions.items.length === 0) return null;
        const preferred = pickPreferredVersion(allVersions.items, preferRelease);
        return preferred ? { token: allVersions.token, version: preferred } : null;
    }, [category, allVersions, preferRelease]);

    useEffect(() => {
        if (!open) return;
        setPackInstanceName(item.name);
    }, [open, item.name]);

    const datapackInstanceId = datapackTarget?.instance.id ?? '';
    useEffect(() => {
        if (!open || category !== 'datapack' || !datapackInstanceId) {
            setInstanceSaves([]);
            setSelectedWorld('');
            setSavesError('');
            setLoadingSaves(false);
            return;
        }
        let cancelled = false;
        setLoadingSaves(true);
        setSavesError('');
        void listInstanceSaves(datapackInstanceId)
            .then((saves) => {
                if (cancelled) return;
                setInstanceSaves(saves);
                setSelectedWorld((prev) =>
                    saves.some((save) => save.folder === prev) ? prev : (saves[0]?.folder ?? ''),
                );
            })
            .catch((error) => {
                if (cancelled) return;
                setInstanceSaves([]);
                setSelectedWorld('');
                setSavesError(
                    error instanceof Error
                        ? error.message
                        : t('download.quickDownload.datapackLoadSavesFailed'),
                );
            })
            .finally(() => {
                if (!cancelled) setLoadingSaves(false);
            });
        return () => {
            cancelled = true;
        };
    }, [open, category, datapackInstanceId, t]);

    if (!presence.mounted) return null;

    const selectedLoaderIcon = selectedLoader ? getLoaderIcon(selectedLoader) : undefined;

    return createPortal(
        <div
            className={`dl-qd-backdrop${presence.closing ? ' is-closing' : ''}`}
            role="presentation"
            onClick={onClose}
        >
            <div
                className={`dl-qd-dialog${presence.closing ? ' is-closing' : ''}`}
                role="dialog"
                aria-modal="true"
                aria-label={t('download.quickDownload.title', { name: item.name })}
                onClick={(event) => event.stopPropagation()}
            >
                <div className="dl-qd-head">
                    <div className="dl-qd-head-id">
                        <div className="dl-icon dl-qd-icon" aria-hidden="true">
                            {item.icon ? (
                                <img src={item.icon} alt="" />
                            ) : (
                                item.name.slice(0, 1).toUpperCase()
                            )}
                        </div>
                        <h3 className="dl-qd-title">{t('download.quickDownload.title', { name: item.name })}</h3>
                    </div>
                    <button
                        type="button"
                        className="dl-qd-close"
                        aria-label={t('common.close')}
                        onClick={onClose}
                    >
                        <SvgIcon src={closeIcon} />
                    </button>
                </div>

                <div className="dl-qd-body">
                    {category === 'modpack' && modpackPreferred ? (
                        <>
                            <div className="dl-qd-quick-install" style={{ gap: 8 }}>
                                <AppInput
                                    value={packInstanceName}
                                    placeholder={t('download.quickDownload.modpackInstanceNamePlaceholder')}
                                    onChange={(event) => setPackInstanceName(event.target.value)}
                                />
                                <button
                                    type="button"
                                    className="btn primary dl-qd-install-btn"
                                    onClick={() => {
                                        onDownloadVersion(
                                            modpackPreferred.token,
                                            modpackPreferred.version.id,
                                            'instance',
                                            { instanceName: packInstanceName.trim() || undefined },
                                        );
                                        onClose();
                                    }}
                                >
                                    <SvgIcon src={downloadIcon} className="dl-mr-btn-ico" />
                                    {t('download.quickDownload.installModpackAsInstance')}
                                </button>
                                <span className="dl-qd-install-meta">
                                    {t('download.quickDownload.willInstallVersion', {
                                        version: modpackPreferred.version.name,
                                    })}
                                </span>
                            </div>
                            <div className="dl-qd-divider">
                                <span>{t('download.quickDownload.manualDownload')}</span>
                            </div>
                        </>
                    ) : category === 'datapack' && datapackTarget ? (
                        <>
                            <div className="dl-qd-quick-install" style={{ gap: 8 }}>
                                {!scopedInstance && compatibleInstances.length > 0 ? (
                                    <AppSelect
                                        aria-label={t('download.selectTargetInstanceAria')}
                                        value={datapackTarget.instance.id}
                                        onChange={(event) => setPickedInstanceId(event.target.value)}
                                    >
                                        {compatibleInstances.map((entry) => (
                                            <option key={entry.instance.id} value={entry.instance.id}>
                                                {entry.instance.displayName} ({entry.instance.minecraft} ·{' '}
                                                {entry.instance.loader || t('download.quickDownload.vanilla')})
                                            </option>
                                        ))}
                                    </AppSelect>
                                ) : null}
                                {loadingSaves ? (
                                    <span className="dl-qd-install-meta">
                                        {t('download.quickDownload.datapackLoadingSaves')}
                                    </span>
                                ) : savesError ? (
                                    <span className="dl-qd-install-meta">{savesError}</span>
                                ) : instanceSaves.length === 0 ? (
                                    <span className="dl-qd-install-meta">
                                        {t('download.quickDownload.datapackNoSaves')}
                                    </span>
                                ) : (
                                    <>
                                        <div
                                            role="radiogroup"
                                            aria-label={t('download.quickDownload.datapackSelectWorld')}
                                            style={{
                                                display: 'grid',
                                                gap: 6,
                                                maxHeight: 168,
                                                overflowY: 'auto',
                                                width: '100%',
                                            }}
                                        >
                                            {instanceSaves.map((save) => {
                                                const active = save.folder === selectedWorld;
                                                return (
                                                    <button
                                                        key={save.folder}
                                                        type="button"
                                                        role="radio"
                                                        aria-checked={active}
                                                        className={`btn ghost${active ? ' active' : ''}`}
                                                        style={{
                                                            display: 'flex',
                                                            alignItems: 'center',
                                                            gap: 10,
                                                            textAlign: 'left',
                                                            padding: '8px 10px',
                                                            justifyContent: 'flex-start',
                                                            border: active
                                                                ? '1px solid var(--accent, currentColor)'
                                                                : undefined,
                                                        }}
                                                        onClick={() => setSelectedWorld(save.folder)}
                                                    >
                                                        {save.icon ? (
                                                            <img
                                                                src={save.icon}
                                                                alt=""
                                                                style={{
                                                                    width: 28,
                                                                    height: 28,
                                                                    borderRadius: 6,
                                                                    objectFit: 'cover',
                                                                    flexShrink: 0,
                                                                }}
                                                            />
                                                        ) : null}
                                                        <span style={{ display: 'grid', flex: 1, minWidth: 0 }}>
                                                            <span
                                                                style={{
                                                                    fontWeight: 600,
                                                                    overflow: 'hidden',
                                                                    textOverflow: 'ellipsis',
                                                                    whiteSpace: 'nowrap',
                                                                }}
                                                            >
                                                                {save.name}
                                                            </span>
                                                            <span className="dl-qd-install-meta">
                                                                {[
                                                                    save.folder !== save.name ? save.folder : '',
                                                                    save.version,
                                                                    save.gameMode,
                                                                    t('download.quickDownload.datapackInstalledCount', {
                                                                        count: save.datapacks.length,
                                                                    }),
                                                                ]
                                                                    .filter(Boolean)
                                                                    .join(' · ')}
                                                            </span>
                                                        </span>
                                                    </button>
                                                );
                                            })}
                                        </div>
                                        <button
                                            type="button"
                                            className="btn primary dl-qd-install-btn"
                                            disabled={!selectedWorld}
                                            onClick={() => {
                                                if (!selectedWorld) return;
                                                if (scopedInstance) {
                                                    onDownloadVersion(
                                                        datapackTarget.token,
                                                        datapackTarget.version.id,
                                                        'instance',
                                                        { world: selectedWorld },
                                                    );
                                                } else {
                                                    void onInstallToInstance?.(
                                                        datapackTarget.instance,
                                                        datapackTarget.token,
                                                        datapackTarget.version,
                                                        selectedWorld,
                                                    );
                                                }
                                                onClose();
                                            }}
                                        >
                                            <SvgIcon src={downloadIcon} className="dl-mr-btn-ico" />
                                            {t('download.quickDownload.datapackInstallToWorld', {
                                                world:
                                                    instanceSaves.find((s) => s.folder === selectedWorld)?.name ??
                                                    selectedWorld,
                                            })}
                                        </button>
                                        <span className="dl-qd-install-meta">
                                            {t('download.quickDownload.willInstallVersion', {
                                                version: datapackTarget.version.name,
                                            })}
                                        </span>
                                    </>
                                )}
                            </div>
                            <div className="dl-qd-divider">
                                <span>{t('download.quickDownload.manualDownload')}</span>
                            </div>
                        </>
                    ) : scopedInstance && !localOnly && instanceQuickTarget ? (
                        <>
                            <div className="dl-qd-quick-install">
                                <button
                                    type="button"
                                    className="btn primary dl-qd-install-btn"
                                    onClick={() => {
                                        onDownloadVersion(
                                            instanceQuickTarget.token,
                                            instanceQuickTarget.version.id,
                                            'instance',
                                        );
                                        onClose();
                                    }}
                                >
                                    <SvgIcon src={downloadIcon} className="dl-mr-btn-ico" />
                                    {t('download.quickDownload.installToScoped', { name: scopedInstance.name })}
                                </button>
                                <span className="dl-qd-install-meta">
                                    {scopedInstance.minecraft} · {scopedInstance.loader || t('download.quickDownload.vanilla')} ·{' '}
                                    {instanceQuickTarget.version.name}
                                </span>
                            </div>
                            <div className="dl-qd-divider">
                                <span>{t('download.quickDownload.manualDownload')}</span>
                            </div>
                        </>
                    ) : null}

                    {loadingAll ? (
                        <div className="dl-qd-loading">{t('download.quickDownload.loadingAll')}</div>
                    ) : loadError ? (
                        <div className="dl-qd-loading">{loadError}</div>
                    ) : versionItems.length === 0 ? (
                        <div className="dl-qd-loading">{t('download.quickDownload.noFiles')}</div>
                    ) : (
                        <>
                            <div
                                className={`dl-qd-pickers${availableLoaders.length === 0 ? ' is-single' : ''}`}
                            >
                                {/* 游戏版本选择器（与 AppSelect 样式及三态高亮完全同步） */}
                                <div className="dl-qd-drop" ref={gameDropRef}>
                                    <button
                                        type="button"
                                        className={`app-select-trigger dl-qd-trigger${gameMenuOpen ? ' is-open' : ''}`}
                                        aria-haspopup="listbox"
                                        aria-expanded={gameMenuOpen}
                                        onClick={() => {
                                            setLoaderMenuOpen(false);
                                            setGameMenuOpen((cur) => {
                                                const next = !cur;
                                                if (next) setActiveGameId(selectedGame || null);
                                                return next;
                                            });
                                        }}
                                    >
                                        <span className="app-select-label dl-qd-trigger-text">
                                            {selectedGame || t('download.quickDownload.selectGameVersion')}
                                        </span>
                                        <svg
                                            className="app-select-caret"
                                            viewBox="0 0 16 16"
                                            fill="none"
                                            stroke="currentColor"
                                            strokeWidth="1.75"
                                            strokeLinecap="round"
                                            strokeLinejoin="round"
                                            aria-hidden="true"
                                        >
                                            <path d="M5 6.2 8 3.2 11 6.2" />
                                            <path d="M5 9.8 8 12.8 11 9.8" />
                                        </svg>
                                    </button>

                                    {gamePopPresence.mounted ? (
                                        <div
                                            className={`dl-qd-pop dl-qd-gv-pop${gamePopPresence.closing ? ' is-closing' : ''}`}
                                            role="listbox"
                                            aria-label={t('download.quickDownload.selectGameVersion')}
                                        >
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
                                                        value={gameSearch}
                                                        onChange={(event) => setGameSearch(event.target.value)}
                                                    />
                                                </div>

                                                <div className="dl-gv-list-wrap">
                                                    <div
                                                        className="dl-gv-list"
                                                        onMouseLeave={() => setActiveGameId(null)}
                                                    >
                                                        {visibleGameOptions.length === 0 ? (
                                                            <span className="dl-gv-empty">{t('download.filters.noMatchVersion')}</span>
                                                        ) : (
                                                            visibleGameOptions.map((g) => {
                                                                const selected = g.id === selectedGame;
                                                                const active = g.id === activeGameId;
                                                                return (
                                                                    <button
                                                                        key={g.id}
                                                                        type="button"
                                                                        role="option"
                                                                        aria-selected={selected}
                                                                        className={`dl-gv-item${selected ? ' is-selected' : ''}${active ? ' is-active' : ''}`}
                                                                        onMouseEnter={() => setActiveGameId(g.id)}
                                                                        onClick={() => {
                                                                            setSelectedGame(g.id);
                                                                            setGameMenuOpen(false);
                                                                        }}
                                                                    >
                                                                        <span className="dl-gv-item-label">
                                                                            {g.id}
                                                                        </span>
                                                                        {selected ? (
                                                                            <span
                                                                                className="dl-filter-row-check"
                                                                                aria-hidden="true"
                                                                            >
                                                                                <SvgIcon src={checkIcon} />
                                                                            </span>
                                                                        ) : null}
                                                                    </button>
                                                                );
                                                            })
                                                        )}
                                                    </div>
                                                </div>

                                                {hasReleaseGames ? (
                                                    <label className="dl-gv-all">
                                                        <input
                                                            type="checkbox"
                                                            className="dl-gv-checkbox"
                                                            checked={showAllGames}
                                                            onChange={(event) =>
                                                                setShowAllGames(event.target.checked)
                                                            }
                                                        />
                                                        <span>{t('download.filters.showAllVersions')}</span>
                                                    </label>
                                                ) : null}
                                            </div>
                                        </div>
                                    ) : null}
                                </div>

                                {/* 加载器选择器 */}
                                {availableLoaders.length > 0 ? (
                                    <div className="dl-qd-drop" ref={loaderDropRef}>
                                        <button
                                            type="button"
                                            className={`app-select-trigger dl-qd-trigger${loaderMenuOpen ? ' is-open' : ''}`}
                                            aria-haspopup="listbox"
                                            aria-expanded={loaderMenuOpen}
                                            onClick={() => {
                                                setGameMenuOpen(false);
                                                setLoaderMenuOpen((cur) => {
                                                    const next = !cur;
                                                    if (next) setActiveLoader(selectedLoader || null);
                                                    return next;
                                                });
                                            }}
                                        >
                                            <span className="dl-qd-trigger-loader">
                                                {selectedLoaderIcon ? (
                                                    <span
                                                        className="dl-tag-icon"
                                                        style={
                                                            selectedLoaderIcon.color
                                                                ? { color: selectedLoaderIcon.color }
                                                                : undefined
                                                        }
                                                    >
                                                        <SvgIcon src={selectedLoaderIcon.src} />
                                                    </span>
                                                ) : null}
                                                <span className="app-select-label dl-qd-trigger-text">
                                                    {selectedLoader ? formatLoaderLabel(selectedLoader) : t('download.quickDownload.selectLoader')}
                                                </span>
                                            </span>
                                            <svg
                                                className="app-select-caret"
                                                viewBox="0 0 16 16"
                                                fill="none"
                                                stroke="currentColor"
                                                strokeWidth="1.75"
                                                strokeLinecap="round"
                                                strokeLinejoin="round"
                                                aria-hidden="true"
                                            >
                                                <path d="M5 6.2 8 3.2 11 6.2" />
                                                <path d="M5 9.8 8 12.8 11 9.8" />
                                            </svg>
                                        </button>

                                        {loaderPopPresence.mounted ? (
                                            <div
                                                className={`dl-qd-pop dl-qd-loader-pop${loaderPopPresence.closing ? ' is-closing' : ''}`}
                                                role="listbox"
                                                aria-label={t('download.quickDownload.selectLoader')}
                                                onMouseLeave={() => setActiveLoader(null)}
                                            >
                                                {availableLoaders.map((loader) => {
                                                    const selected = loader === selectedLoader;
                                                    const active = loader === activeLoader;
                                                    const icon = getLoaderIcon(loader);
                                                    return (
                                                        <button
                                                            key={loader}
                                                            type="button"
                                                            role="option"
                                                            aria-selected={selected}
                                                            className={`dl-gv-item${selected ? ' is-selected' : ''}${active ? ' is-active' : ''}`}
                                                            onMouseEnter={() => setActiveLoader(loader)}
                                                            onClick={() => {
                                                                setSelectedLoader(loader);
                                                                setLoaderMenuOpen(false);
                                                            }}
                                                        >
                                                            <span className="dl-qd-loader-opt">
                                                                {icon ? (
                                                                    <span
                                                                        className="dl-tag-icon"
                                                                        style={
                                                                            icon.color
                                                                                ? { color: icon.color }
                                                                                : undefined
                                                                        }
                                                                    >
                                                                        <SvgIcon src={icon.src} />
                                                                    </span>
                                                                ) : null}
                                                                <span>{formatLoaderLabel(loader)}</span>
                                                            </span>
                                                            {selected ? (
                                                                <span
                                                                    className="dl-filter-row-check"
                                                                    aria-hidden="true"
                                                                >
                                                                    <SvgIcon src={checkIcon} />
                                                                </span>
                                                            ) : null}
                                                        </button>
                                                    );
                                                })}
                                            </div>
                                        ) : null}
                                    </div>
                                ) : null}
                            </div>

                            <div className="dl-qd-section-title">{t('download.quickDownload.compatVersions')}</div>

                            {compatibleEntries.length === 0 ? (
                                <div className="dl-qd-empty">{t('download.quickDownload.noCompatFiles')}</div>
                            ) : (
                                <div className="dl-qd-list">
                                    {compatibleEntries.map((entry, idx) => {
                                        const primary = idx === 0;
                                        return (
                                            <div key={entry.version.id} className="dl-qd-row">
                                                <div className="dl-qd-row-main">
                                                    <div className="dl-qd-row-head">
                                                        <span className="dl-qd-row-name">
                                                            {entry.version.name}
                                                        </span>
                                                        <span
                                                            className={`dl-qd-badge is-${entry.channel}`}
                                                        >
                                                            {entry.label}
                                                        </span>
                                                    </div>
                                                    <div className="dl-qd-row-sub">
                                                        {entry.version.files.join(', ')}
                                                    </div>
                                                </div>

                                                {primary ? (
                                                    <button
                                                        type="button"
                                                        className="btn primary dl-qd-row-dl-primary"
                                                        onClick={() => {
                                                            if (!allVersions) return;
                                                            onDownloadVersion(
                                                                allVersions.token,
                                                                entry.version.id,
                                                                'local',
                                                            );
                                                            onClose();
                                                        }}
                                                    >
                                                        <SvgIcon src={downloadIcon} className="dl-mr-btn-ico" />
                                                        {t('download.downloadBtn')}
                                                    </button>
                                                ) : (
                                                    <button
                                                        type="button"
                                                        className="dl-qd-row-dl-icon"
                                                        aria-label={t('download.quickDownload.downloadVersionAria', { name: entry.version.name })}
                                                        data-tip={t('download.quickDownload.downloadChannelTip', { label: entry.label })}
                                                        onClick={() => {
                                                            if (!allVersions) return;
                                                            onDownloadVersion(
                                                                allVersions.token,
                                                                entry.version.id,
                                                                'local',
                                                            );
                                                            onClose();
                                                        }}
                                                    >
                                                        <SvgIcon src={downloadIcon} />
                                                    </button>
                                                )}
                                            </div>
                                        );
                                    })}
                                </div>
                            )}

                            <div className="dl-qd-footer">
                                <button
                                    type="button"
                                    className="dl-qd-all-btn"
                                    onClick={() => {
                                        onClose();
                                        onOpenAllVersions();
                                    }}
                                >
                                    {t('download.quickDownload.viewAllVersions')}
                                </button>
                            </div>
                        </>
                    )}
                </div>
            </div>
        </div>,
        document.body,
    );
}
