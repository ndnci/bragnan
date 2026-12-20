import { defineConfig, devices } from "@playwright/test";

// The static demo (ADR-0047), built first with `BRAGNAN_DEMO_BUILD=1 next build`: run through
// scripts/demo-test.sh, which builds it with a recording and runs these tests in Playwright's image.
const port = Number(process.env.DEMO_PORT ?? 13210);
export default defineConfig({
  testDir: "./demo-e2e",
  fullyParallel: true,
  retries: 0,
  // Without a graphics card, the processor draws the moving sky: a page takes seconds to be ready on a
  // computer that leaves a share of itself to something else (scripts/guard.sh).
  timeout: 60_000,
  expect: { timeout: 10_000 },
  reporter: [["list"]],
  outputDir: "./demo-e2e/.results",
  use: {
    baseURL: `http://127.0.0.1:${port}/demo/`,
    trace: "retain-on-failure",
    ...(process.env.CHROME ? { launchOptions: { executablePath: process.env.CHROME } } : {}),
  },
  webServer: {
    command: "node demo-e2e/serve.mjs",
    url: `http://127.0.0.1:${port}/demo/`,
    reuseExistingServer: true,
  },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"], viewport: { width: 1440, height: 900 } } },
  ],
});
