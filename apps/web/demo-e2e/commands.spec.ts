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
    if (process.env.SKY_SHOTS)
      await page.screenshot({ path: `${process.env.SKY_SHOTS}/commands-${where}.png` });
    // Nothing of the app covers the list, and it stays on the screen.
    const seen = await menu(page).evaluate((list) => {
      const { left, top, width, height } = list.getBoundingClientRect();
      const inside = top >= 0 && left >= 0 && left + width <= innerWidth;
      return inside && list.contains(document.elementFromPoint(left + width / 2, top + height / 2));
    });
    expect(seen).toBe(true);
    if (where === "phone") await expect(page.locator(".demo-pill, .demo-note")).toBeHidden();
    // From the message, the arrows go through the whole list and scroll it.
    await page.keyboard.press("ArrowUp");
    await expect(menu(page).getByRole("option").last()).toHaveAttribute("aria-selected", "true");
    await expect(menu(page).getByRole("option").last()).toBeInViewport({ ratio: 0.9 });
    // So the list takes no place of its own among what Tab goes through. axe accepts that for a field with the role
    // combobox, which one of several lines cannot have.
    const { violations } = await new AxeBuilder({ page })
      .include('[data-guide="composer"]')
      .disableRules("scrollable-region-focusable")
      .analyze();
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

test("a message can be a goal, from the keyboard and from the menu, but not a private one", async ({
  page,
}) => {
  const sent = await sentFrom(page);
  await ask(page, [...started, answer("Three days."), succeeded]);
  await expect(page.getByTestId("answer-card")).toContainText("Three days.");
  await box(page).pressSequentially("/goal Compare ten electric bikes");
  await expect(page.getByTestId("goal-chip")).toBeVisible();
  if (process.env.SKY_SHOTS) await page.screenshot({ path: `${process.env.SKY_SHOTS}/goal-chip.png` });
  // Private, nothing would be kept of it: the choice goes, and the menu says why.
  await page.getByTestId("goal-chip").getByRole("button", { name: "Answer only once" }).click();
  await expect(page.getByTestId("goal-chip")).toBeHidden();
  const plus = page.getByRole("button", { name: "Model, deep research, budget…" });
  await plus.click();
  const goal = page.getByRole("menuitem", { name: /^Goal/ });
  await expect(goal).toContainText("10 turns at most");
  await page.waitForTimeout(400);
  if (process.env.SKY_SHOTS) await page.screenshot({ path: `${process.env.SKY_SHOTS}/goal-menu.png` });
  await goal.click();
  await expect(page.getByTestId("goal-chip")).toBeVisible();
  await box(page).press("Control+Enter");
  await expect.poll(async () => (await sent()).length).toBe(2);
  expect((await sent())[1]).toMatchObject({ text: "Compare ten electric bikes", goal: true });
  await expect(page.getByTestId("goal-chip")).toBeHidden();
  await box(page).pressSequentially("/private");
  await page.keyboard.press("Enter");
  await plus.click();
  await expect(goal).toBeDisabled();
  await expect(goal).toContainText("nothing of it is kept");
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
