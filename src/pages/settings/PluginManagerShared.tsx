import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { PluginSummary } from "../../api/commands/frontend";
import chevronLeftIcon from "../../assets/icons/ui/chevron-left.svg";
import cubeIcon from "../../assets/icons/ui/cube.svg";
import trashIcon from "../../assets/icons/ui/trash.svg";
import Modal from "../../components/Modal";
import SvgIcon from "../../components/SvgIcon";
import { useI18n } from "../../i18n";
import {
  contributionLabels,
  fileName,
  hasAdditiveContributions,
  otherCapabilityLabels,
  resolveOfficialCopy,
  type OfficialFrontendManifest,
  type PluginCapabilityScope,
  type PluginPendingAction,
} from "./usePluginManager";

interface SettingsSubpageTransitionProps<T extends string> {
  /** 当前目标视图键；`"root"` 代表主界面，其余值代表二级界面。 */
  viewKey: T;
  /** 所在设置分区是否处于激活态；失活时静默复位，不触发退场动画。 */
  active: boolean;
  children: (shown: T) => ReactNode;
}

type TransitionPhase = "idle" | "exit-push" | "enter-push" | "exit-pop" | "enter-pop";

const SUBPAGE_EXIT_MS = 120;
const SUBPAGE_ENTER_MS = 200;

/**
 * 设置主界面 ↔ 二级界面方向性过渡容器：
 * 进入二级页时左推淡出 + 右侧滑入，返回时右推淡出 + 左侧滑入。
 */
export function SettingsSubpageTransition<T extends string>({
  viewKey,
  active,
  children,
}: SettingsSubpageTransitionProps<T>) {
  const [shown, setShown] = useState<T>(viewKey);
  const [phase, setPhase] = useState<TransitionPhase>("idle");
  const containerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!active) {
      setShown(viewKey);
      setPhase("idle");
      return;
    }
    if (viewKey === shown) return;

    const reducedMotion =
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (reducedMotion) {
      setShown(viewKey);
      setPhase("idle");
      return;
    }

    const pushing = viewKey !== "root";
    setPhase(pushing ? "exit-push" : "exit-pop");

    const swapTimer = window.setTimeout(() => {
      setShown(viewKey);
      setPhase(pushing ? "enter-push" : "enter-pop");
    }, SUBPAGE_EXIT_MS);

    return () => {
      window.clearTimeout(swapTimer);
    };
  }, [active, viewKey, shown]);

  useEffect(() => {
    if (phase !== "enter-push" && phase !== "enter-pop") return;
    const settleTimer = window.setTimeout(() => {
      setPhase("idle");
    }, SUBPAGE_ENTER_MS);
    return () => {
      window.clearTimeout(settleTimer);
    };
  }, [phase]);

  // 切入或退回视图后将外层滚动容器复位到顶部
  useLayoutEffect(() => {
    if (phase === "enter-push" || phase === "enter-pop") {
      const scroller = containerRef.current?.closest(".split-content");
      scroller?.scrollTo({ top: 0 });
    }
  }, [shown, phase]);

  const phaseClass = phase === "idle" ? "" : ` is-${phase}`;

  return (
    <div ref={containerRef} key={shown} className={`settings-subpage-stage${phaseClass}`}>
      {children(shown)}
    </div>
  );
}

interface SettingsSubpageHeaderProps {
  backLabel: string;
  title: string;
  onBack: () => void;
  actions?: ReactNode;
}

/** 设置二级界面顶部返回栏：左侧纯图标返回按钮 + 标题，右侧操作按钮。 */
export function SettingsSubpageHeader({
  backLabel,
  title,
  onBack,
  actions,
}: SettingsSubpageHeaderProps) {
  return (
    <div className="settings-subpage-head">
      <div className="settings-subpage-left">
        <button
          type="button"
          className="btn ghost settings-subpage-back"
          aria-label={backLabel}
          data-tip={backLabel}
          onClick={onBack}
        >
          <SvgIcon src={chevronLeftIcon} className="settings-subpage-back-icon" />
        </button>
        <h2 className="h2 settings-subpage-title">{title}</h2>
      </div>
      {actions ? <div className="settings-subpage-actions">{actions}</div> : null}
    </div>
  );
}

interface OfficialFrontendRowProps {
  official: OfficialFrontendManifest;
  activeFrontend: string | null;
  busy: boolean;
  showPluginDetails: boolean;
  onUseOfficial: () => void;
}

