import { defineConfig } from "vitest/config";

export default defineConfig({
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: {
    target: "es2022",
    // The app's own page, the one that asks, and the one a window shows until it has its session.
    rollupOptions: { input: ["index.html", "question.html", "waiting.html"] },
  },
  test: { include: ["src/**/*.test.ts"], environment: "node" },
});
