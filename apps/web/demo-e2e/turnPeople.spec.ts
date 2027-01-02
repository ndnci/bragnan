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

/** The badges of the field, in their order. */
const badges = (page: Page) => page.getByRole("dialog").locator('[data-testid="person"]:not([data-group])');
/** Their names, without the initials that stand for a picture. */
const named = (page: Page) => badges(page).locator('[dir="auto"]');

for (const theme of ["light", "dark"] as const)
  test(`people with an account and whole groups take turns, ${theme}`, async ({ page }) => {
    await opened(page, "Garden party", theme);
    await added(page, /^Whose turn/);
    const window = page.getByRole("dialog");
    await window.getByLabel("What there is to do").fill("Mow the lawn");
    const names = window.getByRole("combobox", { name: "Who takes turns" });
    await names.click();
    // Anyone's name, without an account: Enter makes a badge of it.
    await names.pressSequentially("Gran");
    await expect(page.getByRole("option", { name: /Add “Gran”/ })).toBeVisible();
    await page.keyboard.press("Enter");
    await expect(named(page)).toHaveText(["Gran"]);
    await names.pressSequentially("@");
    await expect(page.getByRole("option", { name: "Elias Berg" }).first()).toBeVisible();
    await expect(page.getByText("On this page", { exact: true })).toBeVisible();
    await expect(page.getByText("Our house", { exact: true })).toBeVisible();
    // Everyone is shown with their face.
    await expect(
      page.getByRole("option", { name: "Nora Lind" }).first().locator("[data-avatar=f2]"),
    ).toBeVisible();
    await shot(page, `people-list-${theme}`);
    // With the keyboard alone: what follows the @ is looked for, and Enter takes the first one.
    await names.pressSequentially("nor");
    await expect(page.getByRole("option", { name: "Elias Berg" })).toHaveCount(0);
    await expect(page.getByRole("option", { name: "Nora Lind" }).first()).toBeVisible();
    await page.keyboard.press("Enter");
    await expect(named(page)).toHaveText(["Gran", "Nora Lind"]);
    await expect(badges(page).last().locator("[data-avatar=f2]")).toBeVisible();
    await expect(page.getByRole("option")).toHaveCount(0);
    // Somebody who is looked for and not found has to be chosen, or taken off.
    await names.pressSequentially("@nobody here");
    await expect(page.getByText(/Nobody by that name here/)).toBeVisible();
    await names.blur();
    await expect(window.getByText(/choose somebody in the list/)).toBeVisible();
    await expect(window.getByRole("button", { name: "Add a widget" })).toBeDisabled();
    await window.getByRole("button", { name: "Take @nobody here off" }).click();
    // Several names pasted at once; the last one goes with Backspace.
    await names.fill("Uncle Jo, Kim,");
    await expect(named(page)).toHaveText(["Gran", "Nora Lind", "Uncle Jo", "Kim"]);
    await names.press("Backspace");
    await expect(named(page)).toHaveText(["Gran", "Nora Lind", "Uncle Jo"]);
    // Their places: by the menu of a badge, and dragged.
    await window.getByRole("button", { name: "Nora Lind: move or take off" }).click();
    await expect(page.getByRole("menuitem")).toHaveText(["Move earlier", "Move later", "Take off"]);
    await shot(page, `people-badge-${theme}`);
    await page.getByRole("menuitem", { name: "Move earlier" }).click();
    await expect(named(page)).toHaveText(["Nora Lind", "Gran", "Uncle Jo"]);
    await badges(page).first().getByText("Nora Lind").hover();
    await page.mouse.down();
    const to = (await badges(page).nth(1).boundingBox())!;
    await page.mouse.move(to.x + to.width / 2 + 10, to.y + to.height / 2, { steps: 8 });
    await page.mouse.up();
    await expect(named(page)).toHaveText(["Gran", "Nora Lind", "Uncle Jo"]);
    await expect(page.getByRole("menuitem")).toHaveCount(0);

    await window.getByText("None: only the names below").click();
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
