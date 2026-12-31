// The views of an answer (ADR-0093), in a browser: each one is drawn, and those that answer do.
import { expect, test, type Page } from "@playwright/test";
import contract from "../../../contracts/answer-views.json";
import { answer, ask, sentFrom, started, succeeded } from "./play";

const views = contract.views as unknown as Record<string, { example: unknown }>;

const view = (name: string, data: unknown) => `\`\`\`view:${name}\n${JSON.stringify(data)}\n\`\`\``;
const show = (page: Page, ...parts: string[]) =>
  ask(page, [...started, answer(parts.join("\n\n")), succeeded]);
const card = (page: Page) => page.getByTestId("answer-card");

test("every view of the contract is drawn, none as the code it was written in", async ({ page }) => {
  const broken: string[] = [];
  page.on("pageerror", (e) => broken.push(e.message));
  await show(page, ...Object.entries(views).map(([name, v]) => `## ${name}\n\n${view(name, v.example)}`));
  await expect(card(page).locator(".view")).toHaveCount(Object.keys(views).length, {
    timeout: 15_000,
  });
  await expect(card(page).locator(".recharts-surface").first()).toBeVisible();
  await expect(card(page).locator("pre")).toHaveCount(0);
  expect(broken).toEqual([]);
});

test("a slider changes the figures, the table, the chart and the sentences of the answer", async ({
  page,
}) => {
  await show(
    page,
    view("controls", {
      inputs: [{ name: "people", label: "People", type: "slider", value: 2, min: 1, max: 8, step: 1 }],
    }),
    view("stats", { items: [{ label: "In all", value: "= people * 40", unit: "EUR" }] }),
    view("table", {
      columns: [{ label: "What" }, { label: "Cost", type: "number", unit: "EUR" }],
      rows: [["Trains", "= people * 34"]],
    }),
    "Each pays {= 120 / people | EUR}.",
  );
  await expect(card(page)).toContainText("€80");
  const slider = card(page).getByRole("slider", { name: "People" });
  await slider.press("ArrowRight");
  await slider.press("ArrowRight");
  await expect(card(page)).toContainText("€160");
  await expect(card(page).getByRole("cell", { name: "€136" })).toBeVisible();
  await expect(card(page)).toContainText("Each pays €30.");
  await card(page).getByRole("button", { name: "Back to the first values" }).click();
  await expect(card(page)).toContainText("Each pays €60.");
});

test("an answer chosen is the next message, once", async ({ page }) => {
  const sent = await sentFrom(page);
  await show(
    page,
    view("choices", { question: "Which day?", options: [{ label: "Friday" }, { label: "Sunday" }] }),
  );
  await card(page).getByRole("button", { name: "Sunday" }).click();
  await expect.poll(async () => (await sent()).length).toBe(2);
  expect(JSON.stringify((await sent())[1])).toContain("Sunday");
});

test("an answer that needs something asks for it before it is sent", async ({ page }) => {
  const sent = await sentFrom(page);
  await show(
    page,
    view("choices", {
      question: "How do we go on?",
      options: [
        { label: "I give you my email", recommended: true, asks: [{ label: "Email address", type: "text" }] },
        { label: "Later" },
      ],
    }),
  );
  await card(page).getByRole("button", { name: "I give you my email" }).click();
  const field = card(page).getByRole("textbox", { name: "Email address" });
  await expect(field).toBeFocused();
  expect((await sent()).length).toBe(1);
  const send = card(page).getByRole("button", { name: "Send" });
  await expect(send).toBeDisabled();
  await field.fill("ada@example.test");
  await send.click();
  await expect.poll(async () => (await sent()).length).toBe(2);
  expect(JSON.stringify((await sent())[1])).toContain(
    "I give you my email\\nEmail address: ada@example.test",
  );
});

test("what the assistant advises comes first, and one's own answer is welcome", async ({ page }) => {
  const sent = await sentFrom(page);
  await show(
    page,
    view("choices", {
      question: "Which day?",
      options: [{ label: "Friday" }, { label: "Sunday", recommended: true }],
      other: true,
    }),
  );
  const answers = card(page).getByRole("group", { name: "Which day?" }).getByRole("button");
  await expect(answers).toHaveText(["Sunday Recommended", "Friday", "Another answer…"]);
  await answers.last().click();
  const send = card(page).getByRole("button", { name: "Send" });
  await expect(send).toBeDisabled();
  await card(page).getByRole("textbox", { name: "Your answer" }).fill("Monday morning");
  await send.click();
  await expect.poll(async () => (await sent()).length).toBe(2);
  expect(JSON.stringify((await sent())[1])).toContain("Monday morning");
});

