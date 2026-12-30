// "Ask Bragnan" on a page: the message box of the home screen, and every way an answer goes, without leaving the page.
import { expect, test, type Page } from "@playwright/test";
import { answer, goesAs, REQUEST, started, succeeded, type Event } from "./play";

/** One pixel, red. */
const PICTURE = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==",
  "base64",
);
const widget = (page: Page) => page.getByRole("region", { name: "Ask Bragnan", exact: true });
const box = (page: Page) => widget(page).getByRole("textbox", { name: "Message Bragnan" });
const send = (page: Page) => widget(page).getByRole("button", { name: "Send", exact: true });

async function shot(page: Page, name: string) {
  if (!process.env.SKY_SHOTS) return;
  await page.waitForTimeout(700);
  await page.screenshot({ path: `${process.env.SKY_SHOTS}/ask-${name}.png`, animations: "disabled" });
}

/** A page with this widget alone. */
async function withWidget(page: Page, events: Event[], theme: "dark" | "light" = "dark") {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.emulateMedia({ reducedMotion: "reduce", colorScheme: theme });
  await goesAs(page, events, theme);
  await page.goto("./pages/");
  await page.getByRole("button", { name: "New page" }).click();
  const form = page.getByRole("dialog", { name: "New page" });
  await form.getByRole("button", { name: /^Empty/ }).click();
  await form.getByLabel("Name").fill("Desk");
  await form.getByRole("button", { name: "Create the page" }).click();
  await page.getByRole("button", { name: "Add a widget" }).click();
  await page
    .getByRole("dialog", { name: "Add a widget" })
    .getByRole("button", { name: /^Ask Bragnan/ })
    .click();
  await expect(box(page)).toBeVisible();
}
async function ask(page: Page) {
  await box(page).fill(REQUEST);
  await send(page).click();
  await expect(widget(page)).toContainText(REQUEST);
}
/** Nothing of the widget goes past its edges, and its message box stays in it. */
async function holds(page: Page) {
  const [all, inside] = [(await widget(page).boundingBox())!, (await box(page).boundingBox())!];
  expect(inside.y + inside.height).toBeLessThanOrEqual(all.y + all.height + 1);
  expect(inside.x + inside.width).toBeLessThanOrEqual(all.x + all.width + 1);
}

const step: Event[] = [
  ["run.aloud", { kind: "thought", text: "The dates first, then the weather." }],
  ["step.created", { step_id: "s1", kind: "tool", tool: "list_events", title: "List calendar events" }],
  ["step.updated", { step_id: "s1", status: "succeeded", summary: "3 events from Friday to Sunday" }],
  ["step.created", { step_id: "s2", kind: "tool", tool: "web_search", title: "Search the web" }],
];

test("it takes files with their previews, and the commands of the message box", async ({ page }) => {
  await withWidget(page, [...started, answer("Done."), succeeded]);
  await widget(page)
    .locator('input[type="file"]')
    .first()
    .setInputFiles([
      { name: "ticket.png", mimeType: "image/png", buffer: PICTURE },
      { name: "programme.txt", mimeType: "text/plain", buffer: Buffer.from("Friday: the tram") },
    ]);
  await expect(widget(page).getByRole("img", { name: /ticket\.png/ })).toBeVisible();
  await expect(widget(page)).toContainText("programme.txt");
  await holds(page);
  await shot(page, "files");

  await box(page).pressSequentially("/");
  const menu = page.getByRole("listbox", { name: "Commands" });
  await expect(menu).toBeVisible();
  const at = (await menu.boundingBox())!;
  expect(at.y).toBeGreaterThanOrEqual(0);
  expect(at.y + at.height).toBeLessThanOrEqual(900);
  await shot(page, "commands");
});

test("what it does shows while it works, and it can be stopped", async ({ page }) => {
  await withWidget(page, [...started, ...step]);
  await ask(page);
  await expect(widget(page).getByTestId("work-log")).toContainText("3 events from Friday to Sunday");
  await expect(widget(page).getByRole("button", { name: /^Stop/ })).toBeVisible();
  await expect(page).toHaveURL(/\/pages\//);
  await holds(page);
  await shot(page, "working");
});

test("the answer is written in it, another question follows, and it opens large", async ({ page }) => {
  await withWidget(page, [
    ...started,
    ...step,
    answer(
      "Pack light shoes and a rain jacket.\n\n- **Friday**: the tram, booked before nine\n- **Saturday**: the aquarium, it rains\n- **Sunday**: the market, then the train",
    ),
    succeeded,
  ]);
  await ask(page);
  await expect(widget(page)).toContainText("the market, then the train");
  await holds(page);
  await shot(page, "answered");
  await expect(send(page)).toBeVisible();
  await box(page).fill("And with two children?");
  await send(page).click();
  await expect(widget(page)).toContainText("And with two children?");
  await widget(page).getByRole("button", { name: "Open large" }).click();
  await expect(page).not.toHaveURL(/\/pages\//);
  // The home screen opens at the last question.
  await expect(page.getByRole("region", { name: "Your request" })).toContainText("And with two children?");
});

test("a failure is said, with a way to try again", async ({ page }) => {
  await withWidget(page, [
    ...started,
    [
      "run.status",
      { status: "failed", error: { code: "provider_unavailable", message: "It is overloaded." } },
    ],
  ]);
  await ask(page);
  await expect(widget(page).getByRole("button", { name: /again/i }).first()).toBeInViewport({ ratio: 1 });
  await holds(page);
  await shot(page, "failed");
});

test("what Bragnan asks is answered from the widget", async ({ page }) => {
  await withWidget(page, [
    ...started,
    [
      "approval.requested",
      {
        approval_id: "a1",
        tool: "send_email",
        title: "Send an email",
        risk: "sensitive",
        summary: "To Sam: the train leaves at 16:40 on Sunday.",
        reason: null,
        expires_at: 4_000_000_000,
      },
    ],
    ["run.status", { status: "waiting_user" }],
  ]);
  await ask(page);
  const card = widget(page).getByTestId("approval-card");
  await expect(card).toContainText("the train leaves at 16:40");
  // On screen as it comes, without scrolling.
  await expect(card.getByRole("button", { name: /^Allow/ }).first()).toBeInViewport({ ratio: 1 });
  await holds(page);
  await shot(page, "asks");
});

test("on a phone, everything of it stays in the page", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await withWidget(
    page,
    [...started, ...step, answer("Light shoes, and a rain jacket."), succeeded],
    "light",
  );
  await ask(page);
  await expect(widget(page)).toContainText("a rain jacket");
  await holds(page);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await shot(page, "phone");
});
