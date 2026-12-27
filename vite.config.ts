import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
// @ts-expect-error type error without @types/node package
import process from "node:process";

const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(({ mode }) => {
  const demo = mode === "demo";

  return {
    plugins: [react()],
    assetsInclude: ["**/*.gltf"],
    build: { outDir: demo ? "dist-demo" : "dist" },

    // `@mcugl/plugin-sdk` 为零依赖纯 ESM，排除预构建避免本地同步 dist 后命中旧缓存导致白屏。
    optimizeDeps: {
      exclude: ["@mcugl/plugin-sdk"],
    },

    // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
    //
    // 1. prevent Vite from obscuring rust errors
    clearScreen: false,
    // 2. tauri expects a fixed port, fail if that port is not available
    server: {
      // 演示模式单独用 5174，避免和 tauri dev 的 1420 抢端口
      port: demo ? 5174 : 1420,
      strictPort: true,
      host: host || false,
      hmr: host
        ? {
            protocol: "ws",
            host,
            port: 1421,
          }
        : undefined,
      watch: {
        // 3. tell Vite to ignore watching `src-tauri`
        ignored: ["**/src-tauri/**"],
      },
      // 开发模式下启动时预热各二级页面模块，避免首次切到下载页时现编译上百个文件造成白屏等待
      warmup: {
        clientFiles: [
          "./src/pages/HomePage.tsx",
          "./src/pages/DownloadPage.tsx",
          "./src/pages/InstanceManagerPage.tsx",
          "./src/pages/DiscoverPage.tsx",
          "./src/pages/SettingsPage.tsx",
          "./src/pages/AccountPage.tsx",
        ],
      },
    },
  };
});
