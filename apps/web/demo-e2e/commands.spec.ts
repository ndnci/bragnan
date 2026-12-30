// A message that begins with a slash: the commands, from the keyboard and with the pointer (ADR-0255).
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import { answer, ask, open, sentFrom, started, succeeded } from "./play";

const box = (page: Page) => page.getByRole("textbox", { name: "Message Bragnan" });
const menu = (page: Page) => page.getByRole("listbox", { name: "Commands" });

for (const [where, size] of Object.entries({
  phone: { width: 390, height: 844 },
  computer: { width: 1440, height: 900 },
}))
  test(`they can be read on a ${where}`, async ({ page }) => {
    await page.setViewportSize(size);
    await open(page);
    await box(page).pressSequentially("/");
    await expect(menu(page)).toBeVisible();
    await page.waitForTimeout(800);
    if (process.env.SKY_SHOTS) await page.screenshot({ path: `${process.env.SKY_SHOTS}/commands-${where}.png` });
    // Nothing of the app covers the list, and it stays on the screen.
    const seen = await menu(page).evaluate((list) => {
      const { left, top, width, height } = list.getBoundingClientRect();
      const inside = top >= 0 && left >= 0 && left + width <= innerWidth;
      return inside && list.contains(document.elementFromPoint(left + width / 2, top + height / 2));
    });
    expect(seen).toBe(true);
    const { violations } = await new AxeBuilder({ page }).include('[data-guide="composer"]').analyze();
    expect(violations.map((v) => v.id)).toEqual([]);
  });

test("one is chosen with the keyboard, and what is typed after it is the message", async ({ page }) => {
  const sent = await sentFrom(page);
  await ask(page, [...started, answer("Three days."), succeeded]);
  await expect(page.getByTestId("answer-card")).toContainText("Three days.");
  await box(page).pressSequentially("/urg");
  await expect(menu(page).getByRole("option")).toHaveCount(1);
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("urgent-chip")).toBeVisible();
  await expect(box(page)).toHaveValue("");
  await expect(box(page)).toBeFocused();
  // The arrows go down the list, then a space uses a command as well.
  await box(page).pressSequentially("/private");
  await page.keyboard.press("ArrowDown");
  await expect(menu(page).getByRole("option", { selected: true })).toContainText("without memory");
  await page.keyboard.press("Tab");
  await expect(page.getByTestId("private-chip")).toBeVisible();
  await box(page).pressSequentially("Compare these two");
  await page.keyboard.press("Control+Enter");
  await expect.poll(async () => (await sent()).length).toBe(2);
  expect((await sent())[1]).toMatchObject({ text: "Compare these two", urgent: true, private: "blank" });
});

test("a path is a message, and Escape keeps the words as they are", async ({ page }) => {
  await open(page);
  await box(page).pressSequentially("/etc/hosts is odd");
  await expect(menu(page)).toBeHidden();
  await expect(box(page)).toHaveValue("/etc/hosts is odd");
  await box(page).fill("/urgent");
  await expect(menu(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(menu(page)).toBeHidden();
  await expect(box(page)).toHaveValue("/urgent");
});
