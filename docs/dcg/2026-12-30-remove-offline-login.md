# 移除离线登录

## 已实现

- 官方账号页和演示后端提供微软登录与外置登录。移除离线账号的创建入口、来源筛选和本地皮肤管理。
- 开始游戏时通过所选微软或外置账号准备凭据。新配置从空账号列表开始。
- 启动时过滤旧版离线账号并清除失效的当前账号选择。历史账号记录和本地皮肤文件留在磁盘。
- 内核 v1 保留 `add_offline_account` 和 `set_offline_skin` 的签名以兼容旧前端。能力清单将两项标记为不可用，调用返回 `UNSUPPORTED`。

## 相关入口

- `src/pages/AccountPage.tsx` 和 `src/pages/account/AccountWorkbench.tsx` 提供可用账号入口。
- `src-tauri/src/state.rs`、`src-tauri/src/core/microsoft/store.rs` 和 `src-tauri/src/commands/launch.rs` 处理旧配置与启动账号。
- `src-tauri/src/commands/accounts.rs` 和 `src-tauri/src/commands/kernel.rs` 声明旧命令的可用状态。

## 本地验证

- 前端生产构建、DTO 校验、SDK 契约检查、前端边界审计和构建工具测试均通过。
- Rust 格式检查和严格 Clippy 检查通过。Rust 全量测试通过 367 项，21 项按测试配置跳过。

## 待实机验证

- 使用旧版配置启动桌面程序，再选择微软或外置账号启动游戏。
