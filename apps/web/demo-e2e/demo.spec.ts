// Sample text in other languages, on purpose. cspell:ignore Démo Installer Lisbonne
// The static demo, as published: what a visitor sees first. Runs without a server (ADR-0047).
import { expect, test, type Page } from "@playwright/test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { tour, visitCorners } from "../screenshots/record";

const CATALOGS = join(__dirname, "../../../packages/i18n/messages");
const LOCALES = readdirSync(CATALOGS)
  .filter((file) => file.endsWith(".json"))
  .map((file) => file.replace(".json", ""));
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
async function visit(page: Page, locale = "en") {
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
  test.setTimeout(240_000);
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
              box.left < list.left - 0.5 ||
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

test("the kinds of the vault stay on one line in every language, whichever is chosen", async ({ page }) => {
  test.slow();
  for (const locale of LOCALES) {
    await visit(page, locale);
    await openPlace(page, "vault");
    const kinds = page.getByTestId("vault-kinds");
    await expect(kinds).toBeVisible();
    // Only the name of the chosen kind is written: the row is the longest with the widest one. All seven in 22
    // languages took three minutes.
    const widest = await kinds.evaluate((row) => {
      const labels = [...row.querySelectorAll("label")];
      const pen = document.createElement("canvas").getContext("2d")!;
      pen.font = getComputedStyle(labels[0]!).font;
      const widths = labels.map((l) => pen.measureText(l.textContent ?? "").width);
      return widths.indexOf(Math.max(...widths));
    });
    await kinds.locator("label").nth(widest).click();
    // The mark of the choice slides there: the row is measured once it has settled.
    await expect(async () => {
      const sizes = await kinds.evaluate((row) => ({
        beyond: row.scrollWidth - row.clientWidth,
        lines: new Set(
          [...row.querySelectorAll("label")].map((l) => Math.round(l.getBoundingClientRect().top)),
        ).size,
      }));
      expect(sizes.lines, locale).toBe(1);
      expect(sizes.beyond, locale).toBeLessThanOrEqual(1);
    }).toPass({ timeout: 5_000 });
  }
});

test("Arabic reads from right to left, on a wide screen and on a phone", async ({ page }) => {
  for (const width of [1440, 375]) {
    await page.setViewportSize({ width, height: 800 });
    await visit(page, "ar");
    await expect(page.locator("html")).toHaveAttribute("dir", "rtl");
    const avatar = (await page.locator('[data-guide="avatar"]').boundingBox())!;
    expect(avatar.x).toBeLessThan(width / 2);
    await openPlace(page, "admin");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  }
});

test("dates in a language the browser does not know are still in that language", async ({ page }) => {
  for (const locale of ["az", "hy", "ka"]) {
    await visit(page, locale);
    await openPlace(page, "calendar");
    const title = page.locator("#calendar-title");
    await expect(title).toContainText("20");
    await expect(title).not.toContainText(/\b(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)/);
  }
});

test("an icon and its word stand in the middle of a choice", async ({ page }) => {
  await visit(page);
  for (const place of ["tasks", "calendar"]) {
    await openPlace(page, place);
    const choices = page.getByRole("dialog").locator(".mantine-SegmentedControl-label:has(svg)");
    await expect(choices.first()).toBeVisible();
    const offsets = await choices.evaluateAll((all) =>
      all.map((choice) => {
        const box = choice.getBoundingClientRect();
        const icon = choice.querySelector("svg")!.getBoundingClientRect();
        return Math.abs(icon.top + icon.height / 2 - (box.top + box.height / 2));
      }),
    );
    expect(Math.max(...offsets), place).toBeLessThan(0.6);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
  }
});

test("what a tool may do fits on a phone in every language", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 800 });
  for (const locale of ["de", "fi", "hy", "ru"]) {
    await visit(page, locale);
    await page.goto("./account/permissions/");
    // The actions are folded by subject.
    await page
      .getByTestId(/^tools-/)
      .first()
      .getByRole("button")
      .first()
      .click();
    const rule = page
      .getByTestId(/^tool-/)
      .first()
      .getByRole("radiogroup");
    await expect(rule).toBeVisible();
    const box = (await rule.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(375);
    // Its explanation stays closed until asked for, and the tabs can be read.
    await expect(page.getByRole("tooltip")).toHaveCount(0);
  }
});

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

