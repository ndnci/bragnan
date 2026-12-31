// What a request looks like on screen (ADR-0082): its steps, what the sphere says of it, its
// answer in its card (ADR-0092) and its details. The demo's recording is played with other events, one story per test.
import { expect, test, type Page } from "@playwright/test";

import { answer, ask, open, REQUEST, sentFrom, started, succeeded, type Event } from "./play";

type Status = "pending" | "in_progress" | "done";

const action = (id: string, tool: string, title: string): Event => [
  "step.created",
  { step_id: id, kind: "tool", tool, title, status: "running" },
];
const acted = (id: string, summary = "Done."): Event => [
  "step.updated",
  { step_id: id, status: "succeeded", summary },
];
const plan = (titles: string[], at: number): Event => [
  "plan.updated",
  {
    steps: titles.map((title, i) => ({
      title,
      about: "A few words about it",
      icon: ["search", "calendar", "compare", "write"][i % 4],
      status: (i < at ? "done" : i === at ? "in_progress" : "pending") satisfies Status,
    })),
  },
];
const many = (n: number) => Array.from({ length: n }, (_, i) => `Part ${i + 1}`);
const question: Event = [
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

const steps = (page: Page) => page.getByRole("list", { name: "Steps of your request" });
/** A step by its title and its state; what it says in between is part of its name too. */
const step = (page: Page, title: string, state: string) =>
  steps(page).getByRole("button", { name: new RegExp(`^${title}\\b.*, ${state}$`) });
/** Once it is over, the steps are in the card of the answer, put away until they are asked for. */
const stepsToggle = (page: Page) =>
  page.getByTestId("answer-card").getByRole("button", { name: "Steps of this request" });
const says = (page: Page) => page.getByTestId("run-speech");

/** How many steps are in sight, and whether they stay within the composer's width. */
async function inSight(page: Page) {
  const row = (await steps(page).boundingBox())!;
  const boxes = await steps(page)
    .getByRole("listitem")
    .evaluateAll((items) =>
      items.map((i) => i.getBoundingClientRect()).map((r) => [r.left, r.right] as const),
    );
  const seen = boxes.filter(([l, r]) => l >= row.x - 2 && r <= row.x + row.width + 2).length;
  const composer = (await page.locator('[data-guide="composer"]').boundingBox())!;
  const whole = (await page.getByTestId("run-stages").boundingBox())!;
  expect(whole.width).toBeLessThanOrEqual(composer.width + 1);
  return seen;
}

test("a simple question: understood, then answered in the page", async ({ page }) => {
  await ask(page, [...started, answer("Pack light: it is warm in May."), succeeded]);
  await expect(page.getByTestId("agent-reply")).toHaveText("Pack light: it is warm in May.");
  await expect(stepsToggle(page)).toHaveAttribute("aria-expanded", "false");
  await expect(steps(page)).toHaveCount(0);
  await stepsToggle(page).click();
  await expect(step(page, "Understanding", "done")).toBeVisible();
  await expect(step(page, "Answer", "done")).toBeVisible();
  await expect(says(page)).toContainText("Done.");
  await expect(steps(page).getByRole("listitem")).toHaveCount(2);
});

test("without a plan, the actions on a subject are one step", async ({ page }) => {
  await ask(page, [
    ...started,
    action("1", "calendar_list_events", "List calendar events"),
    acted("1"),
    action("2", "calendar_find_free_time", "Find free time"),
    acted("2"),
    action("3", "mail_search", "Search email"),
  ]);
  await expect(step(page, "Calendar", "done")).toBeVisible();
  await expect(step(page, "Search email", "in progress")).toBeVisible();
  await expect(steps(page).getByRole("listitem")).toHaveCount(4);
  await expect(says(page)).toContainText("Search email…");
  // It can be paused from there.
  await expect(says(page).getByRole("button", { name: "Pause" })).toBeVisible();
});

test("a step that waits says for what, since when, and what can be done", async ({ page }) => {
  await ask(page, [
    ...started,
    action("1", "run_code", "Run code"),
    [
      "step.updated",
      {
        step_id: "1",
        status: "running",
        blocked: { kind: "sandbox_programs", used: 2, limit: 2, recommended: 4 },
        since: new Date(Date.now() - 12_000).toISOString(),
      },
    ],
  ]);
  const note = says(page).getByTestId("blocked-note");
  await expect(note).toContainText("Both places to run a program are taken. It goes on by itself");
  await expect(note).toContainText(/Waiting time: \d+ sec/);
  await expect(note).toContainText("up to 4 at the same time");
  await note.getByRole("button", { name: "Change the limit" }).click();
  await expect(page).toHaveURL(/\/admin\/instance/);
});

test("the plan is followed, and what is added to it shows up", async ({ page }) => {
  await ask(page, [
    ...started,
    plan(["Find trains", "Compare prices"], 0),
    plan(["Find trains", "Compare prices", "Book a seat"], 1),
  ]);
  await expect(step(page, "Find trains", "done")).toBeVisible();
  await expect(step(page, "Compare prices", "in progress")).toBeVisible();
  await expect(step(page, "Book a seat", "to do")).toBeVisible();
  await expect(says(page)).toContainText("Compare prices…");
  await expect.poll(() => inSight(page)).toBe(5);
});

test("a long plan is a row that follows the current step and stops at its ends", async ({ page }) => {
  await ask(page, [...started, plan(many(12), 0), plan(many(12), 8)]);
  const now = step(page, "Part 9", "in progress");
  await expect(now).toBeInViewport({ ratio: 0.9 });
  await expect.poll(() => inSight(page)).toBe(5);
  const stages = page.getByTestId("run-stages");
  await stages.getByRole("button", { name: "First step" }).click();
  await expect(step(page, "Understanding", "done")).toBeInViewport({ ratio: 0.9 });
  await expect(stages.getByRole("button", { name: "Previous steps" })).toHaveCount(0);
  await stages.getByRole("button", { name: "Next steps" }).click();
  // A whole page further: five steps later, the ones before are out of sight.
  await expect(step(page, "Part 5", "done")).toBeInViewport({ ratio: 0.9 });
  await expect(step(page, "Part 9", "in progress")).toBeInViewport({ ratio: 0.9 });
  await expect(step(page, "Part 4", "done")).not.toBeInViewport();
  await stages.getByRole("button", { name: "Last step" }).click();
  await expect(step(page, "Answer", "to do")).toBeInViewport({ ratio: 0.9 });
  await expect(stages.getByRole("button", { name: "Next steps" })).toHaveCount(0);
});

test("two quick clicks on the steps' button go two pages further", async ({ page }) => {
  await ask(page, [...started, plan(many(18), 0)]);
  const stages = page.getByTestId("run-stages");
  await expect(step(page, "Understanding", "done")).toBeInViewport({ ratio: 0.9 });
  await expect.poll(() => inSight(page)).toBe(5);
  // Both within the same moment: the row has not moved yet at the second one.
  await stages.getByRole("button", { name: "Next steps" }).evaluate((b: HTMLButtonElement) => {
    b.click();
    b.click();
  });
  await expect(step(page, "Part 10", "to do")).toBeInViewport({ ratio: 0.9 });
  await expect(step(page, "Part 14", "to do")).toBeInViewport({ ratio: 0.9 });
  await expect(step(page, "Part 9", "to do")).not.toBeInViewport();
});

test("a long dictation keeps its last words in sight, and leaves the cursor after them", async ({ page }) => {
  await page.addInitScript(() => {
    type Said = { results: ({ transcript: string }[] & { isFinal: boolean })[] };
    class Recognition {
      onstart?: () => void;
      onresult?: (e: Said) => void;
      onend?: () => void;
      private timer = 0;
      private words = 0;
      start() {
        this.onstart?.();
        this.timer = window.setInterval(() => {
          this.words += 4;
          const said = Array.from({ length: this.words }, (_, i) => `word${i + 1}`).join(" ");
          this.onresult?.({ results: [Object.assign([{ transcript: said }], { isFinal: false })] });
          if (this.words >= 160) window.clearInterval(this.timer);
        }, 10);
      }
      stop() {
        window.clearInterval(this.timer);
        this.onend?.();
      }
      abort() {
        this.stop();
      }
    }
    Object.assign(window, { SpeechRecognition: Recognition, webkitSpeechRecognition: Recognition });
  });
  await open(page);
  // The first time, what the browser does with it is read before it listens.
  await page.getByRole("button", { name: /^Voice input/ }).click();
  const live = page.getByTestId("voice-words");
  await expect(page.getByTestId("browser-voice")).toContainText("may send what you say to its vendor");
  await expect(live).toBeHidden();
  await page.getByRole("button", { name: "Got it, listen" }).click();
  await expect(live).toContainText("word160");
  const fromEnd = () => live.evaluate((el) => el.scrollHeight - el.clientHeight - el.scrollTop);
  expect(await live.evaluate((el) => el.scrollHeight > el.clientHeight + 40)).toBe(true);
  await expect.poll(fromEnd).toBeLessThan(2);

  await page.getByRole("button", { name: "Finish", exact: true }).click();
  const message = page.getByRole("textbox", { name: "Message Bragnan" });
  await expect(message).toBeFocused();
  await expect(message).toHaveValue(/word160$/);
  const at = await message.evaluate((el: HTMLTextAreaElement) => ({
    cursor: el.selectionStart === el.value.length && el.selectionEnd === el.value.length,
    fromEnd: el.scrollHeight - el.clientHeight - el.scrollTop,
  }));
  expect(at.cursor).toBe(true);
  expect(at.fromEnd).toBeLessThan(2);
});

test("an action to approve is asked by the sphere, beside it, over nothing", async ({ page }) => {
  await ask(page, [
    ...started,
    plan(["Find trains", "Tell Sam"], 1),
    action("1", "mail_send", "Send an email"),
    ["step.updated", { step_id: "1", status: "waiting_user" }],
    question,
    ["run.status", { status: "waiting_user" }],
  ]);
  await expect(step(page, "Tell Sam", "waiting for you")).toBeVisible();
  const card = page.getByTestId("approval-card");
  await expect(card).toContainText("Allow: Send an email?");
  await expect(card.getByRole("button", { name: "Allow" })).toBeVisible();
  const bubble = (await says(page).boundingBox())!;
  const row = (await steps(page).boundingBox())!;
  expect(bubble.y + bubble.height).toBeLessThanOrEqual(row.y + 1);
  expect(bubble.y).toBeGreaterThanOrEqual(0);
});

test("a pause and a failure say so, with what to do", async ({ page }) => {
  await ask(page, [...started, plan(["Find trains", "Tell Sam"], 0), ["run.status", { status: "paused" }]]);
  await expect(step(page, "Find trains", "paused")).toBeVisible();
  await expect(says(page).getByRole("button", { name: "Resume" })).toBeVisible();

  await page.unrouteAll();
  await ask(page, [
    ...started,
    [
      "run.status",
      { status: "failed", error: { code: "no_model_selected", message: "No model is chosen." } },
    ],
  ]);
  await expect(step(page, "Understanding", "failed")).toBeVisible();
  await expect(says(page)).toContainText("No model is chosen.");
  await expect(says(page).getByRole("button", { name: "Open model settings" })).toBeVisible();
});

test("a model that does not answer: the wait, another one, then what can be done", async ({ page }) => {
  const sent = await sentFrom(page);
  const retry = (attempt: number, wait_ms: number): Event => [
    "model.retry",
    { model: "small-1", provider: "Acme", attempt, attempts: 5, wait_ms },
  ];
  await ask(page, [...started, retry(1, 60_000)]);
  await expect(says(page)).toContainText("small-1 does not answer. New attempt in 60 seconds (1 of 5).");

  await page.unrouteAll();
  await ask(page, [...started, retry(2, 100)]);
  await expect(says(page)).toContainText("small-1 did not answer. Trying again (2 of 5)…");

  await page.unrouteAll();
  await ask(page, [
    ...started,
    retry(5, 100),
    ["model.fallback", { from_model: "small-1", to_model: "large-2", to_provider: "Second" }],
  ]);
  await expect(says(page)).toContainText("small-1 did not answer; switched to large-2 (Second).");

  await page.unrouteAll();
  await ask(page, [
    ...started,
    [
      "run.status",
      { status: "failed", error: { code: "provider_unavailable", message: "It is overloaded." } },
    ],
  ]);
  await expect(says(page)).toContainText("The provider of this model has a problem at the moment.");
  await expect(says(page)).not.toContainText("It is overloaded.");
  await says(page).getByRole("button", { name: "See the original error" }).click();
  await expect(page.getByRole("dialog", { name: "The original error" })).toContainText("It is overloaded.");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await says(page).getByRole("button", { name: "Choose another model" }).click();
  await expect(page.getByRole("dialog", { name: "Choose a model" })).toBeVisible();
  await page.keyboard.press("Escape");
  // The same request is taken up: nothing is sent a second time.
  const again = page.waitForFunction(() => (window as unknown as { retried: number }).retried === 1);
  await says(page).getByRole("button", { name: "Try again" }).click();
  await again;
  expect(await sent()).toMatchObject([{ text: REQUEST, attachments: [] }]);
});

test("stopped before its end: the answers it offers, or going on from there", async ({ page }) => {
  const sent = await sentFrom(page);
  const asks = ["In the shared space", "Forget it"];
  await ask(page, [
    ...started,
    ["run.choices", { reason: "loop_detected", choices: asks }],
    answer("I find an empty list.\n\nWhere are your tasks?\n\n1. In the shared space\n2. Forget it"),
    succeeded,
  ]);
  await expect(says(page)).toContainText("I was going round in circles, so I stopped.");
  await expect(page.getByTestId("agent-reply")).toHaveText("I find an empty list.Where are your tasks?");
  const ways = page.getByRole("group", { name: "Ways to go on" });
  await expect(ways.getByRole("button")).toHaveText(asks);
  await ways.getByRole("button", { name: "Forget it" }).click();
  await expect.poll(sent).toMatchObject([{ text: REQUEST }, { text: "Forget it", new_topic: false }]);

  await page.unrouteAll();
  await ask(page, [
    ...started,
    ["run.choices", { reason: "max_steps", choices: [] }],
    answer("Half of it is done."),
    succeeded,
  ]);
  await expect(says(page)).toContainText("I stopped at the limit of steps for one request.");
  await expect(ways.getByRole("button")).toHaveText(["Continue"]);
});

for (const [where, width, height] of [
  ["wide", 1280, 800],
  ["phone", 390, 844],
] as const)
  test(`what waits under a long answer is said at its top, and one press leads there (${where})`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const long = Array.from({ length: 40 }, (_, i) => `Paragraph ${i + 1} of what I found.`).join("\n\n");
    await ask(page, [
      ...started,
      ["run.choices", { reason: "loop_detected", choices: ["In the shared space", "Forget it"] }],
      answer(long),
      succeeded,
    ]);
    const ways = page.getByRole("group", { name: "Ways to go on" });
    await expect(ways).toBeAttached();
    // The end of an answer that was just written may be in view: from its start, it is not.
    await page.getByRole("button", { name: "Go to the start" }).press("Enter");
    const line = page.getByTestId("answer-awaits");
    await expect(line).toBeInViewport({ ratio: 1 });
    await expect(line).toContainText("Something further down waits for you");
    await expect(ways).not.toBeInViewport();
    await line.click();
    await expect(ways).toBeInViewport({ ratio: 1 });
    await expect(ways).toBeFocused();
    await expect(line).toBeHidden();
    // Back up, it is said again.
    await page.getByRole("button", { name: "Go to the start" }).press("Enter");
    await expect(line).toBeInViewport({ ratio: 1 });
    // In the whole window too.
    await page.getByRole("button", { name: "Full screen" }).first().click();
    const full = page.getByTestId("answer-full");
    await full.getByTestId("answer-awaits").click();
    await expect(full.getByRole("group", { name: "Ways to go on" })).toBeInViewport({ ratio: 1 });
  });

