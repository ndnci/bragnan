import { expect, type Locator, type Page } from "@playwright/test";
import catalog from "@bragnan/i18n/messages/en.json" with { type: "json" };
import { menuPages } from "../src/lib/menuPages";

/**
 * Opens a section of My Bragnan or of Administration by its name in English, or its identifier, whatever menu is shown (ADR-0238): it may be in the
 * pages of an entry, or the menu may be the pages of another one.
 */
export async function openSection(at: Page | Locator, name: string): Promise<void> {
  const id = Object.entries(catalog.settings.tabs).find(([id, said]) => id === name || said === name)?.[0];
  const entry = menuPages.find((p) => id !== undefined && p.sections.includes(id));
  if (!id || !entry) throw new Error(`no section is called “${name}”`);
  const section = at.locator(`.panel-sections [data-guide="section.${id}"]`);
  await expect(at.locator(".panel-sections").getByRole("tab").first()).toBeVisible();
  if (!(await section.isVisible())) {
    const back = at.locator(".panel-sections .menu-back");
    if (await back.isVisible()) await back.click();
    await at.locator(`.panel-sections [data-page="${entry.id}"]`).click();
  }
  await section.click();
  await expect(section).toHaveAttribute("aria-selected", "true");
}

/** The identifiers of every section somebody sees in the menu shown, in its order. */
export async function sectionsIn(at: Page | Locator): Promise<string[]> {
  const found = new Set<string>();
  await eachMenu(at, async () => {
    const here = await at
      .locator('.panel-sections [data-guide^="section."]')
      .evaluateAll((all) => all.map((e) => e.getAttribute("data-guide")!.slice("section.".length)));
    for (const id of here) found.add(id);
  });
  return [...found];
}

/**
 * Goes through the menu shown and the pages of each of its entries: `seen` is called for the whole menu, then once an entry
 * with pages is open, for the menu of its pages. A window without such a menu is left alone.
 */
export async function eachMenu(
  at: Page | Locator,
  seen: (entry: string | null) => Promise<void>,
): Promise<void> {
  const entries = at.locator(".panel-sections [data-page]");
  await expect(at.locator(".panel-sections").getByRole("tab").first()).toBeVisible();
  const back = at.locator(".panel-sections .menu-back");
  if (await back.isVisible()) await back.click();
  await expect(entries.first()).toBeVisible();
  await seen(null);
  const pages = await entries.evaluateAll((all) => all.map((e) => e.getAttribute("data-page")!));
  for (const page of pages) {
    await at.locator(`.panel-sections [data-page="${page}"]`).click();
    if (!(await back.isVisible())) continue;
    await seen(page);
    await back.click();
    await expect(entries.first()).toBeVisible();
  }
}
