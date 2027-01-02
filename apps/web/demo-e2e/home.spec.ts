// The devices of a home on a page (ADR-0306): what they say, what a press does, and what is asked first.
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
const home = (page: Page) => page.locator('[data-testid="page-tile"][data-kind="devices"]');

for (const theme of ["light", "dark"] as const)
  test(`a home is commanded from a page, and what lets somebody in is asked first, ${theme}`, async ({
    page,
  }) => {
    await opened(page, "Each morning", theme);
    const of = (id: string) => home(page).locator(`[data-device="${id}"]`);
    await expect(home(page).getByTestId("home-device")).toHaveCount(8);
    await home(page).scrollIntoViewIfNeeded();
    await expect(of("1/light.living_room")).toContainText("On · 60%");
    await expect(of("1/sensor.garden_temperature")).toContainText(/12\.4\s°C/);
    await shot(page, `home-${theme}`);

    await of("1/light.living_room").getByRole("button").first().click();
    await expect(of("1/light.living_room")).toContainText("Off");
    await of("1/climate.house")
      .getByRole("button", { name: /warmer/i })
      .click();
    await expect(of("1/climate.house")).toContainText(/20\.5\s°C/);

    // A shutter moves at once; the door of the garage and the lock let somebody in.
    await of("1/cover.bedroom")
      .getByRole("button", { name: /^Close/ })
      .click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(of("1/cover.bedroom")).toContainText("Closing");
    await of("1/lock.front_door").getByRole("button").first().click();
    const asked = page.getByRole("dialog");
    await expect(asked).toContainText("Front door");
    await shot(page, `unlock-${theme}`);
    await asked.getByRole("button", { name: "Cancel" }).click();
    await expect(of("1/lock.front_door")).toContainText("Locked");
    await of("1/cover.garage").getByRole("button", { name: /^Open/ }).click();
    await asked.getByRole("button").last().click();
    await expect(of("1/cover.garage")).toContainText("Open");
    await expect(of("1/cover.bedroom")).toContainText("Closed", { timeout: 10_000 });

    await page.setViewportSize({ width: 390, height: 844 });
    await home(page).scrollIntoViewIfNeeded();
    await page.waitForTimeout(250);
    await shot(page, `phone-${theme}`);
  });

for (const theme of ["light", "dark"] as const)
  test(`the devices of a page are chosen among those of the home, ${theme}`, async ({ page }) => {
    await opened(page, "Garden party", theme);
    await page.getByRole("button", { name: "Add a widget" }).click();
    const all = page.getByRole("dialog", { name: "Add a widget" });
    // The name of any system a home is made of finds it.
    const example = page.getByRole("button", { name: "Preview “Connected home”" });
    for (const system of ["hubitat", "home assistant"]) {
      await all.getByRole("searchbox").fill(system);
      await expect(example).toBeVisible();
    }
    await example.click();
    await page.waitForTimeout(300);
    await shot(page, `example-${theme}`);
    await page
      .getByRole("dialog", { name: "Connected home" })
      .getByRole("button", { name: "Close" })
      .last()
      .click();
    await all
      .getByRole("button", { name: /^Connected home/ })
      .first()
      .click();
    const window = page.getByRole("dialog");
    const add = window.getByRole("button", { name: "Add a widget" });
    await expect(add).toBeDisabled();
    await window.getByText("Choose devices").click();
    await shot(page, `choices-${theme}`);
    for (const name of ["Hallway light", "Kitchen window"])
      await page.getByRole("option", { name: new RegExp(name) }).click();
    await window.getByRole("heading").click();
    await shot(page, `fields-${theme}`);
    await add.click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(home(page).getByTestId("home-device")).toHaveCount(2);
    await home(page)
      .getByRole("button", { name: /Hallway light/ })
      .click();
    await expect(home(page).locator('[data-device="1/light.hallway"]')).toContainText("On");
  });
