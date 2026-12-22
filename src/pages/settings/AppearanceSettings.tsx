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
      notify(error instanceof Error ? error.message : "导入失败。");
    } finally {
      if (languageInput.current) languageInput.current.value = "";
    }
  };

  return (
    <div className="settings-cards">
      <SettingsCard title="主题">
        <SettingRow
          title="深浅模式"
          control={
            <div className="segmented" role="radiogroup" aria-label="深浅模式">
              {(
                [
                  ["light", "浅色"],
                  ["dark", "深色"],
                  ["system", "跟随系统"],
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
          <span className="setting-subtitle">选择浅色、深色，或自动跟随系统外观</span>
        </SettingRow>

        <SettingRow
          title="主题色"
          control={
            <div className="theme-swatches" role="radiogroup" aria-label="主题色">
              {ACCENT_PRESETS.map((preset) => {
                const selected = preset.id === accentId;
                return (
                  <button
                    key={preset.id}
                    type="button"
                    role="radio"
                    aria-checked={selected}
                    aria-label={preset.label}
                    data-tip={preset.label}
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
          <span className="setting-subtitle">应用到按钮、高亮选中态与焦点边框的主强调色</span>
        </SettingRow>
      </SettingsCard>

      <SettingsCard title="外观">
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
                    {labelOf(pack)}{pack.source === "plugin" ? `（插件：${pack.pluginName ?? ""}）` : ""}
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
          title={
            <>
              主页按钮对齐
            </>
          }
          control={
            <div className="segmented" role="radiogroup" aria-label="主页按钮对齐">
              {(
                [
                  ["right", "向右对齐"],
                  ["center", "居中对齐"],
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
          title="引导模式"
          control={
            <button
              type="button"
              role="switch"
              aria-checked={guideMode}
              aria-label="引导模式"
              className={`switch${guideMode ? " on" : ""}`}
              onClick={() => setGuideMode(!guideMode)}
            >
              <span className="switch-thumb" />
            </button>
          }
        >
          <span className="setting-subtitle">开启后悬停核心控件时以图标展示快捷操作提示</span>
        </SettingRow>
        <SettingRow
          title="恢复默认窗口尺寸"
          control={
            <button
              type="button"
              className="btn ghost"
              onClick={() =>
                void resetWindowCommand()
                  .then((result) => notify(result.message))
                  .catch((error) =>
                    notify(error instanceof Error ? error.message : "重置窗口尺寸失败。"),
                  )
              }
            >
              恢复默认
            </button>
          }
        >
          <span className="setting-subtitle">将启动器窗口恢复到默认大小</span>
        </SettingRow>
      </SettingsCard>
    </div>
  );
}