/** The texts of the demo in a language, as the app shows them. */
function texts(locale: string) {
  const file = join(CATALOGS, `${locale}.json`);
  return JSON.parse(readFileSync(file, "utf8")) as {
    demo: Record<string, string> & { requests: Record<string, string> };
    errors: { demo: string };
  };
}

for (const locale of LOCALES) {
  test(`the card speaks the language shown: ${locale}`, async ({ page }) => {
    const { demo } = texts(locale);
    await visit(page, locale);
    const card = page.locator(".demo-note");
    // The accounts, each with what it holds, and a badge on the one in use.
    await card.getByRole("button", { name: demo.accountLived }).click();
    const lived = page.getByRole("menuitem", { name: demo.accountLived });
    await expect(lived).toContainText(demo.accountLivedHelp!);
    await expect(lived.locator(".mantine-Badge-root")).toHaveText(demo.current!);
    await expect(page.getByRole("menuitem", { name: demo.accountFresh })).toContainText(
      demo.accountFreshHelp!,
    );
    await page.keyboard.press("Escape");
    // The requests to try, and the answer to one.
    await card.getByRole("button", { name: demo.tryAsking }).click();
    const { runs } = (await (await page.request.get("./demo-data.json")).json()) as {
      runs: { request: string }[];
    };
    // Those of the recording: a request added since is in the next one.
    for (const [name, request] of Object.entries(texts("en").demo.requests)) {
      if (!runs.some((run) => run.request === request)) continue;
      await expect(page.getByRole("menuitem", { name: demo.requests[name]! })).toBeVisible();
    }
    await page.getByRole("menuitem", { name: demo.requests.trip }).click();
    await page.locator('form button[type="submit"]').last().click();
    const reply = demo.offlineReply!.replace("{request}", demo.requests.trip!);
    // Up to its arrow, which the catalogs write as a tag.
    const start = reply.split("<")[0]!.slice(0, 60);
    await expect(page.getByText(start).first()).toBeVisible({ timeout: 20_000 });
  });
}

/** The note, whichever form it has. */
const note = (page: Page) => page.locator(".demo-note");
const pill = (page: Page) => page.locator(".demo-pill");

test("on a phone the note starts small, and opens centred, just above the composer", async ({ page }) => {
  for (const size of [
    { width: 390, height: 844 },
    { width: 820, height: 1180 },
  ]) {
    await page.setViewportSize(size);
    await visit(page, "fr");
    const composer = (await page.locator('[data-guide="composer"]').boundingBox())!;
    // The greeting, or what waits for an answer: under the sphere, it stands in its place.
    const bottom = async () => {
      const box = await page.locator(".speech, main > h1").filter({ visible: true }).first().boundingBox();
      return box ? box.y + box.height : Infinity;
    };
    if (size.width <= 640) {
      await expect(note(page)).toHaveCount(0);
      // Small, it covers neither the greeting nor the composer.
      const button = (await pill(page).boundingBox())!;
      await expect.poll(bottom).toBeLessThanOrEqual(button.y);
      expect(button.y + button.height).toBeLessThanOrEqual(composer.y);
      await pill(page).click();
    }
    const card = (await note(page).boundingBox())!;
    expect(Math.abs(card.x + card.width / 2 - (composer.x + composer.width / 2))).toBeLessThan(2);
    // Just above what is above the composer: the requests of the moment have their button there.
    const requests = page.getByTestId("request-pill");
    const below = (await requests.isVisible()) ? (await requests.boundingBox())! : composer;
    const gap = below.y - (card.y + card.height);
    expect(gap).toBeGreaterThanOrEqual(8);
    expect(gap).toBeLessThanOrEqual(20);
    // It stays readable above the note.
    await expect.poll(bottom).toBeLessThanOrEqual(card.y);
    await page.evaluate(() => sessionStorage.removeItem("bragnan-demo-note"));
  }
});

