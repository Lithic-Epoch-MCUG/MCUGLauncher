import { call } from "../invoke";
import type { InstanceSaveInfo, SaveBackupInfo, SavedInfo } from "../../types/launcher";

/** 预览指定实例的本地存档列表（包含世界名、版本、模式、图标与已装数据包）。 */
export const listInstanceSaves = (instanceId: string) =>
  call<InstanceSaveInfo[]>("list_instance_saves", { instanceId });

/** 列出本机存档备份。 */
export const listSaveBackups = () => call<SaveBackupInfo[]>("list_save_backups");

/** 立即备份当前实例存档。 */
export const backupSaves = () => call<SavedInfo>("backup_saves");

/** 从指定备份恢复某个世界。 */
export const restoreSave = (id: string, world: string) => call<SavedInfo>("restore_save", { id, world });
