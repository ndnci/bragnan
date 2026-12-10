import { defineConfig } from "vitest/config";

// Unit tests cover the pure modules in src/lib (no React Native at runtime).
export default defineConfig({
  test: { include: ["src/lib/**/*.test.ts"], environment: "node" },
});
