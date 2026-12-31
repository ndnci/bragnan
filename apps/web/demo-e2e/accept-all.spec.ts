// Everything accepted in a conversation (ADR-0283): the switch of the message box, its label, and the menu of what asks.
import { expect, test, type Page } from "@playwright/test";
import { answer, ask, sentFrom, started, succeeded, type Event } from "./play";

const ME = { features: ["accept_all", "self_check"] };
const more = (page: Page) => page.getByRole("button", { name: "Model, deep research, budget…" }).click();
const box = (page: Page) => page.getByRole("textbox", { name: "Message Bragnan" });
const send = (page: Page) => page.getByRole("button", { name: "Send", exact: true }).click();
const ASKS: Event = [
  "approval.requested",
  {
    approval_id: "a1",
    tool: "mail_send",
    title: "Send an email",
    risk: "sensitive",
    summary: "To Sam Rivera <sam@example.org>\nSubject: Lisbon\n\nThe train leaves at 9:12. See you there!",
    can_remember: true,
    reason: null,
    expires_at: 4_000_000_000,
  },
];

for (const [where, size] of Object.entries({
  phone: { width: 390, height: 844 },
  computer: { width: 1440, height: 900 },
}))
  test(`a switch accepts everything in the conversation, and its label takes it back, on a ${where}`, async ({
    page,
  }) => {
    await page.setViewportSize(size);
    const sent = await sentFrom(page);
    await ask(page, [...started, answer("Three days."), succeeded], undefined, undefined, ME);
    await expect(page.getByTestId("answer-card")).toContainText("Three days.");
    // A new conversation starts without it.
    expect((await sent())[0]).toMatchObject({ accept_all: false });
    const chip = page.getByTestId("accept-chip");
    await expect(chip).toBeHidden();

    await more(page);
    const line = page.getByRole("menuitemcheckbox", { name: /Accept everything/ });
    await expect(line).toHaveAttribute("aria-checked", "false");
    await line.click();
    await expect(chip).toBeVisible();

    // It is the conversation's: what follows says nothing of it, and has it.
    await box(page).fill("And in winter?");
    await send(page);
    await expect.poll(async () => (await sent()).length).toBe(2);
    expect((await sent())[1]).not.toHaveProperty("accept_all");
    await expect(chip).toBeVisible();

    await chip.getByRole("button", { name: "Ask me again" }).click();
    await expect(chip).toBeHidden();
    // From the keyboard too.
    await box(page).pressSequentially("/accept");
    await box(page).press("Enter");
    await expect(chip).toBeVisible();
    await box(page).pressSequentially("/accept off");
    await box(page).press("Enter");
    await expect(chip).toBeHidden();
  });

test("what waits for the person can turn it on", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await ask(page, [...started, ASKS, ["run.status", { status: "waiting_user" }]], undefined, undefined, ME);
  const card = page.getByTestId("approval-card");
  await expect(card).toBeVisible();
  await card.getByRole("button", { name: "For longer" }).click();
  await page.getByRole("menuitem", { name: "In this whole conversation" }).click();
  await expect(page.getByTestId("accept-chip")).toBeVisible();
});
