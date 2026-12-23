# MCUGLauncher

MCUGLauncher 是基于 Tauri、Rust、React 与 TypeScript 的前后端解耦 Minecraft 启动器，支持多目录实例管理、双语国际化，以及通过插件与 `.mcuglf` 前端包自定义或热切换界面。

## 独立第三方声明（Disclaimer）

**MCUGLauncher 是由 Lithic-Epoch-MCUG 社区及其贡献者独立开发和维护的开源第三方启动器。它不是 Minecraft 官方产品，未获 Mojang Studios 或 Microsoft 的认可或授权背书，与二者不存在官方隶属关系。**

**NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**

Minecraft 及相关商标、游戏内容与资产归其各自权利人所有。本项目的开源许可证仅适用于项目自身代码，不授予 Minecraft 游戏或相关资产的使用、复制或再分发权利。

- 使用本项目时，请遵守 [Minecraft EULA](https://www.minecraft.net/en-us/eula) 和 [Minecraft Usage Guidelines](https://www.minecraft.net/en-us/usage-guidelines)。
- 项目主页：[岩石纪元 Minecraft 社区](https://www.mcug.cn/)；问题反馈：[GitHub Issues](https://github.com/Lithic-Epoch-MCUG/MCUGLauncher/issues)。

## 正版使用与账号认证政策（Authentication & Compliance）

本项目仅面向拥有 Minecraft: Java Edition 合法游戏授权的玩家。完整游戏体验以 Microsoft 官方登录及有效游戏所有权验证为前提；本项目不允许以离线档案、外置认证或其他方式规避游戏购买及所有权验证要求。

- 正版登录采用标准 Microsoft OAuth 设备码流程，经 Xbox Live 和 Minecraft Services 验证账号及游戏权益。
- Microsoft 账号密码仅由用户在 Microsoft 官方登录页面输入，启动器不接触、不收集用户密码；登录令牌仅保存在本机操作系统凭据库中，不会上传至任何第三方服务器。
- 前端演示模式（`dev:demo`）仅使用内存模拟数据，不启动真实 Minecraft 游戏。

> **Summary (English):** MCUGLauncher is intended strictly for legitimate owners of *Minecraft: Java Edition*. Official sign-in uses the standard Microsoft OAuth Device Code flow through Xbox Live and Minecraft Services to verify account ownership and game entitlements. User credentials are entered exclusively on official Microsoft pages and are never seen or collected by the launcher; OAuth tokens are stored locally in the operating system's secure credential store and are never transmitted to third-party servers.

## 架构概览

本仓库采用 **npm workspaces Monorepo** 结构：

- `src-tauri/`：原生 Rust/Tauri 启动器内核，实现 `mcugl.kernel/v1` 协议（多目录实例管理、游戏启动、微软与第三方 Yggdrasil/OAuth 登录、模组/整合包/资源包/光影/数据包下载、存档备份、插件与 `.mcuglf` 前端包宿主管理等）。
- `src/`：内置桌面前端（React + TypeScript），所有业务调用均通过 `@mcugl/plugin-sdk` 转发，同时保留 `dev:demo` 内存演示模式用于不连接真实后端的 UI 调试。
- `packages/plugin-sdk/`：`@mcugl/plugin-sdk`，面向内置与第三方前端及插件的强类型内核 SDK（DTO 由 `schemas/*.schema.json` 统一生成）。
- `packages/plugin-buildtool/`：`@mcugl/plugin-buildtool`，用于脚手架创建、调试与打包插件及 `.mcuglf` 第三方前端包。

## 开发

安装依赖前，请查看 [开发环境要求](docs/DEVELOPMENT_ENVIRONMENT.md)，确认 Node.js、Rust 和桌面平台依赖。

```bash
npm install
npm run tauri dev
```

仅运行前端演示模式（无需启动 Rust 后端）：

```bash
npm run dev:demo
```

## 常用校验命令

```bash
npm run build             # 构建 packages/plugin-sdk + tsc 类型检查 + vite 生产构建
npm run dto:generate      # 从 schemas/*.schema.json 重新生成 packages/plugin-sdk/src/generated.ts
npm run dto:check         # 校验生成 DTO 与 schema 一致
npm run sdk:check         # 校验 SDK KERNEL_METHODS 与 kernel.rs::METHODS 一致
npm run backend:sdk:check # 校验后端命令注册与参数签名和 SDK 对齐
npm run buildtool:test    # 运行 plugin-buildtool 全部测试
npm run frontend:audit    # 审计内置前端解耦边界
```

Rust 后端校验（在 `src-tauri/` 目录执行）：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

## 文档

- [开发与 CI 协作规范](AGENTS.md)
- [内核方法同步规范（Monorepo）](docs/kernel-method-sync.md)
- [内核接口 v1](docs/KERNEL_API_V1.md)
- [前端类型 SDK](docs/KERNEL_SDK.md)
- [前端包 `.mcuglf`](docs/FRONTEND_PACKAGE.md)
- [当前后端契约](docs/BACKEND_CONTRACT.md)
- [DTO JSON Schema](schemas/README.md)

## 开源协议

Copyright (C) 2026 Lithic-Epoch-MCUG / MCUGLauncher contributors

本项目基于 [GNU General Public License v3.0 (GPL-3.0-only)](LICENSE) 开源。基于 `@mcugl/plugin-sdk` 与 `mcugl.kernel/v1` 协议开发的第三方插件与前端包（`.mcuglf`）可自由选择开源或闭源协议。
