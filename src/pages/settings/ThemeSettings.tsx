import { useEffect, useMemo, useState, type CSSProperties } from "react";
import checkIcon from "../../assets/icons/ui/check.svg";
import chevronRightIcon from "../../assets/icons/ui/chevron-right.svg";
import SvgIcon from "../../components/SvgIcon";
import { useI18n } from "../../i18n";
import { usePluginDetailsShown } from "../../shell/pluginDisplayPreference";
import {
  ACCENT_PRESETS,
  setAccentId,
  setThemeMode,
  useAccentId,
  useThemeMode,
} from "../../shell/themePreference";
import {
  OfficialFrontendRow,
  PluginItemRow,
  PluginPendingModal,
  SettingsSubpageHeader,
  SettingsSubpageTransition,
} from "./PluginManagerShared";
import SettingRow from "./SettingRow";
import SettingsCard from "./SettingsCard";
import { resolveOfficialCopy, usePluginManager } from "./usePluginManager";

interface ThemeSettingsProps {
  active: boolean;
}

type ThemeSubpage = "root" | "themes" | "frontends";

/** 主题：深浅模式、主题色，以及主题包 / 前端包两个二级管理界面。 */
export default function ThemeSettings({ active }: ThemeSettingsProps) {
  const { t } = useI18n();
  const themeMode = useThemeMode();
  const accentId = useAccentId();
  const showPluginDetails = usePluginDetailsShown();
  const [subpage, setSubpage] = useState<ThemeSubpage>("root");

  const {
    official,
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
  } = usePluginManager(active, "theme:packs");

  useEffect(() => {
    if (!active) setSubpage("root");
  }, [active]);

  const themePlugins = useMemo(
    () => (plugins ?? []).filter((item) => Boolean(item.contributes.themes && item.contributes.themes.length > 0)),
    [plugins],
  );

  const frontendPlugins = useMemo(
    () => (plugins ?? []).filter((item) => Boolean(item.contributes.frontend)),
    [plugins],
  );

  const enabledThemeCount = useMemo(
    () => themePlugins.filter((item) => item.enabled).length,
    [themePlugins],
  );

  const activeFrontendLabel = useMemo(() => {
    if (!activeFrontend) return resolveOfficialCopy(official).name;
    const matched = frontendPlugins.find((item) => item.identifier === activeFrontend);
    return matched ? matched.name : activeFrontend;
  }, [activeFrontend, frontendPlugins, official]);

  if (!active) return null;

  return (
    <>
      <SettingsSubpageTransition viewKey={subpage} active={active}>
        {(shown) => {
          if (shown === "themes") {
            const isEmpty = plugins === null || themePlugins.length === 0;
            return (
              <div className={`settings-cards${isEmpty ? " is-fill-empty" : ""}`}>
                <SettingsSubpageHeader
                  backLabel={t("settings.appearance.backToTheme")}
                  title={t("settings.packs.themesTitle")}
                  onBack={() => setSubpage("root")}
                  actions={
                    <button
                      type="button"
                      className="btn primary"
                      disabled={busy}
                      onClick={() => void importPlugin()}
                    >
                      {t("settings.packs.themesImportBtn")}
                    </button>
                  }
                />

                {plugins === null ? (
                  <div className="plugin-empty-state">{t("settings.extensions.loadingList")}</div>
                ) : themePlugins.length === 0 ? (
                  <div className="plugin-empty-state">{t("settings.packs.themesEmpty")}</div>
                ) : (
                  <div className="card stack settings-card">
                    {themePlugins.map((item) => {
                      const key = `${item.identifier}@${item.version}`;
                      return (
                        <PluginItemRow
                          key={key}
                          item={item}
                          icon={icons[key]}
                          busy={busy}
                          showPluginDetails={showPluginDetails}
                          scope="themes"
                          onToggle={(target) => void togglePlugin(target)}
                          onRemove={(target) => setPending({ kind: "remove", item: target })}
                        />
                      );
                    })}
                  </div>
                )}
              </div>
            );
          }

          if (shown === "frontends") {
            return (
              <div className="settings-cards">
                <SettingsSubpageHeader
                  backLabel={t("settings.appearance.backToTheme")}
                  title={t("settings.packs.frontendsTitle")}
                  onBack={() => setSubpage("root")}
                  actions={
                    <>
                      <button
                        type="button"
                        className="btn ghost"
                        disabled={busy}
                        onClick={() => void reload()}
                      >
                        {t("settings.extensions.reloadBtn")}
                      </button>
                      <button
                        type="button"
                        className="btn primary"
                        disabled={busy}
                        onClick={() => void importPlugin()}
                      >
                        {t("settings.packs.frontendsImportBtn")}
                      </button>
                    </>
                  }
                />

                <div className="card stack settings-card">
                  <OfficialFrontendRow
                    official={official}
                    activeFrontend={activeFrontend}
                    busy={busy}
                    showPluginDetails={showPluginDetails}
                    onUseOfficial={() => void switchFrontend(null)}
                  />

                  {plugins === null ? (
                    <div className="plugin-empty-state">{t("settings.extensions.loadingList")}</div>
                  ) : (
                    frontendPlugins.map((item) => {
                      const key = `${item.identifier}@${item.version}`;
                      return (
                        <PluginItemRow
                          key={key}
                          item={item}
                          icon={icons[key]}
                          busy={busy}
                          showPluginDetails={showPluginDetails}
                          scope="frontend"
                          onUseFrontend={(id) => void switchFrontend(id)}
                          onRemove={(target) => setPending({ kind: "remove", item: target })}
                        />
                      );
                    })
                  )}
                </div>
              </div>
            );
          }

          return (
            <div className="settings-cards">
              <SettingsCard title={t("settings.appearance.themeCard")}>
                <SettingRow
                  title={t("settings.appearance.themeMode")}
                  control={
                    <div
                      className="segmented"
                      role="radiogroup"
                      aria-label={t("settings.appearance.themeMode")}
                    >
                      {(
                        [
                          ["light", t("settings.appearance.modeLight")],
                          ["dark", t("settings.appearance.modeDark")],
                          ["system", t("settings.appearance.modeSystem")],
                        ] as const
                      ).map(([value, label]) => (
                        <button
                          key={value}
                          type="button"
                          role="radio"
                          aria-checked={themeMode === value}
                          className={`segmented-option${themeMode === value ? " is-selected" : ""}`}
                          onClick={() => setThemeMode(value)}
                        >
                          {label}
                        </button>
                      ))}
                    </div>
                  }
                >
                  <span className="setting-subtitle">{t("settings.appearance.themeModeHint")}</span>
                </SettingRow>

                <SettingRow
                  title={t("settings.appearance.accentColor")}
                  control={
                    <div
                      className="theme-swatches"
                      role="radiogroup"
                      aria-label={t("settings.appearance.accentColor")}
                    >
                      {ACCENT_PRESETS.map((preset) => {
                        const selected = preset.id === accentId;
                        const accentLabel = t(`settings.appearance.accents.${preset.id}`);
                        return (
                          <button
                            key={preset.id}
                            type="button"
                            role="radio"
                            aria-checked={selected}
                            aria-label={accentLabel}
                            data-tip={accentLabel}
                            className={`theme-swatch${selected ? " is-selected" : ""}`}
                            style={{ "--swatch-color": preset.swatch } as CSSProperties}
                            onClick={() => setAccentId(preset.id)}
                          >
                            {selected ? <SvgIcon src={checkIcon} className="theme-swatch-check" /> : null}
                          </button>
                        );
                      })}
                    </div>
                  }
                >
                  <span className="setting-subtitle">{t("settings.appearance.accentColorHint")}</span>
                </SettingRow>
              </SettingsCard>

              <SettingsCard title={t("settings.appearance.packsCard")}>
                <SettingRow
                  title={t("settings.appearance.themePacksTitle")}
                  control={
                    <div className="setting-control">
                      <span className="settings-drill-summary">
                        {themePlugins.length > 0
                          ? t("settings.packs.themesCountSummary", {
                              enabled: enabledThemeCount,
                              total: themePlugins.length,
                            })
                          : t("settings.packs.themesCountNone")}
                      </span>
                      <button
                        type="button"
                        className="btn ghost settings-drill-icon-btn"
                        aria-label={t("settings.appearance.themePacksTitle")}
                        onClick={() => setSubpage("themes")}
                      >
                        <SvgIcon src={chevronRightIcon} className="settings-drill-chevron" />
                      </button>
                    </div>
                  }
                >
                  <span className="setting-subtitle">{t("settings.appearance.themePacksHint")}</span>
                </SettingRow>

                <SettingRow
                  title={t("settings.appearance.frontendPacksTitle")}
                  control={
                    <div className="setting-control">
                      <span className="settings-drill-summary">{activeFrontendLabel}</span>
                      <button
                        type="button"
                        className="btn ghost settings-drill-icon-btn"
                        aria-label={t("settings.appearance.frontendPacksTitle")}
                        onClick={() => setSubpage("frontends")}
                      >
                        <SvgIcon src={chevronRightIcon} className="settings-drill-chevron" />
                      </button>
                    </div>
                  }
                >
                  <span className="setting-subtitle">{t("settings.appearance.frontendPacksHint")}</span>
                </SettingRow>
              </SettingsCard>
            </div>
          );
        }}
      </SettingsSubpageTransition>

      <PluginPendingModal
        pending={pending}
        onClose={() => setPending(null)}
        onConfirm={() => void confirmPending()}
      />
    </>
  );
}
