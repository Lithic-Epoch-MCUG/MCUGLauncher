import { call } from "../invoke";
import type {
  ContentUpdatePreviewInfo,
  ContentUpdatesInfo,
  LaunchOptionsInfo,
  LaunchSettings,
  SavedInfo,
  UninstallPreviewInfo,
} from "../../types/launcher";

/** 生成卸载预览与确认令牌；不会删除文件。 */
export const previewUninstall = (instanceId: string) =>
  call<UninstallPreviewInfo>("preview_uninstall", { instanceId });

/** 按预览令牌执行卸载。 */
export const applyUninstall = (planId: string) => call<SavedInfo>("apply_uninstall", { planId });

/** 克隆实例，可选择包含存档与服务器列表。 */
export const cloneInstance = (instanceId: string, displayName: string, saves = false, servers = false) =>
  call<SavedInfo>("clone_instance", { instanceId, displayName, saves, servers });

/** 将实例导出为整合包 ZIP。 */
export const exportInstance = (instanceId: string, path: string, servers = false, saves = false) =>
  call<SavedInfo>("export_instance", { instanceId, path, servers, saves });

/** 将可信的单实例 ZIP 导入当前游戏目录。 */
export const importInstance = (path: string, displayName: string) =>
  call<SavedInfo>("import_instance", { path, displayName });

/** 迁移至已登记的其他游戏目录，保留源实例。 */
export const migrateInstance = (instanceId: string, targetRoot: string, displayName: string, saves = false, servers = false) =>
  call<SavedInfo>("migrate_instance", { instanceId, targetRoot, displayName, saves, servers });

/** 默认仅检查，实际清理需宿主再次确认。 */
export const cleanGameDirectory = (instanceId: string, apply = false, includeLibraries = false) =>
  call<SavedInfo>("clean_game_directory", { instanceId, apply, includeLibraries });

/** 检查受管内容和通过文件哈希识别的手动模组更新。 */
export const checkUpdates = (instanceId: string) => call<ContentUpdatesInfo>("check_updates", { instanceId });

/** 为所选项目生成更新预览。 */
export const previewUpdates = (checkId: string, projects?: string[]) =>
  call<ContentUpdatePreviewInfo>("preview_updates", { checkId, projects });

/** 按预览结果把更新加入队列。 */
export const applyUpdates = (planId: string) => call<SavedInfo>("apply_updates", { planId });

/** 启用或禁用模组。 */
export const toggleMod = (instanceId: string, modId: string, enabled: boolean) =>
  call<SavedInfo>("toggle_mod", { instanceId, modId, enabled });

/** 删除模组文件。 */
export const deleteMod = (instanceId: string, modId: string) =>
  call<SavedInfo>("delete_mod", { instanceId, modId });

/** 读取实例启动设置与继承状态。 */
export const readLaunchOptions = (instanceId: string, requestId = "") =>
  call<LaunchOptionsInfo>("read_launch_options", { instanceId, requestId });

/** 保存实例启动设置；`inherit` 表示恢复继承全局设置。 */
export const saveLaunchOptions = (
  token: string,
  instanceId: string,
  displayName: string,
  settings: LaunchSettings,
  inherit: boolean,
) => call<SavedInfo>("save_launch_options", { token, instanceId, displayName, settings, inherit });
