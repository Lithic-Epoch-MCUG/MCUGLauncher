<div align="center">

<img src="./docs/assets/banner.svg" alt="MCUGLauncher Banner" width="760" />

<br />

**An independent, non-commercial, open-source cross-platform Minecraft: Java Edition launcher with a decoupled Rust kernel & React UI**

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
  <a href="./README.md">简体中文</a> · <strong>English</strong>
</p>

<p>
  <a href="#-disclaimer--legal-compliance">Disclaimer & Compliance</a> ·
  <a href="#-authentication-security--privacy">Auth & Privacy</a> ·
  <a href="#-features">Features</a> ·
  <a href="#-download--installation">Download</a> ·
  <a href="#-architecture">Architecture</a> ·
  <a href="#-development">Development</a> ·
  <a href="#-license">License</a>
</p>

</div>

---

## ⚖️ Disclaimer & Legal Compliance

> [!IMPORTANT]
> **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.**
>
> MCUGLauncher is an independent, non-commercial, open-source third-party launcher developed and maintained by the **Lithic-Epoch-MCUG** university student community and its contributors. It has no official affiliation with, endorsement from, or sponsorship by Mojang Studios or Microsoft Corporation.

- **Intellectual Property**: *Minecraft* and all related trademarks, game binaries, textures, audio, and assets are the exclusive property of Mojang Studios / Microsoft. This repository's GPL-3.0 license covers **only** the original source code of MCUGLauncher and grants no right to use, copy, modify, or redistribute any Minecraft game files or Mojang assets.
- **No Asset Redistribution**: MCUGLauncher does **not** bundle, host, or redistribute Minecraft game clients, libraries, or proprietary Mojang/Microsoft assets.
- **EULA & Usage Guidelines**: All users must hold a valid license and comply with the [Minecraft EULA](https://www.minecraft.net/en-us/eula) and the [Minecraft Usage Guidelines](https://www.minecraft.net/en-us/usage-guidelines).
- **Non-Commercial Project**: MCUGLauncher is completely free, open-source, contains no advertisements, no paid tiers, and no monetization.
- **Official Links & Contact**: Community homepage at [Lithic Epoch (MCUG)](https://www.mcug.cn/) · Issue tracker & compliance inquiries via [GitHub Issues](https://github.com/Lithic-Epoch-MCUG/MCUGLauncher/issues).

---

## 🔐 Authentication, Security & Privacy

> [!NOTE]
> **Legitimate Ownership Only (Anti-Piracy Policy)**
>
> MCUGLauncher is built strictly for legitimate owners of *Minecraft: Java Edition*. Playing *Minecraft: Java Edition* requires authenticating with an official Microsoft account and passing standard Xbox Live and Minecraft Services game-ownership verification. MCUGLauncher does **not** endorse or support circumventing game purchase or license ownership checks.

| Area | Implementation & Safeguards |
| :--- | :--- |
| **OAuth 2.0 Flow** | Uses the standard Microsoft OAuth 2.0 Device Code flow (`XboxLive.signin offline_access`), exchanging through Xbox Live (`XBL`), `XSTS`, and official Minecraft Services APIs to verify profile identity and *Minecraft: Java Edition* entitlement. |
| **Zero Password Access** | Users enter their Microsoft credentials **exclusively** on official Microsoft web pages (`microsoft.com` / `login.live.com`). MCUGLauncher never renders a password prompt for Microsoft accounts and never sees, logs, or collects Microsoft passwords. |
| **Local-Only Token Storage** | OAuth access and refresh tokens are stored strictly on the user's local device inside the operating system's native secure credential store (Windows Credential Manager, macOS Keychain, or Linux Secret Service via Rust `keyring`). Tokens are **never** transmitted to MCUG servers or any third-party backend. |
| **Minimal Scope & Revocation** | Only the minimum scopes required to sign in to Minecraft Services and manage the user's own Minecraft profile/skin are requested. Signing out or removing an account immediately deletes all locally cached tokens. |
| **Privacy & Telemetry** | MCUGLauncher performs **no** background analytics, user tracking, advertising, or third-party data sharing. Optional club features (announcements, friends, community submissions) are completely separate from Microsoft accounts and never access Microsoft tokens. |
| **Demo Mode** | `npm run dev:demo` runs exclusively on synthetic in-memory mock data for UI development; it never invokes Microsoft OAuth or launches Minecraft. |

---

## ✨ Features

- **🖥️ Modern Cross-Platform Experience**
  - Built with **Tauri 2 + Rust + React + TypeScript**, natively supporting **Windows**, **macOS**, and **Linux**.
  - Light / dark / system themes, customizable accent colors, built-in Chinese & English localization, and custom `.json` language pack import.

- **📦 Multi-Directory Instance Management**
  - Manage multiple game roots and custom instance groups with quick-switch instance tabs, grid/list views, filtering, and version sorting.
  - Per-instance mod management, save backups & restore, isolated Java/memory/launch options, clone/migrate/import/export workflows, and duplicate-mod pre-launch checks.

- **🚀 Content & Modpack Downloads**
  - Install Vanilla versions, mod loaders (**Fabric / Forge / NeoForge / Quilt**), and browse/download mods, modpacks, resource packs, shaders, and data packs via **Modrinth**.
  - Drag-and-drop `.mrpack` modpack installation, local bookmarks, batch update checks, and a pausable/resumable download task queue.

- **🎨 Official Account & 3D Skin Viewer**
  - Official Microsoft OAuth Device Code sign-in with OS keyring token persistence, plus optional support for community-hosted authentication servers where authorized.
  - Interactive **3D skin & cape preview** with animation controls, official Microsoft skin upload/reset, and local skin export.

- **🧭 MCUG Community Ecosystem**
  - Optional integration with [MCUG Website](https://www.mcug.cn/) club accounts (browser OAuth callback), profile page, avatar upload, and account settings — strictly decoupled from Microsoft credentials.
  - Club friends list with live status, community announcements / recommendations / quotes, and a standalone community submission window.

- **🧩 Decoupled Kernel & Extensibility**
  - All core operations are exposed through the strongly typed `mcugl.kernel/v1` protocol — the built-in UI and third-party extensions share the exact same contract boundary.
  - Ships with [`@mcugl/plugin-sdk`](./packages/plugin-sdk) and [`@mcugl/plugin-buildtool`](./packages/plugin-buildtool) for building plugins, themes, language packs, and hot-swappable `.mcuglf` third-party frontends.

---

## 📥 Download & Installation

Download the latest release for your platform from [GitHub Releases](https://github.com/Lithic-Epoch-MCUG/MCUGLauncher/releases):

| Platform | Recommended Format | Notes |
| :--- | :--- | :--- |
| **Windows** | `.exe` / `.msi` | Windows 10 / 11 (uses WebView2 runtime) |
| **Linux** | `.deb` / `.AppImage` | Major distributions (uses WebKitGTK) |
| **macOS** | `.dmg` / `.app` | Apple Silicon & Intel supported |

---

## 🏗️ Architecture

This repository is structured as an **npm workspaces Monorepo** with strict separation between the native kernel and UI:

| Directory | Description |
| :--- | :--- |
| [`src-tauri/`](./src-tauri) | Native Rust / Tauri launcher kernel implementing `mcugl.kernel/v1` (instances, launching, auth, downloads, saves, MCUG community API, plugin & `.mcuglf` host management) |
| [`src/`](./src) | Built-in desktop UI (React + TypeScript) calling the kernel exclusively via `@mcugl/plugin-sdk`, plus `dev:demo` in-memory mock mode |
| [`packages/plugin-sdk/`](./packages/plugin-sdk) | `@mcugl/plugin-sdk` strongly typed kernel SDK with DTOs generated from `schemas/*.schema.json` |
| [`packages/plugin-buildtool/`](./packages/plugin-buildtool) | `@mcugl/plugin-buildtool` scaffolding, dev, and packaging CLI for plugins and `.mcuglf` frontend packages |
| [`schemas/`](./schemas) | Shared JSON Schema definitions for cross-language DTOs |

---

## 🛠️ Development

Before installing dependencies, see [Development Environment](./docs/DEVELOPMENT_ENVIRONMENT.md) for required Node.js, Rust, and desktop platform packages.

```bash
# Install all workspace dependencies
npm install

# Run the full desktop dev environment (Rust kernel + React HMR)
npm run tauri dev
```

To preview or develop the UI without compiling the Rust backend, run demo mode:

```bash
npm run dev:demo
```

<details>
<summary><strong>Expand build, contract, and CI verification commands</strong></summary>

#### Frontend & SDK Checks

```bash
npm run build             # Build packages/plugin-sdk + tsc typecheck + Vite production build
npm run dto:generate      # Regenerate packages/plugin-sdk/src/generated.ts from schemas/*.schema.json
npm run dto:check         # Verify generated DTOs match schemas
npm run sdk:check         # Verify SDK KERNEL_METHODS matches kernel.rs::METHODS
npm run backend:sdk:check # Verify backend command registration & signatures match SDK
npm run buildtool:test    # Run all plugin-buildtool tests
npm run frontend:audit    # Audit built-in frontend decoupling boundaries
```

#### Rust Backend Checks (run inside `src-tauri/`)

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

</details>

---

## 📚 Documentation

| Document | Summary |
| :--- | :--- |
| [Development Environment](./docs/DEVELOPMENT_ENVIRONMENT.md) | Local build prerequisites on Windows, Linux, and macOS |
| [Agent & CI Guidelines](./AGENTS.md) | Repository boundaries, pre-commit checks, and workflow conventions |
| [Kernel API v1](./docs/KERNEL_API_V1.md) | `mcugl.kernel/v1` command protocol, error codes, and snapshots |
| [Kernel SDK](./docs/KERNEL_SDK.md) | Using `@mcugl/plugin-sdk` and plugin permission scopes |
| [Frontend Package `.mcuglf`](./docs/FRONTEND_PACKAGE.md) | Building, packaging, and hot-switching third-party frontends |
| [Kernel Method Sync Guide](./docs/kernel-method-sync.md) | Checklist for adding or modifying kernel commands across workspaces |
| [Backend Contract](./docs/BACKEND_CONTRACT.md) | Command arguments, return shapes, and event conventions |
| [DTO JSON Schemas](./schemas/README.md) | Schema-driven DTO generation workflow |

---

## 📄 License

Copyright © 2026 Lithic-Epoch-MCUG / MCUGLauncher Contributors.

Licensed under the [GNU General Public License v3.0 (GPL-3.0-only)](./LICENSE). Third-party plugins and `.mcuglf` frontend packages built against `@mcugl/plugin-sdk` and the `mcugl.kernel/v1` protocol may use any open-source or proprietary license of their choice.
