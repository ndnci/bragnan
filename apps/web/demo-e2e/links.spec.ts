// Where the links of an answer lead, and where the answer comes from (ADR-0235).
import { expect, test, type Page } from "@playwright/test";
import { answer, ask, said, started, succeeded, type Event } from "./play";

const drawing = (color: string, words: string) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="720" height="377"><rect width="720" height="377" fill="${color}"/><circle cx="590" cy="90" r="46" fill="#fff" opacity=".8"/><path d="M0 377 L190 170 L330 300 L480 140 L720 377Z" fill="#fff" opacity=".35"/><text x="36" y="70" font-family="sans-serif" font-size="38" font-weight="700" fill="#fff">${words}</text></svg>`;
const mark = (color: string) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" rx="14" fill="${color}"/><circle cx="32" cy="32" r="13" fill="#fff"/></svg>`;

const COLORS: Record<string, string> = {
  tram: "#c2571a",
  rail: "#2563a8",
  weather: "#27806a",
  pass: "#8a4bb0",
};
const preview = (name: string, title: string, about: string) => ({
  title,
  about,
  site: `${name}.example`,
  picture: `https://${name}.example/cover.png`,
  icon: `https://${name}.example/icon.png`,
});
const PAGES = {
  "https://tram.example/line-28": preview(
    "tram",
    "Line 28: the tram that climbs",
    "Timetable, stops and the quiet hours of the best known tram of the city.",
  ),
  "https://rail.example/tickets": preview(
    "rail",
    "Tickets and passes",
    "Every train between Porto and Lisbon.",
  ),
  "https://weather.example/lisbon": preview("weather", "Lisbon, the next ten days", "Sun, wind and rain."),
};
const LIST = [
  "- [Line 28](https://tram.example/line-28): the ride everybody talks about, best before nine",
  "- [Trains from Porto](https://rail.example/tickets)",
  "- **[Weather](https://weather.example/lisbon)** — for the next ten days",
  "- [City pass](https://pass.example/)",
].join("\n");
const TEXT = `Start with [the tram that climbs](https://tram.example/line-28), then take the river.\n\n## Before you leave\n\n${LIST}`;

const SOURCES = [
  { url: "https://tram.example/line-28", title: "Line 28: the tram that climbs", about: null, read: true },
  {
    url: "https://rail.example/tickets",
    title: "Tickets and passes",
    about: "Every train between Porto and Lisbon.",
    read: true,
  },
  ...Array.from({ length: 10 }, (_, i) => ({
    url: `https://guide-${i + 1}.example/lisbon`,
    title: `Lisbon in three days, part ${i + 1}`,
    about: "What to see, where to sleep and how to get around.",
    read: false,
  })),
];

async function pictures(page: Page) {
  await page.route("**/api/v1/runs/*/picture?url=*", (route) => {
    const url = new URL(new URL(route.request().url()).searchParams.get("url")!);
    const name = url.hostname.split(".")[0]!;
    const color = COLORS[name] ?? "#666";
    return route.fulfill({
      contentType: "image/svg+xml",
      body: url.pathname === "/icon.png" ? mark(color) : drawing(color, name),
    });
  });
}
const step = (id: string, tool: string, title: string, summary: string): Event[] => [
  ["step.created", { step_id: id, kind: "tool", tool, title, status: "running" }],
  ["step.updated", { step_id: id, status: "succeeded", summary }],
];
const card = (page: Page) => page.getByTestId("answer-card");
const show = (page: Page, features = ["link_previews"], theme?: "dark" | "light") =>
  ask(page, [...started, answer(TEXT), succeeded], theme, undefined, { features });

test("links one after another are cards, with the words that the answer said of them", async ({ page }) => {
  await pictures(page);
  await said(page, PAGES);
  await show(page);
  const cards = card(page).getByTestId("link-cards").getByRole("listitem");
  await expect(cards).toHaveCount(4);
  await expect(cards.first().getByRole("link", { name: "Line 28" })).toHaveAttribute(
    "href",
    "https://tram.example/line-28",
  );
  await expect(cards.first()).toContainText("the ride everybody talks about");
  await expect(cards.first().locator("img").first()).toBeVisible();
  // It says something of itself only where the answer did not.
  await expect(cards.nth(1)).toContainText("Every train between Porto and Lisbon.");
  // Nothing is known of this one: its name and its site.
  await expect(cards.nth(3)).toContainText("City pass");
  await expect(cards.nth(3)).toContainText("pass.example");
  // Two on a line.
  const [one, two] = [await cards.nth(0).boundingBox(), await cards.nth(1).boundingBox()];
  expect(one!.y).toBe(two!.y);
});

