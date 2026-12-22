import { discoverDownloadZhCN } from './zh-CN/discoverDownload';
import { homeAccountZhCN } from './zh-CN/homeAccount';
import { instancesZhCN } from './zh-CN/instances';
import { settingsZhCN } from './zh-CN/settings';
import { shellZhCN } from './zh-CN/shell';

/**
 * 中文语言包：所有 key 以这里为准，英文包必须实现同样的结构。
 * 命名按「域.子域.名称」，域对应页面或组件，避免一个巨大的扁平表。
 */
export const zhCN = {
    ...shellZhCN,
    ...homeAccountZhCN,
    ...instancesZhCN,
    ...discoverDownloadZhCN,
    ...settingsZhCN,
};
