/**
 * The 84 kernel methods plus the host management commands, with their
 * argument and result types.
 *
 * Invoke names stay snake_case and arguments stay camelCase: that is exactly
 * what the launcher already accepts, so the SDK adds types without changing
 * the wire contract.
 */
import type {
  AccountInfo,
  AppSettingsPatch,
  AvatarInfo,
  CommunityData,
  ContentSearchResult,
  ContentUpdatePreviewInfo,
  ContentUpdatesInfo,
  DataSourceSet,
  DependencyReportInfo,
  FavoriteInfo,
  GameSessionInfo,
  InstanceCatalogInfo,
  InstanceSaveInfo,
  JavaInfo,
  KeyResultInfo,
  LauncherOverview,
  LaunchAcceptedInfo,
  LaunchOptionsInfo,
  LaunchSettings,
  LoaderListInfo,
  LoginSessionInfo,
  ModInfo,
  PackPreviewInfo,
  RecommendationInfo,
  ResourceVersionsInfo,
  SaveBackupInfo,
  SavedInfo,
  SavedServerInfo,
  ServerPingInfo,
  SettingsInfo,
  SystemInfoInfo,
  TaskInfo,
  TestResultInfo,
  UninstallPreviewInfo,
  VanillaVersionInfo,
} from "./generated.js";
import type {
  ActivePluginContributions,
  FrontendList,
  FrontendSummary,
  KernelManifest,
  PluginList,
  PluginSummary,
} from "./manifest.js";

/** Resource snapshots keep epoch/revision; only the payload is command-specific. */
export interface Snapshot<T> {
  epoch: string;
  revision: number;
  data: T;
}

export interface SaveFilter {
  name: string;
  extensions: string[];
}

export interface ContentDonationLink {
  id: string;
  platform: string;
  url: string;
}

export interface ContentLicenseInfo {
  id: string;
  name: string;
  url?: string | null;
}

export interface ContentGalleryItem {
  url: string;
  rawUrl?: string | null;
  title?: string | null;
  description?: string | null;
  featured: boolean;
  created: string;
}

export interface ContentDetailInfo {
  id: string;
  slug: string;
  title: string;
  description: string;
  body: string;
  iconUrl?: string | null;
  downloads: number;
  followers: number;
  categories: string[];
  additionalCategories: string[];
  loaders: string[];
  gameVersions: string[];
  clientSide: string;
  serverSide: string;
  projectType: string;
  published: string;
  updated: string;
  issuesUrl?: string | null;
  sourceUrl?: string | null;
  wikiUrl?: string | null;
  discordUrl?: string | null;
  donationUrls: ContentDonationLink[];
  license?: ContentLicenseInfo | null;
  gallery: ContentGalleryItem[];
  projectUrl: string;
}

export interface SourcePresetInput {
  clientId?: string;
  scope?: string;
  deviceCodePath?: string;
  tokenPath?: string;
}

export interface ThirdPartySourceInput extends SourcePresetInput {
  name: string;
  apiUrl: string;
  authType: "yggdrasil" | "oauth";
}

export interface LoginSourceInfo extends ThirdPartySourceInput {
  id: string;
}