/** 官方内置前端包条目（在「插件」与「前端包管理」共用）。 */
export function OfficialFrontendRow({
  official,
  activeFrontend,
  busy,
  showPluginDetails,
  onUseOfficial,
}: OfficialFrontendRowProps) {
  const { t } = useI18n();
  const { name: officialName, description: officialDesc } = resolveOfficialCopy(official);
  const officialMeta = showPluginDetails
    ? [
        official.identifier,
        official.author,
        t("settings.extensions.kernelPrefix", { api: official.kernelApi }),
        t("settings.extensions.tagFrontend"),
      ]
        .filter(Boolean)
        .join(" · ")
    : [official.author, t("settings.extensions.tagFrontend")].filter(Boolean).join(" · ");

  return (
    <div className="setting-row" key="__official__">
      <div className="frontend-info">
        {official.icon ? (
          <img
            className="frontend-icon"
            src={`./${official.icon}`}
            alt={t("settings.extensions.iconAlt", { name: officialName })}
          />
        ) : (
          <span className="frontend-icon fallback" aria-hidden="true">
            <SvgIcon src={cubeIcon} className="frontend-icon-glyph" />
          </span>
        )}
        <div className="setting-copy">
          <span className="setting-title">
            {officialName} <span className="muted">{official.version}</span>
            {activeFrontend === null ? (
              <span className="status">{t("settings.extensions.inUse")}</span>
            ) : null}
          </span>
          {officialMeta ? <span className="muted">{officialMeta}</span> : null}
          {officialDesc ? <span className="muted">{officialDesc}</span> : null}
        </div>
      </div>
      <div className="settings-actions">
        {activeFrontend === null ? null : (
          <button
            type="button"
            className="btn ghost"
            disabled={busy}
            onClick={onUseOfficial}
          >
            {t("settings.extensions.useFrontend")}
          </button>
        )}
        <span
          className="plugin-uninstall-wrap"
          data-tip={t("settings.extensions.officialUninstallTip")}
          data-tip-side="left"
        >
          <button
            type="button"
            className="plugin-uninstall-btn"
            disabled
            aria-label={t("settings.extensions.uninstall")}
          >
            <SvgIcon src={trashIcon} className="plugin-uninstall-icon" />
          </button>
        </span>
      </div>
    </div>
  );
}

interface PluginItemRowProps {
  item: PluginSummary;
  icon: string | null | undefined;
  busy: boolean;
  showPluginDetails: boolean;
  scope: PluginCapabilityScope;
  extensionError?: string;
  onUseFrontend?: (identifier: string) => void;
  onToggle?: (item: PluginSummary) => void;
  onRemove: (item: PluginSummary) => void;
}

