// What a request does on the way to its answer, as it does it, then folded away (ADR-0236).
import { expect, test, type Page } from "@playwright/test";
import { answer, ask, started, succeeded, type Event } from "./play";

const thought = (text: string): Event => ["run.aloud", { kind: "thought", text }];
const says = (text: string): Event => ["run.aloud", { kind: "said", text }];
const action = (id: string, tool: string, title: string, summary: string): Event[] => [
  ["step.created", { step_id: id, kind: "tool", tool, title }],
  ["step.updated", { step_id: id, status: "succeeded", summary }],
];

const FIRST = "I look at what the calendar already says about these three days.";
const THEN = "Two evenings are free: I check the weather before I choose what to do outside.";
const ANSWER = "Pack light shoes and a rain jacket, and book the tram for Friday morning.";

const WORK: Event[] = [
  ...started,
  thought(
    "The person leaves on Friday. I need the dates first, then the weather.\n\nTheir notes may name a hotel. The list should stay short: papers, clothes, bookings.",
  ),
  says(FIRST),
  ...action("s1", "list_events", "List calendar events", "3 events from Friday to Sunday"),
  thought("Friday evening and Sunday are free."),
  says(THEN),
  ...action("s2", "web_search", "Search the web", "6 results"),
];

test("what it thinks, says and does shows while it works", async ({ page }) => {
  // It goes on: nothing says that it ended.
  await ask(page, WORK);
  const work = page.getByTestId("work-log");
  const head = work.getByRole("button", { name: /^Working for/ });
  await expect(head).toHaveAttribute("aria-expanded", "true");
  const lines = work.getByRole("listitem");
  await expect(lines).toHaveCount(6);
  await expect(lines.nth(0)).toContainText("The person leaves on Friday.");
  await expect(lines.nth(1)).toHaveText(FIRST);
  await expect(lines.nth(2)).toContainText("3 events from Friday to Sunday");
  await expect(lines.nth(4)).toHaveText(THEN);
  // Nothing of it is an answer.
  await expect(page.getByTestId("answer-card")).toHaveCount(0);
  await head.click();
  await expect(lines).toHaveCount(0);
});

test("it folds once it has answered, and opens again", async ({ page }) => {
  await ask(page, [...WORK, answer(ANSWER), succeeded]);
  const work = page.getByTestId("work-log");
  const head = work.getByRole("button", { name: /^Worked for/ });
  await expect(head).toHaveAttribute("aria-expanded", "false", { timeout: 30_000 });
  await expect(work.getByRole("listitem")).toHaveCount(0);
  const card = page.getByTestId("answer-card");
  await expect(card).toContainText(ANSWER);
  // What was said on the way is not in the answer.
  await expect(card).not.toContainText(FIRST);
  await expect(card).not.toContainText(THEN);

  await head.click();
  await expect(work.getByRole("listitem")).toHaveCount(6);
  await work.getByRole("button", { name: "Read all of it" }).click();
  await expect(work.getByText("The list should stay short")).toBeVisible();
  await work.getByRole("button", { name: "Show less" }).click();
});

/** Its steps, opened above a long answer that is over: what there is to read in them, and where the answer is. */
const opened = async (page: Page) => {
  const work = page.getByTestId("work-log");
  await work.getByRole("button", { name: /^Worked for/ }).click({ timeout: 30_000 });
  const box = work.getByRole("group");
  await expect(box).toBeVisible();
  return { work, box, card: page.locator(".run-page > .answer-card") };
};

for (const [where, size] of Object.entries({
  "a large screen": { width: 1900, height: 1000 },
  "a laptop": { width: 1440, height: 900 },
  "a low window": { width: 1200, height: 720 },
}))
  test.describe(where, () => {
    test.use({ viewport: size });
    // The last one is what an administrator made: the page scrolls around a whole answer.
    for (const layout of ["presence", "presence-wide", "made:fit=whole"])
      test(`the steps of a long answer that is over can be read, arranged as ${layout}`, async ({ page }) => {
        const long = Array.from({ length: 30 }, (_, i) => `Point ${i + 1}: light shoes and a rain jacket.`);
        await ask(page, [...WORK, answer(long.join("\n\n")), succeeded], "light", undefined, {
          home_layout: layout,
        });
        const { work, box, card } = await opened(page);
        const composer = page.locator('[data-guide="composer"]');
        // What moves settles first: all of it is measured again until it holds together.
        await expect(async () => {
          await expect(work.getByRole("listitem").first()).toBeInViewport({ ratio: 0.9, timeout: 500 });
          const [steps, inside, answered, written] = [
            (await work.boundingBox())!,
            (await box.boundingBox())!,
            (await card.boundingBox())!,
            (await composer.boundingBox())!,
          ];
          // Several lines of them, not a strip of the box, and more where the window is higher.
          expect(inside.height).toBeGreaterThan(size.height < 800 ? 85 : 150);
          expect(steps.y + steps.height - (inside.y + inside.height)).toBeLessThan(4);
          // The answer comes right after, with some room.
          expect(answered.y - (steps.y + steps.height)).toBeLessThan(30);
          expect(answered.height).toBeGreaterThan(120);
          // Where only the card scrolls, it ends above the message box, without a hole.
          const alone = await card.evaluate((el) => getComputedStyle(el).flexShrink !== "0");
          if (alone) expect(Math.abs(written.y - (answered.y + answered.height))).toBeLessThan(60);
        }).toPass({ timeout: 10_000 });
        if (process.env.WORK_SHOTS)
          await page.screenshot({
            path: `${process.env.WORK_SHOTS}/${size.width}-${layout.replace(/\W/g, "-")}.png`,
          });
      });
  });

