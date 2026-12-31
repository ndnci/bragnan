// Administration → Updates, for an instance several versions behind (ADR-0229).
import { expect, test, type Page } from "@playwright/test";

const release = (version: string, breaking = false) => ({
  version,
  channel: "stable",
  date: "2026-12-27",
  notes: { en: "### New\n- Something new." },
  pictures: [],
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

// The pictures of the notes (ADR-0279).
const file = (name: string) => ({ sha256: name.padEnd(64, "0"), width: 1440, height: 900 });
const shot = (name: string) => ({ light: file(`${name}1`), dark: file(`${name}2`) });
const pictured = {
  ...release("0.21.0"),
  notes: { en: "### Pages\n- **Pages**: yours to arrange.\n- Nothing to see.\n\n### Menus\n- **Shorter.**" },
  pictures: [
    { item: 0, caption: "A page with its widgets", after: shot("a") },
    { item: 2, caption: "The menu", before: shot("b"), after: shot("c") },
  ],
};

/** A picture of the size of a screen, whose colour says which one it is. */
const drawn = (sha: string) => {
  const colour = { a: "#7c6cf0", b: "#888", c: "#2a9d8f" }[sha[0]!];
  const ground = sha[1] === "1" ? "#f4f2fb" : "#12101c";
  return `<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="900"><rect width="1440" height="900" fill="${ground}"/><rect x="120" y="120" width="700" height="420" rx="30" fill="${colour}"/></svg>`;
};

test("the notes show what changed, each picture under what it goes with", async ({ page }) => {
  const asked: string[] = [];
  await page.route("**/api/v1/admin/updates/pictures/*", (route) => {
    const sha = route.request().url().split("/").at(-1)!;
    asked.push(sha.slice(0, 2));
    // One of them is gone: its words take its place.
    if (sha.startsWith("b")) return route.fulfill({ status: 503 });
    return route.fulfill({ contentType: "image/svg+xml", body: drawn(sha) });
  });
  await open(page, [pictured]);
  expect(asked, "nothing is downloaded before somebody reads the notes").toEqual([]);
  await page.getByRole("button", { name: "Changelog of 0.21.0" }).click();
  const notes = page.getByRole("dialog", { name: "What's new in 0.21.0" });
  const item = (text: string) => notes.getByRole("listitem").filter({ hasText: text });
  await expect(item("yours to arrange").getByRole("img", { name: "A page with its widgets" })).toBeVisible();
  await expect(item("Nothing to see").getByRole("figure")).toHaveCount(0);
  await expect(item("Shorter").getByRole("figure")).toHaveCount(2);
  await expect(item("Shorter").getByText("Before: The menu")).toBeVisible();
  expect(new Set(asked.map((sha) => sha[1])).size, "the theme of the app, and only it").toBe(1);

  await item("yours to arrange").getByRole("button", { name: "See it larger" }).click();
  const viewer = page.getByRole("dialog", { name: "A page with its widgets" });
  await expect(viewer.getByText("1 of 3")).toBeVisible();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("dialog", { name: "After: The menu" }).getByText("3 of 3")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(notes).toBeVisible();
});
