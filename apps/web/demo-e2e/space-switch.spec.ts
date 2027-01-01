// The list of the spaces in the menu of the avatar: it opens over the menu, which keeps its size however many there are.
import { expect, test, type Page } from "@playwright/test";

/** To look at it, with a folder in SKY_SHOTS. */
const shot = async (page: Page, name: string) => {
  const at = process.env.SKY_SHOTS;
  if (at) await page.screenshot({ path: `${at}/${name}.png` });
};

const MORE = ["Book club", "Choir", "Garden project", "Neighbours", "Running group", "Village fair"];
const COLORS = ["orange", "pink", "green", "blue", "red", "violet"];
const SYMBOLS = ["book", "music", "leaf", "building", "ball-football", "star"];

/** The demo, for somebody who is in eight spaces. */
async function open(page: Page, theme = "light") {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.route("**/demo-data.json", async (route) => {
    const response = await route.fetch();
    const body = (await response.text()).replaceAll(/(theme\\?":\\?")\w+/g, `$1${theme}`);
    const data = JSON.parse(body) as {
      accounts: Record<string, { responses: Record<string, { body: string }> }>;
    };
    for (const { responses } of Object.values(data.accounts)) {
      const known = responses["GET /api/v1/me"];
      if (!known) continue;
      const me = JSON.parse(known.body);
      me.workspaces.push(
        ...MORE.map((name, i) => ({
          ...me.workspaces[0],
          id: `00000000-0000-7000-8000-00000000000${i}`,
          kind: "team",
          name,
          default_name: false,
          icon: { symbol: SYMBOLS[i], color: COLORS[i], picture_url: null },
        })),
      );
      known.body = JSON.stringify(me);
    }
    await route.fulfill({ response, body: JSON.stringify(data) });
  });
  await page.emulateMedia({ reducedMotion: "reduce", colorScheme: theme === "dark" ? "dark" : "light" });
  await page.goto("./");
}

const avatar = (page: Page) => page.locator('[data-guide="avatar"]');
const spaces = (page: Page) => page.getByRole("menuitem", { name: /^Space: / });
const options = (page: Page) => page.getByRole("option");

for (const theme of ["light", "dark"])
  for (const phone of [false, true])
    test(`the spaces are a list over the menu: ${theme}, ${phone ? "phone" : "wide"}`, async ({ page }) => {
      if (phone) await page.setViewportSize({ width: 390, height: 844 });
      await open(page, theme);
      await avatar(page).click();
      const menu = page.getByRole("menu").first();
      await expect(spaces(page)).toHaveAccessibleName("Space: Personal. Change space");
      const before = (await menu.boundingBox())!;
      await shot(page, `switch-closed-${theme}-${phone ? "phone" : "wide"}`);
      await spaces(page).click();
      // Five, the personal one checked, and what the list does besides.
      await expect(page.getByRole("option", { name: "Personal", exact: true })).toHaveAttribute(
        "aria-selected",
        "true",
      );
      await expect(options(page)).toHaveCount(5 + 2);
      await expect(page.getByText("3 more: type a name to find them.")).toBeVisible();
      await expect(options(page).last()).toBeInViewport({ ratio: 1 });
      expect(await menu.boundingBox()).toEqual(before);
      await shot(page, `switch-open-${theme}-${phone ? "phone" : "wide"}`);
    });

test("a space is found by its name, opened, and put in the bar", async ({ page }) => {
  await open(page);
  await avatar(page).click();
  await spaces(page).click();
  const search = page.getByRole("textbox", { name: "Search this list" });
  await expect(search).toBeFocused();
  await search.fill("nothing like it");
  await expect(page.getByText("None of your spaces has these words in its name.")).toBeVisible();
  await search.fill("VILLAGE");
  await expect(page.getByRole("option", { name: "Village fair", exact: true })).toBeVisible();
  await expect(options(page)).toHaveCount(1 + 2);
  await page.keyboard.press("Enter");
  // The menu closes with it, as it did with the lines it replaces.
  await expect(spaces(page)).toHaveCount(0);
  await avatar(page).click();
  await expect(spaces(page)).toHaveAccessibleName("Space: Village fair. Change space");
  await spaces(page).click();
  // The one that is open is in the list, though its name comes last.
  await expect(page.getByRole("option", { name: "Village fair", exact: true })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await page.getByRole("option", { name: "Show “Village fair” in the bar at the top" }).click();
  await expect(page.locator('[data-shortcut^="workspace:"]')).toHaveCount(1);
  // Escape closes the list, then the menu.
  await page.keyboard.press("Escape");
  await expect(options(page)).toHaveCount(0);
  await expect(spaces(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(spaces(page)).toHaveCount(0);
});

test("the end of the list leads to the shared spaces", async ({ page }) => {
  await open(page);
  await avatar(page).click();
  await spaces(page).click();
  await page.getByRole("option", { name: "Shared spaces" }).click();
  await expect(page.getByRole("dialog", { name: "Shared spaces" })).toBeVisible();
  await expect(options(page)).toHaveCount(0);
});
