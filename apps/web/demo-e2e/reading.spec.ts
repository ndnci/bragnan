// Reading a real answer: long, with everything an answer can hold, on the screens people have, while it
// is written and once it is over, from its first line to its last. What a person needs is never out of
// reach: each test reads the same answer and looks at the same things.
import { expect, test, type Locator, type Page } from "@playwright/test";
import contract from "../../../contracts/answer-views.json";
import { answer, ask, started, succeeded } from "./play";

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
const WORDS = Array.from(
  { length: 120 },
  (_, i) => `Paragraph ${i + 1}: ${"some words to read. ".repeat(6)}`,
);

/** With a finger, or with a mouse: some of what a page does depends on it. */
const touch = { hasTouch: true, isMobile: true };
const SCREENS = {
  phone: { viewport: { width: 390, height: 760 }, ...touch },
  "small phone": { viewport: { width: 360, height: 640 }, ...touch },
  "phone on its side": { viewport: { width: 760, height: 360 }, ...touch },
  tablet: { viewport: { width: 768, height: 1024 }, ...touch },
  computer: { viewport: { width: 1280, height: 800 } },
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

/**
 * Opens the answer over the whole window. Its card still goes up to its place when the first words come: a
 * press at that moment may miss the button, and is made again, as a person does.
 */
async function openWhole(page: Page) {
  const button = page.getByTestId("answer-card").getByRole("button", { name: "Full screen" });
  await expect(async () => {
    if ((await whole(page).count()) === 0) await button.click({ timeout: 5_000 });
    await expect(whole(page)).toBeVisible({ timeout: 2_000 });
  }).toPass({ timeout: 30_000 });
}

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

for (const [screen, use] of Object.entries(SCREENS)) {
  test.describe(screen, () => {
    test.use(use);

    test("a long answer is read to its end over the whole window, and left", async ({ page }) => {
      // Every view is drawn, and looked at three times over the whole window.
      test.setTimeout(150_000);
      await ask(page, [...started, answer(FULL), succeeded]);
      const card = page.getByTestId("answer-card");
      await expect(card.getByRole("button", { name: "Steps of this request" })).toBeVisible({
        timeout: 40_000,
      });
      await fits(page);
      // The answer has the most of the page, whatever the screen: at least a third of its height.
      const seen = await card.evaluate((el) => {
        const { top, bottom } = el.getBoundingClientRect();
        const box = document.querySelector('[data-guide="composer"]')!.getBoundingClientRect();
        return (Math.min(bottom, box.top) - Math.max(top, 0)) / innerHeight;
      });
      expect(seen).toBeGreaterThan(1 / 3);
      await openWhole(page);
      await expect(whole(page).locator(".view")).toHaveCount(PARTS.length, { timeout: 20_000 });
      await readWhole(page);
      await expect(whole(page).getByText(LAST)).toBeInViewport();
      await whole(page).getByRole("button", { name: "Leave full screen" }).click();
      await expect(whole(page)).toHaveCount(0);
      await expect(card).toBeVisible();
    });

    test("the whole window follows what is written, and can be left meanwhile", async ({ page }) => {
      await ask(page, [...started, answer(WORDS.join("\n\n")), succeeded]);
      await openWhole(page);
      const full = whole(page);
      // The mouse still rests where the button was, over the text now: the last words are followed all the same.
      await expect(full.getByRole("button", { name: "Go to the start" })).toBeVisible({ timeout: 30_000 });
      await expect(text(full)).toHaveAttribute("aria-busy", "true");
      await reached(full.getByRole("button", { name: "Leave full screen" }));
      await full.getByRole("button", { name: "Leave full screen" }).click();
      await expect(full).toHaveCount(0);
    });
  });
}

test.describe("in its card", () => {
  test.use(SCREENS.phone);

  test("a long answer keeps its buttons in reach on a phone", async ({ page }) => {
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
});

test.describe("the window of a request", () => {
  test.use(SCREENS.phone);

  test("a long question has the width of the window, above its buttons, and is unfolded", async ({
    page,
  }) => {
    const question = Array.from({ length: 12 }, () => "Rename the channels, keep what is pinned.").join(" ");
    // Never over: the window has the buttons that pause and stop it.
    await ask(page, [...started, answer("Here is what I do first.")], undefined, question);
    await page
      .getByTestId("answer-card")
      .getByRole("button", { name: "See everything about this request" })
      .click();
    const details = page.getByTestId("run-details");
    const words = details.getByRole("heading", { name: question });
    await reached(details.getByRole("button", { name: "Stop", exact: true }));
    const all = (await details.boundingBox())!;
    await expect.poll(async () => (await words.boundingBox())!.width / all.width).toBeGreaterThan(0.9);
    const folded = (await details.boundingBox())!.height;
    const more = details.getByRole("button", { name: "Show more" });
    await reached(more);
    // It has a line of its own: what follows starts under it.
    const { y, height } = (await more.boundingBox())!;
    const state = details.getByText("Working", { exact: true });
    expect((await state.boundingBox())!.y).toBeGreaterThanOrEqual(y + height - 2);
    await more.click();
    await expect(details.getByRole("button", { name: "Show less" })).toBeVisible();
    await expect.poll(async () => (await details.boundingBox())!.height).toBeGreaterThan(folded);
    await fits(page);
  });
});
