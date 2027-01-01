// The same request launched again (ADR-0199): its message is there once, whether it goes on or is answered anew.
import { expect, test, type Page } from "@playwright/test";
import { answer, ask, REQUEST, sentFrom, started, succeeded } from "./play";

const ME = { features: ["edit_messages", "compare_models"] };
const retried = (page: Page) => page.evaluate(() => (window as unknown as { retried?: number }).retried ?? 0);
const sizes = { phone: { width: 390, height: 844 }, computer: { width: 1440, height: 900 } };

for (const [where, size] of Object.entries(sizes)) {
  test(`one that was answered gets another answer beside the first, on a ${where}`, async ({ page }) => {
    await page.setViewportSize(size);
    const sent = await sentFrom(page);
    await ask(page, [...started, answer("Three days."), succeeded], undefined, undefined, ME);
    const card = page.getByTestId("answer-card");
    await expect(card).toContainText("Three days.");
    await expect(page.getByTestId("message-versions")).toHaveCount(0);

    await card.getByTestId("launch-again").click();
    const versions = page.getByTestId("message-versions");
    await expect(versions).toHaveText(/2\D+2/);
    await expect(card).toContainText("Three days.");
    await expect(page.getByText(REQUEST, { exact: true })).toHaveCount(1);
    expect(await sent()).toHaveLength(1);
    expect(await retried(page)).toBe(1);

    await versions.getByRole("button").first().click();
    await expect(versions).toHaveText(/1\D+2/);
  });

  test(`one that was stopped goes on where it was, on a ${where}`, async ({ page }) => {
    await page.setViewportSize(size);
    const sent = await sentFrom(page);
    await ask(page, [...started, ["run.status", { status: "cancelled" }]], undefined, undefined, ME);
    await page.getByRole("button", { name: "Launch again" }).first().click();
    await expect.poll(() => retried(page)).toBe(1);
    await expect(page.getByTestId("message-versions")).toHaveCount(0);
    await expect(page.getByText(REQUEST, { exact: true })).toHaveCount(1);
    expect(await sent()).toHaveLength(1);
  });
}

test("its menu says what each way does", async ({ page }) => {
  await page.setViewportSize(sizes.computer);
  await ask(page, [...started, ["run.status", { status: "cancelled" }]], undefined, undefined, ME);
  await page.getByRole("button", { name: "Options for this message" }).click();
  await expect(page.getByRole("menuitem", { name: /^Launch again The same request goes on/ })).toBeVisible();
  await expect(
    page.getByRole("menuitem", { name: /^Launch again from the beginning I answer the same message/ }),
  ).toBeVisible();
});
