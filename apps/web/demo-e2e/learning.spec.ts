import { expect, test } from "@playwright/test";
import { open } from "./play";

// What the assistant learned from its requests (ADR-0095), in the demo: one skill waits for the
// person, another is already used.

test("what was learned waits for a decision, then is used @recording", async ({ page }) => {
  await open(page);
  await page.goto("./skills/learned/");
  const dialog = page.getByRole("dialog", { name: "Skills" });
  const waiting = dialog.getByRole("list", { name: "To decide" });
  await expect(waiting.getByRole("listitem")).toHaveCount(1);
  await expect(dialog.getByRole("list", { name: "Learned this week" })).toContainText("project-status");

  await waiting.getByRole("button", { name: /week-at-a-glance/ }).click();
  await expect(dialog.getByText("Bragnan proposed it. Read the steps")).toBeVisible();
  await dialog.getByRole("button", { name: "Approve" }).click();
  // Approved, it says how its requests go: none used it yet.
  await expect(dialog.getByText("No request used it yet.")).toBeVisible();
});

test("a skill shows what changed, and its earlier text comes back @recording", async ({ page }) => {
  await open(page);
  await page.goto("./skills/learned/");
  const dialog = page.getByRole("dialog", { name: "Skills" });
  await dialog.getByRole("button", { name: /project-status/ }).click();
  await expect(dialog.getByText("4 times").first()).toBeVisible();

  await dialog.getByRole("button", { name: /^Revision 2, the one in use/ }).click();
  const changes = dialog.getByRole("group", { name: "What changes" });
  await expect(changes.locator('[data-kind="removed"]')).toContainText("List its open tasks.");
  await expect(changes.locator('[data-kind="added"]')).toContainText("the late ones first");

  await dialog.getByRole("button", { name: /^Revision 1/ }).click();
  await dialog.getByRole("button", { name: "Put this text back" }).click();
  await page
    .getByRole("dialog", { name: "Are you sure?" })
    .getByRole("button", { name: "Put this text back" })
    .click();
  await expect(dialog.getByRole("button", { name: /^Revision 3, the one in use/ })).toBeVisible();
  await expect(dialog.getByRole("textbox", { name: "Steps" })).toHaveValue(/2\. List its open tasks\.\n/);
});
