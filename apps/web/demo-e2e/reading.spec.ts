// Reading a real answer: long, with everything an answer can hold, on the screens people have, while it
// is written and once it is over, from its first line to its last. What a person needs is never out of
// reach: each test reads the same answer and looks at the same things.
import { expect, test, type Locator, type Page } from "@playwright/test";
import contract from "../../../contracts/answer-views.json";
import { answer, ask, started, succeeded, type Event } from "./play";

const views = contract.views as unknown as Record<string, { example: unknown }>;
const PARTS = Object.entries(views).map(
  ([name, v]) => `## About ${name}\n\n\`\`\`view:${name}\n${JSON.stringify(v.example)}\n\`\`\``,
);
const LIST = Array.from(
  { length: 14 },
  (_, i) => `- ✅ **Channel ${i + 1}** has its new name, with \`<#${i}>\` and its subject, still pinned`,
).join("\n");
const LAST = "This is the last line.";
/** Everything an answer can hold. */
const FULL = ["Here is what I did.", LIST, ...PARTS, LIST, LAST].join("\n\n");
/** Words only: the demo writes it piece by piece, slowly enough to look at it meanwhile. */
const WORDS = Array.from({ length: 40 }, (_, i) => `Paragraph ${i + 1}: ${"some words to read. ".repeat(6)}`);

const SCREENS = {
  phone: { width: 390, height: 760 },
  "small phone": { width: 360, height: 640 },
  "phone on its side": { width: 760, height: 360 },
  tablet: { width: 768, height: 1024 },
  computer: { width: 1280, height: 800 },
};

/** Nothing is over the middle of it, and all of it is on the screen: a finger reaches it. */
async function reached(button: Locator) {
  await expect(button).toBeInViewport({ ratio: 0.99 });
  await expect
    .poll(() =>
      button.evaluate((el) => {
        const { x, y, width, height } = el.getBoundingClientRect();
        const top = document.elementFromPoint(x + width / 2, y + height / 2);
        return !!top && el.contains(top);
      }),
    )
    .toBe(true);
}

/** The page is not wider than the screen. */
async function fits(page: Page) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
}

/** Scrolls what holds the text of the answer, as a finger does: to a share of its height. */
async function readTo(text: Locator, share: number) {
  await text.evaluate((el, at) => {
    let box: Element | null = el;
    while (
      box &&
      !(/auto|scroll/.test(getComputedStyle(box).overflowY) && box.scrollHeight > box.clientHeight)
    )
      box = box.parentElement;
    if (!box) throw new Error("nothing scrolls around the answer");
    box.scrollTop = (box.scrollHeight - box.clientHeight) * at;
  }, share);
}

const whole = (page: Page) => page.getByTestId("answer-full");
const text = (within: Locator) => within.getByRole("group", { name: "Text of the answer" });

/** The answer over the whole window, from its start to its end: the way out and the ends are always there. */
async function readWhole(page: Page) {
  const full = whole(page);
  const out = full.getByRole("button", { name: "Leave full screen" });
  for (const share of [0, 0.5, 1]) {
    await readTo(text(full), share);
    await reached(out);
    await reached(full.getByRole("button", { name: "See everything about this request" }));
    if (share > 0) await reached(full.getByRole("button", { name: "Go to the start" }));
    if (share < 1) await reached(full.getByRole("button", { name: "Go to the end" }));
    // They are under the text, never over it.
    const words = (await text(full).boundingBox())!;
    const ends = (await full.locator(".answer-ends").boundingBox())!;
    expect(ends.y).toBeGreaterThanOrEqual(words.y + words.height - 1);
    await fits(page);
  }
}

for (const [screen, size] of Object.entries(SCREENS)) {
  test(`${screen}: a long answer is read to its end over the whole window, and left`, async ({ page }) => {
    await page.setViewportSize(size);
    await ask(page, [...started, answer(FULL), succeeded]);
    const card = page.getByTestId("answer-card");
    await expect(card.getByRole("button", { name: "Steps of this request" })).toBeVisible({
      timeout: 40_000,
    });
    await fits(page);
    await card.getByRole("button", { name: "Full screen" }).click();
    await expect(whole(page).locator(".view")).toHaveCount(PARTS.length, { timeout: 20_000 });
    await readWhole(page);
    await expect(whole(page).getByText(LAST)).toBeInViewport();
    await whole(page).getByRole("button", { name: "Leave full screen" }).click();
    await expect(whole(page)).toHaveCount(0);
    await expect(card).toBeVisible();
  });
}

for (const screen of ["phone", "computer"] as const) {
  test(`${screen}: the whole window is left while the answer is still written`, async ({ page }) => {
    await page.setViewportSize(SCREENS[screen]);
    const events: Event[] = [...started, answer(WORDS.join("\n\n")), succeeded];
    await ask(page, events);
    await page.getByTestId("answer-card").getByRole("button", { name: "Full screen" }).click();
    const full = whole(page);
    // Its last words are followed, and the way out does not go with the first ones.
    await expect(full.getByRole("button", { name: "Go to the start" })).toBeVisible({ timeout: 30_000 });
    await expect(text(full)).toHaveAttribute("aria-busy", "true");
    await reached(full.getByRole("button", { name: "Leave full screen" }));
    await full.getByRole("button", { name: "Leave full screen" }).click();
    await expect(full).toHaveCount(0);
  });
}

test("phone: in its card too, a long answer keeps its buttons in reach", async ({ page }) => {
  await page.setViewportSize(SCREENS.phone);
  await ask(page, [...started, answer(FULL), succeeded]);
  const card = page.getByTestId("answer-card");
  await expect(card.locator(".view")).toHaveCount(PARTS.length, { timeout: 40_000 });
  for (const share of [0.3, 0.6, 0.9]) {
    await readTo(text(card), share);
    await reached(card.getByRole("button", { name: "Full screen" }));
    await reached(card.getByRole("button", { name: "Go to the start" }));
    await fits(page);
  }
});
