import type { Kernel } from "./client.js";

/** Supported frontend UI slots for executable plugin extensions. */
export type PluginWidgetSlot = "home.widget" | "settings.panel";

/** Custom top-level page contributed by a plugin extension. */
export interface PluginNavPageContribution {
  id: string;
  label: string;
  /** Mounts plugin UI into `container`; optionally returns a cleanup callback. */
  mount: (container: HTMLElement) => void | (() => void);
}

/** Custom widget card contributed into a host UI slot. */
export interface PluginWidgetContribution {
  id: string;
  title: string;
  slot: PluginWidgetSlot;
  mount: (container: HTMLElement) => void | (() => void);
}

/** Lifecycle and navigation hook payloads emitted by the host UI. */
export interface PluginHookMap {
  "page:change": { page: string };
  "launch:before": { instanceId: string; accountId: string };
  "launch:after": { instanceId: string; accountId: string; ok: boolean };
}

/** Namespaced key-value storage isolated per plugin identifier. */
export interface PluginStorage {
  get: (key: string) => string | null;
  set: (key: string, value: string) => void;
  remove: (key: string) => void;
}

/** Controlled context passed to a plugin extension's `activate(ctx)` entrypoint. */
export interface PluginExtensionContext {
  readonly pluginId: string;
  readonly pluginName: string;
  readonly version: string;
  readonly permissions: readonly string[];
  readonly kernel: Kernel;
  readonly storage: PluginStorage;
  notify: (message: string) => void;
  navigate: (page: string) => void;
  registerPage: (page: PluginNavPageContribution) => () => void;
  registerWidget: (widget: PluginWidgetContribution) => () => void;
  on: <K extends keyof PluginHookMap>(
    event: K,
    handler: (payload: PluginHookMap[K]) => void,
  ) => () => void;
}

/** Module shape expected from `contributes.extension.entry`. */
export interface PluginExtensionModule {
  activate: (
    ctx: PluginExtensionContext,
  ) => void | (() => void) | Promise<void | (() => void)>;
  deactivate?: () => void | Promise<void>;
}
