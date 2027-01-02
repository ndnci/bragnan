// Pages (ADR-0260): the other side of the home screen, all of them at once, what one holds and how it is arranged.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { goesAs } from "./play";

/** Only to look at it: where the pictures go, when they are asked for. */
const SHOTS = process.env.SKY_SHOTS;
const shot = (page: Page, name: string) =>
  SHOTS ? page.screenshot({ path: `${SHOTS}/${name}.png`, animations: "disabled" }) : undefined;

async function open(page: Page, at = "./") {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(at);
}

/**
 * The demo answers at once, from the page itself. Here the requests of the API that match wait, so that what is shown
 * meanwhile can be looked at. Called before `open`.
 */
async function slowed(page: Page, pattern: string, ms: number) {
  await page.addInitScript(
    ([matching, wait]) => {
      let real = window.fetch;
      const matches = new RegExp(matching);
      Object.defineProperty(window, "fetch", {
        configurable: true,
        set: (given: typeof fetch) => {
          real = given;
        },
        get: () => async (input: RequestInfo | URL, init?: RequestInit) => {
          const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
          if (matches.test(url)) await new Promise((done) => setTimeout(done, wait));
          return real(input, init);
        },
      });
    },
    [pattern, ms] as const,
  );
}

/** Where each widget is, by kind, in the order they are read. */
const places = (of: Locator) =>
  of.evaluateAll((tiles) =>
    tiles
      .map((tile) => {
        const { x, y, width, height } = tile.getBoundingClientRect();
        return { kind: (tile as HTMLElement).dataset.kind, x, y, width, height };
      })
      .sort((a, b) => a.y - b.y || a.x - b.x),
  );

const tile = (page: Page, name: string) => page.getByRole("region", { name, exact: true });
const left = async (of: Locator) => Math.round((await of.boundingBox())!.x);
const top = async (of: Locator) => Math.round((await of.boundingBox())!.y);

test("the home screen turns over to the pages, and back to where it was", async ({ page }) => {
  await open(page);
  const composer = page.locator(".composer-bar");
  await expect(composer).toBeVisible();
  await page.getByRole("button", { name: "Your pages", exact: true }).click();
  await expect(page).toHaveURL(/\/pages\/?$/);
  await expect(composer).toHaveCount(0);
  const cards = page.getByTestId("page-card");
  await expect(cards).toHaveCount(5);
  await cards.filter({ hasText: "My day" }).getByRole("button").first().click();
  await expect(page.getByRole("heading", { level: 1, name: "My day" })).toBeVisible();
  await expect(page.getByTestId("page-tile")).toHaveCount(5);

  // The keyboard turns it too, and once more.
  await page.keyboard.press("Alt+KeyP");
  await expect(composer).toBeVisible();
  await page.keyboard.press("Alt+KeyP");
  await expect(cards).toHaveCount(5);
  await expect(page.getByText("Not part of the demo")).toHaveCount(0);
});

test("a widget is moved and resized, with the pointer and with the keyboard", async ({ page }) => {
  await open(page, "./pages/");
  await page
    .getByTestId("page-card")
    .filter({ hasText: "House repairs" })
    .getByRole("button")
    .first()
    .click();
  const table = tile(page, "Quotes for the house");
  const note = tile(page, "To ask");
  await expect(table.getByText("Atelier Moreau")).toBeVisible();
  const [before, noteBefore] = [await left(table), await left(note)];
  expect(noteBefore).toBeGreaterThan(before);

  await page.getByRole("button", { name: "Arrange" }).click();
  // By its title, to the left edge: the table goes under it.
  const head = (await note.getByRole("heading").boundingBox())!;
  await page.mouse.move(head.x + 10, head.y + 8);
  await page.mouse.down();
  await page.mouse.move(before + 60, head.y + 8, { steps: 8 });
  await page.mouse.up();
  await expect.poll(() => left(note)).toBe(before);
  await expect.poll(async () => (await top(table)) > (await top(note))).toBe(true);

  // One column to the right with an arrow, and one column wider with Shift.
  const wide = (await note.boundingBox())!.width;
  await note.focus();
  await page.keyboard.press("ArrowRight");
  await expect.poll(() => left(note)).toBeGreaterThan(before + 40);
  await page.keyboard.press("Shift+ArrowRight");
  await expect.poll(async () => (await note.boundingBox())!.width).toBeGreaterThan(wide + 40);
  await expect(page.getByRole("status").filter({ hasText: "To ask: column 2" })).toHaveCount(1);
  await page.getByRole("button", { name: "Done" }).click();
  await expect(page.getByRole("button", { name: "Arrange" })).toBeVisible();
});