test("the note is made small and opened again, by mouse and by keyboard, and stays so", async ({ page }) => {
  const { demo } = texts("en");
  await visit(page);
  await note(page).getByRole("button", { name: demo.hide }).click();
  await expect(note(page)).toHaveCount(0);
  const button = page.getByRole("button", { name: demo.show });
  await expect(button).toBeFocused();
  // It says what it is.
  await button.hover();
  await expect(page.getByRole("tooltip")).toHaveText(demo.show!);
  // Kept while the tab is open.
  await page.reload();
  await expect(button).toBeVisible();
  await expect(note(page)).toHaveCount(0);
  await button.focus();
  await page.keyboard.press("Enter");
  await expect(note(page)).toBeVisible();
  await expect(note(page).getByRole("button", { name: demo.hide })).toBeFocused();
  await page.reload();
  await expect(note(page)).toBeVisible();
});

test("inside another page, the note starts small", async ({ page }) => {
  // A page of this computer too: the browser keeps public sites from showing a local address.
  await page.goto("./demo-data.json");
  await page.evaluate(() => {
    const frame = document.createElement("iframe");
    frame.src = new URL("./", location.href).href;
    frame.style.cssText = "width: 1200px; height: 800px";
    document.body.replaceChildren(frame);
  });
  const frame = page.frameLocator("iframe");
  await expect(frame.locator(".demo-pill")).toBeVisible();
  await expect(frame.locator(".demo-note")).toHaveCount(0);
  await frame.locator(".demo-pill").click();
  await expect(frame.locator(".demo-note")).toBeVisible();
});

test("the small note's halo moves, unless less motion is asked for", async ({ browser }) => {
  for (const [reducedMotion, name] of [
    ["no-preference", "demo-halo"],
    ["reduce", "none"],
  ] as const) {
    const context = await browser.newContext({ reducedMotion });
    const page = await context.newPage();
    await page.addInitScript(() => sessionStorage.setItem("bragnan-demo-note", "small"));
    await visit(page);
    expect(await pill(page).evaluate((el) => getComputedStyle(el, "::before").animationName)).toBe(name);
    await context.close();
  }
});

/** What the demo's account holds, in a language: every text of its catalog, by its place in it. */
function fiction(locale: string) {
  const all = new Map<string, string>();
  const read = (value: unknown, at: string) => {
    if (typeof value === "string") all.set(at, value);
    else for (const [k, v] of Object.entries(value as object)) read(v, `${at}.${k}`);
  };
  read(JSON.parse(readFileSync(join(CATALOGS, "demo", `${locale}.json`), "utf8")), "");
  // And what was asked, whose first words are the title of its card.
  for (const [name, request] of Object.entries(texts(locale).demo.requests)) {
    all.set(`request.${name}`, request.replace(/[^\p{L}\p{N}]+$/u, ""));
    all.set(`title.${name}`, request.split(/\s+/).slice(0, 5).join(" "));
  }
  return all;
}

for (const locale of LOCALES.filter((l) => l !== "en")) {
  test(`what the account holds is in the language shown: ${locale}`, async ({ page }) => {
    const english = fiction("en");
    const here = fiction(locale);
    await visit(page, locale);
    const left = async (place: string) => {
      const shown = await page.locator("body").innerText();
      // As words of their own: "Lisbonne" is not "Lisbon". The whole line, for the message of a failure: a text
      // the demo translates may be inside one that it does not know.
      const said = (text: string) => {
        const words = text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
        return new RegExp(`[^\\n]*(?<!\\p{L})${words}(?!\\p{L})[^\\n]*`, "u").exec(shown)?.[0];
      };
      const still = [...english]
        .filter(([at, text]) => here.get(at) !== text && said(text))
        .map(([at, text]) => [at, text, said(text)]);
      expect(still, `${place} in ${locale}`).toEqual([]);
      return shown;
    };
    // The cards of what was asked, and when: in the language too, where the browser does not know it.
    const cards = page.getByTestId("request-rail");
    await expect(cards).toBeVisible();
    await expect(cards).not.toContainText(/[-−]\d+ (h|min|d|m)\b/);
    await left("home");
    await openPlace(page, "memory");
    await expect(page.getByText(here.get(".memories.cats")!).first()).toBeVisible();
    await left("memory");
    await page.keyboard.press("Escape");
    await openPlace(page, "tasks");
    await expect(page.getByText(here.get(".tasks.quotes")!).first()).toBeVisible();
    await left("tasks");
  });
}