export interface CommandArgsMap {
  get_overview: undefined;
  get_settings: undefined;
  list_accounts: undefined;
  list_instances: undefined;
  list_all_instances: undefined;
  list_instance_mods: { instanceId: string };
  analyze_instance_dependencies: { instanceId: string };
  list_servers: undefined;
  list_bookmarks: undefined;
  select_instance: { instanceId: string };
  launch_game: { instanceId: string; accountId: string };
  launch_to_server: { instanceId: string; accountId: string; serverAddress: string };
  save_server: { name: string; address: string; id?: string; instanceId?: string };
  delete_server: { id: string };
  ping_server: { address: string };
  read_avatar: { accountId?: string; refresh?: boolean };
  read_cape: { accountId?: string; refresh?: boolean };
  export_skin: { path: string; dataUrl: string };
  start_third_party_login: { source: ThirdPartySourceInput; account?: string; password?: string };
  list_login_sources: undefined;
  add_login_source: { name: string; apiUrl: string; authType: LoginSourceInfo["authType"]; preset?: SourcePresetInput };
  update_login_source: { id: string; name?: string; apiUrl?: string; preset?: SourcePresetInput };
  remove_login_source: { id: string };
  start_login: { provider: string; account?: string; password?: string };
  add_offline_account: { player: string };
  select_account: { accountId: string };
  forget_account: { accountId: string };
  upload_microsoft_skin: { accountId: string; dataUrl: string; variant: "classic" | "slim" };
  reset_microsoft_skin: { accountId: string };
  set_offline_skin: { path: string };
  get_login_session: { authSessionId: string };
  select_login_profile: { authSessionId: string; profileId: string };
  cancel_login: { authSessionId: string };
  save_settings: { patch: AppSettingsPatch; expectedRevision: number };
  remove_game_root: { root: string; expectedRevision: number };
  scan_java: { refresh?: boolean };
  get_java_versions: undefined;
  set_java_version: { major: number; path: string };
  detect_java_runtime: { path: string };
  install_java_runtime: { major: number };
  save_custom_sources: {
    sources: DataSourceSet;
    expectedRevision: number;
    activate?: boolean;
  };
  use_data_sources: { mode: string; expectedRevision: number };
  test_data_source: { name: string; url: string };
  reset_window: undefined;
  open_folder: { kind: string };
  read_log: undefined;
  get_system_info: undefined;
  verify_key: { role: string; key: string };
  pick_file: { title?: string; defaultDirectory?: string };
  pick_folder: { title?: string; defaultDirectory?: string };
  pick_save: { title?: string; defaultPath?: string; filters?: SaveFilter[] };
  list_instance_saves: { instanceId: string };
  list_save_backups: undefined;
  backup_saves: undefined;
  restore_save: { id: string; world: string };
  list_tasks: undefined;
  task_action: { id: string; action: string };
  list_game_sessions: undefined;
  stop_game: { sessionId: string };
  search_content: {
    category: string;
    query: string;
    game?: string;
    loader?: string;
    gameVersions?: string[];
    loaders?: string[];
    excludedLoaders?: string[];
    categories?: string[];
    excludedCategories?: string[];
  };
  get_content_detail: { id: string };
  list_content_versions: {
    id: string;
    requestId?: string;
    game?: string;
    loader?: string;
    category?: string;
    instance?: string;
  };
  queue_content_version: {
    token: string;
    versionId: string;
    mode?: string;
    path?: string;
    instanceId?: string;
    world?: string;
    instanceName?: string;
  };
  toggle_bookmark: {
    id: string;
    name: string;
    description: string;
    kind: string;
    author?: string;
  };
  list_vanilla_versions: undefined;
  list_vanilla_themes: { forceRefresh?: boolean };
  install_vanilla: { minecraftVersion: string; instanceName?: string };
  list_loaders: { minecraftVersion: string; loader: string };
  install_loader: {
    minecraftVersion: string;
    loader: string;
    loaderVersion: string;
    instanceName?: string;
  };
  preview_pack: { path: string; sourceInstanceId?: string };
  confirm_pack: {
    planId: string;
    name: string;
    directory: string;
    optionalFiles?: string[];
  };
  preview_uninstall: { instanceId: string };
  apply_uninstall: { planId: string };
  clone_instance: { instanceId: string; displayName: string; saves?: boolean; servers?: boolean };
  export_instance: { instanceId: string; path: string; servers?: boolean; saves?: boolean };
  import_instance: { path: string; displayName: string };
  migrate_instance: { instanceId: string; targetRoot: string; displayName: string; saves?: boolean; servers?: boolean };
  clean_game_directory: { instanceId: string; apply?: boolean; includeLibraries?: boolean };
  check_updates: { instanceId: string };
  preview_updates: { checkId: string; projects?: string[] };
  apply_updates: { planId: string };
  toggle_mod: { instanceId: string; modId: string; enabled: boolean };
  delete_mod: { instanceId: string; modId: string };
  read_launch_options: { instanceId: string; requestId?: string };
  save_launch_options: {
    token: string;
    instanceId: string;
    displayName: string;
    settings: LaunchSettings;
    inherit?: boolean;
  };
  get_community: undefined;
  refresh_community: undefined;
  save_recommendations: { items: RecommendationInfo[] };
  get_mcug_account: { refresh?: boolean };
  start_mcug_login: undefined;
  exchange_mcug_code: { code: string };
  cancel_mcug_login: undefined;
  logout_mcug_account: undefined;
  report_mcug_presence: { status: string; serverName?: string; gameVersion?: string };
  update_mcug_profile: {
    nickname?: string;
    bio?: string;
    qqNumber?: string;
    mcUsername?: string;
  };
  upload_mcug_avatar: { dataUrl: string };
  list_mcug_friends: undefined;
  search_mcug_users: { query: string };
  send_mcug_friend_request: { targetUserId: string };
  act_mcug_friend: { friendshipId: string; action: "accept" | "reject" | "block" | "unblock" };
  delete_mcug_friend: { friendshipId: string };
  submit_mcug_announcement: { request: SubmitMcugAnnouncementRequest };
  submit_mcug_server: { request: SubmitMcugServerRequest };
  submit_mcug_recommendation: { request: SubmitMcugRecommendationRequest };
  submit_mcug_quote: { request: SubmitMcugQuoteRequest };

