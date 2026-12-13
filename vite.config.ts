import { defineConfig } from "vitest/config";

// Tauri 2 脚手架约定：固定 1420 端口，与 tauri.conf.json 的 devUrl 保持一致。
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  // 避免 Vite 清屏覆盖 Tauri CLI 输出。
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host ?? false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    // Vite 8 默认使用 oxc 压缩器（esbuild 需单独安装，项目不引入同类重复依赖）。
    target: process.env.TAURI_ENV_PLATFORM === "windows" ? "chrome105" : "safari13",
    sourcemap: Boolean(process.env.TAURI_ENV_DEBUG),
  },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.ts"],
    restoreMocks: true,
  },
});
