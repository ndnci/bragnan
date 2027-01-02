// Who takes turns: names, accounts found with an @, whole groups, and being told of a turn or not (ADR-0308).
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

const added = async (page: Page, kind: RegExp) => {
  await page.getByRole("button", { name: "Add a widget" }).click();
  await page.getByRole("dialog", { name: "Add a widget" }).getByRole("button", { name: kind }).click();
};
const tile = (page: Page, kind: string) => page.locator(`[data-testid="page-tile"][data-kind="${kind}"]`);

/** What is in the field of names, a line each. */
const lines = async (page: Page) =>
  (await page.getByLabel("Who takes turns").inputValue()).split("\n").filter(Boolean);

for (const theme of ["light", "dark"] as const)
  test(`people with an account and whole groups take turns, ${theme}`, async ({ page }) => {
    await opened(page, "Garden party", theme);
    await added(page, /^Whose turn/);
    const window = page.getByRole("dialog");
    await window.getByLabel("What there is to do").fill("Mow the lawn");
    const names = window.getByLabel("Who takes turns");
    await names.click();
    await names.pressSequentially("Gran\n@");
    await expect(page.getByRole("option", { name: "Elias Berg" }).first()).toBeVisible();
    await expect(page.getByText("On this page", { exact: true })).toBeVisible();
    await expect(page.getByText("Our house", { exact: true })).toBeVisible();
    await shot(page, `people-list-${theme}`);
    // With the keyboard alone: what is typed is looked for, and the line says the name.
    await names.pressSequentially("nor");
    await expect(page.getByRole("option", { name: "Elias Berg" })).toHaveCount(0);
    await expect(page.getByRole("option", { name: "Nora Lind" }).first()).toBeVisible();
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await expect.poll(() => lines(page)).toEqual(["Gran", "@Nora Lind"]);
    await expect(page.getByRole("option")).toHaveCount(0);
    // An Enter in the field is a line, as everywhere.
    await names.pressSequentially("@nobody here");
    await expect(page.getByText(/Nobody by that name here/)).toBeVisible();
    await names.blur();
    await expect(window.getByText(/choose somebody in the list/)).toBeVisible();
    await expect(window.getByRole("button", { name: "Add a widget" })).toBeDisabled();
    await names.fill("Gran\n@Nora Lind\n");
    await names.blur();

    await window.getByText("None: only the names below").click();
    await shot(page, `people-groups-${theme}`);
    await page.getByRole("option", { name: "Everyone in Our house" }).click();
    await page.keyboard.press("Escape");
    await expect(window.getByTestId("brought")).toContainText("Elias Berg");
    await expect(window.getByTestId("brought")).not.toContainText("Nora Lind");
    await shot(page, `people-form-${theme}`);
    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForTimeout(300);
    await shot(page, `people-form-phone-${theme}`);
    await page.setViewportSize({ width: 1280, height: 800 });
    await window.getByRole("button", { name: "Add a widget" }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);

    const turns = tile(page, "turns");
    await expect(turns.getByTestId("turn-now")).toHaveText("Gran");
    const quiet = turns.getByRole("button", { name: "Stop telling me" });
    await quiet.scrollIntoViewIfNeeded();
    await shot(page, `people-told-${theme}`);
    await quiet.hover();
    await expect(page.getByRole("tooltip")).toContainText("You still take part");
    await shot(page, `people-told-tip-${theme}`);
    await quiet.click();
    await expect(page.getByText("Bragnan does not tell you when it is your turn.")).toBeVisible();
    await shot(page, `people-untold-${theme}`);
    await turns.getByRole("button", { name: "Tell me" }).click();
    await expect(quiet).toBeVisible();
  });
