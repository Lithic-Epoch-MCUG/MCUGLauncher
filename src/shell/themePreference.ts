import { useEffect, useState } from "react";
import { broadcastThemePreference, listenThemePreference } from "../api/window";

export type ThemeMode = "light" | "dark" | "system";
export type ResolvedTheme = "light" | "dark";

export interface AccentPreset {
  id: string;
  label: string;
  swatch: string;
  light: {
    accent: string;
    dark: string;
    deep: string;
    soft: string;
    tint: string;
    wash: string;
  };
  dark: {
    accent: string;
    dark: string;
    deep: string;
    soft: string;
    tint: string;
    wash: string;
  };
}

export const ACCENT_PRESETS: AccentPreset[] = [
  {
    id: "blue",
    label: "海蓝",
    swatch: "#3b82f6",
    light: {
      accent: "#3b82f6",
      dark: "#2563eb",
      deep: "#1d4ed8",
      soft: "#bfdbfe",
      tint: "#dbeafe",
      wash: "#eff6ff",
    },
    dark: {
      accent: "#3b82f6",
      dark: "#60a5fa",
      deep: "#93c5fd",
      soft: "rgb(59 130 246 / 45%)",
      tint: "rgb(59 130 246 / 24%)",
      wash: "rgb(59 130 246 / 14%)",
    },
  },
  {
    id: "emerald",
    label: "翠绿",
    swatch: "#10b981",
    light: {
      accent: "#10b981",
      dark: "#059669",
      deep: "#047857",
      soft: "#a7f3d0",
      tint: "#d1fae5",
      wash: "#ecfdf5",
    },
    dark: {
      accent: "#10b981",
      dark: "#34d399",
      deep: "#6ee7b7",
      soft: "rgb(16 185 129 / 45%)",
      tint: "rgb(16 185 129 / 24%)",
      wash: "rgb(16 185 129 / 14%)",
    },
  },
  {
    id: "violet",
    label: "紫罗兰",
    swatch: "#8b5cf6",
    light: {
      accent: "#8b5cf6",
      dark: "#7c3aed",
      deep: "#6d28d9",
      soft: "#ddd6fe",
      tint: "#ede9fe",
      wash: "#f5f3ff",
    },
    dark: {
      accent: "#8b5cf6",
      dark: "#a78bfa",
      deep: "#c4b5fd",
      soft: "rgb(139 92 246 / 45%)",
      tint: "rgb(139 92 246 / 24%)",
      wash: "rgb(139 92 246 / 14%)",
    },
  },
  {
    id: "rose",
    label: "绯红",
    swatch: "#f43f5e",
    light: {
      accent: "#f43f5e",
      dark: "#e11d48",
      deep: "#be123c",
      soft: "#fecdd3",
      tint: "#ffe4e6",
      wash: "#fff1f2",
    },
    dark: {
      accent: "#f43f5e",
      dark: "#fb7185",
      deep: "#fda4af",
      soft: "rgb(244 63 94 / 45%)",
      tint: "rgb(244 63 94 / 24%)",
      wash: "rgb(244 63 94 / 14%)",
    },
  },
  {
    id: "amber",
    label: "琥珀",
    swatch: "#f59e0b",
    light: {
      accent: "#f59e0b",
      dark: "#d97706",
      deep: "#b45309",
      soft: "#fde68a",
      tint: "#fef3c7",
      wash: "#fffbeb",
    },
    dark: {
      accent: "#f59e0b",
      dark: "#fbbf24",
      deep: "#fcd34d",
      soft: "rgb(245 158 11 / 45%)",
      tint: "rgb(245 158 11 / 24%)",
      wash: "rgb(245 158 11 / 14%)",
    },
  },
  {
    id: "cyan",
    label: "青蓝",
    swatch: "#06b6d4",
    light: {
      accent: "#06b6d4",
      dark: "#0891b2",
      deep: "#0e7490",
      soft: "#a5f3fc",
      tint: "#cffafe",
      wash: "#ecfeff",
    },
    dark: {
      accent: "#06b6d4",
      dark: "#22d3ee",
      deep: "#67e8f9",
      soft: "rgb(6 182 212 / 45%)",
      tint: "rgb(6 182 212 / 24%)",
      wash: "rgb(6 182 212 / 14%)",
    },
  },
  {
    id: "slate",
    label: "石墨",
    swatch: "#475569",
    light: {
      accent: "#475569",
      dark: "#334155",
      deep: "#1e293b",
      soft: "#cbd5e1",
      tint: "#e2e8f0",
      wash: "#f1f5f9",
    },
    dark: {
      accent: "#64748b",
      dark: "#94a3b8",
      deep: "#cbd5e1",
      soft: "rgb(148 163 184 / 45%)",
      tint: "rgb(148 163 184 / 22%)",
      wash: "rgb(148 163 184 / 12%)",
    },
  },
];

