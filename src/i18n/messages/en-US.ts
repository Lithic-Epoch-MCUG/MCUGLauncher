import type { zhCN } from './zh-CN';
import { discoverDownloadEnUS } from './en-US/discoverDownload';
import { homeAccountEnUS } from './en-US/homeAccount';
import { instancesEnUS } from './en-US/instances';
import { settingsEnUS } from './en-US/settings';
import { shellEnUS } from './en-US/shell';

/** 英文语言包：结构与中文包完全一致，缺 key 会在编译期报错。 */
export const enUS: typeof zhCN = {
    ...shellEnUS,
    ...homeAccountEnUS,
    ...instancesEnUS,
    ...discoverDownloadEnUS,
    ...settingsEnUS,
};
