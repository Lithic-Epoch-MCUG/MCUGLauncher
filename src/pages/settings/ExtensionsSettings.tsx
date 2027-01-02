import { useI18n } from "../../i18n";
import { usePluginDetailsShown } from "../../shell/pluginDisplayPreference";
import {
  PluginMountView,
  usePluginExtensions,
  usePluginWidgets,
} from "../../state/pluginExtensions";
import {
  PluginItemRow,
  PluginPendingModal,
} from "./PluginManagerShared";
import SettingRow from "./SettingRow";
import SettingsCard from "./SettingsCard";
import { usePluginManager } from "./usePluginManager";

interface ExtensionsSettingsProps {
  active: boolean;
}

/** 插件：统一管理全部第三方插件包（`.mcuglp` / `.mcuglf`），不展示内置官方前端。 */
export default function ExtensionsSettings({ active }: ExtensionsSettingsProps) {
  const { t } = useI18n();
  const showPluginDetails = usePluginDetailsShown();
  const { extensionErrors } = usePluginExtensions();
  const settingsWidgets = usePluginWidgets("settings.panel");
  const {
    plugins,
    icons,
    activeFrontend,
    busy,
    pending,
    setPending,
    importPlugin,
    switchFrontend,
    togglePlugin,
    reload,
    confirmPending,
  } = usePluginManager(active, "extensions:all");

  if (!active) return null;

  const isEmpty = plugins === null || plugins.length === 0;

  return (
    <div className={`settings-cards${isEmpty ? " is-fill-empty" : ""}`}>
      <SettingsCard
        title={
          <>
            <span>{t("settings.extensions.cardTitle")}</span>
            <span className="kbd-group">
              <kbd className="kbd">Ctrl</kbd>
              <kbd className="kbd">/</kbd>
            </span>
          </>
        }
      >
        <SettingRow
          title={t("settings.extensions.manageTitle")}
          control={
            <div className="setting-control">
              <button
                type="button"
                className="btn primary"
                disabled={busy}
                onClick={() => void importPlugin()}
              >
                {t("settings.extensions.importBtn")}
              </button>
              <button
                type="button"
                className="btn ghost"
                disabled={busy}
                onClick={() => void reload()}
              >
                {t("settings.extensions.reloadBtn")}
              </button>
            </div>
          }
        >
          <span className="setting-subtitle">
            {activeFrontend
              ? t("settings.extensions.activeFrontendCustom")
              : t("settings.extensions.activeFrontendOfficial")}
          </span>
        </SettingRow>

        {plugins && plugins.length > 0
          ? plugins.map((item) => {
              const key = `${item.identifier}@${item.version}`;
              return (
                <PluginItemRow
                  key={key}
                  item={item}
                  icon={icons[key]}
                  busy={busy}
                  showPluginDetails={showPluginDetails}
                  scope="all"
                  extensionError={extensionErrors[item.identifier]}
                  onUseFrontend={(id) => void switchFrontend(id)}
                  onToggle={(target) => void togglePlugin(target)}
                  onRemove={(target) => setPending({ kind: "remove", item: target })}
                />
              );
            })
          : null}
      </SettingsCard>

      {plugins === null ? (
        <div className="plugin-empty-state">{t("settings.extensions.loadingList")}</div>
      ) : plugins.length === 0 ? (
        <div className="plugin-empty-state">{t("settings.extensions.emptyList")}</div>
      ) : null}

      {settingsWidgets.length > 0 ? (
        <SettingsCard title={t("settings.extensions.panelsCardTitle")}>
          {settingsWidgets.map((widget) => (
            <div
              className="setting-row"
              key={widget.fullKey}
              style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}
            >
              <span className="setting-title">
                {widget.title} <span className="muted">· {widget.pluginName}</span>
              </span>
              <PluginMountView mount={widget.mount} pluginName={widget.pluginName} />
            </div>
          ))}
        </SettingsCard>
      ) : null}

      <PluginPendingModal
        pending={pending}
        onClose={() => setPending(null)}
        onConfirm={() => void confirmPending()}
      />
    </div>
  );
}
