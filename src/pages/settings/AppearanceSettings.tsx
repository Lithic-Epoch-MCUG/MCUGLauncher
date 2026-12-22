import { useRef, type CSSProperties } from "react";
import { resetWindow as resetWindowCommand } from "../../api/commands/settings";
import checkIcon from "../../assets/icons/ui/check.svg";
import { AppSelect } from "../../components/AppInput";
import SvgIcon from "../../components/SvgIcon";
import { useI18n } from "../../i18n";
import { setGuideMode, useGuideMode } from "../../shell/guideModePreference";
import { setHomeAlignment, useHomeAlignment } from "../../shell/homeAlignment";
import {
  ACCENT_PRESETS,
  setAccentId,
  setThemeMode,
  useAccentId,
  useThemeMode,
} from "../../shell/themePreference";
import { useToast } from "../../shell/toast";
import SettingRow from "./SettingRow";
import SettingsCard from "./SettingsCard";

interface AppearanceSettingsProps {
  active: boolean;
}

/** 外观：深浅模式、主题色、语言、引导模式与窗口尺寸。 */
export default function AppearanceSettings({ active }: AppearanceSettingsProps) {
  const { locale, setLocale, t, packs, labelOf, builtinCodes, importPack, removePack } = useI18n();
  const { notify } = useToast();
  const themeMode = useThemeMode();
  const accentId = useAccentId();
  const homeAlignment = useHomeAlignment();
  const guideMode = useGuideMode();
  const languageInput = useRef<HTMLInputElement>(null);

  if (!active) return null;

  const importLanguageFile = async (files: FileList | null) => {
    const file = files?.[0];
    if (!file) return;
    try {
      const pack = importPack(await file.text());
      notify(
        t("settings.languageImported", {
          name: pack.nativeName ?? pack.name ?? pack.code,
          code: pack.code,
        }),
      );
    } catch (error) {
      notify(error instanceof Error ? error.message : t("settings.languageImportFailed"));
    } finally {
      if (languageInput.current) languageInput.current.value = "";
    }
  };

  return (
    <div className="settings-cards">
      <SettingsCard title={t("settings.appearance.themeCard")}>
        <SettingRow
          title={t("settings.appearance.themeMode")}
          control={
            <div className="segmented" role="radiogroup" aria-label={t("settings.appearance.themeMode")}>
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
            <div className="theme-swatches" role="radiogroup" aria-label={t("settings.appearance.accentColor")}>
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

      <SettingsCard title={t("settings.appearance.appearanceCard")}>
        <SettingRow
          title={
            <>
              {t("settings.language")}
            </>
          }
          control={
            <div className="setting-control">
              <AppSelect
                className="setting-control-select"
                value={locale}
                onChange={(event) => {
                  setLocale(event.target.value);
                }}
              >
                {packs.map((pack) => (
                  <option key={pack.code} value={pack.code}>
                    {labelOf(pack)}
                    {pack.source === "plugin"
                      ? t("settings.languagePluginSuffix", { name: pack.pluginName ?? "" })
                      : ""}
                  </option>
                ))}
              </AppSelect>
              <button type="button" className="btn ghost" onClick={() => languageInput.current?.click()}>
                {t("settings.languageImport")}
              </button>
              {builtinCodes.includes(locale) || packs.find((pack) => pack.code === locale)?.source === "plugin" ? null : (
                <button
                  type="button"
                  className="btn ghost"
                  onClick={() => {
                    removePack(locale);
                  }}
                >
                  {t("settings.languageRemove")}
                </button>
              )}
            </div>
          }
        />
        <input
          ref={languageInput}
          type="file"
          accept="application/json,.json"
          hidden
          onChange={(event) => void importLanguageFile(event.target.files)}
        />

        <SettingRow
          title={t("settings.appearance.homeAlignment")}
          control={
            <div className="segmented" role="radiogroup" aria-label={t("settings.appearance.homeAlignment")}>
              {(
                [
                  ["right", t("settings.appearance.alignRight")],
                  ["center", t("settings.appearance.alignCenter")],
                ] as const
              ).map(([value, label]) => (
                <button
                  key={value}
                  type="button"
                  role="radio"
                  aria-checked={homeAlignment === value}
                  className={`segmented-option${homeAlignment === value ? " is-selected" : ""}`}
                  onClick={() => setHomeAlignment(value)}
                >
                  {label}
                </button>
              ))}
            </div>
          }
        />
        <SettingRow
          title={t("settings.appearance.guideMode")}
          control={
            <button
              type="button"
              role="switch"
              aria-checked={guideMode}
              aria-label={t("settings.appearance.guideMode")}
              className={`switch${guideMode ? " on" : ""}`}
              onClick={() => setGuideMode(!guideMode)}
            >
              <span className="switch-thumb" />
            </button>
          }
        >
          <span className="setting-subtitle">{t("settings.appearance.guideModeHint")}</span>
        </SettingRow>
        <SettingRow
          title={t("settings.appearance.resetWindow")}
          control={
            <button
              type="button"
              className="btn ghost"
              onClick={() =>
                void resetWindowCommand()
                  .then((result) => notify(result.message))
                  .catch((error) =>
                    notify(error instanceof Error ? error.message : t("settings.appearance.resetWindowFailed")),
                  )
              }
            >
              {t("settings.appearance.resetWindowBtn")}
            </button>
          }
        >
          <span className="setting-subtitle">{t("settings.appearance.resetWindowHint")}</span>
        </SettingRow>
      </SettingsCard>
    </div>
  );
}
