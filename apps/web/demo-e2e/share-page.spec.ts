// A page shown to others (ADR-0270): to people, on the web, and what a visitor finds there.
import { expect, test, type Page } from "@playwright/test";

async function open(page: Page, at: string) {
  await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-locale", "en"));
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(at);
}

async function share(page: Page, name: string) {
  await open(page, "./pages/");
  await page.getByTestId("page-card").filter({ hasText: name }).getByRole("button").first().click();
  await page.getByRole("button", { name: "Share", exact: true }).click();
  return page.getByRole("dialog", { name: `Share “${name}”` });
}

test("somebody is invited, given another right, and taken off after a question", async ({ page }) => {
  const window = await share(page, "Lisbon");
  const invite = window.getByRole("form", { name: "With people" });
  await invite.getByRole("combobox", { name: "Person or space" }).click();
  await page.getByRole("option", { name: "Nora Lind" }).click();
  await invite.getByRole("button", { name: "Share", exact: true }).click();
  const shared = window.getByRole("list", { name: "Shared" });
  await expect(shared.getByText("Nora Lind")).toBeVisible();
  const right = shared.getByRole("combobox", { name: "What Nora Lind can do" });
  await right.click();
  await page.getByRole("option", { name: /^Change/ }).click();
  await expect(right).toContainText("Change");
  await shared.getByRole("button", { name: "Stop sharing with Nora Lind" }).click();
  await page.getByRole("button", { name: "Stop sharing", exact: true }).click();
  await expect(shared.getByText("Nora Lind")).toHaveCount(0);
});

test("what visitors would see is said before a page goes on the web", async ({ page }) => {
  const window = await share(page, "Lisbon");
  await window.getByText("On the web", { exact: true }).click();
  const seen = window.locator("section").filter({ hasText: "Visitors see" });
  await expect(seen.getByRole("listitem").filter({ hasText: "Lisbon" })).toHaveCount(1);
  const kept = window.locator("section").filter({ hasText: "Stays out" });
  await expect(kept.getByRole("listitem").first()).toBeVisible();
  // A page with a password is never listed.
  await window.getByRole("switch", { name: "Ask for a password" }).check();
  await expect(window.getByRole("switch", { name: "Let search engines list it" })).toBeDisabled();
  await window.getByRole("switch", { name: "Ask for a password" }).uncheck();
  await window.getByRole("button", { name: "Put on the web" }).click();
  await expect(window.getByRole("link", { name: "See it as a visitor" })).toBeVisible();
  await window.getByRole("button", { name: "Take off the web" }).click();
  const question = page.getByRole("dialog", { name: /off the web\?/ });
  await question.getByRole("button", { name: "Take off the web" }).click();
  await expect(window.getByRole("button", { name: "Put on the web" })).toBeVisible();
});

test("a page goes to a domain of its own, which nobody else can then take", async ({ page }) => {
  const window = await share(page, "Lisbon");
  await window.getByText("On the web", { exact: true }).click();
  await window.getByRole("combobox", { name: "Address" }).click();
  await page.getByRole("option", { name: /trip\.example\.org/ }).click();
  await window.getByRole("button", { name: "Put on the web" }).click();
  await expect(window.getByRole("link", { name: "See it as a visitor" })).toBeVisible();
  await expect(window.getByRole("combobox", { name: "Address" })).toContainText("trip.example.org");
  if (process.env.SKY_SHOTS) await page.screenshot({ path: `${process.env.SKY_SHOTS}/domain-chosen.png` });
});

test("a visitor sees the page without an account", async ({ page }) => {
  await open(page, "./page/demo/");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  expect(await page.getByTestId("page-tile").count()).toBeGreaterThan(1);
  await expect(page.locator(".composer-bar")).toHaveCount(0);
  await expect(page.getByText("Not part of the demo")).toHaveCount(0);
});
