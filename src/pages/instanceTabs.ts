/**
 * 实例管理器的标签页状态。
 *
 * 实例管理器是页面级组件，离开页面就会卸载；把已打开的标签放在模块级
 * store 里，重新进入时才能恢复。每个标签记录所属游戏目录与显示名，
 * 切换游戏目录后依然保留不丢失，并可按目录分组展示。
 */
export interface PinnedInstanceTab {
  id: string;
  displayName: string;
  root: string;
}

let pinnedTabs: PinnedInstanceTab[] = [];

export function getPinnedInstanceTabs(): PinnedInstanceTab[] {
  return pinnedTabs;
}

export function setPinnedInstanceTabs(tabs: PinnedInstanceTab[]): void {
  pinnedTabs = tabs;
}
