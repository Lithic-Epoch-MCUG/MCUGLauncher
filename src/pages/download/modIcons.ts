import babricIcon from '../../assets/icons/loaders/babric.svg';
import btaBabricIcon from '../../assets/icons/loaders/bta-babric.svg';
import canvasIcon from '../../assets/icons/loaders/canvas.svg';
import { getActiveLocale } from '../../i18n';
import fabricIcon from '../../assets/icons/loaders/fabric.svg';
import forgeIcon from '../../assets/icons/loaders/forge.svg';
import irisIcon from '../../assets/icons/loaders/iris.svg';
import javaAgentIcon from '../../assets/icons/loaders/java-agent.svg';
import legacyFabricIcon from '../../assets/icons/loaders/legacy-fabric.svg';
import liteloaderIcon from '../../assets/icons/loaders/liteloader.svg';
import modloaderIcon from '../../assets/icons/loaders/modloader.svg';
import neoforgeIcon from '../../assets/icons/loaders/neoforge.svg';
import nilloaderIcon from '../../assets/icons/loaders/nilloader.svg';
import optifineIcon from '../../assets/icons/loaders/optifine.svg';
import ornitheIcon from '../../assets/icons/loaders/ornithe.svg';
import quiltIcon from '../../assets/icons/loaders/quilt.svg';
import riftIcon from '../../assets/icons/loaders/rift.svg';
import vanillaShaderIcon from '../../assets/icons/loaders/vanilla-shader.svg';

import adventureIcon from '../../assets/icons/categories/adventure.svg';
import atmosphereIcon from '../../assets/icons/categories/atmosphere.svg';
import audioIcon from '../../assets/icons/categories/audio.svg';
import blocksIcon from '../../assets/icons/categories/blocks.svg';
import bloomIcon from '../../assets/icons/categories/bloom.svg';
import cartoonIcon from '../../assets/icons/categories/cartoon.svg';
import challengingIcon from '../../assets/icons/categories/challenging.svg';
import coloredLightingIcon from '../../assets/icons/categories/colored-lighting.svg';
import combatIcon from '../../assets/icons/categories/combat.svg';
import coreShadersIcon from '../../assets/icons/categories/core-shaders.svg';
import cursedIcon from '../../assets/icons/categories/cursed.svg';
import decorationIcon from '../../assets/icons/categories/decoration.svg';
import economyIcon from '../../assets/icons/categories/economy.svg';
import entitiesIcon from '../../assets/icons/categories/entities.svg';
import environmentIcon from '../../assets/icons/categories/environment.svg';
import equipmentIcon from '../../assets/icons/categories/equipment.svg';
import fantasyIcon from '../../assets/icons/categories/fantasy.svg';
import foliageIcon from '../../assets/icons/categories/foliage.svg';
import fontsIcon from '../../assets/icons/categories/fonts.svg';
import foodIcon from '../../assets/icons/categories/food.svg';
import gameMechanicsIcon from '../../assets/icons/categories/game-mechanics.svg';
import guiIcon from '../../assets/icons/categories/gui.svg';
import itemsIcon from '../../assets/icons/categories/items.svg';
import kitchenSinkIcon from '../../assets/icons/categories/kitchen-sink.svg';
import libraryIcon from '../../assets/icons/categories/library.svg';
import lightweightIcon from '../../assets/icons/categories/lightweight.svg';
import localeIcon from '../../assets/icons/categories/locale.svg';
import magicIcon from '../../assets/icons/categories/magic.svg';
import managementIcon from '../../assets/icons/categories/management.svg';
import minigameIcon from '../../assets/icons/categories/minigame.svg';
import mobsIcon from '../../assets/icons/categories/mobs.svg';
import moddedIcon from '../../assets/icons/categories/modded.svg';
import modelsIcon from '../../assets/icons/categories/models.svg';
import multiplayerIcon from '../../assets/icons/categories/multiplayer.svg';
import optimizationIcon from '../../assets/icons/categories/optimization.svg';
import pathTracingIcon from '../../assets/icons/categories/path-tracing.svg';
import pbrIcon from '../../assets/icons/categories/pbr.svg';
import perfHighIcon from '../../assets/icons/categories/perf-high.svg';
import perfLowIcon from '../../assets/icons/categories/perf-low.svg';
import perfMediumIcon from '../../assets/icons/categories/perf-medium.svg';
import potatoIcon from '../../assets/icons/categories/potato.svg';
import questsIcon from '../../assets/icons/categories/quests.svg';
import realisticIcon from '../../assets/icons/categories/realistic.svg';
import reflectionsIcon from '../../assets/icons/categories/reflections.svg';
import screenshotIcon from '../../assets/icons/categories/screenshot.svg';
import semiRealisticIcon from '../../assets/icons/categories/semi-realistic.svg';
import shadowsIcon from '../../assets/icons/categories/shadows.svg';
import simplisticIcon from '../../assets/icons/categories/simplistic.svg';
import socialIcon from '../../assets/icons/categories/social.svg';
import storageIcon from '../../assets/icons/categories/storage.svg';
import technologyIcon from '../../assets/icons/categories/technology.svg';
import themedIcon from '../../assets/icons/categories/themed.svg';
import transportationIcon from '../../assets/icons/categories/transportation.svg';
import tweaksIcon from '../../assets/icons/categories/tweaks.svg';
import utilityIcon from '../../assets/icons/categories/utility.svg';
import vanillaLikeIcon from '../../assets/icons/categories/vanilla-like.svg';
import worldgenIcon from '../../assets/icons/categories/worldgen.svg';

