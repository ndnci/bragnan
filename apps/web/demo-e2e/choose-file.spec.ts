// A file is chosen in the explorer of Files wherever one is asked for (ADR-0300).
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

async function pictureWidget(page: Page, theme: "light" | "dark" = "light") {
  await at(page, "./pages/", theme);
  await page.getByTestId("page-card").filter({ hasText: "My day" }).getByRole("button").first().click();
  await page.getByRole("button", { name: "Add a widget" }).first().click();
  await page
    .getByRole("dialog", { name: "Add a widget" })
    .getByRole("button", { name: /^Picture/ })
    .click();
  return page.getByRole("dialog", { name: "Picture" });
}

for (const theme of ["light", "dark"] as const)
  test(`a picture is chosen by going through the folders, ${theme}`, async ({ page }) => {
    const options = await pictureWidget(page, theme);
    const field = options.getByRole("button", { name: "Picture", exact: true });
    await shot(page, `field-${theme}`);
    await field.click();
    const files = page.getByRole("dialog", { name: "Choose a file" });
    const choose = files.getByRole("button", { name: "Choose", exact: true });
    await expect(choose).toBeDisabled();
    await expect(files.getByRole("listbox", { name: "Files" })).toBeVisible();
    await shot(page, `picture-${theme}`);

    // A folder opens; what is not a picture is there, and cannot be chosen.
    await files.getByRole("option", { name: "Trip to Lisbon" }).dblclick();
    const other = files.locator('[role="option"][aria-disabled="true"]').first();
    await expect(other).toBeVisible();
    // As a hand does it: Playwright waits for what is off to be on.
    await other.click({ force: true });
    await expect(choose).toBeDisabled();

    await shot(page, `picture-inside-${theme}`);
    await files.getByRole("button", { name: "Cancel" }).click();
    await expect(files).toBeHidden();
    await expect(field).toContainText("Choose a picture");
  });

test("on a phone, the window is the whole screen", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const options = await pictureWidget(page);
  await options.getByRole("button", { name: "Picture", exact: true }).click();
  const files = page.getByRole("dialog", { name: "Choose a file" });
  await expect(files.getByRole("listbox", { name: "Files" })).toBeVisible();
  await shot(page, "phone-picture");
  const choose = files.getByRole("button", { name: "Choose", exact: true });
  await expect(choose).toBeInViewport({ ratio: 1 });
  const wide = await files.evaluate((d) => d.scrollWidth > d.clientWidth);
  expect(wide).toBe(false);
});

test("moving opens the same window, and a folder does not go into itself", async ({ page }) => {
  await at(page, "./files/");
  const explorer = page.getByTestId("explorer").first();
  const trip = explorer.getByRole("option", { name: "Trip to Lisbon" });
  await trip.click();
  await explorer.getByRole("button", { name: "Move to…" }).click();
  const where = page.getByTestId("choose-file");
  const itself = where.getByRole("option", { name: "Trip to Lisbon" });
  await expect(itself).toHaveAttribute("aria-disabled", "true");
  await shot(page, "move");
  await itself.dblclick({ force: true });
  await expect(itself).toBeVisible();

  // A folder that is missing is made there, and is where it goes.
  await where.getByRole("button", { name: "New", exact: true }).click();
  await page.getByRole("menuitem", { name: "New folder" }).click();
  const made = page.getByRole("dialog", { name: "New folder" });
  await made.getByLabel("Folder name").fill("Holidays");
  await made.getByRole("button", { name: "Create" }).click();
  await expect(made).toBeHidden();
  await expect(where).toContainText("Holidays");
  await shot(page, "move-made");
  await page.getByRole("button", { name: "Move here" }).click();
  await expect(where).toBeHidden();
  await expect(trip).toBeHidden();
});

test("an import takes a file of this computer, or one that is in Bragnan already", async ({ page }) => {
  await at(page, "./account/");
  await page.getByRole("button", { name: "Change picture" }).click();
  await page.getByRole("button", { name: "Upload a photo" }).click();
  await shot(page, "give");
  await expect(page.getByRole("menuitem", { name: "From this computer" })).toBeVisible();
  await page.getByRole("menuitem", { name: "From your files" }).click();
  const files = page.getByRole("dialog", { name: "Choose a file" });
  await expect(files.getByRole("listbox", { name: "Files" })).toBeVisible();
  // It is only read: nothing is sent to Files from here.
  await expect(files.getByRole("button", { name: "Upload" })).toHaveCount(0);
  await shot(page, "give-files");
});