const MODE_KEY = "mcugl.ui.themeMode";
const ACCENT_KEY = "mcugl.ui.accentColor";

const listeners = new Set<() => void>();
let mediaBound = false;

function systemPrefersDark(): boolean {
  return typeof window !== "undefined" && window.matchMedia("(prefers-color-scheme: dark)").matches;
}

export function getThemeMode(): ThemeMode {
  const raw = window.localStorage.getItem(MODE_KEY);
  if (raw === "light" || raw === "dark" || raw === "system") return raw;
  return "light";
}

export function getAccentId(): string {
  const raw = window.localStorage.getItem(ACCENT_KEY);
  if (raw && ACCENT_PRESETS.some((item) => item.id === raw)) return raw;
  return ACCENT_PRESETS[0].id;
}

export function resolveTheme(mode: ThemeMode): ResolvedTheme {
  if (mode === "system") return systemPrefersDark() ? "dark" : "light";
  return mode;
}

export function applyThemePreference(): void {
  const mode = getThemeMode();
  const resolved = resolveTheme(mode);
  const accentId = getAccentId();
  const preset = ACCENT_PRESETS.find((item) => item.id === accentId) ?? ACCENT_PRESETS[0];
  const palette = resolved === "dark" ? preset.dark : preset.light;

  const root = document.documentElement;
  root.dataset.theme = resolved;
  root.style.colorScheme = resolved;
  root.style.setProperty("--app-accent", palette.accent);
  root.style.setProperty("--app-accent-dark", palette.dark);
  root.style.setProperty("--app-accent-deep", palette.deep);
  root.style.setProperty("--app-accent-soft", palette.soft);
  root.style.setProperty("--app-accent-tint", palette.tint);
  root.style.setProperty("--app-accent-wash", palette.wash);
}

export function initThemePreference(): void {
  applyThemePreference();
  if (!mediaBound && typeof window !== "undefined") {
    mediaBound = true;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", () => {
      if (getThemeMode() === "system") {
        applyThemePreference();
        listeners.forEach((listener) => listener());
      }
    });
    window.addEventListener("storage", (event) => {
      if (event.key === MODE_KEY || event.key === ACCENT_KEY || event.key === null) {
        applyThemePreference();
        listeners.forEach((listener) => listener());
      }
    });
    void listenThemePreference(() => {
      applyThemePreference();
      listeners.forEach((listener) => listener());
    });
  }
}

export function setThemeMode(mode: ThemeMode): void {
  window.localStorage.setItem(MODE_KEY, mode);
  applyThemePreference();
  listeners.forEach((listener) => listener());
  broadcastThemePreference();
}

export function setAccentId(id: string): void {
  if (!ACCENT_PRESETS.some((item) => item.id === id)) return;
  window.localStorage.setItem(ACCENT_KEY, id);
  applyThemePreference();
  listeners.forEach((listener) => listener());
  broadcastThemePreference();
}

export function useThemeMode(): ThemeMode {
  const [mode, setMode] = useState<ThemeMode>(getThemeMode);
  useEffect(() => {
    const listener = () => setMode(getThemeMode());
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }, []);
  return mode;
}

export function useAccentId(): string {
  const [accent, setAccent] = useState<string>(getAccentId);
  useEffect(() => {
    const listener = () => setAccent(getAccentId());
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }, []);
  return accent;
}
