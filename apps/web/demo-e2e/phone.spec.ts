// What a finger meets: the sections of a window one after the other, a zoom only when it is asked for.
import { expect, test, type Page } from "@playwright/test";
import layouts from "../../../contracts/layouts.json";

const path = (page: Page) => new URL(page.url()).pathname.replace(/^\/demo/, "").replace(/\/$/, "");

async function go(page: Page, address: string) {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.goto(`./${address}`);
}

test.describe("on a phone", () => {
  test.use({ viewport: { width: 375, height: 812 }, hasTouch: true, isMobile: true });

  test("the settings are a list, then the section that was pressed, and back", async ({ page }) => {
    await go(page, "account");
    const dialog = page.getByRole("dialog");
    const list = dialog.getByRole("navigation", { name: "My Bragnan sections" });
    await expect(list).toBeVisible();
    expect(path(page)).toBe("/account");

    // A word that is inside a section finds it.
    await list.getByRole("searchbox").fill("microphone");
    await expect(list.getByRole("button", { name: "Voice", exact: true })).toBeVisible();
    await expect(list.getByRole("button", { name: "Security", exact: true })).toHaveCount(0);
    await list.getByRole("button", { name: "Voice", exact: true }).tap();
    await expect(list).toHaveCount(0);
    expect(path(page)).toBe("/account/voice");

    // The arrow and the phone's own way back come to the same list.
    await dialog.getByRole("button", { name: "All sections" }).tap();
    await expect(list).toBeVisible();
    expect(path(page)).toBe("/account");
    // Where one was is unfolded; the pages of another entry come with a press on it.
    await expect(list.getByRole("button", { name: "Voice", exact: true })).toBeVisible();
    await list.getByRole("button", { name: /^Security and devices/ }).tap();
    await list.getByRole("button", { name: "Security", exact: true }).tap();
    await expect(list).toHaveCount(0);
    await page.goBack();
    await expect(list).toBeVisible();

    // A link to a section opens it, with the list one press away.
    await page.goto("./admin/domains");
    await expect(dialog.getByRole("button", { name: "All sections" })).toBeVisible();
    expect(path(page)).toBe("/admin/domains");
    await dialog.getByRole("button", { name: "All sections" }).tap();
    await expect(dialog.getByRole("navigation", { name: "Administration sections" })).toBeVisible();
    expect(path(page)).toBe("/admin");
  });

  test("two fingers zoom over an open window, and a field does not zoom by itself", async ({ page }) => {
    await go(page, "account/general");
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByRole("textbox").first()).toBeVisible();
    const kept = (fingers: number) =>
      dialog.locator(".window-bar").evaluate((el, fingers) => {
        const touches = Array.from(
          { length: fingers },
          (_, i) => new Touch({ identifier: i, target: el, clientX: 80 + i * 90, clientY: 20 }),
        );
        const sent = (type: string) => {
          const event = new TouchEvent(type, {
            bubbles: true,
            cancelable: true,
            touches,
            changedTouches: touches,
          });
          el.dispatchEvent(event);
          return !event.defaultPrevented;
        };
        sent("touchstart");
        return sent("touchmove");
      }, fingers);
    expect(await kept(2)).toBe(true);

    // Under 16 px, the browser of an iPhone zooms on the field that is pressed.
    for (const address of ["account/general", "tasks", "memory", ""]) {
      await page.goto(`./${address}`);
      await expect(page.getByRole("textbox").first()).toBeAttached();
      const small = await page.evaluate(() =>
        [...document.querySelectorAll<HTMLElement>("input, textarea, select")]
          .filter((f) => !/^(checkbox|radio|range|color|file|hidden)$/.test((f as HTMLInputElement).type))
          .filter((f) => parseFloat(getComputedStyle(f).fontSize) < 16)
          .map((f) => f.getAttribute("aria-label") ?? f.id),
      );
      expect(small, address).toEqual([]);
    }
  });
});

test("the eye of a menu row goes with the mouse, also after it was pressed", async ({ page }) => {
  await go(page, "");
  const orb = page.locator('[data-guide="sphere"]');
  await expect(orb).toBeAttached();
  await page.locator('[data-guide="avatar"]').click();
  const row = page.locator("[data-menu-row]").first();
  // The first rows are the spaces: the one that is open has an eye too.
  const eye = row.getByRole("menuitemcheckbox");
  await row.hover();
  await expect(eye).toHaveCSS("opacity", "1");
  await eye.click();
  await page.locator("[data-menu-row]").nth(3).hover();
  await expect(eye).toHaveCSS("opacity", "0");
  // The keyboard still finds it.
  await page.keyboard.press("Shift");
  await row.getByRole("menuitem").focus();
  await expect(eye).toHaveCSS("opacity", "1");
});

test("Administration chooses the home screen with the pictures people choose theirs with", async ({
  page,
}) => {
  await go(page, "admin/instance");
  const dialog = page.getByRole("dialog");
  const row = dialog.getByRole("button", { name: "Change: Arrangement of the home screen" });
  await row.click();
  const choice = page.getByTestId("layouts-window");
  await expect(choice.locator(".layout-card:not(.layout-new)")).toHaveCount(layouts.layouts.length);
  await expect(choice.locator(".layout-card[data-current]")).toHaveCount(1);
  // One's own options and screens are in My Bragnan, not here.
  await expect(choice.getByText("Phone", { exact: true })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(choice).toHaveCount(0);
  await expect(row).toBeVisible();
});