test("the picture behind a page is seen under its widgets, faded, and taken off", async ({ page }) => {
  await open(page, "./pages/");
  const card = page.getByTestId("page-card").filter({ hasText: "Lisbon" });
  await expect(card.getByTestId("page-behind")).toBeVisible();
  await card.getByRole("button").first().click();
  await expect(page.getByRole("heading", { level: 1, name: "Lisbon" })).toBeVisible();
  const behind = page.getByRole("main").getByTestId("page-behind");
  await expect(behind).toHaveAttribute("data-fit", "fill");

  await page.getByRole("button", { name: "Settings", exact: true }).click();
  const form = page.getByRole("dialog", { name: "Settings of this page" });
  await form.getByRole("radiogroup", { name: "How it is placed" }).getByText("Whole").click();
  await form.getByRole("radiogroup", { name: "How much it fades" }).getByText("A lot").click();
  await form.getByRole("switch", { name: "Blurred" }).check({ force: true });
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form).toHaveCount(0);
  await expect(behind).toHaveAttribute("data-fit", "whole");
  await expect(behind).toHaveAttribute("data-blurred", "true");

  // One of the photos that come with Bragnan takes its place, shown as the one before was.
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  await expect(form.getByRole("radio", { name: "Lisbon" })).toBeChecked();
  await form.getByRole("radio", { name: "Sea" }).check({ force: true });
  await form.getByRole("button", { name: "Save" }).click();
  await expect(behind).toHaveAttribute("style", /backgrounds\/sea\.webp/);
  await expect(behind).toHaveAttribute("data-fit", "whole");

  await page.getByRole("button", { name: "Settings", exact: true }).click();
  await form.getByRole("button", { name: "Take the picture off" }).click();
  await form.getByRole("button", { name: "Save" }).click();
  await expect(behind).toHaveCount(0);
});

