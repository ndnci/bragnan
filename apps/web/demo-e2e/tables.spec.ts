// cspell:ignore Toits Lumière Bois moreau
// Tables (ADR-0182): their list, their rows, what is changed in them. The rules are the server's, tested in crates/tables.
import { expect, test, type Page } from "@playwright/test";

async function open(page: Page, name: string) {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("./tables/");
  await page.getByRole("dialog").getByRole("button", { name }).click();
  await expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
}

test("a table is found by words, filtered, sorted, and its cells are changed in place", async ({ page }) => {
  await open(page, "Quotes for the house");
  const rows = page.getByTestId("table-row");
  await expect(rows).toHaveCount(6);
  await expect(page.getByTestId("table-rows")).toContainText("6 rows");

  await page.getByLabel("Search", { exact: true }).last().fill("moreau");
  await expect(rows).toHaveCount(1);
  await page.getByLabel("Search", { exact: true }).last().fill("");
  await expect(rows).toHaveCount(6);

  // A press on a header sorts, another turns it round.
  const price = page.getByRole("columnheader", { name: /Price/ });
  await price.getByRole("button", { name: "Price", exact: true }).click();
  await expect(price).toHaveAttribute("aria-sort", "ascending");
  await expect(rows.first()).toContainText("Pierre & Pin");
  await price.getByRole("button", { name: "Price", exact: true }).click();
  await expect(rows.first()).toContainText("Atelier Moreau");

  // Written in its cell; what is computed from it follows.
  await rows
    .first()
    .getByRole("button", { name: /Change Price/ })
    .focus();
  await page.keyboard.press("Enter");
  await page.getByTestId("table-rows").getByRole("textbox", { name: "Price" }).fill("10000");
  await page.keyboard.press("Enter");
  await expect(rows.first()).toContainText("3,000 €");

  // A view keeps its filter.
  await page.getByRole("button", { name: "Waiting for an answer", exact: true }).click();
  await expect(rows).toHaveCount(2);
});

test("a row is added from its name alone, opened, and deleted after a question", async ({ page }) => {
  await open(page, "Quotes for the house");
  const rows = page.getByTestId("table-row");
  const add = page.getByRole("form", { name: "Add a row" });
  await add.getByRole("textbox").fill("Bois et Lumière");
  await add.getByRole("button", { name: "Add", exact: true }).click();
  await expect(rows).toHaveCount(7);

  await page.getByRole("button", { name: "Open Bois et Lumière" }).click();
  const row = page.getByRole("dialog").last();
  await expect(row.getByText("What happened")).toBeVisible();
  await row.getByRole("button", { name: "Delete this row" }).click();
  const sure = page.getByRole("dialog", { name: "Are you sure?" });
  await sure.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(rows).toHaveCount(6);
});

test("on a phone each row is a card", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page, "Quotes for the house");
  await expect(page.getByTestId("table-rows")).toHaveCount(0);
  await expect(page.getByRole("button", { name: /Toits du Sud/ })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBe(0);
});