  // Host management commands: the launcher uses them for its settings UI, but
  // a third-party frontend may call them too (e.g. a custom frontend manager).
  kernel_manifest: undefined;
  list_frontends: undefined;
  install_frontend: { path: string };
  use_frontend: { identifier: string | null; expectedRevision: number };
  remove_frontend: { identifier: string; version?: string; expectedRevision: number };
  reload_frontend: undefined;
  read_frontend_icon: { identifier: string; version?: string };
  list_plugins: undefined;
  read_plugin_icon: { identifier: string; version?: string };
  install_plugin: { path: string };
  set_plugin_enabled: { identifier: string; enabled: boolean; expectedRevision: number };
  remove_plugin: { identifier: string; version?: string; expectedRevision: number };
  get_active_plugin_contributions: undefined;
}

export interface CommandResultMap {
  get_overview: Snapshot<LauncherOverview>;
  get_settings: Snapshot<SettingsInfo>;
  list_accounts: Snapshot<AccountInfo[]>;
  list_instances: Snapshot<InstanceCatalogInfo>;
  list_all_instances: InstanceCatalogInfo;
  list_instance_mods: Snapshot<ModInfo[]>;
  analyze_instance_dependencies: DependencyReportInfo;
  list_servers: Snapshot<SavedServerInfo[]>;
  list_bookmarks: Snapshot<FavoriteInfo[]>;
  select_instance: SavedInfo;
  launch_game: LaunchAcceptedInfo;
  launch_to_server: LaunchAcceptedInfo;
  save_server: SavedInfo;
  delete_server: SavedInfo;
  ping_server: ServerPingInfo;
  read_avatar: AvatarInfo;
  read_cape: string | null;
  export_skin: string;
  start_login: LoginSessionInfo;
  start_third_party_login: LoginSessionInfo;
  list_login_sources: LoginSourceInfo[];
  add_login_source: LoginSourceInfo;
  update_login_source: LoginSourceInfo;
  remove_login_source: SavedInfo;
  add_offline_account: SavedInfo;
  select_account: SavedInfo;
  forget_account: SavedInfo;
  set_offline_skin: AvatarInfo;
  /** A successful call returns whether the local disk cache was updated. */
  upload_microsoft_skin: boolean;
  reset_microsoft_skin: boolean;
  get_login_session: LoginSessionInfo;
  select_login_profile: LoginSessionInfo;
  cancel_login: LoginSessionInfo;
  save_settings: SavedInfo;
  remove_game_root: SavedInfo;
  scan_java: JavaInfo[];
  get_java_versions: Record<string, string>;
  set_java_version: SavedInfo;
  detect_java_runtime: JavaInfo;
  install_java_runtime: JavaInfo;
  save_custom_sources: SavedInfo;
  use_data_sources: SavedInfo;
  test_data_source: TestResultInfo;
  reset_window: SavedInfo;
  open_folder: SavedInfo;
  read_log: string;
  get_system_info: SystemInfoInfo;
  verify_key: KeyResultInfo;
  pick_file: string | null;
  pick_folder: string | null;
  pick_save: string | null;
  list_instance_saves: InstanceSaveInfo[];
  list_save_backups: SaveBackupInfo[];
  backup_saves: SavedInfo;
  restore_save: SavedInfo;
  list_tasks: Snapshot<TaskInfo[]>;
  task_action: SavedInfo;
  list_game_sessions: Snapshot<GameSessionInfo[]>;
  stop_game: SavedInfo;
  search_content: ContentSearchResult;
  get_content_detail: ContentDetailInfo;
  list_content_versions: ResourceVersionsInfo;
  queue_content_version: SavedInfo;
  toggle_bookmark: SavedInfo;
  list_vanilla_versions: VanillaVersionInfo[];
  list_vanilla_themes: Record<string, string>;
  install_vanilla: SavedInfo;
  list_loaders: LoaderListInfo;
  install_loader: SavedInfo;
  preview_pack: PackPreviewInfo;
  confirm_pack: SavedInfo;
  preview_uninstall: UninstallPreviewInfo;
  apply_uninstall: SavedInfo;
  clone_instance: SavedInfo;
  export_instance: SavedInfo;
  import_instance: SavedInfo;
  migrate_instance: SavedInfo;
  clean_game_directory: SavedInfo;
  check_updates: ContentUpdatesInfo;
  preview_updates: ContentUpdatePreviewInfo;
  apply_updates: SavedInfo;
  toggle_mod: SavedInfo;
  delete_mod: SavedInfo;
  read_launch_options: LaunchOptionsInfo;
  save_launch_options: SavedInfo;
  get_community: Snapshot<CommunityData>;
  refresh_community: Snapshot<CommunityData>;
  save_recommendations: SavedInfo;
  get_mcug_account: McugAccountStateInfo;
  start_mcug_login: McugAccountInfo;
  exchange_mcug_code: McugAccountInfo;
  cancel_mcug_login: SavedInfo;
  logout_mcug_account: SavedInfo;
  report_mcug_presence: SavedInfo;
  update_mcug_profile: McugAccountInfo;
  upload_mcug_avatar: McugAccountInfo;
  list_mcug_friends: McugFriendsSnapshotInfo;
  search_mcug_users: McugSearchUserInfo[];
  send_mcug_friend_request: SavedInfo;
  act_mcug_friend: SavedInfo;
  delete_mcug_friend: SavedInfo;
  submit_mcug_announcement: McugSubmissionResult;
  submit_mcug_server: McugSubmissionResult;
  submit_mcug_recommendation: McugSubmissionResult;
  submit_mcug_quote: McugSubmissionResult;

