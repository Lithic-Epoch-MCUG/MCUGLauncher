#!/usr/bin/env node
// 复用 Monorepo 内唯一一份打包实现，避免与 packages/plugin-buildtool 重复维护。
import "../packages/plugin-buildtool/shared/pack-frontend.mjs";
