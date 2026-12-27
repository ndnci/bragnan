// Administration → Updates, for an instance several versions behind (ADR-0229).
import { expect, test, type Page } from "@playwright/test";

const release = (version: string, breaking = false) => ({
  version,
  channel: "stable",
  date: "2026-12-27",
  notes: { en: "### New\n- Something new." },
  images: {},
  url: null,
  bundle: { url: `https://example.test/${version}.tar.gz`, sha256: "a".repeat(64) },
  rollback: "restore",
  breaking,
});

type Answers = Record<string, Record<string, unknown>>;

/** The manager, which has nothing under way. */
const manager: Answers = {
  "/admin/server": {
    manager: true,
    status: {
      components: [],
      memory_bytes: 8e9,
      memory_available_bytes: 5e9,
      disk_free_bytes: 5e10,
      gvisor: true,
      backups_encrypted: false,
    },
  },
};
const coolify: Answers = {
  "/admin/platform": {
    platform: "coolify",
    connection: { address: "https://coolify.example.test", resource_id: "r1", resource_name: "bragnan" },
  },
  "/admin/updates": { manager: false },
};
const byHand: Answers = { "/admin/updates": { manager: false } };

/** Opens the screen of an instance on 0.16.0, whose list has these versions, newest first. */
async function open(page: Page, releases: unknown[], install: Answers = manager) {
  await page.route("**/demo-data.json", async (route) => {
    const response = await route.fetch();
    const data = (await response.json()) as {
      accounts: Record<string, { responses: Record<string, { body: string }> }>;
    };
    for (const { responses } of Object.values(data.accounts)) {
      const change = (path: string, values: Record<string, unknown>) => {
        const known = responses[`GET /api/v1${path}`];
        if (known) known.body = JSON.stringify({ ...JSON.parse(known.body), ...values });
      };
      change("/admin/updates", {
        enabled: true,
        manager: true,
        current_version: "0.16.0",
        channel: "stable",
        checked_at: "2026-12-27T12:00:00Z",
        releases,
        auto: { by: "manager", time_zone: "UTC", version: null, at: null, failed: null },
      });
      for (const [path, values] of Object.entries(install)) change(path, values);
    }
    await route.fulfill({ response, json: data });
  });
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.goto("./admin/updates");
  await expect(page.locator("#updates-status")).toBeVisible();
}

const behind = [
  release("0.21.0"),
  release("0.20.0"),
  release("0.19.0", true),
  release("0.18.0"),
  release("0.17.0"),
];

test("the newest version includes the others, and each one can still be installed", async ({ page }) => {
  await open(
    page,
    behind.map((r) => ({ ...r, breaking: false })),
  );
  await expect(page.getByText("The latest one includes all the others", { exact: false })).toBeVisible();
  for (const { version } of behind) {
    const card = page.getByRole("region", { name: `Update to ${version}` });
    await expect(card.getByRole("button", { name: "Update", exact: true })).toBeEnabled();
    await expect(card.getByText("need your attention", { exact: false })).toHaveCount(0);
  }
});

test("a version names those before it whose changes need attention", async ({ page }) => {
  await open(page, behind);
  const said = (version: string) =>
    page.getByRole("region", { name: `Update to ${version}` }).getByRole("note");
  const past = "Read the full notes of 0.19.0 first too";
  await expect(said("0.21.0")).toContainText(past);
  await expect(said("0.20.0")).toContainText(past);
  await expect(said("0.19.0")).toContainText("This version has changes that need your attention");
  await expect(said("0.18.0")).toHaveCount(0);
  await expect(page.getByTestId("auto-updates")).toContainText(
    "Nothing installs itself from version 0.19.0 on",
  );
});

test("the steps by hand say it too", async ({ page }) => {
  await open(page, behind, byHand);
  const steps = page.getByRole("region", { name: "How to update" });
  await expect(steps.getByRole("note")).toContainText("Read the full notes of 0.19.0 first too");
  await expect(steps).toContainText("./install.sh update --version 0.21.0");
});

test("a platform is asked for a version once what to read was said", async ({ page }) => {
  await open(page, behind, coolify);
  await page
    .getByRole("region", { name: "Update to 0.21.0" })
    .getByRole("button", { name: "Update", exact: true })
    .click();
  const window = page.getByRole("dialog", { name: "Update to 0.21.0" });
  await expect(window.getByRole("note")).toContainText("Read the full notes of 0.19.0 first too");
});