export interface ModIconMeta {
    src: string;
    color?: string;
}

const LOADER_ICONS: Record<string, ModIconMeta> = {
    fabric: { src: fabricIcon, color: '#8b7b6b' },
    forge: { src: forgeIcon, color: '#586299' },
    neoforge: { src: neoforgeIcon, color: '#d97c46' },
    babric: { src: babricIcon },
    'bta-babric': { src: btaBabricIcon, color: '#4ea832' },
    'bta (babric)': { src: btaBabricIcon, color: '#4ea832' },
    'java-agent': { src: javaAgentIcon },
    'java agent': { src: javaAgentIcon },
    'legacy-fabric': { src: legacyFabricIcon },
    'legacy fabric': { src: legacyFabricIcon },
    liteloader: { src: liteloaderIcon, color: '#4a90d9' },
    modloader: { src: modloaderIcon },
    "risugami's modloader": { src: modloaderIcon },
    nilloader: { src: nilloaderIcon, color: '#d94a7a' },
    ornithe: { src: ornitheIcon, color: '#5b9bd5' },
    quilt: { src: quiltIcon, color: '#8b5fbf' },
    rift: { src: riftIcon },
    optifine: { src: optifineIcon },
    canvas: { src: canvasIcon },
    iris: { src: irisIcon },
    vanilla: { src: vanillaShaderIcon },
};