test("on a phone, there is one card on a line", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await pictures(page);
  await said(page, PAGES);
  await show(page);
  const cards = card(page).getByTestId("link-cards").getByRole("listitem");
  await expect(cards).toHaveCount(4);
  const [one, two] = [await cards.nth(0).boundingBox(), await cards.nth(1).boundingBox()];
  expect(two!.y).toBeGreaterThan(one!.y + 40);
});

test("staying on a link says where it leads, and its page is asked for only then", async ({ page }) => {
  await pictures(page);
  const asked: string[] = [];
  await said(page, PAGES, asked);
  await ask(
    page,
    [...started, answer("Start with [the tram](https://tram.example/line-28)."), succeeded],
    undefined,
    undefined,
    { features: ["link_previews"] },
  );
  const link = card(page).getByRole("link", { name: "the tram" });
  await expect(link).toBeVisible();
  // What comes under a whole answer pushes it up: a pointer put on the link before would no longer be on it.
  await expect(page.getByRole("button", { name: "I do not like this answer" })).toBeVisible();
  expect(asked).toEqual([]);
  await link.hover();
  const about = page.getByTestId("link-preview");
  await expect(about).toContainText("Line 28: the tram that climbs");
  await expect(about).toContainText("tram.example");
  expect(asked).toEqual(["https://tram.example/line-28"]);
});

test("where previews are off, links stay links and nothing is asked", async ({ page }) => {
  const asked: string[] = [];
  await said(page, PAGES, asked);
  await show(page, []);
  await expect(card(page).getByRole("link", { name: "City pass" })).toBeVisible();
  await expect(card(page).getByTestId("link-cards")).toHaveCount(0);
  await card(page).getByRole("link", { name: "the tram that climbs" }).hover();
  await page.waitForTimeout(600);
  await expect(page.getByTestId("link-preview")).toHaveCount(0);
  expect(asked).toEqual([]);
});

test("the details of a request list where it looked", async ({ page }) => {
  await pictures(page);
  await said(page, { ...PAGES, sources: SOURCES });
  await ask(
    page,
    [
      ...started,
      ...step("s1", "web_search", "Search the web", "12 results"),
      ...step("s2", "web_read", "Read a web page", "tram.example"),
      answer(TEXT),
      succeeded,
    ],
    undefined,
    undefined,
    { features: ["link_previews"] },
  );
  await expect(card(page)).toBeVisible();
  await page.getByRole("button", { name: "See everything about this request" }).first().click();
  const details = page.getByRole("dialog", { name: "This request" });
  const sources = details.getByTestId("run-sources").getByRole("listitem");
  await expect(sources).toHaveCount(8);
  await expect(sources.first()).toContainText("Opened");
  await details.getByRole("button", { name: "Show all of them (12)" }).click();
  await expect(sources).toHaveCount(12);
});

const spent: Event = [
  "usage",
  { model: "small-model", tokens_in: 18_200, tokens_out: 1_460, cost_micros: 31_200, currency: "USD" },
];

test("while a request works, its details say what it spent of its budget, and it can be stopped", async ({
  page,
}) => {
  await said(page, {
    run: {
      status: "running",
      finished_at: null,
      cost_micros: 31_200,
      budget_micros: 40_000,
      spent_micros: 31_200,
      time_limit_min: 60,
      worked_min: 12,
    },
  });
  await ask(page, [...started, ...step("s1", "web_search", "Search the web", "12 results"), spent]);
  // Nothing is answered yet: its steps open them.
  await page.getByTestId("run-stages").getByRole("button").first().click();
  const details = page.getByRole("dialog", { name: "This request" });
  await expect(details.getByTestId("run-facts")).toContainText(/Cost\$0\.03 of \$0\.04/);
  await expect(details.getByTestId("run-facts")).toContainText("of 1 hour");
  await expect(details.getByRole("button", { name: "Pause" })).toBeVisible();
  await expect(details.getByRole("button", { name: "Stop" })).toBeVisible();
});

test("once a request is over, its details say what it cost, and nothing is left to stop", async ({
  page,
}) => {
  await said(page, { run: { status: "succeeded", cost_micros: 31_200 } });
  await ask(page, [...started, spent, answer("Take the tram."), succeeded]);
  await page.getByRole("button", { name: "See everything about this request" }).first().click();
  const details = page.getByRole("dialog", { name: "This request" });
  await expect(details.getByTestId("run-facts")).toContainText(/Cost\$0\.03/);
  await expect(details.getByRole("button", { name: "Pause" })).toHaveCount(0);
  await expect(details.getByRole("button", { name: "Stop" })).toHaveCount(0);
});
