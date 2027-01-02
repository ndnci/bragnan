// A text on a page that Bragnan keeps up to date (ADR-0307): what it says, written again at once, and a new one with its cap.
import { expect, test, type Page } from "@playwright/test";
import { goesAs } from "./play";

/** Only to look at it: where the pictures go, when they are asked for. */
const SHOTS = process.env.SKY_SHOTS;
const shot = (page: Page, name: string) =>
  SHOTS ? page.screenshot({ path: `${SHOTS}/${name}.png`, animations: "disabled" }) : undefined;

async function opened(page: Page, name: string, theme: "light" | "dark" = "light") {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.emulateMedia({ reducedMotion: "reduce", colorScheme: theme });
  await goesAs(page, [], theme);
  await page.goto("./pages/");
  await page.getByTestId("page-card").filter({ hasText: name }).getByRole("button").first().click();
}
const text = (page: Page) => page.locator('[data-testid="page-tile"][data-kind="written"]');

for (const theme of ["light", "dark"] as const)
  test(`a text on a page says when it was written and what it cost, and is written again, ${theme}`, async ({
    page,
  }) => {
    await opened(page, "Each morning", theme);
    await text(page).scrollIntoViewIfNeeded();
    await expect(text(page)).toContainText("the plant market");
    await expect(text(page)).toContainText("Written 2 hours ago");
    await expect(text(page)).toContainText("$0.12 of $1.00 this month");
    await shot(page, `kept-${theme}`);

    await text(page).getByRole("button", { name: "Write it now" }).click();
    await expect(text(page)).toContainText("A new text is being written");
    await expect(text(page).getByRole("button", { name: "Write it now" })).toBeDisabled();
    await expect(text(page)).toContainText("Written now", { timeout: 15_000 });

    await page.setViewportSize({ width: 390, height: 844 });
    await text(page).scrollIntoViewIfNeeded();
    await page.waitForTimeout(250);
    await shot(page, `kept-phone-${theme}`);
  });

for (const theme of ["light", "dark"] as const)
  test(`a new text says what to write, how often, and the most it may cost, ${theme}`, async ({ page }) => {
    await opened(page, "Garden party", theme);
    await page.getByRole("button", { name: "Add a widget" }).click();
    const all = page.getByRole("dialog", { name: "Add a widget" });
    await all.getByRole("searchbox").fill("up to date");
    await all
      .getByRole("button", { name: /^Text kept up to date/ })
      .first()
      .click();
    const window = page.getByRole("dialog");
    const add = window.getByRole("button", { name: "Add a widget" });
    await expect(add).toBeDisabled();
    await window
      .getByRole("textbox", { name: "What to write" })
      .fill("Who comes to the party, and what they bring");
    await expect(add).toBeEnabled();
    await shot(page, `kept-form-${theme}`);

    // No text without a cap, and no day without a rhythm.
    const cap = window.getByRole("textbox", { name: "The most it may cost in a month" });
    await cap.fill("");
    await expect(add).toBeDisabled();
    await cap.fill("2");
    await window.getByText("On the days and at the time I choose").click();
    await page.getByRole("option", { name: "Every 3 hours" }).click();
    await expect(window.getByRole("group", { name: "On" })).toHaveCount(0);
    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForTimeout(250);
    await shot(page, `kept-form-phone-${theme}`);
    await page.setViewportSize({ width: 1440, height: 900 });
    await add.click();
    await expect(page.getByRole("dialog")).toHaveCount(0);

    await expect(text(page)).toContainText("Bragnan is writing the first text");
    await expect(text(page)).toContainText("no model works here", { timeout: 15_000 });
    await expect(text(page)).toContainText("of $2.00 this month");
  });
