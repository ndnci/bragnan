// Sample text in other languages, on purpose. cspell:ignore Démo Installer
// The static demo, as published: what a visitor sees first. Runs without a server (ADR-0047).
import { expect, test, type Page } from "@playwright/test";
import { tour, visitCorners } from "../screenshots/record";

const LOCALES = ["en", "fr", "de", "es", "it"] as const;
// The places of the menu around the sphere (lib/menu.ts).
const PLACES = [
  "activity",
  "files",
  "memory",
  "vault",
  "tasks",
  "calendar",
  "automations",
  "stats",
  "apps",
  "skills",
  "health",
  "account",
  "admin",
];

/** Opens the demo in a language, as a visitor whose browser asks for it. */
async function visit(page: Page, locale: (typeof LOCALES)[number] = "en") {
  await page.addInitScript((l) => sessionStorage.setItem("bragnan-demo-locale", l), locale);
  await page.goto("./");
  await expect(page.locator('[data-guide="sphere"]')).toBeVisible();
}

/** Opens a place of the menu around the sphere. */
async function openPlace(page: Page, id: string) {
  const orb = page.locator('[data-guide="sphere"]');
  if ((await orb.getAttribute("aria-expanded")) !== "true") await orb.click();
  await page.locator(`[data-guide="menu.${id}"]`).click();
  await expect(page.getByRole("dialog")).toBeVisible();
}

/**
 * Every control on screen with a pointer that is not ours. Ours is an image; the system's text bar
 * stays on text, and its "not allowed" sign on what cannot be used.
 */
function foreignPointers(page: Page) {
  return page.evaluate(() => {
    const kept = new Set(["text", "not-allowed"]);
    const controls = document.querySelectorAll(
      'a, button, summary, select, label, [role="button"], [role="menuitem"], [role="tab"], [role="option"], [role="switch"], input[type="checkbox"], input[type="radio"], .cursor-pointer',
    );
    return [...controls]
      .filter((el) => el.getClientRects().length > 0)
      .map((el) => ({ el, cursor: getComputedStyle(el).cursor }))
      .filter(({ cursor }) => !cursor.includes("/cursors/") && !kept.has(cursor))
      .map(({ el, cursor }) => `${el.outerHTML.slice(0, 90)} → ${cursor}`);
  });
}

test("our pointer is there from the first paint, on the page and every control", async ({ page }) => {
  // It opens every place of the menu: longer than one look.
  test.setTimeout(120_000);
  let painted = "";
  // Before any script of the app has run: the server's page alone.
  page.on("domcontentloaded", async () => {
    painted = await page.evaluate(() => getComputedStyle(document.documentElement).cursor).catch(() => "");
  });
  await visit(page);
  expect(painted).toContain("/demo/cursors/arrow");
  expect(await foreignPointers(page)).toEqual([]);
  // The sphere is held by the same hand, not the system's.
  expect(await page.locator('[data-guide="sphere"]').evaluate((el) => getComputedStyle(el).cursor)).toContain(
    "/cursors/hand",
  );
  // Every place of the menu, as it opens.
  for (const place of PLACES) {
    await openPlace(page, place);
    expect(await foreignPointers(page), place).toEqual([]);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
  }
});

test("the system's pointer, when asked for, from the first paint too", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("bragnan.pointer", "system"));
  await visit(page);
  expect(await page.evaluate(() => document.documentElement.dataset.pointer)).toBe("system");
  expect(await page.evaluate(() => getComputedStyle(document.documentElement).cursor)).toBe("auto");
});

for (const locale of LOCALES) {
  test(`section names fit their list in ${locale}`, async ({ page }) => {
    await visit(page, locale);
    for (const place of ["account", "admin"]) {
      await openPlace(page, place);
      const tabs = page.getByRole("dialog").getByRole("tab");
      await expect(tabs.first()).toBeVisible();
      const overflowing = await tabs.evaluateAll((all) =>
        all
          .filter((tab) => {
            const list = tab.closest('[role="tablist"]')!.getBoundingClientRect();
            const box = tab.getBoundingClientRect();
            const label = tab.querySelector(".mantine-Tabs-tabLabel");
            const text = label?.getBoundingClientRect();
            return (
              box.right > list.right + 0.5 ||
              (text !== undefined && text.right > box.right + 0.5) ||
              (label !== null && label.scrollWidth > label.clientWidth + 0.5)
            );
          })
          .map((tab) => tab.textContent),
      );
      expect(overflowing, `${place} in ${locale}`).toEqual([]);
      await page.keyboard.press("Escape");
      await expect(page.getByRole("dialog")).toHaveCount(0);
    }
  });
}

