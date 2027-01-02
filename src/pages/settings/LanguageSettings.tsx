import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import checkIcon from "../../assets/icons/ui/check.svg";
import chevronRightIcon from "../../assets/icons/ui/chevron-right.svg";
import cubeIcon from "../../assets/icons/ui/cube.svg";
import trashIcon from "../../assets/icons/ui/trash.svg";
import { AppSearchInput } from "../../components/AppInput";
import SvgIcon from "../../components/SvgIcon";
import { getLanguagePackCoverage, useI18n, type LanguagePack } from "../../i18n";
import { usePluginDetailsShown } from "../../shell/pluginDisplayPreference";
import { useToast } from "../../shell/toast";
import {
  PluginItemRow,
  PluginPendingModal,
  SettingsSubpageHeader,
  SettingsSubpageTransition,
} from "./PluginManagerShared";
import { usePluginManager } from "./usePluginManager";
import "./LanguageSettings.css";

interface LanguageSettingsProps {
  active: boolean;
}

type LanguageSubpage = "root" | "packs";

interface LanguageItem {
  pack: LanguagePack;
  nativeLabel: string;
  localizedLabel: string;
  coverage: number;
  removable: boolean;
}

function resolveLocalizedName(code: string, displayLocale: string): string {
  try {
    const formatter = new Intl.DisplayNames([displayLocale], { type: "language" });
    return formatter.of(code) ?? "";
  } catch {
    return "";
  }
}