test("a page is asked of Bragnan where one is made, and the request is read before it leaves", async ({
  page,
}) => {
  await open(page, "./pages/");
  await page.getByRole("button", { name: "New page" }).click();
  const made = page.getByRole("dialog", { name: "New page" });
  await expect(made.getByRole("textbox")).toHaveCount(0);
  await made.getByRole("button", { name: /^Ask Bragnan/ }).click();
  const ask = page.getByRole("form", { name: "Ask Bragnan to make it" });
  await expect(ask.getByRole("button", { name: "Prepare the request" })).toBeDisabled();
  // An idea is a beginning: it is changed like what one writes.
  await ask.getByRole("button", { name: /^My week/ }).click();
  const wish = ask.getByRole("textbox");
  await expect(wish).toHaveValue("My week: calendar, tasks and weather");
  await wish.fill("My garden and the weather");
  await ask.getByRole("button", { name: "Prepare the request" }).click();
  // On the home screen, written and not sent.
  await expect(page).not.toHaveURL(/\/pages\//);
  await expect(page.getByText("Make me a page: My garden and the weather")).toBeVisible();
});

for (const [theme, width] of [
  ["dark", 1280],
  ["light", 1280],
  ["light", 390],
] as const)
  test(`a new page is made one step at a time, ${theme}, ${width} px wide`, async ({ page }) => {
    await page.setViewportSize({ width, height: 860 });
    await goesAs(page, [], theme);
    await open(page, "./pages/");
    await page.getByRole("button", { name: "New page" }).click();
    const form = page.getByRole("dialog", { name: "New page" });
    await shot(page, `steps-1-${theme}-${width}`);
    await form.getByRole("button", { name: /^Ask Bragnan/ }).click();
    await shot(page, `steps-ask-${theme}-${width}`);
    await form.getByRole("button", { name: "Back" }).click();
    await form.getByRole("button", { name: /^A budget/ }).click();
    await expect(form.getByLabel("Name")).toHaveValue("A budget");
    await form.getByLabel("Name").fill("Our budget");
    await shot(page, `steps-2-${theme}-${width}`);

    // What was written is still there after a look at the other steps.
    await form.getByRole("button", { name: "Back" }).click();
    await expect(form.getByRole("button", { name: /^A budget/ })).toHaveAttribute("aria-pressed", "true");
    await form.getByRole("button", { name: /^A budget/ }).click();
    await expect(form.getByLabel("Name")).toHaveValue("Our budget");

    // The photo that is chosen is taken off by pressing it again.
    await form.getByRole("button", { name: "Add a picture" }).click();
    const photo = form.getByRole("radiogroup", { name: "Ready to use" }).getByRole("radio").first();
    await photo.click({ force: true });
    await expect(photo).toBeChecked();
    await shot(page, `steps-3-${theme}-${width}`);
    await photo.click({ force: true });
    await expect(photo).not.toBeChecked();
    await expect(form.getByRole("button", { name: "Take the picture off" })).toHaveCount(0);

    await form.getByRole("button", { name: "Create the page" }).click();
    await expect(page.getByRole("heading", { level: 1, name: "Our budget" })).toBeVisible();
    await expect(page.getByTestId("page-tile")).toHaveCount(6);
    await expect(page.getByText("€1,008.80").first()).toBeVisible();
    await shot(page, `made-budget-${theme}-${width}`);
  });

test("what one widget changes, the others follow at once", async ({ page }) => {
  await open(page, "./pages/");
  await page.getByTestId("page-card").filter({ hasText: "Garden party" }).getByRole("button").first().click();
  await expect(page.getByRole("heading", { level: 1, name: "Garden party" })).toBeVisible();
  const note = page.getByTestId("page-tile").filter({ hasText: "Chairs for" });
  await expect(note).toContainText("Chairs for 24");
  // 24 at 18 €, and 120 € beside.
  await expect(note).toContainText("552");
  await page.getByRole("slider", { name: "Guests" }).focus();
  await page.keyboard.press("ArrowRight");
  await expect(note).toContainText("Chairs for 25");
  await expect(note).toContainText("570");

  // The same data, in the settings of the page.
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  const settings = page.getByRole("dialog", { name: "Settings of this page" });
  await settings.getByRole("tab", { name: "Data" }).click();
  await expect(settings.getByRole("listitem").filter({ hasText: "{{guests}}" })).toContainText("25");
  await settings.getByRole("button", { name: "Change “Guests”" }).click();
  const form = page.getByRole("dialog", { name: "Change this data" });
  await form.getByLabel("Most", { exact: true }).fill("80");
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form).toHaveCount(0);

  await settings.getByRole("button", { name: "New data" }).click();
  const made = page.getByRole("dialog", { name: "New data" });
  await made.getByRole("textbox", { name: "Name", exact: true }).fill("Tables");
  await made.getByText("A formula", { exact: true }).click();
  await made.getByRole("textbox", { name: "Formula", exact: true }).fill("ceil(guests / 6)");
  await made.getByRole("button", { name: "Create" }).click();
  await expect(settings.getByRole("listitem").filter({ hasText: "{{tables}}" })).toContainText("5");
});

