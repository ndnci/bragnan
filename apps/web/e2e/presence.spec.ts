import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

// One sequential story on a fresh instance: setup → presence → menu → settings → logout → login.
test.describe.configure({ mode: "serial" });

const email = "e2e-admin@example.test";
const password = `e2e-${Math.random().toString(36).slice(2)}-passphrase`;
let page: Page;

test.beforeAll(async ({ browser }) => {
  page = await (await browser.newContext()).newPage();
  page.on("pageerror", (e) => pageErrors.push(e.stack ?? e.message));
});

// Any uncaught client error fails the story, even when the UI happens to recover.
const pageErrors: string[] = [];
test.afterEach(() => {
  expect(pageErrors, pageErrors.join("\n\n")).toEqual([]);
});

test("first run: setup link creates the administrator", async () => {
  const token = process.env.SETUP_TOKEN;
  test.skip(!token, "SETUP_TOKEN not provided");
  await page.goto(`/setup#token=${token}`);
  await expect(page.getByRole("heading", { name: "Welcome to Bragnan" })).toBeVisible();
  expect(page.url()).not.toContain("token="); // fragment removed from the address bar
  await page.getByRole("textbox", { name: "Your name", exact: true }).fill("Ada Lovelace");
  await page.getByRole("textbox", { name: "Email", exact: true }).fill(email);
  await page.getByRole("textbox", { name: "Password", exact: true }).fill(password);
  await page.getByRole("textbox", { name: "Name your agent", exact: true }).fill("Nova");
  await page.getByRole("button", { name: "Create my instance" }).click();
  await expect(page.getByRole("heading", { name: "What’s on your mind, Ada?" })).toBeVisible();
});

test("presence screen: sphere, status, composer, guide", async () => {
  await expect(page.getByRole("status").filter({ hasText: "Here when you need me" })).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Message your agent" })).toBeVisible();
  // The guide starts on first visit and opens the orbital menu.
  await expect(page.getByRole("dialog", { name: "Meet your agent" })).toBeVisible();
  await page.getByRole("button", { name: "Next" }).click();
  await page.getByRole("button", { name: "Next" }).click();
  await page.getByRole("button", { name: "Dismiss" }).click();
  await page.screenshot({ path: "e2e/.results/presence-first-visit.png" });
});

test("orbital menu: 10 items, first at 6 o'clock, keyboard and Escape", async () => {
  const orb = page.getByRole("button", { name: /Open menu|Close menu/ });
  // The guide may have left the menu open: start from a closed menu so focus handling is exercised.
  if ((await orb.getAttribute("aria-expanded")) === "true") await orb.click();
  await expect(orb).toHaveAttribute("aria-expanded", "false");
  await orb.click();
  const items = page.getByRole("menuitem");
  await expect(items).toHaveCount(10);
  const orbBox = (await orb.boundingBox())!;
  const first = (await items.first().boundingBox())!;
  expect(Math.abs(first.x + first.width / 2 - (orbBox.x + orbBox.width / 2))).toBeLessThan(4);
  expect(first.y).toBeGreaterThan(orbBox.y + orbBox.height / 2);
  await expect(items.first()).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect(items.nth(1)).toBeFocused();
  await page.keyboard.press("End");
  await expect(items.nth(9)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(orb).toHaveAttribute("aria-expanded", "false");
  await expect(orb).toBeFocused();
});

test("settings: rename agent, switch theme and language", async () => {
  await page.getByRole("button", { name: "Settings" }).first().click();
  await page.getByRole("tab", { name: "Agent" }).click();
  await page.getByRole("textbox", { name: "Agent name", exact: true }).fill("Orion");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Saved").first()).toBeVisible();
  await page.getByRole("tab", { name: "Devices" }).click();
  await expect(page.getByText("This device", { exact: true })).toBeVisible();
  await page.keyboard.press("Escape");

  // The header button names the theme it switches to.
  const html = page.locator("html");
  await page.getByRole("button", { name: "Theme: Dark" }).click();
  await expect(html).toHaveAttribute("data-mantine-color-scheme", "dark");
  await page.mouse.move(0, 0); // drop the tooltip before the screenshot
  await page.waitForTimeout(600);
  await page.screenshot({ path: "e2e/.results/presence-dark.png" });
  await page.getByRole("button", { name: "Theme: Light" }).click();
  await expect(html).toHaveAttribute("data-mantine-color-scheme", "light");
  await page.mouse.move(0, 0);
  await page.waitForTimeout(600);
  await page.screenshot({ path: "e2e/.results/presence-light.png" });

  await page.getByRole("button", { name: "Settings" }).first().click();
  await page.getByRole("combobox", { name: "Language" }).click();
  await page.getByRole("option", { name: "Français" }).click();
  await page.getByRole("button", { name: "Fermer" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByRole("heading", { name: /À quoi pensez-vous/ })).toBeVisible();
});

test("accessibility: no serious axe violations on the presence screen", async () => {
  const results = await new AxeBuilder({ page }).analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
});

test("logout then login again", async () => {
  await page.getByRole("button", { name: "Paramètres" }).first().click();
  await page.getByRole("tab", { name: "Appareils" }).click();
  await page.getByRole("button", { name: "Se déconnecter de cet appareil" }).click();
  await expect(page).toHaveURL(/\/login$/);
  await page.getByRole("textbox", { name: "E-mail", exact: true }).fill(email);
  await page.getByRole("textbox", { name: "Mot de passe", exact: true }).fill("wrong password here");
  await page.getByRole("button", { name: "Se connecter" }).click();
  // Next's route announcer is also role=alert: target the form error by its text.
  await expect(
    page.getByRole("alert").filter({ hasText: "E-mail ou mot de passe incorrect." }),
  ).toBeVisible();
  await page.getByRole("textbox", { name: "Mot de passe", exact: true }).fill(password);
  await page.getByRole("button", { name: "Se connecter" }).click();
  await expect(page.getByRole("heading", { name: /À quoi pensez-vous, Ada/ })).toBeVisible();
});