const CATEGORY_ICONS: Record<string, string> = {
    storage: storageIcon,
    '存储': storageIcon,
    worldgen: worldgenIcon,
    '地形': worldgenIcon,
    management: managementIcon,
    '管理': managementIcon,
    'game-mechanics': gameMechanicsIcon,
    '机制': gameMechanicsIcon,
    transportation: transportationIcon,
    '交通': transportationIcon,
    economy: economyIcon,
    '经济': economyIcon,
    technology: technologyIcon,
    '科技': technologyIcon,
    library: libraryIcon,
    '库': libraryIcon,
    adventure: adventureIcon,
    '冒险': adventureIcon,
    magic: magicIcon,
    '魔法': magicIcon,
    social: socialIcon,
    '社交': socialIcon,
    mobs: mobsIcon,
    '生物': mobsIcon,
    utility: utilityIcon,
    '实用': utilityIcon,
    food: foodIcon,
    '食物': foodIcon,
    minigame: minigameIcon,
    '小游戏': minigameIcon,
    cursed: cursedIcon,
    '阴间': cursedIcon,
    optimization: optimizationIcon,
    '优化': optimizationIcon,
    equipment: equipmentIcon,
    '装备': equipmentIcon,
    decoration: decorationIcon,
    '装饰': decorationIcon,
    challenging: challengingIcon,
    '挑战': challengingIcon,
    combat: combatIcon,
    '战斗': combatIcon,
    'kitchen-sink': kitchenSinkIcon,
    '大杂烩': kitchenSinkIcon,
    lightweight: lightweightIcon,
    '轻量': lightweightIcon,
    multiplayer: multiplayerIcon,
    '多人': multiplayerIcon,
    quests: questsIcon,
    '任务': questsIcon,
    simplistic: simplisticIcon,
    '极简风格': simplisticIcon,
    modded: moddedIcon,
    '模组适配': moddedIcon,
    tweaks: tweaksIcon,
    '微调': tweaksIcon,
    realistic: realisticIcon,
    '写实风格': realisticIcon,
    'vanilla-like': vanillaLikeIcon,
    '原版风格': vanillaLikeIcon,
    themed: themedIcon,
    '主题风格': themedIcon,
    locale: localeIcon,
    '本地化': localeIcon,
    blocks: blocksIcon,
    '方块': blocksIcon,
    'core-shaders': coreShadersIcon,
    '核心着色器': coreShadersIcon,
    environment: environmentIcon,
    '环境': environmentIcon,
    models: modelsIcon,
    '模型': modelsIcon,
    entities: entitiesIcon,
    '实体': entitiesIcon,
    items: itemsIcon,
    '物品': itemsIcon,
    audio: audioIcon,
    '音频': audioIcon,
    fonts: fontsIcon,
    '字体': fontsIcon,
    gui: guiIcon,
    GUI: guiIcon,
    'semi-realistic': semiRealisticIcon,
    '半写实风格': semiRealisticIcon,
    cartoon: cartoonIcon,
    '卡通': cartoonIcon,
    fantasy: fantasyIcon,
    '奇幻': fantasyIcon,
    'colored-lighting': coloredLightingIcon,
    '彩色光照': coloredLightingIcon,
    atmosphere: atmosphereIcon,
    '大气效果': atmosphereIcon,
    reflections: reflectionsIcon,
    '反射': reflectionsIcon,
    bloom: bloomIcon,
    '泛光': bloomIcon,
    'path-tracing': pathTracingIcon,
    '路径追踪': pathTracingIcon,
    shadows: shadowsIcon,
    '阴影': shadowsIcon,
    foliage: foliageIcon,
    '植被': foliageIcon,
    pbr: pbrIcon,
    PBR: pbrIcon,
    potato: potatoIcon,
    '土豆': potatoIcon,
    low: perfLowIcon,
    '低': perfLowIcon,
    medium: perfMediumIcon,
    '中': perfMediumIcon,
    high: perfHighIcon,
    '高': perfHighIcon,
    screenshot: screenshotIcon,
    '仅供截图': screenshotIcon,
};

/** 查找加载器对应的 SVG 图标与品牌色（支持 Modrinth slug 与显示名）。 */
export function getLoaderIcon(name: string): ModIconMeta | undefined {
    const key = name.trim().toLowerCase();
    return LOADER_ICONS[key];
}

/** 查找模组类别对应的 SVG 图标（支持英文 slug 与中文名）。 */
export function getCategoryIcon(tag: string): string | undefined {
    const key = tag.trim().toLowerCase();
    return CATEGORY_ICONS[key] ?? CATEGORY_ICONS[tag.trim()];
}

