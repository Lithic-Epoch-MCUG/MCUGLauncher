// Data-driven catalog of every kernel method (mcugl.kernel/v1) plus the four
// host-side frontend commands. The reference UI renders one card per entry, so
// this file doubles as the checklist a third-party frontend has to cover.

export type SharedKey =
  | "instanceId"
  | "accountId"
  | "serverId"
  | "taskId"
  | "sessionId"
  | "planId"
  | "revision";

export type FieldKind = "text" | "number" | "boolean" | "json";

export interface ActionField {
  /** Argument name sent to the kernel. */
  key: string;
  label: string;
  kind?: FieldKind;
  /** Reuses the value of the shared input bar instead of a local input. */
  bind?: SharedKey;
  placeholder?: string;
  hint?: string;
}

export type GroupId =
  | "status"
  | "instances"
  | "accounts"
  | "launch"
  | "content"
  | "tasks"
  | "settings"
  | "frontends";

export interface Action {
  id: string;
  command: string;
  group: GroupId;
  title: string;
  note?: string;
  /** Host management command: not part of the 78 kernel methods. */
  host?: boolean;
  fields: ActionField[];
}

export const GROUPS: { id: GroupId; label: string; hint: string }[] = [
  { id: "status", label: "概览", hint: "快照、设置、系统信息与通用能力" },
  { id: "instances", label: "实例", hint: "实例、整合包与启动参数" },
  { id: "accounts", label: "账号", hint: "账号目录与登录会话" },
  { id: "launch", label: "启动", hint: "启动游戏、服务器与进程" },
  { id: "content", label: "内容", hint: "搜索、安装、更新与社区" },
  { id: "tasks", label: "任务", hint: "任务队列与存档备份" },
  { id: "settings", label: "设置", hint: "写入配置、数据源与游戏目录" },
  {
    id: "frontends",
    label: "前端",
    hint: "宿主管理接口，不属于 78 个内核方法",
  },
];

const text = (
  key: string,
  label: string,
  placeholder?: string,
  hint?: string,
): ActionField => ({ key, label, placeholder, hint });

const num = (key: string, label: string, placeholder?: string): ActionField => ({
  key,
  label,
  kind: "number",
  placeholder,
});

const json = (key: string, label: string, placeholder?: string): ActionField => ({
  key,
  label,
  kind: "json",
  placeholder,
});

const flag = (key: string, label: string, hint?: string): ActionField => ({
  key,
  label,
  kind: "boolean",
  hint,
});

const bind = (
  bindKey: SharedKey,
  key: string,
  label: string,
  kind: FieldKind = "text",
): ActionField => ({ key, label, kind, bind: bindKey });

const instanceId = (): ActionField =>
  bind("instanceId", "instance_id", "instance_id");
const accountId = (): ActionField => bind("accountId", "account_id", "account_id");
const serverId = (): ActionField => bind("serverId", "id", "id");
const taskId = (): ActionField => bind("taskId", "id", "id");
const sessionId = (): ActionField => bind("sessionId", "session_id", "session_id");
const planId = (): ActionField => bind("planId", "plan_id", "plan_id");
const revision = (): ActionField =>
  bind("revision", "expected_revision", "expected_revision", "number");