test("what a page put in its words is never a link nor a picture", async ({ page }) => {
  const trap =
    "See [this](https://trap.example/a) ![x](https://trap.example/b.png) <img src=https://trap.example/c.png>";
  const asked: string[] = [];
  page.on("request", (r) => r.url().includes("trap.example") && asked.push(r.url()));
  await ask(page, [
    ...started,
    thought(trap),
    says(trap),
    ...action("s1", "web_search", "Search the web", "1 result"),
    answer(ANSWER),
    succeeded,
  ]);
  const work = page.getByTestId("work-log");
  await work.getByRole("button", { name: /^Worked for/ }).click({ timeout: 30_000 });
  await expect(work.getByRole("listitem")).toHaveCount(3);
  await expect(work.locator("a, img")).toHaveCount(0);
  expect(asked).toEqual([]);
});

test("an answer without any work has no list", async ({ page }) => {
  await ask(page, [...started, answer(ANSWER), succeeded]);
  await expect(page.getByTestId("answer-card")).toContainText(ANSWER);
  await expect(page.getByTestId("work-log")).toHaveCount(0);
});

test("what it asks on the way has its room under the header", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  const long: Event = [
    "approval.requested",
    {
      approval_id: "a1",
      tool: "mail_send",
      title: "Send an email",
      risk: "sensitive",
      summary: "To Sam Rivera",
      shown: [
        { name: "to", text: "Sam Rivera <sam@example.org>" },
        {
          name: "body",
          text: Array.from({ length: 30 }, (_, i) => `Line ${i + 1} of the message.`).join("\n"),
        },
      ],
      can_remember: true,
      expires_at: 4_000_000_000,
    },
  ];
  await ask(page, [...WORK, long, ["run.status", { status: "waiting_user" }]]);
  await expect(page.getByTestId("work-log")).toBeVisible();
  const card = page.getByTestId("approval-card");
  await expect(card.getByRole("button", { name: "Allow" })).toBeInViewport({ ratio: 1 });
  const bar = (await page.getByRole("banner").boundingBox())!;
  await expect
    .poll(async () => (await page.getByTestId("run-speech").boundingBox())!.y)
    .toBeGreaterThanOrEqual(bar.y + bar.height);
  await page.screenshot({ path: "demo-e2e/.results/asks-while-it-works.png" });
});

/** An answer that needs the room of a phone. */
const LONG = Array.from({ length: 12 }, (_, i) => `Day ${i + 1}: ${ANSWER}`).join("\n\n");

test("on a phone it folds while a long answer is written, unless the person opens it", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  // It goes on: nothing says that it ended.
  await ask(page, [...WORK, answer(LONG)]);
  const work = page.getByTestId("work-log");
  await expect(page.getByTestId("answer-card")).toContainText("Day 12", { timeout: 30_000 });
  const head = work.getByRole("button", { name: /^Work(ing|ed) for/ });
  await expect(head).toHaveAttribute("aria-expanded", "false");
  await head.click();
  await expect(work.getByRole("listitem")).toHaveCount(6);
});

test("in a thread too, and the end of what is written stays on screen", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await ask(page, [...WORK, answer(LONG)], undefined, undefined, {
    user: { preferences: { layout_phone: "presence-thread" } },
  });
  await expect(page.getByTestId("thread")).toBeVisible();
  await expect(page.getByText(/^Day 12:/)).toBeInViewport({ ratio: 1, timeout: 30_000 });
  await expect(
    page.getByTestId("work-log").getByRole("button", { name: /^Work(ing|ed) for/ }),
  ).toHaveAttribute("aria-expanded", "false");
});
