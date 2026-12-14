# MCUGLauncher

MCUGLauncher 是基于 Tauri、Rust、React 与 TypeScript 的前后端解耦 Minecraft 启动器，支持通过 `.mcuglf` 前端包自定义或热切换界面。

## 架构概览

本仓库采用 **npm workspaces Monorepo** 结构：

- `src-tauri/`：原生 Rust/Tauri 启动器内核，实现 `mcugl.kernel/v1` 协议（实例管理、游戏启动、微软与第三方 Yggdrasil/OAuth 登录、模组/整合包下载、存档备份、WebGPU 液态玻璃运行时、第三方前端包宿主管理等）。
- `src/`：官方桌面前端（React + TypeScript + Chakra UI），所有业务调用均通过 `@mcugl/frontpack-sdk` 转发，同时保留 `dev:demo` 内存演示模式用于离线调试 UI。
- `packages/frontpack-sdk/`：`@mcugl/frontpack-sdk`，面向官方与第三方前端的强类型内核 SDK（DTO 由 `schemas/*.schema.json` 统一生成）。
- `packages/frontpack-buildtool/`：`@mcugl/frontpack-buildtool`，用于脚手架创建、调试与打包 `.mcuglf` 第三方前端包。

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
npm run build             # 构建 packages/frontpack-sdk + tsc 类型检查 + vite 生产构建
npm run dto:generate      # 从 schemas/*.schema.json 重新生成 packages/frontpack-sdk/src/generated.ts
npm run dto:check         # 校验生成 DTO 与 schema 一致
npm run sdk:check         # 校验 SDK KERNEL_METHODS 与 kernel.rs::METHODS 一致
npm run backend:sdk:check # 校验后端命令注册与参数签名和 SDK 对齐
npm run buildtool:test    # 运行 frontpack-buildtool 全部测试
npm run frontend:audit    # 审计官方前端解耦边界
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

Copyright (C) 2026 Lithic-Epoch-MCUG / MCUG Launcher contributors

本项目基于 [GNU General Public License v3.0 (GPL-3.0-only)](LICENSE) 开源。基于 `@mcugl/frontpack-sdk` 与 `mcugl.kernel/v1` 协议开发的第三方前端包（`.mcuglf`）可自由选择开源或闭源协议。