/** 统一查找任意标签（优先加载器，其次模组类别）对应的图标与可选配色。 */
export function getTagIcon(tag: string): ModIconMeta | undefined {
    const loader = getLoaderIcon(tag);
    if (loader) return loader;
    const category = getCategoryIcon(tag);
    return category ? { src: category } : undefined;
}

/** 加载器与服务端平台保持英文名并规范大小写 */
const LOADER_LABELS: Record<string, string> = {
    fabric: 'Fabric',
    forge: 'Forge',
    neoforge: 'NeoForge',
    quilt: 'Quilt',
    babric: 'Babric',
    'bta-babric': 'BTA (Babric)',
    'java-agent': 'Java Agent',
    'legacy-fabric': 'Legacy Fabric',
    liteloader: 'LiteLoader',
    modloader: "Risugami's ModLoader",
    nilloader: 'NilLoader',
    ornithe: 'Ornithe',
    rift: 'Rift',
    optifine: 'OptiFine',
    bukkit: 'Bukkit',
    spigot: 'Spigot',
    paper: 'Paper',
    purpur: 'Purpur',
    folia: 'Folia',
    velocity: 'Velocity',
    bungeecord: 'BungeeCord',
    waterfall: 'Waterfall',
    sponge: 'Sponge',
    iris: 'Iris',
    canvas: 'Canvas',
    minecraft: 'Minecraft',
    datapack: 'Datapack',
};

const CATEGORY_LABELS_EN: Record<string, string> = {
    storage: 'Storage',
    worldgen: 'World Generation',
    management: 'Management',
    'game-mechanics': 'Game Mechanics',
    transportation: 'Transportation',
    economy: 'Economy',
    technology: 'Technology',
    library: 'Library',
    adventure: 'Adventure',
    magic: 'Magic',
    social: 'Social',
    mobs: 'Mobs',
    utility: 'Utility',
    food: 'Food',
    minigame: 'Minigame',
    cursed: 'Cursed',
    optimization: 'Optimization',
    equipment: 'Equipment',
    decoration: 'Decoration',
    challenging: 'Challenging',
    combat: 'Combat',
    'kitchen-sink': 'Kitchen Sink',
    lightweight: 'Lightweight',
    multiplayer: 'Multiplayer',
    quests: 'Quests',
    realistic: 'Realistic',
    simplistic: 'Simplistic',
    themed: 'Themed',
    tweaks: 'Tweaks',
    'vanilla-like': 'Vanilla-like',
    fantasy: 'Fantasy',
    atmosphere: 'Atmosphere',
    bloom: 'Bloom',
    cartoon: 'Cartoon',
    'colored-lighting': 'Colored Lighting',
    foliage: 'Foliage',
    'path-tracing': 'Path Tracing',
    pbr: 'PBR',
    reflections: 'Reflections',
    shadows: 'Shadows',
    'semi-realistic': 'Semi-Realistic',
    high: 'High',
    medium: 'Medium',
    low: 'Low',
    potato: 'Potato',
    screenshot: 'Screenshot',
    audio: 'Audio',
    blocks: 'Blocks',
    'core-shaders': 'Core Shaders',
    entities: 'Entities',
    environment: 'Environment',
    fonts: 'Fonts',
    gui: 'GUI',
    items: 'Items',
    locale: 'Locale',
    models: 'Models',
    modded: 'Modded',
    '8x-': '8x or lower',
    '16x': '16x',
    '32x': '32x',
    '48x': '48x',
    '64x': '64x',
    '128x': '128x',
    '256x': '256x',
    '512x+': '512x or higher',
    vanilla: 'Vanilla Shader',
    '客户端': 'Client',
    '服务端': 'Server',
    '客户端或服务端': 'Client or Server',
    '通用': 'Universal',
};

