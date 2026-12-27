import path from "node:path";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Tauri expects a fixed dev port and must not clear the terminal (Rust logs share it).
export default defineConfig({
  // Texts are translated where JSX becomes elements (src/i18n).
  plugins: [react({ jsxImportSource: "@/i18n" }), tailwindcss()],
  resolve: { alias: { "@": path.resolve(import.meta.dirname, "./src") } },
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: {
    target: "es2022",
    // Source maps only in dev builds: they double the bundle size.
    sourcemap: false,
  },
});
