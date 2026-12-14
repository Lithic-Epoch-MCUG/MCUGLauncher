#!/usr/bin/env node
// 复用 Monorepo 内唯一一份打包实现，避免与 packages/frontpack-buildtool 重复维护。
import "../packages/frontpack-buildtool/shared/pack-frontend.mjs";