export const ACTIONS: Action[] = [
  // ---- status -------------------------------------------------------------
  {
    id: "get_overview",
    command: "get_overview",
    group: "status",
    title: "读取概览",
    fields: [],
  },
  {
    id: "get_settings",
    command: "get_settings",
    group: "status",
    title: "读取设置",
    note: "快照的 revision 就是写入类命令需要的 expected_revision。",
    fields: [],
  },
  {
    id: "read_avatar",
    command: "read_avatar",
    group: "status",
    title: "读取头像",
    fields: [],
  },
  {
    id: "get_system_info",
    command: "get_system_info",
    group: "status",
    title: "读取系统信息",
    note: "数据目录、Java 与平台信息也会出现在这里。",
    fields: [],
  },
  {
    id: "read_log",
    command: "read_log",
    group: "status",
    title: "读取运行日志",
    fields: [],
  },
  {
    id: "verify_key",
    command: "verify_key",
    group: "status",
    title: "校验许可密钥",
    fields: [text("role", "role", "admin"), text("key", "key", "XXXX-XXXX")],
  },
  {
    id: "reset_window",
    command: "reset_window",
    group: "status",
    title: "重置窗口",
    fields: [],
  },
  {
    id: "open_folder",
    command: "open_folder",
    group: "status",
    title: "打开目录",
    fields: [text("kind", "kind", "game / instance / log")],
  },
  {
    id: "pick_file",
    command: "pick_file",
    group: "status",
    title: "选择文件",
    note: "返回绝对路径或 null；路径会出现在结果面板里。",
    fields: [text("title", "title", "选择一个文件"), text("default_directory", "default_directory")],
  },
  {
    id: "pick_folder",
    command: "pick_folder",
    group: "status",
    title: "选择目录",
    fields: [text("title", "title", "选择一个目录"), text("default_directory", "default_directory")],
  },
  {
    id: "pick_save",
    command: "pick_save",
    group: "status",
    title: "选择保存路径",
    fields: [text("title", "title", "保存文件"), text("default_path", "default_path", "skin.png")],
  },

  // ---- instances ----------------------------------------------------------
  {
    id: "list_instances",
    command: "list_instances",
    group: "instances",
    title: "列出实例",
    fields: [],
  },
  {
    id: "list_all_instances",
    command: "list_all_instances",
    group: "instances",
    title: "列出全部实例（含扫描）",
    fields: [],
  },
  {
    id: "list_instance_mods",
    command: "list_instance_mods",
    group: "instances",
    title: "列出实例模组",
    fields: [instanceId()],
  },
  {
    id: "analyze_instance_dependencies",
    command: "analyze_instance_dependencies",
    group: "instances",
    title: "检查实例模组依赖",
    fields: [instanceId()],
  },
  {
    id: "select_instance",
    command: "select_instance",
    group: "instances",
    title: "选择当前实例",
    fields: [instanceId()],
  },
  {
    id: "scan_java",
    command: "scan_java",
    group: "instances",
    title: "扫描 Java",
    fields: [],
  },
  {
    id: "get_java_versions",
    command: "get_java_versions",
    group: "instances",
    title: "读取按版本配置的 Java 路径",
    fields: [],
  },
  {
    id: "set_java_version",
    command: "set_java_version",
    group: "instances",
    title: "设置指定主版本的 Java 路径",
    fields: [text("major", "major", "21"), text("path", "path")],
  },
  {
    id: "detect_java_runtime",
    command: "detect_java_runtime",
    group: "instances",
    title: "校验指定路径的 Java 运行时",
    fields: [text("path", "path")],
  },
  {
    id: "install_java_runtime",
    command: "install_java_runtime",
    group: "instances",
    title: "安装指定主版本的官方 Java 运行时",
    fields: [text("major", "major", "21")],
  },
  {
    id: "read_launch_options",
    command: "read_launch_options",
    group: "instances",
    title: "读取启动参数",
    fields: [instanceId(), text("request_id", "request_id")],
  },
  {
    id: "save_launch_options",
    command: "save_launch_options",
    group: "instances",
    title: "保存启动参数",
    note: "settings 是 LaunchSettings 的 JSON；token 来自 read_launch_options。",
    fields: [
      text("token", "token"),
      instanceId(),
      text("display_name", "display_name"),
      json("settings", "settings", '{"memoryMb": 4096}'),
      flag("inherit", "inherit"),
    ],
  },
  {
    id: "clone_instance",
    command: "clone_instance",
    group: "instances",
    title: "克隆实例",
    fields: [instanceId(), text("display_name", "display_name"), flag("saves", "saves"), flag("servers", "servers")],
  },
  {
    id: "export_instance",
    command: "export_instance",
    group: "instances",
    title: "导出实例",
    fields: [instanceId(), text("path", "path", "D:\\exports\\my-instance.zip"), flag("servers", "servers"), flag("saves", "saves")],
  },
  {
    id: "import_instance",
    command: "import_instance",
    group: "instances",
    title: "导入实例",
    fields: [text("path", "path", "D:\\exports\\my-instance.zip"), text("displayName", "displayName", "Imported")],
  },
  {
    id: "clean_game_directory",
    command: "clean_game_directory",
    group: "instances",
    title: "检查游戏目录清理项",
    fields: [instanceId(), flag("apply", "apply"), flag("includeLibraries", "includeLibraries")],
  },
  {
    id: "migrate_instance",
    command: "migrate_instance",
    group: "instances",
    title: "迁移实例",
    fields: [instanceId(), text("targetRoot", "targetRoot", "D:\\Games"), text("displayName", "displayName", "Migrated"), flag("saves", "saves"), flag("servers", "servers")],
  },
  {
    id: "preview_uninstall",
    command: "preview_uninstall",
    group: "instances",
    title: "预览卸载",
    fields: [instanceId()],
  },
  {
    id: "apply_uninstall",
    command: "apply_uninstall",
    group: "instances",
    title: "执行卸载",
    fields: [planId()],
  },

  // ---- accounts -----------------------------------------------------------
  {
    id: "list_accounts",
    command: "list_accounts",
    group: "accounts",
    title: "列出账号",
    fields: [],
  },
  {
    id: "add_offline_account",
    command: "add_offline_account",
    group: "accounts",
    title: "新建离线账号",
    fields: [text("player", "player", "Player")],
  },
  {
    id: "read_cape",
    command: "read_cape",
    group: "accounts",
    title: "读取披风",
    fields: [accountId(), flag("refresh", "refresh")],
  },
  {
    id: "export_skin",
    command: "export_skin",
    group: "accounts",
    title: "导出皮肤 PNG",
    fields: [text("path", "path", "D:\\skins\\export.png"), text("data_url", "data_url", "data:image/png;base64,...")],
  },
  {
    id: "select_account",
    command: "select_account",
    group: "accounts",
    title: "选择当前账号",
    fields: [accountId()],
  },
  {
    id: "forget_account",
    command: "forget_account",
    group: "accounts",
    title: "移除账号",
    fields: [accountId()],
  },
  {
    id: "upload_microsoft_skin",
    command: "upload_microsoft_skin",
    group: "accounts",
    title: "上传微软账号皮肤",
    fields: [accountId(), text("data_url", "PNG data URL", "data:image/png;base64,..."), text("variant", "classic / slim", "classic")],
  },
  {
    id: "reset_microsoft_skin",
    command: "reset_microsoft_skin",
    group: "accounts",
    title: "恢复微软账号默认皮肤",
    fields: [accountId()],
  },
  {
    id: "set_offline_skin",
    command: "set_offline_skin",
    group: "accounts",
    title: "设置离线皮肤",
    note: "先用 pick_file 选一个皮肤文件，再把路径粘到这里。",
    fields: [text("path", "path", "D:\\skins\\steve.png")],
  },
  {
    id: "start_login",
    command: "start_login",
    group: "accounts",
    title: "开始登录",
    fields: [text("provider", "provider", "microsoft"), text("account", "account（可选）"), text("password", "password（可选）")],
  },
  {
    id: "start_third_party_login",
    command: "start_third_party_login",
    group: "accounts",
    title: "开始第三方登录",
    note: "支持 Yggdrasil / OAuth 第三方认证源。",
    fields: [
      json(
        "source",
        "source",
        '{"name":"LittleSkin","apiUrl":"https://littleskin.cn/api/yggdrasil","authType":"yggdrasil"}',
      ),
      text("account", "account（可选）"),
      text("password", "password（可选）"),
    ],
  },
  {
    id: "list_login_sources",
    command: "list_login_sources",
    group: "accounts",
    title: "列出第三方登录来源",
    fields: [],
  },
  {
    id: "add_login_source",
    command: "add_login_source",
    group: "accounts",
    title: "新增第三方登录来源",
    fields: [
      text("name", "name", "LittleSkin"),
      text("apiUrl", "apiUrl", "https://littleskin.cn/api/yggdrasil"),
      text("authType", "authType", "yggdrasil"),
      json("preset", "preset（可选）", '{"clientId":""}'),
    ],
  },
  {
    id: "update_login_source",
    command: "update_login_source",
    group: "accounts",
    title: "更新第三方登录来源",
    fields: [
      text("id", "id"),
      text("name", "name（可选）"),
      text("apiUrl", "apiUrl（可选）"),
      json("preset", "preset（可选）", '{"clientId":""}'),
    ],
  },
  {
    id: "remove_login_source",
    command: "remove_login_source",
    group: "accounts",
    title: "删除第三方登录来源",
    fields: [text("id", "id")],
  },
  {
    id: "get_login_session",
    command: "get_login_session",
    group: "accounts",
    title: "查询登录会话",
    fields: [text("auth_session_id", "auth_session_id")],
  },
  {
    id: "select_login_profile",
    command: "select_login_profile",
    group: "accounts",
    title: "选择登录档案",
    fields: [text("auth_session_id", "auth_session_id"), text("profile_id", "profile_id")],
  },
  {
    id: "cancel_login",
    command: "cancel_login",
    group: "accounts",
    title: "取消登录",
    fields: [text("auth_session_id", "auth_session_id")],
  },

  // ---- launch -------------------------------------------------------------
  {
    id: "launch_game",
    command: "launch_game",
    group: "launch",
    title: "启动游戏",
    note: "实例与账号要分别填在顶部共享栏。演示后端会返回 UNSUPPORTED。",
    fields: [instanceId(), accountId()],
  },
  {
    id: "launch_to_server",
    command: "launch_to_server",
    group: "launch",
    title: "启动到服务器",
    fields: [instanceId(), accountId(), text("server_address", "server_address", "mc.example.com:25565")],
  },
  {
    id: "list_servers",
    command: "list_servers",
    group: "launch",
    title: "列出服务器",
    fields: [],
  },
  {
    id: "save_server",
    command: "save_server",
    group: "launch",
    title: "保存服务器",
    fields: [
      text("name", "name", "朋友服"),
      text("address", "address", "mc.example.com:25565"),
      text("id", "id（可选，编辑时填）"),
      instanceId(),
    ],
  },
  {
    id: "delete_server",
    command: "delete_server",
    group: "launch",
    title: "删除服务器",
    fields: [serverId()],
  },
  {
    id: "ping_server",
    command: "ping_server",
    group: "launch",
    title: "Ping 服务器",
    fields: [text("address", "address", "mc.example.com:25565")],
  },
  {
    id: "list_game_sessions",
    command: "list_game_sessions",
    group: "launch",
    title: "列出游戏进程",
    fields: [],
  },
  {
    id: "stop_game",
    command: "stop_game",
    group: "launch",
    title: "结束游戏进程",
    fields: [sessionId()],
  },

  // ---- content ------------------------------------------------------------
  {
    id: "search_content",
    command: "search_content",
    group: "content",
    title: "搜索内容",
    fields: [text("category", "category", "mod / plugin / shader"), text("query", "query"), text("game", "game"), text("loader", "loader")],
  },
  {
    id: "get_content_detail",
    command: "get_content_detail",
    group: "content",
    title: "读取项目详情",
    fields: [text("id", "id", "project-id")],
  },
  {
    id: "list_content_versions",
    command: "list_content_versions",
    group: "content",
    title: "列出可用版本",
    fields: [
      text("id", "id（项目 ID 或搜索 token）"),
      text("request_id", "request_id"),
      text("game", "game"),
      text("loader", "loader"),
      text("category", "category"),
      instanceId(),
    ],
  },
  {
    id: "queue_content_version",
    command: "queue_content_version",
    group: "content",
    title: "加入安装队列",
    fields: [
      text("token", "token"),
      text("version_id", "version_id"),
      text("mode", "mode"),
      text("path", "path"),
      instanceId(),
      text("world", "world（数据包目标存档）"),
      text("instance_name", "instance_name（整合包目标目录名）"),
    ],
  },
  {
    id: "toggle_bookmark",
    command: "toggle_bookmark",
    group: "content",
    title: "切换收藏",
    fields: [text("id", "id", "project-id"), text("name", "name"), text("description", "description"), text("kind", "kind", "mod"), text("author", "author")],
  },
  {
    id: "list_bookmarks",
    command: "list_bookmarks",
    group: "content",
    title: "列出收藏",
    fields: [],
  },
  {
    id: "list_vanilla_versions",
    command: "list_vanilla_versions",
    group: "content",
    title: "列出原版版本",
    fields: [],
  },
  {
    id: "list_vanilla_themes",
    command: "list_vanilla_themes",
    group: "content",
    title: "列出原版版本主题",
    fields: [flag("force_refresh", "force_refresh")],
  },
  {
    id: "install_vanilla",
    command: "install_vanilla",
    group: "content",
    title: "安装原版",
    fields: [text("minecraft_version", "minecraft_version", "1.21.1")],
  },
  {
    id: "list_loaders",
    command: "list_loaders",
    group: "content",
    title: "列出加载器版本",
    fields: [text("minecraft_version", "minecraft_version", "1.21.1"), text("loader", "loader", "fabric")],
  },
  {
    id: "install_loader",
    command: "install_loader",
    group: "content",
    title: "安装加载器",
    fields: [text("minecraft_version", "minecraft_version", "1.21.1"), text("loader", "loader", "fabric"), text("loader_version", "loader_version", "0.16.0")],
  },
  {
    id: "preview_pack",
    command: "preview_pack",
    group: "content",
    title: "预览整合包",
    note: "先用 pick_file 选中整合包文件，再把路径粘过来。",
    fields: [text("path", "path", "D:\\packs\\modpack.zip"), text("sourceInstanceId", "sourceInstanceId", "可选，升级来源实例")],
  },
  {
    id: "confirm_pack",
    command: "confirm_pack",
    group: "content",
    title: "确认安装整合包",
    fields: [
      planId(),
      text("name", "name"),
      text("directory", "directory"),
      json("optional_files", "optional_files", '["mods/optional.jar"]'),
    ],
  },
  {
    id: "check_updates",
    command: "check_updates",
    group: "content",
    title: "检查更新",
    fields: [instanceId()],
  },
  {
    id: "preview_updates",
    command: "preview_updates",
    group: "content",
    title: "预览更新",
    fields: [text("check_id", "check_id"), json("projects", "projects", '["project-id"]')],
  },
  {
    id: "apply_updates",
    command: "apply_updates",
    group: "content",
    title: "应用更新",
    fields: [planId()],
  },
  {
    id: "toggle_mod",
    command: "toggle_mod",
    group: "content",
    title: "启用 / 停用模组",
    fields: [instanceId(), text("mod_id", "mod_id", "sodium"), flag("enabled", "enabled")],
  },
  {
    id: "delete_mod",
    command: "delete_mod",
    group: "content",
    title: "删除模组",
    fields: [instanceId(), text("mod_id", "mod_id", "sodium")],
  },
  {
    id: "get_community",
    command: "get_community",
    group: "content",
    title: "读取社区内容",
    fields: [],
  },
  {
    id: "refresh_community",
    command: "refresh_community",
    group: "content",
    title: "刷新社区内容",
    fields: [],
  },
  {
    id: "save_recommendations",
    command: "save_recommendations",
    group: "content",
    title: "保存推荐",
    fields: [json("items", "items", '[{"id": "sodium", "title": "Sodium"}]')],
  },

  // ---- tasks --------------------------------------------------------------
  {
    id: "list_tasks",
    command: "list_tasks",
    group: "tasks",
    title: "列出任务",
    fields: [],
  },
  {
    id: "task_action",
    command: "task_action",
    group: "tasks",
    title: "操作任务",
    fields: [taskId(), text("action", "action", "cancel / pause / resume")],
  },
  {
    id: "list_instance_saves",
    command: "list_instance_saves",
    group: "tasks",
    title: "预览实例存档",
    fields: [instanceId()],
  },
  {
    id: "list_save_backups",
    command: "list_save_backups",
    group: "tasks",
    title: "列出存档备份",
    fields: [],
  },
  {
    id: "backup_saves",
    command: "backup_saves",
    group: "tasks",
    title: "备份存档",
    fields: [],
  },
  {
    id: "restore_save",
    command: "restore_save",
    group: "tasks",
    title: "恢复存档",
    fields: [text("id", "id"), text("world", "world")],
  },

  // ---- settings -----------------------------------------------------------
  {
    id: "save_settings",
    command: "save_settings",
    group: "settings",
    title: "保存设置",
    note: "patch 是 AppSettingsPatch 的 JSON；revision 用顶部共享栏。",
    fields: [json("patch", "patch", '{"ram": 4096}'), revision()],
  },
  {
    id: "remove_game_root",
    command: "remove_game_root",
    group: "settings",
    title: "移除游戏目录",
    fields: [text("root", "root", "C:\\Users\\me\\AppData\\Roaming\\.minecraft"), revision()],
  },
  {
    id: "save_custom_sources",
    command: "save_custom_sources",
    group: "settings",
    title: "保存自定义数据源",
    fields: [json("sources", "sources", '{"mirrors": []}'), flag("activate", "activate"), revision()],
  },
  {
    id: "use_data_sources",
    command: "use_data_sources",
    group: "settings",
    title: "切换数据源",
    fields: [text("mode", "mode", "default / custom"), revision()],
  },
  {
    id: "test_data_source",
    command: "test_data_source",
    group: "settings",
    title: "测试数据源",
    fields: [text("name", "name", "mirror"), text("url", "url", "https://example.com/api")],
  },
  {
    id: "get_mcug_account",
    command: "get_mcug_account",
    group: "accounts",
    title: "读取 MCUG 社团账号",
    fields: [flag("refresh", "refresh（可选）")],
  },
  {
    id: "start_mcug_login",
    command: "start_mcug_login",
    group: "accounts",
    title: "浏览器一键登录 MCUG 账号",
    fields: [],
  },
  {
    id: "exchange_mcug_code",
    command: "exchange_mcug_code",
    group: "accounts",
    title: "手动授权码登录 MCUG 账号",
    fields: [text("code", "code", "mcugc_xxx")],
  },
  {
    id: "cancel_mcug_login",
    command: "cancel_mcug_login",
    group: "accounts",
    title: "取消 MCUG 登录",
    fields: [],
  },
  {
    id: "logout_mcug_account",
    command: "logout_mcug_account",
    group: "accounts",
    title: "退出 MCUG 账号",
    fields: [],
  },
  {
    id: "report_mcug_presence",
    command: "report_mcug_presence",
    group: "accounts",
    title: "上报 MCUG 在线游玩状态",
    fields: [
      text("status", "status", "ONLINE / PLAYING / OFFLINE"),
      text("serverName", "serverName（可选）"),
      text("gameVersion", "gameVersion（可选）"),
    ],
  },
  {
    id: "update_mcug_profile",
    command: "update_mcug_profile",
    group: "accounts",
    title: "修改 MCUG 个人资料",
    fields: [
      text("nickname", "nickname（可选）"),
      text("bio", "bio（可选）"),
      text("qqNumber", "qqNumber（可选）"),
      text("mcUsername", "mcUsername（可选）"),
    ],
  },
  {
    id: "upload_mcug_avatar",
    command: "upload_mcug_avatar",
    group: "accounts",
    title: "更换 MCUG 头像",
    fields: [text("dataUrl", "dataUrl", "data:image/webp;base64,...")],
  },
  {
    id: "list_mcug_friends",
    command: "list_mcug_friends",
    group: "accounts",
    title: "获取 MCUG 好友列表与申请",
    fields: [],
  },
  {
    id: "search_mcug_users",
    command: "search_mcug_users",
    group: "accounts",
    title: "搜索 MCUG 社团玩家",
    fields: [text("query", "query", "关键词")],
  },
  {
    id: "send_mcug_friend_request",
    command: "send_mcug_friend_request",
    group: "accounts",
    title: "发起 MCUG 好友申请",
    fields: [text("targetUserId", "targetUserId")],
  },
  {
    id: "act_mcug_friend",
    command: "act_mcug_friend",
    group: "accounts",
    title: "处理好友申请或拉黑",
    fields: [
      text("friendshipId", "friendshipId"),
      text("action", "action", "accept / reject / block / unblock"),
    ],
  },
  {
    id: "delete_mcug_friend",
    command: "delete_mcug_friend",
    group: "accounts",
    title: "删除 MCUG 好友或撤回申请",
    fields: [text("friendshipId", "friendshipId")],
  },
  {
    id: "submit_mcug_announcement",
    command: "submit_mcug_announcement",
    group: "content",
    title: "投稿 MCUG 社区公告",
    fields: [json("request", "request（JSON）", '{"title":"测试公告","content":"正文"}')],
  },
  {
    id: "submit_mcug_server",
    command: "submit_mcug_server",
    group: "content",
    title: "投稿 MCUG 社团服务器",
    fields: [json("request", "request（JSON）", '{"name":"示例服","version":"1.21.4","summary":"玩法简介"}')],
  },
  {
    id: "submit_mcug_recommendation",
    command: "submit_mcug_recommendation",
    group: "content",
    title: "投稿 MCUG 群友推荐",
    fields: [json("request", "request（JSON）", '{"type":"server","name":"示例服"}')],
  },
  {
    id: "submit_mcug_quote",
    command: "submit_mcug_quote",
    group: "content",
    title: "投稿 MCUG 群友语录",
    fields: [json("request", "request（JSON）", '{"type":"text","text":"语录内容"}')],
  },

  // ---- frontends (host management) ---------------------------------------
  {
    id: "list_frontends",
    command: "list_frontends",
    group: "frontends",
    title: "列出已安装前端",
    host: true,
    fields: [],
  },
  {
    id: "install_frontend",
    command: "install_frontend",
    group: "frontends",
    title: "安装前端包",
    host: true,
    fields: [text("path", "path", "D:\\frontends\\my-frontend.mcuglf")],
  },
  {
    id: "use_frontend",
    command: "use_frontend",
    group: "frontends",
    title: "切换前端",
    host: true,
    note: "传 null 可切回官方前端（此表单留空即 null）。切换后需要重启启动器。",
    fields: [text("identifier", "identifier", "com.example.frontend"), revision()],
  },
  {
    id: "remove_frontend",
    command: "remove_frontend",
    group: "frontends",
    title: "卸载前端",
    host: true,
    fields: [text("identifier", "identifier", "com.example.frontend"), text("version", "version（可选）"), revision()],
  },
];