test("tasks and the calendar keep to the days one chooses", async ({ page }) => {
  await open(page, "./pages/");
  await page
    .getByTestId("page-card")
    .filter({ hasText: "House repairs" })
    .getByRole("button")
    .first()
    .click();
  const add = async (kind: string, days: string) => {
    await page.getByRole("button", { name: "Add a widget" }).click();
    await page
      .getByRole("dialog", { name: "Add a widget" })
      .getByRole("button", { name: new RegExp(`^${kind}`) })
      .click();
    const form = page.getByRole("dialog", { name: kind });
    await form.getByRole("combobox", { name: "Which days" }).click();
    await page.getByRole("option", { name: days }).click();
    await shot(page, `days-form-${kind}`);
    await form.getByRole("button", { name: "Add a widget" }).click();
    await expect(form).toHaveCount(0);
  };
  // Two of them on one page, each with its days.
  await add("Tasks", "Today");
  await add("Tasks", "Tomorrow");
  await add("Calendar", "Tomorrow");
  for (const name of ["Tasks · Today", "Tasks · Tomorrow", "Calendar · Tomorrow"])
    await expect(tile(page, name)).toBeVisible();
  const lines = (name: string) => tile(page, name).getByRole("listitem");
  const today = await lines("Tasks · Today").allInnerTexts();
  const tomorrow = await lines("Tasks · Tomorrow").allInnerTexts();
  expect(today.filter((line) => tomorrow.includes(line))).toEqual([]);
  await tile(page, "Calendar · Tomorrow").scrollIntoViewIfNeeded();
  await shot(page, "days-page");
});

