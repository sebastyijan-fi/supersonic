import babel from "@rolldown/plugin-babel";
import react, { reactCompilerPreset } from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react(), babel({ presets: [reactCompilerPreset()] })],
  // Tauri expects a fixed port and shows its own errors.
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: { target: "es2022", outDir: "dist" },
  test: {
    environment: "jsdom",
    globalSetup: ["./test/build-bridge.ts"],
    setupFiles: ["./test/setup.ts"],
    testTimeout: 20_000,
  },
});