test("a few options are all in view, one or several to choose", async ({ page }) => {
  const sent = await sentFrom(page);
  await show(
    page,
    view("form", {
      fields: [
        { label: "Seat", type: "radio", options: ["Aisle", "Window"], recommended: "Window", required: true },
        { label: "Extras", type: "many", options: ["Meal", "Bike"], other: true },
      ],
    }),
  );
  const seat = card(page).getByRole("radiogroup", { name: "Seat" });
  await expect(seat.getByRole("radio").first()).toHaveAccessibleName(/Window/);
  await seat.getByRole("radio", { name: "Aisle" }).check();
  await seat.getByRole("radio", { name: /Window/ }).check();
  await expect(seat.getByRole("radio", { name: "Aisle" })).not.toBeChecked();
  const extras = card(page).getByRole("group", { name: "Extras" });
  await extras.getByRole("checkbox", { name: "Bike" }).check();
  await extras.getByRole("checkbox", { name: "Another answer…" }).check();
  await extras.getByRole("textbox", { name: "Your answer" }).fill("A window that opens");
  await card(page).getByRole("button", { name: "Send" }).click();
  await expect.poll(async () => (await sent()).length).toBe(2);
  const message = JSON.stringify((await sent())[1]);
  expect(message).toContain("Seat: Window");
  expect(message).toContain("Extras: Bike, A window that opens");
});

test("a form is sent in words, when what it needs is there", async ({ page }) => {
  const sent = await sentFrom(page);
  await show(
    page,
    view("form", {
      title: "Your trip",
      fields: [
        { label: "Where to?", type: "text", required: true },
        { label: "With a bike", type: "switch" },
      ],
    }),
  );
  const send = card(page).getByRole("button", { name: "Send" });
  await expect(send).toBeDisabled();
  await card(page).getByRole("textbox", { name: "Where to?" }).fill("Porto");
  await send.click();
  await expect.poll(async () => (await sent()).length).toBe(2);
  const message = JSON.stringify((await sent())[1]);
  expect(message).toContain("Where to?");
  expect(message).toContain("Porto");
  expect(message).toContain("With a bike");
});

test("a table is sorted, searched and saved", async ({ page }) => {
  const rows = Array.from({ length: 24 }, (_, i) => [`Train ${i + 1}`, (i * 7) % 24]);
  await show(
    page,
    view("table", {
      title: "Trains",
      columns: [{ label: "Name" }, { label: "Price", type: "number" }],
      rows,
    }),
  );
  const first = () => card(page).locator("tbody tr").first();
  await card(page).getByRole("button", { name: "Price" }).click();
  await expect(first()).toContainText("Train 1");
  await card(page).getByRole("button", { name: "Price" }).click();
  await expect(first()).toContainText("23");
  await expect(card(page)).toContainText("24 rows");
  await card(page).getByRole("textbox", { name: "Search in the table" }).fill("train 24");
  await expect(card(page).locator("tbody tr")).toHaveCount(1);
  const [file] = await Promise.all([
    page.waitForEvent("download"),
    card(page).getByRole("button", { name: "Save as a CSV file" }).click(),
  ]);
  expect(file.suggestedFilename()).toBe("Trains.csv");
});

test("the numbers of a chart can be read", async ({ page }) => {
  await show(page, view("chart", views.chart!.example));
  await card(page).getByRole("button", { name: "Show the numbers" }).click();
  await expect(card(page).getByRole("columnheader", { name: "With interest" })).toBeVisible();
});

test("a quiz says what was right, and a list keeps what is ticked", async ({ page }) => {
  await show(page, view("quiz", views.quiz!.example), view("checklist", views.checklist!.example));
  await card(page).getByRole("button", { name: "Porto" }).click();
  await expect(card(page).getByRole("img", { name: "Wrong answer" })).toBeVisible();
  await expect(card(page)).toContainText("Since 1255.");
  await card(page).getByRole("checkbox", { name: "Coat" }).check();
  await expect(card(page)).toContainText("2 of 2");
});

test("what is not a view stays readable, and the rest of the answer too", async ({ page }) => {
  await show(page, '```view:chart\n{"type": "spiral"}\n```', "```view:hologram\n{}\n```", "The end.");
  await expect(card(page).locator("pre")).toHaveCount(2);
  await expect(card(page)).toContainText("The end.");
});

test("a scene turns with the keys and plays when asked, never by itself", async ({ page }) => {
  await show(page, view("scene", views.scene!.example));
  const stage = card(page).getByTestId("scene");
  await expect(stage).toHaveAccessibleName("A ball that drops: Ball");
  // By the graphics card, or as lines where this browser has none.
  await expect(stage.locator("canvas, svg.scene-svg").first()).toBeVisible({ timeout: 15_000 });
  const slider = card(page).getByRole("slider", { name: "Moment of the scene" });
  await expect(slider).toHaveAttribute("aria-valuenow", "0");
  const before = await stage.screenshot();
  await stage.press("ArrowRight");
  await stage.press("ArrowRight");
  await expect.poll(async () => (await stage.screenshot()).equals(before)).toBe(false);
  await expect(slider).toHaveAttribute("aria-valuenow", "0");
  await card(page).getByRole("button", { name: "Play", exact: true }).click();
  // Half a second long: it reaches the end, stops there, and can start again.
  await expect(slider).toHaveAttribute("aria-valuenow", "0.5");
  await expect(card(page).getByRole("button", { name: "Play", exact: true })).toBeVisible();
  await card(page).getByRole("button", { name: "Back to the first view" }).click();
});

