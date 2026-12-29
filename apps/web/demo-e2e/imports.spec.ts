// What Bragnan already does itself, proposed in an import: ticked before it, or once it is done (ADR-0239).
import { expect, test } from "@playwright/test";
import { done, ID, openImport, waits } from "./importing";

test("what is ticked before an import goes with it", async ({ page }) => {
  const sent = await openImport(page, waits);
  const box = page.getByTestId("import-better");
  await expect(box.getByRole("listitem")).toHaveCount(3);
  const calendar = page.getByTestId("import-better-calendar");
  await expect(calendar).toContainText("Instead of Google Calendar");
  await expect(calendar).toContainText("You will be asked to sign in to Google.");
  // What it advises is ticked, the rest is not.
  await expect(calendar.getByRole("checkbox")).toBeChecked();
  await expect(page.getByTestId("import-better-search").getByRole("checkbox")).not.toBeChecked();
  await calendar.getByRole("checkbox").uncheck();
  await page.getByTestId("import-better-search").getByRole("checkbox").check();
  await page
    .getByRole("button", { name: /^Import/ })
    .last()
    .click();
  await expect.poll(() => sent.length).toBe(1);
  expect(sent[0]!.at).toBe(`/${ID}/run`);
  expect(sent[0]!.body.proposals?.toSorted()).toEqual(["search", "tables"]);
  expect(sent[0]!.body.then).toBeTruthy();
});

test("once it is done, each says what became of it, and more can be asked for", async ({ page }) => {
  const sent = await openImport(page, done);
  await expect(page.getByTestId("import-better-tables")).toContainText("holds the 42 books");
  await expect(page.getByTestId("import-better-tables").getByRole("checkbox")).toHaveCount(0);
  await expect(page.getByTestId("import-better-calendar")).toContainText("Not done");
  await page.getByTestId("import-better-search").getByRole("checkbox").check();
  await page.getByRole("button", { name: "Do what is ticked" }).click();
  await expect.poll(() => sent.length).toBe(1);
  expect(sent[0]!.at).toBe(`/${ID}/ask`);
  expect(sent[0]!.body.proposals).toEqual(["search"]);
});