for (const theme of ["light", "dark"] as const)
  test(`a change to a page is asked of Bragnan from the page itself, ${theme}`, async ({ page }) => {
    await goesAs(page, [], theme);
    await open(page, "./pages/");
    await page.getByTestId("page-card").filter({ hasText: "Lisbon" }).getByRole("button").first().click();
    const button = page.getByRole("button", { name: "Ask Bragnan", exact: true });
    await shot(page, `ask-bar-${theme}`);
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(button).toBeVisible();
    // The name of the page is whole beside its buttons.
    const name = page.getByRole("heading", { level: 1, name: "Lisbon" });
    expect(await name.evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await shot(page, `ask-bar-phone-${theme}`);
    await button.click();
    const ask = page.getByRole("dialog", { name: "Ask Bragnan" });
    await ask.getByRole("button", { name: /^Only show what is for today/ }).click();
    await shot(page, `ask-phone-${theme}`);
    await page.setViewportSize({ width: 1280, height: 860 });
    await shot(page, `ask-${theme}`);
    await ask.getByRole("textbox").fill("The tasks of today only");
    await ask.getByRole("button", { name: "Prepare the request" }).click();
    // On the home screen, written and not sent.
    await expect(page).not.toHaveURL(/\/pages\//);
    await expect(page.getByText(/The tasks of today only/)).toBeVisible();
  });

test("a page is made, filled, and deleted after a question", async ({ page }) => {
  await open(page, "./pages/");
  await page.getByRole("button", { name: "New page" }).click();
  const form = page.getByRole("dialog", { name: "New page" });
  await form.getByRole("button", { name: /^Empty/ }).click();
  await form.getByLabel("Name").fill("Trip");
  await form.getByRole("button", { name: "Create the page" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Trip" })).toBeVisible();

  await page.getByRole("button", { name: "Add a widget" }).click();
  const list = page.getByRole("dialog", { name: "Add a widget" });
  await list.getByRole("searchbox").fill("text you write");
  await list.getByRole("button", { name: /^Note/ }).click();
  const note = page.getByRole("dialog", { name: "Note" });
  await note.getByLabel("Text").fill("Tickets **before Friday**");
  await note.getByRole("button", { name: "Add a widget" }).click();
  await expect(page.getByTestId("page-tile")).toContainText("Tickets before Friday");

  // What a page needs once is not offered twice.
  await page.getByRole("button", { name: "Add a widget" }).click();
  await list.getByRole("button", { name: /^Waiting for you/ }).click();
  await expect(page.getByTestId("page-tile")).toHaveCount(2);
  await page.getByRole("button", { name: "Add a widget" }).click();
  await expect(list.getByRole("button", { name: /^Note/ })).toBeVisible();
  await expect(list.getByRole("button", { name: /^Waiting for you/ })).toHaveCount(0);
  await page.keyboard.press("Escape");

  await page.getByRole("button", { name: "All your pages" }).click();
  const card = page.getByTestId("page-card").filter({ hasText: "Trip" });
  await card.getByRole("button", { name: /Change or delete/ }).click();
  await page.getByRole("menuitem", { name: "Delete the page" }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(card).toHaveCount(0);
});

test("a page opens first when the person says so, and the home screen is back when they want it", async ({
  page,
}) => {
  await open(page, "./account/home");
  const dialog = page.getByRole("dialog");
  const first = dialog.getByRole("combobox", { name: "What opens first" });
  await expect(first).toContainText("The home screen");
  await first.click();
  await page.getByRole("option", { name: "House repairs" }).click();
  await expect(first).toContainText("House repairs");

  // It opens the next time they come: nothing moves now.
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(page.locator(".composer-bar")).toBeVisible();
  await page.keyboard.press("Alt+KeyP");
  const card = (name: string) => page.getByTestId("page-card").filter({ hasText: name });
  const menu = (name: string) => card(name).getByRole("button", { name: /Change or delete/ });
  await expect(card("House repairs").getByText("Opens first")).toBeVisible();

  // From the menu of a card: another one, then the home screen again.
  await menu("My day").click();
  await page.getByRole("menuitem", { name: /^Open this page first/ }).click();
  await expect(card("My day").getByText("Opens first")).toBeVisible();
  await expect(card("House repairs").getByText("Opens first")).toHaveCount(0);
  await menu("My day").click();
  await page.getByRole("menuitem", { name: /^Open the home screen first/ }).click();
  await expect(page.getByText("Opens first")).toHaveCount(0);
});

test("a page holds the explorer of the files, and a shortcut to one of them @recording", async ({ page }) => {
  await open(page, "./pages/");
  await page.getByRole("button", { name: "New page" }).click();
  const form = page.getByRole("dialog", { name: "New page" });
  await form.getByRole("button", { name: /^Empty/ }).click();
  await form.getByLabel("Name").fill("Desk");
  await form.getByRole("button", { name: "Create the page" }).click();

  // The explorer, on a folder of its own, that comes back where it was left.
  await page.getByRole("button", { name: "Add a widget" }).click();
  const list = page.getByRole("dialog", { name: "Add a widget" });
  await list.getByRole("button", { name: /^Files and folders/ }).click();
  const options = page.getByRole("dialog", { name: "Files and folders" });
  await options.getByRole("button", { name: "Folder" }).click();
  const folders = page.getByRole("dialog", { name: "Choose a folder" });
  await folders.getByRole("option", { name: "Trip to Lisbon" }).click();
  await folders.getByRole("button", { name: "Choose", exact: true }).click();
  await options.getByRole("switch", { name: /^Come back to the last folder/ }).click();
  await options.getByRole("button", { name: "Add a widget" }).click();
  const explorer = page.getByTestId("page-tile").first();
  await expect(explorer.getByRole("option", { name: "Packing list.md" })).toBeVisible();
  await explorer.getByRole("option", { name: "Packing list.md" }).dblclick();
  await expect(page).toHaveURL(/\/files\//);
  await page.goBack();

  // One file: a press opens it.
  await page.getByRole("button", { name: "Add a widget" }).click();
  await list.getByRole("button", { name: /^Shortcut to a file/ }).click();
  const shortcut = page.getByRole("dialog", { name: "Shortcut to a file" });
  await shortcut.getByRole("button", { name: "File" }).click();
  const files = page.getByRole("dialog", { name: "Choose a file" });
  await files.getByRole("option", { name: "Trip to Lisbon" }).dblclick();
  await files.getByRole("option", { name: /^Lisbon, day by day\.md/ }).dblclick();
  await shortcut.getByRole("button", { name: "Add a widget" }).click();
  const card = page.getByTestId("page-tile").nth(1);
  await card.getByRole("button", { name: /^Lisbon, day by day\.md/ }).click();
  await expect(page.getByRole("dialog", { name: "Files" })).toContainText("Lisbon, day by day");
});

test("on a phone, widgets are one under the other and arrows change their order", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page, "./pages/");
  await page
    .getByTestId("page-card")
    .filter({ hasText: "House repairs" })
    .getByRole("button")
    .first()
    .click();
  const table = tile(page, "Quotes for the house");
  const note = tile(page, "To ask");
  await expect(table).toBeVisible();
  expect(await left(table)).toBe(await left(note));
  expect(await top(table)).toBeLessThan(await top(note));
  await page.getByRole("button", { name: "Arrange" }).click();
  await page.getByRole("button", { name: "Move “To ask” up" }).click();
  await expect.poll(async () => (await top(note)) < (await top(table))).toBe(true);
  // Nothing goes past the edge.
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});

test("on a phone, a countdown is whole", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page, "./pages/");
  await page.getByTestId("page-card").filter({ hasText: "Lisbon" }).getByRole("button").first().click();
  const body = tile(page, "Countdown").locator(".page-tile-body");
  await expect(body.getByText("days left")).toBeVisible();
  // Its number and its words are inside the widget, not cut by its edge.
  expect(await body.evaluate((el) => el.scrollHeight - el.clientHeight)).toBeLessThanOrEqual(1);
  const words = (await body.getByText("days left").boundingBox())!;
  const edge = (await body.boundingBox())!;
  expect(words.y + words.height).toBeLessThanOrEqual(edge.y + edge.height);
});

test("who runs the server sees its state on a page", async ({ page }) => {
  await open(page, "./pages/");
  await page.getByTestId("page-card").filter({ hasText: "My day" }).getByRole("button").first().click();
  await page.getByRole("button", { name: "Add a widget" }).click();
  const list = page.getByRole("dialog", { name: "Add a widget" });
  // The demo has no server to type on: its terminal is off, so it is not offered.
  await expect(list.getByRole("button", { name: /^Terminal/ })).toHaveCount(0);
  await list.getByRole("button", { name: /^Server/ }).click();
  const server = tile(page, "Server");
  await expect(server.getByRole("progressbar")).toHaveCount(3);
  await server.getByRole("button", { name: /to look at|is working/ }).click();
  await expect(page).toHaveURL(/health/);
});

test("a list is ticked on its page, and a map follows the data it shows", async ({ page }) => {
  await open(page, "./pages/");
  await page.getByTestId("page-card").filter({ hasText: "Lisbon" }).getByRole("button").first().click();
  const list = tile(page, "To pack");
  await list.getByRole("textbox", { name: "Add a line" }).fill("Tickets");
  await page.keyboard.press("Enter");
  const tickets = list.getByRole("checkbox", { name: "Tickets" });
  await tickets.click();
  await expect(tickets).toBeChecked();
  await expect(list.getByText("3 done")).toBeVisible();

  const map = tile(page, "What to see");
  await expect(map.getByText("Belém Tower").first()).toBeVisible();
  await expect(map.getByRole("button", { name: "See where I am" })).toBeVisible();
});

test("a button changes data, and every widget that shows it follows", async ({ page }) => {
  await open(page, "./pages/");
  await page.getByTestId("page-card").filter({ hasText: "Garden party" }).getByRole("button").first().click();
  await expect(tile(page, "To order").getByText("Chairs for 24")).toBeVisible();
  const more = page.getByRole("button", { name: "One more guest" });
  await more.hover();
  await expect(page.getByRole("tooltip")).toContainText("Changes “Guests” by +1");
  await more.click();
  await expect(tile(page, "To order").getByText("Chairs for 25")).toBeVisible();
  // One vote each: another choice takes the place of the first.
  await page.getByRole("radio", { name: "Jazz" }).click();
  await expect(page.getByRole("radio", { name: "Jazz" })).toBeChecked();
  await expect(page.getByRole("radio", { name: "Songs everyone knows" })).not.toBeChecked();
  await expect(page.getByText("3 votes")).toBeVisible();
  // A question is only written: the person sends it.
  await page.getByRole("button", { name: "Ideas for the menu" }).click();
  await expect(page.getByRole("textbox").first()).toHaveValue(/Which dishes can I prepare/);
});

test("the rows of a table are drawn, a film is there at once, and a timeline has the calendar", async ({
  page,
}) => {
  const asked: string[] = [];
  await page.route("https://www.youtube-nocookie.com/**", (route) => {
    asked.push(route.request().url());
    return route.fulfill({ contentType: "text/html", body: "<p>The player</p>" });
  });
  await open(page, "./pages/");
  await page
    .getByTestId("page-card")
    .filter({ hasText: "House repairs" })
    .getByRole("button")
    .first()
    .click();
  const chart = tile(page, "The prices side by side");
  await expect(chart.getByText("Atelier Moreau").first()).toBeVisible();
  // The list beside a donut names its parts.
  await expect(
    tile(page, "Price quotes by status").getByRole("listitem").filter({ hasText: "Received" }),
  ).toBeVisible();

  await page.goBack();
  await page.getByTestId("page-card").filter({ hasText: "At a glance" }).getByRole("button").first().click();
  await expect(tile(page, "The weeks to come").getByRole("button").first()).toBeVisible();
  const film = tile(page, "Film for tonight");
  await film.scrollIntoViewIfNeeded();
  await expect(film.locator('iframe[title="Film for tonight"]')).toHaveCount(1);
  await expect.poll(() => asked.length).toBe(1);
  // It waits for whoever looks at it.
  expect(asked[0]).not.toMatch(/autoplay=1/);
  await expect(film.getByRole("button", { name: "Play here" })).toHaveCount(0);

  // Code draws in a frame of its own.
  const moon = tile(page, "The moon tonight");
  await moon.scrollIntoViewIfNeeded();
  await expect(moon.frameLocator("iframe").locator("#moon path")).toHaveCount(1);
});

test("a chart is drawn in many ways, and split by a second column", async ({ page }) => {
  await open(page, "./pages/");
  await page.getByTestId("page-card").filter({ hasText: "My day" }).getByRole("button").first().click();
  await page.getByRole("button", { name: "Add a widget" }).first().click();
  const window = page.getByRole("dialog");
  await window.getByRole("button", { name: /^Chart/ }).click();
  await window.getByRole("combobox", { name: "Table" }).click();
  await page.getByRole("option").first().click();
  const drawn = window.getByRole("combobox", { name: "Drawn as" });
  await drawn.click();
  await expect(page.getByRole("option")).toHaveCount(10);
  await page.getByRole("option", { name: /^Stacked bars/ }).click();
  await window.getByRole("combobox", { name: "For each" }).click();
  await page.getByRole("option", { name: "Company" }).click();
  await window.getByRole("combobox", { name: "Split by" }).click();
  await page.getByRole("option", { name: "Where it is" }).click();
  const preview = window.getByRole("region", { name: "The chart as it will be" });
  await expect(preview.getByText("Received").filter({ visible: true }).first()).toBeVisible();
  // Shares have one column only.
  await drawn.click();
  await page.getByRole("option", { name: /^Donut/ }).click();
  await expect(window.getByRole("combobox", { name: "Split by" })).toHaveCount(0);
});

test("pasted code runs away from the account, and a frame of a site is better as a site", async ({
  page,
}) => {
  await page.route("https://map.example.org/**", (route) =>
    route.fulfill({ contentType: "text/html", body: "<p>A map</p>" }),
  );
  await open(page, "./pages/");
  await page.getByTestId("page-card").filter({ hasText: "My day" }).getByRole("button").first().click();
  await page.getByRole("button", { name: "Add a widget" }).first().click();
  const window = page.getByRole("dialog");
  await window.getByRole("button", { name: /^HTML/ }).click();
  const code = window.getByRole("textbox", { name: "Code" });
  await code.fill(
    "<p id='who'></p><script>let kept; try { kept = !!localStorage } catch { kept = false } who.textContent = origin + ' ' + kept</script>",
  );
  const preview = window.getByRole("region", { name: "Preview" });
  await expect(preview.frameLocator("iframe").locator("#who")).toHaveText("null false");

  await code.fill('<iframe src="https://map.example.org/a"></iframe>');
  await window.getByRole("button", { name: "Use the “Website” widget" }).click();
  await expect(window.getByRole("textbox", { name: "Address of the site" })).toHaveValue(
    "https://map.example.org/a",
  );
  await window.getByRole("button", { name: "Add a widget", exact: true }).click();
  const site = tile(page, "map.example.org");
  await expect(site.frameLocator("iframe").getByText("A map")).toBeVisible();
});

test("a page waits with its widgets where they will be, and a list that is searched says so", async ({
  page,
}) => {
  await slowed(page, "/api/v1/pages/[0-9a-f-]{36}$|/api/v1/weather/places", 1500);
  await open(page, "./pages/");
  await page.getByTestId("page-card").filter({ hasText: "My day" }).getByRole("button").first().click();

  // While the page is read: its name, and the outline of each widget at its place.
  const waiting = page.getByTestId("page-waiting");
  await expect(waiting).toContainText("My day");
  await expect(waiting.getByText("Calendar", { exact: true })).toBeVisible();
  const outlines = await places(waiting.locator(".page-tile"));
  expect(outlines.length).toBeGreaterThan(3);

  // Once it is read, nothing moved.
  await expect(tile(page, "Calendar")).toBeVisible();
  await expect(waiting).toBeHidden();
  const there = await places(page.getByTestId("page-tile"));
  expect(there.map((one) => one.kind)).toEqual(outlines.map((one) => one.kind));
  for (const [i, one] of there.entries())
    for (const side of ["x", "y", "width", "height"] as const)
      expect(Math.abs(one[side] - outlines[i]![side]), `${one.kind}, ${side}`).toBeLessThanOrEqual(1);

  // A list the server searches: it says that it looks until the server has answered, never that nothing matches.
  await page.getByRole("button", { name: "Add a widget" }).click();
  await page
    .getByRole("dialog", { name: "Add a widget" })
    .getByRole("button", { name: /^Weather/ })
    .click();
  await page.getByRole("dialog", { name: "Weather" }).getByRole("combobox", { name: "City" }).click();
  await page.keyboard.type("zzzz");
  await expect(page.getByRole("status").filter({ hasText: "Searching…" })).toBeVisible();
  await expect(page.getByText("No city matches.")).toBeHidden();
  await expect(page.getByRole("status").filter({ hasText: "Searching…" })).toBeHidden();
});

test("a right click on a widget offers what is done with it, and beside the widgets what is done with the page", async ({
  page,
}) => {
  await open(page, "./pages/");
  const menu = page.getByTestId("right-click");

  // In the list of the pages, a page is opened from it.
  await page.getByTestId("page-card").filter({ hasText: "My day" }).click({ button: "right" });
  await menu.getByRole("menuitem", { name: "Open “My day”" }).click();

  await tile(page, "Clock").click({ button: "right" });
  await expect(menu).toContainText("Clock");
  for (const name of ["Change this widget", "Arrange", "Remove from the page"])
    await expect(menu.getByRole("menuitem", { name })).toBeVisible();
  // Removing asks first, as its button does.
  await menu.getByRole("menuitem", { name: "Remove from the page" }).click();
  const sure = page.getByRole("dialog", { name: "Remove “Clock” from this page?" });
  await sure.getByRole("button", { name: "Cancel" }).click();
  await expect(tile(page, "Clock")).toBeVisible();

  // Between two widgets: the page, by its name, and the buttons of its top.
  const ask = (await tile(page, "Ask Bragnan").boundingBox())!;
  await page.mouse.click(ask.x + ask.width + 6, ask.y + 40, { button: "right" });
  await expect(menu).toContainText("My day");
  for (const name of ["Share", "Settings", "Add a widget", "Arrange"])
    await expect(menu.getByRole("menuitem", { name: new RegExp(`^${name}`) })).toBeVisible();
  await menu.getByRole("menuitem", { name: /^Add a widget/ }).click();
  await expect(page.getByRole("dialog", { name: "Add a widget" })).toBeVisible();
});
