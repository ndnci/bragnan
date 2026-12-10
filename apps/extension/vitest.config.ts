import { defineConfig } from "vitest/config";

// Unit tests cover the pure modules in src/lib (no browser APIs at runtime).
export default defineConfig({
  test: { include: ["src/lib/**/*.test.ts"], environment: "node" },
});
