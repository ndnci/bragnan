// The homes of the demo (ADR-0309): rooms, a press, an arrangement, and who opens them.
import { expect, test, type Page } from "@playwright/test";
import { open } from "./play";

/** Only to look at it: where the pictures go, when they are asked for. */
const SHOTS = process.env.SKY_SHOTS;
const shot = (page: Page, name: string) =>
  SHOTS ? page.screenshot({ path: `${SHOTS}/${name}.png`, animations: "disabled" }) : undefined;

for (const theme of ["light", "dark"] as const)
  test(`a home is seen, commanded and arranged, ${theme}`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce", colorScheme: theme });
    await page.route("**/demo-data.json", async (route) => {
      const response = await route.fetch();
      const body = (await response.text()).replaceAll(/(theme\\?":\\?")\w+/g, `$1${theme}`);
      await route.fulfill({ response, body });
    });
    await open(page);
    await page.getByRole("button", { name: "Open menu" }).click();
    await shot(page, `home-menu-${theme}`);
    await page.getByRole("menuitem", { name: "Home", exact: true }).click();

    const panel = page.getByRole("dialog");
    const device = (id: string) => panel.locator(`[data-device="${id}"]`);
    await expect(panel.getByRole("heading", { name: "Living room" })).toBeVisible();
    await shot(page, `home-${theme}`);

    await device("1/light.hallway").getByRole("button", { name: "Turn on Hallway light" }).click();
    await expect(device("1/light.hallway")).toContainText("On");

    await panel
      .getByRole("region", { name: "Kitchen" })
      .getByRole("button", { name: "1 other sensor" })
      .click();
    await expect(panel.getByText("Battery of the window")).toBeVisible();

    await panel.getByRole("button", { name: "Arrange", exact: true }).click();
    await shot(page, `home-arrange-${theme}`);
    await panel.getByRole("button", { name: "Arrange Hallway light" }).click();
    const form = page.getByRole("dialog", { name: "Hallway light" });
    await form.getByLabel("Name").fill("Entrance");
    await shot(page, `home-device-${theme}`);
    await form.getByRole("button", { name: "Save" }).click();
    await panel.getByRole("button", { name: "Done", exact: true }).click();
    await expect(device("1/light.hallway")).toContainText("Entrance");

    await panel.getByRole("button", { name: "Settings", exact: true }).click();
    const settings = page.getByRole("dialog", { name: "Settings of “Our house”" });
    await expect(settings.getByText("Garden shed")).toBeVisible();
    await shot(page, `home-systems-${theme}`);
    await settings.getByRole("tab", { name: "People" }).click();
    await expect(settings.getByText("Nora", { exact: false }).first()).toBeVisible();
    await shot(page, `home-people-${theme}`);
    await settings.getByRole("tab", { name: "This home" }).click();
    await shot(page, `home-this-${theme}`);
    await settings.getByRole("tab", { name: "Systems" }).click();
    await settings.getByRole("button", { name: "Connect a system" }).click();
    await shot(page, `home-connect-${theme}`);
    await page.getByRole("button", { name: /Its address, and a key/ }).click();
    await expect(page.getByRole("dialog", { name: "Connect Home Assistant" })).toBeVisible();
    await shot(page, `home-key-${theme}`);
    await page.getByRole("button", { name: "Cancel" }).click();
    await page.keyboard.press("Escape");

    await page.setViewportSize({ width: 390, height: 844 });
    await shot(page, `home-phone-${theme}`);
    await panel.getByRole("button", { name: "Settings", exact: true }).click();
    await shot(page, `home-phone-settings-${theme}`);
  });

test("every place of the menu fits around the sphere in a low window", async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 720 });
  await page.emulateMedia({ reducedMotion: "reduce" });
  await open(page);
  await page.getByRole("button", { name: "Open menu" }).click();
  const places = page.getByRole("menuitem");
  await expect(places).toHaveCount(15);
  await page.waitForTimeout(600);
  await shot(page, "menu-low");
  // What is seen of each place: its symbol and its name, without the room a line keeps around its letters.
  const over = await places.evaluateAll((all) => {
    const seen = all.flatMap((one, place) =>
      [...one.children].map((part) => ({ place, box: part.getBoundingClientRect() })),
    );
    return seen.flatMap(({ place, box: a }, i) =>
      seen
        .slice(i + 1)
        .filter((o) => o.place !== place)
        .filter(
          ({ box: b }) =>
            a.left + 2 < b.right && b.left + 2 < a.right && a.top + 2 < b.bottom && b.top + 2 < a.bottom,
        )
        .map((o) => `${all[place]!.textContent} and ${all[o.place]!.textContent}`),
    );
  });
  expect(over).toEqual([]);
});

for (const theme of ["light", "dark"] as const)
  test(`each system of a home says where its key is, ${theme}`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce", colorScheme: theme });
    await page.route("**/demo-data.json", async (route) => {
      const response = await route.fetch();
      const data = JSON.parse((await response.text()).replaceAll(/(theme\\?":\\?")\w+/g, `$1${theme}`));
      // The recording may be older than these systems: they are asked for as Home Assistant is.
      for (const { responses } of Object.values<{ responses: Record<string, { body: string }> }>(
        data.accounts,
      )) {
        const listed = responses["GET /api/v1/apis/services"];
        if (!listed) continue;
        const all = JSON.parse(listed.body) as { id: string; name: string }[];
        const first = all.find((s) => s.id === "homeassistant")!;
        const names = { openhab: "openHAB", jeedom: "Jeedom", homey: "Homey", hubitat: "Hubitat" };
        for (const [id, name] of Object.entries(names))
          if (!all.some((s) => s.id === id)) all.push({ ...first, id, name });
        listed.body = JSON.stringify(all);
      }
      await route.fulfill({ response, json: data });
    });
    await open(page);
    await page.getByRole("button", { name: "Open menu" }).click();
    await page.getByRole("menuitem", { name: "Home", exact: true }).click();
    const panel = page.getByRole("dialog");
    await panel.getByRole("button", { name: "Settings", exact: true }).click();
    const settings = page.getByRole("dialog", { name: "Settings of “Our house”" });
    await settings.getByRole("button", { name: "Connect a system" }).click();
    for (const name of ["Home Assistant", "openHAB", "Jeedom", "Homey", "Hubitat"])
      await expect(page.getByRole("button", { name: new RegExp(`^${name}`) })).toBeVisible();
    await shot(page, `home-systems-all-${theme}`);
    await page.setViewportSize({ width: 390, height: 844 });
    await shot(page, `home-systems-phone-${theme}`);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.getByRole("button", { name: /^Hubitat/ }).click();
    const form = page.getByRole("dialog", { name: "Connect Hubitat" });
    await expect(form.getByText("Add the Maker API app there", { exact: false })).toBeVisible();
    await shot(page, `home-hubitat-${theme}`);
  });
