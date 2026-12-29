// An answer checked before it is given, and one that is not liked (ADR-0237).
import { expect, test } from "@playwright/test";
import { answer, ask, sentFrom, started, succeeded, type Event } from "./play";

const ON = { features: ["self_check", "advice"] };
const MENU = "Monday: pasta with peas. Tuesday: rice and beans.";
const point = (text: string, holds: boolean | null = null, why?: string, quote?: string) => ({
  text,
  holds,
  why: why ?? null,
  quote: quote ?? null,
});
const check = (state: string, points: unknown[] = [], corrections = 0): Event => [
  "run.check",
  { state, points, corrections },
];
const POINTS = ["Without pork.", "Two days."];
const WRONG = [point(POINTS[0]!, false, "Ham is pork.", "pasta with ham"), point(POINTS[1]!, true)];
const BEFORE: Event[] = [
  ...started,
  check("listing"),
  check(
    "writing",
    POINTS.map((p) => point(p)),
  ),
  check(
    "checking",
    POINTS.map((p) => point(p)),
  ),
  check("correcting", WRONG, 1),
];

test("a line says that the answer is checked, a press shows the points, and no draft shows", async ({
  page,
}) => {
  await ask(page, BEFORE, undefined, undefined, ON);
  const checked = page.getByTestId("checked");
  const head = checked.getByRole("button", { name: "Correcting its answer before you see it" });
  await expect(head).toHaveAttribute("aria-expanded", "false");
  await expect(checked.getByRole("listitem")).toHaveCount(0);
  await head.click();
  await expect(checked).toContainText("This is what Bragnan understood of your request.");
  const points = checked.getByRole("listitem");
  await expect(points).toHaveCount(2);
  await expect(points.nth(0)).toContainText("Ham is pork.");
  await expect(points.nth(0)).toContainText("pasta with ham");
  await expect(points.nth(1)).toContainText("(respected)");
  await expect(page.getByTestId("answer-card")).toHaveCount(0);
});

test("once it is over it says how many points hold, and shows them with a press", async ({ page }) => {
  const right = POINTS.map((p) => point(p, true));
  await ask(page, [...BEFORE, check("done", right, 1), answer(MENU), succeeded], undefined, undefined, ON);
  await expect(page.getByTestId("answer-card")).toContainText(MENU);
  const head = page.getByRole("button", { name: "Checked: 2 of 2 points respected · corrected 1 time" });
  await expect(head).toHaveAttribute("aria-expanded", "false");
  await expect(page.getByTestId("checked").getByRole("alert")).toHaveCount(0);
  await head.click();
  await expect(page.getByTestId("checked").getByRole("listitem")).toHaveCount(2);
});

test("what is still not right is said above the answer", async ({ page }) => {
  await ask(page, [...BEFORE, check("done", WRONG, 1), answer(MENU), succeeded], undefined, undefined, ON);
  const alert = page.getByTestId("checked").getByRole("alert");
  await expect(alert).toContainText("One point is still not right");
  await expect(alert).toContainText("Ham is pork.");
  await expect(page.getByRole("button", { name: /^Checked: 1 of 2/ })).toBeVisible();
});

test("an answer that could not be checked says so", async ({ page }) => {
  await ask(
    page,
    [...started, check("listing"), check("unavailable"), answer(MENU), succeeded],
    undefined,
    undefined,
    ON,
  );
  await expect(page.getByText("This answer could not be checked before it was given.")).toBeVisible();
  await expect(page.getByTestId("answer-card")).toContainText(MENU);
});

test("it is chosen beside the message, and goes with it", async ({ page }) => {
  const sent = await sentFrom(page);
  await ask(page, [...started, answer(MENU), succeeded], undefined, undefined, ON);
  await expect(page.getByTestId("answer-card")).toContainText(MENU);
  await page.getByRole("button", { name: /^Model, deep research/ }).click();
  await page.getByRole("menuitem", { name: /^Check before answering/ }).click();
  await expect(page.getByTestId("check-chip")).toBeVisible();
  await page.getByRole("textbox", { name: "Message Bragnan" }).fill("A menu without pork");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect.poll(async () => (await sent()).length).toBe(2);
  expect((await sent())[0]).not.toHaveProperty("check");
  expect((await sent())[1]).toMatchObject({ text: "A menu without pork", check: true });
});

test("an answer that is not liked is asked again with the reasons", async ({ page }) => {
  const sent = await sentFrom(page);
  await ask(page, [...started, answer(MENU), succeeded], undefined, undefined, ON);
  await page.getByRole("button", { name: "I do not like this answer" }).click();
  const form = page.getByRole("dialog", { name: "What is wrong with this answer?" });
  await form.getByText("Something is missing").click();
  await form.getByText("Too short").click();
  await form.getByRole("textbox", { name: "In your own words" }).fill("Add Wednesday.");
  await form.getByRole("button", { name: "Answer again and check" }).click();
  await expect(form).toHaveCount(0);
  await expect.poll(async () => (await sent()).length).toBe(2);
  expect((await sent())[1]).toMatchObject({
    text: "Something is missing in your answer. Your answer is too short.\n\nAdd Wednesday.\n\nAnswer again, taking this into account.",
    check: true,
  });
});