test("a video of another site plays in the answer once asked for, and nothing is asked of it before", async ({
  page,
}) => {
  const asked: string[] = [];
  await page.route(/youtube|vimeo|spotify|video\.example/, (route) => {
    asked.push(route.request().url());
    return route.fulfill({ contentType: "text/html", body: "<p>The player</p>" });
  });
  const text = [
    "[How the tram climbs](https://www.youtube.com/watch?v=M7lc1UVf-VE&t=1m30s)",
    "Read https://vimeo.com/76979871 too.",
    "https://video.example.org/w/kkGMgK9ZtnKfYAgnEtQxbv",
    "https://other.example/w/kkGMgK9ZtnKfYAgnEtQxbv",
  ];
  await ask(page, [...started, answer(text.join("\n\n")), succeeded], undefined, undefined, {
    features: ["outside_media"],
    video_sites: ["video.example.org"],
  });
  // Alone on its line, on a platform this instance plays: the others stay links.
  await expect(card(page).getByRole("button", { name: "Play here" })).toHaveCount(2);
  await expect(card(page).locator("iframe")).toHaveCount(0);
  expect(asked).toEqual([]);

  await card(page).getByRole("button", { name: "Play here" }).first().click();
  const player = card(page).locator('iframe[title="How the tram climbs"]');
  await expect(player).toHaveAttribute(
    "src",
    "https://www.youtube-nocookie.com/embed/M7lc1UVf-VE?autoplay=1&start=90",
  );
  await expect.poll(() => asked.length).toBe(1);
  await card(page).getByRole("button", { name: "Close the player" }).click();
  await expect(player).toHaveCount(0);
});

test("where the players of other sites are off, their links stay links", async ({ page }) => {
  await ask(page, [...started, answer("https://youtu.be/M7lc1UVf-VE"), succeeded], undefined, undefined, {
    features: [],
    video_sites: [],
  });
  await expect(card(page).getByRole("link", { name: /youtu\.be/ })).toBeVisible();
  await expect(card(page).getByRole("button", { name: "Play here" })).toHaveCount(0);
});

test("a map shows its streets once asked for, and nothing is asked of their service before", async ({
  page,
}) => {
  const asked: string[] = [];
  await page.route("https://tiles.openfreemap.org/**", (route) => {
    asked.push(new URL(route.request().url()).pathname);
    return route.fulfill({ json: { version: 8, sources: {}, layers: [] } });
  });
  const map = {
    points: [
      { lat: 38.71165, lng: -9.13344, label: "Castle", address: "Rua de Santa Cruz, Lisbon", rating: 4.6 },
      { lat: 38.71045, lng: -9.13306, label: "Cathedral" },
      { lat: 38.7078, lng: -9.1366, label: "Square" },
    ],
    way: "walk",
  };
  const text = `\`\`\`view:map\n${JSON.stringify(map)}\n\`\`\``;
  await ask(page, [...started, answer(text), succeeded], undefined, undefined, { features: ["maps"] });
  await expect(card(page)).toContainText("On foot: 3 stops");
  await expect(card(page).getByRole("link", { name: "Way in Google Maps" })).toHaveAttribute(
    "href",
    /waypoints=38\.71045%2C-9\.13306/,
  );
  await card(page).getByRole("button", { name: "Open in…: Castle" }).click();
  await expect(page.getByRole("menuitem", { name: "Waze" })).toHaveAttribute("href", /^https:\/\/waze\.com/);
  await page.keyboard.press("Escape");
  expect(asked).toEqual([]);

  await card(page).getByRole("button", { name: "See the streets" }).click();
  const streets = card(page).frameLocator("iframe");
  await expect(streets.getByRole("button", { name: "Cathedral" })).toBeVisible();
  // The demo opens in the dark, and so do its streets.
  expect(asked).toEqual(["/styles/fiord"]);
  await expect(card(page).locator("iframe")).toBeInViewport({ ratio: 0.9 });
  // The list and the map follow each other.
  await streets.getByRole("button", { name: "Cathedral" }).click();
  await expect(card(page).locator("li[data-chosen]")).toContainText("Cathedral");
  await card(page).getByRole("button", { name: "Castle", exact: true }).click();
  await expect(streets.locator(".pin.chosen")).toHaveAccessibleName("Castle");
  await card(page).getByRole("button", { name: "Back to the drawing" }).click();
  await expect(card(page).locator("iframe")).toHaveCount(0);
});