  kernel_manifest: KernelManifest;
  list_frontends: FrontendList;
  install_frontend: FrontendSummary;
  use_frontend: SavedInfo;
  remove_frontend: SavedInfo;
  reload_frontend: SavedInfo;
  read_frontend_icon: string | null;
  list_plugins: PluginList;
  read_plugin_icon: string | null;
  install_plugin: PluginSummary;
  set_plugin_enabled: SavedInfo;
  remove_plugin: SavedInfo;
  get_active_plugin_contributions: ActivePluginContributions;
}

export interface McugPresenceInfo {
  status: string;
  isOnline: boolean;
  serverName: string;
  gameVersion: string;
  updatedAt: string;
}

export interface McugAccountInfo {
  id: string;
  email: string;
  nickname: string;
  avatarUrl: string;
  mcUsername: string;
  bio: string;
  qqNumber: string;
  role: string;
  expiresAt: string;
  presence: McugPresenceInfo | null;
}

export interface McugAccountStateInfo {
  loggedIn: boolean;
  expired: boolean;
  user: McugAccountInfo | null;
}

export interface McugPublicUserInfo {
  id: string;
  nickname: string;
  avatarUrl: string;
  mcUsername: string;
  bio: string;
  role: string;
  presence: McugPresenceInfo | null;
}

export interface McugFriendEntryInfo {
  friendshipId: string;
  status: string;
  createdAt: string;
  user: McugPublicUserInfo;
}

export interface McugFriendsSnapshotInfo {
  friends: McugFriendEntryInfo[];
  incoming: McugFriendEntryInfo[];
  outgoing: McugFriendEntryInfo[];
  blocked: McugFriendEntryInfo[];
}

export interface McugSearchUserInfo {
  id: string;
  nickname: string;
  avatarUrl: string;
  mcUsername: string;
  bio: string;
  role: string;
  relation: string;
  friendshipId: string;
  presence: McugPresenceInfo | null;
}

export interface McugSubmissionResult {
  id: string;
  status: string;
  published: boolean;
  message: string;
}

export interface SubmitMcugAnnouncementRequest {
  title: string;
  content: string;
  summary?: string;
  tag?: string;
  tagVariant?: string;
  servers?: string[];
  imageUrl?: string;
  expiresAt?: string;
  featured?: boolean;
  publishNow?: boolean;
}

