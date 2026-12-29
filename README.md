<div align="center">

<img src="./docs/assets/banner.svg" alt="MCUGLauncher Banner" width="760" />

<br />

**一款由岩石纪元（MCUG）社团打造的现代、开源、前后端解耦跨平台 Minecraft 启动器**

<p>
  <a href="https://github.com/Lithic-Epoch-MCUG/MCUGLauncher/releases">
    <img src="https://img.shields.io/github/v/release/Lithic-Epoch-MCUG/MCUGLauncher?include_prereleases&style=flat-square&color=001838&label=Release" alt="Release" />
  </a>
  <a href="./LICENSE">
    <img src="https://img.shields.io/github/license/Lithic-Epoch-MCUG/MCUGLauncher?style=flat-square&color=2563eb" alt="License" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%20%7C%20macOS%20%7C%20Linux-5f6e82?style=flat-square" alt="Platform" />
  <img src="https://img.shields.io/badge/Stack-Tauri%20%7C%20Rust%20%7C%20React-0f766e?style=flat-square" alt="Tech Stack" />
  <a href="https://www.mcug.cn/">
    <img src="https://img.shields.io/badge/Website-mcug.cn-1d4ed8?style=flat-square" alt="Website" />
  </a>
</p>

<p>
  <strong>简体中文</strong> · <a href="./README_EN.md">English</a>
</p>

<p>
  <a href="#-核心特性">核心特性</a> ·
  <a href="#-下载与安装">下载与安装</a> ·
  <a href="#-架构概览">架构概览</a> ·
  <a href="#-开发指南">开发指南</a> ·
  <a href="#-文档索引">文档索引</a> ·
  <a href="#-声明与合规政策">声明与合规</a> ·
  <a href="#-开源协议">开源协议</a>
</p>

</div>

---

## ✨ 核心特性

- **🖥️ 跨平台现代桌面体验**
  - 基于 **Tauri 2 + Rust + React + TypeScript** 构建，支持 **Windows**、**macOS** 与 **Linux**。
  - 原生支持浅色 / 深色 / 跟随系统主题、多套主题强调色、中英文界面与外部 `.json` 语言包导入。

- **📦 高效的多目录实例管理**
  - 支持管理多个游戏根目录与分组视图，提供实例标签页快速切换、卡片 / 列表视图、筛选与版本排序。
  - 一站式管理每个实例的模组、存档备份与恢复、独立 Java / 内存 / 启动参数，支持克隆、迁移、导入与导出，并在启动前自动检测重复模组。

- **🚀 便捷的资源与整合包下载**
  - 内置原版游戏、主流加载器（**Fabric / Forge / NeoForge / Quilt**）及 **Modrinth** 资源检索下载，覆盖模组、整合包、资源包、光影与数据包。
  - 支持直接拖入 `.mrpack` 整合包安装、资源收藏夹与已安装模组批量检查更新，并发任务队列可暂停、恢复与重试。

- **🔐 多账号认证与 3D 皮肤预览**
  - 支持 **Microsoft 官方设备码登录** 与兼容 **Yggdrasil / OAuth** 的第三方外置登录源，凭据安全存储于本机操作系统凭据库。
  - 内置交互式 **3D 皮肤与披风预览**，支持动作切换、正版皮肤上传重置与本地皮肤导出。

