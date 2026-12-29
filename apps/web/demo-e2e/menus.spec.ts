import { expect, test, type Page } from "@playwright/test";
import contract from "../../../contracts/features.json" with { type: "json" };
import { eachMenu, openSection } from "../e2e/sections";

// The menus of My Bragnan and Administration, the features of the instance, and the search with Bragnan (ADR-0238).

const ALL = contract.features.map((f) => f.id);
/** Off on a new instance, and those that need something set up. */
const OFF = [
  "training",
  "github",
  "single_sign_on",
  "custom_roles",
  "local_models",
  "science_kits",
  "bank_accounts",
];

/** Opens an address of the demo, for somebody who has these features off, and may be no administrator. */
async function open(
  page: Page,
  at: string,
  { off = OFF, member = false, theme = "light", locale = "en" } = {},
) {
  await page.route("**/demo-data.json", async (route) => {
    const response = await route.fetch();
    const body = (await response.text()).replaceAll(/(theme\\?":\\?")\w+/g, `$1${theme}`);
    const data = JSON.parse(body) as {
      accounts: Record<string, { responses: Record<string, { status: number; type: string; body: string }> }>;
    };
    for (const { responses } of Object.values(data.accounts)) {
      const known = responses["GET /api/v1/me"];
      if (!known) continue;
      const me = JSON.parse(known.body);
      me.features = ALL.filter((id) => !off.includes(id));
      me.user.preferences = { ...me.user.preferences, hidden_features: [] };
      if (member) me.role = { ...me.role, id: "member", capabilities: [] };
      known.body = JSON.stringify(me);
      responses["GET /api/v1/features"] = {
        status: 200,
        type: "application/json",
        body: JSON.stringify(
          contract.features.map((f) => ({
            id: f.id,
            group: f.group,
            on: !off.includes(f.id),
            menus: "menus" in f,
            askable: true,
            sensitive: "sensitive" in f && f.sensitive === true,
            experimental: "experimental" in f && f.experimental === true,
            asked_at: null,
          })),
        ),
      };
    }
    await route.fulfill({ response, json: data });
  });
  await page.addInitScript((l) => sessionStorage.setItem("bragnan-demo-locale", l), locale);
  await page.goto(`./${at}`);
  await expect(page.getByRole("dialog").first()).toBeVisible();
}

test("the menu is short: sections that go together are the pages of one entry, with a way back", async ({
  page,
}) => {
  await open(page, "account/general");
  const dialog = page.getByRole("dialog");
  const menu = dialog.locator(".panel-sections");
  // The entry of what is open shows its pages.
  await expect(menu.getByRole("tab")).toHaveText(["Profile", "Home screen"]);
  await expect(dialog.getByRole("navigation", { name: "Where you are" })).toContainText(
    "Profile and home screen",
  );
  await menu.locator(".menu-back").click();
  await expect(menu.locator('[data-page="mine"]')).toBeVisible();
  // What is off is in no menu.
  await expect(menu.getByText("Training")).toHaveCount(0);
  await openSection(dialog, "Calendars");
  await expect(menu.getByText("GitHub")).toHaveCount(0);
  await expect(menu.getByText("Bank")).toHaveCount(0);
  expect(new URL(page.url()).pathname).toContain("/account/calendars");
  // Every entry can be opened, and left.
  const entries: (string | null)[] = [];
  await eachMenu(dialog, async (entry) => void entries.push(entry));
  expect(entries).toContain("notifications");
});

test("a feature somebody does not use leaves their menus, and comes back", async ({ page }) => {
  await open(page, "account/offered");
  const dialog = page.getByRole("dialog");
  const menu = dialog.locator(".panel-sections");
  const contacts = dialog.locator('[data-offered="contacts"]');
  await expect(menu.locator('[data-page="computers"]')).toBeVisible();
  const computers = dialog.locator('[data-offered="computers"]');
  await computers.getByRole("button", { name: /^Hide:/ }).click();
  await expect(menu.locator('[data-page="computers"]')).toHaveCount(0);
  await expect(computers).toContainText("Hidden for you");
  await expect(contacts).toContainText("On");
  await computers.getByRole("button", { name: /^Show:/ }).click();
  await expect(menu.locator('[data-page="computers"]')).toBeVisible();
});

test("somebody who is no administrator asks for what is off, with a reason", async ({ page }) => {
  await open(page, "account/offered", { member: true });
  const training = page.locator('[data-offered="training"]');
  await training.getByRole("button", { name: /^Ask for it:/ }).click();
  await training.getByRole("textbox", { name: "Why do you need it?" }).fill("For the robot of my class");
  await training.getByRole("button", { name: "Send the request" }).click();
  await expect(training).toContainText("Asked for");
  // Asked once: nothing is left to press but the mark, which says when.
  await expect(training.getByRole("button", { name: /^Ask for it:/ })).toHaveCount(0);
  // And for what is on to be turned off.
  await expect(
    page.locator('[data-offered="chats"]').getByRole("button", { name: /^Ask to turn it off:/ }),
  ).toBeVisible();
});

test("the address of a section that is off says so, with where to turn it on", async ({ page }) => {
  await open(page, "account/training");
  await expect(page.getByTestId("feature-off")).toBeVisible();
  await page.getByTestId("feature-off").getByRole("button").click();
  await expect(page).toHaveURL(/\/admin\/features/);
});

test("the search with Bragnan finds a screen from a description", async ({ page }) => {
  await open(page, "account/general");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+k");
  const spot = page.getByRole("dialog", { name: "Search" });
  await expect(spot.getByTestId("search-ask")).toContainText("Search with Bragnan");
  await spot.getByRole("textbox").fill("quiet hours without messages at night");
  await spot.getByTestId("search-ask").click();
  const found = spot.getByRole("button", { name: /^Notifications/ });
  await expect(found).toBeVisible({ timeout: 15_000 });
  await found.click();
  await expect(page).toHaveURL(/\/account\/notifications/);
});
