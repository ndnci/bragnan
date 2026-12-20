import { defineConfig, devices } from "@playwright/test";

// Screenshots of the real product for the README and the documentation: run through
// `make screenshots` (scripts/screenshots.sh), which starts a fresh demo instance.
export default defineConfig({
  testDir: "./screenshots",
  testMatch: "*.spec.ts",
  fullyParallel: false,
  workers: 1,
  retries: 0,
  timeout: 120_000,
  reporter: [["list"]],
  outputDir: "./screenshots/.results",
  use: {
    ...devices["Desktop Chrome"],
    baseURL: process.env.BASE_URL ?? "http://localhost:13100",
    viewport: { width: 1440, height: 900 },
    deviceScaleFactor: 1,
    locale: "en-US",
    timezoneId: "UTC",
    // The sphere then draws one still frame instead of moving: the same picture every time.
    reducedMotion: "reduce",
    trace: "retain-on-failure",
  },
});
