# 内核方法变更同步规范（Monorepo 版）

本项目已采用 **npm workspaces Monorepo** 结构：

- `packages/frontpack-sdk`（`@mcugl/frontpack-sdk`）
- `packages/frontpack-buildtool`（`@mcugl/frontpack-buildtool`）

官方前端通过 workspace 直接引用本地 `packages/frontpack-sdk`，**开发与合入 PR 阶段不再依赖外部仓库或 npm 预先发版**。

## 触发条件

出现以下任一变更时，必须在**同一个 PR** 内原子化完成下列同步：

- 新增、删除、重命名内核命令（Kernel API 方法）；
- 修改已有方法的参数、返回形状、DTO 字段；
- 修改 `capabilities` 状态（`UNSUPPORTED` ↔ 已实现）或 `apiVersion`。

## 同仓原子同步清单（合入 `main` 前必须全部通过）

1. **Rust 内核（`src-tauri/`）**：
   - `src-tauri/src/lib.rs` 注册命令，`src-tauri/src/commands/kernel.rs` 更新 `METHODS` 与数量断言；
   - 如有 DTO 变更，更新 `schemas/` 并运行 `npm run dto:generate`。
2. **SDK（`packages/frontpack-sdk/`）**：
   - 更新 `src/commands.ts`、`src/methods.ts`、必要时同步 `src/generated.ts`；
   - 运行 `npm run sdk:build` 重新生成 `dist/`。
3. **构建工具（`packages/frontpack-buildtool/`）**：
   - 同步 `shared/kernel-methods.json`、`shared/pack-frontend.mjs`、`templates/vite-react/frontend/src/actions.ts`、`tests/create.test.mjs`。
4. **官方前端与演示后端（`src/`）**：
   - 更新 `src/api/commands/` 调用与 `src/demo/backend.ts` 演示分支。
5. **本地全量校验**：
   ```bash
   npm run build
   npm run dto:check
   npm run sdk:check
   npm run backend:sdk:check
   npm run buildtool:test
   npm run frontend:audit
   ```

## 外部镜像仓库同步与 npm 发版（按需）

- **外部镜像仓库**：仓库配置了 `.github/workflows/sync-packages.yml`。在 GitHub Settings → Secrets 添加 `SYNC_PACKAGES_TOKEN`（对 `Lithic-Epoch-MCUG/mcugl-frontpack-sdk` 和 `Lithic-Epoch-MCUG/mcugl-frontpack-buildtool` 有 `contents: write` 权限）后，合入 `main` 时会自动同步 `packages/*` 到对应外部仓库；未配置该 Secret 时工作流会跳过而不报错。
- **npm 发版**：对外需要发布第三方前端 SDK / 脚手架新版本时，统一 bump `packages/frontpack-sdk/package.json` 与 `packages/frontpack-buildtool/package.json` 版本号，按顺序执行：
  ```bash
  npm --workspace @mcugl/frontpack-sdk publish --dry-run
  npm --workspace @mcugl/frontpack-sdk publish
  npm --workspace @mcugl/frontpack-buildtool publish --dry-run
  npm --workspace @mcugl/frontpack-buildtool publish
  ```
