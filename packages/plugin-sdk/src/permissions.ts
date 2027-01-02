import {
  KernelError,
  type ArgsTuple,
  type Kernel,
  type KernelTransport,
} from "./client.js";
import type { CommandName, CommandResult } from "./commands.js";
import { METHOD_NAMES, type KernelCommand } from "./methods.js";

/** Canonical declarative permissions accepted in `plugin.json` `contributes.extension.permissions`. */
export const PLUGIN_PERMISSIONS = [
  "kernel:read",
  "kernel:write",
  "kernel:launch",
  "ui:page",
  "ui:widget",
  "ui:notify",
  "ui:navigate",
  "storage",
  "hooks",
] as const;

export type BuiltinPluginPermission = (typeof PLUGIN_PERMISSIONS)[number];
export type PluginPermission = BuiltinPluginPermission | `command:${KernelCommand}`;
export type KernelPermissionCategory = "kernel:read" | "kernel:write" | "kernel:launch";

const READ_COMMANDS = new Set<string>([
  "kernel_manifest",
  "get_overview",
  "get_settings",
  "list_accounts",
  "list_instances",
  "list_all_instances",
  "list_instance_mods",
  "analyze_instance_dependencies",
  "list_servers",
  "list_bookmarks",
  "ping_server",
  "read_avatar",
  "read_cape",
  "list_login_sources",
  "get_login_session",
  "scan_java",
  "get_java_versions",
  "detect_java_runtime",
  "test_data_source",
  "read_log",
  "get_system_info",
  "list_instance_saves",
  "list_save_backups",
  "list_tasks",
  "list_game_sessions",
  "search_content",
  "get_content_detail",
  "list_content_versions",
  "list_vanilla_versions",
  "list_vanilla_themes",
  "list_loaders",
  "preview_pack",
  "preview_uninstall",
  "check_updates",
  "preview_updates",
  "read_launch_options",
  "get_community",
  "get_mcug_account",
  "list_mcug_friends",
  "search_mcug_users",
]);

const LAUNCH_COMMANDS = new Set<string>([
  "launch_game",
  "launch_to_server",
  "stop_game",
  "start_login",
  "start_third_party_login",
  "select_login_profile",
  "cancel_login",
  "start_mcug_login",
  "exchange_mcug_code",
  "cancel_mcug_login",
]);

const WRITE_COMMANDS = new Set<string>([
  "select_instance",
  "save_server",
  "delete_server",
  "export_skin",
  "add_login_source",
  "update_login_source",
  "remove_login_source",
  "add_offline_account",
  "select_account",
  "forget_account",
  "set_offline_skin",
  "upload_microsoft_skin",
  "reset_microsoft_skin",
  "save_settings",
  "remove_game_root",
  "set_java_version",
  "install_java_runtime",
  "save_custom_sources",
  "use_data_sources",
  "reset_window",
  "open_folder",
  "verify_key",
  "pick_file",
  "pick_folder",
  "pick_save",
  "backup_saves",
  "restore_save",
  "task_action",
  "queue_content_version",
  "toggle_bookmark",
  "install_vanilla",
  "install_loader",
  "confirm_pack",
  "apply_uninstall",
  "clone_instance",
  "export_instance",
  "import_instance",
  "migrate_instance",
  "clean_game_directory",
  "apply_updates",
  "toggle_mod",
  "delete_mod",
  "save_launch_options",
  "refresh_community",
  "save_recommendations",
  "logout_mcug_account",
  "report_mcug_presence",
  "update_mcug_profile",
  "upload_mcug_avatar",
  "send_mcug_friend_request",
  "act_mcug_friend",
  "delete_mcug_friend",
  "submit_mcug_announcement",
  "submit_mcug_server",
  "submit_mcug_recommendation",
  "submit_mcug_quote",
]);

/**
 * Returns the category permission required to call `command` from a plugin extension,
 * or `null` if the command is host-privileged and never exposed to extensions.
 */
export function requiredPermissionForCommand(
  command: string,
): KernelPermissionCategory | null {
  if (READ_COMMANDS.has(command)) return "kernel:read";
  if (LAUNCH_COMMANDS.has(command)) return "kernel:launch";
  if (WRITE_COMMANDS.has(command)) return "kernel:write";
  return null;
}

/** Checks whether a plugin extension holding `permissions` is allowed to invoke `command`. */
export function isCommandPermitted(
  command: string,
  permissions: readonly string[],
): boolean {
  const required = requiredPermissionForCommand(command);
  if (required === null) return false;
  if (permissions.includes(required)) return true;
  return command !== "kernel_manifest" && permissions.includes(`command:${command}`);
}

function deniedError(command: string, required: KernelPermissionCategory | null): KernelError {
  const detail = required
    ? `插件缺少调用 "${command}" 所需的权限（请在 plugin.json 声明 "${required}" 或 "command:${command}"）。`
    : `宿主特权命令 "${command}" 不允许由插件扩展直接调用。`;
  return new KernelError(detail, {
    code: "AUTH_REQUIRED",
    command,
    retryable: false,
  });
}

/**
 * Wraps a `Kernel` instance with declarative permission checks for a plugin extension.
 * Host-privileged commands are always blocked; `transport` is also wrapped so callers
 * cannot bypass the guard via `kernel.transport.invoke(...)`.
 */
export function createScopedKernel(
  kernel: Kernel,
  permissions: readonly string[],
): Kernel {
  const granted = Object.freeze([...new Set(permissions.map((p) => p.trim()).filter(Boolean))]);

  const assertAllowed = (command: string): void => {
    if (!isCommandPermitted(command, granted)) {
      throw deniedError(command, requiredPermissionForCommand(command));
    }
  };

  const scopedTransport: KernelTransport | null = kernel.transport
    ? {
        invoke: async <T>(command: string, args?: Record<string, unknown>): Promise<T> => {
          assertAllowed(command);
          return kernel.transport!.invoke<T>(command, args);
        },
      }
    : null;

  const call = async <C extends CommandName>(
    command: C,
    ...args: ArgsTuple<C>
  ): Promise<CommandResult<C>> => {
    assertAllowed(command);
    return kernel.call(command, ...args);
  };

  const untypedCall = call as (
    command: CommandName,
    ...args: unknown[]
  ) => Promise<unknown>;
  const bound: Record<string, (...args: unknown[]) => Promise<unknown>> = {};
  for (const [command, name] of Object.entries(METHOD_NAMES)) {
    bound[name] = (...args: unknown[]) => untypedCall(command as CommandName, ...args);
  }

  return Object.freeze({
    available: kernel.available,
    transport: scopedTransport,
    call,
    manifest: () => call("kernel_manifest"),
    runtime: () => kernel.runtime(),
    ...bound,
  }) as Kernel;
}
