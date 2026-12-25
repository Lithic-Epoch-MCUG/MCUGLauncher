# 后端开发进度与剩余工作

核对日期为 2026-12-25。

## 主线已实现的接口

[内核方法表](../../src-tauri/src/commands/kernel.rs) 共 **79 项**，其中 `UNSUPPORTED` 清单为空。所有命令与 `@mcugl/plugin-sdk`（`79` 项业务命令 + `13` 项宿主管理命令）均已通过 `sdk:check` 与 `backend:sdk:check` 严格对齐。

| 功能 | 接口 | 支持范围 |
| --- | --- | --- |
| [账号登录](../../src-tauri/src/commands/accounts.rs) / [外置登录](../../src-tauri/src/commands/external_login.rs) | `start_login`、`start_third_party_login`、`list_login_sources`、`add_login_source`、`update_login_source`、`remove_login_source`、`get_login_session`、`select_login_profile`、`cancel_login` | 支持微软设备码登录、Yggdrasil 密码登录与选角确认、通用 OAuth 设备码授权及来源 CRUD；凭据落盘系统凭据库。 |
| [存档与数据包](../../src-tauri/src/commands/saves.rs) / [资源下载](../../src-tauri/src/commands/mod_download.rs) | `list_instance_saves`、`list_save_backups`、`backup_saves`、`restore_save`、`queue_content_version` | 支持只读预览实例本地存档（解析 `level.dat` NBT、`icon.png` 及已装数据包），支持选择世界安装数据包到 `saves/<world>/datapacks/` 并纳入安装记录与崩溃恢复；支持世界备份与恢复。 |
| [整合包](../../src-tauri/src/commands/modrinth_pack.rs) / [资源下载](../../src-tauri/src/commands/mod_download.rs) | `preview_pack`、`confirm_pack`、`queue_content_version` | 支持本地 Modrinth `.mrpack` 预览（含 `optionalFiles` 客户端可选文件列表）与勾选安装，以及发现页在线 Modrinth 整合包一键安装为独立实例，全程支持暂存原子发布与中断恢复。 |
| [实例维护](../../src-tauri/src/commands/instances.rs) | `preview_uninstall`、`apply_uninstall`、`clone_instance`、`export_instance`、`analyze_instance_dependencies` | 支持卸载计划复核与隔离回收、克隆、导出 ZIP 及启动前离线模组依赖与冲突分析。 |
| [内容更新](../../src-tauri/src/commands/instances/updates.rs) | `check_updates`、`preview_updates`、`apply_updates` | 支持受管资源（含已装数据包）及通过 Modrinth SHA-1 识别的手动模组，支持预览、批量应用与失败回滚；暂不支持 CurseForge 指纹反查。 |
| [游戏启动与运行时](../../src-tauri/src/commands/launch.rs) / [lib.rs](../../src-tauri/src/lib.rs) | `launch_game`、`launch_to_server`、`stop_game`、`read_launch_options`、`save_launch_options`、`scan_java` | 支持原版、Fabric、Quilt、Forge、NeoForge 及离线/微软/外置账号；支持 `autoMemory` 按本机物理内存动态计算 `-Xmx`、`windowTitle` 透传与 Windows 实时改窗标题、macOS 旧版 `-XstartOnFirstThread`、启动前校验补全与自动安装 Java、以及应用退出时的任务收敛。 |
| [插件与前端宿主安全](../../src-tauri/src/plugins.rs) | `list_plugins`、`install_plugin`、`set_plugin_enabled`、`remove_plugin`、`get_active_plugin_contributions` | 支持 `.mcuglp` / `.mcuglf` 清单安全校验（公网 HTTPS 登录源、`homepage`、扩展模块后缀与规范权限表）、安装与运行期 SHA-256 完整性清单防篡改，以及 SDK `createScopedKernel` 扩展命令权限隔离。 |

## 跨平台状态

- Rust 后端与前端已覆盖 Windows / Linux / macOS（含 x86_64 与 ARM64 架构别名统一匹配、Linux/macOS 目录不覆盖重命名回退、三平台物理内存探测与 Java 目录扫描、非 Windows 默认原生 WebView 存储）。
- `.github/workflows/ci.yml` 已启用 `windows-latest`、`ubuntu-latest`、`macos-latest` 三平台后端 `fmt` / 严格 `clippy` / 全量单元测试矩阵。

## 剩余工作和验证缺口

| 项目 | 下一步 |
| --- | --- |
| 外置账号深度闭环 | 补齐启动前外置令牌自动刷新、第三方 OAuth 皮肤站角色/游戏令牌换取、外置账号皮肤/披风拉取，以及 `authlib-injector` 的镜像下载回退。 |
| 加载器与整合包扩展 | 按需补充 OptiFine、LiteLoader、1.20.1 旧版 NeoForge、1.20.1 之前旧版 Forge，以及其他整合包格式（MultiMC / Prism 等）。 |
| CurseForge 与网络配置 | 暂缓 CurseForge 独立搜索与指纹反查；后续可按需接入游戏下载自定义镜像优先级与代理设置。 |
| 插件发布签名 | 当前已有 SHA-256 完整性防篡改与权限隔离；后续可补齐 Ed25519 非对称签名与发布者校验。 |
| 实机集成验证 | 在真实 Linux / macOS 桌面环境验证系统凭据库、文件拖放、游戏进程启动与安装中断恢复；验证真实微软/外置账号进服、Quilt `unless` 条件依赖与 Windows 低完整性重启。 |

## 发布版本与维护

启动器发布版本以 [Tauri 配置](../../src-tauri/tauri.conf.json) 的 `version` 为准。调整版本时同步根目录 `package.json`、`src-tauri/Cargo.toml` 及两份锁文件，并核对 `src/config.ts` 的显示版本。插件和 SDK 独立管理版本。运行 `cargo test --locked launcher_versions_match_tauri_config` 可检查 npm、Cargo 和 Tauri 的版本是否一致。

历史里程碑记录见 [后端任务进度](backend-progress.md)，完整接口约定见 [后端契约](../BACKEND_CONTRACT.md) 和 [Kernel API v1](../KERNEL_API_V1.md)。