/** What breaks a page: an error React could not show past. */
function crashesOf(page: Page) {
  const crashes: string[] = [];
  page.on("pageerror", (e) => crashes.push(e.message));
  return crashes;
}

test("a permission can be changed", async ({ page }) => {
  const crashes = crashesOf(page);
  await visit(page);
  await openPlace(page, "account");
  await page.locator('[data-guide="section.permissions"]').click();
  await page
    .getByTestId(/^tools-/)
    .first()
    .getByRole("button")
    .first()
    .click();
  const rules = page.getByRole("dialog").getByRole("radiogroup").first();
  for (const choice of ["Allow", "Ask"]) {
    await rules.getByText(choice, { exact: true }).click();
    await expect(rules.getByRole("radio", { name: choice, exact: true })).toBeChecked();
  }
  expect(crashes).toEqual([]);
});

for (const place of ["account", "admin"]) {
  test(`every switch and choice of ${place} can be pressed`, async ({ page }) => {
    test.setTimeout(180_000);
    const crashes = crashesOf(page);
    await visit(page);
    await openPlace(page, place);
    const dialog = page.getByRole("dialog").first();
    const sections = dialog.locator('[data-guide^="section."]');
    for (let i = 0; i < (await sections.count()); i++) {
      const section = sections.nth(i);
      const name = await section.getAttribute("data-guide");
      await section.click();
      await page.waitForTimeout(150);
      // What is folded by subject is opened first.
      if (name === "section.permissions") {
        await page
          .getByTestId(/^tools-/)
          .first()
          .getByRole("button")
          .first()
          .click();
      }
      const controls = dialog.locator(
        '[role="tabpanel"] :is(input[type="checkbox"], input[type="radio"]):not([disabled])',
      );
      for (let n = 0; n < Math.min(await controls.count(), 25); n++) {
        await controls.nth(n).evaluate((el) => (el as HTMLInputElement).click());
        // A window asked for (a confirmation) appears a frame or two later, after its effect runs:
        // a fixed wait missed it on a busy computer.
        await page.evaluate(
          () =>
            new Promise((done) =>
              requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 30))),
            ),
        );
        // What asks first (a confirmation, a form) is answered no.
        const open = await page.getByRole("dialog").count();
        for (let left = open; left > 1; left--) {
          await page.keyboard.press("Escape");
          await expect(page.getByRole("dialog")).toHaveCount(left - 1);
        }
      }
      expect(crashes, `${name}`).toEqual([]);
      await expect(section, `${name}`).toBeVisible();
    }
  });
}

test("what only a real instance can do is said, and nothing leaves the page", async ({ page }) => {
  const sent: string[] = [];
  page.on("request", (r) => r.url().includes("/api/") && sent.push(`${r.method()} ${r.url()}`));
  await visit(page);
  await openPlace(page, "files");
  // Those of the window, once they are there: the message box has one of its own.
  await page
    .getByRole("dialog")
    .locator('input[type="file"]')
    .first()
    .setInputFiles({
      name: "holiday.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("private"),
    });
  await expect(page.getByText(texts("en").errors.demo).first()).toBeVisible();
  expect(sent).toEqual([]);
});