/** Modrinth 类别标签中文化映射（不含加载器） */
const CATEGORY_LABELS: Record<string, string> = {
    storage: '存储',
    worldgen: '地形',
    management: '管理',
    'game-mechanics': '机制',
    transportation: '交通',
    economy: '经济',
    technology: '科技',
    library: '库',
    adventure: '冒险',
    magic: '魔法',
    social: '社交',
    mobs: '生物',
    utility: '实用',
    food: '食物',
    minigame: '小游戏',
    cursed: '阴间',
    optimization: '优化',
    equipment: '装备',
    decoration: '装饰',
    challenging: '挑战',
    combat: '战斗',
    'kitchen-sink': '大杂烩',
    lightweight: '轻量',
    multiplayer: '多人',
    quests: '任务',
    realistic: '写实风格',
    simplistic: '极简风格',
    themed: '主题风格',
    tweaks: '微调',
    'vanilla-like': '原版风格',
    fantasy: '奇幻',
    atmosphere: '大气效果',
    bloom: '泛光',
    cartoon: '卡通',
    'colored-lighting': '彩色光照',
    foliage: '植被',
    'path-tracing': '路径追踪',
    pbr: 'PBR',
    reflections: '反射',
    shadows: '阴影',
    'semi-realistic': '半写实风格',
    high: '高',
    medium: '中',
    low: '低',
    potato: '土豆',
    screenshot: '仅供截图',
    audio: '音频',
    blocks: '方块',
    'core-shaders': '核心着色器',
    entities: '实体',
    environment: '环境',
    fonts: '字体',
    gui: 'GUI',
    items: '物品',
    locale: '本地化',
    models: '模型',
    modded: '模组适配',
    '8x-': '8x 或更低',
    '16x': '16x',
    '32x': '32x',
    '48x': '48x',
    '64x': '64x',
    '128x': '128x',
    '256x': '256x',
    '512x+': '512x 或更高',
};

/** 仅在模组筛选栏中隐藏的非模组平台标签（服务端插件平台 + Datapack）；具体模组卡片与详情仍保留展示 */
const HIDDEN_MOD_FILTER_TAGS = new Set([
    'bukkit',
    'spigot',
    'paper',
    'purpur',
    'folia',
    'bungeecord',
    'velocity',
    'waterfall',
    'sponge',
    'geyser',
    'datapack',
]);

/** 判断某标签是否应从模组筛选栏中隐藏（不影响单个模组自身的标签展示）。 */
export function isHiddenInModFilter(tag: string): boolean {
    return HIDDEN_MOD_FILTER_TAGS.has(tag.trim().toLowerCase());
}

/** 判断是否为模组加载器标签（用于筛选栏拆分为「加载器」与「类别」两组）。 */
export function isModLoaderTag(tag: string): boolean {
    return getLoaderIcon(tag) !== undefined;
}

/** 模组筛选栏完整的预设加载器列表（服务端筛选，不依赖当前搜索结果，确保 BTA(Babric) 等小众加载器始终可选）。 */
export const MOD_LOADER_OPTIONS: readonly string[] = [
    'fabric',
    'forge',
    'neoforge',
    'quilt',
    'bta-babric',
    'babric',
    'legacy-fabric',
    'ornithe',
    'liteloader',
    'modloader',
    'nilloader',
    'rift',
    'java-agent',
];

/** 模组筛选栏完整的预设类别列表（Modrinth 官方 19 个模组类别）。 */
export const MOD_CATEGORY_OPTIONS: readonly string[] = [
    'optimization',
    'technology',
    'magic',
    'adventure',
    'worldgen',
    'decoration',
    'equipment',
    'food',
    'game-mechanics',
    'library',
    'management',
    'minigame',
    'mobs',
    'social',
    'storage',
    'transportation',
    'utility',
    'economy',
    'cursed',
];

/** 整合包筛选栏完整的预设加载器列表（Modrinth 官方整合包加载器）。 */
export const MODPACK_LOADER_OPTIONS: readonly string[] = [
    'fabric',
    'forge',
    'neoforge',
    'quilt',
];

