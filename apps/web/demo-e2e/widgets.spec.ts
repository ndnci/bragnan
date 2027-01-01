// The window that adds a widget to a page (ADR-0298): its sections, and an example of each widget before it is there.
import { expect, test, type Page } from "@playwright/test";
import { goesAs } from "./play";

/** Only to look at it: where the pictures go, when they are asked for. */
const SHOTS = process.env.SKY_SHOTS;
const shot = (page: Page, name: string) =>
  SHOTS ? page.screenshot({ path: `${SHOTS}/${name}.png`, animations: "disabled" }) : undefined;

async function opened(page: Page, theme: "light" | "dark" = "light") {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.emulateMedia({ reducedMotion: "reduce", colorScheme: theme });
  await goesAs(page, [], theme);
  await page.goto("./pages/");
  await page
    .getByTestId("page-card")
    .filter({ hasText: "House repairs" })
    .getByRole("button")
    .first()
    .click();
  await page.getByRole("button", { name: "Add a widget" }).click();
  const window = page.getByRole("dialog", { name: "Add a widget" });
  await expect(window.getByRole("heading", { level: 3 })).not.toHaveCount(0);
  return window;
}

test("widgets are found by section, and seen before they are added", async ({ page }) => {
  const window = await opened(page);
  await expect(window.getByRole("heading", { level: 3 }).first()).toHaveText("What you have");
  const places = window.getByRole("region", { name: "Time and places" });
  await expect(places.getByRole("button", { name: /^Clock/ })).toBeVisible();
  await expect(places.getByRole("button", { name: /^Note/ })).toHaveCount(0);
  await shot(page, "window-light");

  // Under the pointer, the widget itself with an example; the pointer can go to it.
  const chart = window.getByRole("button", { name: /^Chart/ });
  await chart.hover();
  const preview = page.getByTestId("tile-preview");
  await expect(preview.getByText("Example", { exact: true })).toBeVisible();
  await expect(preview.locator("svg path").first()).toBeVisible();
  await shot(page, "hover-chart-light");
  // Whole on a small screen too.
  await page.setViewportSize({ width: 1100, height: 760 });
  await page.mouse.move(2, 2);
  await expect(preview).toHaveCount(0);
  await chart.hover();
  await expect(preview).toBeVisible();
  await expect
    .poll(async () => {
      const at = (await preview.boundingBox())!;
      return at.x >= 0 && at.y >= 0 && at.x + at.width <= 1100 && at.y + at.height <= 760;
    })
    .toBe(true);
  await shot(page, "hover-chart-small");
  await preview.getByRole("button", { name: "Full screen" }).click();
  const large = page.getByRole("dialog", { name: /^Chart/ });
  await expect(large.getByText("This is how the widget looks")).toBeVisible();
  // Escape closes the example, and leaves the window where it was.
  await page.keyboard.press("Escape");
  await expect(large).toHaveCount(0);
  await expect(window).toBeVisible();

  // A search keeps only the sections that have something.
  await window.getByRole("searchbox").fill("countdown");
  await expect(window.getByRole("heading", { level: 3 })).toHaveCount(1);
  await window.getByRole("searchbox").fill("");

  // What is tried in an example changes nothing, and the widget is added from there.
  await window.getByRole("button", { name: "Preview “Month”" }).click();
  await page
    .getByRole("dialog", { name: /^Month/ })
    .getByRole("button", { name: "Add a widget" })
    .click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.locator('[data-testid="page-tile"][data-kind="month"]')).toBeVisible();
});

for (const theme of ["light", "dark"] as const)
  test(`every widget has an example that is whole, ${theme}`, async ({ page }) => {
    test.setTimeout(240_000);
    const wrong: string[] = [];
    page.on("pageerror", (e) => wrong.push(e.message));
    const window = await opened(page, theme);
    const eyes = window.getByRole("button", { name: /^Preview “/ });
    const count = await eyes.count();
    expect(count).toBeGreaterThan(35);
    for (let i = 0; i < count; i++) {
      const name = (await eyes.nth(i).getAttribute("aria-label"))!.slice("Preview “".length, -1);
      await eyes.nth(i).click();
      const large = page.getByRole("dialog").filter({ hasText: "This is how the widget looks" });
      const tile = large.locator(".page-tile");
      await expect(tile).toBeVisible();
      // Nothing waits for a server: there is none behind an example.
      await expect(tile.locator(".mantine-Skeleton-root"), name).toHaveCount(0);
      await expect(tile.locator(".mantine-Alert-root"), name).toHaveCount(0);
      const pictures = () =>
        tile.locator("img").evaluateAll((all) => all.every((i) => (i as HTMLImageElement).naturalWidth > 0));
      await expect.poll(pictures, name).toBe(true);
      if (SHOTS) {
        await page.waitForTimeout(250);
        await tile.screenshot({ path: `${SHOTS}/kind-${theme}-${String(i).padStart(2, "0")}-${name}.png` });
      }
      await large.getByRole("button", { name: "Close" }).last().click();
      await expect(large).toHaveCount(0);
    }
    expect(wrong).toEqual([]);
  });

test("a clock has a symbol before the time when somebody wants one", async ({ page }) => {
  const window = await opened(page);
  await window.getByRole("button", { name: /^Timer/ }).click();
  const form = page.getByRole("dialog", { name: "Timer" });
  await form.getByRole("switch", { name: "Show a symbol" }).check();
  await form.getByRole("radio", { name: "Coffee" }).click();
  await shot(page, "symbol-form");
  await form.getByRole("button", { name: "Add a widget" }).click();
  const timer = page.locator('[data-testid="page-tile"][data-kind="timer"]');
  await expect(timer.locator(".page-clock-symbol svg")).toBeVisible();
  await expect(timer.getByRole("timer")).toHaveText("25:00");
  await timer.scrollIntoViewIfNeeded();
  await shot(page, "symbol-page");
});

test("on a phone, a button shows the example", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const window = await opened(page);
  await shot(page, "phone-window");
  await window.getByRole("button", { name: "Preview “Weather”" }).click();
  await expect(page.getByRole("dialog", { name: /^Weather/ }).getByText("Porto")).toBeVisible();
  await shot(page, "phone-weather");
});
