import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
    getContentDetail,
    installLoader,
    installVanilla,
    listContentVersions,
    listLoaders,
    listVanillaThemes,
    listVanillaVersions,
    queueContentVersion,
    searchContent,
    toggleBookmark,
    type ContentDetailInfo,
    type SearchContentFilters,
} from '../api/commands/content';
import { isDemoMode } from '../api/invoke';
import { AppSelect } from '../components/AppInput';
import SplitPage from '../components/SplitPage';
import SvgIcon from '../components/SvgIcon';
import ContentDetail from './download/ContentDetail';
import VanillaInstallPage from './download/VanillaInstallPage';
import VanillaVersionList from './download/VanillaVersionList';
import ContentCard from './download/ContentCard';
import AddToInstanceDialog from './download/AddToInstanceDialog';
import FilterPanel, { type ExtraFilterGroup } from './download/FilterPanel';
import SearchRow from './download/SearchRow';
import ActiveFilters from './download/ActiveFilters';
import InstancePicker from './download/InstancePicker';
import DownloadPrompts from './download/DownloadPrompts';
import Pager from './download/Pager';
import {
    getCachedDetail,
    getCachedSearch,
    getCachedVanilla,
    getCachedVersions,
    getCategoryQuery,
    getRememberedDownloadFilters,
    makeSearchCacheKey,
    makeVersionsCacheKey,
    setCachedDetail,
    setCachedSearch,
    setCachedVanilla,
    setCachedVersions,
    setCategoryQuery,
    setRememberedPickInstanceId,
} from './download/searchCache';
import { formatDefaultInstanceName, LOADER_DEFS, SUPPORTED_LOADERS, versionAtLeast } from './download/loaders';
import {
    DATAPACK_CATEGORY_OPTIONS,
    isHiddenInModFilter,
    isModLoaderTag,
    MOD_CATEGORY_OPTIONS,
    MOD_LOADER_OPTIONS,
    MODPACK_CATEGORY_OPTIONS,
    MODPACK_LOADER_OPTIONS,
    RESOURCEPACK_CATEGORY_OPTIONS,
    RESOURCEPACK_FEATURE_OPTIONS,
    RESOURCEPACK_RESOLUTION_OPTIONS,
    SHADER_CATEGORY_OPTIONS,
    SHADER_FEATURE_OPTIONS,
    SHADER_LOADER_OPTIONS,
    SHADER_PERFORMANCE_OPTIONS,
} from './download/modIcons';
import datapackIcon from '../assets/icons/download/datapack.svg';
import cubeIcon from '../assets/icons/ui/cube.svg';
import gridIcon from '../assets/icons/ui/grid.svg';
import listIcon from '../assets/icons/ui/list.svg';
import navBookmarks from '../assets/icons/nav/nav-bookmarks.svg';
import modIcon from '../assets/icons/download/mod.svg';
import modpackIcon from '../assets/icons/download/modpack.svg';
import resourcepackIcon from '../assets/icons/download/resourcepack.svg';
import shaderIcon from '../assets/icons/download/shader.svg';
import vanillaIcon from '../assets/icons/download/vanilla.svg';
import { useLauncher } from '../state/launcher';
import { useNavigation, type DownloadDetailTarget } from '../shell/navigation';
import { useToast } from '../shell/toast';
import { getPreferReleaseDownload, pickPreferredVersion } from '../shell/downloadPrefs';
import { useI18n } from '../i18n';
import type {
    ContentItem,
    InstanceInfo,
    ResourceVersionInfo,
    ResourceVersionsInfo,
    VanillaVersionInfo,
} from '../types/launcher';
import {
    groupVersions,
    isAprilFoolsVersion,
    loadCachedVanillaThemes,
    saveCachedVanillaThemes,
    type VanillaThemeMap,
} from './vanillaThemes';
import './DownloadPage.css';

/** 左栏内容分区；「原版游戏」单独成组。 */
const SECTIONS = [
    ['mod', 'download.sections.mod'],
    ['modpack', 'download.sections.modpack'],
    ['resourcepack', 'download.sections.resourcepack'],
    ['shader', 'download.sections.shader'],
    ['datapack', 'download.sections.datapack'],
] as const;

const SECTION_ICONS: Record<string, string> = {
    vanilla: vanillaIcon,
    mod: modIcon,
    modpack: modpackIcon,
    resourcepack: resourcepackIcon,
    shader: shaderIcon,
    datapack: datapackIcon,
};

type SectionKey = 'vanilla' | (typeof SECTIONS)[number][0];

const CONTENT_SECTIONS: SectionKey[] = SECTIONS.map(([key]) => key);
/** 显式表示用户选择了「不选择实例」，区别于首次进入尚未同步主页实例的空串。 */
const NO_INSTANCE = '__none__';

/** 实例的加载器主名：`Fabric 0.16.9` → `fabric`；原版实例统一成 `vanilla` */
function instanceLoaderKey(instance: InstanceInfo): string {
    const head =
        instance.loader
            .trim()
            .split(/[\s_/]+/)[0]
            ?.toLowerCase() ?? '';
    if (head.length === 0 || head.includes('原版') || head.includes('vanilla')) return 'vanilla';
    return head;
}

/**
 * 内容分区筛选：模组按实例版本 + 加载器、资源包 / 数据包按实例游戏版本、光影包区分 Iris / OptiFine、
 * 整合包统一走筛选面板服务端筛选。
 */
function contentFilter(
    category: string,
    instance?: InstanceInfo,
): { game: string; loader: string } {
    if (category === 'modpack') return { game: '', loader: '' };
    if (!instance) return { game: '', loader: '' };
    if (category === 'resourcepack' || category === 'datapack') return { game: instance.minecraft, loader: '' };
    if (category !== 'mod' && category !== 'shader') return { game: '', loader: '' };
    const loader = instanceLoaderKey(instance);
    if (category === 'shader') {
        const optifine = loader === 'forge' || loader === 'vanilla';
        return { game: instance.minecraft, loader: optifine ? 'optifine' : 'iris' };
    }
    return { game: instance.minecraft, loader };
}

/** 分区 key -> 语言包 key */
const CATEGORY_LABELS: Record<string, string> = {
    vanilla: 'download.sections.vanilla',
    mod: 'download.sections.mod',
    modpack: 'download.sections.modpack',
    resourcepack: 'download.sections.resourcepack',
    shader: 'download.sections.shader',
    datapack: 'download.sections.datapack',
};

/** 下载量字符串（38.2M / 1.68亿 等）换算成可比较的数值。 */
function downloadWeight(value: string): number {
    const matched = value.replace(/,/g, '').match(/([\d.]+)\s*([KMB万亿]?)/i);
    if (!matched) return 0;
    const amount = Number.parseFloat(matched[1]);
    if (Number.isNaN(amount)) return 0;
    const unit = matched[2].toUpperCase();
    const scale =
        unit === 'B' ? 1e9 : unit === 'M' ? 1e6 : unit === 'K' ? 1e3 : unit === '亿' ? 1e8 : unit === '万' ? 1e4 : 1;
    return amount * scale;
}