export interface SubmitMcugServerRequest {
  name: string;
  version: string;
  summary: string;
  address?: string;
  authentication?: string;
  loader?: string;
  clientInfo?: string;
  downloadUrl?: string;
  audience?: string;
  note?: string;
  wikiSlug?: string;
  runStatus?: string;
  publishNow?: boolean;
}

export interface SubmitMcugRecommendationRequest {
  type: string;
  name: string;
  author?: string;
  description?: string;
  tags?: string[];
  version?: string;
  size?: string;
  url?: string;
  publishNow?: boolean;
}

export interface SubmitMcugQuoteRequest {
  type: string;
  text: string;
  author?: string;
  source?: string;
  imageUrl?: string;
  publishNow?: boolean;
}

export type CommandName = keyof CommandArgsMap;
export type CommandArgs<C extends CommandName> = CommandArgsMap[C];
export type CommandResult<C extends CommandName> = CommandResultMap[C];

/** The 105 methods advertised by `mcugl.kernel/v1`, in registration order. */
export const KERNEL_METHODS = [
  "get_overview",
  "get_settings",
  "list_accounts",
  "list_instances",
  "list_all_instances",
  "list_instance_mods",
  "analyze_instance_dependencies",
  "list_servers",
  "list_bookmarks",
  "select_instance",
  "launch_game",
  "launch_to_server",
  "save_server",
  "delete_server",
  "ping_server",
  "read_avatar",
  "read_cape",
  "export_skin",
  "start_login",
  "start_third_party_login",
  "list_login_sources",
  "add_login_source",
  "update_login_source",
  "remove_login_source",
  "get_login_session",
  "select_login_profile",
  "cancel_login",
  "add_offline_account",
  "select_account",
  "forget_account",
  "set_offline_skin",
  "upload_microsoft_skin",
  "reset_microsoft_skin",
  "save_settings",
  "remove_game_root",
  "scan_java",
  "get_java_versions",
  "set_java_version",
  "detect_java_runtime",
  "install_java_runtime",
  "save_custom_sources",
  "use_data_sources",
  "test_data_source",
  "reset_window",
  "open_folder",
  "read_log",
  "get_system_info",
  "verify_key",
  "pick_file",
  "pick_folder",
  "pick_save",
  "list_instance_saves",
  "list_save_backups",
  "backup_saves",
  "restore_save",
  "list_tasks",
  "task_action",
  "list_game_sessions",
  "stop_game",
  "search_content",
  "get_content_detail",
  "list_content_versions",
  "queue_content_version",
  "toggle_bookmark",
  "list_vanilla_versions",
  "list_vanilla_themes",
  "install_vanilla",
  "list_loaders",
  "install_loader",
  "preview_pack",
  "confirm_pack",
  "preview_uninstall",
  "apply_uninstall",
  "clone_instance",
  "export_instance",
  "import_instance",
  "migrate_instance",
  "clean_game_directory",
  "check_updates",
  "preview_updates",
  "apply_updates",
  "toggle_mod",
  "delete_mod",
  "read_launch_options",
  "save_launch_options",
  "get_community",
  "refresh_community",
  "save_recommendations",
  "get_mcug_account",
  "start_mcug_login",
  "exchange_mcug_code",
  "cancel_mcug_login",
  "logout_mcug_account",
  "report_mcug_presence",
  "update_mcug_profile",
  "upload_mcug_avatar",
  "list_mcug_friends",
  "search_mcug_users",
  "send_mcug_friend_request",
  "act_mcug_friend",
  "delete_mcug_friend",
  "submit_mcug_announcement",
  "submit_mcug_server",
  "submit_mcug_recommendation",
  "submit_mcug_quote",
] as const satisfies readonly (keyof CommandArgsMap)[];

/** Host management commands, outside the kernel method table. */
export const HOST_COMMANDS = [
  "kernel_manifest",
  "list_frontends",
  "install_frontend",
  "use_frontend",
  "remove_frontend",
  "reload_frontend",
  "read_frontend_icon",
  "list_plugins",
  "read_plugin_icon",
  "install_plugin",
  "set_plugin_enabled",
  "remove_plugin",
  "get_active_plugin_contributions",
] as const satisfies readonly (keyof CommandArgsMap)[];

export const ALL_COMMANDS: readonly CommandName[] = [...KERNEL_METHODS, ...HOST_COMMANDS];