test("at a limit it says so beside the small sphere, and leads to the ways on", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 740 });
  const long = Array.from({ length: 40 }, (_, i) => `Paragraph ${i + 1} of what I found.`).join("\n\n");
  await ask(page, [
    ...started,
    answer(long),
    ["run.choices", { reason: "max_steps", choices: [], limit: true }],
    ["run.status", { status: "paused", limit: "max_steps" }],
  ]);
  await expect(says(page)).toContainText("A limit was reached");
  await expect(says(page)).toHaveAttribute("data-tone", "warn");
  await says(page).getByRole("button", { name: "See" }).click();
  const ways = page.getByRole("group", { name: "A limit was reached" });
  await expect(ways).toBeFocused();
  await expect(ways.getByRole("button", { name: "Give it more" })).toBeInViewport({ ratio: 1 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
  // What the sphere says took the place of the button of the pages: they are in the menu.
  await expect(page.getByTestId("turn")).toBeHidden();
  await page.locator('[data-guide="avatar"]').click();
  await page.getByRole("menuitem", { name: "Pages", exact: true }).click();
  await expect(page.getByTestId("turn")).toBeVisible();
});

test("at a limit, each way on says what it does", async ({ page }) => {
  await ask(
    page,
    [
      ...started,
      ["run.choices", { reason: "max_steps", choices: [], limit: true }],
      ["run.status", { status: "paused", limit: "max_steps" }],
    ],
    undefined,
    undefined,
    { go_on_alone_most: 3 },
  );
  const ways = page.getByRole("group", { name: "A limit was reached" });
  for (const [name, does] of [
    ["Give it more", "As much again"],
    ["Change the budget or the time", "how much this request may spend"],
    ["Give me what you have", "without starting anything new"],
    ["Let requests go on by themselves", "up to 3 times"],
  ] as const) {
    await ways.getByRole("button", { name }).hover();
    // The one of the button before fades away meanwhile.
    await expect(page.getByRole("tooltip").filter({ hasText: does })).toBeVisible();
  }
});

