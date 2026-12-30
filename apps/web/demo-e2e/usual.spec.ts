// What every request starts with (ADR-0269): seen before a message leaves, taken away for one, and taken away by a command.
import { expect, test, type Page } from "@playwright/test";
import { answer, ask, sentFrom, started, succeeded } from "./play";

const ME = {
  features: ["self_check", "advice"],
  user: { preferences: { usual_thinking: "deep", usual_check: true, usual_minutes: 30 } },
};
const box = (page: Page) => page.getByRole("textbox", { name: "Message Bragnan" });
const send = (page: Page) => page.getByRole("button", { name: "Send", exact: true }).click();
const shot = async (page: Page, name: string) => {
  if (process.env.SKY_SHOTS) await page.screenshot({ path: `${process.env.SKY_SHOTS}/usual-${name}.png` });
};

for (const [where, size] of Object.entries({
  phone: { width: 390, height: 844 },
  computer: { width: 1440, height: 900 },
}))
  test(`the message box shows them, and sends what is left of them, on a ${where}`, async ({ page }) => {
    await page.setViewportSize(size);
    const sent = await sentFrom(page);
    await ask(page, [...started, answer("Three days."), succeeded], undefined, undefined, ME);
    await expect(page.getByTestId("answer-card")).toContainText("Three days.");
    expect((await sent())[0]).toMatchObject({ thinking: "deep", check: true, time_limit_min: 30 });

    // The next one has them again. The cross of one takes it away for that message, and the menu can keep that.
    const thinking = page.getByTestId("thinking-chip");
    await expect(thinking).toBeVisible();
    await shot(page, `chips-${where}`);
    await thinking.getByRole("button").last().click();
    await expect(thinking).toBeHidden();
    await page.getByRole("button", { name: "Model, deep research, budget…" }).click();
    await expect(page.getByRole("menuitem", { name: /Keep for the next ones/ })).toBeVisible();
    await shot(page, `menu-${where}`);
    await page.keyboard.press("Escape");
    await box(page).fill("And in winter?");
    await send(page);
    await expect.poll(async () => (await sent()).length).toBe(2);
    expect((await sent())[1]).toMatchObject({ check: true, time_limit_min: 30 });
    expect((await sent())[1]).not.toMatchObject({ thinking: "deep" });

    // Without any of them.
    await expect(thinking).toBeVisible();
    await box(page).pressSequentially("/plain And in summer?");
    await expect(thinking).toBeHidden();
    await expect(box(page)).toHaveValue("And in summer?");
    await send(page);
    await expect.poll(async () => (await sent()).length).toBe(3);
    const last = (await sent())[2] as Record<string, unknown>;
    expect(last.text).toBe("And in summer?");
    expect([last.thinking ?? null, last.check ?? false, last.time_limit_min ?? null]).toEqual([
      null,
      false,
      null,
    ]);
  });