test("the demo card: a short note, the accounts and ideas, then the docs and the install", async ({
  page,
}) => {
  await visit(page, "fr");
  const card = page.getByRole("region", { name: "Démo" });
  await expect(card).toBeVisible();
  // No badge repeating what the note says.
  await expect(card.getByText("Démo", { exact: true })).toHaveCount(0);
  const docs = card.getByRole("link", { name: "Docs" });
  const install = card.getByRole("link", { name: "Installer Bragnan" });
  await expect(install).toHaveAttribute("href", /operations\/install$/);
  // Side by side, docs first, and centred in the card.
  const [d, i, c] = await Promise.all([docs.boundingBox(), install.boundingBox(), card.boundingBox()]);
  expect(Math.abs(d!.y - i!.y)).toBeLessThan(2);
  expect(d!.x).toBeLessThan(i!.x);
  expect(Math.abs(d!.x - c!.x - (c!.x + c!.width - (i!.x + i!.width)))).toBeLessThan(4);
});

test("the sphere grows back in one movement, the clock menu around it", async ({ browser }) => {
  const page = await (await browser.newContext({ reducedMotion: "no-preference" })).newPage();
  await visit(page);
  // A reply makes the sphere small.
  await page.locator(".demo-note button:has(.tabler-icon-bulb)").click();
  await page.locator('.mantine-Menu-dropdown [role="menuitem"]:not([disabled])').first().click();
  await page.locator('form button[type="submit"]').last().click();
  const orb = page.locator('[data-guide="sphere"]');
  const area = orb.locator("xpath=ancestor::div[contains(@class,'aspect-square')][last()]");
  await expect.poll(() => area.evaluate((el) => el.offsetWidth)).toBeLessThan(260);
  const small = await area.evaluate((el) => el.offsetWidth);
  const grow = await orb.evaluate(async (el) => {
    const box = el.closest<HTMLElement>("[class*='container-type']")!;
    el.click();
    // The new size is laid out at once; the movement is a transform the compositor plays.
    await new Promise((r) => requestAnimationFrame(r));
    return {
      width: box.offsetWidth,
      transform: box.style.transform || getComputedStyle(box).transform,
      transitions: getComputedStyle(box).transitionProperty,
      list: document.querySelectorAll('[role="menu"].fixed').length,
    };
  });
  expect(grow.width).toBeGreaterThan(small * 1.5);
  expect(grow.transitions).not.toContain("width");
  expect(grow.transform).not.toBe("none");
  // The circle, never the list meant for small windows, even for the first frame.
  expect(grow.list).toBe(0);
  await expect(page.locator(".orbit[data-open='true']")).toBeVisible();
  await page.context().close();
});

test("without a model, the sphere asks for one, and a message waits for it", async ({ page }) => {
  // An account with no provider, on an instance without the offline model.
  await page.route("**/demo-data.json", async (route) => {
    const data = await (await route.fetch()).json();
    type Answer = { status: number; type: string; body: string };
    for (const account of Object.values(data.accounts) as { responses: Record<string, Answer> }[]) {
      const json = (body: unknown): Answer => ({
        status: 200,
        type: "application/json",
        body: JSON.stringify(body),
      });
      const recorded = account.responses["GET /api/v1/providers/catalog"];
      const kinds = recorded ? (JSON.parse(recorded.body) as { kind: string }[]) : [];
      account.responses["GET /api/v1/providers"] = json([]);
      account.responses["GET /api/v1/providers/catalog"] = json(kinds.filter((k) => k.kind !== "fake"));
    }
    await route.fulfill({ json: data });
  });
  await visit(page);
  const speech = page.getByTestId("sphere-speech");
  await expect(speech).toContainText("I need a model");
  await expect(page.getByRole("status").filter({ hasText: "No model connected" })).toBeVisible();

  // Sending keeps the message and opens where a model is connected, with its guide.
  const box = page.getByRole("textbox", { name: "Message Bragnan" });
  await box.fill("Sum up my week");
  await page.locator('form button[type="submit"]').last().click();
  const adding = page.getByRole("dialog", { name: "Add a provider" });
  await expect(adding).toBeVisible();
  await expect(adding.getByRole("listitem")).toHaveCount(3);
  await expect(box).toHaveValue("Sum up my week");
  await page.keyboard.press("Escape");
  await expect(adding).toHaveCount(0);

  // The bubble's own button opens it too; the open menu hides the bubble.
  await page.keyboard.press("Escape");
  await speech.getByRole("button", { name: "Connect a model" }).click();
  await expect(adding).toBeVisible();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await page.locator('[data-guide="sphere"]').click();
  await expect(speech).toHaveCount(0);
});

// Tagged: it needs the recording made from this very tree (the screenshots workflow), since a
// screen that reads something new has no answer in the last published one.
for (const account of ["lived", "fresh"] as const) {
  test(`every screen of the ${account} account has its answers recorded @recording`, async ({ page }) => {
    test.setTimeout(240_000);
    const missing = new Set<string>();
    const crashes: string[] = [];
    page.on("console", (m) => {
      const said = /^\[demo\] not recorded: (.+)$/.exec(m.text());
      if (said) missing.add(said[1]!);
    });
    page.on("pageerror", (e) => crashes.push(e.message));
    await page.addInitScript((a) => sessionStorage.setItem("bragnan-demo-account", a), account);
    await visit(page);
    await visitCorners(page);
    await tour(page, async () => {}, "./");
    expect([...missing], "reads the recording has no answer for").toEqual([]);
    expect(crashes).toEqual([]);
  });
}
