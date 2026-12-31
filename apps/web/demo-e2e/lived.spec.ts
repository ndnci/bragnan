import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { open } from "./play";

// What waits in the demo's inbox, and its files (screenshots/lived.ts): everything there can be used.

test("the inbox asks before it removes tasks, and reminds @recording", async ({ page }) => {
  await open(page);
  // Two tasks to remove, two reminders to read.
  await expect(page.locator('[data-guide="inbox"]')).toHaveAccessibleName(/4/);
  await page.locator('[data-guide="inbox"]').click();
  const card = page.getByTestId("approval-card");
  await expect(card).toContainText("Delete a task");
  await expect(card).toContainText("Order seeds for spring");
  await expect(card).toContainText("Pay the electricity bill");
  await card.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(card).toHaveCount(0);

  await page.getByRole("button", { name: "Open Reminders" }).click();
  await expect(page.getByText("Take the books back to the library")).toBeVisible();
  await page.getByRole("button", { name: "Mark read" }).click();
  await expect(page.locator('[data-guide="inbox"]')).toHaveAccessibleName(/1/);

  // What was allowed is done.
  await page.keyboard.press("Escape");
  await page.locator('[data-guide="sphere"]').click();
  await page.locator('[data-guide="menu.tasks"]').click();
  const tasks = page.getByRole("dialog", { name: "Tasks" });
  await tasks.getByText("Board", { exact: true }).click();
  await expect(tasks.getByText("Renew the passport")).toBeVisible();
  await expect(tasks.getByText("Order seeds for spring")).toHaveCount(0);
});

test("a choice in a menu of the inbox counts, however long the press @recording", async ({ page }) => {
  await open(page);
  await page.locator('[data-guide="inbox"]').click();
  const card = page.getByTestId("approval-card");
  await card.getByRole("button", { name: "For longer" }).click();
  const hour = page
    .getByTestId("approval-longer")
    .getByRole("menuitem", { name: /^For an hour/ })
    .first();
  await expect(hour).toBeVisible();
  await hour.hover();
  await page.mouse.down();
  // Longer than the inbox takes to go away: the menu went with it, and the answer was lost.
  await page.waitForTimeout(600);
  await expect(card).toBeVisible();
  await page.mouse.up();
  await expect(card).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Inbox" })).toBeVisible();
  // Pressing beside it still closes it.
  await page.mouse.click(20, 300);
  await expect(page.getByRole("heading", { name: "Inbox" })).toHaveCount(0);
});

test("the files open, are written in and are saved on the computer @recording", async ({ page }) => {
  const sent: string[] = [];
  page.on("request", (r) => r.url().includes("/api/") && sent.push(r.url()));
  await open(page);
  await page.goto("./files/");
  const dialog = page.getByRole("dialog", { name: "Files" });
  await dialog.getByRole("option", { name: "Trip to Lisbon" }).dblclick();
  await expect(dialog.getByRole("option", { name: "Lisbon, day by day.md" })).toBeVisible();
  await dialog.getByRole("option", { name: "Packing list.md" }).dblclick();
  await expect(dialog.getByRole("region", { name: "Preview" })).toContainText("Good walking shoes.");

  const saving = page.waitForEvent("download");
  await dialog.getByRole("link", { name: "Download" }).first().click();
  const saved = await saving;
  expect(saved.suggestedFilename()).toBe("Packing list.md");
  expect(readFileSync(await saved.path(), "utf8")).toContain("# Packing list");

  await dialog.getByRole("button", { name: "Edit", exact: true }).click();
  await dialog.getByRole("textbox", { name: "Text of Packing list.md" }).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type(" An umbrella.");
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText("Saved as version 2")).toBeVisible();
  await dialog.getByRole("button", { name: "Back to the file" }).click();
  await expect(dialog.getByRole("region", { name: "Preview" })).toContainText("An umbrella.");
  expect(sent).toEqual([]);
});
