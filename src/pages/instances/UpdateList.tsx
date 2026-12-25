import { useState } from "react";
import { AppSelect } from "../../components/AppInput";
import { useI18n } from "../../i18n";
import type { ContentUpdateInfo } from "../../types/launcher";

const filters = ["all", "available", "current", "unknown", "failed"] as const;
type Filter = typeof filters[number];

function status(item: ContentUpdateInfo): Exclude<Filter, "all"> {
  if (item.origin === "unknown") return "unknown";
  if (item.error) return "failed";
  return item.available ? "available" : "current";
}

export function UpdateList({ items, selected, onSelect }: {
  items: ContentUpdateInfo[];
  selected: string[];
  onSelect: (ids: string[]) => void;
}) {
  const { t } = useI18n();
  const [filter, setFilter] = useState<Filter>("all");
  const counts = { all: items.length, available: 0, current: 0, unknown: 0, failed: 0 };
  for (const item of items) counts[status(item)]++;
  const visible = items.filter((item) => filter === "all" || status(item) === filter);
  const checked = new Set(selected);
  return (
    <>
      <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
        <AppSelect aria-label={t("instances.maintenance.updateFilter")} value={filter}
          onChange={(event) => setFilter(event.target.value as Filter)}>
          {filters.map((key) => (
            <option key={key} value={key}>{t(`instances.maintenance.filters.${key}`)} ({counts[key]})</option>
          ))}
        </AppSelect>
        <span className="muted" role="status">
          {t("instances.maintenance.updateSummary", { ...counts, selected: selected.length })}
        </span>
        {counts.available > 0 && (
          <button type="button" className="btn ghost"
            onClick={() => onSelect(selected.length === counts.available ? [] : items.filter((item) => item.available).map((item) => item.id))}>
            {selected.length === counts.available ? t("instances.maintenance.clearUpdates") : t("instances.maintenance.selectAvailable")}
          </button>
        )}
      </div>
      <div className="stack" style={{ gap: 8, maxHeight: 320, overflowY: "auto" }}>
        {visible.length === 0 && <p className="muted">{t("instances.maintenance.emptyFilter")}</p>}
        {visible.map((item) => {
          const state = status(item);
          const origin = item.origin === "manual" ? t("instances.maintenance.manualMod")
            : item.origin === "managed" ? t("instances.maintenance.managedContent") : "";
          const detail = state === "available" ? item.after
            : state === "failed" ? item.error : t(`instances.maintenance.filters.${state}`);
          return (
            <label key={item.id} className="checkbox">
              <input type="checkbox" disabled={!item.available} checked={checked.has(item.id)}
                onChange={(event) => onSelect(event.target.checked ? [...selected, item.id] : selected.filter((id) => id !== item.id))} />
              <span style={{ overflowWrap: "anywhere" }}>
                {item.name}{origin && <span className="muted"> · {origin}</span>}
                <br />
                <span className="muted">{item.before}{item.before && (item.available ? " → " : " · ")}{detail}</span>
              </span>
            </label>
          );
        })}
      </div>
    </>
  );
}
