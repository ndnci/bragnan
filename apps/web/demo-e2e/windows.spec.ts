// The large windows: their two dots, and the whole screen (LargeWindow.tsx).
import { expect, test, type Page } from "@playwright/test";

const dots = (page: Page) => {
  const window = page.getByRole("dialog");
  return {
    window,
    larger: window.getByRole("button", { name: "Full screen", exact: true }),
    smaller: window.getByRole("button", { name: "Leave full screen", exact: true }),
    close: window.getByRole("button", { name: "Close", exact: true }),
  };
};

async function go(page: Page, address: string) {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.goto(`./${address}`);
  await expect(page.getByRole("dialog")).toBeVisible();
}

test("a window takes the whole screen, and every other one after it, until it is made smaller", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await go(page, "account/general");
  const { window, larger, smaller, close } = dots(page);
  await expect(close).toBeFocused();
  const before = (await window.boundingBox())!;
  expect(before.width).toBe(980);

  await larger.click();
  await expect.poll(() => window.boundingBox()).toEqual({ x: 0, y: 0, width: 1440, height: 900 });
  // The keyboard stays on the button that was pressed.
  await expect(smaller).toBeFocused();

  // Closing is the last one, at the end of the bar.
  const [size, end] = [(await smaller.boundingBox())!, (await close.boundingBox())!];
  expect(end.x).toBeGreaterThan(size.x);
  expect(end.x + end.width).toBeGreaterThan(1440 - 40);

  // The bar is above all the window shows, and a double click on it does what the button does.
  const bar = (await window.locator(".window-bar").boundingBox())!;
  expect(bar).toMatchObject({ x: 0, y: 0, width: 1440 });
  expect((await window.getByText("You, your assistant").boundingBox())!.y).toBeGreaterThan(bar.height);
  await page.mouse.dblclick(400, bar.height / 2);
  await expect.poll(() => window.boundingBox()).toEqual(before);
  await page.mouse.dblclick(before.x + 400, before.y + bar.height / 2);
  await expect.poll(async () => (await window.boundingBox())!.width).toBe(1440);

  await go(page, "memory");
  await expect.poll(async () => (await window.boundingBox())!.width).toBe(1440);
  await smaller.click();
  await expect.poll(() => window.boundingBox()).toEqual(before);
  await close.click();
  await expect(window).toBeHidden();
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 375, height: 812 }, hasTouch: true, isMobile: true });

  test("a window always has the whole screen, and only closes", async ({ page }) => {
    await go(page, "account/general");
    const { window, larger, close } = dots(page);
    await expect.poll(() => window.boundingBox()).toEqual({ x: 0, y: 0, width: 375, height: 812 });
    await expect(larger).toHaveCount(0);
    const room = (await close.boundingBox())!;
    expect(Math.min(room.width, room.height)).toBeGreaterThanOrEqual(40);
    await close.tap();
    await expect(window).toBeHidden();
  });
});
