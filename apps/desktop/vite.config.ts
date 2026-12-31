import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

/** Runs before the app's own script, so a page that has loaded always has its pretend backend. */
const mockBackend: Plugin = {
  name: "mock-backend",
  transformIndexHtml: { order: "pre", handler: () => [{ tag: "script", attrs: { type: "module", src: "/src/mock/start.ts" }, injectTo: "head" }] },
};

export default defineConfig(({ mode }) => ({
  plugins: [react(), tailwindcss(), mode === "mock" && mockBackend],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: { target: "chrome120" },
}));
