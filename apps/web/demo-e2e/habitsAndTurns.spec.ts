// What somebody wants to do each day and the days they did, and whose turn it is: ticked, passed and exchanged on the page (ADR-0304).
import { expect, test, type Locator, type Page } from "@playwright/test";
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

const added = async (page: Page, kind: RegExp) => {
  await page.getByRole("button", { name: "Add a widget" }).click();
  await page.getByRole("dialog", { name: "Add a widget" }).getByRole("button", { name: kind }).click();
};
/** The name of somebody, without the initials that stand for a picture. */
const named = (who: Locator) => who.locator('[dir="auto"]').first();
const tile = (page: Page, kind: string) => page.locator(`[data-testid="page-tile"][data-kind="${kind}"]`);

for (const theme of ["light", "dark"] as const)
  test(`a habit is ticked, and a turn is skipped, taken back and swapped, ${theme}`, async ({ page }) => {
    await opened(page, "At a glance", theme);
    const habits = tile(page, "habits");
    await habits.scrollIntoViewIfNeeded();
    await expect(habits.getByRole("list", { name: "Habits of this week" })).toBeVisible();
    await shot(page, `both-${theme}`);
    const today = habits.locator("[aria-current=date]").first();
    const was = await today.getAttribute("aria-pressed");
    await today.click();
    await expect(today).toHaveAttribute("aria-pressed", was === "true" ? "false" : "true");

    const turns = tile(page, "turns");
    const who = turns.getByTestId("turn-now");
    const first = (await who.textContent())!;
    await turns.getByRole("button", { name: "Skip" }).click();
    await expect(turns.getByRole("status")).toHaveText(/skips this turn/);
    await expect(who).not.toHaveText(first);
    await shot(page, `skipped-${theme}`);
    await turns.getByRole("button", { name: "Undo" }).click();
    await expect(who).toHaveText(first);
    await turns.getByRole("button", { name: "Swap" }).click();
    await shot(page, `swap-menu-${theme}`);
    const other = page.getByRole("menuitem").last();
    const name = (await named(other).textContent())!;
    await other.click();
    await expect(who).toHaveText(name);

    await page.setViewportSize({ width: 390, height: 844 });
    await habits.scrollIntoViewIfNeeded();
    await page.waitForTimeout(300);
    await shot(page, `phone-${theme}`);
    await turns.scrollIntoViewIfNeeded();
    await shot(page, `phone-turns-${theme}`);
  });

for (const theme of ["light", "dark"] as const)
  test(`habits and turns are made from their forms, ${theme}`, async ({ page }) => {
    await opened(page, "Garden party", theme);
    await added(page, /^Habits/);
    const window = page.getByRole("dialog");
    await window.getByRole("textbox", { name: "Habit 1" }).fill("Water the herbs");
    await window.getByRole("button", { name: "Add a habit" }).click();
    await window.getByRole("textbox", { name: "Habit 2" }).fill("Stretch");
    await shot(page, `habit-fields-${theme}`);
    await window.getByRole("button", { name: "Add a widget" }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(tile(page, "habits").getByText("Water the herbs")).toBeVisible();

    await added(page, /^Whose turn/);
    await window.getByLabel("What there is to do").fill("Mow the lawn");
    await window.getByLabel("Who takes turns").fill("Nora, Elias, Mia,");
    await expect(window.getByLabel("Whose turn it is now").first()).toBeVisible();
    await shot(page, `turn-fields-${theme}`);
    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForTimeout(300);
    await shot(page, `turn-fields-phone-${theme}`);
    await page.setViewportSize({ width: 1280, height: 800 });
    await window.getByRole("button", { name: "Add a widget" }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(tile(page, "turns").getByTestId("turn-now")).toHaveText("Nora");
    await tile(page, "turns").scrollIntoViewIfNeeded();
    await shot(page, `added-${theme}`);
  });
