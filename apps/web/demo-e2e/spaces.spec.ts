// The conversations of a shared space (ADR-0271): who reads a message is said before it is sent, on the home screen too.
import { expect, test, type Page } from "@playwright/test";

/** To look at it, with a folder in SKY_SHOTS. */
const shot = async (page: Page, name: string) => {
  const at = process.env.SKY_SHOTS;
  if (at) await page.screenshot({ path: `${at}/${name}.png` });
};

async function open(page: Page, at: string) {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(at);
}

const threads = (page: Page) => page.getByTestId("space-thread");
const lines = (page: Page) => page.getByTestId("space-said");
const box = (page: Page) => page.getByRole("textbox", { name: "Message Bragnan" }).last();

test("a member reads what the others asked, and goes on with it", async ({ page }) => {
  await open(page, "./spaces/");
  await expect(threads(page)).toHaveCount(3);
  await shot(page, "spaces-wide");
  await threads(page).first().click();
  await expect(lines(page)).toHaveCount(3);
  await expect(page.getByTestId("audience-chip").last()).toHaveText("Everybody in Our house");
  // It opens at its end, not at what was said first.
  await expect(lines(page).last().locator(".answer-text").first()).toBeInViewport();
  await expect(page.getByRole("button", { name: "Back to the conversations" })).toBeInViewport();
  await shot(page, "space-thread-wide");
  await box(page).fill("Who has the keys?");
  await box(page).press("Control+Enter");
  await expect(lines(page)).toHaveCount(4);
  await expect(lines(page).last()).toContainText("Who has the keys?");
  // Over, it can be gone on with.
  await expect(lines(page).last().locator(".answer-text").first()).toBeVisible({ timeout: 15_000 });
  await page.getByRole("button", { name: "Back to the conversations" }).click();
  await expect(threads(page).first()).toContainText("Who has the keys?");
});

test("a conversation is deleted for everybody after a question", async ({ page }) => {
  await open(page, "./spaces/");
  await threads(page).last().click();
  await page.getByRole("button", { name: "Delete the conversation" }).click();
  const question = page.getByRole("dialog", { name: /for everybody\?/ });
  await question.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(threads(page)).toHaveCount(2);
});

test("the automations of a space say whose they are, and who runs it pauses them", async ({ page }) => {
  await open(page, "./spaces/");
  await page.getByRole("tab", { name: "Automations" }).click();
  const lines = page.getByTestId("space-automation");
  await expect(lines).toHaveCount(2);
  await shot(page, "space-automations-wide");
  // In their own morning brief, or not; one that comes after the brief cannot be.
  await lines.first().getByRole("button", { name: "In my brief" }).click();
  await expect(lines.first().getByRole("button", { name: "Not in my brief" })).toBeVisible();
  await expect(lines.last().getByRole("button", { name: "Not in my brief" })).toBeDisabled();
  // For this person alone, without opening the conversation.
  await lines.last().getByRole("button", { name: "Tells me" }).click();
  await expect(lines.last().getByRole("button", { name: "Does not tell me" })).toBeVisible();
  await lines.last().getByRole("button", { name: "Pause" }).click();
  const question = page.getByRole("dialog", { name: "Pause “Bins to take out”?" });
  await question.getByRole("button", { name: "Pause", exact: true }).click();
  await expect(lines.last()).toContainText("Paused");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot(page, "space-automations-phone");
  await page.setViewportSize({ width: 1280, height: 800 });
  await lines.first().getByRole("button", { name: "Its answers" }).click();
  await expect(page.getByTestId("space-said")).toContainText("The menu of the week, made by Alex");
  await shot(page, "space-automatic-wide");
  await page.goBack();
  await page.getByRole("button", { name: "New automation for this space" }).click();
  await expect(page.getByText("Who reads the answer?")).toBeVisible();
  await shot(page, "space-automation-new");
});

test("the home screen writes for the person alone until they choose the space", async ({ page }) => {
  await open(page, "./");
  await expect(page.getByTestId("audience-chip")).toHaveCount(0);
  await page.getByRole("button", { name: /Alex/ }).first().click();
  await page.getByRole("menuitem", { name: /^Space: / }).click();
  await page.getByRole("option", { name: "Our house", exact: true }).click();
  await page.keyboard.press("Escape");
  const chip = page.getByTestId("audience-chip");
  await expect(chip).toHaveText("Only me");
  await chip.click();
  await shot(page, "space-audience");
  await page.getByRole("menuitemradio", { name: /Everybody in Our house/ }).click();
  await expect(chip).toHaveText("Everybody in Our house");
  await box(page).fill("What do we eat on Sunday?");
  await box(page).press("Control+Enter");
  await expect(lines(page).last()).toContainText("What do we eat on Sunday?");
});

test("the settings of a space say who is in it and which pages it sees", async ({ page }) => {
  await open(page, "./spaces/");
  await page.getByRole("tab", { name: "Settings of the space" }).click();
  await expect(page.getByRole("list", { name: "Members of Our house" }).getByRole("listitem")).toHaveCount(3);
  await expect(page.getByRole("list", { name: "Pages of this space" })).toContainText("House repairs");
  await shot(page, "space-settings-wide");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot(page, "space-settings-phone");
});

for (const scheme of ["dark", "light"] as const)
  test(`a phone shows it, ${scheme}`, async ({ page }) => {
    // The recorded account has a theme of its own.
    await page.route("**/demo-data.json", async (route) => {
      const response = await route.fetch();
      const body = (await response.text()).replaceAll(/(theme\\?":\\?")\w+/g, `$1${scheme}`);
      await route.fulfill({ response, body });
    });
    await page.setViewportSize({ width: 390, height: 844 });
    await open(page, "./spaces/");
    await page.getByRole("dialog").getByRole("button", { name: "Conversations" }).click();
    await expect(threads(page)).toHaveCount(3);
    await shot(page, `spaces-phone-${scheme}`);
    await threads(page).first().click();
    await expect(lines(page)).toHaveCount(3);
    await shot(page, `space-thread-phone-${scheme}`);
  });