/** 整合包筛选栏完整的预设类别列表（Modrinth 官方 10 个整合包类别）。 */
export const MODPACK_CATEGORY_OPTIONS: readonly string[] = [
    'optimization',
    'adventure',
    'technology',
    'magic',
    'quests',
    'combat',
    'challenging',
    'lightweight',
    'kitchen-sink',
    'multiplayer',
];

/** 资源包筛选栏预设类别列表（与 Modrinth 资源包「类别」分组对齐）。 */
export const RESOURCEPACK_CATEGORY_OPTIONS: readonly string[] = [
    'simplistic',
    'modded',
    'utility',
    'tweaks',
    'realistic',
    'cursed',
    'vanilla-like',
    'combat',
    'themed',
    'decoration',
];

/** 资源包筛选栏预设功能特点列表（与 Modrinth 资源包「功能特点」分组对齐）。 */
export const RESOURCEPACK_FEATURE_OPTIONS: readonly string[] = [
    'locale',
    'blocks',
    'core-shaders',
    'environment',
    'models',
    'entities',
    'items',
    'audio',
    'equipment',
    'fonts',
    'gui',
];

/** 资源包筛选栏预设分辨率列表（与 Modrinth 资源包「分辨率」分组对齐）。 */
export const RESOURCEPACK_RESOLUTION_OPTIONS: readonly string[] = [
    '8x-',
    '16x',
    '32x',
    '48x',
    '64x',
    '128x',
    '256x',
    '512x+',
];

/** 光影包筛选栏预设加载器列表（与 Modrinth 光影包「加载器」分组对齐）。 */
export const SHADER_LOADER_OPTIONS: readonly string[] = [
    'canvas',
    'iris',
    'optifine',
    'vanilla',
];

/** 光影包筛选栏预设类别列表（与 Modrinth 光影包「类别」分组对齐）。 */
export const SHADER_CATEGORY_OPTIONS: readonly string[] = [
    'semi-realistic',
    'cartoon',
    'fantasy',
    'realistic',
    'cursed',
    'vanilla-like',
];

/** 光影包筛选栏预设功能特点列表（与 Modrinth 光影包「功能特点」分组对齐）。 */
export const SHADER_FEATURE_OPTIONS: readonly string[] = [
    'colored-lighting',
    'atmosphere',
    'reflections',
    'bloom',
    'path-tracing',
    'shadows',
    'foliage',
    'pbr',
];

/** 光影包筛选栏预设性能要求列表（与 Modrinth 光影包「性能要求」分组对齐）。 */
export const SHADER_PERFORMANCE_OPTIONS: readonly string[] = [
    'potato',
    'low',
    'medium',
    'high',
    'screenshot',
];

/** 数据包筛选栏预设类别列表（与 Modrinth 数据包「类别」分组对齐）。 */
export const DATAPACK_CATEGORY_OPTIONS: readonly string[] = [
    'storage',
    'worldgen',
    'management',
    'game-mechanics',
    'transportation',
    'economy',
    'technology',
    'library',
    'adventure',
    'magic',
    'social',
    'mobs',
    'utility',
    'food',
    'minigame',
    'cursed',
    'optimization',
    'equipment',
    'decoration',
];

/** 格式化标签显示文案：加载器保留英文规范名称，其余类别标签随当前语言显示。 */
export function formatTagLabel(tag: string): string {
    const trimmed = tag.trim();
    const key = trimmed.toLowerCase();
    if (LOADER_LABELS[key]) return LOADER_LABELS[key];
    const isZh = getActiveLocale().toLowerCase().startsWith('zh');
    if (isZh) {
        if (key === 'vanilla') return '原版着色器';
        return CATEGORY_LABELS[key] ?? trimmed;
    }
    return CATEGORY_LABELS_EN[key] ?? CATEGORY_LABELS_EN[trimmed] ?? trimmed;
}