test("each page keeps its own scroll, and a new one starts at the top", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 620 });
  await visit(page);
  await openPlace(page, "account");
  const box = page.locator(".panel-modal .panel-column:visible");
  const top = () => box.evaluate((el) => el.scrollTop);
  const section = (id: string) => page.locator(`[data-guide="section.${id}"]`).click();
  await section("notifications");
  await expect.poll(() => box.evaluate((el) => el.scrollHeight - el.clientHeight)).toBeGreaterThan(160);
  await box.evaluate((el) => el.scrollTo({ top: 120 }));
  await expect.poll(top).toBe(120);
  await page.waitForTimeout(50);

  await section("permissions");
  await expect.poll(top).toBe(0);
  await section("notifications");
  await expect.poll(top).toBe(120);

  // Another panel is another page; coming back, or reloading, resumes where it was.
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await openPlace(page, "admin");
  await expect.poll(top).toBe(0);
  await page.waitForTimeout(300);
  // The same screen is there after a reload: its address says so.
  await page.reload();
  await expect(page.locator('[data-guide="section.members"]')).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await openPlace(page, "account");
  await section("notifications");
  await expect.poll(top).toBe(120);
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
  const width = () => area.evaluate((el) => (el as HTMLElement).offsetWidth);
  await expect.poll(width).toBeLessThan(260);
  const small = await width();
  const grow = await orb.evaluate(async (el: HTMLElement) => {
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

test("the search finds what the demo remembers, as it is typed", async ({ page }) => {
  await visit(page);
  await page.locator('button[data-guide="search"]').first().click();
  const search = page.getByRole("dialog", { name: "Search" });
  const field = search.getByRole("textbox");
  const list = search.locator(".mantine-Spotlight-actionsList");
  // One field over its results: no title in sight, and neither the field nor the line under it
  // changes when it is typed in.
  const look = async () => [
    await field.evaluate((el) => getComputedStyle(el).backgroundColor),
    await list.evaluate((el) => getComputedStyle(el).borderTopColor),
  ];
  const title = await search.locator(".mantine-Spotlight-header").boundingBox();
  expect(title?.height).toBeLessThanOrEqual(1);
  await expect(field).toBeFocused();
  const typing = await look();
  expect(typing[1]).not.toBe("rgba(0, 0, 0, 0)");
  await field.pressSequentially("lisbon", { delay: 30 });
  await expect(search.getByRole("button", { name: /Lisbon/ }).first()).toBeVisible();
  await field.fill("0000");
  await expect(search.getByText("Nothing found.")).toBeVisible();
  await field.evaluate((el) => (el as HTMLElement).blur());
  expect(await look()).toEqual(typing);
});

test("activity opens on its first run, and on the list on a phone", async ({ page }) => {
  await visit(page);
  await openPlace(page, "activity");
  const dialog = page.getByRole("dialog");
  const first = dialog.getByRole("list", { name: "Runs" }).getByRole("button").first();
  await expect(first).toHaveAttribute("aria-current", "true");
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await page.setViewportSize({ width: 390, height: 800 });
  await openPlace(page, "activity");
  await expect(first).toBeVisible();
  await expect(first).not.toHaveAttribute("aria-current", "true");
});

test("small controls say what they do, and stand as tall as the field beside them", async ({ page }) => {
  await visit(page);
  await openPlace(page, "memory");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Edit", exact: true }).first().hover();
  await expect(page.getByRole("tooltip")).toHaveText("Edit");
  const height = async (role: "textbox" | "button", name: string) =>
    (await dialog.getByRole(role, { name, exact: true }).boundingBox())!.height;
  expect(await height("button", "Search")).toBe(await height("textbox", "Search memory and documents"));
  const kinds = (await dialog.getByRole("radiogroup").first().boundingBox())!.height;
  expect(Math.round(kinds)).toBe(await height("button", "Search"));
  await dialog.getByRole("tab", { name: "Topics" }).click();
  await dialog
    .getByRole("listitem")
    .getByText(/^\d+ (memory|memories)$/)
    .first()
    .hover();
  await expect(page.getByRole("tooltip")).toContainText("What Bragnan remembers about this topic");
});

test("a long list is searched in a field of its own, by mouse and by keyboard", async ({ page }) => {
  await visit(page);
  await openPlace(page, "account");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("tab", { name: "Profile", exact: true }).click();
  const zone = dialog.getByRole("combobox", { name: "Time zone" });
  await zone.click();
  const search = page.getByRole("textbox", { name: "Search this list" });
  await expect(search).toBeFocused();
  await search.pressSequentially("new york");
  await expect(page.getByRole("option")).toHaveCount(1);
  await page.keyboard.press("Enter");
  await expect(zone).toContainText(/^New York \(UTC-0[45]:00\)$/);
  await expect(zone).toBeFocused();
  // Typing on the closed field searches at once; Escape closes the list, not the window.
  await page.keyboard.type("tok");
  await expect(search).toHaveValue("tok");
  await expect(page.getByRole("option", { name: /^Tokyo/ })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("option")).toHaveCount(0);
  await expect(dialog).toBeVisible();
  await expect(zone).toContainText("New York");
  // Tab leaves the list for the next field.
  await zone.click();
  await expect(search).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("option")).toHaveCount(0);
  await expect(dialog.getByRole("button", { name: "Save", exact: true }).first()).toBeFocused();
  // A short list has no search, and goes to the option a key starts.
  const theme = dialog.getByRole("combobox", { name: "Theme" });
  await theme.click();
  await expect(page.getByRole("option")).toHaveCount(3);
  await expect(search).toHaveCount(0);
  await page.keyboard.press("Escape");
  await theme.press("l");
  await expect(page.getByRole("option", { name: "Light" })).toHaveAttribute("data-combobox-selected", "true");
  await page.keyboard.press("Enter");
  await expect(theme).toHaveText("Light");
  await expect(page.locator("html")).toHaveAttribute("data-mantine-color-scheme", "light");
});

test("a skill's tools are chosen from a list, by what they do", async ({ page }) => {
  await visit(page);
  await openPlace(page, "skills");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "New skill", exact: true }).click();
  const tools = dialog.getByRole("combobox", { name: "Tools it uses" });
  await tools.press("Enter");
  const search = page.getByRole("textbox", { name: "Search this list" });
  await search.fill("calendar event");
  await page.getByRole("option", { name: /^Create a calendar event/ }).click();
  // Each says what it does, and is found by those words or by its technical name.
  await search.fill("by list, date or status");
  await expect(page.getByRole("option")).toHaveText([/^List tasks.*Reads your tasks and the shared ones/]);
  await search.fill("list_tasks");
  await page.getByRole("option", { name: /^List tasks/ }).click();
  await page.keyboard.press("Escape");
  await expect(dialog.getByText("Create a calendar event")).toBeVisible();
  await tools.press("Backspace");
  await expect(dialog.getByText("List tasks")).toHaveCount(0);
  await expect(dialog.getByText("Create a calendar event")).toBeVisible();
});