test("on a phone the sphere speaks in the page while it works, and three steps fit", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 740 });
  await ask(page, [...started, plan(many(5), 2), action("1", "web_search", "Search the web")]);
  await expect(says(page)).toContainText("Search the web");
  await expect.poll(() => inSight(page)).toBe(3);
  const bubble = (await says(page).boundingBox())!;
  const row = (await steps(page).boundingBox())!;
  expect(bubble.y + bubble.height).toBeLessThanOrEqual(row.y + 1);
  await expect(page.getByTestId("run-now")).toHaveCSS("visibility", "visible");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
});

test("on a phone the answer has the room: a small sphere in the corner, a head that stays", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 740 });
  const long = Array.from({ length: 40 }, (_, i) => `Paragraph ${i + 1} of the answer.`).join("\n\n");
  await ask(page, [...started, plan(many(5), 2), answer(long), succeeded]);
  await expect(says(page)).toContainText("Done");
  const orb = page.locator('[data-guide="sphere"]');
  await expect.poll(async () => (await orb.boundingBox())!.width).toBeLessThan(60);
  const ball = (await orb.boundingBox())!;
  const now = (await page.getByTestId("run-now").boundingBox())!;
  const search = (await page
    .getByRole("button", { name: /^Search/ })
    .first()
    .boundingBox())!;
  // From left to right: the sphere, what it says, the buttons.
  expect(ball.x).toBeLessThan(40);
  expect(now.x).toBeGreaterThanOrEqual(ball.x + ball.width);
  expect(now.x + now.width).toBeLessThanOrEqual(search.x);
  const card = page.getByTestId("answer-card");
  expect((await card.locator(".answer-head").boundingBox())!.y).toBeGreaterThanOrEqual(ball.y + ball.height);

  // The end of the answer is in sight, and its head still is.
  await expect(card.getByText("Paragraph 40 of the answer.")).toBeInViewport();
  await expect(card.getByRole("button", { name: "Full screen" })).toBeInViewport();
  await stepsToggle(page).click();
  await expect(stepsToggle(page)).toHaveAttribute("aria-expanded", "true");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);

  // The menu still opens from it (a list at this width), and the sphere takes its room again.
  await orb.click();
  await expect(page.getByRole("menu", { name: "Main menu" })).toBeVisible();
  await expect.poll(async () => (await orb.boundingBox())!.width).toBeGreaterThan(120);
});