- **🧭 岩石纪元（MCUG）社团生态集成**
  - 原生接入 [MCUG 官网](https://www.mcug.cn/) 账号系统（浏览器一键授权与手动授权码兜底），支持在启动器内查看个人主页、编辑资料与裁切上传头像。
  - 支持启动器在线与游玩状态心跳同步、社团好友列表与实时游玩动态、群公告 / 群友推荐 / 语录浏览，以及独立子窗口站内投稿。

- **🧩 前后端彻底解耦与开放扩展**
  - 原生内核通过强类型 `mcugl.kernel/v1` 协议对外暴露全部业务能力，内置前端与第三方扩展处于完全对等的能力边界。
  - 提供官方 [`@mcugl/plugin-sdk`](./packages/plugin-sdk) 与 [`@mcugl/plugin-buildtool`](./packages/plugin-buildtool) 脚手架，支持开发自定义插件、主题、语言包以及可热切换的 `.mcuglf` 第三方前端包。

---

## 📥 下载与安装

前往 [GitHub Releases](https://github.com/Lithic-Epoch-MCUG/MCUGLauncher/releases) 下载对应平台的最新安装包或便携版本：

| 平台 | 推荐格式 | 说明 |
| :--- | :--- | :--- |
| **Windows** | `.exe` / `.msi` | 支持 Windows 10 / 11（内置 WebView2 运行时） |
| **Linux** | `.deb` / `.AppImage` | 兼容主流发行版（基于 WebKitGTK） |
| **macOS** | `.dmg` / `.app` | 支持 Apple Silicon 与 Intel 架构 |

---

## 🏗️ 架构概览

本仓库采用 **npm workspaces Monorepo** 结构，核心内核与前端完全解耦：

| 目录 | 职责说明 |
| :--- | :--- |
| [`src-tauri/`](./src-tauri) | 原生 Rust / Tauri 启动器内核，实现 `mcugl.kernel/v1` 协议（实例、启动、认证、下载、存档、MCUG 社团接口、插件与 `.mcuglf` 宿主管理） |
| [`src/`](./src) | 官方内置桌面前端（React + TypeScript），所有业务调用均经 `@mcugl/plugin-sdk` 转发，支持 `dev:demo` 内存演示模式 |
| [`packages/plugin-sdk/`](./packages/plugin-sdk) | `@mcugl/plugin-sdk` 强类型内核 SDK，DTO 由 `schemas/*.schema.json` 自动生成 |
| [`packages/plugin-buildtool/`](./packages/plugin-buildtool) | `@mcugl/plugin-buildtool` 脚手架工具，用于创建、调试与打包插件及 `.mcuglf` 第三方前端包 |
| [`schemas/`](./schemas) | 前后端共享的 DTO JSON Schema 规范 |

---

## 🛠️ 开发指南

安装依赖前，请先查阅 [开发环境要求](./docs/DEVELOPMENT_ENVIRONMENT.md)，确认本机已安装 Node.js、Rust 工具链与对应桌面平台依赖。

```bash
# 安装全部 workspace 依赖
npm install

# 启动完整桌面开发环境（Rust 内核 + React 前端热重载）
npm run tauri dev
```

仅需调试界面而不启动 Rust 后端时，可运行内存演示模式：

```bash
npm run dev:demo
```

<details>
<summary><strong>展开查看常用构建、契约与 CI 校验命令</strong></summary>

#### 前端与 SDK 校验

```bash
npm run build             # 构建 packages/plugin-sdk + tsc 类型检查 + vite 生产构建
npm run dto:generate      # 从 schemas/*.schema.json 重新生成 packages/plugin-sdk/src/generated.ts
npm run dto:check         # 校验生成 DTO 与 schema 一致
npm run sdk:check         # 校验 SDK KERNEL_METHODS 与 kernel.rs::METHODS 一致
npm run backend:sdk:check # 校验后端命令注册与参数签名和 SDK 对齐
npm run buildtool:test    # 运行 plugin-buildtool 全部测试
npm run frontend:audit    # 审计内置前端解耦边界
```

#### Rust 后端校验（在 `src-tauri/` 目录执行）

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

</details>

---

## 📚 文档索引

| 文档 | 内容简介 |
| :--- | :--- |
| [开发环境要求](./docs/DEVELOPMENT_ENVIRONMENT.md) | Windows / Linux / macOS 本地构建与依赖配置 |
| [开发与 CI 协作规范](./AGENTS.md) | 仓库边界、提交前自检清单与协作约定 |
| [内核接口 v1](./docs/KERNEL_API_V1.md) | `mcugl.kernel/v1` 命令规范、错误码与快照语义 |
| [前端类型 SDK](./docs/KERNEL_SDK.md) | `@mcugl/plugin-sdk` 使用说明与权限模型 |
| [第三方前端包 `.mcuglf`](./docs/FRONTEND_PACKAGE.md) | 制作、打包与热切换第三方启动器界面的完整指南 |
| [内核方法同步规范](./docs/kernel-method-sync.md) | 新增或变更内核命令时的多处同步清单 |
| [当前后端契约](./docs/BACKEND_CONTRACT.md) | 命令参数、返回结构与事件约定 |
| [DTO JSON Schema](./schemas/README.md) | 跨语言类型定义生成流程 |

---

## ⚖️ 声明与合规政策

> [!IMPORTANT]
> **独立第三方声明（Disclaimer）**
>
> MCUGLauncher 是由 **Lithic-Epoch-MCUG** 社团及其贡献者独立开发和维护的开源第三方启动器。它**不是** Minecraft 官方产品，未获 Mojang Studios 或 Microsoft 的认可或授权背书，与二者不存在官方隶属关系。
>
> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**

- Minecraft 及相关商标、游戏内容与资产归其各自权利人所有。本项目的开源许可证仅适用于项目自身代码，不授予 Minecraft 游戏或相关资产的使用、复制或再分发权利。
- 使用本项目时，请遵守 [Minecraft EULA](https://www.minecraft.net/en-us/eula) 和 [Minecraft Usage Guidelines](https://www.minecraft.net/en-us/usage-guidelines)。
- 社团主页：[岩石纪元 Minecraft 社团（MCUG）](https://www.mcug.cn/)；问题反馈：[GitHub Issues](https://github.com/Lithic-Epoch-MCUG/MCUGLauncher/issues)。

> [!NOTE]
> **正版使用与账号认证政策（Authentication & Compliance）**
>
> 本项目仅面向拥有 *Minecraft: Java Edition* 合法游戏授权的玩家。完整游戏体验以 Microsoft 官方登录及有效游戏所有权验证为前提；本项目不允许以离线档案、外置认证或其他方式规避游戏购买及所有权验证要求。
>
> - 正版登录采用标准 Microsoft OAuth 设备码流程，经 Xbox Live 与 Minecraft Services 验证账号及游戏权益。
> - Microsoft 账号密码仅由用户在 Microsoft 官方登录页面输入，启动器不接触、不收集用户密码；登录令牌仅保存在本机操作系统凭据库中，不会上传至任何第三方服务器。
> - 前端演示模式（`dev:demo`）仅使用内存模拟数据，不启动真实 Minecraft 游戏。

---

## 📄 开源协议

Copyright © 2026 Lithic-Epoch-MCUG / MCUGLauncher Contributors.

本项目基于 [GNU General Public License v3.0 (GPL-3.0-only)](./LICENSE) 开源。基于 `@mcugl/plugin-sdk` 与 `mcugl.kernel/v1` 协议开发的第三方插件与前端包（`.mcuglf`）可自由选择开源或闭源协议。
