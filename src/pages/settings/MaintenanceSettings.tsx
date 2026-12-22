import { useEffect, useState } from "react";
import { openPathInExplorer } from "../../api/commands/pathPicker";
import {
  getSystemInfo as getSystemInfoCommand,
  resetWindow as resetWindowCommand,
} from "../../api/commands/settings";
import {
  backupSaves as backupSavesCommand,
  listSaveBackups as listSaveBackupsCommand,
  restoreSave as restoreSaveCommand,
} from "../../api/commands/saves";
import { AppTextarea } from "../../components/AppInput";
import { useI18n } from "../../i18n";
import type { SaveBackupInfo, SystemInfo } from "../../types/launcher";
import SettingHint from "./SettingHint";
import SettingRow from "./SettingRow";
import SettingsCard from "./SettingsCard";
import { useSettingsStatus } from "./useSettingsStatus";

interface MaintenanceSettingsProps {
  active: boolean;
}

/** 维护：存档备份、窗口/目录恢复与系统信息。 */
export default function MaintenanceSettings({ active }: MaintenanceSettingsProps) {
  const { t } = useI18n();
  const { say } = useSettingsStatus();
  const [backups, setBackups] = useState<SaveBackupInfo[]>([]);
  const [sysInfo, setSysInfo] = useState<SystemInfo | null>(null);
  const [diagnostics, setDiagnostics] = useState("");

  const formatDiagnostics = (info: SystemInfo) =>
    [
      `MCUG Launcher ${info.app}`,
      ...(info.dotnet ? [`.NET ${info.dotnet}`] : []),
      `WebView2 ${info.webview}`,
      t("settings.maintenance.diagOs", { os: info.os }),
      t("settings.maintenance.diagRoot", { root: info.root }),
      t("settings.maintenance.diagData", { data: info.data }),
    ].join("\n");

  useEffect(() => {
    if (!active) return;
    void listSaveBackupsCommand().then(setBackups).catch((error: unknown) => say("maintenance:saves", String(error)));
    void getSystemInfoCommand().then((info) => {
      setSysInfo(info);
      setDiagnostics(formatDiagnostics(info));
    });
  }, [active]);

  if (!active) return null;

  const backupSaves = async () => {
    say("maintenance:saves", t("settings.maintenance.backingUpSaves"));
    const result = await backupSavesCommand();
    setBackups(await listSaveBackupsCommand());
    say("maintenance:saves", result.message);
  };

  const restoreSave = async (id: string, world: string) => {
    say("maintenance:saves", t("settings.maintenance.restoringSave"));
    const result = await restoreSaveCommand(id, world);
    say("maintenance:saves", result.message);
  };

  const copyDiagnostics = async () => {
    if (diagnostics.length === 0) {
      say("maintenance:system", t("settings.maintenance.readSysInfoFirst"));
      return;
    }
    try {
      await navigator.clipboard.writeText(diagnostics);
      say("maintenance:system", t("settings.maintenance.diagCopied"));
    } catch {
      say("maintenance:system", t("settings.maintenance.clipboardUnavailable"));
    }
  };

  const readSystemInfo = async () => {
    const info = await getSystemInfoCommand();
    setSysInfo(info);
    setDiagnostics(formatDiagnostics(info));
    say("maintenance:system", t("settings.maintenance.sysInfoUpdated"));
  };

  return (
    <div className="settings-cards">
      <SettingsCard
        title={
          <>
            {t("settings.maintenance.savesCard")}
            <SettingHint tip={t("settings.maintenance.savesTip")} />
          </>
        }
      >
        <SettingRow
          title={t("settings.maintenance.saveBackupTitle")}
          control={
            <div className="setting-control">
              <button type="button" className="btn primary" onClick={() => void backupSaves().catch((error: unknown) => say("maintenance:saves", String(error)))}>
                {t("settings.maintenance.backupNow")}
              </button>
              <button
                type="button"
                className="btn ghost"
                onClick={() =>
                  void openPathInExplorer("", "saves").then((message) =>
                    say("maintenance:saves", message),
                  )
                }
              >
                {t("settings.maintenance.openBtn")}
              </button>
            </div>
          }
        >
          <span className="setting-subtitle">{t("settings.maintenance.savesTip")}</span>
        </SettingRow>
        <div className="stack settings-list">
          {backups.length === 0 ? (
            <p className="muted">{t("settings.maintenance.noBackups")}</p>
          ) : (
            backups.map((backup) => (
              <div className="stack settings-list-group" key={backup.id}>
                <span>
                  {t("settings.maintenance.backupSummary", {
                    created: backup.created,
                    count: backup.worlds.length,
                  })}
                </span>
                {backup.worlds.map((world) => (
                  <button
                    key={world}
                    type="button"
                    className="btn ghost settings-self-start"
                    onClick={() => void restoreSave(backup.id, world).catch((error: unknown) => say("maintenance:saves", String(error)))}
                  >
                    {t("settings.maintenance.restoreAs", { world })}
                  </button>
                ))}
              </div>
            ))
          )}
        </div>
      </SettingsCard>

      <SettingsCard title={t("settings.maintenance.recoveryCard")}>
        <SettingRow
          title={t("settings.maintenance.resetWindowTitle")}
          control={
            <button
              type="button"
              className="btn ghost"
              onClick={() =>
                void resetWindowCommand()
                  .then((result) => say("maintenance:recovery", result.message))
                  .catch((error) =>
                    say(
                      "maintenance:recovery",
                      error instanceof Error ? error.message : t("settings.appearance.resetWindowFailed"),
                    ),
                  )
              }
            >
              {t("settings.maintenance.restoreBtn")}
            </button>
          }
        >
          <span className="setting-subtitle">{t("settings.appearance.resetWindowHint")}</span>
        </SettingRow>

        <SettingRow
          title={t("settings.maintenance.configDirTitle")}
          control={
            <button
              type="button"
              className="btn ghost"
              onClick={() =>
                void openPathInExplorer(sysInfo?.data ?? "", "config").then((message) =>
                  say("maintenance:recovery", message),
                )
              }
            >
              {t("settings.maintenance.openBtn")}
            </button>
          }
        >
          <span className="setting-subtitle">{sysInfo?.data || t("settings.maintenance.configDirHint")}</span>
        </SettingRow>

        <SettingRow
          title={t("settings.maintenance.gameDirTitle")}
          control={
            <button
              type="button"
              className="btn ghost"
              onClick={() =>
                void openPathInExplorer(sysInfo?.root ?? "", "root").then((message) =>
                  say("maintenance:recovery", message),
                )
              }
            >
              {t("settings.maintenance.openBtn")}
            </button>
          }
        >
          <span className="setting-subtitle">{sysInfo?.root || t("settings.maintenance.gameDirHint")}</span>
        </SettingRow>
      </SettingsCard>

      <SettingsCard
        title={
          <>
            {t("settings.maintenance.systemCard")}
            <SettingHint tip={t("settings.maintenance.systemTip")} />
          </>
        }
      >
        <SettingRow
          title={t("settings.maintenance.diagTitle")}
          control={
            <div className="setting-control">
              <button type="button" className="btn primary" onClick={() => void readSystemInfo()}>
                {t("settings.maintenance.readBtn")}
              </button>
              <button type="button" className="btn ghost" onClick={() => void copyDiagnostics()}>
                {t("settings.maintenance.copyBtn")}
              </button>
            </div>
          }
        >
          <span className="setting-subtitle">{t("settings.maintenance.systemTip")}</span>
        </SettingRow>
        <AppTextarea className="log-box" readOnly value={diagnostics} />
      </SettingsCard>
    </div>
  );
}
