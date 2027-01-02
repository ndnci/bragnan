// A table on a page, without leaving it: its cards moved from a column to another, and a form that adds a row. And a number drawn
// as a gauge, a QR code.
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

const added = async (page: Page, kind: RegExp) => {
  await page.getByRole("button", { name: "Add a widget" }).click();
  await page.getByRole("dialog", { name: "Add a widget" }).getByRole("button", { name: kind }).click();
};
const tile = (page: Page, kind: string) => page.locator(`[data-testid="page-tile"][data-kind="${kind}"]`);
const choose = async (page: Page, field: string, option: string | RegExp) => {
  await page.getByRole("dialog").getByLabel(field, { exact: true }).first().click();
  await page.getByRole("option", { name: option }).click();
};

for (const theme of ["light", "dark"] as const)
  test(`the cards of a table are moved on the page, ${theme}`, async ({ page }) => {
    await opened(page, "House repairs", theme);
    await added(page, /^Table/);
    await choose(page, "Table", /Quotes for the house/);
    await choose(page, "View", "By status");
    await shot(page, `cards-form-${theme}`);
    await page.getByRole("dialog").getByRole("button", { name: "Add a widget" }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    const cards = tile(page, "table").last();
    await cards.scrollIntoViewIfNeeded();
    const card = cards.getByTestId("table-card").filter({ hasText: "Zinc et Compagnie" });
    await expect(card).toBeVisible();
    await shot(page, `cards-${theme}`);
    await cards
      .getByRole("button", { name: /Zinc et Compagnie/ })
      .last()
      .click();
    await page.getByRole("menuitem", { name: "Received" }).click();
    await expect(
      cards.getByRole("region", { name: /Received/ }).getByText("Zinc et Compagnie"),
    ).toBeVisible();
    await shot(page, `cards-moved-${theme}`);
  });

for (const theme of ["light", "dark"] as const)
  test(`a form adds a row without opening its table, ${theme}`, async ({ page }) => {
    await opened(page, "House repairs", theme);
    await added(page, /^Form/);
    await choose(page, "Table", /Books to read/);
    await shot(page, `form-fields-${theme}`);
    await page.getByRole("dialog").getByRole("button", { name: "Add a widget" }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    const form = tile(page, "form");
    await form.scrollIntoViewIfNeeded();
    const add = form.getByRole("button", { name: "Add", exact: true });
    await expect(add).toBeDisabled();
    await shot(page, `form-${theme}`);
    await form.getByLabel("Title").fill("A walk by the river");
    await form.getByLabel("Pages").fill("120");
    await add.click();
    // Ready for the next one.
    await expect(form.getByText("The row was added.")).toBeVisible();
    await expect(form.getByLabel("Title")).toHaveValue("");
    await shot(page, `form-added-${theme}`);
  });

for (const theme of ["light", "dark"] as const)
  test(`a budget has its gauge and its form, ${theme}`, async ({ page }) => {
    await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
    await page.emulateMedia({ reducedMotion: "reduce", colorScheme: theme });
    await goesAs(page, [], theme);
    await page.goto("./pages/");
    await page.getByRole("button", { name: "New page" }).first().click();
    const window = page.getByRole("dialog");
    await window
      .getByRole("button", { name: /^A budget/ })
      .first()
      .click();
    await window.getByRole("button", { name: /^Create/ }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(tile(page, "values").getByText("67% of", { exact: false })).toBeVisible();
    await expect(tile(page, "chart").first().locator("svg path").first()).toBeVisible();
    await shot(page, `budget-${theme}`);
    const form = tile(page, "form");
    await form.getByLabel("What").fill("Gift");
    await form.getByLabel("Amount").fill("150");
    await form.getByRole("button", { name: "Add", exact: true }).click();
    await expect(tile(page, "table").getByText("Gift")).toBeVisible();
    // What is counted in the table follows at once.
    await expect(tile(page, "values").getByText("77% of", { exact: false })).toBeVisible();
    await shot(page, `budget-added-${theme}`);
    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForTimeout(300);
    await shot(page, `budget-phone-${theme}`);
    await tile(page, "form").scrollIntoViewIfNeeded();
    await shot(page, `budget-phone-form-${theme}`);
  });

test("a number is drawn as a gauge, and an address as a QR code", async ({ page }) => {
  await opened(page, "Garden party");
  await added(page, /^Data/);
  const window = page.getByRole("dialog");
  await window
    .getByLabel(/^What it shows/)
    .first()
    .press("ArrowDown");
  await page.getByRole("option", { name: "Guests" }).first().click();
  await page.keyboard.press("Escape");
  await window.getByRole("switch", { name: /^Draw “Guests” as a gauge/ }).check();
  await window.getByLabel("What it should reach").fill("40");
  await shot(page, "gauge-fields");
  await window.getByRole("button", { name: "Add a widget" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.locator(".page-gauge")).toBeVisible();
  await added(page, /^QR code/);
  await page.getByRole("dialog").getByRole("textbox").first().fill("https://www.openstreetmap.org/");
  await shot(page, "qr-field");
  await page.getByRole("dialog").getByRole("button", { name: "Add a widget" }).click();
  await expect(tile(page, "qr").getByRole("img", { name: "QR code" })).toBeVisible();
  await tile(page, "qr").scrollIntoViewIfNeeded();
  await shot(page, "gauge-and-qr");
});
