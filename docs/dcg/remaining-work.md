# 后端开发进度与剩余工作

核对日期为 2026-12-21，主线基准为 `main` 的 `a3a6aac`。下文单列 [PR #8](https://github.com/Lithic-Epoch-MCUG/MCUGLauncher/pull/8) 的改动，便于区分主线和待合并功能。

## 主线已实现的接口

[内核方法表](../../src-tauri/src/commands/kernel.rs) 中的 `UNSUPPORTED` 清单为空。12 月 6 日列出的 12 个命令均已有实现。具体账号类型、文件格式和实例条件仍会影响调用结果。

| 功能 | 接口 | 支持范围 |
| --- | --- | --- |
| [账号登录](../../src-tauri/src/commands/accounts.rs) | `start_login`、`get_login_session`、`select_login_profile`、`cancel_login` | 支持微软设备码登录、会话查询、角色确认和取消。第三方登录使用独立入口 `start_third_party_login`。 |
| [存档管理](../../src-tauri/src/commands/saves.rs) | `backup_saves`、`restore_save` | 可创建备份、列出备份并按备份 ID 和世界名称恢复存档。 |
| [实例维护](../../src-tauri/src/commands/instances.rs) | `apply_uninstall`、`clone_instance`、`export_instance` | 支持执行卸载计划、克隆实例和导出 ZIP。导出默认不包含存档和服务器列表。 |
| [内容更新](../../src-tauri/src/commands/instances/updates.rs) | `check_updates`、`preview_updates`、`apply_updates` | [PR #7](https://github.com/Lithic-Epoch-MCUG/MCUGLauncher/pull/7) 已合入。支持受管资源和 Modrinth 可识别的手动模组，可预览、批量应用及失败回滚。手动文件不使用文件名猜测来源，暂不支持 CurseForge 指纹反查。 |

## 主线其他进展

- [本地状态](../../src-tauri/src/state.rs)已持久化账号、服务器列表、内容收藏和本地推荐。[下载恢复](../../src-tauri/src/commands/download_recovery.rs)可恢复有任务记录的下载，不保证所有后台任务都能续跑。
- [游戏启动](../../src-tauri/src/commands/launch.rs)支持离线、微软和外置账号。启动准备可选择合适的 Java、自动安装缺失运行环境，并校验和补全游戏文件。
- 支持 Fabric、Quilt、Forge 和 NeoForge。内容下载支持安装到实例或保存到本地目录，具体取决于资源类别。整合包使用 `preview_pack` 和 `confirm_pack` 预览及确认安装。
- 服务器探测、直连、离线皮肤、数据源测试、窗口重置、打开目录和密钥验证的接入记录见[服务器探测与系统命令报告](2026-12-06-server-ping-and-system-commands.md)。

## PR #8 的改动

- 安装模组到实例时，递归查询平台声明的必需依赖，检查版本冲突，复用已安装文件。安装中断时通过事务日志恢复。
- 启动前检查本地模组依赖并记录问题。此步骤不会联网安装模组。
- Quilt 在 Modrinth 缺少原生候选时可查询适用的 Fabric 依赖，更新检查也会核对已安装版本。

## 剩余工作和验证缺口

| 项目 | 下一步 |
| --- | --- |
| Quilt 条件依赖 | 安装和启动前的本地检查已按启用的模组及版本判断 `unless`。内置组件和无法判定的版本条件仍交给加载器处理，待用真实整合包验证。 |
| CurseForge 和大型整合包 | 使用有效 API 密钥验证真实下载、版本查询与依赖补全，补测大型依赖图的耗时和冲突提示。 |
| 游戏直连 | 补测非法端口、真实服务器探测以及新旧版本的直连启动参数。 |
| 跨平台与桌面操作 | 在 Linux 和 macOS 验证安装中断恢复、文件重命名、模组启停及游戏启动。核对打开目录时的实例隔离路径。 |

## 发布版本与维护

启动器发布版本以 [Tauri 配置](../../src-tauri/tauri.conf.json) 的 `version` 为准。调整版本时同步根目录 `package.json`、`src-tauri/Cargo.toml` 及两份锁文件，并核对 `src/config.ts` 的显示版本。插件和 SDK 独立管理版本。运行 `cargo test --locked launcher_versions_match_tauri_config` 可检查 npm、Cargo 和 Tauri 的版本是否一致。

后续更新本清单时，请核对主线提交、内核能力表和命令实现。历史记录见[后端任务进度](backend-progress.md)，接口约定见[后端契约](../BACKEND_CONTRACT.md)和[Kernel API v1](../KERNEL_API_V1.md)。