/** 语言：参照 Modrinth 语言列表（无旗帜标识），并内置合并管理 .json 与 .mcuglp 的「语言包管理」二级界面。 */
export default function LanguageSettings({ active }: LanguageSettingsProps) {
  const { locale, setLocale, t, packs, labelOf, builtinCodes, importPack, removePack } = useI18n();
  const { notify } = useToast();
  const showPluginDetails = usePluginDetailsShown();
  const languageInput = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");
  const [subpage, setSubpage] = useState<LanguageSubpage>("root");

  const {
    plugins,
    icons,
    busy,
    pending,
    setPending,
    importPlugin,
    togglePlugin,
    confirmPending,
  } = usePluginManager(active && subpage === "packs", "language:packs");

  useEffect(() => {
    if (!active) setSubpage("root");
  }, [active]);

  const items = useMemo<LanguageItem[]>(() => {
    return packs.map((pack) => {
      const nativeLabel = labelOf(pack);
      const intlName = resolveLocalizedName(pack.code, locale);
      let localizedLabel = intlName && intlName !== nativeLabel ? intlName : "";
      if (pack.source === "plugin") {
        const suffix = t("settings.languagePluginSuffix", { name: pack.pluginName ?? "" });
        localizedLabel = localizedLabel ? `${localizedLabel}${suffix}` : suffix.replace(/^[（(]|[）)]$/g, "");
      } else if (!localizedLabel && pack.source === "local") {
        localizedLabel = pack.code;
      }
      return {
        pack,
        nativeLabel,
        localizedLabel,
        coverage: getLanguagePackCoverage(pack),
        removable: !builtinCodes.includes(pack.code) && pack.source !== "plugin",
      };
    });
  }, [packs, labelOf, locale, builtinCodes, t]);

  const localPacks = useMemo(
    () => items.filter((item) => item.pack.source === "local"),
    [items],
  );

  const localePlugins = useMemo(
    () => (plugins ?? []).filter((item) => Boolean(item.contributes.locales && item.contributes.locales.length > 0)),
    [plugins],
  );

  const filteredItems = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return items;
    return items.filter(({ pack, nativeLabel, localizedLabel }) => {
      const haystack = [
        pack.code,
        pack.nativeName ?? "",
        pack.regionName ?? "",
        pack.name ?? "",
        pack.pluginName ?? "",
        nativeLabel,
        localizedLabel,
      ]
        .join(" ")
        .toLowerCase();
      return haystack.includes(needle);
    });
  }, [items, query]);

  const standardItems = useMemo(
    () => filteredItems.filter((item) => item.pack.source === "builtin"),
    [filteredItems],
  );
  const customItems = useMemo(
    () => filteredItems.filter((item) => item.pack.source !== "builtin"),
    [filteredItems],
  );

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

  const handleRowKeyDown = (event: KeyboardEvent<HTMLDivElement>, code: string) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      setLocale(code);
    }
  };

  const renderRow = (item: LanguageItem) => {
    const selected = item.pack.code === locale;
    return (
      <div
        key={item.pack.code}
        role="radio"
        tabIndex={0}
        aria-checked={selected}
        className={`lang-row${selected ? " is-selected" : ""}`}
        onClick={() => setLocale(item.pack.code)}
        onKeyDown={(event) => handleRowKeyDown(event, item.pack.code)}
      >
        <div className="lang-row-main">
          <span className="lang-row-native">{item.nativeLabel}</span>
          {item.localizedLabel ? (
            <span className="lang-row-localized">{item.localizedLabel}</span>
          ) : null}
        </div>

        <div className="lang-row-side">
          {item.removable ? (
            <button
              type="button"
              className="lang-row-remove"
              aria-label={t("settings.languageRemove")}
              data-tip={t("settings.languageRemove")}
              onClick={(event) => {
                event.stopPropagation();
                removePack(item.pack.code);
              }}
            >
              <SvgIcon src={trashIcon} className="lang-row-remove-icon" />
            </button>
          ) : null}
          <span className="lang-row-progress">{item.coverage}%</span>
          <span className={`lang-radio${selected ? " is-selected" : ""}`} aria-hidden="true">
            {selected ? <SvgIcon src={checkIcon} className="lang-radio-check" /> : null}
          </span>
        </div>
      </div>
    );
  };

  return (
    <>
      <input
        ref={languageInput}
        type="file"
        accept="application/json,.json"
        hidden
        onChange={(event) => void importLanguageFile(event.target.files)}
      />

      <SettingsSubpageTransition viewKey={subpage} active={active}>
        {(shown) => {
          if (shown === "packs") {
            const loading = plugins === null && localPacks.length === 0;
            const empty = plugins !== null && localPacks.length === 0 && localePlugins.length === 0;

            return (
              <div className={`settings-cards${loading || empty ? " is-fill-empty" : ""}`}>
                <SettingsSubpageHeader
                  backLabel={t("settings.languageBack")}
                  title={t("settings.packs.localesTitle")}
                  onBack={() => setSubpage("root")}
                  actions={
                    <>
                      <button
                        type="button"
                        className="btn ghost"
                        onClick={() => languageInput.current?.click()}
                      >
                        {t("settings.packs.localesImportJsonBtn")}
                      </button>
                      <button
                        type="button"
                        className="btn primary"
                        disabled={busy}
                        onClick={() => void importPlugin()}
                      >
                        {t("settings.packs.localesImportPluginBtn")}
                      </button>
                    </>
                  }
                />

                {loading ? (
                  <div className="plugin-empty-state">{t("settings.extensions.loadingList")}</div>
                ) : empty ? (
                  <div className="plugin-empty-state">{t("settings.packs.localesEmpty")}</div>
                ) : (
                  <div className="card stack settings-card">
                    {localPacks.map((item) => {
                      const selected = item.pack.code === locale;
                      const meta = [
                        item.pack.code,
                        `${item.coverage}%`,
                        item.pack.author,
                        t("settings.packs.localesJsonTag"),
                      ]
                        .filter(Boolean)
                        .join(" · ");
                      return (
                        <div className="setting-row" key={`local:${item.pack.code}`}>
                          <div className="frontend-info">
                            <span className="frontend-icon fallback" aria-hidden="true">
                              <SvgIcon src={cubeIcon} className="frontend-icon-glyph" />
                            </span>
                            <div className="setting-copy">
                              <span className="setting-title">
                                {item.nativeLabel}
                                {selected ? (
                                  <span className="status"> · {t("settings.packs.inUseLanguage")}</span>
                                ) : null}
                              </span>
                              <span className="muted">{meta}</span>
                            </div>
                          </div>
                          <div className="settings-actions">
                            {!selected ? (
                              <button
                                type="button"
                                className="btn ghost"
                                onClick={() => setLocale(item.pack.code)}
                              >
                                {t("settings.packs.useLanguage")}
                              </button>
                            ) : null}
                            <button
                              type="button"
                              className="plugin-uninstall-btn"
                              aria-label={t("settings.languageRemove")}
                              data-tip={t("settings.languageRemove")}
                              data-tip-side="left"
                              onClick={() => removePack(item.pack.code)}
                            >
                              <SvgIcon src={trashIcon} className="plugin-uninstall-icon" />
                            </button>
                          </div>
                        </div>
                      );
                    })}

                    {localePlugins.map((item) => {
                      const key = `${item.identifier}@${item.version}`;
                      return (
                        <PluginItemRow
                          key={key}
                          item={item}
                          icon={icons[key]}
                          busy={busy}
                          showPluginDetails={showPluginDetails}
                          scope="locales"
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

          return (
            <div className="settings-cards lang-page">
              <section className="settings-section lang-section">
                <h2 className="h2 settings-section-title">{t("settings.languageCard")}</h2>

                <div className="lang-notice" role="note">
                  <svg
                    className="lang-notice-icon"
                    viewBox="0 0 20 20"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="1.75"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    aria-hidden="true"
                  >
                    <path d="M8.85 3.65 2.4 14.8a1.3 1.3 0 0 0 1.13 1.95h12.94a1.3 1.3 0 0 0 1.13-1.95L11.15 3.65a1.3 1.3 0 0 0-2.3 0Z" />
                    <path d="M10 7.6v3.7" />
                    <circle cx="10" cy="14" r="0.65" fill="currentColor" stroke="none" />
                  </svg>
                  <p className="lang-notice-text">{t("settings.languageFallbackNotice")}</p>
                </div>

                <div className="lang-lead-row">
                  <p className="lang-lead">{t("settings.languageLead")}</p>
                  <button
                    type="button"
                    className="btn ghost settings-drill-trigger"
                    onClick={() => setSubpage("packs")}
                  >
                    <span>{t("settings.languageManageBtn")}</span>
                    <SvgIcon src={chevronRightIcon} className="settings-drill-chevron" />
                  </button>
                </div>

                <AppSearchInput
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  onClear={() => setQuery("")}
                  clearLabel={t("settings.languageClearSearch")}
                  placeholder={t("settings.languageSearchPlaceholder")}
                  aria-label={t("settings.languageSearchPlaceholder")}
                />

                {standardItems.length === 0 && customItems.length === 0 ? (
                  <div className="lang-empty">{t("settings.languageEmptySearch")}</div>
                ) : (
                  <div className="lang-groups" role="radiogroup" aria-label={t("settings.language")}>
                    {standardItems.length > 0 ? (
                      <div className="lang-group">
                        <h3 className="lang-group-title">{t("settings.languageStandardGroup")}</h3>
                        <div className="lang-list">{standardItems.map(renderRow)}</div>
                      </div>
                    ) : null}

                    {customItems.length > 0 ? (
                      <div className="lang-group">
                        <h3 className="lang-group-title">{t("settings.languageCustomGroup")}</h3>
                        <div className="lang-list">{customItems.map(renderRow)}</div>
                      </div>
                    ) : null}
                  </div>
                )}
              </section>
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