/** 单个第三方插件条目：按当前视图范围（全部 / 前端 / 主题 / 语言）渲染对应控制项与多能力提示。 */
export function PluginItemRow({
  item,
  icon,
  busy,
  showPluginDetails,
  scope,
  extensionError,
  onUseFrontend,
  onToggle,
  onRemove,
}: PluginItemRowProps) {
  const { t } = useI18n();
  const tags = contributionLabels(item, showPluginDetails);
  const hasFrontend = Boolean(item.contributes.frontend);
  const hasAdditive = hasAdditiveContributions(item.contributes);
  const otherCaps = scope === "all" ? [] : otherCapabilityLabels(item, scope);

  const scopeDetail =
    scope === "themes" && item.contributes.themes?.length
      ? item.contributes.themes.map((th) => th.name || th.id).join(" · ")
      : scope === "locales" && item.contributes.locales?.length
        ? item.contributes.locales.map((loc) => `${loc.name} (${loc.code})`).join(" · ")
        : "";

  const itemMeta = showPluginDetails
    ? [
        item.identifier,
        item.author,
        t("settings.extensions.kernelPrefix", { api: item.kernelApi }),
        tags.join(" / "),
      ]
        .filter(Boolean)
        .join(" · ")
    : [item.author, scope === "all" ? tags.join(" / ") : scopeDetail || tags.join(" / ")]
        .filter(Boolean)
        .join(" · ");

  const showUseFrontendBtn =
    (scope === "all" || scope === "frontend") && hasFrontend && !item.activeFrontend && Boolean(onUseFrontend);
  const showToggleBtn =
    (scope === "all" || scope === "themes" || scope === "locales") && hasAdditive && Boolean(onToggle);

  return (
    <div className="setting-row">
      <div className="frontend-info">
        {icon ? (
          <img
            className="frontend-icon"
            src={icon}
            alt={t("settings.extensions.iconAlt", { name: item.name })}
          />
        ) : (
          <span className="frontend-icon fallback" aria-hidden="true">
            <SvgIcon src={cubeIcon} className="frontend-icon-glyph" />
          </span>
        )}
        <div className="setting-copy">
          <span className="setting-title">
            {item.name} <span className="muted">{item.version}</span>
            {item.activeFrontend && (scope === "all" || scope === "frontend") ? (
              <span className="status">{t("settings.extensions.currentFrontend")}</span>
            ) : null}
            {item.enabled && (scope === "all" || scope === "themes" || scope === "locales") ? (
              <span className="status">{t("settings.extensions.enabledBadge")}</span>
            ) : null}
          </span>
          {itemMeta ? <span className="muted">{itemMeta}</span> : null}
          {item.description ? <span className="muted">{item.description}</span> : null}
          {otherCaps.length > 0 ? (
            <span className="plugin-multi-note">
              {t("settings.packs.alsoProvides", { caps: otherCaps.join(" / ") })}
            </span>
          ) : null}
          {extensionError ? (
            <span className="status">
              {t("settings.extensions.extensionLoadFailed", { error: extensionError })}
            </span>
          ) : null}
        </div>
      </div>
      <div className="settings-actions">
        {showUseFrontendBtn ? (
          <button
            type="button"
            className="btn ghost"
            disabled={busy}
            onClick={() => onUseFrontend?.(item.identifier)}
          >
            {t("settings.extensions.useFrontend")}
          </button>
        ) : null}
        {showToggleBtn ? (
          <button
            type="button"
            className="btn ghost"
            disabled={busy}
            onClick={() => onToggle?.(item)}
          >
            {item.enabled ? t("settings.extensions.disable") : t("settings.extensions.enable")}
          </button>
        ) : null}
        <button
          type="button"
          className="plugin-uninstall-btn"
          disabled={busy}
          aria-label={t("settings.extensions.uninstall")}
          data-tip={t("settings.extensions.uninstall")}
          data-tip-side="left"
          onClick={() => onRemove(item)}
        >
          <SvgIcon src={trashIcon} className="plugin-uninstall-icon" />
        </button>
      </div>
    </div>
  );
}

interface PluginPendingModalProps {
  pending: PluginPendingAction;
  onClose: () => void;
  onConfirm: () => void;
}

/** 统一的插件导入 / 卸载确认弹窗。 */
export function PluginPendingModal({ pending, onClose, onConfirm }: PluginPendingModalProps) {
  const { t } = useI18n();
  if (!pending) return null;

  const removeCaps = pending.kind === "remove" ? contributionLabels(pending.item, false) : [];

  return (
    <Modal
      title={
        pending.kind === "install"
          ? t("settings.extensions.modalInstallTitle")
          : t("settings.extensions.modalRemoveTitle")
      }
      onClose={onClose}
      footer={(close) => (
        <>
          <button type="button" className="btn ghost" onClick={() => close()}>
            {t("common.cancel")}
          </button>
          <button
            type="button"
            className="btn primary"
            onClick={() => close(onConfirm)}
          >
            {pending.kind === "install"
              ? t("settings.extensions.confirmInstall")
              : t("settings.extensions.confirmRemove")}
          </button>
        </>
      )}
    >
      {pending.kind === "install" ? (
        <div className="stack">
          <span>
            {t("settings.extensions.installBodyLead")}
            <strong>{fileName(pending.path)}</strong>
            {t("settings.extensions.installBodyTail")}
          </span>
          <span className="muted">{t("settings.extensions.installBodyWarn")}</span>
        </div>
      ) : (
        <div className="stack">
          <span>
            {t("settings.extensions.removeBodyLead")}
            <strong>{pending.item.name}</strong> {pending.item.version}
            {t("settings.extensions.removeBodyTail")}
          </span>
          {removeCaps.length > 1 ? (
            <span className="muted">
              {t("settings.packs.removeMultiWarn", { caps: removeCaps.join(" / ") })}
            </span>
          ) : null}
          <span className="muted">{t("settings.extensions.removeBodyHint")}</span>
        </div>
      )}
    </Modal>
  );
}
