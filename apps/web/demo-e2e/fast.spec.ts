// Fast mode (ADR-0286): the switch of the message box, for a message or the request at work, the offer after ten minutes, and
// what a request works with above its question.
import { expect, test, type Page } from "@playwright/test";
import { answer, ask, said, sentFrom, started, succeeded } from "./play";

const ME = { features: ["fast", "self_check", "accept_all"] };
const more = (page: Page) => page.getByRole("button", { name: "Model, deep research, budget…" }).click();
const box = (page: Page) => page.getByRole("textbox", { name: "Message Bragnan" });
const send = (page: Page) => page.getByRole("button", { name: "Send", exact: true }).click();
const line = (page: Page) => page.getByRole("menuitemcheckbox", { name: /Fast mode/ });

for (const [where, size] of Object.entries({
  phone: { width: 390, height: 844 },
  computer: { width: 1440, height: 900 },
}))
  test(`a message leaves in fast mode, which its question says, on a ${where}`, async ({ page }) => {
    await page.setViewportSize(size);
    const sent = await sentFrom(page);
    await ask(page, [...started, answer("Three days."), succeeded], undefined, undefined, ME);
    await expect(page.getByTestId("answer-card")).toContainText("Three days.");
    expect((await sent())[0]).not.toHaveProperty("fast", true);
    await expect(page.getByTestId("marks")).toBeHidden();

    // What takes time goes away with it, and the other way round.
    const chip = page.getByTestId("fast-chip");
    await more(page);
    await page.getByRole("menuitem", { name: /^Deep research/ }).click();
    await more(page);
    await expect(line(page)).toHaveAttribute("aria-checked", "false");
    await line(page).click();
    await expect(chip).toBeVisible();
    await box(page).fill("And in winter?");
    await send(page);
    await expect.poll(async () => (await sent()).length).toBe(2);
    expect((await sent())[1]).toMatchObject({ fast: true });
    expect((await sent())[1]).not.toHaveProperty("research", true);
    await expect(page.getByTestId("marks").getByText("Fast mode", { exact: true })).toBeVisible();

    // It is the message's: the next one takes the time it needs.
    await expect(chip).toBeHidden();
    await box(page).pressSequentially("/fast");
    await box(page).press("Enter");
    await expect(chip).toBeVisible();
    await chip.getByRole("button", { name: "Take the time it needs" }).click();
    await expect(chip).toBeHidden();
  });

test("the request at work is asked for a fast answer, and given its time back", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await ask(page, started, undefined, undefined, ME);
  await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  await more(page);
  await expect(line(page)).toContainText("Bragnan answers as soon as it can");
  await line(page).click();
  const chip = page.getByTestId("fast-chip");
  await expect(chip).toBeVisible();
  await expect(page.getByTestId("marks").getByText("Fast mode", { exact: true })).toBeVisible();
  await chip.getByRole("button", { name: "Take the time it needs" }).click();
  await expect(chip).toBeHidden();
  await expect(page.getByTestId("marks")).toBeHidden();
});

test("it is offered to a request that has worked for more than ten minutes", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await said(page, { run: { status: "running", worked_min: 12 } });
  await ask(page, started, undefined, undefined, ME);
  const offer = page.getByTestId("fast-offer");
  await expect(offer).toContainText("12 minutes");
  await offer.getByRole("button", { name: "Answer in fast mode" }).click();
  await expect(offer).toBeHidden();
  await expect(page.getByTestId("marks").getByText("Fast mode", { exact: true })).toBeVisible();
});

test("an administrator who turned it off leaves nothing of it", async ({ page }) => {
  await said(page, { run: { status: "running", worked_min: 12 } });
  await ask(page, started, undefined, undefined, { features: ["self_check"] });
  await more(page);
  await expect(page.getByRole("menuitem", { name: /^Deep research/ })).toBeVisible();
  await expect(line(page)).toBeHidden();
  await expect(page.getByTestId("fast-offer")).toBeHidden();
});