test("each screen has its address: reloading, going back and sharing it come to the same place", async ({
  page,
}) => {
  await visit(page);
  const path = () => new URL(page.url()).pathname.replace(/^\/demo/, "");
  const dialog = page.getByRole("dialog");
  await openPlace(page, "account");
  expect(path()).toBe("/account/general/");
  await dialog.getByRole("tab", { name: "Voice" }).click();
  expect(path()).toBe("/account/voice/");
  await page.reload();
  await expect(dialog.getByRole("tab", { name: "Voice" })).toHaveAttribute("aria-selected", "true");

  // A button that leads to another screen: a way back appears, and the browser's own does the same.
  await dialog.getByRole("button", { name: "Voice models of this server" }).click();
  await expect(dialog.getByRole("tab", { name: "Voice models" })).toHaveAttribute("aria-selected", "true");
  expect(path()).toBe("/admin/voices/");
  await dialog.getByRole("tab", { name: "Domains" }).click();
  expect(path()).toBe("/admin/domains/");
  await dialog.getByRole("button", { name: "Back to My Bragnan" }).click();
  await expect(dialog.getByRole("tab", { name: "Voice" })).toHaveAttribute("aria-selected", "true");
  expect(path()).toBe("/account/voice/");
  await page.goForward();
  await expect(dialog.getByRole("tab", { name: "Voice models" })).toHaveAttribute("aria-selected", "true");
  await page.goBack();
  expect(path()).toBe("/account/voice/");

  // Closing leaves the address of the presence screen.
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  expect(path()).toBe("/");
  await page.goBack();
  await expect(dialog).toBeVisible();

  // An address opened cold, one of something the account holds, and one that does not exist.
  await page.goto("./memory/graph/");
  await expect(dialog.getByRole("tab", { name: "Graph" })).toHaveAttribute("aria-selected", "true");
  await page.goto("./tasks/board/?list=inbox");
  await expect(dialog.getByRole("radio", { name: "Board" })).toBeChecked();
  await page.goto("./activity/");
  await dialog.getByRole("list", { name: "Runs" }).getByRole("button").nth(1).click();
  const run = path();
  expect(run).toMatch(/^\/activity\/[0-9a-f-]{36}\/$/);
  // Only what was asked: the line below it says how long ago, which changes while the test runs.
  const [asked] = (await dialog.locator('button[aria-current="true"]').innerText()).split("\n");
  await page.goto(`.${run}`);
  await expect(dialog.locator('button[aria-current="true"]')).toContainText(asked!);
  expect(path()).toBe(run);
});
