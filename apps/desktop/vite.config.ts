import { defineConfig } from "vitest/config";

export default defineConfig({
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: {
    target: "es2022",
    // The page only takes files of the app: a font written inside the style would be refused.
    assetsInlineLimit: 0,
    // The app's own page, the one that asks, the two bands, and the one a window shows until it has its session.
    rollupOptions: { input: ["index.html", "question.html", "hands.html", "dictate.html", "waiting.html"] },
  },
  test: { include: ["src/**/*.test.ts"], environment: "node" },
});
