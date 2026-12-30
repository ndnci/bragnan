// What Bragnan proposes under an answer and under a message (ADR-0230), in a browser: one press, and nothing before it.
import { expect, test, type Page } from "@playwright/test";
import { answer, ask, sentFrom, started, succeeded } from "./play";

const advice = (way: string, why: string) =>
  answer(`The terrace may hold it.\n\n\`\`\`view:advice\n${JSON.stringify({ way, why })}\n\`\`\``);
const show = (page: Page, way: string, why: string) =>
  ask(page, [...started, advice(way, why), succeeded], undefined, undefined, {
    features: ["advice", "compare_models", "goals"],
  });
const proposed = (page: Page) => page.getByTestId("answer-card").getByTestId("advice");

test("thinking longer is a new message, once, and the advice goes with it", async ({ page }) => {
  const sent = await sentFrom(page);
  await show(page, "think", "Two of the figures do not agree: I can take longer to check them.");
  await expect(proposed(page)).toContainText("Two of the figures do not agree");
  expect(await sent()).toHaveLength(1);
  await proposed(page).getByRole("button", { name: "Think longer" }).click();
  await expect.poll(async () => (await sent()).length).toBe(2);
  expect((await sent())[1]).toMatchObject({
    text: "Take longer to think about it, check your answer, and correct it if it needs it.",
    thinking: "deep",
  });
  expect((await sent())[0]).not.toMatchObject({ thinking: "deep" });
});

test("asking other models opens their window and sends nothing", async ({ page }) => {
  const sent = await sentFrom(page);
  await show(page, "compare", "Another model may see it differently.");
  await proposed(page).getByRole("button", { name: "Ask other models" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  expect(await sent()).toHaveLength(1);
});

test("what is asked again and again is made to come by itself in a new message", async ({ page }) => {
  const sent = await sentFrom(page);
  await show(page, "automate", "The weather in Paris could come each morning at 7.");
  await expect(proposed(page)).toContainText("each morning at 7");
  await expect(proposed(page)).toContainText("approve before it starts");
  expect(await sent()).toHaveLength(1);
  await proposed(page).getByRole("button", { name: "Do it by itself" }).click();
  await expect.poll(async () => (await sent()).length).toBe(2);
  expect((await sent())[1]).toMatchObject({
    text: "Make this an automation, so that it comes by itself. Propose a day and an hour.",
  });
});

test("long work goes on until it is done, once the person says so", async ({ page }) => {
  const sent = await sentFrom(page);
  await show(page, "goal", "Two of the ten bikes are compared: I can go on by myself with the eight others.");
  await expect(proposed(page)).toContainText("You approve the goal before it starts");
  if (process.env.SKY_SHOTS) await page.screenshot({ path: `${process.env.SKY_SHOTS}/goal-advice.png` });
  await proposed(page).getByRole("button", { name: "Keep at it until it is done" }).click();
  await expect.poll(async () => (await sent()).length).toBe(2);
  expect((await sent())[1]).toMatchObject({ text: expect.stringContaining("Make this a goal") as string });
});

test("a closed advice does not come back", async ({ page }) => {
  await show(page, "think", "I can take longer to check it.");
  await proposed(page).getByRole("button", { name: "Close" }).click();
  await expect(proposed(page)).toHaveCount(0);
  await expect(page.getByTestId("answer-card")).toContainText("The terrace may hold it.");
});

test("a message in a hurry can go first, when the person says so", async ({ page }) => {
  await page.addInitScript(() => {
    const first: unknown[] = [];
    let fetch = window.fetch;
    // The demo answers in the page: what it says of a request also says that this one could go first.
    Object.defineProperty(window, "fetch", {
      configurable: true,
      get: () => fetch,
      set: (demo: typeof window.fetch) => {
        fetch = async (input, init) => {
          const request = input instanceof Request ? input.clone() : new Request(input, init);
          const { pathname } = new URL(request.url);
          const json = (body: unknown) =>
            new Response(JSON.stringify(body), { headers: { "content-type": "application/json" } });
          if (request.method === "PUT" && pathname.endsWith("/urgent")) {
            first.push(await request.json());
            return json({});
          }
          if (request.method === "GET" && /\/api\/v1\/runs\/[0-9a-f-]{36}$/.test(pathname)) {
            const said = await demo(input, init);
            const run = said.ok ? ((await said.json()) as object) : {};
            return json({ ...run, advice: "urgent", urgent: first.length > 0 });
          }
          return demo(input, init);
        };
      },
    });
    Object.assign(window, { first });
  });
  const first = () => page.evaluate(() => (window as unknown as { first: unknown[] }).first);
  await ask(page, started);
  const note = page.getByTestId("first-note");
  await expect(note).toContainText("In a hurry?");
  expect(await first()).toEqual([]);
  await note.getByRole("button", { name: "Let it go first" }).click();
  await expect.poll(first).toEqual([{ urgent: true }]);
  await expect(note).toHaveCount(0);
});