/** 下载页：原版安装与内容搜索。 */
export default function DownloadPage({
    onImportPack,
    initialDetail,
    onInitialDetailConsumed,
}: {
    onImportPack: () => void;
    initialDetail?: DownloadDetailTarget | null;
    onInitialDetailConsumed?: () => void;
}) {
    const { overview, instances: instanceCatalog, bookmarks, tasks, refreshState, refreshTasks } = useLauncher();
    const { notify } = useToast();
    const demo = isDemoMode();
    const { openDiscoverBookmarks } = useNavigation();
    const { t } = useI18n();
    // 左栏分区：内容页直接对应 category，安装类页面单独处理
    const [section, setSection] = useState<SectionKey>('mod');
    const isContentSection = CONTENT_SECTIONS.includes(section);
    const [vanillaTaskId, setVanillaTaskId] = useState<string | null>(null);

    useEffect(() => {
        if (!vanillaTaskId) return;
        const task = tasks.find((item) => item.id === vanillaTaskId);
        if (task?.status === 'succeeded') notify(t('download.taskSucceeded', { name: task.name }));
        else if (task?.status === 'failed') notify(task.error?.message ?? t('download.taskFailed', { name: task.name }));
        else if (task?.status === 'cancelled') notify(t('download.taskCancelled', { name: task.name }));
        else return;
        setVanillaTaskId(null);
    }, [notify, t, tasks, vanillaTaskId]);

    const remembered = useMemo(() => getRememberedDownloadFilters(), []);
    const category = isContentSection ? section : 'mod';
    const [query, setQuery] = useState(() => getCategoryQuery('mod'));
    const [results, setResults] = useState<ContentItem[]>([]);
    const [searching, setSearching] = useState(false);
    const [selected, setSelected] = useState<ContentItem | null>(null);
    const [detail, setDetail] = useState<ContentDetailInfo | null>(null);
    const [detailLoading, setDetailLoading] = useState(false);
    const [detailError, setDetailError] = useState('');
    const [versions, setVersions] = useState<ResourceVersionsInfo | null>(null);
    const [versionsLoading, setVersionsLoading] = useState(false);
    const [versionsExiting, setVersionsExiting] = useState(false);
    const [versionsHint, setVersionsHint] = useState(() => t('download.versionsNotLoaded'));
    const [versionId, setVersionId] = useState('');
    const [targetMode, setTargetMode] = useState('instance');
    const detailReqSeq = useRef(0);
    const versionReqSeq = useRef(0);
    const searchReqSeq = useRef(0);
    const lastSearchKeyRef = useRef('');
    const [listWaveBatch, setListWaveBatch] = useState(0);
    const [listExiting, setListExiting] = useState(false);
    const resultsCountRef = useRef(0);
    const versionsCountRef = useRef(0);
    const dlRef = useRef<HTMLDivElement>(null);
    const vdRef = useRef<HTMLDivElement>(null);
    const scrollAnimFrame = useRef<number | null>(null);
    /** 进入详情/安装页前分别记住各自列表的滚动位置，退出返回时精确还原 */
    const savedContentScrollTopRef = useRef(0);
    const savedVanillaScrollTopRef = useRef(0);
    const pendingScrollTopRef = useRef<number | null>(null);

    const getScrollContainer = () =>
        (dlRef.current ?? vdRef.current)?.closest('.split-content') ?? null;

    const cancelScrollAnim = () => {
        if (scrollAnimFrame.current !== null) {
            window.cancelAnimationFrame(scrollAnimFrame.current);
            scrollAnimFrame.current = null;
        }
    };

    resultsCountRef.current = results.length;
    versionsCountRef.current = versions?.items.length ?? 0;

    // Modrinth 式列表：排序 / 每页数量 / 页码 / 视图 / 侧栏筛选
    const [sort, setSort] = useState<'relevance' | 'downloads' | 'name'>('relevance');
    const pageSize = 20;
    const [pageIndex, setPageIndex] = useState(0);
    const [view, setView] = useState<'list' | 'grid'>('list');
    /** 按哪个实例筛选内容：默认跟随主页启动实例，可在右上角切换 */
    const [pickInstanceId, setPickInstanceId] = useState(() => remembered.pickInstanceId);
    const [instanceOpen, setInstanceOpen] = useState(false);
    const [activeTags, setActiveTags] = useState<string[]>([]);
    const [excludedTags, setExcludedTags] = useState<string[]>([]);
    const [selectedGameVersions, setSelectedGameVersions] = useState<string[]>([]);
    const [railQuery, setRailQuery] = useState('');
    const [filterOpen, setFilterOpen] = useState(false);
    const filterRef = useRef<HTMLDivElement>(null);

    const [vanilla, setVanilla] = useState<VanillaVersionInfo[]>(() => getCachedVanilla() ?? []);
    const [wikiThemes, setWikiThemes] = useState<VanillaThemeMap>(() => loadCachedVanillaThemes());
    const [vanillaHint, setVanillaHint] = useState(() => {
        const cached = getCachedVanilla();
        return cached
            ? t('download.vanilla.loadedCount', { count: cached.length })
            : t('download.vanilla.loadingList');
    });
    /** 三个版本抽屉的开合状态，默认展开正式版 */
    const [openVanilla, setOpenVanilla] = useState<Record<string, boolean>>({ release: true });
    const [vanillaQuery, setVanillaQuery] = useState('');
    /** 点进版本后进入的安装页；null 表示还在版本列表 */
    const [vanillaPick, setVanillaPick] = useState<VanillaVersionInfo | null>(null);
    const [instanceName, setInstanceName] = useState('');
    const [pickVersions, setPickVersions] = useState<Record<string, string[]>>({});
    const [pickLoader, setPickLoader] = useState<Record<string, string>>({});
    const [openPick, setOpenPick] = useState<string | null>(null);
    const [pickLoading, setPickLoading] = useState(false);
    const [loadingLoaders, setLoadingLoaders] = useState<Record<string, boolean>>({});
    const [failedLoaders, setFailedLoaders] = useState<Record<string, boolean>>({});
    const vanillaPickSeq = useRef(0);
    /** 右栏切换：先向左/右滑出旧页，再从另一侧滑入新页 */
    const [slideOut, setSlideOut] = useState<null | 'left' | 'right'>(null);
    const [enterAnim, setEnterAnim] = useState<null | 'forward' | 'back'>(null);
    const slideTimers = useRef<number[]>([]);

    const [prompt, setPrompt] = useState<'download' | null>(null);
    /** 快速下载弹窗触发手动目录选择时，暂存对应的 token 与 versionId（兼容已选实例时下任意版本） */
    const pendingDownloadRef = useRef<{ token: string; versionId: string } | null>(null);

    useEffect(() => {
        let alive = true;
        if (!getCachedVanilla()) {
            void listVanillaVersions().then((vanillaResult) => {
                if (!alive) return;
                setCachedVanilla(vanillaResult);
                setVanilla(vanillaResult);
                setVanillaHint(t('download.vanilla.loadedCount', { count: vanillaResult.length }));
            }).catch((error) => {
                if (alive) setVanillaHint(t('download.vanilla.loadFailed', { error: String(error) }));
            });
        }
        void listVanillaThemes(false).then((themes) => {
            if (!alive || Object.keys(themes).length === 0) return;
            setWikiThemes(themes);
            saveCachedVanillaThemes(themes);
        }).catch(() => {
            // Wiki 不可达时静默回退到本地缓存与内置主题表
        });
        return () => {
            alive = false;
        };
    }, []);

    /** 四个抽屉：正式版 / 快照版 / 愚人节版 / 远古版，各自按发布时间倒序并按主题更新分组 */
    const vanillaDrawers = useMemo(() => {
        const keyword = vanillaQuery.trim().toLowerCase();
        const allReleases = vanilla.filter((item) => item.type === 'release');
        const matched = vanilla.filter((item) => item.id.toLowerCase().includes(keyword));
        return [
            { key: 'release', label: t('download.vanilla.release'), items: matched.filter((item) => item.type === 'release') },
            {
                key: 'snapshot',
                label: t('download.vanilla.snapshot'),
                items: matched.filter((item) => item.type === 'snapshot' && !isAprilFoolsVersion(item)),
            },
            {
                key: 'april_fools',
                label: t('download.vanilla.aprilFools'),
                items: matched.filter((item) => isAprilFoolsVersion(item)),
            },
            {
                key: 'old',
                label: t('download.vanilla.old'),
                items: matched.filter((item) => item.type === 'old_beta' || item.type === 'old_alpha'),
            },
        ].map((drawer) => ({ ...drawer, groups: groupVersions(drawer.items, wikiThemes, allReleases) }));
    }, [vanilla, vanillaQuery, wikiThemes, t]);

    const currentInstance = instanceCatalog?.items.find((item) => item.id === overview?.selectedInstanceId);
    /** 当前用于筛选内容的实例：用户显式选「不选择实例」时为 undefined；未手动切过时跟随主页启动实例 */
    const contentInstance =
        pickInstanceId === NO_INSTANCE
            ? undefined
            : instanceCatalog?.items.find((item) => item.id === pickInstanceId) ?? currentInstance;

    useEffect(() => {
        if (pickInstanceId.length > 0) return;
        if (overview?.selectedInstanceId) {
            setPickInstanceId(overview.selectedInstanceId);
            setRememberedPickInstanceId(overview.selectedInstanceId);
        }
    }, [overview?.selectedInstanceId, pickInstanceId]);

    /** 运行环境类标签单独成组，其余标签归到“类别”。 */
    const ENV_TAGS = ['客户端', '服务端', '客户端或服务端', '通用'];

    /** 全部内容分区（模组 / 整合包 / 资源包 / 光影包 / 数据包）统一走 Modrinth 服务端多条件筛选。 */
    const isServerFilteredCategory = (targetCategory: string) =>
        targetCategory === 'mod' ||
        targetCategory === 'modpack' ||
        targetCategory === 'resourcepack' ||
        targetCategory === 'shader' ||
        targetCategory === 'datapack';

    /** 构造发往后端的服务端筛选条件（先筛选后出结果）。 */
    const buildServerSearchFilters = (
        targetCategory: string,
        targetInstance: InstanceInfo | undefined,
        nextActiveTags: string[],
        nextExcludedTags: string[],
        nextGameVersions: string[],
    ): SearchContentFilters | undefined => {
        if (!isServerFilteredCategory(targetCategory)) return undefined;
        const scopedByInstance = targetCategory !== 'modpack' && Boolean(targetInstance);
        const includeLoaders =
            scopedByInstance || targetCategory === 'resourcepack' || targetCategory === 'datapack'
                ? []
                : nextActiveTags.filter((tag) => isModLoaderTag(tag));
        const excludeLoaders =
            scopedByInstance || targetCategory === 'resourcepack' || targetCategory === 'datapack'
                ? []
                : nextExcludedTags.filter((tag) => isModLoaderTag(tag));
        const includeCategories = nextActiveTags.filter((tag) => !isModLoaderTag(tag));
        const excludeCategories = nextExcludedTags.filter((tag) => !isModLoaderTag(tag));
        const gameVersions = scopedByInstance ? [] : nextGameVersions;
        return {
            gameVersions: gameVersions.length > 0 ? gameVersions : undefined,
            loaders: includeLoaders.length > 0 ? includeLoaders : undefined,
            excludedLoaders: excludeLoaders.length > 0 ? excludeLoaders : undefined,
            categories: includeCategories.length > 0 ? includeCategories : undefined,
            excludedCategories: excludeCategories.length > 0 ? excludeCategories : undefined,
        };
    };

    const tagCounts = useMemo((): [string, number | undefined][] => {
        if (isServerFilteredCategory(category)) return [];
        const counter = new Map<string, number>();
        results.forEach((item) =>
            item.tags.forEach((tag) => {
                if (isHiddenInModFilter(tag)) return;
                counter.set(tag, (counter.get(tag) ?? 0) + 1);
            }),
        );
        return [...counter.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    }, [results, category]);

    const envTags: [string, number | undefined][] =
        isServerFilteredCategory(category) ? [] : tagCounts.filter(([tag]) => ENV_TAGS.includes(tag));
    /** 模组 / 光影包（不选实例时）与整合包分区展示完整预设加载器列表；选了实例或资源包 / 数据包隐藏加载器筛选。 */
    const loaderTags: [string, number | undefined][] =
        category === 'mod'
            ? contentInstance
                ? []
                : MOD_LOADER_OPTIONS.map((tag) => [tag, undefined])
            : category === 'modpack'
                ? MODPACK_LOADER_OPTIONS.map((tag) => [tag, undefined])
                : category === 'shader'
                    ? contentInstance
                        ? []
                        : SHADER_LOADER_OPTIONS.map((tag) => [tag, undefined])
                    : category === 'resourcepack' || category === 'datapack'
                        ? []
                        : tagCounts.filter(([tag]) => !ENV_TAGS.includes(tag) && isModLoaderTag(tag));
    /** 各内容分区使用完整预设类别列表，由服务端先筛选再返回结果。 */
    const kindTags: [string, number | undefined][] =
        category === 'mod'
            ? MOD_CATEGORY_OPTIONS.map((tag) => [tag, undefined])
            : category === 'modpack'
                ? MODPACK_CATEGORY_OPTIONS.map((tag) => [tag, undefined])
                : category === 'resourcepack'
                    ? RESOURCEPACK_CATEGORY_OPTIONS.map((tag) => [tag, undefined])
                    : category === 'shader'
                        ? SHADER_CATEGORY_OPTIONS.map((tag) => [tag, undefined])
                        : category === 'datapack'
                            ? DATAPACK_CATEGORY_OPTIONS.map((tag) => [tag, undefined])
                            : tagCounts.filter(([tag]) => !ENV_TAGS.includes(tag) && !isModLoaderTag(tag));
    /** 资源包与光影包的额外筛选分组，对齐 Modrinth 分类。 */
    const extraFilterGroups: ExtraFilterGroup[] =
        category === 'resourcepack'
            ? [
                  {
                      title: t('download.filters.features'),
                      entries: RESOURCEPACK_FEATURE_OPTIONS.map((tag) => [tag, undefined]),
                      withIcons: true,
                  },
                  {
                      title: t('download.filters.resolution'),
                      entries: RESOURCEPACK_RESOLUTION_OPTIONS.map((tag) => [tag, undefined]),
                      withIcons: false,
                  },
              ]
            : category === 'shader'
                ? [
                      {
                          title: t('download.filters.features'),
                          entries: SHADER_FEATURE_OPTIONS.map((tag) => [tag, undefined]),
                          withIcons: true,
                      },
                      {
                          title: t('download.filters.performance'),
                          entries: SHADER_PERFORMANCE_OPTIONS.map((tag) => [tag, undefined]),
                          withIcons: true,
                      },
                  ]
                : [];

    const filteredResults = useMemo(() => {
        const keyword = railQuery.trim().toLowerCase();
        const isServerFiltered = isServerFilteredCategory(category);
        const includeLoaders = isServerFiltered ? [] : activeTags.filter((tag) => isModLoaderTag(tag));
        const includeOthers = isServerFiltered ? [] : activeTags.filter((tag) => !isModLoaderTag(tag));
        const localExcluded = isServerFiltered ? [] : excludedTags;
        const rows = results.filter((item) => {
            const loadersOk =
                includeLoaders.length === 0 || includeLoaders.some((tag) => item.tags.includes(tag));
            const othersOk = includeOthers.every((tag) => item.tags.includes(tag));
            const excludedOk = localExcluded.every((tag) => !item.tags.includes(tag));
            const keywordOk =
                keyword.length === 0 ||
                [item.name, item.description, item.author].some((field) => field.toLowerCase().includes(keyword));
            return loadersOk && othersOk && excludedOk && keywordOk;
        });
        if (sort === 'downloads') rows.sort((a, b) => downloadWeight(b.downloads) - downloadWeight(a.downloads));
        else if (sort === 'name') rows.sort((a, b) => a.name.localeCompare(b.name));
        return rows;
    }, [results, category, activeTags, excludedTags, railQuery, sort]);

    const resultPageCount = Math.max(1, Math.ceil(filteredResults.length / pageSize));
    const resultPage = Math.min(pageIndex, resultPageCount - 1);
    const visibleResults = filteredResults.slice(resultPage * pageSize, resultPage * pageSize + pageSize);

    /** 平滑缓动回顶（easeOutCubic，约 320ms），遵循系统减少动态偏好 */
    const smoothScrollToTop = () => {
        const scroller = dlRef.current?.closest('.split-content');
        if (!scroller) return;
        if (scrollAnimFrame.current !== null) {
            window.cancelAnimationFrame(scrollAnimFrame.current);
            scrollAnimFrame.current = null;
        }
        const startTop = scroller.scrollTop;
        if (startTop <= 1) return;
        if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
            scroller.scrollTo({ top: 0 });
            return;
        }
        const duration = Math.min(380, Math.max(220, startTop * 0.28));
        const startTime = performance.now();
        const step = (now: number) => {
            const elapsed = now - startTime;
            const t = Math.min(1, elapsed / duration);
            const eased = 1 - Math.pow(1 - t, 3);
            scroller.scrollTop = startTop * (1 - eased);
            if (t < 1) {
                scrollAnimFrame.current = window.requestAnimationFrame(step);
            } else {
                scrollAnimFrame.current = null;
            }
        };
        scrollAnimFrame.current = window.requestAnimationFrame(step);
    };

    const handlePageChange = (nextPage: number) => {
        setPageIndex(nextPage);
        smoothScrollToTop();
    };

    const toggleTag = (tag: string) => {
        const nextExcluded = excludedTags.filter((entry) => entry !== tag);
        const nextActive = activeTags.includes(tag)
            ? activeTags.filter((entry) => entry !== tag)
            : [...activeTags, tag];
        setExcludedTags(nextExcluded);
        setActiveTags(nextActive);
        setPageIndex(0);
        if (isServerFilteredCategory(category)) {
            const nextFilters = buildServerSearchFilters(
                category,
                contentInstance,
                nextActive,
                nextExcluded,
                selectedGameVersions,
            );
            void search(category, query, undefined, false, false, nextFilters);
        }
    };

    const toggleExcludeTag = (tag: string) => {
        const nextActive = activeTags.filter((entry) => entry !== tag);
        const nextExcluded = excludedTags.includes(tag)
            ? excludedTags.filter((entry) => entry !== tag)
            : [...excludedTags, tag];
        setActiveTags(nextActive);
        setExcludedTags(nextExcluded);
        setPageIndex(0);
        if (isServerFilteredCategory(category)) {
            const nextFilters = buildServerSearchFilters(
                category,
                contentInstance,
                nextActive,
                nextExcluded,
                selectedGameVersions,
            );
            void search(category, query, undefined, false, false, nextFilters);
        }
    };

    const toggleGameVersion = (version: string) => {
        const nextVersions = selectedGameVersions.includes(version)
            ? selectedGameVersions.filter((entry) => entry !== version)
            : [...selectedGameVersions, version];
        setSelectedGameVersions(nextVersions);
        setPageIndex(0);
        if (category === 'modpack' || (isServerFilteredCategory(category) && !contentInstance)) {
            const nextFilters = buildServerSearchFilters(
                category,
                category === 'modpack' ? undefined : contentInstance,
                activeTags,
                excludedTags,
                nextVersions,
            );
            void search(category, query, undefined, false, false, nextFilters);
        }
    };

    const clearFilters = () => {
        setActiveTags([]);
        setExcludedTags([]);
        setSelectedGameVersions([]);
        setRailQuery('');
        setPageIndex(0);
        if (isServerFilteredCategory(category)) {
            const nextFilters = buildServerSearchFilters(category, contentInstance, [], [], []);
            void search(category, query, undefined, false, false, nextFilters);
        }
    };

    /** 切分区：只换 key，搜索等旧内容淡出、新内容就位后由 handleShownChange 触发。 */
    const selectSection = (key: string) => {
        if (key === 'bookmarks') {
            setFilterOpen(false);
            openDiscoverBookmarks();
            return;
        }
        if (key === section) return;
        // 切走时立即作废当前在途搜索，避免旧请求在过渡动画期间回写覆盖新分区
        searchReqSeq.current += 1;
        setFilterOpen(false);
        setSection(key as SectionKey);
    };

    /** 选实例：关掉弹层、记住它（空串表示「不选择实例」），条件变化时优先命中缓存或重搜 */
    const chooseInstance = (id: string) => {
        setInstanceOpen(false);
        const storedId = id.length === 0 ? NO_INSTANCE : id;
        setPickInstanceId(storedId);
        setRememberedPickInstanceId(storedId);
        const next = id.length === 0 ? undefined : instanceCatalog?.items.find((item) => item.id === id);
        let nextActive = activeTags;
        let nextExcluded = excludedTags;
        let nextVersions = selectedGameVersions;
        if (next) {
            // 选中具体实例时，自动清除手动勾选的加载器与游戏版本（改由实例的版本与加载器筛选）
            nextActive = activeTags.filter((tag) => !isModLoaderTag(tag));
            nextExcluded = excludedTags.filter((tag) => !isModLoaderTag(tag));
            nextVersions = [];
            setActiveTags(nextActive);
            setExcludedTags(nextExcluded);
            setSelectedGameVersions(nextVersions);
        }
        if (!CONTENT_SECTIONS.includes(section)) return;
        const nextFilters = buildServerSearchFilters(section, next, nextActive, nextExcluded, nextVersions);
        void search(
            section,
            query,
            contentFilter(section, next),
            false,
            false,
            nextFilters,
        );
    };

    /** SplitPage 换好内容后调用：恢复该分区自己的搜索词并优先命中缓存，条件未变不自动刷新。 */
    const handleShownChange = (shown: string) => {
        cancelScrollAnim();
        savedContentScrollTopRef.current = 0;
        savedVanillaScrollTopRef.current = 0;
        pendingScrollTopRef.current = null;
        if (!CONTENT_SECTIONS.includes(shown as SectionKey)) {
            searchReqSeq.current += 1;
            setSearching(false);
            setListExiting(false);
            return;
        }
        const nextQuery = getCategoryQuery(shown);
        setQuery(nextQuery);
        setActiveTags([]);
        setExcludedTags([]);
        setSelectedGameVersions([]);
        setRailQuery('');
        const emptyFilters = buildServerSearchFilters(shown, contentInstance, [], [], []);
        // 左栏切换已经由 SplitPage 完成了整栏淡出，切到新分区时跳过旧列表的延后退场动画
        void search(shown, nextQuery, undefined, false, true, emptyFilters);
    };

    const search = async (
        nextCategory: string = category,
        nextQuery: string = query,
        preset?: { game: string; loader: string },
        force = false,
        skipExit = false,
        filtersOverride?: SearchContentFilters,
    ) => {
        const filter = preset ?? contentFilter(nextCategory, contentInstance);
        const serverFilters =
            filtersOverride !== undefined
                ? filtersOverride
                : buildServerSearchFilters(nextCategory, contentInstance, activeTags, excludedTags, selectedGameVersions);
        const cacheKey = makeSearchCacheKey(nextCategory, nextQuery, filter.game, filter.loader, serverFilters);
        setCategoryQuery(nextCategory, nextQuery);

        // 非强制刷新且当前展示的正是同一组搜索过滤条件：保持现状不自动刷新
        if (!force && lastSearchKeyRef.current === cacheKey && !selected) {
            return;
        }

        // 非强制刷新时命中同条件缓存：直接恢复列表，不发起网络请求
        if (!force) {
            const cached = getCachedSearch(cacheKey);
            if (cached) {
                searchReqSeq.current += 1;
                lastSearchKeyRef.current = cacheKey;
                setSelected(null);
                setVersions(null);
                setListExiting(false);
                setSearching(false);
                setResults(cached.items);
                setListWaveBatch((n) => n + 1);
                setPageIndex(0);
                return;
            }
        }

        const seq = ++searchReqSeq.current;
        // 发起新搜索前立即清空 lastSearchKeyRef，避免加载未完成时快速切回原页误判为“当前已展示”而跳过缓存恢复与旧请求作废
        lastSearchKeyRef.current = '';
        const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        const shouldExit = !skipExit && !reducedMotion && !selected && resultsCountRef.current > 0;
        const exitMs = shouldExit ? Math.min(340, 200 + Math.min(resultsCountRef.current, 8) * 16) : 0;

        setSelected(null);
        setVersions(null);

        // 发起搜索请求与退场动画并行：不额外拉长等待时间
        const requestPromise = searchContent(
            nextCategory,
            nextQuery.trim(),
            filter.game,
            filter.loader,
            serverFilters,
        );

        if (shouldExit) {
            setListExiting(true);
            await new Promise<void>((resolve) => {
                window.setTimeout(resolve, exitMs);
            });
            if (seq !== searchReqSeq.current) return;
        }

        setListExiting(false);
        setSearching(true);
        setResults([]);
        setPageIndex(0);

        let result;
        try {
            result = await requestPromise;
        } catch (error) {
            if (seq === searchReqSeq.current) {
                setSearching(false);
                notify(error instanceof Error ? error.message : String(error));
            }
            return;
        }

        const scope = [filter.game, filter.loader].filter((value) => value.length > 0).join(' · ');
        const nextStatus = t('download.searchDoneStatus', {
            scope: scope.length > 0 ? `${scope} · ` : '',
            count: result.items.length,
        });
        setCachedSearch(cacheKey, { items: result.items, status: nextStatus });

        // 若用户已在请求途中切走，只保留缓存结果，绝不覆盖当前页面内容
        if (seq !== searchReqSeq.current) return;
        lastSearchKeyRef.current = cacheKey;
        setSearching(false);
        setResults(result.items);
        setListWaveBatch((n) => n + 1);
    };

    // 点击筛选面板以外的地方收起它
    useEffect(() => {
        if (!filterOpen) return;
        const onDown = (event: MouseEvent) => {
            if (filterRef.current && !filterRef.current.contains(event.target as Node)) setFilterOpen(false);
        };
        const onKey = (event: KeyboardEvent) => {
            if (event.key === 'Escape') setFilterOpen(false);
        };
        window.addEventListener('mousedown', onDown);
        window.addEventListener('keydown', onKey);
        return () => {
            window.removeEventListener('mousedown', onDown);
            window.removeEventListener('keydown', onKey);
        };
    }, [filterOpen]);

    const loadDetail = async (item: ContentItem, force = false) => {
        const seq = ++detailReqSeq.current;
        if (!force) {
            const cached = getCachedDetail(item.id);
            if (cached) {
                setDetail(cached);
                setDetailLoading(false);
                setDetailError('');
                return;
            }
        }
        setDetail(null);
        setDetailError('');
        setDetailLoading(true);
        try {
            const result = await getContentDetail(item.id);
            if (seq !== detailReqSeq.current) return;
            setCachedDetail(item.id, result);
            setDetail(result);
        } catch (error) {
            if (seq !== detailReqSeq.current) return;
            setDetail(null);
            setDetailError(error instanceof Error ? error.message : t('download.detailLoadFailed'));
        } finally {
            if (seq === detailReqSeq.current) {
                setDetailLoading(false);
            }
        }
    };

    const showDetail = (item: ContentItem) => {
        setSelected(item);
        setVersions(null);
        setVersionsHint(t('download.versionsLoading'));
        setVersionId('');
        setTargetMode(contentInstance ? 'instance' : 'local');
        void loadDetail(item);
        void loadVersions(item);
    };

    /** 列表 → 详情：先记录列表滚动位置，滑出旧列表后将详情页滚动到最上方再滑入 */
    const openContentDetail = (item: ContentItem) => {
        cancelScrollAnim();
        savedContentScrollTopRef.current = getScrollContainer()?.scrollTop ?? 0;
        runSlide(() => {
            pendingScrollTopRef.current = 0;
            showDetail(item);
        }, 'forward');
    };

    /** 详情 → 列表：反向滑回并还原打开详情前的列表滚动位置 */
    const closeContentDetail = () => {
        cancelScrollAnim();
        runSlide(() => {
            pendingScrollTopRef.current = savedContentScrollTopRef.current;
            setSelected(null);
        }, 'back');
    };

    const loadVersions = async (item: ContentItem, force = false) => {
        const seq = ++versionReqSeq.current;
        const filter = contentFilter(category, contentInstance);
        const cacheKey = makeVersionsCacheKey(item.id, filter.game, filter.loader);
        const applyResult = (result: ResourceVersionsInfo) => {
            setVersions(result);
            setVersionId(result.items[0]?.id ?? '');
            if (contentInstance && category !== 'modpack') {
                const compatScope =
                    category === 'resourcepack' || category === 'datapack'
                        ? result.game
                        : `${result.game} · ${result.loader}`;
                setVersionsHint(
                    result.items.length > 0
                        ? t('download.versionsCompatCount', { scope: compatScope, count: result.items.length })
                        : t('download.versionsNoCompat', { scope: compatScope }),
                );
            } else {
                setVersionsHint(
                    result.items.length > 0
                        ? t('download.versionsAllCount', { count: result.items.length })
                        : t('download.versionsNone'),
                );
            }
        };

        if (!force) {
            const cached = getCachedVersions(cacheKey);
            if (cached) {
                setVersionsExiting(false);
                setVersionsLoading(false);
                applyResult(cached);
                return;
            }
        }

        const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        const shouldExit = !reducedMotion && versionsCountRef.current > 0;
        const exitMs = shouldExit ? 260 : 0;

        setVersionsLoading(true);
        setVersionsHint(t('download.versionsLoading'));

        const requestPromise = listContentVersions(item.id, {
            requestId: `${item.id}-${seq}`,
            game: filter.game,
            loader: filter.loader,
        });

        if (shouldExit) {
            setVersionsExiting(true);
            await new Promise<void>((resolve) => {
                window.setTimeout(resolve, exitMs);
            });
            if (seq !== versionReqSeq.current) return;
            setVersionsExiting(false);
            setVersions(null);
        }

        try {
            const result = await requestPromise;
            if (seq !== versionReqSeq.current) return;
            setCachedVersions(cacheKey, result);
            applyResult(result);
        } catch (error) {
            if (seq !== versionReqSeq.current) return;
            setVersions(null);
            setVersionsHint(error instanceof Error ? error.message : t('download.versionsLoadFailed'));
        } finally {
            if (seq === versionReqSeq.current) {
                setVersionsExiting(false);
                setVersionsLoading(false);
            }
        }
    };

    const [addInstanceItem, setAddInstanceItem] = useState<ContentItem | null>(null);
    const [cardAddStates, setCardAddStates] = useState<Record<string, 'idle' | 'loading' | 'done'>>({});

    const queueDownload = async () => {
        if (!versions || versionId.length === 0) {
            notify(t('download.selectVersionFirst'));
            return;
        }
        const localOnly = !contentInstance || category === 'modpack' || category === 'datapack';
        if (localOnly || targetMode === 'local') {
            pendingDownloadRef.current = { token: versions.token, versionId };
            setPrompt('download');
            return;
        }
        try {
            const result = await queueContentVersion(
                versions.token,
                versionId,
                'instance',
                '',
                contentInstance.id,
            );
            void refreshTasks();
            notify(result.message || t('download.installSubmittedTo', { name: contentInstance.displayName }));
        } catch (error) {
            notify(error instanceof Error ? error.message : t('download.installSubmitFailed'));
        }
    };

    const queueQuickDownload = async (
        token: string,
        nextVersionId: string,
        mode: 'instance' | 'local',
        options?: { world?: string; instanceName?: string },
    ) => {
        if (!token || !nextVersionId) return;
        if (mode === 'instance') {
            if (category === 'modpack') {
                try {
                    const result = await queueContentVersion(
                        token,
                        nextVersionId,
                        'instance',
                        '',
                        '',
                        { instanceName: options?.instanceName },
                    );
                    void refreshTasks();
                    notify(result.message);
                } catch (error) {
                    notify(error instanceof Error ? error.message : t('download.installSubmitFailed'));
                }
                return;
            }
            if (!contentInstance) {
                notify(t('download.selectInstanceFirst'));
                return;
            }
            try {
                const result = await queueContentVersion(
                    token,
                    nextVersionId,
                    'instance',
                    '',
                    contentInstance.id,
                    options,
                );
                void refreshTasks();
                notify(result.message || t('download.installSubmittedTo', { name: contentInstance.displayName }));
            } catch (error) {
                notify(error instanceof Error ? error.message : t('download.installSubmitFailed'));
            }
            return;
        }
        pendingDownloadRef.current = { token, versionId: nextVersionId };
        setPrompt('download');
    };

    /** 模组 / 资源包 / 光影包列表卡片点击「添加到实例」：已选实例时直接下载安装，未选实例时弹出兼容实例选择窗。 */
    const handleAddContentToInstance = async (item: ContentItem, itemCategory: string) => {
        if (!contentInstance) {
            setAddInstanceItem(item);
            return;
        }
        const filter = contentFilter(itemCategory, contentInstance);
        if (itemCategory === 'mod' && filter.loader === 'vanilla') {
            notify(t('download.instanceHasNoLoader', { name: contentInstance.displayName }));
            return;
        }
        if (cardAddStates[item.id] === 'loading') return;

        setCardAddStates((prev) => ({ ...prev, [item.id]: 'loading' }));
        try {
            const game = filter.game;
            const loader = filter.loader;
            const cacheKey = makeVersionsCacheKey(item.id, game, loader);
            let versionResult = getCachedVersions(cacheKey);
            if (!versionResult) {
                versionResult = await listContentVersions(item.id, {
                    requestId: `${item.id}-quick-add`,
                    game,
                    loader,
                });
                setCachedVersions(cacheKey, versionResult);
            }
            const picked = pickPreferredVersion(versionResult.items, getPreferReleaseDownload());
            if (!picked || !versionResult.token) {
                notify(
                    t('download.noCompatVersionForInstance', {
                        instance: contentInstance.displayName,
                        game,
                        loader: contentInstance.loader,
                        name: item.name,
                    }),
                );
                setCardAddStates((prev) => ({ ...prev, [item.id]: 'idle' }));
                return;
            }
            await queueContentVersion(
                versionResult.token,
                picked.id,
                'instance',
                '',
                contentInstance.id,
            );
            void refreshTasks();
            notify(
                t('download.installedVersionToInstance', {
                    name: item.name,
                    version: picked.name,
                    instance: contentInstance.displayName,
                }),
            );
            setCardAddStates((prev) => ({ ...prev, [item.id]: 'done' }));
            const timer = window.setTimeout(() => {
                setCardAddStates((prev) =>
                    prev[item.id] === 'done' ? { ...prev, [item.id]: 'idle' } : prev,
                );
            }, 2500);
            slideTimers.current.push(timer);
        } catch (error) {
            notify(error instanceof Error ? error.message : t('download.installItemFailed', { name: item.name }));
            setCardAddStates((prev) => ({ ...prev, [item.id]: 'idle' }));
        }
    };

    /** 整合包列表卡片点击「安装」：按当前筛选条件直接安装最新兼容版本为新实例。 */
    const handleInstallModpack = async (item: ContentItem) => {
        if (cardAddStates[item.id] === 'loading') return;

        setCardAddStates((prev) => ({ ...prev, [item.id]: 'loading' }));
        try {
            const selectedLoaders = activeTags
                .filter((tag) => isModLoaderTag(tag))
                .map((tag) => tag.toLowerCase());
            const queryGame = selectedGameVersions.length === 1 ? selectedGameVersions[0] : '';
            const queryLoader = selectedLoaders.length === 1 ? selectedLoaders[0] : '';
            const cacheKey = makeVersionsCacheKey(item.id, queryGame, queryLoader);
            let versionResult = getCachedVersions(cacheKey);
            if (!versionResult) {
                versionResult = await listContentVersions(item.id, {
                    requestId: `${item.id}-quick-pack`,
                    game: queryGame,
                    loader: queryLoader,
                });
                setCachedVersions(cacheKey, versionResult);
            }

            let candidates = versionResult.items;
            if (selectedGameVersions.length > 0) {
                const gvSet = new Set(selectedGameVersions);
                const matched = candidates.filter((v) =>
                    (v.gameVersions ?? []).some((gv) => gvSet.has(gv)),
                );
                if (matched.length > 0) candidates = matched;
            }
            if (selectedLoaders.length > 0) {
                const loaderSet = new Set(selectedLoaders);
                const matched = candidates.filter((v) =>
                    (v.loaders ?? []).some((loader) => loaderSet.has(loader.toLowerCase())),
                );
                if (matched.length > 0) candidates = matched;
            }

            const picked = pickPreferredVersion(candidates, getPreferReleaseDownload());
            if (!picked || !versionResult.token) {
                notify(t('download.noModpackVersion', { name: item.name }));
                setCardAddStates((prev) => ({ ...prev, [item.id]: 'idle' }));
                return;
            }

            const sanitizedName = item.name
                .replace(/[\\/:*?"<>|]/g, '-')
                .replace(/\.+$/g, '')
                .trim();
            await queueContentVersion(
                versionResult.token,
                picked.id,
                'instance',
                '',
                '',
                { instanceName: sanitizedName || undefined },
            );
            void refreshTasks();
            notify(
                t('download.modpackInstallStarted', {
                    name: item.name,
                    version: picked.name,
                }),
            );
            setCardAddStates((prev) => ({ ...prev, [item.id]: 'done' }));
            const timer = window.setTimeout(() => {
                setCardAddStates((prev) =>
                    prev[item.id] === 'done' ? { ...prev, [item.id]: 'idle' } : prev,
                );
            }, 2500);
            slideTimers.current.push(timer);
        } catch (error) {
            notify(error instanceof Error ? error.message : t('download.installItemFailed', { name: item.name }));
            setCardAddStates((prev) => ({ ...prev, [item.id]: 'idle' }));
        }
    };

    /** 「添加到实例」弹窗内点击某个兼容实例右侧的安装按钮。 */
    const handleDialogInstallToInstance = async (
        instance: InstanceInfo,
        token: string,
        version: ResourceVersionInfo,
        world?: string,
    ) => {
        const result = await queueContentVersion(token, version.id, 'instance', '', instance.id, { world });
        void refreshTasks();
        notify(
            result.message ||
                t('download.installedBriefToInstance', { version: version.name, instance: instance.displayName }),
        );
    };

    const bookmark = async (item: ContentItem) => {
        const result = await toggleBookmark(item.id, item.name, item.description, category);
        await refreshState();
        notify(result.message);
    };

    /** 滑出旧页 → 换内容 → 从另一侧滑入；计时器统一登记，卸载时清理 */
    const runSlide = (swap: () => void, dir: 'forward' | 'back') => {
        if (slideOut !== null) return;
        setSlideOut(dir === 'forward' ? 'left' : 'right');
        const out = window.setTimeout(() => {
            swap();
            setSlideOut(null);
            setEnterAnim(dir);
            const enter = window.setTimeout(() => setEnterAnim(null), 240);
            slideTimers.current.push(enter);
        }, 170);
        slideTimers.current.push(out);
    };

    useEffect(
        () => () => {
            slideTimers.current.forEach((timer) => window.clearTimeout(timer));
            if (scrollAnimFrame.current !== null) {
                window.cancelAnimationFrame(scrollAnimFrame.current);
            }
        },
        [],
    );

    /** 进入某个版本的安装页：逐个加载器独立并发拉取并流式展示，单个超时/失败不影响其它加载器 */
    const prepareVanillaDetail = async (item: VanillaVersionInfo) => {
        const seq = ++vanillaPickSeq.current;
        setInstanceName('');
        setPickLoader({});
        setPickVersions({});
        setOpenPick(null);
        setPickLoading(true);
        const initialLoading: Record<string, boolean> = {};
        for (const loader of SUPPORTED_LOADERS) initialLoading[loader] = true;
        setLoadingLoaders(initialLoading);
        setFailedLoaders({});

        let remaining = SUPPORTED_LOADERS.length;
        SUPPORTED_LOADERS.forEach((loader) => {
            void listLoaders(item.id, loader)
                .then((res) => {
                    if (seq !== vanillaPickSeq.current) return;
                    setPickVersions((prev) => ({ ...prev, [loader]: res.versions }));
                })
                .catch(() => {
                    if (seq !== vanillaPickSeq.current) return;
                    setFailedLoaders((prev) => ({ ...prev, [loader]: true }));
                })
                .finally(() => {
                    if (seq !== vanillaPickSeq.current) return;
                    setLoadingLoaders((prev) => ({ ...prev, [loader]: false }));
                    remaining -= 1;
                    if (remaining <= 0) setPickLoading(false);
                });
        });
    };

    /** 重新拉取 Mojang 版本清单与 MC Wiki 主题缓存 */
    const refreshVanilla = () => {
        void listVanillaVersions().then((result) => {
            setCachedVanilla(result);
            setVanilla(result);
            setVanillaHint(t('download.vanilla.loadedCount', { count: result.length }));
        }).catch((error) => {
            setVanillaHint(t('download.vanilla.loadFailed', { error: String(error) }));
        });
        void listVanillaThemes(true).then((themes) => {
            if (Object.keys(themes).length === 0) return;
            setWikiThemes(themes);
            saveCachedVanillaThemes(themes);
        }).catch(() => {
            // 保留现有缓存与内置表
        });
    };

    const openVanillaDetail = (item: VanillaVersionInfo) => {
        cancelScrollAnim();
        savedVanillaScrollTopRef.current = getScrollContainer()?.scrollTop ?? 0;
        runSlide(() => {
            pendingScrollTopRef.current = 0;
            setVanillaPick(item);
            void prepareVanillaDetail(item);
        }, 'forward');
    };

    const closeVanillaDetail = () => {
        cancelScrollAnim();
        runSlide(() => {
            pendingScrollTopRef.current = savedVanillaScrollTopRef.current;
            setVanillaPick(null);
        }, 'back');
    };

    /** 在列表与详情/安装页 DOM 切换提交后、绘制前同步应用目标滚动位置，保证两者滚动互不干扰 */
    useLayoutEffect(() => {
        const target = pendingScrollTopRef.current;
        if (target === null) return;
        pendingScrollTopRef.current = null;
        const scroller = getScrollContainer();
        if (scroller) {
            scroller.scrollTop = target;
        }
    }, [selected, vanillaPick]);

    /** 默认实例名：原版版本号 + 已选加载器；输入框留空时直接显示并使用该默认值 */
    const defaultInstanceName = useMemo(
        () => (vanillaPick ? formatDefaultInstanceName(vanillaPick.id, pickLoader) : ''),
        [vanillaPick, pickLoader],
    );

    /** 安装页的加载器抽屉：受支持的加载器固定占位（加载中显示「加载中…」），非常驻的有版本才显示 */
    const loaderRows = useMemo(() => {
        if (!vanillaPick) return [];
        return LOADER_DEFS.filter((def) => {
            if (def.permanent) {
                if (!def.since) return true;
                return versionAtLeast(vanillaPick.id, def.since);
            }
            return (pickVersions[def.key]?.length ?? 0) > 0;
        }).map((def) => ({
            ...def,
            versions: pickVersions[def.key] ?? [],
            loading: Boolean(loadingLoaders[def.key]),
            failed: Boolean(failedLoaders[def.key]),
        }));
    }, [vanillaPick, pickVersions, loadingLoaders, failedLoaders]);

    /** 从「发现 → 我的收藏」跳转过来时，自动切到对应分区并直接打开该项目详情。 */
    useEffect(() => {
        if (!initialDetail) return;
        const targetSection = CONTENT_SECTIONS.includes(initialDetail.category as SectionKey)
            ? (initialDetail.category as SectionKey)
            : 'mod';
        setSection(targetSection);
        savedContentScrollTopRef.current = 0;
        pendingScrollTopRef.current = 0;
        setSelected(initialDetail.item);
        void loadDetail(initialDetail.item);
        void loadVersions(initialDetail.item, false);
        onInitialDetailConsumed?.();
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [initialDetail]);

    const submitVanillaInstance = async () => {
        if (!vanillaPick) return;
        setVanillaTaskId(null);
        const trimmedName = instanceName.trim();
        const effectiveInstanceName = trimmedName || defaultInstanceName;
        const base = LOADER_DEFS.find(
            (def) => def.key !== 'optifine' && def.key !== 'liteloader' && pickLoader[def.key],
        );
        if (!demo && !base && (pickLoader.optifine || pickLoader.liteloader)) {
            notify(t('download.unsupportedLoaderNotice'));
            return;
        }
        try {
            if (base) {
                await installLoader(
                    vanillaPick.id,
                    base.key,
                    pickLoader[base.key],
                    effectiveInstanceName,
                );
            } else {
                const accepted = await installVanilla(vanillaPick.id, effectiveInstanceName);
                if (!demo) setVanillaTaskId(accepted.entityIds[0] ?? null);
            }
            notify(t('download.downloadRequestSubmitted', { name: effectiveInstanceName }));
            if (!demo) await refreshTasks();
        } catch (error) {
            notify(demo
                ? t('download.demoInstallRecorded', { name: effectiveInstanceName })
                : t('download.submitInstallFailed', { error: error instanceof Error ? error.message : String(error) }));
        }
    };

    return (
        <>
            <SplitPage
                title={t('download.title')}
                navLabel={t('download.navLabel')}
                groups={[
                    {
                        title: t('download.navGroups.game'),
                        items: [{ key: 'vanilla', label: t('download.sections.vanilla'), icon: vanillaIcon }],
                    },
                    {
                        title: t('download.navGroups.resources'),
                        items: SECTIONS.map(([key, label]) => ({ key, label: t(label), icon: SECTION_ICONS[key] })),
                    },
                    {
                        title: t('download.navGroups.quick'),
                        items: [{ key: 'bookmarks', label: t('download.sections.bookmarks'), icon: navBookmarks, jump: true }],
                    },
                ]}
                active={section}
                onSelect={selectSection}
                onShownChange={handleShownChange}
                contentClassName="dl-scroll"
                footer={
                    section === 'modpack' ? (
                        <div className="vd-bar">
                            <button type="button" className="btn primary" onClick={onImportPack}>
                                {t('download.importLocalPack')}
                            </button>
                        </div>
                    ) : section === 'vanilla' && vanillaPick ? (
                        /* 下载按钮固定在右栏底部中央，不随内容滚动 */
                        <div className="vd-bar">
                            <button
                                type="button"
                                className="btn primary vd-download"
                                onClick={() => void submitVanillaInstance()}
                            >
                                {t('download.downloadBtn')}
                            </button>
                        </div>
                    ) : null
                }
            >
                {(shown) => {
                    // 渲染跟着 shown 走：淡出的那 130ms 里仍然是旧分区的内容
                    const tab = shown === 'vanilla' ? 'vanilla' : 'search';
                    const viewCategory = CONTENT_SECTIONS.includes(shown as SectionKey) ? shown : 'mod';
                    const showGameVersions = viewCategory === 'modpack' || !contentInstance;
                    const activeFilterCount =
                        activeTags.length +
                        excludedTags.length +
                        (showGameVersions ? selectedGameVersions.length : 0);
                    return (
                        <>
                            {tab === 'search' ? (
                                <div className="dl" ref={dlRef}>
                                    <div
                                        className={`dl-swap vd-swap${
                                            slideOut === 'left'
                                                ? ' is-out-left'
                                                : slideOut === 'right'
                                                    ? ' is-out-right'
                                                    : ''
                                        }${enterAnim ? ` enter-${enterAnim}` : ''}`}
                                    >
                                        {selected ? (
                                            <ContentDetail
                                                item={selected}
                                                category={viewCategory}
                                                instances={instanceCatalog?.items ?? []}
                                                categoryLabel={t(CATEGORY_LABELS[viewCategory] ?? 'download.list')}
                                                scopedInstance={viewCategory === 'modpack' ? undefined : contentInstance}
                                                detail={detail}
                                                detailLoading={detailLoading}
                                                detailError={detailError}
                                                onReloadDetail={() => void loadDetail(selected, true)}
                                                bookmarked={
                                                    bookmarks?.some((favorite) => favorite.id === selected.id) ?? false
                                                }
                                                onToggleBookmark={() => void bookmark(selected)}
                                                versions={versions}
                                                versionsLoading={versionsLoading}
                                                versionsExiting={versionsExiting}
                                                versionsHint={versionsHint}
                                                versionId={versionId}
                                                onVersionChange={setVersionId}
                                                targetMode={targetMode}
                                                onTargetModeChange={setTargetMode}
                                                localOnly={
                                                    !contentInstance ||
                                                    viewCategory === 'modpack' ||
                                                    viewCategory === 'datapack'
                                                }
                                                onLoadVersions={() => void loadVersions(selected, true)}
                                                onDownload={() => void queueDownload()}
                                                onQuickDownload={(token, vid, mode, options) =>
                                                    void queueQuickDownload(token, vid, mode, options)
                                                }
                                                onInstallToInstance={handleDialogInstallToInstance}
                                                onBack={closeContentDetail}
                                            />
                                        ) : (
                                            <>
                                                {/* 工具条：排序 / 拉伸 / 显示样式 / 筛选 */}
                                                <div className="dl-topbar">
                                                    <AppSelect
                                                        className="dl-sort-select"
                                                        aria-label={t('download.sortBy')}
                                                        leadingIcon={
                                                            <svg
                                                                viewBox="0 0 16 16"
                                                                fill="none"
                                                                stroke="currentColor"
                                                                strokeWidth="1.6"
                                                                strokeLinecap="round"
                                                                strokeLinejoin="round"
                                                            >
                                                                <path d="M5.2 12.8V3.2M2.7 5.7 5.2 3.2 7.7 5.7" />
                                                                <path d="M10.8 3.2v9.6M8.3 10.3l2.5 2.5 2.5-2.5" />
                                                            </svg>
                                                        }
                                                        value={sort}
                                                        onChange={(event) => {
                                                            setSort(
                                                                event.target.value as
                                                                    'relevance' | 'downloads' | 'name',
                                                            );
                                                            setPageIndex(0);
                                                        }}
                                                    >
                                                        <option value="relevance">{t('download.sort.relevance')}</option>
                                                        <option value="downloads">{t('download.sort.downloads')}</option>
                                                        <option value="name">{t('download.sort.name')}</option>
                                                    </AppSelect>

                                                    <span className="spacer" />

                                                    {viewCategory !== 'modpack' ? (
                                                        <button
                                                            type="button"
                                                            className="dl-instance"
                                                            aria-label={t('download.selectTargetInstanceAria')}
                                                            data-guide-tip="lmb+filter+cube"
                                                            data-tip-side="bottom"
                                                            onClick={() => setInstanceOpen(true)}
                                                        >
                                                            <span className="dl-instance-icon" aria-hidden="true">
                                                                <SvgIcon src={cubeIcon} />
                                                            </span>
                                                            <span className="dl-instance-text">
                                                                <span className="dl-instance-name">
                                                                    {contentInstance?.displayName ?? t('download.noInstanceSelected')}
                                                                </span>
                                                                <span className="dl-instance-sub">
                                                                    {contentInstance
                                                                        ? `${contentInstance.minecraft} · ${contentInstance.loader}`
                                                                        : t('download.noInstanceFilterSub')}
                                                                </span>
                                                            </span>
                                                        </button>
                                                    ) : null}

                                                    <button
                                                        type="button"
                                                        className="dl-icon-btn"
                                                        aria-label={
                                                            view === 'list' ? t('download.switchToGrid') : t('download.switchToList')
                                                        }
                                                        onClick={() =>
                                                            setView((current) => (current === 'list' ? 'grid' : 'list'))
                                                        }
                                                    >
                                                        {view === 'list' ? (
                                                            <SvgIcon src={gridIcon} />
                                                        ) : (
                                                            <SvgIcon src={listIcon} />
                                                        )}
                                                    </button>

                                                    <FilterPanel
                                                        open={filterOpen}
                                                        onToggle={() => setFilterOpen((current) => !current)}
                                                        onClose={() => setFilterOpen(false)}
                                                        activeCount={activeFilterCount}
                                                        railQuery={railQuery}
                                                        onRailQueryChange={(value) => {
                                                            setRailQuery(value);
                                                            setPageIndex(0);
                                                        }}
                                                        showGameVersions={showGameVersions}
                                                        vanillaVersions={vanilla}
                                                        selectedGameVersions={selectedGameVersions}
                                                        onToggleGameVersion={toggleGameVersion}
                                                        envTags={envTags}
                                                        loaderTags={loaderTags}
                                                        kindTags={kindTags}
                                                        extraGroups={extraFilterGroups}
                                                        activeTags={activeTags}
                                                        excludedTags={excludedTags}
                                                        onToggleTag={toggleTag}
                                                        onToggleExcludeTag={toggleExcludeTag}
                                                        onClear={clearFilters}
                                                        rootRef={filterRef}
                                                    />
                                                </div>

                                                <SearchRow
                                                    placeholder={t('download.searchPlaceholder', {
                                                        sections: t(
                                                            CATEGORY_LABELS[shown] ?? 'download.sections.mod',
                                                        ),
                                                    })}
                                                    value={query}
                                                    onChange={(value) => {
                                                        setQuery(value);
                                                        setCategoryQuery(viewCategory, value);
                                                    }}
                                                    onSubmit={() => void search(viewCategory, query, undefined, true)}
                                                />

                                                {activeFilterCount > 0 ? (
                                                    <ActiveFilters
                                                        gameVersions={showGameVersions ? selectedGameVersions : []}
                                                        tags={activeTags}
                                                        excludedTags={excludedTags}
                                                        onRemoveGameVersion={toggleGameVersion}
                                                        onRemoveTag={toggleTag}
                                                        onRemoveExcludedTag={toggleExcludeTag}
                                                        onClear={clearFilters}
                                                    />
                                                ) : null}

                                                {searching ? <p className="muted">{t('download.searching')}</p> : null}
                                                {!searching && filteredResults.length === 0 ? (
                                                    <p className="muted">
                                                        {viewCategory === 'mod' &&
                                                        contentInstance &&
                                                        instanceLoaderKey(contentInstance) === 'vanilla'
                                                            ? t('download.vanillaNoLoaderEmpty')
                                                            : t('download.noMatchEmpty')}
                                                    </p>
                                                ) : null}

                                                <div
                                                    key={`${listWaveBatch}::${resultPage}::${view}::${sort}::${activeTags.join(',')}::${excludedTags.join(',')}`}
                                                    className={`dl-list${view === 'grid' ? ' grid' : ''}${listExiting ? ' is-exiting' : ''}`}
                                                >
                                                    {visibleResults.map((item, index) => (
                                                        <ContentCard
                                                            key={item.id}
                                                            item={item}
                                                            waveIndex={index}
                                                            bookmarked={
                                                                bookmarks?.some(
                                                                    (favorite) => favorite.id === item.id,
                                                                ) ?? false
                                                            }
                                                            onAddToInstance={
                                                                viewCategory === 'modpack'
                                                                    ? () => void handleInstallModpack(item)
                                                                    : viewCategory === 'mod' ||
                                                                        viewCategory === 'resourcepack' ||
                                                                        viewCategory === 'shader'
                                                                      ? () => void handleAddContentToInstance(item, viewCategory)
                                                                      : undefined
                                                            }
                                                            actionMode={
                                                                viewCategory === 'modpack'
                                                                    ? 'installModpack'
                                                                    : 'addToInstance'
                                                            }
                                                            addState={cardAddStates[item.id] ?? 'idle'}
                                                            onOpen={() => openContentDetail(item)}
                                                            onToggleBookmark={() => void bookmark(item)}
                                                        />
                                                    ))}
                                                </div>

                                                {filteredResults.length > 0 ? (
                                                    <Pager
                                                        page={resultPage}
                                                        pageCount={resultPageCount}
                                                        onPageChange={handlePageChange}
                                                    />
                                                ) : null}
                                            </>
                                        )}
                                    </div>
                                </div>
                            ) : null}

                            {tab === 'vanilla' ? (
                                <div
                                    ref={vdRef}
                                    className={`vd-swap${slideOut === 'left' ? ' is-out-left' : slideOut === 'right' ? ' is-out-right' : ''}${
                                        enterAnim ? ` enter-${enterAnim}` : ''
                                    }`}
                                >
                                    {vanillaPick ? (
                                        /* ---------- 版本详情：实例名 + 加载器抽屉 ---------- */
                                        <VanillaInstallPage
                                            minecraft={vanillaPick.id}
                                            instanceName={instanceName}
                                            defaultInstanceName={defaultInstanceName}
                                            onInstanceNameChange={setInstanceName}
                                            loading={pickLoading}
                                            rows={loaderRows}
                                            pickLoader={pickLoader}
                                            openPick={openPick}
                                            onOpenPickChange={setOpenPick}
                                            onPickVersion={(key, version) => {
                                                setPickLoader((current) => ({ ...current, [key]: version }));
                                                setOpenPick(null);
                                            }}
                                            onClearLoader={(key) => {
                                                setPickLoader((current) => {
                                                    const next = { ...current };
                                                    delete next[key];
                                                    return next;
                                                });
                                                setOpenPick(null);
                                            }}
                                            onBack={closeVanillaDetail}
                                        />
                                    ) : (
                                        /* ---------- 版本列表 ---------- */
                                        <VanillaVersionList
                                            query={vanillaQuery}
                                            onQueryChange={setVanillaQuery}
                                            onRefresh={refreshVanilla}
                                            drawers={vanillaDrawers}
                                            open={openVanilla}
                                            onToggle={(key) =>
                                                setOpenVanilla((current) => ({
                                                    ...current,
                                                    [key]: !(current[key] ?? false),
                                                }))
                                            }
                                            onPick={openVanillaDetail}
                                            hint={vanillaHint}
                                        />
                                    )}
                                </div>
                            ) : null}
                        </>
                    );
                }}
            </SplitPage>

            <DownloadPrompts
                prompt={prompt}
                onCancel={() => {
                    pendingDownloadRef.current = null;
                    setPrompt(null);
                }}
                onPickDownloadDir={(path) => {
                    const target = pendingDownloadRef.current ??
                        (versions && versionId.length > 0 ? { token: versions.token, versionId } : null);
                    pendingDownloadRef.current = null;
                    setPrompt(null);
                    if (!target) return;
                    void queueContentVersion(target.token, target.versionId, 'local', path);
                    notify(t('discover.bookmarks.downloadSubmitted'));
                }}
            />

            <AddToInstanceDialog
                open={addInstanceItem !== null}
                item={addInstanceItem}
                category={category}
                instances={instanceCatalog?.items ?? []}
                onClose={() => setAddInstanceItem(null)}
                onInstallToInstance={handleDialogInstallToInstance}
            />

            {instanceOpen ? (
                <InstancePicker
                    title={t('download.pickInstanceTitle', {
                        sections: t(CATEGORY_LABELS[category] ?? 'download.sections.mod'),
                    })}
                    hint={
                        category === 'mod'
                            ? t('download.instanceHint.mod')
                            : category === 'resourcepack'
                                ? t('download.instanceHint.resourcepack')
                                : category === 'shader'
                                    ? t('download.instanceHint.shader')
                                    : t('download.instanceHint.other')
                    }
                    instances={instanceCatalog?.items ?? []}
                    activeId={contentInstance?.id ?? ''}
                    homeId={overview?.selectedInstanceId ?? undefined}
                    allowNone
                    onPick={chooseInstance}
                    onClose={() => setInstanceOpen(false)}
                />
            ) : null}
        </>
    );
}
