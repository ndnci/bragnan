import { expect, test, type Page } from "@playwright/test";
import { open } from "./play";

// The cards of the requests (ADR-0094): several at once, one per topic, from each to its answer.

const cards = (page: Page) => page.getByTestId("request-card");
const card = (page: Page, title: string) => cards(page).filter({ hasText: title });
const composer = (page: Page) => page.getByRole("textbox", { name: "Message Bragnan" });

async function ask(page: Page, text: string) {
  await composer(page).fill(text);
  await page.getByRole("button", { name: "Send", exact: true }).click();
}

test("several requests go on at once, each one a click away", async ({ page }) => {
  test.setTimeout(120_000);
  await open(page);
  const rail = page.getByTestId("request-rail");
  await expect(rail).toBeVisible();
  await expect(card(page, "Trip to Lisbon")).toBeVisible();

  // One on its way, then another: the first does not hold the second back.
  await ask(page, "Compare two bicycles");
  await page.getByRole("button", { name: "New conversation" }).click();
  await expect(page.getByTestId("run-stages")).toHaveCount(0);
  await ask(page, "Find a name for the boat");
  await expect(card(page, "Find a name for the boat")).toHaveAttribute("aria-current", "true");
  // The latest first.
  await expect(cards(page).first()).toContainText("Find a name for the boat");
  await expect(card(page, "Compare two bicycles")).toBeVisible();

  // Answered while nobody looked: its point says so, in words too.
  const trip = card(page, "Trip to Lisbon");
  await expect(trip.getByRole("img", { name: "Finished: new answer" })).toBeVisible({ timeout: 80_000 });

  // Its arrow brings it back under the sphere, its answer there at once, and reading it is enough.
  await trip.getByRole("button", { name: /^Open “Trip to Lisbon”/ }).click();
  await expect(page.getByTestId("agent-reply")).toBeVisible();
  await expect(trip).toHaveAttribute("aria-current", "true");
  await expect(trip).toHaveAttribute("data-state", "done");

  // Put away, it is gone from here.
  await trip.hover();
  await trip.getByRole("button", { name: "Put “Trip to Lisbon” away" }).click();
  await expect(trip).toHaveCount(0);
});

test("a card opens wherever it is clicked", async ({ page }) => {
  await open(page);
  const trip = card(page, "Trip to Lisbon");
  // Where the title is, whatever takes the click there: the button's area lies over the whole card.
  await trip.getByText("Trip to Lisbon", { exact: true }).click({ force: true });
  await expect(trip).toHaveAttribute("aria-current", "true");
  await expect(page.getByTestId("agent-reply")).toBeVisible({ timeout: 30_000 });
});

test("a question added from a card joins it", async ({ page }) => {
  test.setTimeout(90_000);
  await open(page);
  const trip = card(page, "Trip to Lisbon");
  await trip.getByRole("button", { name: /^Open/ }).click();
  await expect(page.getByTestId("agent-reply")).toBeVisible({ timeout: 30_000 });
  const chip = page.getByTestId("topic-chip");
  await expect(chip).toContainText("Continues “Trip to Lisbon”");
  const before = await cards(page).count();
  // How many questions the recording has on this topic already.
  const asked = Number(/(\d+) questions/.exec((await trip.textContent()) ?? "")?.[1] ?? 1);
  await ask(page, "And if it rains?");
  await expect(trip).toContainText(`${asked + 1} questions`);
  await expect(cards(page)).toHaveCount(before);

  // From one question of the topic to the other.
  const nav = page.getByTestId("topic-nav");
  await expect(nav).toContainText(`${asked + 1} of ${asked + 1}`);
  await nav.getByRole("button", { name: "Previous question on this topic" }).click();
  await expect(nav).toContainText(`${asked} of ${asked + 1}`);
  await expect(page.getByRole("region", { name: "Your request" })).not.toContainText("And if it rains?");

  // Out of the topic: the next one is filed as any other.
  await expect(chip).toBeVisible({ timeout: 30_000 });
  await chip.getByRole("button", { name: "Let Bragnan choose the topic of your next message" }).click();
  await expect(chip).toHaveCount(0);
});

test("the column folds down to its points, and stays so", async ({ page }) => {
  await open(page);
  await page.getByRole("button", { name: "Fold the requests" }).click();
  await expect(cards(page)).toHaveCount(0);
  const point = page.getByTestId("request-rail").getByRole("button", { name: /^Open “Trip to Lisbon”/ });
  await point.click();
  await expect(page).toHaveURL(/\/requests\//);
  await page.getByRole("button", { name: "Show the requests" }).click();
  await expect(card(page, "Trip to Lisbon")).toHaveAttribute("aria-current", "true");
});

test("on a phone, the cards come from the bottom of the screen", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page);
  await expect(page.getByTestId("request-rail")).toHaveCount(0);
  await page.getByTestId("request-pill").click();
  const sheet = page.getByRole("dialog");
  await expect(sheet.getByTestId("request-card").first()).toBeVisible();
  const box = (await sheet.boundingBox())!;
  expect(box.width).toBe(390);
  await card(page, "Trip to Lisbon").getByRole("button", { name: /^Open/ }).click();
  await expect(sheet).toHaveCount(0);
  await expect(page).toHaveURL(/\/requests\//);

  // Out of it without opening the cards: a button with its name, above the message box.
  const start = page.getByTestId("new-conversation");
  await expect(start).toHaveText("New conversation");
  await start.click();
  await expect(page).not.toHaveURL(/\/requests\//);
  await expect(start).toHaveCount(0);
  await expect(page.getByRole("textbox").first()).toBeFocused();
});
