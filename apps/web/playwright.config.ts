import { defineConfig, devices } from "@playwright/test";
import { leftOut } from "./e2e/parts";

// Run through `make test-e2e` (scripts/e2e.sh), which provisions an isolated instance.
export default defineConfig({
  testDir: "./e2e",
  fullyParallel: false,
  workers: 1,
  retries: 0,
  // The whole story, or one of its three parts when E2E_PART says which (the runners of CI).
  grepInvert: leftOut(process.env.E2E_PART),
  reporter: [["list"]],
  outputDir: "./e2e/.results",
  use: {
    baseURL: process.env.BASE_URL ?? "http://localhost:13000",
    trace: "retain-on-failure",
  },
  projects: [
    {
      name: "chromium",
      use: {
        ...devices["Desktop Chrome"],
        // A fake microphone (a beeping tone) for the voice story.
        launchOptions: { args: ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"] },
      },
    },
  ],
});
