// What a morning begins with, on a page: the brief of the day, what the members of a space said, the news (ADR-0305).
import { expect, test, type Page } from "@playwright/test";
import { goesAs } from "./play";

/** Only to look at it: where the pictures go, when they are asked for. */
const SHOTS = process.env.SKY_SHOTS;
const shot = (page: Page, name: string) =>
  SHOTS ? page.screenshot({ path: `${SHOTS}/${name}.png`, animations: "disabled" }) : undefined;

async function opened(page: Page, name: string, theme: "light" | "dark" = "light") {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.emulateMedia({ reducedMotion: "reduce", colorScheme: theme });
  await goesAs(page, [], theme);
  await page.goto("./pages/");
  await page.getByTestId("page-card").filter({ hasText: name }).getByRole("button").first().click();
}
const tile = (page: Page, kind: string) => page.locator(`[data-testid="page-tile"][data-kind="${kind}"]`);
const adds = async (page: Page, kind: RegExp) => {
  await page.getByRole("button", { name: "Add a widget" }).click();
  const all = page.getByRole("dialog", { name: "Add a widget" });
  await all.getByRole("searchbox").fill("");
  await all.getByRole("button", { name: kind }).first().click();
};

for (const theme of ["light", "dark"] as const)
  test(`a morning page tells the brief, the news and what a space says, ${theme}`, async ({ page }) => {
    await opened(page, "Each morning", theme);
    await expect(tile(page, "brief").getByText("the roofer comes at 2 pm")).toBeVisible();
    const space = tile(page, "space");
    const news = tile(page, "news");
    const first = news.getByRole("link").first();
    await expect(first).toContainText("The old market hall opens again in spring");
    await expect(first).toHaveAttribute("rel", /noopener/);
    // Two sites, the last first.
    await expect(news.getByRole("link").nth(1)).toContainText("Notes of a gardener");
    await expect(space.getByRole("heading", { name: "Our house" })).toBeVisible();
    await shot(page, `all-${theme}`);

    await expect(space.getByTestId("space-thread")).toHaveCount(3);
    await space.getByTestId("space-thread").filter({ hasText: "The roof" }).click();
    await expect(space.getByTestId("space-said")).toHaveCount(3);
    // It opens at its end, and the page stays where it was.
    await expect(space.getByText("Ask the neighbours if the ladder")).toBeInViewport();
    await shot(page, `thread-${theme}`);
    await space.getByRole("textbox").fill("And who is at home that day?");
    await space.getByRole("textbox").press("Control+Enter");
    await expect(space.getByTestId("space-said")).toHaveCount(4);
    await shot(page, `said-${theme}`);
    await space.getByRole("button", { name: "Back to the conversations" }).click();
    await expect(space.getByTestId("space-thread")).toHaveCount(3);

    await page.setViewportSize({ width: 390, height: 844 });
    for (const kind of ["brief", "space", "news"]) {
      await tile(page, kind).scrollIntoViewIfNeeded();
      await page.waitForTimeout(250);
      await shot(page, `phone-${kind}-${theme}`);
    }
  });

for (const theme of ["light", "dark"] as const)
  test(`the sites to read and the space are chosen in their forms, ${theme}`, async ({ page }) => {
    await opened(page, "Garden party", theme);
    await adds(page, /^News/);
    const window = page.getByRole("dialog");
    const add = window.getByRole("button", { name: "Add a widget" });
    await expect(add).toBeDisabled();
    await window.getByRole("textbox", { name: "Address of site 1" }).fill("gardener.example");
    await window.getByRole("button", { name: "Add a site" }).click();
    await expect(window.getByText("Found: Notes of a gardener")).toBeVisible();
    await shot(page, `news-fields-${theme}`);
    await add.click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(tile(page, "news").getByText("What to sow before the last frosts")).toBeVisible();

    await adds(page, /^Conversation of a space/);
    await window.getByRole("combobox", { name: "Space", exact: true }).click();
    await page.getByRole("option").first().click();
    await window.getByRole("combobox", { name: "What is shown" }).click();
    await shot(page, `space-fields-${theme}`);
    await page.getByRole("option", { name: /The garden in August/ }).click();
    await add.click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(tile(page, "space").getByText("Who waters the garden this summer?")).toBeVisible();

    await adds(page, /^Morning brief/);
    await expect(tile(page, "brief")).toBeVisible();
    await tile(page, "brief").scrollIntoViewIfNeeded();
    await shot(page, `added-${theme}`);

    await page.getByRole("button", { name: "Add a widget" }).click();
    for (const name of ["News", "Conversation of a space"]) {
      await page.getByRole("button", { name: `Preview “${name}”` }).click();
      await page.waitForTimeout(300);
      await shot(page, `example-${name.split(" ")[0]}-${theme}`);
      await page.getByRole("dialog", { name }).getByRole("button", { name: "Close" }).last().click();
    }
  });
