import { createContext, useContext } from "react";
import type { ContentItem } from "../types/launcher";

export interface DownloadDetailTarget {
  item: ContentItem;
  category: string;
}

interface Navigation {
  /** 回到启动页（主页）。 */
  goHome: () => void;
  /** 跳到「更多 → 账号与皮肤」。 */
  openAccount: () => void;
  /** 跳到独立的 MCUG 社团账号个人主页。 */
  openMcugProfile: () => void;
  /** 跳到「设置 → 社团账号」。 */
  openMcugAccountSettings: () => void;
  /** 跳到「发现 → 好友」。 */
  openDiscoverFriends: () => void;
  /** 跳到「发现 → 我的收藏」。 */
  openDiscoverBookmarks: () => void;
  /** 打开实例管理器；传入实例 id 时直接展开该实例的设置。 */
  openInstanceManager: (instanceId?: string) => void;
  /** 跳到下载页（如从实例库点击“新建实例”）。 */
  openDownload: () => void;
  /** 跳到下载页并直接打开指定资源的详情。 */
  openDownloadDetail: (target: DownloadDetailTarget) => void;
}

export const NavigationContext = createContext<Navigation>({
  goHome: () => {},
  openAccount: () => {},
  openMcugProfile: () => {},
  openMcugAccountSettings: () => {},
  openDiscoverFriends: () => {},
  openDiscoverBookmarks: () => {},
  openInstanceManager: () => {},
  openDownload: () => {},
  openDownloadDetail: () => {},
});

export const useNavigation = () => useContext(NavigationContext);
