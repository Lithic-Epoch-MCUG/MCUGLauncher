/**
 * @mcugl/plugin-sdk — typed client for the MCUGL Launcher kernel.
 *
 * Compatible with `mcugl.kernel/v1`: snake_case command names, camelCase
 * arguments, `ApiError`, `SavedInfo` and resource snapshots are unchanged.
 */
export {
  ALL_COMMANDS,
  HOST_COMMANDS,
  KERNEL_METHODS,
  type CommandArgs,
  type CommandArgsMap,
  type CommandName,
  type CommandResult,
  type CommandResultMap,
  type LoginSourceInfo,
  type McugAccountInfo,
  type McugAccountStateInfo,
  type McugFriendEntryInfo,
  type McugFriendsSnapshotInfo,
  type McugPresenceInfo,
  type McugPublicUserInfo,
  type McugSearchUserInfo,
  type McugSubmissionResult,
  type Snapshot,
  type SourcePresetInput,
  type SubmitMcugAnnouncementRequest,
  type SubmitMcugQuoteRequest,
  type SubmitMcugRecommendationRequest,
  type SubmitMcugServerRequest,
  type ThirdPartySourceInput,
} from "./commands.js";

export {
  KernelError,
  createKernel,
  kernelAvailable,
  kernelRuntime,
  kernelTransport,
  toKernelError,
  type ArgsTuple,
  type Kernel,
  type KernelCore,
  type KernelErrorCode,
  type KernelMethods,
  type KernelOptions,
  type KernelTransport,
  type TauriInternals,
} from "./client.js";

export type {
  ActivePluginContributions,
  ActivePluginExtension,
  ActivePluginLocale,
  ActivePluginLoginSource,
  ActivePluginTheme,
  FrontendInfo,
  FrontendList,
  FrontendSummary,
  KernelLimits,
  KernelManifest,
  KernelRuntimeInfo,
  PluginContributions,
  PluginExtensionContribution,
  PluginFrontendContribution,
  PluginList,
  PluginLocaleContribution,
  PluginLoginSourceContribution,
  PluginSummary,
  PluginThemeContribution,
} from "./manifest.js";

export {
  LiquidGlassSurface,
  createLiquidGlassSurface,
  isLiquidGlassAvailable,
  isWebGpuAvailable,
  liquidGlassRuntime,
  loadLiquidGlassEngine,
  renderBackgroundToBitmap,
  type LiquidGlassAddOptions,
  type LiquidGlassAppearance,
  type LiquidGlassBackgroundSource,
  type LiquidGlassMaterial,
  type LiquidGlassMorphOptions,
  type LiquidGlassRect,
  type LiquidGlassRuntimeInfo,
  type LiquidGlassSurfaceOptions,
  type LiquidGlassWasmModule,
  type RawLiquidGlassInstance,
} from "./liquidGlass.js";

export type {
  PluginExtensionContext,
  PluginExtensionModule,
  PluginHookMap,
  PluginNavPageContribution,
  PluginStorage,
  PluginWidgetContribution,
  PluginWidgetSlot,
} from "./extension.js";

export {
  PLUGIN_PERMISSIONS,
  createScopedKernel,
  isCommandPermitted,
  requiredPermissionForCommand,
  type BuiltinPluginPermission,
  type KernelPermissionCategory,
  type PluginPermission,
} from "./permissions.js";

export * from "./methods.js";