test("see everything: the details of this request, at their own address", async ({ page }) => {
  await ask(page, [
    ...started,
    plan(["Find trains", "Tell Sam"], 1),
    action("1", "mail_search", "Search email"),
    acted("1", "Found 3 emails."),
    answer("All set."),
    succeeded,
  ]);
  await expect(page.getByTestId("agent-reply")).toBeVisible();
  // One way to it, in the card; the sphere has none.
  await expect(says(page).getByRole("button")).toHaveCount(0);
  await page
    .getByTestId("answer-card")
    .getByRole("button", { name: "See everything about this request" })
    .click();
  await expect(page).toHaveURL(/\/requests\/[0-9a-f-]{36}\/details\/?$/);
  const details = page.getByRole("dialog", { name: "This request" });
  await expect(details).toContainText(REQUEST);
  await expect(details.getByTestId("run-steps")).toContainText("Search email · done · Found 3 emails.");
  // In the order it happened the steps are the list: it is not there twice.
  await details.getByText("Timeline").click();
  await expect(details.getByTestId("run-steps")).toHaveCount(0);
  await details.getByText("Map", { exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(details).toHaveCount(0);
  await expect(page).toHaveURL(/\/requests\/[0-9a-f-]{36}\/?$/);
  await expect(page.getByTestId("agent-reply")).toBeVisible();
});

/**
 * How far the box that shows the answer is from its end, in pixels: on the picture just drawn, since
 * a slow computer adds several paragraphs between two of them.
 */
const fromEnd = (page: Page) =>
  page.getByRole("group", { name: "Text of the answer" }).evaluate(
    (box) =>
      new Promise<number>((done) => {
        const drawn = new MessageChannel();
        drawn.port1.onmessage = () => done(Math.round(box.scrollHeight - box.clientHeight - box.scrollTop));
        requestAnimationFrame(() => drawn.port2.postMessage(null));
      }),
  );
const long = (n: number) =>
  Array.from({ length: n }, (_, i) => `Paragraph ${i + 1} of the answer.`).join("\n\n");

test("an answer being written keeps its last words in view, until the person reads elsewhere", async ({
  page,
}) => {
  await page.mouse.move(2, 2);
  // Long enough to be still arriving at the end of this story on a slow computer.
  await ask(page, [...started, answer(long(900))]);
  const card = page.getByTestId("answer-card");
  const start = card.getByRole("button", { name: "Go to the start" });
  await expect(start).toBeVisible();
  await expect.poll(() => fromEnd(page)).toBeLessThan(25);
  // Pointed at: what is read stays where it is, and the way to the end shows.
  await card.getByRole("group", { name: "Text of the answer" }).hover();
  await expect.poll(() => fromEnd(page)).toBeGreaterThan(60);
  // Left: it goes on.
  await page.mouse.move(2, 2);
  await expect.poll(() => fromEnd(page)).toBeLessThan(25);
  // Scrolled back by hand: it stays there though nothing points at it.
  await start.click();
  await page.mouse.move(2, 2);
  await expect(card.getByText("Paragraph 1 of the answer.")).toBeInViewport();
  const written = await card.getByRole("paragraph").count();
  await expect.poll(() => card.getByRole("paragraph").count()).toBeGreaterThan(written + 3);
  await expect(card.getByText("Paragraph 1 of the answer.")).toBeInViewport();
});

test("a long answer has a way to its start and to its end", async ({ page }) => {
  await ask(page, [...started, answer(long(40)), succeeded]);
  const card = page.getByTestId("answer-card");
  const start = card.getByRole("button", { name: "Go to the start" });
  const end = card.getByRole("button", { name: "Go to the end" });
  await expect(says(page)).toContainText("Done.");
  await expect(start).toBeVisible();
  await expect(end).toHaveCount(0);
  const text = card.getByRole("group", { name: "Text of the answer" });
  // With the wheel, as a person: what a program scrolls is brought back to the end while the answer settles.
  await text.hover();
  await page.mouse.wheel(0, -(await text.evaluate((box) => box.scrollHeight / 2)));
  await expect(start).toBeVisible();
  await expect(end).toBeVisible();
  await start.click();
  await expect(start).toHaveCount(0);
  await end.click();
  await expect(end).toHaveCount(0);
  await expect(card.getByText("Paragraph 40 of the answer.")).toBeInViewport();

  // A short one has neither.
  await ask(page, [...started, answer("All set."), succeeded]);
  await expect(card).toContainText("All set.");
  await expect(start).toHaveCount(0);
  await expect(end).toHaveCount(0);
});

test("with a request on screen, the message can leave as a new topic", async ({ page }) => {
  const send = page.getByRole("button", { name: "Send", exact: true });
  const others = page.getByRole("button", { name: "Other ways to send" });
  const sent = await sentFrom(page);
  await open(page);
  const box = page.getByRole("textbox", { name: "Message Bragnan" });
  await box.fill("Something else");
  await expect(send).toBeEnabled();
  // Nothing on screen to go on with: no topic to leave, only the private ways to send.
  const apart = page.getByRole("menuitem", { name: "Send as a new topic" });
  await others.click();
  await expect(page.getByRole("menuitem")).toHaveCount(2);
  await expect(apart).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menuitem")).toHaveCount(0);
  await ask(page, [...started, answer("All set."), succeeded]);
  await expect(says(page)).toContainText("Done.");
  // Nothing written yet: only what the next message will be, private.
  await others.click();
  await expect(page.getByRole("menuitem")).toHaveCount(2);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menuitem")).toHaveCount(0);
  await box.fill("Something else");
  await others.click();
  await apart.click();
  await expect.poll(sent).toHaveLength(2);
  expect((await sent())[1]).toMatchObject({ text: "Something else", new_topic: true });
});

test("with motion reduced, nothing turns or breathes", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await ask(page, [...started, plan(["Find trains"], 0)]);
  await expect(step(page, "Find trains", "in progress")).toBeVisible();
  const moving = await steps(page).evaluate(
    (list) => list.getAnimations({ subtree: true }).filter((a) => a.playState === "running").length,
  );
  expect(moving).toBe(0);
});

test("the steps are above while it works, in the card once it is over, as last chosen", async ({ page }) => {
  await ask(page, [...started, plan(["Find trains", "Tell Sam"], 1), answer("Two trains so far.")]);
  await expect(step(page, "Tell Sam", "in progress")).toBeVisible();
  await expect(page.getByTestId("answer-card")).toContainText("Two trains so far.");
  await expect(stepsToggle(page)).toHaveCount(0);

  await page.unrouteAll();
  await ask(page, [...started, plan(["Find trains", "Tell Sam"], 2), answer("All set."), succeeded]);
  await expect(steps(page)).toHaveCount(0);
  await stepsToggle(page).click();
  await expect(step(page, "Find trains", "done")).toBeVisible();
  // The next one shows them too, without asking again.
  await page.getByRole("textbox", { name: "Message Bragnan" }).fill(REQUEST);
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(stepsToggle(page)).toHaveAttribute("aria-expanded", "true");
  await expect(steps(page)).toHaveCount(1);
  await stepsToggle(page).click();
  await expect(steps(page)).toHaveCount(0);
});

const FORMATTED = [
  "## Trains to Lisbon",
  "",
  "The **9:12** is the best one:",
  "",
  "| Train | Leaves | Price |",
  "|---|---|---:|",
  "| Fast | 9:12 | 34 € |",
  "| Slow | 11:40 | 19 € |",
  "",
  "- [x] seats",
  "- [ ] tickets",
  "",
  "```python",
  "price = 34 * 2  # for two",
  "```",
  "",
  "That is $34 \\times 2 = 68$ euros. [Timetable](https://trains.example.org/lisbon)",
].join("\n");

test("an answer is laid out: headings, tables, boxes, code to copy and formulas", async ({
  page,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await ask(page, [...started, answer(FORMATTED), succeeded]);
  const reply = page.getByTestId("agent-reply");
  await expect(reply.getByRole("heading", { name: "Trains to Lisbon" })).toBeVisible();
  await expect(reply.getByRole("row")).toHaveText(["TrainLeavesPrice", "Fast9:1234 €", "Slow11:4019 €"]);
  await expect(reply.getByRole("img", { name: "Not done" })).toBeVisible();
  await expect(reply.locator('[data-scope="comment"]')).toHaveText("# for two");
  await expect(reply.locator("math")).toBeVisible();
  await expect(reply.getByRole("link", { name: "Timetable" })).toHaveAttribute(
    "href",
    "https://trains.example.org/lisbon",
  );
  await reply.getByRole("button", { name: "Copy the code" }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe("price = 34 * 2  # for two");
});

test("an answer is copied as text, or kept as a picture", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await ask(page, [...started, answer(FORMATTED), succeeded]);
  const card = page.getByTestId("answer-card");
  await card.getByRole("button", { name: "Copy the answer" }).click();
  // The copy ends a moment after the click. The demo has no server to give the form of an answer: its text is there.
  const copied = (type: string) =>
    page.evaluate(async (t) => {
      const [item] = await navigator.clipboard.read();
      return item?.types.includes(t) ? (await item.getType(t)).text() : "";
    }, type);
  await expect.poll(() => copied("text/html")).toContain("<p>");
  expect(await copied("text/plain")).toBe(FORMATTED);
  await card.getByRole("button", { name: "Other ways to copy" }).click();
  const [file] = await Promise.all([
    page.waitForEvent("download"),
    page.getByRole("menuitem", { name: "Save as a picture" }).click(),
  ]);
  expect(file.suggestedFilename()).toMatch(/\.png$/);
});

test("what was asked is copied, over its answer and in the whole window", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await ask(page, [...started, answer(FORMATTED), succeeded]);
  const copied = () => page.evaluate(() => navigator.clipboard.readText());
  for (const place of [page.locator("main"), page.getByTestId("answer-full")]) {
    await page.evaluate(() => navigator.clipboard.writeText("before"));
    // One way to copy it, in the menu of the message.
    await expect(place.getByRole("button", { name: "Copy your request" })).toHaveCount(0);
    await place.getByRole("button", { name: "Options for this message" }).click();
    await page.getByRole("menuitem", { name: "Copy your request" }).click();
    await expect.poll(copied).toBe(REQUEST);
    if (!(await page.getByTestId("answer-full").isVisible()))
      await page.getByTestId("answer-card").getByRole("button", { name: "Full screen" }).click();
  }
});

test("an answer takes the whole window, at its own address", async ({ page }) => {
  await ask(page, [...started, plan(["Find trains"], 1), answer(FORMATTED), succeeded]);
  await page.getByTestId("answer-card").getByRole("button", { name: "Full screen" }).click();
  await expect(page).toHaveURL(/\/requests\/[0-9a-f-]{36}\/answer\/?$/);
  const full = page.getByTestId("answer-full");
  await expect(full).toBeFocused();
  await expect(full).toContainText(REQUEST);
  await expect(full.getByRole("heading", { name: "Trains to Lisbon" })).toBeVisible();
  // Its steps are at its top there too.
  await full.getByRole("button", { name: "Steps of this request" }).click();
  await expect(step(page, "Find trains", "done")).toBeVisible();
  const row = (await steps(page).boundingBox())!;
  const reply = (await page.getByTestId("agent-reply").boundingBox())!;
  expect(row.y + row.height).toBeLessThanOrEqual(reply.y);
  await page.keyboard.press("Escape");
  await expect(full).toHaveCount(0);
  await expect(page).toHaveURL(/\/requests\/[0-9a-f-]{36}\/?$/);
  await expect(page.getByTestId("answer-card")).toBeVisible();
});

test("a long message is read in full from its bubble, and from its menu", async ({ page }) => {
  const request = Array.from({ length: 12 }, () => "Rename the channels, keep what is pinned.").join(" ");
  await ask(page, [...started, answer("Done."), succeeded], undefined, request);
  const asked = page.getByRole("region", { name: "Your request" });
  await expect(asked.getByTestId("agent-reply")).toBeVisible();
  await asked.getByRole("button", { name: request }).click();
  const whole = page.getByRole("dialog", { name: "Your request" });
  await expect(whole.getByText(request)).toBeVisible();
  await expect(whole.getByRole("button", { name: "Copy your request" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(whole).toHaveCount(0);
  await asked.getByRole("button", { name: "Options for this message" }).click();
  await page.getByRole("menuitem", { name: "See the whole message" }).click();
  await expect(whole.getByText(request)).toBeVisible();
});

test("a short message has no window of its own", async ({ page }) => {
  await ask(page, [...started, answer("Done."), succeeded]);
  const asked = page.getByRole("region", { name: "Your request" });
  await expect(asked.getByTestId("agent-reply")).toBeVisible();
  await asked.getByRole("button", { name: "Options for this message" }).click();
  await expect(page.getByRole("menuitem", { name: "Delete" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "See the whole message" })).toHaveCount(0);
});

for (const [way, size] of [
  ["from left to right", { width: 1280, height: 800 }],
  ["from top to bottom on a phone", { width: 390, height: 844 }],
] as const)
  test(`the map of a request goes ${way}, on steps one can read`, async ({ page }) => {
    await page.setViewportSize(size);
    await open(page);
    await page.goto("./activity/");
    const map = page.getByRole("group", { name: "Map of the run's steps" });
    if (size.width < 500) await page.getByRole("list", { name: "Runs" }).getByRole("button").first().click();
    const steps = map.locator(".react-flow__node");
    await expect(steps.nth(1)).toBeVisible();
    const [first, second] = [(await steps.nth(0).boundingBox())!, (await steps.nth(1).boundingBox())!];
    // Its real size, or nearly: a map that shrinks to show everything cannot be read.
    expect(first.width).toBeGreaterThan(160);
    if (size.width < 500) expect(second.y).toBeGreaterThan(first.y + first.height - 1);
    else expect(second.x).toBeGreaterThan(first.x + first.width - 1);
  });

/** An action of a service the person connected, which says nothing of what it does: critical, and allowed for longer all the same. */
const ofService = (always: boolean): Event => [
  "approval.requested",
  {
    approval_id: "a2",
    tool: "mcp_launches_change",
    title: "Product Hunt: Change a launch",
    risk: "critical",
    summary: "Product Hunt: Change a launch",
    shown: [{ name: "tagline", text: "A personal AI that runs on your own machine" }],
    can_remember: true,
    service: { name: "Product Hunt", always },
    reason: null,
    expires_at: 4_000_000_000,
  },
];

test("an action of a connected service can be allowed for longer, by itself or with all of that service", async ({
  page,
}) => {
  await ask(page, [...started, ofService(true), ["run.status", { status: "waiting_user" }]]);
  const card = page.getByTestId("approval-card");
  await expect(card).toContainText("Allow: Product Hunt: Change a launch?");
  await expect(card).not.toContainText("every time");
  await card.getByRole("button", { name: "For longer" }).click();
  const longer = page.getByTestId("approval-longer");
  const action = longer.getByRole("group", { name: /^Every time it wants to do this: Product Hunt: Change/ });
  await expect(action.getByRole("menuitem")).toHaveText([/^Until this request/, /^For an hour/, /^Always/]);
  const all = longer.getByRole("group", { name: "Everything with Product Hunt" });
  await expect(all).toContainText("Every action of Product Hunt, even one that cannot be undone.");
  await expect(all.getByRole("menuitem")).toHaveText([
    /^Until this request ends/,
    /^For an hour/,
    /^Always.*except those it says destroy something/,
  ]);
  // None of it is past the edge of the window.
  const box = (await longer.boundingBox())!;
  expect(box.y + box.height).toBeLessThanOrEqual(page.viewportSize()!.height);
});

test("what an automation asks can be allowed in all its runs", async ({ page }) => {
  const [type, payload] = ofService(true);
  const asked: Event = [type, { ...(payload as object), automation: "Mentions of the week" }];
  await ask(page, [...started, asked, ["run.status", { status: "waiting_user" }]]);
  const card = page.getByTestId("approval-card");
  await expect(card.getByTestId("approval-automation")).toContainText(
    "Asked by your automation “Mentions of the week”. It asks again at every run",
  );
  await expect(card.getByRole("button", { name: "Allow at every run" })).toBeEnabled();
  await expect(card.getByRole("button", { name: "Allow in all my automations" })).toBeEnabled();
  await card.getByRole("button", { name: "For longer" }).click();
  const groups = page.getByTestId("approval-longer").getByRole("group");
  const every = /^At every run of this automation.*It still asks everywhere else/;
  await expect(groups.nth(0).getByRole("menuitem", { name: every })).toBeVisible();
  await expect(groups.nth(1).getByRole("menuitem", { name: every })).toBeVisible();
  const all = /^In all my automations.*It still asks in your own requests/;
  await expect(groups.nth(0).getByRole("menuitem", { name: all })).toBeVisible();
  await expect(groups.nth(1).getByRole("menuitem", { name: all })).toBeVisible();
  // Never everything, whatever the action.
  await expect(groups.nth(2).getByRole("menuitem")).toHaveText([/^Until this request/, /^For an hour/]);
});

test("everything of a service is not allowed for good from an action that destroys something", async ({
  page,
}) => {
  await ask(page, [...started, ofService(false), ["run.status", { status: "waiting_user" }]]);
  await page.getByTestId("approval-card").getByRole("button", { name: "For longer" }).click();
  const always = page.getByTestId("approval-longer").getByRole("menuitem", { name: /^Always/ });
  await expect(always.first()).toBeEnabled();
  await expect(always.last()).toBeDisabled();
  await expect(always.last()).toContainText("the service says that this action destroys something");
});

test("what waits can be answered in the person's own words", async ({ page }) => {
  await ask(page, [...started, question, ["run.status", { status: "waiting_user" }]]);
  const card = page.getByTestId("approval-card");
  await card.getByRole("button", { name: "Say something else" }).click();
  const field = page.getByRole("textbox", { name: "Message Bragnan" });
  await expect(field).toBeFocused();
  await expect(field).toHaveAttribute("placeholder", "Or say what you want instead…");
  await field.fill("Not Sam, Alex");
  await expect(
    page.getByRole("button", { name: "Send this instead: what waits will not be done" }),
  ).toBeEnabled();
});

test("what was written meanwhile stays among what was done", async ({ page }) => {
  await ask(page, [
    ...started,
    question,
    ["run.status", { status: "waiting_user" }],
    ["message.created", { role: "user", content: "Not Sam, Alex" }],
    ["approval.resolved", { approval_id: "a1", status: "denied" }],
    ["run.status", { status: "running" }],
  ]);
  await expect(page.getByTestId("work-log").getByRole("listitem")).toHaveText(/You wrote: *Not Sam, Alex/);
  await expect(page.getByTestId("answer-card")).toHaveCount(0);
});

test("after a doubt, an answer can count for longer too", async ({ page }) => {
  const doubt: Event = [
    "approval.requested",
    {
      approval_id: "a3",
      tool: "mail_send",
      title: "Send an email",
      risk: "critical",
      summary: "To Sam Rivera <sam@example.org>",
      can_remember: true,
      reason: "second_opinion",
      reason_detail: "You did not name Sam.",
      expires_at: 4_000_000_000,
    },
  ];
  const waits: Event[] = [...started, doubt, ["run.status", { status: "waiting_user" }]];
  await ask(page, waits, undefined, undefined, { features: ["accept_all"] });
  const card = page.getByTestId("approval-card");
  await expect(card.getByTestId("approval-why")).toContainText("You did not name Sam.");
  await card.getByRole("button", { name: "For longer" }).click();
  const answers = page.getByTestId("approval-longer").getByRole("menuitem");
  await expect(answers).toHaveText([
    /^This time/,
    /^Until this request/,
    /^For an hour/,
    /^Always/,
    // Everything, never for good.
    /^Until this request/,
    /^For an hour/,
    /^In this whole conversation/,
  ]);
  const covers = page.getByTestId("approval-longer").getByRole("group");
  await expect(covers.first()).toContainText("No second look before this: Send an email.");
  await expect(covers.nth(1)).toContainText("Everything, whatever the action");
  await expect(covers.nth(1)).toContainText("It still asks before it pays");
  // What it does for this action is seen at once; the last choice is a turn of the wheel away on a small screen.
  await expect(answers.nth(5)).toBeInViewport({ ratio: 1 });
  await answers.last().hover();
  // The wheel stops at a whole pixel, which may leave less than one of it out.
  await expect(answers.last()).toBeInViewport({ ratio: 0.95 });
});

/** Three changes at one service, each with a screen of its own (ADR-0165). */
const withScreens: Event[] = [
  ...started,
  ...["Read a launch", "Change a launch", "Change a launch"].flatMap((name, i): Event[] => [
    action(`s${i}`, "mcp_launches_change", `Product Hunt: ${name}`),
    [
      "step.updated",
      { step_id: `s${i}`, status: "succeeded", subject: { kind: "mcp_screen", id: `screen-${i}` } },
    ],
  ]),
  answer("The page is ready for January 6."),
  succeeded,
];

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 } });
  test("the screens of a service are one folded line, those before it put away", async ({ page }) => {
    await ask(page, withScreens);
    const screens = page.getByTestId("server-screens");
    const line = screens.getByRole("button", { name: /^Product Hunt: / });
    await expect(line).toHaveCount(1);
    await expect(line).toHaveAttribute("aria-expanded", "false");
    await expect(line).toContainText("This service also shows its result in a screen of its own.");
    await expect(screens.locator("iframe")).toHaveCount(0);
    await screens.getByRole("button", { name: "Earlier screens (2)" }).click();
    await expect(line).toHaveCount(3);
    await line.last().click();
    await expect(line.last()).toHaveAttribute("aria-expanded", "true");
  });
});

test("on a wide screen, only the last screen of a service is open", async ({ page }) => {
  await ask(page, withScreens);
  const line = page.getByTestId("server-screens").getByRole("button", { name: /^Product Hunt: / });
  await expect(line).toHaveCount(1);
  await expect(line).toHaveAttribute("aria-expanded", "true");
  // The page under the answer does not push its words out of sight.
  await page.waitForTimeout(1200);
  await expect(page.getByTestId("agent-reply")).toBeInViewport({ ratio: 1 });
});
