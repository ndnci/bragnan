// What has several pages has the menu of My Bragnan (ADR-0299): beside them on a wide screen, a list on a phone.
import { expect, test, type Page } from "@playwright/test";
import { goesAs } from "./play";

/** Only to look at it: where the pictures go, when they are asked for. */
const SHOTS = process.env.SKY_SHOTS;
const shot = (page: Page, name: string) =>
  SHOTS ? page.screenshot({ path: `${SHOTS}/${name}.png`, animations: "disabled" }) : undefined;

async function at(page: Page, path: string, theme: "light" | "dark" = "light") {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.emulateMedia({ reducedMotion: "reduce", colorScheme: theme });
  await goesAs(page, [], theme);
  await page.goto(path);
}
const phone = (page: Page) => page.setViewportSize({ width: 390, height: 844 });

async function settingsOfPage(page: Page, theme: "light" | "dark" = "light") {
  await at(page, "./pages/", theme);
  await page.getByTestId("page-card").filter({ hasText: "Lisbon" }).getByRole("button").first().click();
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  return page.getByRole("dialog");
}

/** Nothing is wider than the window: no menu that scrolls sideways. */
const fits = (page: Page) =>
  expect
    .poll(() =>
      page
        .getByRole("dialog")
        .evaluateAll(
          (all) =>
            all.flatMap((d) =>
              [...d.querySelectorAll<HTMLElement>('[role="tablist"], nav')].filter(
                (e) => e.scrollWidth > e.clientWidth + 1,
              ),
            ).length,
        ),
    )
    .toBe(0);

for (const theme of ["light", "dark"] as const)
  test(`the settings of a page, on a phone and on a wide screen, ${theme}`, async ({ page }) => {
    await phone(page);
    const settings = await settingsOfPage(page, theme);
    const list = settings.getByRole("navigation");
    await expect(list.getByRole("button")).toHaveCount(4);
    await shot(page, `page-phone-list-${theme}`);
    await list.getByRole("button", { name: "History" }).click();
    await expect(settings.getByRole("heading", { name: "History" })).toBeFocused();
    await fits(page);
    await shot(page, `page-phone-history-${theme}`);
    // Back to the list, where one was.
    await settings
      .getByRole("button", { name: /settings/i })
      .first()
      .click();
    await expect(list.getByRole("button", { name: "History" })).toBeFocused();
    // The first one opens too.
    await list.getByRole("button").first().click();
    await expect(settings.getByRole("heading", { level: 3 }).first()).toBeFocused();

    await page.setViewportSize({ width: 1280, height: 860 });
    await expect(settings.getByRole("tab")).toHaveCount(4);
    await shot(page, `page-wide-${theme}`);
    await settings.getByRole("tab", { name: "Data" }).click();
    await expect(settings.getByRole("tab", { name: "Data" })).toHaveAttribute("aria-selected", "true");
    await fits(page);
  });

test("the memory and a space, on a phone", async ({ page }) => {
  await phone(page);
  await at(page, "./memory/");
  const list = page.getByRole("dialog").getByRole("navigation");
  await expect(list.getByRole("button")).toHaveCount(6);
  await shot(page, "memory-phone-list");
  await list.getByRole("button", { name: "Topics" }).click();
  await expect(page.getByRole("heading", { name: "Topics" }).first()).toBeVisible();
  await shot(page, "memory-phone-topics");
  // The way back of the browser does the same.
  await page.goBack();
  await expect(list.getByRole("button", { name: "Topics" })).toBeVisible();
  await list.getByRole("button", { name: "Memories" }).click();
  await expect(list).toHaveCount(0);

  await page.goto("./spaces/");
  await expect(page.getByRole("dialog")).toBeVisible();
  await shot(page, "space-phone");
  await fits(page);
});

test("the memory and a space, on a wide screen", async ({ page }) => {
  await at(page, "./memory/");
  await expect(page.getByRole("dialog").getByRole("tab")).toHaveCount(6);
  await shot(page, "memory-wide");
  await page.goto("./spaces/");
  await expect(page.getByRole("dialog")).toBeVisible();
  await shot(page, "space-wide");
});
