// Sample text in other languages, on purpose. cspell:ignore Ouvrir appareil déconnecter Fermer Français Paramètres pensez quoi votre vous Écrire Dzień dobry polski Dzie lisb Repot Nordlys
import layouts from "../../../contracts/layouts.json";
import AxeBuilder from "@axe-core/playwright";
import { createHash, createHmac, randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import { chromium, expect, test, type Locator, type Page, type Route } from "@playwright/test";
import { eachMenu, openSection } from "./sections";

// One sequential story on a fresh instance: setup → presence → menu → settings → logout → login.
test.describe.configure({ mode: "serial" });

const email = "e2e-admin@example.test";
const password = `e2e-${Math.random().toString(36).slice(2)}-passphrase`;
let page: Page;

/**
 * Axe on a still page: transitions and animations that end are let finish first, so a colour
 * is never measured half way through a fade. Endless ones (the sphere's glow) are left running.
 */
async function still() {
  await page.evaluate(() =>
    Promise.all(
      document
        .getAnimations()
        .filter((a) => Number.isFinite(Number(a.effect?.getComputedTiming().endTime)))
        .map((a) => a.finished.catch(() => undefined)),
    ),
  );
  return new AxeBuilder({ page });
}

/**
 * Presses the button of a window that may ask for the password. A sign-in stops being recent at any moment of the story, also
 * between the window and its button: the field then comes after the first press, and the button is pressed again.
 */
async function confirmed(window: Locator, name: string, done: () => Promise<void>) {
  const button = window.getByRole("button", { name, exact: true });
  const typed = window.getByLabel("Your password");
  await expect(button).toBeVisible();
  if (await typed.isVisible()) await typed.fill(password);
  await button.click();
  await expect(async () => {
    if ((await typed.isVisible()) && (await typed.inputValue()) === "") {
      await typed.fill(password);
      await button.click();
    }
    await done();
  }).toPass({ timeout: 30_000 });
}

test.beforeAll(async ({ browser }) => {
  page = await (await browser.newContext({ permissions: ["notifications", "microphone"] })).newPage();
  page.on("pageerror", (e) => pageErrors.push(e.stack ?? e.message));
  // Anything the Content-Security-Policy blocks is a bug: either an injection or a missing source.
  page.on("console", (m) => {
    if (m.type() === "error" && /Content Security Policy/i.test(m.text())) pageErrors.push(m.text());
    // A broken message shows its key on screen; next-intl only says so here.
    if (
      m.type() === "error" &&
      /(INVALID|MISSING|INSUFFICIENT)_\w+|FORMATTING_ERROR|ENVIRONMENT_FALLBACK/.test(m.text())
    )
      pageErrors.push(m.text());
  });
});

// Test-only buckets stay up until the end: once files moved there, later stories store there too.
const buckets: { close: () => void }[] = [];
test.afterAll(() => {
  for (const b of buckets) b.close();
});

// Any uncaught client error fails the story, even when the UI happens to recover.
const pageErrors: string[] = [];

/**
 * Somebody in front of the microphone of `device` who does what the screen asks: says the phrase, or something
 * else (the same sounds backwards) while it asks for something else. A recording of a fixed length said the phrase
 * at the wrong step on a slow computer.
 */
async function somebodySpeaks(device: Page) {
  const said = readFileSync(join(__dirname, "sounds/ok-bragnan.wav")).subarray(44).toString("base64");
  await device.addInitScript((pcm) => {
    const bytes = Uint8Array.from(atob(pcm), (c) => c.charCodeAt(0));
    const phrase = Float32Array.from(new Int16Array(bytes.buffer), (n) => n / 32_768);
    const other = phrase.toReversed();
    navigator.mediaDevices.getUserMedia = async () => {
      const audio = new AudioContext();
      const out = audio.createMediaStreamDestination();
      const speak = () => {
        if (!out.stream.active) return void audio.close();
        const talks = document.body.innerText.includes("Now say anything else");
        const sound = audio.createBuffer(1, phrase.length, 16_000);
        sound.copyToChannel(talks ? other : phrase, 0);
        const voice = audio.createBufferSource();
        voice.buffer = sound;
        voice.connect(out);
        voice.onended = () => setTimeout(speak, talks ? 900 : 1_900);
        voice.start();
      };
      setTimeout(speak, 1_500);
      return out.stream;
    };
  }, said);
}

/** Searches a long list and takes the first option that has `text`. */
async function pick(field: Locator, text: string) {
  await field.click();
  await page.getByRole("textbox", { name: "Search this list" }).fill(text);
  await page.getByRole("option").filter({ hasText: text }).first().click();
}

/** Chooses a date (`YYYY-MM-DD`) in our calendar, and its time when there is one, on 24 hours. */
async function pickDate(field: Locator, date: string, time?: string) {
  await field.click();
  const calendar = page
    .getByRole("dialog")
    .filter({ has: page.getByRole("button", { name: "Choose a month" }) })
    .last();
  const year = Number(date.slice(0, 4));
  const named = (options: Intl.DateTimeFormatOptions) =>
    new Intl.DateTimeFormat("en", { ...options, timeZone: "UTC" }).format(new Date(`${date}T00:00:00Z`));
  await calendar.getByRole("button", { name: "Choose a month" }).click();
  await page.getByRole("button", { name: "Choose a year" }).click();
  for (let decade = Math.floor(new Date().getFullYear() / 10); decade < Math.floor(year / 10); decade++)
    await page.getByRole("button", { name: "Later years" }).click();
  await page.getByRole("button", { name: String(year), exact: true }).click();
  await page.getByRole("button", { name: named({ month: "short" }), exact: true }).click();
  await page.getByRole("button", { name: named({ dateStyle: "full" }), exact: true }).click();
  if (time) await typeTime(calendar, time);
  if (await page.getByRole("button", { name: "Done", exact: true }).isVisible())
    await page.getByRole("button", { name: "Done", exact: true }).click();
}

/** Types a time given on 24 hours, in a field that has English's twelve. */
async function typeTime(field: Locator, time: string) {
  const [hours, minutes] = time.split(":").map(Number) as [number, number];
  await field.getByRole("spinbutton", { name: "hour" }).fill(String(hours % 12 || 12));
  await field.getByRole("spinbutton", { name: "minute" }).fill(String(minutes));
  await field.locator("[data-am-pm]").press(hours < 12 ? "a" : "p");
}

/** What a request that changes something carries, as the app sends it. */
async function csrfToken(): Promise<string> {
  return (await page.context().cookies()).find((c) => c.name === "bragnan_csrf")?.value ?? "";
}

/**
 * Shows what this address of the API answers without the words written for the offline model: they say what it is to
 * answer, and nobody writes them in the app.
 */
async function withoutCues(path: string) {
  await page.route(`**${path}`, async (route) => {
    if (route.request().method() !== "GET") return route.fallback();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(/ \[\[say\]\] \{.*?\}(?=")/g, ""),
    });
  });
}

/** Creates a task through the API and returns its id: deleting one is the reference sensitive action. */
async function newTask(title: string): Promise<string> {
  const res = await page.request.post("/api/v1/tasks", {
    headers: { "x-csrf-token": await csrfToken() },
    data: { title },
  });
  expect(res.status()).toBe(201);
  return ((await res.json()) as { id: string }).id;
}
test.afterEach(() => {
  expect(pageErrors, pageErrors.join("\n\n")).toEqual([]);
});

test("first run: setup link creates the administrator", async () => {
  const token = process.env.SETUP_TOKEN;
  test.skip(!token, "SETUP_TOKEN not provided");
  // Opened without its link, as someone who types the address: the page says what is missing.
  await page.goto("/setup");
  await expect(page.getByRole("heading", { name: "Welcome to Bragnan" })).toBeVisible();
  await expect(page.getByText("Open your setup link")).toBeVisible();
  const fillIn = async () => {
    await page.getByRole("textbox", { name: "First name" }).fill("Ada");
    await page.getByRole("textbox", { name: "Last name" }).fill("Lovelace");
    await page.getByRole("textbox", { name: "Email", exact: true }).fill(email);
    await page.getByRole("textbox", { name: "Password", exact: true }).fill(password);
  };
  await fillIn();
  await page.getByRole("button", { name: "Create my instance" }).click();
  await expect(page.getByText("The setup token is missing.")).toBeVisible();
  // A link that was replaced says so, instead of the same words as no link at all.
  await page.evaluate(() => void (location.hash = "#token=bgb_replaced-by-a-newer-one"));
  await expect(page.getByText("Open your setup link")).toBeHidden();
  await page.getByRole("button", { name: "Create my instance" }).click();
  await expect(page.getByText("This setup link no longer works")).toBeVisible();
  // The right link, opened in the same tab, then another language: the token stays.
  await page.evaluate((t) => void (location.hash = `#token=${t}`), token);
  for (const language of ["Français", "English"]) {
    await page.getByRole("combobox").click();
    await page.getByRole("option", { name: language }).click();
  }
  await expect(page.getByRole("heading", { name: "Welcome to Bragnan" })).toBeVisible();
  await page.reload();
  await expect(page).not.toHaveURL(/token=/); // fragment removed from the address bar
  await fillIn();
  // How free the assistant is: careful unless the installer was told otherwise, with what each mode means.
  const modes = page.getByTestId("mode-picker");
  await expect(modes.getByRole("radio", { name: "Careful" })).toBeChecked();
  await modes.getByText("Free", { exact: true }).click();
  await expect(modes).toContainText("It still asks before paying");
  await expect(modes.getByRole("alert")).toContainText("An assistant can be wrong");
  await page.screenshot({ path: "e2e/.results/setup-mode.png", fullPage: true });
  await modes.getByText("Careful", { exact: true }).click();
  await expect(modes.getByRole("alert")).toHaveCount(0);
  await page.getByRole("button", { name: "Create my instance" }).click();
  await expect(page.getByRole("heading", { name: "What’s on your mind, Ada?" })).toBeVisible();
});

test("pages carry a nonce-based Content-Security-Policy", async () => {
  const res = await page.request.get("/login");
  const csp = res.headers()["content-security-policy"] ?? "";
  expect(csp).toMatch(/script-src 'self' 'nonce-[A-Za-z0-9+/=]+' 'strict-dynamic'/);
  expect(csp).toContain("frame-ancestors 'none'");
  expect(csp).toContain("object-src 'none'");
  expect(csp).not.toContain("unsafe-eval");
  const nonce = /'nonce-([^']+)'/.exec(csp)?.[1];
  expect(await res.text()).toContain(`nonce="${nonce}"`);
  // A fresh nonce for every page.
  const again = (await page.request.get("/login")).headers()["content-security-policy"];
  expect(again).not.toBe(csp);
});

test("setup assistant: simple steps, a model recommendation, advanced mode, then the guide", async () => {
  const wizard = page.getByRole("dialog", { name: "Set up your assistant" });
  await expect(wizard).toBeVisible();
  await expect(wizard.getByRole("heading", { name: "Step 1 of 9 · Profile" })).toBeVisible();
  await expect(wizard.getByText("nothing subscribes you to a paid service")).toBeVisible();
  await wizard.getByRole("button", { name: "Next" }).click();
  // The mode chosen on the page before is in place, and can be changed here.
  await expect(wizard.getByRole("heading", { name: "Step 2 of 9 · Autonomy" })).toBeVisible();
  await expect(wizard.getByText("Now: Careful")).toBeVisible();
  await wizard.getByRole("button", { name: "Next" }).click();
  // What everyone has here, one switch each.
  await expect(wizard.getByRole("heading", { name: "Step 3 of 9 · Features" })).toBeVisible();
  await expect(wizard.getByRole("switch", { name: "Waking Bragnan by voice" })).toBeChecked();
  await wizard.getByRole("button", { name: "Next" }).click();
  // Proposed, and off: nobody receives one without asking for it.
  await expect(wizard.getByRole("heading", { name: "Step 4 of 9 · Morning brief" })).toBeVisible();
  await expect(wizard.getByRole("button", { name: "Turn on" })).toBeVisible();
  await wizard.getByRole("button", { name: "Next" }).click();
  await expect(wizard.getByRole("heading", { name: "Step 5 of 9 · Models" })).toBeVisible();
  // The recommendation comes from this server's memory, shown to administrators.
  await expect(
    wizard.getByRole("region", { name: /fit on this server|A hosted service is recommended/ }),
  ).toContainText(/This server: \d+ GB of memory, \d+ processor threads\./);
  await page.screenshot({ path: "e2e/.results/setup-assistant.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  // Advanced mode adds voice, memory, limits, permissions, integrations, storage and network; the step stays.
  await wizard.getByText("Advanced", { exact: true }).click();
  await expect(wizard.getByRole("heading", { name: "Step 5 of 21 · Models" })).toBeVisible();
  await wizard.getByRole("button", { name: "Next" }).click();
  await expect(wizard.getByRole("heading", { name: "Step 6 of 21 · Search on the web" })).toBeVisible();
  await wizard.getByRole("button", { name: "Next" }).click();
  await expect(wizard.getByRole("heading", { name: "Step 7 of 21 · Memory search" })).toBeVisible();
  await wizard.getByRole("button", { name: "Next" }).click();
  await expect(wizard.getByRole("heading", { name: "Step 8 of 21 · Voice" })).toBeVisible();
  await expect(wizard.getByRole("radio", { name: "As decided for everyone" })).toBeChecked();
  const reads = wizard.getByRole("radiogroup", { name: "Read aloud by" });
  await expect(reads.getByRole("radio", { name: "Your browser" })).toBeChecked();
  await wizard.getByText("Simple", { exact: true }).click();
  await expect(wizard.getByRole("heading", { name: "Step 1 of 9 · Profile" })).toBeVisible();
  // Nobody chose a search service on this server yet: the simple mode asks too.
  for (let i = 0; i < 5; i++) await wizard.getByRole("button", { name: "Next" }).click();
  await expect(wizard.getByRole("heading", { name: "Step 6 of 9 · Search on the web" })).toBeVisible();
  // Nor a browser: the sandbox of this instance can have one.
  await wizard.getByRole("button", { name: "Next" }).click();
  await expect(wizard.getByRole("heading", { name: "Step 7 of 9 · Browser" })).toBeVisible();
  for (let i = 0; i < 2; i++) await wizard.getByRole("button", { name: "Next" }).click();
  await expect(wizard.getByRole("heading", { name: "Step 9 of 9 · Security" })).toBeVisible();
  await wizard.getByRole("button", { name: "Finish" }).click();
  await expect(wizard).toHaveCount(0);
});

test("presence screen: sphere, status, composer, guide", async () => {
  // Only what is useful: no logo, slogan, idle status, theme, guide or settings buttons.
  await expect(page.getByRole("heading", { name: "What’s on your mind, Ada?" })).toBeVisible();
  await expect(page.getByText(/Here when you need me|Your intelligence|Not another chatbot/)).toHaveCount(0);
  // Search, the pages, notifications and the account.
  await expect(page.locator("header").getByRole("button")).toHaveCount(4);
  await expect(page.getByRole("textbox", { name: "Message Bragnan" })).toBeVisible();
  // The tour starts once the setup assistant closes. Using the control it shows goes on.
  await expect(page.getByRole("dialog", { name: "This is Bragnan" })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/presence-first-visit.png" });
  await page.getByRole("button", { name: "Open menu" }).click();
  const menu = page.getByRole("dialog", { name: "Everything is around it" });
  await expect(menu).toBeVisible();
  await expect(menu).toContainText("2 of 7");
  await expect(page.getByRole("menuitem", { name: "Memory" })).toBeVisible();
  // The rest of the screen is out of reach, and a click there changes nothing.
  await page.mouse.click(30, 300);
  await expect(menu).toBeVisible();
  await expect(page.getByRole("button", { name: "Close menu" })).toHaveAttribute("aria-expanded", "true");
  for (let i = 0; i < 3; i++) await page.getByRole("button", { name: "Next" }).click();
  // It opens the panel the place is in, then leaves it for the next one.
  await expect(page.getByRole("dialog", { name: "Make it yours" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Profile" })).toBeVisible();
  const results = await (await still()).include('[data-testid="guide"]').analyze();
  expect(results.violations.map((v) => v.id)).toEqual([]);
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("dialog", { name: "Or just speak" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Profile" })).toHaveCount(0);
  await page.keyboard.press("ArrowRight");
  await page.getByRole("button", { name: "Got it" }).click();
  await expect(page.getByTestId("guide")).toHaveCount(0);
  // It was seen: another visit does not start it again.
  await page.reload();
  await expect(page.getByRole("textbox", { name: "Message Bragnan" })).toBeVisible();
  await expect(page.getByTestId("guide")).toHaveCount(0);
  // Nobody chose an avatar yet: the account button shows initials, and its name holds what it shows
  // (WCAG 2.5.3). Asked here, before the story of avatars gives a picture and the question goes away.
  const account = page.getByRole("button", { name: /^Account menu for / });
  await expect(account.locator('[data-avatar="initials"]')).toBeVisible();
  const engine = (await still()).include('[data-guide="avatar"]');
  const named = await engine.withRules(["label-content-name-mismatch"]).analyze();
  expect(named.violations.map((v) => v.id)).toEqual([]);
  expect(named.passes.map((v) => v.id)).toEqual(["label-content-name-mismatch"]);
  // Nobody asked anything yet: who comes from another assistant finds the way in, before any model.
  const another = page.getByRole("button", { name: "I come from another assistant" });
  await expect(another).toBeVisible();
  // The sphere leaves it its room: nothing is under the composer, so the screen has nothing to scroll.
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollHeight - window.innerHeight))
    .toBe(0);
  await another.click();
  await expect(page).toHaveURL(/\/account\/import$/);
  await expect(page.getByRole("heading", { name: "Import from another assistant" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: "My Bragnan" })).toHaveCount(0);
});

test("orbital menu: every place, first at 6 o'clock, keyboard, Escape, and where a click closes it", async () => {
  const orb = page.getByRole("button", { name: /Open menu|Close menu/ });
  // The guide may have left the menu open: start from a closed menu so focus handling is exercised.
  if ((await orb.getAttribute("aria-expanded")) === "true") await orb.click();
  await expect(orb).toHaveAttribute("aria-expanded", "false");
  await orb.click();
  const items = page.getByRole("menuitem");
  await expect(items).toHaveCount(14);
  const places = await items.evaluateAll((els) => els.map((e) => e.getAttribute("aria-label")));
  const orbBox = (await orb.boundingBox())!;
  const first = (await items.first().boundingBox())!;
  expect(Math.abs(first.x + first.width / 2 - (orbBox.x + orbBox.width / 2))).toBeLessThan(4);
  expect(first.y).toBeGreaterThan(orbBox.y + orbBox.height / 2);
  await expect(items.first()).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect(items.nth(1)).toBeFocused();
  await page.keyboard.press("End");
  await expect(items.nth(13)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(orb).toHaveAttribute("aria-expanded", "false");
  await expect(orb).toBeFocused();

  // A click just beside a button is a miss; one far from all closes the menu. Its buttons come from the
  // sphere one after the other: beside one is known once they are all in their place.
  await orb.click();
  await expect(items.first()).toBeFocused();
  await still();
  const placed = (await items.first().boundingBox())!;
  await page.mouse.click(placed.x + placed.width / 2, placed.y + placed.height + 20);
  await expect(orb).toHaveAttribute("aria-expanded", "true");
  await page.mouse.click(30, 300);
  await expect(orb).toHaveAttribute("aria-expanded", "false");

  // The menu of the avatar has the pages, the same places in the same order, then signing out.
  await page.getByRole("button", { name: /^Account menu for / }).click();
  await expect(page.getByRole("menuitem")).toHaveText([
    "Pages",
    ...(places as string[]),
    "Sign out of this device",
  ]);
  await page.keyboard.press("Escape");
});

test("a page chosen to open first takes the place of the home screen, until it is deleted", async () => {
  const headers = { "x-csrf-token": await csrfToken() };
  const made = await page.request.post("/api/v1/pages", {
    headers,
    data: { name: "Mornings", start: "day" },
  });
  expect(made.ok()).toBe(true);
  const { id } = (await made.json()) as { id: string };
  await page.goto("/pages");
  const card = page.getByTestId("page-card").filter({ hasText: "Mornings" });
  await card.getByRole("button", { name: /Change or delete/ }).click();
  const kept = page.waitForResponse(
    (r) => r.url().endsWith("/api/v1/me") && r.request().method() === "PATCH",
  );
  await page.getByRole("menuitem", { name: /^Open this page first/ }).click();
  expect((await kept).ok()).toBe(true);
  await expect(card.getByText("Opens first")).toBeVisible();

  // Whoever comes to Bragnan sees it; the home screen is one press away, and any other address says what it shows.
  await page.goto("/");
  await expect(page).toHaveURL(new RegExp(`/pages/${id}$`));
  await expect(page.getByRole("heading", { level: 1, name: "Mornings" })).toBeVisible();
  await page.keyboard.press("Alt+KeyP");
  await expect(page.locator('[data-guide="sphere"]')).toBeVisible();
  await expect(page).toHaveURL(/\/$/);
  await page.goto("/tasks");
  await expect(page).toHaveURL(/\/tasks$/);

  // Deleted, it gives way by itself.
  expect((await page.request.delete(`/api/v1/pages/${id}`, { headers })).ok()).toBe(true);
  await page.goto("/");
  await expect(page.locator('[data-guide="sphere"]')).toBeVisible();
  await expect(page).toHaveURL(/\/$/);
});

test("the menu opens like the hand of a clock, and closes backwards", async ({ browser }) => {
  const moving = await (
    await browser.newContext({
      storageState: await page.context().storageState(),
      reducedMotion: "no-preference",
    })
  ).newPage();
  // Applying a theme stops every transition for a moment (Mantine): a menu opened then does not turn.
  await moving.addInitScript(() => {
    new MutationObserver((changes) => {
      for (const { addedNodes } of changes)
        for (const n of addedNodes)
          if (n instanceof HTMLStyleElement && n.dataset.mantineDisableTransition)
            document.documentElement.dataset.stopped = "true";
    }).observe(document, { childList: true, subtree: true });
  });
  await moving.goto("/");
  const orb = moving.locator('[data-guide="sphere"]');
  await expect(orb).toBeVisible();
  /**
   * The angle of each item, clockwise from 6 o'clock, while the menu opens or closes. The
   * transitions are paused and moved through every 10 ms instead of raced: a slow machine sees
   * the same frames as a fast one.
   */
  const film = () =>
    orb.evaluate(async (el: HTMLElement) => {
      const items = [...document.querySelectorAll(".orbit-item")];
      const angles = () =>
        items.map((i) => Number.parseFloat(getComputedStyle(i).getPropertyValue("--angle")));
      const frames: number[][] = [angles()];
      el.click();
      await new Promise((r) => requestAnimationFrame(r));
      angles();
      const animations = items.flatMap((i) => i.getAnimations());
      for (const a of animations) a.pause();
      const end = Math.max(0, ...animations.map((a) => Number(a.effect?.getComputedTiming().endTime ?? 0)));
      for (let t = 0; t <= end; t += 10) {
        for (const a of animations) a.currentTime = t;
        frames.push(angles());
      }
      for (const a of animations) a.finish();
      frames.push(angles());
      return frames;
    });
  const opening = await film();
  expect(opening.at(-1)!.map(Math.round)).toEqual(
    opening[0]!.map((_, i, all) => Math.round((i * 360) / all.length)),
  );
  // Half way, the items not yet at their place travel together with the hand.
  const middle = opening.find((f) => f[10]! > 60 && f[10]! < 280);
  expect(middle, "the items are seen on their way").toBeDefined();
  expect(middle!.filter((a) => Math.abs(a - middle![10]!) < 0.01).length).toBeGreaterThan(1);
  expect(opening.every((f, i) => i === 0 || f[10]! >= opening[i - 1]![10]!)).toBe(true);
  const closing = await film();
  expect(closing.at(-1)).toEqual(opening[0]!.map(() => 0));
  expect(closing.every((f, i) => i === 0 || f[10]! <= closing[i - 1]![10]!)).toBe(true);
  // The theme of the person was there already: opening the app does not apply it again.
  await expect(moving.getByRole("button", { name: /^Account menu for / })).toBeVisible();
  await expect(moving.locator("html")).not.toHaveAttribute("data-stopped");
  await moving.context().close();
});

test("the sphere turns under the hand, and a drag is not a click", async () => {
  const orb = page.locator('[data-guide="sphere"]');
  const box = (await orb.boundingBox())!;
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  const sphere = () => page.screenshot({ clip: { x: x - 90, y: y - 90, width: 180, height: 180 } });
  const before = await sphere();
  await page.mouse.move(x, y);
  await page.mouse.down();
  for (let i = 1; i <= 8; i++) await page.mouse.move(x + i * 12, y + i * 4);
  await page.mouse.up();
  await expect(orb).toHaveAttribute("aria-expanded", "false");
  await page.mouse.move(0, 0);
  await page.waitForTimeout(500);
  expect((await sphere()).equals(before)).toBe(false);
  // A plain click still opens the menu.
  await orb.click();
  await expect(orb).toHaveAttribute("aria-expanded", "true");
  await page.keyboard.press("Escape");
});

test("agent run: a message streams a reply from the offline test model", async () => {
  await page.getByRole("textbox", { name: "Message Bragnan" }).fill("Plan my week");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  const reply = page.getByTestId("agent-reply");
  await expect(reply).toContainText("Offline test model", { timeout: 30_000 });
  await expect(reply).toContainText("Plan my week");
  // The conversation layout keeps the reply on screen, above the composer.
  await expect(reply).toBeInViewport({ ratio: 1 });
  const composer = page.getByRole("textbox", { name: "Message Bragnan" });
  // Poll: the stage animates into its conversation layout while the reply streams in.
  await expect
    .poll(async () => {
      const r = await reply.boundingBox();
      const c = await composer.boundingBox();
      return r && c ? c.y - (r.y + r.height) : -1;
    })
    .toBeGreaterThan(40);
  // The run ended: the composer offers Send again instead of Stop.
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/run-reply.png" });
});

test("agent run: leaving the page in the middle of an answer changes nothing", async () => {
  // The offline model writes a word at a time: several seconds.
  await page.getByRole("textbox", { name: "Message Bragnan" }).fill("Tell me a long story [[words:800]]");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  const reply = page.getByTestId("agent-reply");
  const stop = page.getByRole("button", { name: "Stop", exact: true });
  await expect(reply).toContainText("word80 ", { timeout: 30_000 });
  await page.reload();
  // What was written before is there, and it goes on.
  await expect(reply).toContainText("word80 ");
  await expect(stop).toBeVisible();
  await expect(reply).not.toContainText("word800");
  // Somewhere else, then back at its address.
  const address = page.url();
  await page.goto("about:blank");
  await page.goto(address);
  await expect(reply).toContainText("word80 ");
  await expect(reply).toContainText("word800", { timeout: 30_000 });
  await expect(stop).toHaveCount(0);
  expect((await reply.innerText()).match(/word80\b/g)).toHaveLength(1);
});

test("agent run: Stop ends the answer being written, and keeps what was written", async () => {
  await page
    .getByRole("textbox", { name: "Message Bragnan" })
    .fill("Tell me another long story [[words:2000]]");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  const reply = page.getByTestId("agent-reply");
  // The answer before this one has the same words: it leaves first.
  await expect(reply).not.toContainText("word800", { timeout: 30_000 });
  await expect(reply).toContainText("word80 ", { timeout: 30_000 });
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  // Neither Stop nor "Stopping…" stays.
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 8_000 });
  await expect(page.getByRole("button", { name: /^Stop/ })).toHaveCount(0);
  await expect(reply).toContainText("word80 ");
  await expect(reply).not.toContainText("word2000");
  // The same request launched again is not one that stops: it can be stopped once more.
  await page.getByRole("button", { name: "Launch again" }).first().click();
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 8_000 });
  await expect(page.getByRole("button", { name: /^Stop/ })).toHaveCount(0);
});

/** An event of a request, as its stream tells it. */
const event = (name: string, payload: object) => `event: ${name}\ndata: ${JSON.stringify({ payload })}\n\n`;

/** The request on screen, as its stream would tell it while these tools are under way. */
async function underWay(id: string, tools: string[]) {
  await page.route(`**/api/v1/runs/${id}/events/stream**`, (route) =>
    route.fulfill({
      contentType: "text/event-stream",
      // No second try: it would tell the same again.
      body: [
        "retry: 600000\n\n",
        event("run.status", { status: "running" }),
        ...tools.map((tool, i) =>
          event("step.created", {
            step_id: `00000000-0000-7000-8000-00000000000${i}`,
            kind: "tool",
            tool,
            title: tool,
            status: "running",
          }),
        ),
      ].join(""),
    }),
  );
}

test("home: the sphere projects what it is doing, which opens the real place, and one switch turns it off", async () => {
  await send("Which trains leave at night?");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  const id = new URL(page.url()).pathname.split("/").pop()!;
  const hologram = page.getByTestId("hologram");
  // Over, there is nothing to project.
  await page.reload();
  await expect(page.getByTestId("agent-reply")).toBeVisible();
  await expect(hologram).toHaveCount(0);

  await underWay(id, ["web_search", "recall"]);
  await page.reload();
  // The newest in front, named for who cannot see it, and nothing over the sphere.
  await expect(hologram).toHaveAttribute("data-scene", "memory");
  await expect(hologram).toHaveAccessibleName(/^What Bragnan is doing: .+\. Open Memory$/);
  const sphere = page.getByRole("button", { name: "Open menu" });
  await expect
    .poll(async () => {
      const [light, ball] = [await hologram.boundingBox(), await sphere.boundingBox()];
      return light && ball ? ball.y - (light.y + light.height) : -1;
    })
    .toBeGreaterThan(0);
  await page.screenshot({ path: "e2e/.results/hologram.png" });
  await hologram.click();
  await expect(page).toHaveURL(/\/memory$/);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  await page.goto("/account/home");
  const wanted = page.getByRole("switch", { name: "Hologram above the sphere" });
  // The switch moves at once; the page that comes next asks the server.
  const kept = () =>
    page.waitForResponse((r) => r.url().endsWith("/api/v1/me") && r.request().method() === "PATCH" && r.ok());
  const off = kept();
  await wanted.click();
  await expect(wanted).not.toBeChecked();
  await off;
  await page.goto(`/requests/${id}`);
  await expect(page.getByTestId("run-now")).toBeVisible();
  await expect(hologram).toHaveCount(0);
  await page.goto("/account/home");
  const on = kept();
  await wanted.click();
  await expect(wanted).toBeChecked();
  await on;
  await page.unrouteAll({ behavior: "ignoreErrors" });
  await page.goto("/");
});

/** The arrangements of the home screen there are. */
const LAYOUTS = layouts.layouts.length;

/** A topic of `count` questions whose last one is the request `id`: the server gives 200 of them at a time. */
async function longTopic(id: string, count: number) {
  const run = (n: number) => `10000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
  const all = Array.from({ length: count }, (_, i) => ({
    run_id: i === count - 1 ? id : run(i + 1),
    conversation_id: run(0),
    question: `Question number ${i + 1}`,
    status: "succeeded",
    created_at: new Date(Date.UTC(2026, 0, 1, 0, i)).toISOString(),
  }));
  await page.route("**/api/v1/runs/*/topic**", (route) => {
    const before = new URL(route.request().url()).searchParams.get("before");
    const end = before ? all.findIndex((r) => r.run_id === before) : all.length;
    const requests = all.slice(Math.max(0, end - 200), end);
    return route.fulfill({
      json: { context_id: run(0), title: "A long topic", requests, more: end > 200 },
    });
  });
  await page.route("**/api/v1/runs/10000000-*/events/stream**", (route) => {
    const n = Number(/8000-0*(\d+)\//.exec(route.request().url())![1]);
    // Of different heights, which nobody knows before they are read.
    const content = Array.from({ length: 1 + (n % 7) }, (_, i) => `Answer ${n}, paragraph ${i + 1}.`).join(
      "\n\n",
    );
    return route.fulfill({
      contentType: "text/event-stream",
      body:
        event("message.created", { role: "assistant", content }) +
        event("run.status", { status: "succeeded" }),
    });
  });
  await page.route(/\/api\/v1\/runs\/10000000-[^/]+$/, (route) =>
    route.fulfill({
      json: { id: route.request().url().split("/").pop(), files: [], conversation_id: run(0) },
    }),
  );
}

test("home as a thread: the whole topic, read as one scrolls, and nothing moves", async () => {
  // Around a minute on a computer of the CI, and the usual limit is a minute and a half.
  test.setTimeout(180_000);
  const arrange = async (name: string) => {
    await page.goto("/account/home");
    const kept = page.waitForResponse(
      (r) => r.url().endsWith("/api/v1/me") && r.request().method() === "PATCH" && r.ok(),
    );
    await page.getByTestId("home-layout").getByRole("button", { name: "Change" }).click();
    await expect(page).toHaveURL(/\/account\/home\/layouts$/);
    await page.getByRole("button", { name: `Choose: ${name}`, exact: true }).click();
    await kept;
    await expect(page.locator(".layout-card[data-current]")).toContainText(name);
  };
  // Found by its words or by what it does; the one on screen is marked.
  await page.goto("/account/home/layouts");
  const choice = page.getByTestId("layouts-window");
  const cards = choice.locator("[data-screen] .layout-card");
  await expect(cards).toHaveCount(LAYOUTS);
  await expect(choice.locator(".layout-card[data-current]")).toHaveAttribute(
    "data-testid",
    "layout-presence",
  );
  await choice.getByText("The whole topic", { exact: true }).click();
  await expect(choice.getByTestId("layout-presence")).toHaveCount(0);
  await choice.getByRole("searchbox").fill("nothing like this");
  await expect(cards).toHaveCount(0);
  // In one's own words, Bragnan says which one suits and why; the person still chooses.
  const suggestions = "**/api/v1/runs/*/events/stream**";
  await page.route(suggestions, (route) =>
    route.fulfill({
      contentType: "text/event-stream",
      body:
        event("message.created", { role: "assistant", content: "- classic: It reads like a messenger." }) +
        event("run.status", { status: "succeeded" }),
    }),
  );
  await choice.getByRole("button", { name: "Ask Bragnan" }).click();
  await expect(cards).toHaveCount(1);
  await expect(choice.getByTestId("layout-classic")).toContainText("It reads like a messenger.");
  await page.unroute(suggestions);
  await choice.getByRole("button", { name: "Show them all" }).click();
  await choice.getByRole("searchbox").fill("");
  await choice.getByText("The whole topic", { exact: true }).click();
  await expect(cards).toHaveCount(LAYOUTS);
  // Escape closes this window, not the panel under it.
  await page.keyboard.press("Escape");
  await expect(choice).toHaveCount(0);
  await expect(page).toHaveURL(/\/account\/home$/);
  await expect(page.getByTestId("home-layout")).toBeVisible();

  await arrange("Presence, as a thread");
  await page.goto("/");
  await send("Which boats leave in the morning?");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  // What the page keeps of the topic of this request is from before the next one, whatever the machine is busy with.
  const alone = `/api/v1/runs/${new URL(page.url()).pathname.split("/").pop()}/topic`;
  const topicAlone = await (await page.request.get(alone)).json();
  expect(topicAlone.requests).toHaveLength(1);
  await page.route(`**${alone}`, (route) => route.fulfill({ json: topicAlone }));
  await send("Which boats leave in the evening?");
  // The question before it stays, with its answer.
  const thread = page.getByTestId("thread");
  const replies = thread.getByTestId("agent-reply");
  await expect(thread.getByText("Which boats leave in the morning?", { exact: true })).toBeVisible();
  await expect(replies).toHaveCount(2, { timeout: 30_000 });
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  await expect(page.getByTestId("topic-nav")).toHaveCount(0);

  // An earlier answer takes the whole window from its own card, and is still in its place after.
  const morning = thread.locator("li").first();
  const at = (await morning.boundingBox())!.y;
  // It is slow to be read again.
  await page.unroute(`**${alone}`);
  await page.route(`**${alone}`, async (route) => {
    await new Promise((wait) => setTimeout(wait, 700));
    await route.continue();
  });
  // Counted at each picture of the page: what leaves and comes back is not found by looking after.
  await page.evaluate(() => {
    const seen = { fewest: Infinity };
    const look = () => {
      const now = document.querySelectorAll('[data-testid="thread"] li').length;
      seen.fewest = Math.min(seen.fewest, now);
      requestAnimationFrame(look);
    };
    look();
    Object.assign(window, { threadSeen: seen });
  });
  const again = page.waitForResponse(`**${alone}`);
  await morning.getByRole("button", { name: "Full screen" }).click();
  await expect(page.getByTestId("answer-full")).toContainText("Which boats leave in the morning?");
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("answer-full")).toHaveCount(0);
  await expect(morning).toHaveAttribute("data-current", "true");
  await expect(replies).toHaveCount(2);
  // Where the page draws it: between a change and the picture that follows, it is not back in its place yet.
  await page.evaluate(
    () => new Promise((drawn) => requestAnimationFrame(() => requestAnimationFrame(drawn))),
  );
  expect(Math.abs((await morning.boundingBox())!.y - at)).toBeLessThanOrEqual(2);
  await again;
  await page.waitForTimeout(300);
  expect(Math.abs((await morning.boundingBox())!.y - at)).toBeLessThanOrEqual(2);
  expect(
    await page.evaluate(() => (window as unknown as { threadSeen: { fewest: number } }).threadSeen.fewest),
  ).toBe(2);
  await page.unroute(`**${alone}`);

  // One being written keeps its last words in sight, down to its end.
  await send("Tell me a long story about boats [[words:800]]");
  await expect(replies.last()).toContainText("word80 ", { timeout: 30_000 });
  const left = () => thread.evaluate((el) => el.scrollHeight - el.clientHeight - el.scrollTop);
  await expect.poll(left).toBeLessThanOrEqual(24);
  await expect(replies.last()).toContainText("word800", { timeout: 30_000 });
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  await expect.poll(left).toBeLessThanOrEqual(24);

  // One that fails and is tried again is the same one: asked once, in its place, then with its answer.
  const count = await thread.locator("li").count();
  const comes = Math.ceil(Date.now() / 1000) + 8;
  await send(`Are there boats on Sunday? [[nothing:${comes}]] [[say]] Two, at ten.`);
  const tryAgain = page.getByRole("button", { name: "Try again", exact: true });
  await expect(tryAgain).toBeVisible({ timeout: 30_000 });
  const { pathname } = new URL(page.url());
  await expect.poll(() => Date.now() / 1000, { timeout: 15_000 }).toBeGreaterThan(comes + 1);
  await tryAgain.click();
  await expect(replies.last()).toHaveText("Two, at ten.", { timeout: 30_000 });
  await expect(tryAgain).toHaveCount(0);
  const once = async () => {
    expect(new URL(page.url()).pathname).toBe(pathname);
    await expect(thread.locator("li")).toHaveCount(count + 1);
    await expect(thread.getByText("Are there boats on Sunday?")).toHaveCount(1);
  };
  await once();
  // Read again from its start, it does not stop where it had failed.
  await page.reload();
  await expect(replies.last()).toHaveText("Two, at ten.", { timeout: 30_000 });
  await once();

  // Those near the screen are read when the page is loaded again: the last answer is a short one.
  await send("Which boats leave at night?");
  await expect(replies.last()).toContainText("at night", { timeout: 30_000 });
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  const id = new URL(page.url()).pathname.split("/").pop()!;
  await longTopic(id, 300);
  await page.reload();
  await expect(thread.getByText("Question number 299", { exact: true })).toBeAttached();
  await expect(thread.getByText("Answer 299, paragraph 1.")).toBeAttached();
  // Those far from the screen are not read.
  await expect(thread.locator("li")).toHaveCount(200);
  expect(await replies.count()).toBeLessThan(20);

  // Up by one screen after the other: what was on screen only moves by what was scrolled.
  const box = (await thread.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  const onScreen = () =>
    thread.evaluate((el) => {
      const top = el.getBoundingClientRect().top;
      const li = [...el.querySelectorAll("li")].find((l) => l.getBoundingClientRect().top >= top)!;
      return { run: li.dataset.run!, top: Math.round(li.getBoundingClientRect().top - top) };
    });
  const topOf = (run: string) =>
    thread.evaluate((el, run) => {
      const li = el.querySelector(`[data-run="${run}"]`)!;
      return Math.round(li.getBoundingClientRect().top - el.getBoundingClientRect().top);
    }, run);
  for (let i = 0; i < 6; i++) {
    const before = await onScreen();
    await page.mouse.wheel(0, -200);
    const moved = async () => Math.abs((await topOf(before.run)) - before.top - 200);
    await expect.poll(moved).toBeLessThanOrEqual(2);
    // Still there once those above it were read.
    await page.waitForTimeout(300);
    expect(await moved()).toBeLessThanOrEqual(2);
  }
  expect(await replies.count()).toBeLessThan(20);

  // Loaded again, it is where it was.
  const place = await onScreen();
  await page.waitForTimeout(400);
  await page.reload();
  await expect(replies.first()).toBeAttached();
  await expect.poll(async () => Math.abs((await topOf(place.run)) - place.top)).toBeLessThanOrEqual(2);
  await page.screenshot({ path: "e2e/.results/thread.png" });

  // At its start, the older ones come before what is on screen.
  await thread.evaluate((el) => (el.scrollTop = 0));
  await expect(thread.locator("li")).toHaveCount(300);
  await expect(thread.getByText("Question number 101", { exact: true })).toBeInViewport();
  await thread.evaluate((el) => (el.scrollTop = 0));
  await expect(thread.getByText("A long topic", { exact: true })).toBeInViewport();
  await expect(thread.getByText("Answer 1, paragraph 1.")).toBeInViewport();

  // Back to the end at once; an earlier answer takes the whole window from its own card.
  await page.getByRole("button", { name: "Go to the end" }).click();
  await expect.poll(left).toBeLessThanOrEqual(24);
  await expect(replies.last()).toContainText("at night");
  await page.unrouteAll({ behavior: "ignoreErrors" });
  // Side by side, each part has its place as soon as the page is loaded: the requests in a column of the whole
  // height, the conversation beside it, and the whole answer beside the conversation.
  await arrange("Workbench");
  await page.goto(`/requests/${id}`);
  const rail = page.getByTestId("request-rail");
  const answer = page.getByTestId("home-answer");
  await expect(answer.getByTestId("agent-reply")).toContainText("at night");
  const [column, middle, right] = await Promise.all(
    [rail, thread, answer].map(async (part) => (await part.boundingBox())!),
  );
  expect(column!.height).toBe(page.viewportSize()!.height);
  expect(middle!.x).toBeGreaterThanOrEqual(column!.x + column!.width);
  expect(right!.x).toBeGreaterThanOrEqual(middle!.x + middle!.width);
  // An earlier answer, from its first lines in the conversation: its own, whichever of them is read first.
  await thread.locator("li").first().getByTestId("thread-brief").click();
  await expect(answer.getByTestId("agent-reply")).toContainText("morning");

  // A phone has its own: one answer per screen, and a finger goes from one to the other.
  await page.goto("/account/home/layouts");
  await page.getByTestId("layouts-window").getByText("Phone", { exact: true }).click();
  await expect(page).toHaveURL(/\/account\/home\/layouts-phone$/);
  await expect(page.locator(".layout-card[data-current]")).toContainText("Messages");
  await page.getByRole("button", { name: "Choose: One answer per screen", exact: true }).click();
  await expect(page.getByRole("button", { name: "Same as on a wide screen" })).toBeVisible();
  const wide = page.viewportSize()!;
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`/requests/${id}`);
  await expect(page.getByTestId("agent-reply")).toContainText("at night");
  const slide = (from: number, to: number) =>
    page.locator("main").evaluate(
      (main, [from, to]) => {
        const at = (x: number) => new Touch({ identifier: 1, target: main, clientX: x, clientY: 400 });
        const tell = (type: string, touches: Touch[], changedTouches: Touch[]) =>
          main.dispatchEvent(new TouchEvent(type, { bubbles: true, touches, changedTouches }));
        tell("touchstart", [at(from!)], [at(from!)]);
        tell("touchend", [], [at(to!)]);
      },
      [from, to],
    );
  await slide(80, 300);
  // The long story has a topic of its own.
  await expect(page.getByTestId("agent-reply")).toContainText("in the evening");
  await slide(300, 80);
  await expect(page.getByTestId("agent-reply")).toContainText("at night");
  await page.setViewportSize(wide);
  await page.goto("/account/home/layouts-phone");
  await page.getByRole("button", { name: "Same as on a wide screen" }).click();
  await expect(page.locator(".layout-card[data-current]")).toContainText("Messages");

  // Back to what the instance starts with.
  await page.goto("/account/home/layouts");
  await page.getByRole("button", { name: "Do as the instance does" }).click();
  await expect(page.getByTestId("layout-presence")).toHaveAttribute("data-current", "");
  await expect(page.getByRole("button", { name: "Do as the instance does" })).toHaveCount(0);
  await page.goto("/");
});

test("helpers: around the sphere, in a window as a network or a table, and one stopped alone", async () => {
  await send("Compare three hotels");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  const id = new URL(page.url()).pathname.split("/").pop()!;
  await underWay(id, ["delegate"]);
  const goals = ["Prices", "Reviews", "The way there"];
  const helpers = goals.map((goal, i) => ({
    id: `00000000-0000-7000-8000-0000000001${i}0`,
    number: i + 1,
    goal,
    status: i === 2 ? "succeeded" : "running",
    cancel_requested: false,
    actions: 4 + i,
    tokens: 5200,
    cost_micros: 0,
    context_tokens: 9000,
    elapsed_ms: 42_000,
    created_at: new Date().toISOString(),
    tool: "web_read",
    doing: "Read a page",
  }));
  const totals = { all: 3, working: 2, waiting: 0, done: 1, failed: 0, tokens: 15_600, cost_micros: 0 };
  await page.route(`**/api/v1/runs/${id}/helpers**`, (route) =>
    route.fulfill({ json: { totals, found: 3, helpers } }),
  );
  const stopped: string[] = [];
  await page.route(`**/api/v1/runs/${helpers[0]!.id}/cancel`, (route) => {
    stopped.push(route.request().method());
    helpers[0]!.cancel_requested = true;
    return route.fulfill({ status: 204 });
  });
  await page.reload();
  const corona = page.getByTestId("helper-corona");
  await expect(corona.getByRole("button", { name: /^Helper 1 · Prices/ })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/helpers.png" });

  await page.goto(`/requests/${id}/helpers`);
  const window = page.getByTestId("helpers-window");
  await expect(window.getByTestId("helpers-totals")).toBeVisible();
  await window.getByText("Table", { exact: true }).click();
  const table = window.getByTestId("helpers-table");
  await expect(table).toContainText("Reviews");
  await table.getByRole("button", { name: "Stop: Helper 1 · Prices" }).click();
  await confirmWith("Stop this helper");
  await expect.poll(() => stopped).toEqual(["POST"]);
  await expect(table.getByRole("button", { name: "Stop: Helper 1 · Prices" })).toBeDisabled();
  await page.screenshot({ path: "e2e/.results/helpers-table.png" });
  await page.unrouteAll({ behavior: "ignoreErrors" });
  await page.goto("/");
});

test("server activity: what the machine uses, what it works on, and nothing of what is in it", async () => {
  // A question that waits for its answer is closed one day: that work is planned.
  const task = await newTask("Appointment");
  await page.goto("/");
  await send(`A very private question about my health [[tool:delete_task {"id":"${task}"}]]`);
  const card = page.getByTestId("approval-card");
  await expect(card).toBeVisible({ timeout: 30_000 });
  const asked = page.url();
  await page.goto("/admin/work");
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("heading", { name: "Work in progress" })).toBeVisible();
  const planned = dialog.getByTestId("server-work-table").getByRole("row", { name: /Closing a question/ });
  await expect(planned).toContainText("Ada Lovelace");
  await expect(dialog).not.toContainText("very private question");
  await page.screenshot({ path: "e2e/.results/server-work.png" });
  await page.goto(asked);
  await card.getByRole("button", { name: "Refuse", exact: true }).click();
  await expect(card).toHaveCount(0);
  await page.goto("/");
});

test("server activity: what drags on is told wherever one is, and its notice opens the screen", async () => {
  const late = {
    source: "request",
    id: "00000000-0000-7000-8000-000000000001",
    kind: "agent.research",
    person_id: null,
    person: "Sam Demo",
    state: "running",
    stopping: false,
    since: new Date(Date.now() - 3 * 3600_000).toISOString(),
    expected_secs: 3600,
    late: true,
    attempts: 1,
    max_attempts: 3,
    can_stop: true,
  };
  await page.route("**/api/v1/admin/work", (r) =>
    r.fulfill({ json: { total: 1, running: 1, late: 1, work: [late] } }),
  );
  await page.goto("/");
  const notice = page.getByRole("alert").filter({ hasText: "Sam Demo" });
  await expect(notice.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Message Bragnan" })).toBeVisible();
  await notice.getByRole("button", { name: "See", exact: true }).click();
  await expect(page.getByRole("dialog").getByRole("heading", { name: "Work in progress" })).toBeVisible();
  await expect(notice).toHaveCount(0);
  await page.unroute("**/api/v1/admin/work");
  await page.goto("/");
});

test("answers: quantities of cards change the total and the page, and nothing moves", async () => {
  const cards = {
    title: "Shopping",
    layout: "list",
    items: [
      {
        title: "Milk",
        image: "https://shop.example/milk.jpg",
        quantity: { name: "milk", value: 9, max: 12 },
      },
      { title: "Flour", quantity: { name: "flour", value: 1, step: 0.5, max: 9, unit: "kg" } },
    ],
    total: { value: "= milk * 1.2 + flour * 2", unit: "EUR" },
  };
  const sheet = {
    title: "The list",
    text: "| What | Price |\n| --- | ---: |\n| Milk | {= milk * 1.2 | EUR} |",
  };
  const block = (name: string, data: object) => "```view:" + name + "\n" + JSON.stringify(data) + "\n```";
  await page.goto("/");
  await page
    .getByRole("textbox", { name: "Message Bragnan" })
    .fill(`[[say]] Here it is:\n\n${block("cards", cards)}\n\n${block("document", sheet)}\n`);
  await page.getByRole("button", { name: "Send", exact: true }).click();
  const reply = page.getByTestId("agent-reply").last();
  await expect(reply.getByRole("group", { name: "How many: Milk" })).toBeVisible();
  await expect(reply.getByText("€12.80")).toBeVisible();
  await expect(reply.locator(".view-page")).toContainText("€10.80");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible();
  // An address nobody gave the assistant is never fetched: a letter keeps the place of the picture.
  // It is asked for once in view only.
  const picture = reply.locator(".view-card-picture").first();
  // Pointed at, as by a person: until then the answer that just ended is brought back to its last words.
  await reply.hover();
  await picture.scrollIntoViewIfNeeded();
  await expect(picture).toHaveText("M");
  // From the corner of the answer: a click may scroll. The total stays in view then, on purpose: it is
  // measured at its own place.
  const places = () =>
    reply.evaluate((el) => {
      const foot = el.querySelector<HTMLElement>(".view-cards-foot")!;
      foot.style.position = "static";
      const from = el.getBoundingClientRect();
      const all = [...el.querySelectorAll("button, .view-cards > li, .view-page, th")].flatMap((e) => {
        const { x, y, width, height } = e.getBoundingClientRect();
        return [x - from.x, y - from.y, width, height];
      });
      foot.style.position = "";
      return all;
    });
  const before = await places();
  await reply.getByRole("button", { name: "One more: Milk" }).click();
  await reply.getByRole("button", { name: "One more: Flour" }).click();
  await expect(reply.getByText("€15", { exact: true })).toBeVisible();
  await expect(reply.locator(".view-page")).toContainText("€12");
  const after = await places();
  expect(after).toHaveLength(before.length);
  // Scrolling leaves parts of a pixel.
  expect(Math.max(...after.map((n, i) => Math.abs(n - before[i]!)))).toBeLessThanOrEqual(1);
  await reply.getByRole("button", { name: "Send my choice" }).click();
  await expect(page.getByTestId("agent-reply").last()).toContainText("10 × Milk");
});

test("answers: one is shared by a link that anyone opens, until it is stopped", async ({ browser }) => {
  const chart = {
    title: "Boats per day",
    type: "bar",
    labels: ["Monday", "Tuesday"],
    series: [{ name: "Boats", values: [4, 7] }],
  };
  const choice = { question: "Which one?", options: [{ label: "The early one" }, { label: "The late one" }] };
  const block = (name: string, data: object) => "```view:" + name + "\n" + JSON.stringify(data) + "\n```";
  await page.goto("/");
  await send(
    `[[say]] Two boats, see [the list](/files).\n\n${block("chart", chart)}\n\n${block("choices", choice)}\n`,
  );
  const reply = page.getByTestId("agent-reply").last();
  await expect(reply).toContainText("The late one", { timeout: 30_000 });
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  await page.getByRole("button", { name: "Other ways to copy" }).last().click();
  await page.getByRole("menuitem", { name: "Share by link…" }).click();
  const share = page.getByRole("dialog", { name: "Share by link" });
  await expect(share).toContainText("a copy made now");
  await page.screenshot({ path: "e2e/.results/share-answer.png" });
  const serious = async (of: Page) => {
    const found = await new AxeBuilder({ page: of }).analyze();
    return found.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  };
  await still();
  expect(await serious(page)).toEqual([]);
  await share.getByRole("button", { name: "Create a link" }).click();
  const url = await share.getByLabel("Share link", { exact: true }).innerText();
  expect(new URL(url).pathname).toBe("/shared");
  await share.getByRole("button", { name: "Done" }).click();

  // Someone without an account reads it: the chart is there, and nothing leads to the account.
  const other = await browser.newContext();
  const visitor = await other.newPage();
  const asked: string[] = [];
  visitor.on("request", (r) => asked.push(new URL(r.url()).pathname));
  await visitor.goto(url);
  await expect(visitor.getByText("Boats per day")).toBeVisible();
  await expect(visitor.getByText("Two boats, see the list.", { exact: true })).toBeVisible();
  await expect(visitor.locator('a[href="/files"]')).toHaveCount(0);
  await expect(visitor.getByRole("button", { name: "The late one" })).toBeDisabled();
  expect(asked.filter((path) => path.startsWith("/api/"))).toEqual(["/api/v1/shared/answer"]);
  expect(await serious(visitor)).toEqual([]);
  await visitor.screenshot({ path: "e2e/.results/shared-answer.png" });

  // Stopped, it shows nothing any more.
  await page.goto("/account/sessions");
  const links = page.getByRole("list", { name: "Links to my answers" });
  await expect(links).toContainText("opened 1 time");
  await links.getByRole("button", { name: /^Revoke this link/ }).click();
  await confirmWith("Stop the link", "Stop this link?");
  await expect(links).toHaveCount(0);
  await visitor.reload();
  await expect(visitor.getByText("This link no longer works", { exact: false })).toBeVisible();
  await other.close();
  // The stories after this one find the home screen.
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("models: add a provider, test it and pick its model", async () => {
  await openAccount("My Bragnan");
  await openSection(page, "Models");
  await expect(page.getByText(/No model provider yet/)).toBeVisible();
  await page.getByRole("button", { name: "Add a provider" }).click();
  const adding = page.getByRole("dialog", { name: "Add a provider" });
  await adding.getByRole("combobox", { name: "Provider" }).click();
  await page.getByRole("option", { name: "Offline test model" }).click();
  await adding.getByRole("button", { name: "Test and save" }).click();
  await expect(adding).toHaveCount(0);
  const card = page.getByRole("listitem", { name: "Offline test model" });
  await expect(card).toBeVisible();
  await expect(card.getByText("Default")).toBeVisible();
  // The offline model declares every capability.
  await expect(card.getByRole("list", { name: "Capabilities" }).getByRole("listitem")).toHaveCount(9);
  // Adding tests the connection and selects the first model it reports.
  await expect(card).toContainText("bragnan-offline-echo");
  await page.screenshot({ path: "e2e/.results/settings-models.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("features: one list, and other programs talk to Bragnan once it is turned on", async () => {
  const models = async () => (await page.request.get("/api/v1/openai/models")).status();
  expect(await models()).toBe(404);
  await page.goto("/admin/features");
  const panel = page.getByRole("dialog", { name: "Administration" });
  const feature = (name: string) => panel.getByRole("listitem", { name });
  // What needs more than a switch says where it is.
  const search = feature("Search on the web");
  await expect(search.getByRole("switch")).toBeDisabled();
  await expect(search).toContainText("It is set up on its own screen.");
  const all = await panel.getByRole("listitem").count();
  await panel.getByRole("searchbox", { name: "Search a feature" }).fill("like to a model");
  await expect.poll(() => panel.getByRole("listitem").count()).toBeLessThan(all);
  const address = feature("Other programs talk to Bragnan like to a model");
  await expect(address).toBeVisible();
  await expect(address.getByText("Sensitive")).toBeVisible();
  await address.getByRole("switch").click();
  await expect(address.getByRole("switch")).toBeChecked();
  await expect(address).toContainText("/api/v1/openai");
  expect(await models()).toBe(200);
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await address.getByRole("switch").click();
  await expect(address.getByRole("switch")).not.toBeChecked();
  expect(await models()).toBe(404);
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
});

test("tools: a sensitive action waits for approval, then runs; rules live in Permissions", async () => {
  const draft = await newTask("Old draft");
  await page
    .getByRole("textbox", { name: "Message Bragnan" })
    .fill(`Delete the old draft [[tool:delete_task {"id":"${draft}"}]]`);
  await page.getByRole("button", { name: "Send", exact: true }).click();
  const card = page.getByTestId("approval-card");
  await expect(card).toBeVisible({ timeout: 30_000 });
  await expect(card).toContainText("Allow: Delete a task?");
  // What it is about in plain words, not its raw id.
  await expect(card).toContainText("Old draft");
  await expect(card).not.toContainText(draft);
  await expect(page.getByText("Waiting for your confirmation")).toBeVisible();
  // The bell counts what waits for an answer, and opens the inbox, where it can be answered too.
  const badge = page.getByRole("button", { name: /^Notifications/ });
  await expect(badge).toBeVisible();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/approval.png" });
  await badge.click();
  const waiting = page.getByRole("list", { name: "Waiting for your answer" });
  await expect(waiting).toContainText("Allow: Delete a task?");
  await page.keyboard.press("Escape");
  await expect(waiting).toHaveCount(0);
  // The arrow says how long the answer counts, and for what.
  await card.getByRole("button", { name: "For longer" }).click();
  const longer = page.getByTestId("approval-longer");
  await expect(longer.getByRole("group").first()).toContainText("Delete a task");
  await expect(longer.getByRole("menuitem")).toHaveText([
    /^This time/,
    /^Until this request ends/,
    /^For an hour/,
    /^Always.*Permissions/,
    // Everything, whatever the action: never for good.
    /^Until this request ends/,
    /^For an hour/,
    /^In this whole conversation/,
  ]);
  await longer.getByRole("menuitem", { name: /^Always/ }).click();
  await expect(card).toHaveCount(0);
  await did("Deleted the task “Old draft”.");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  await page.screenshot({ path: "e2e/.results/approval-done.png" });

  await openAccount("My Bragnan");
  await openSection(page, "Permissions");
  const toolRow = page.getByTestId("tool-delete_task");
  await expect(toolRow).toBeHidden();
  await page.getByLabel("Find an action").fill("delete task");
  await expect(toolRow).toContainText("Now: runs on its own");
  await expect(toolRow).toContainText("Allowed from one of your answers.");
  await page.screenshot({ path: "e2e/.results/permissions.png" });
  // Back to the default: sensitive actions ask first.
  await toolRow.getByText("Default", { exact: true }).click();
  await expect(toolRow).toContainText("Now: asks you first");
  // The kill switch.
  const kill = page.getByRole("switch", { name: "Stop Bragnan" });
  // Controlled by the server state: click, then wait for the answer.
  await kill.click();
  await expect(kill).toBeChecked();
  await expect(page.getByText("Stopped", { exact: true })).toBeVisible();
  await kill.click();
  await expect(kill).not.toBeChecked();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("second opinion: an allowed action that does not fit what was asked is put to the person, with why", async () => {
  await page.goto("/account/permissions");
  const card = page.getByRole("region", { name: "A second opinion" });
  await card.getByRole("combobox", { name: "Look twice at an action" }).click();
  await page.getByRole("option", { name: /^Every weighty action/ }).click();
  await expect(card).toContainText("Also for the actions you allowed for good.");
  await page.getByLabel("Find an action").fill("delete task");
  const row = page.getByTestId("tool-delete_task");
  await row.getByText("Allow", { exact: true }).click();
  await expect(row).toContainText("Now: runs on its own");
  await card.scrollIntoViewIfNeeded();
  const found = await (await still()).include('[role="dialog"]').analyze();
  expect(
    found.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => v.id),
  ).toEqual([]);
  await page.screenshot({ path: "e2e/.results/second-opinion.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();

  // It fits what was asked: nobody is asked.
  const old = await newTask("Old plan");
  await send(`Delete the old plan [[tool:delete_task {"id":"${old}"}]]`);
  await did("Deleted the task “Old plan”.");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  // It does not: the person is, although the action is allowed, and it is not done.
  const kept = await newTask("Tax return");
  await send(`What is left to do? [[doubt]] [[tool:delete_task {"id":"${kept}"}]]`);
  const asked = page.getByTestId("approval-card");
  await expect(asked).toBeVisible({ timeout: 30_000 });
  await expect(asked.getByTestId("approval-why")).toContainText("Nobody asked for this.");
  await asked.getByRole("button", { name: "For longer" }).click();
  await expect(page.getByTestId("approval-longer")).toContainText("No second look before this");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menuitem", { name: /^Always/ })).toBeHidden();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/second-opinion-asks.png" });
  await asked.getByRole("button", { name: "Refuse", exact: true }).click();
  await expect(asked).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  const headers = { "x-csrf-token": await csrfToken() };
  expect((await page.request.get(`/api/v1/tasks/${kept}`)).status()).toBe(200);
  expect((await page.request.delete(`/api/v1/tasks/${kept}`, { headers })).ok()).toBe(true);

  // As before for the next stories.
  await page.goto("/account/permissions");
  await card.getByRole("combobox", { name: "Look twice at an action" }).click();
  await page.getByRole("option", { name: /^Where Bragnan acts freely/ }).click();
  await page.getByLabel("Find an action").fill("delete task");
  await row.getByText("Default", { exact: true }).click();
  await expect(row).toContainText("Now: asks you first");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();
});

test("personal data hidden: chosen with a word of one's own, and whole again in the answer", async () => {
  await page.goto("/account/models");
  const card = page.getByRole("region", { name: "Your personal data" });
  const hide = card.getByRole("switch", { name: "Hide my personal data from every service" });
  await hide.click();
  await expect(hide).toBeChecked();
  const words = card.getByRole("combobox", { name: "Also hide these words" });
  await words.fill("Harbour Street");
  await words.press("Enter");
  await expect(card).toContainText("Harbour Street");
  await card.scrollIntoViewIfNeeded();
  const found = await (await still()).include('[role="dialog"]').analyze();
  expect(
    found.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => v.id),
  ).toEqual([]);
  await page.screenshot({ path: "e2e/.results/hide-personal.png" });
  // In the field, the first Escape is for its list.
  await words.blur();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();

  // The offline model repeats what it was sent: the person reads their own words again, and no stand-in.
  await send("Write to nora@oldmill.example about Harbour Street");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  const answer = page.getByTestId("answer-card");
  await expect(answer).toContainText("nora@oldmill.example");
  await expect(answer).not.toContainText("masked.invalid");

  await page.goto("/account/models");
  await hide.click();
  await expect(hide).not.toBeChecked();
  await words.focus();
  await words.press("Backspace");
  await expect(card).not.toContainText("Harbour Street");
  await words.blur();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();
});

test("tools: similar actions ask on one card, answered one by one or at once, for longer if wanted", async () => {
  const titles = ["Draft A", "Draft B", "Draft C"];
  const drafts = [];
  for (const title of titles) drafts.push(await newTask(title));
  const deletions = drafts.map((id) => `[[tool:delete_task {"id":"${id}"}]]`).join(" ");
  await page
    .getByRole("textbox", { name: "Message Bragnan" })
    .fill(`Delete my drafts [[together]] ${deletions}`);
  await page.getByRole("button", { name: "Send", exact: true }).click();
  const card = page.getByTestId("approval-card");
  await expect(card).toContainText("Allow: Delete a task? (×3)", { timeout: 30_000 });
  await expect(card.getByRole("listitem")).toHaveCount(3);
  // One by one: the first is refused, two are left.
  await card.getByRole("button", { name: "Answer one by one" }).click();
  await expect(card).toContainText("Allow: Delete a task?");
  await expect(card).toContainText(titles[0]!);
  await expect(card.getByRole("listitem")).toHaveCount(0);
  await page.screenshot({ path: "e2e/.results/approvals-one-by-one.png" });
  await card.getByRole("button", { name: "Refuse" }).click();
  await expect(card).toContainText(titles[1]!);
  await card.getByRole("button", { name: "Answer all at once (2)" }).click();
  await expect(card.getByRole("listitem")).toHaveCount(2);
  await page.screenshot({ path: "e2e/.results/approvals-together.png" });
  await card.getByRole("button", { name: "For longer" }).click();
  await page
    .getByRole("menuitem", { name: /^For an hour/ })
    .first()
    .click();
  await expect(card).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  const gone = async (id: string) => (await page.request.get(`/api/v1/tasks/${id}`)).status();
  expect([await gone(drafts[0]!), await gone(drafts[1]!), await gone(drafts[2]!)]).toEqual([200, 404, 404]);
  // What was allowed for an hour is in Permissions, to take back.
  await openAccount("My Bragnan");
  await openSection(page, "Permissions");
  const grants = page.getByTestId("tool-grants");
  await expect(grants.getByRole("listitem")).toContainText(["Delete a task"]);
  await grants.getByRole("button", { name: "Take back: Delete a task" }).click();
  await confirmWith("Take back", "Take back “Delete a task”?");
  await expect(grants).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("models: take back a provider shared with everyone, then share it again", async () => {
  // My Bragnan shows it without its controls, and leads to where it is managed.
  await openAccount("My Bragnan");
  await openSection(page, "Models");
  const card = page.getByRole("listitem", { name: "Offline test model" });
  await expect(page.getByRole("region", { name: "Shared with everyone here" })).toContainText("Offline test");
  await expect(card.getByRole("switch")).toHaveCount(0);
  await page.getByRole("button", { name: "Manage in Administration" }).click();
  await expect(page.getByRole("tab", { name: "Shared models", selected: true })).toBeVisible();
  const share = card.getByRole("switch", { name: "Share with everyone" });
  const badge = card.getByText("Shared", { exact: true });
  // An administrator's local model is shared from the start. Taking it back says who uses it first.
  await expect(badge).toBeVisible();
  await expect(share).toBeChecked();
  await share.click();
  const taking = page.getByRole("dialog", { name: "Stop sharing Offline test model?" });
  await expect(taking).toContainText("Nobody else uses it.");
  const stop = taking.getByRole("button", { name: "Stop sharing" });
  await stop.click({ trial: true }); // the modal has finished opening
  await page.screenshot({ path: "e2e/.results/settings-models-sharing.png" });
  await stop.click();
  await expect(taking).toBeHidden();
  // Taken back, it leaves Administration for My Bragnan, where it can be shared again.
  await expect(card).toHaveCount(0);
  await expect(page.getByText("No shared model yet.")).toBeVisible();
  await page.keyboard.press("Escape");
  await openAccount("My Bragnan");
  await openSection(page, "Models");
  await expect(share).not.toBeChecked();
  await expect(badge).toBeHidden();
  await expect(card.getByText("Default")).toBeVisible();
  await share.click();
  const sharing = page.getByRole("dialog", { name: "Share Offline test model with everyone?" });
  await expect(sharing).toContainText("billed to its key");
  await sharing.getByRole("button", { name: "Share", exact: true }).click();
  await expect(sharing).toBeHidden();
  await expect(page.getByRole("region", { name: "Shared with everyone here" })).toBeVisible();
  await expect(card.getByRole("switch")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("budgets: model order, a price, a spending limit and the cost of a run", async () => {
  await openAccount("My Bragnan");
  await openSection(page, "Models");
  const profile = page.getByRole("region", { name: "Model profile" });
  await profile.getByRole("button", { name: "Add a model" }).click();
  await profile.getByRole("combobox", { name: "Provider 1" }).click();
  await page.getByRole("option", { name: "Offline test model" }).click();
  await pick(profile.getByRole("combobox", { name: "Model 1" }), "bragnan-offline-echo");
  // A "Saved" toast of an earlier story may still show: the order is saved once its answer is in.
  const routesSaved = page.waitForResponse(
    (r) => r.request().method() === "PUT" && /\/models\/profiles\/[^/]+\/routes$/.test(r.url()),
  );
  await profile.getByRole("button", { name: "Save order" }).click();
  await routesSaved;
  await expect(page.getByText("Saved").first()).toBeVisible();
  await expect(profile.getByRole("button", { name: "Add a fallback" })).toBeVisible();
  // A light model for simple questions, added while nothing is saving: still there after a save.
  await profile.getByRole("button", { name: "Add a light model" }).click();
  await profile.getByRole("combobox", { name: "Light model provider" }).click();
  await page.getByRole("option", { name: "Offline test model" }).click();
  await pick(profile.getByRole("combobox", { name: "Light model", exact: true }), "bragnan-offline-echo");
  await profile.getByRole("button", { name: "Save order" }).click();
  await expect(profile.getByRole("button", { name: "Remove the light model" })).toBeVisible();
  await expect(profile.getByRole("button", { name: "Save order" })).toBeDisabled();
  await profile.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/settings-profile.png" });

  await openSection(page, "Usage & budgets");
  // Runs so far had no price: their cost is unknown, never zero.
  await expect(page.getByTestId("usage-table")).toBeVisible();
  await expect(page.getByText(/no known price/)).toBeVisible();
  // The model is shared with everyone: its price is set in Administration.
  await expect(page.getByRole("button", { name: "New price" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await openAccount("Administration");
  await openSection(page, "Limits & prices");
  await page.getByRole("button", { name: "New price" }).click();
  const prices = page.getByRole("form", { name: "New price" });
  await prices.getByRole("combobox", { name: "Provider" }).click();
  await page.getByRole("option", { name: "Offline test model" }).click();
  await prices.getByRole("combobox", { name: "Model" }).click();
  await page.getByRole("option", { name: "bragnan-offline-echo", exact: true }).click();
  await prices.getByRole("textbox", { name: "Input (USD / M tokens)" }).fill("1");
  await prices.getByRole("textbox", { name: "Output (USD / M tokens)" }).fill("2");
  await prices.getByRole("button", { name: "Add price" }).click();
  await expect(page.getByTestId("price")).toContainText("bragnan-offline-echo");
  await page.screenshot({ path: "e2e/.results/administration-limits.png" });
  await page.keyboard.press("Escape");

  await openAccount("My Bragnan");
  await openSection(page, "Usage & budgets");
  // Seen here too, without the button that deletes it.
  await expect(page.getByTestId("price")).toContainText("bragnan-offline-echo");
  await expect(page.getByTestId("price").getByRole("button")).toHaveCount(0);
  await page.getByRole("button", { name: "New limit" }).click();
  const limit = page.getByRole("form", { name: "New limit" });
  await limit.getByRole("textbox", { name: "Amount (USD)" }).fill("5");
  await limit.getByRole("button", { name: "Add limit" }).click();
  const budget = page.getByTestId("budget");
  await expect(budget).toContainText("You · Monthly");
  await expect(budget).toContainText("of $5.00");
  await page.getByRole("region", { name: "Spending limits" }).scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/settings-budgets.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // A priced run shows its cost.
  await send("How much does this cost?");
  await inDetails(async (details) => {
    const facts = details.getByTestId("run-facts");
    await expect(facts).toContainText(/Cost\$0\.\d{4}/, { timeout: 30_000 });
    await expect(facts).toContainText(/\d+ tokens/);
    await expect(details.getByText("bragnan-offline-echo").first()).toBeVisible();
    // A simple question: the light model answered, and the details say so.
    await expect(details.getByTestId("run-routing")).toContainText("answered by the light model");
    await page.mouse.move(0, 0);
    await page.screenshot({ path: "e2e/.results/run-cost.png" });
  });
});

test("model choice: a model for the next message, for every message, and the administrator's setting", async () => {
  const composer = page.getByRole("textbox", { name: "Message Bragnan" });
  const more = page.getByRole("button", { name: "Model, deep research, budget…" });
  const chip = page.getByTestId("model-chip");
  const picker = page.getByRole("dialog", { name: "Choose a model" });
  // For the next message only: the chip says so, the answer names the chosen model, then it goes.
  await more.click();
  await page.getByRole("menuitem", { name: /^Choose a model/ }).click();
  const models = picker.getByRole("combobox", { name: "Models you can choose" });
  await expect(picker.getByRole("button", { name: "For the next message only" })).toBeDisabled();
  await models.click();
  // One list, each model under the provider that offers it.
  await expect(page.getByRole("listbox").getByText("Offline test model")).toBeVisible();
  await page.getByRole("option", { name: "bragnan-offline-echo" }).click();
  await expect(models).toContainText("bragnan-offline-echo");
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.screenshot({ path: "e2e/.results/model-choice.png" });
  await picker.getByRole("button", { name: "For the next message only" }).click();
  await expect(picker).toHaveCount(0);
  await expect(chip).toContainText("bragnan-offline-echo");
  await expect(chip.getByRole("button", { name: /For the next message only/ })).toBeVisible();
  await send("Which model answers?");
  // The light model is skipped: the chosen one answers as it is.
  await inDetails(async (details) => {
    await expect(details.getByTestId("run-routing")).toContainText(
      "Model chosen by you: bragnan-offline-echo · this message only",
      { timeout: 30_000 },
    );
    await page.mouse.move(0, 0);
    await page.screenshot({ path: "e2e/.results/model-choice-run.png" });
  });
  await expect(chip).toHaveCount(0);

  // For every message: kept on the server, still there after a reload, × goes back to the settings.
  await more.click();
  await page.getByRole("menuitem", { name: /^Choose a model/ }).click();
  await models.click();
  await page.getByRole("option", { name: "bragnan-offline-echo" }).click();
  await picker.getByRole("button", { name: "For every message from now on" }).click();
  await expect(
    page.getByText("bragnan-offline-echo answers every message until you change it."),
  ).toBeVisible();
  await page.reload();
  await expect(chip.getByRole("button", { name: /For every message, until you change it/ })).toBeVisible();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/model-choice-kept.png" });
  await send("And now?");
  await inDetails((d) =>
    expect(d.getByTestId("run-routing")).toContainText("every message", { timeout: 30_000 }),
  );
  await expect(chip).toBeVisible();
  await chip.getByRole("button", { name: "Use my settings" }).click();
  await expect(chip).toHaveCount(0);

  // The administrator turns it off: the menu says why, and turns it back on.
  await openAccount("Administration");
  await openSection(page, "Shared models");
  const admin = page.getByTestId("model-choice-admin");
  await admin.scrollIntoViewIfNeeded();
  await expect(admin.getByRole("radio", { name: "Everyone, any model they can use" })).toBeChecked();
  // No performance models yet: the code setting is off, with its reason.
  await expect(admin.getByRole("switch", { name: /Use the performance models/ })).toBeDisabled();
  // A list: the models are suggested under the provider that offers them, and found by typing.
  await admin.getByRole("radio", { name: "Everyone, from a list" }).check();
  const list = admin.getByRole("combobox", { name: "Models that can be chosen" });
  await list.press("e");
  await page.getByRole("textbox", { name: "Search this list" }).fill("echo");
  const suggestions = page.getByRole("listbox");
  await expect(suggestions.getByText("Offline test model")).toBeVisible();
  await expect(suggestions.getByRole("option", { name: "bragnan-offline-echo" })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/model-choice-admin-list.png" });
  // Escape closes the list, not the window.
  await page.keyboard.press("Escape");
  await expect(suggestions).toHaveCount(0);
  await admin.getByRole("radio", { name: "Nobody" }).check();
  await admin.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Saved").first()).toBeVisible();
  await page.screenshot({ path: "e2e/.results/model-choice-admin.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await more.click();
  const item = page.getByRole("menuitem", { name: /^Choose a model/ });
  await expect(item).toBeDisabled();
  await expect(item).toContainText("An administrator turned off choosing a model.");
  // The menu has faded in before the picture.
  await expect(item).toBeVisible();
  // The + button's tooltip does not cover its open menu, and toasts keep clear of the composer.
  await expect(page.getByRole("tooltip")).toHaveCount(0);
  const box = await composer.locator("xpath=ancestor::form[1]").boundingBox();
  expect(box).not.toBeNull();
  // All of them in one reading: a toast that leaves between two readings would be waited for.
  const toasts = await page.locator(".mantine-Notification-root").evaluateAll((all) =>
    all.map((toast) => {
      const { x, y, width, height } = toast.getBoundingClientRect();
      return { x, y, width, height };
    }),
  );
  expect(toasts.length).toBeGreaterThan(0);
  for (const t of toasts) {
    if (!box) continue;
    const apart =
      t.x >= box.x + box.width ||
      t.x + t.width <= box.x ||
      t.y >= box.y + box.height ||
      t.y + t.height <= box.y;
    expect(apart, "a toast covers the composer").toBe(true);
  }
  await still();
  await page.screenshot({ path: "e2e/.results/model-choice-off.png" });
  await page.keyboard.press("Escape");
  await openAccount("Administration");
  await openSection(page, "Shared models");
  await admin.getByRole("radio", { name: "Everyone, any model they can use" }).check();
  await admin.getByRole("button", { name: "Save" }).click();
  await expect(admin.getByRole("button", { name: "Save" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("thinking: chosen in the composer for one message, then said in its details", async () => {
  const more = page.getByRole("button", { name: "Model, deep research, budget…" });
  const chip = page.getByTestId("thinking-chip");
  await more.click();
  await page.getByRole("menuitem", { name: /^Thinking/ }).click();
  const picker = page.getByRole("dialog", { name: "Thinking" });
  await expect(picker.getByRole("button", { name: /^Automatic/ })).toHaveAttribute("aria-pressed", "true");
  await still();
  await page.screenshot({ path: "e2e/.results/thinking.png" });
  await picker.getByRole("button", { name: /^Quick/ }).click();
  await expect(picker).toHaveCount(0);
  await expect(chip).toContainText("Little thinking");
  await chip.getByRole("button", { name: "Think as usual" }).click();
  await expect(chip).toHaveCount(0);
  await more.click();
  await page.getByRole("menuitem", { name: /^Thinking/ }).click();
  await picker.getByRole("button", { name: /^Deep/ }).click();
  await expect(chip).toContainText("Deep thinking");
  await send("How many primes are there below a hundred?");
  // It went with the request, and the next one starts without it.
  await expect(chip).toHaveCount(0);
  await inDetails(async (details) => {
    await expect(details.getByTestId("run-limits")).toContainText("Deep thinking, which you asked for.", {
      timeout: 30_000,
    });
  });
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
});

test("urgent: one request goes before the others, as the person chose in My Bragnan", async () => {
  const more = page.getByRole("button", { name: "Model, deep research, budget…" });
  const chip = page.getByTestId("urgent-chip");
  const item = page.getByRole("menuitem", { name: /^Urgent/ });
  await more.click();
  await item.click();
  await expect(chip).toContainText("Urgent");
  await chip.getByRole("button", { name: "Not urgent" }).click();
  await expect(chip).toHaveCount(0);
  await more.click();
  await item.click();
  const sent = page.waitForResponse(
    (r) => r.request().method() === "POST" && r.url().endsWith("/api/v1/runs"),
  );
  await send("Where did I put my passport?");
  expect(((await (await sent).json()) as { run: { urgent: boolean } }).run.urgent).toBe(true);
  // The next one is not.
  await expect(chip).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  const choose = async (name: string) => {
    await page.goto("/account/agent");
    await page.getByRole("combobox", { name: "Which ones stop" }).click();
    const saved = page.waitForResponse(
      (r) => r.request().method() === "PATCH" && r.url().endsWith("/api/v1/me"),
    );
    await page.getByRole("option", { name: new RegExp(`^${name}`) }).click();
    expect((await saved).ok()).toBe(true);
    await page.goto("/");
  };
  await choose("None: no urgent requests");
  await more.click();
  await expect(item).toBeDisabled();
  await expect(item).toContainText("You turned urgent requests off");
  await page.keyboard.press("Escape");
  await choose("All my other requests");
});

test("together: a request hands work over to a new one, each says so, and the person can turn it off", async () => {
  const work = { title: "Compare the hotels", task: "Compare three hotels near the station." };
  await send(`Plan a weekend in Lisbon. [[tool:hand_over ${JSON.stringify(work)}]]`);
  await inDetails(async (details) => {
    const step = details.getByTestId("run-steps").getByRole("listitem").filter({ hasText: "Hand work over" });
    await expect(step).toContainText(work.title, { timeout: 30_000 });
    await expect(step.getByRole("button", { name: /^Open the request/ })).toBeVisible();
    await page.screenshot({ path: "e2e/.results/handed-over.png" });
  });
  const found = await page.request.get("/api/v1/activity/runs?limit=50");
  const runs = (await found.json()) as { id: string; trigger: string; handed_by?: string | null }[];
  const handed = runs.find((r) => r.handed_by)!;
  expect(handed.trigger).toBe("request");
  await page.goto(`/requests/${handed.id}`);
  const by = page.locator(".handed-by").first();
  await expect(by).toContainText("Handed over by", { timeout: 30_000 });
  await page.screenshot({ path: "e2e/.results/handed-by.png" });
  await by.getByRole("button").click();
  await expect(page).toHaveURL(new RegExp(handed.handed_by!));

  await page.goto("/account/agent");
  // The helpers of a request have a switch of their own, on at first too.
  for (const [mine, other] of [
    ["together-switch", "helpers-talk-switch"],
    ["helpers-talk-switch", "together-switch"],
  ] as const) {
    const on = page.getByTestId(mine);
    await expect(on).toBeChecked();
    for (const wanted of [false, true]) {
      const saved = page.waitForResponse(
        (r) => r.request().method() === "PATCH" && r.url().endsWith("/api/v1/me"),
      );
      await on.click();
      expect((await saved).ok()).toBe(true);
      await expect(on).toBeChecked({ checked: wanted });
      await expect(page.getByTestId(other)).toBeChecked();
    }
  }
  await page.goto("/");
});

test("deep research: asked in the composer with a budget, then turned on by the assistant with its reason", async () => {
  const more = page.getByRole("button", { name: "Model, deep research, budget…" });
  const research = page.getByTestId("research-chip");
  const budget = page.getByTestId("budget-chip");
  await more.click();
  await page.getByRole("menuitem", { name: /^Deep research/ }).click();
  await expect(research).toContainText("Deep research");
  await more.click();
  await page.getByRole("menuitem", { name: "Budget of this request…" }).click();
  const form = page.getByRole("dialog", { name: "Budget of this request" });
  const amount = form.getByRole("textbox", { name: /Most it may spend/ });
  await amount.fill("0");
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form.getByText("Enter an amount above zero, such as 2.50.")).toBeVisible();
  await amount.fill("2.50");
  await form.getByRole("combobox", { name: "How long it may work" }).click();
  await page.getByRole("option", { name: "1 hour", exact: true }).click();
  await page.screenshot({ path: "e2e/.results/request-budget.png" });
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form).toHaveCount(0);
  await expect(budget).toContainText(/Up to .*2\.50, for 1 hour/);
  await send("Compare three sources on the price of rail travel.");
  // They went with the request, and the next one starts without them.
  await expect(budget).toHaveCount(0);
  await expect(research).toHaveCount(0);
  await inDetails(async (details) => {
    const limits = details.getByTestId("run-limits");
    await expect(limits).toContainText("Deep research, which you asked for", { timeout: 30_000 });
    const facts = details.getByTestId("run-facts");
    await expect(facts).toContainText(/Cost.* of .*2\.50/);
    await expect(facts).toContainText("of 1 hour");
    await page.screenshot({ path: "e2e/.results/request-limits.png" });
  });
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  // The assistant turns it on by itself, and says why.
  await send(
    'Find what changed. [[tool:research_mode {"on":true,"reason":"It needs several sources and a comparison"}]]',
  );
  await inDetails(async (details) => {
    const limits = details.getByTestId("run-limits");
    await expect(limits).toContainText(
      "Deep research, turned on by Bragnan: It needs several sources and a comparison",
      { timeout: 30_000 },
    );
    // Over, there is nothing left to change.
    await expect(limits.getByRole("button", { name: "Change the budget or the time" })).toHaveCount(0);
  });
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
});

test("creating: the model that draws, an image after approval, and a video to play", async () => {
  // Without a choice, the first service that can do it is named; a list of one's own replaces it.
  await openAccount("My Bragnan");
  await openSection(page, "Models");
  const profile = page.getByRole("region", { name: "Model profile" });
  const target = profile.getByRole("combobox", { name: "Models for" });
  await target.click();
  await expect(page.getByRole("group", { name: "Thinking" }).getByRole("option")).toHaveCount(4);
  const creating = page.getByRole("group", { name: "Creating" });
  await expect(creating.getByRole("option")).toHaveCount(5);
  await page.screenshot({ path: "e2e/.results/models-for.png" });
  await creating.getByRole("option", { name: /^Images/ }).click();
  await expect(profile).toContainText("No models chosen: bragnan-offline-image");
  await expect(profile.getByTestId("route-light")).toHaveCount(0);
  await profile.getByRole("button", { name: "Add a model" }).click();
  await profile.getByRole("combobox", { name: "Provider 1" }).click();
  await page.getByRole("option", { name: "Offline test model" }).click();
  await profile.getByRole("combobox", { name: "Model 1" }).click();
  // Only what draws is offered, not what answers.
  await expect(page.getByRole("option")).toHaveText(["bragnan-offline-image"]);
  await page.getByRole("option", { name: "bragnan-offline-image" }).click();
  await profile.getByRole("button", { name: "Save order" }).click();
  await expect(page.getByText("Saved", { exact: true }).first()).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // It asks first, with the service; then the image shows under the answer.
  await send('Draw a fox [[tool:create_image {"prompt":"a fox in the snow","name":"Fox"}]]');
  const card = page.getByTestId("approval-card");
  await expect(card).toContainText("Create or change images", { timeout: 30_000 });
  await expect(card).toContainText("bragnan-offline-image");
  await card.getByRole("button", { name: "Allow" }).click();
  const created = page.getByRole("list", { name: "What was created" });
  const image = created.getByRole("img", { name: "Fox.png" });
  await expect(image).toBeVisible({ timeout: 30_000 });
  await expect.poll(() => image.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBeGreaterThan(0);
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  await image.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/created-image.png" });
  await created.getByRole("button", { name: "Open the file: Fox.png" }).click();
  await expect(page.getByRole("region", { name: "Preview" })).toBeVisible();
  await expect(page.getByRole("dialog")).toContainText("bragnan-offline-image");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // A video takes a task to follow; it can be moved through, as the file is served in parts.
  await send('Film waves [[tool:create_video {"prompt":"waves at dusk","name":"Waves"}]]');
  await expect(card).toContainText("Create a video", { timeout: 30_000 });
  await card.getByRole("button", { name: "Allow" }).click();
  const video = created.getByLabel("Waves.mp4", { exact: true });
  await expect(video).toBeVisible({ timeout: 30_000 });
  const part = await page.request.get((await video.getAttribute("src"))!, {
    headers: { range: "bytes=0-9" },
  });
  expect(part.status()).toBe(206);
  expect((await part.body()).length).toBe(10);
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  // Both are ordinary files of the person, with what Bragnan makes; the next tests start from none.
  const read = async (path: string) => (await page.request.get(`/api/v1/${path}`)).json();
  const { made } = (await read("files/places")) as { made: { id: string; name: string } };
  expect(made.name).toBe("Made by Bragnan");
  const { files } = (await read(`files?folder_id=${made.id}`)) as { files: { name: string }[] };
  expect(files.map((f) => f.name).sort()).toEqual(["Fox.png", "Waves.mp4"]);
  const headers = { "x-csrf-token": await csrfToken() };
  expect((await page.request.delete(`/api/v1/folders/${made.id}`, { headers })).ok()).toBe(true);
  expect((await page.request.post("/api/v1/files/trash/empty", { headers })).ok()).toBe(true);
});

/** Opens My Bragnan or Administration from the menu of the avatar. */
async function openAccount(item: "My Bragnan" | "Administration") {
  await page.getByRole("button", { name: /^Account menu for / }).click();
  await page.getByRole("menuitem", { name: item }).click();
}

/** Answers yes in Bragnan's confirmation window, with its button naming the action. */
async function confirmWith(button: string, title: string | RegExp = "Are you sure?") {
  const asked = page.getByRole("dialog", { name: title });
  await asked.getByRole("button", { name: button, exact: true }).click();
  await expect(asked).toHaveCount(0);
}

async function openMenuItem(name: string) {
  const orb = page.getByRole("button", { name: /Open menu|Close menu/ });
  if ((await orb.getAttribute("aria-expanded")) !== "true") await orb.click();
  await page.getByRole("menuitem", { name }).click();
}

/** RFC 6238 code (SHA-1, 6 digits, 30 s) for a Base32 key, `offset` steps from now. */
function totp(base32: string, offset = 0): string {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  let bits = "";
  for (const c of base32.replace(/[\s=]/g, "").toUpperCase())
    bits += alphabet.indexOf(c).toString(2).padStart(5, "0");
  const key = Buffer.from(bits.match(/.{8}/g)!.map((b) => parseInt(b, 2)));
  const counter = Buffer.alloc(8);
  counter.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30000) + offset));
  const mac = createHmac("sha1", key).update(counter).digest();
  const o = mac.readUInt8(mac.length - 1) & 0x0f;
  return String((mac.readUInt32BE(o) & 0x7fffffff) % 1_000_000).padStart(6, "0");
}

async function send(text: string) {
  await page.getByRole("textbox", { name: "Message Bragnan" }).fill(text);
  // Once the server took it, what is on screen is this request and no longer the one before.
  const taken = page.waitForResponse(
    (r) => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/runs",
  );
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await taken;
}

/**
 * What the request on screen did, its topic, the memories used, the model that answered: its
 * details, opened from its answer, then closed.
 */
async function inDetails(check: (details: Locator) => Promise<void>) {
  await page.getByRole("button", { name: "See everything about this request" }).click();
  const details = page.getByRole("dialog", { name: "This request" });
  await check(details);
  await page.keyboard.press("Escape");
  await expect(details).toHaveCount(0);
}

/** The details say this of an action the request did. */
const did = (text: string, timeout = 30_000) =>
  inDetails((d) => expect(d.getByTestId("run-steps")).toContainText(text, { timeout }));

test("memory: remember, recall, documents, topics, graph, people and private mode", async () => {
  // The agent saves what the user says, under a new topic.
  await send(
    'I live in Lyon now. [[tool:remember {"content":"The user lives in Lyon","layer":"profile","fact_key":"user.city","user_stated":true}]]',
  );
  await inDetails(async (details) => {
    await expect(details.getByTestId("run-steps")).toContainText("Saved something to memory.", {
      timeout: 30_000,
    });
    // Filed under a topic (a new one, or the conversation's current one).
    await expect(details.getByTestId("run-memory")).toContainText(/Topic: /i);
  });
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  // A later question brings it back, and says so.
  await send("Which city do I live in?");
  await inDetails(async (details) => {
    const used = details.getByTestId("run-memory");
    await expect(used).toContainText("used 1 memory", { timeout: 30_000 });
    await used.locator("summary").click();
    await expect(used).toContainText("The user lives in Lyon");
    await page.mouse.move(0, 0);
    await page.screenshot({ path: "e2e/.results/run-memory.png" });
  });
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  await openMenuItem("Memory");
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("The user lives in Lyon")).toBeVisible();
  await expect(dialog.getByText("Confirmed", { exact: true }).first()).toBeVisible();
  await dialog.getByRole("button", { name: "Why does it know this?" }).first().click();
  await expect(page.getByText("From your message")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/memory-why.png" });
  await page
    .getByRole("dialog", { name: "Where this comes from" })
    .getByRole("button", { name: "Close" })
    .click();
  await page.screenshot({ path: "e2e/.results/memory-list.png" });

  // A document is read in an isolated process, then found by search with its source.
  await dialog.getByRole("tab", { name: "Documents" }).click();
  await dialog.locator('input[type="file"]').setInputFiles({
    name: "lisbon-trip.md",
    mimeType: "text/markdown",
    buffer: Buffer.from(
      "# Lisbon trip\n\nWe fly on 12 March.\n\n## Hotel\n\nThe hotel is in Alfama, near the castle.\n",
    ),
  });
  await expect(dialog.getByText("lisbon-trip.md")).toBeVisible();
  await expect(dialog.getByText("Ready", { exact: true })).toBeVisible({ timeout: 30_000 });
  await dialog.getByRole("button", { name: "Show passages" }).click();
  await expect(dialog.getByText("The hotel is in Alfama, near the castle.")).toBeVisible();

  // A photo of text has none in its file: a model that sees pictures reads it, and the page says so.
  // Drawn, not taken from a second tab: Chromium sometimes refuses to capture one.
  const drawn = await page.evaluate(() => {
    const canvas = document.createElement("canvas");
    [canvas.width, canvas.height] = [620, 400];
    const pen = canvas.getContext("2d")!;
    pen.fillStyle = "white";
    pen.fillRect(0, 0, canvas.width, canvas.height);
    pen.fillStyle = "black";
    pen.font = "32px serif";
    pen.fillText("Rent for May", 24, 60);
    pen.font = "18px serif";
    pen.fillText("820 EUR, due on the fifth.", 24, 110);
    return canvas.toDataURL("image/png").replace(/^.*,/, "");
  });
  const photo = Buffer.from(drawn, "base64");
  const add = dialog.locator('input[type="file"]');
  await add.setInputFiles({ name: "rent.png", mimeType: "image/png", buffer: photo });
  await expect(dialog.getByText("1 page read from its picture")).toBeVisible({ timeout: 30_000 });
  // What cannot be read says why, and can be read again.
  await add.setInputFiles({
    name: "damaged.pdf",
    mimeType: "application/pdf",
    buffer: Buffer.from("%PDF-1.4 cut short"),
  });
  const damaged = dialog.getByRole("alert").filter({ hasText: "This file is damaged" });
  await expect(damaged).toBeVisible({ timeout: 30_000 });
  await damaged.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/memory-documents.png" });
  const asked = page.waitForResponse(
    (r) => r.request().method() === "POST" && /\/memory\/sources\/[^/]+\/\w+$/.test(r.url()),
  );
  await damaged.getByRole("button", { name: "Read it again" }).click();
  // It may be read, and refused again, before the screen sees it wait: what is asked is known by its answer.
  expect((await asked).ok()).toBe(true);
  await expect(damaged).toBeVisible({ timeout: 30_000 });

  await dialog.getByRole("tab", { name: "Memories" }).click();
  await dialog.getByRole("textbox", { name: "Search memory and documents" }).fill("Alfama hotel");
  await dialog.getByRole("button", { name: "Search", exact: true }).click();
  await expect(dialog.getByText("From “lisbon-trip.md”").first()).toBeVisible();

  // Topics.
  await dialog.getByRole("tab", { name: "Topics" }).click();
  await expect(dialog.getByRole("region", { name: "Topics" })).toContainText(/\d+ messages/);
  await page.screenshot({ path: "e2e/.results/memory-topics.png" });

  // People: a card with a birthday.
  await dialog.getByRole("tab", { name: "People" }).click();
  await dialog.getByRole("button", { name: "Add a person" }).click();
  await dialog.getByRole("textbox", { name: "Name", exact: true }).fill("Anna Example");
  await dialog.getByRole("combobox", { name: "Relationship" }).fill("sister");
  await dialog.getByRole("textbox", { name: "Day", exact: true }).fill("3");
  await dialog.getByRole("textbox", { name: "Month", exact: true }).fill("4");
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(dialog.getByText("Anna Example")).toBeVisible();
  await expect(dialog.getByText("sister")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/memory-people.png" });

  // The graph shows the person and the document.
  await dialog.getByRole("tab", { name: "Graph" }).click();
  await expect(dialog.getByRole("button", { name: "Explore Anna Example" })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Explore lisbon-trip.md" })).toBeVisible();
  // Sigma.js draws the graph with WebGL; the list beside it is the accessible way in.
  await expect(dialog.getByTestId("memory-graph-canvas").locator("canvas").first()).toBeVisible();
  await page.waitForTimeout(500);
  await page.screenshot({ path: "e2e/.results/memory-graph-global.png" });
  await dialog.getByRole("button", { name: "Explore Anna Example" }).click();
  await expect(dialog.getByText("Connections", { exact: true })).toBeVisible();
  await expect(dialog.getByRole("radiogroup", { name: "Depth" })).toBeVisible();
  await dialog.getByRole("button", { name: "Zoom in" }).click();
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.screenshot({ path: "e2e/.results/memory-graph.png" });

  // Private mode: nothing new is remembered.
  const privateMode = dialog.getByRole("switch", { name: "Remember nothing for now" });
  await privateMode.click();
  await expect(privateMode).toBeChecked();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await send('[[tool:remember {"content":"The user likes jazz","layer":"profile","user_stated":true}]]');
  await did("Not saved: nothing is remembered for now.");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  await openMenuItem("Memory");
  await expect(page.getByRole("dialog").getByText("The user likes jazz")).toHaveCount(0);
  const privateAgain = page.getByRole("dialog").getByRole("switch", { name: "Remember nothing for now" });
  await expect(privateAgain).toBeChecked();
  await expect(privateAgain).toBeEnabled();
  await page.waitForTimeout(300); // let the panel finish opening
  await privateAgain.click();
  await expect(privateAgain).not.toBeChecked();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("memory tidied: two that say the same are proposed as one, put together, then taken apart", async () => {
  const said =
    "The spare key of the house in Brest is with Nora Hale, the neighbour of the second floor, who waters the plants when nobody is there in the summer";
  const text = `${said}, and in the winter`;
  const verdict = JSON.stringify({ groups: [{ group: 1, verdict: "same", of: [1, 2], text }] });
  for (const content of [said, `${text} [[say]] ${verdict}`]) {
    const kept = await page.request.post("/api/v1/memory/items", {
      headers: { "x-csrf-token": await csrfToken() },
      data: { content },
    });
    expect(kept.ok(), await kept.text()).toBe(true);
  }
  await withoutCues("/api/v1/memory/tidy");
  await withoutCues("/api/v1/memory/items*");
  await openMenuItem("Memory");
  const dialog = page.getByRole("dialog");
  const card = dialog.getByRole("region", { name: "Tidy up" });
  await card.getByRole("button", { name: "Look now" }).click();
  await expect(card).toContainText("These say the same", { timeout: 60_000 });
  await expect(card.getByRole("textbox", { name: "Kept as one" })).toHaveValue(text);
  const found = await (await still()).include('[role="dialog"]').analyze();
  expect(
    found.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => v.id),
  ).toEqual([]);
  await page.screenshot({ path: "e2e/.results/memory-tidy.png" });

  // Nothing changes before the person says so, and what was put together can be taken apart.
  await card.getByRole("button", { name: "Put together" }).click();
  await expect(card.getByRole("button", { name: "Take apart" })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/memory-tidy-done.png" });
  await card.getByRole("button", { name: "Take apart" }).click();
  await expect(card.getByRole("button", { name: "Take apart" })).toHaveCount(0);
  await page.unrouteAll({ behavior: "wait" });

  const items = (await (await page.request.get("/api/v1/memory/items?limit=200")).json()) as {
    id: string;
    content: string;
  }[];
  const mine = items.filter((m) => m.content.startsWith("The spare key of the house"));
  expect(mine).toHaveLength(2);
  for (const { id } of mine) {
    const headers = { "x-csrf-token": await csrfToken() };
    expect((await page.request.delete(`/api/v1/memory/items/${id}`, { headers })).ok()).toBe(true);
  }
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Each person chooses what Bragnan does with it.
  await page.goto("/account/agent");
  const choice = page.getByRole("region", { name: "Tidying your memory" });
  await choice.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/memory-tidy-choice.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();
});

test("private requests: with or without what is known, among the cards, and deleted now", async () => {
  const chip = page.getByTestId("private-chip");
  const free = () =>
    expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  const privately = async (how: string) => {
    await page.getByRole("button", { name: "Other ways to send" }).click();
    await page.getByRole("menuitem", { name: how }).click();
  };

  // Chosen before writing: it waits for the message. What is known is read.
  await privately("Send privately, with what Bragnan knows of you");
  await expect(chip).toContainText("Private");
  await send("In which city do I live, privately?");
  await expect(page.locator("[data-guide=sphere]")).toHaveAttribute("data-private", "with_memory");
  await inDetails((d) => expect(d.getByTestId("run-memory")).toContainText("used", { timeout: 30_000 }));
  await free();
  // What follows is private too, without choosing it again.
  await send("And the second private question?");
  await expect(chip).toBeVisible();
  await free();
  // Its card is beside the others, with the time it has left; one button hides those cards.
  const rail = page.getByTestId("request-rail");
  const privateCards = rail.locator("[data-testid=request-card][data-private]");
  await expect(privateCards).toHaveCount(1);
  await expect(privateCards).toContainText(/Will be deleted in/);
  await rail.getByRole("button", { name: "Hide the private conversations here" }).click();
  await expect(privateCards).toHaveCount(0);
  await rail.getByRole("button", { name: "Show the private conversations here" }).click();
  await expect(privateCards).toHaveCount(1);

  // Blank, sent at once from the menu: another conversation, which knows nothing.
  await page.getByLabel("Message Bragnan").fill("Which city, without memory?");
  await privately("Send privately, without anything about you");
  await expect(chip).toContainText("without memory");
  await free();
  await inDetails((d) => expect(d.getByTestId("run-memory")).toHaveCount(0));
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/private-request.png" });

  // Deleted from where it is, and it cannot be opened again.
  const gone = page.url();
  await chip.getByRole("button", { name: "Delete now" }).click();
  await confirmWith("Delete now");
  await expect(page.getByText("The private conversation is deleted.")).toBeVisible();
  await expect(chip).toHaveCount(0);
  const id = /requests\/([0-9a-f-]+)/.exec(gone)?.[1];
  expect(id).toBeTruthy();
  expect((await page.request.get(`/api/v1/runs/${id}`)).status()).toBe(404);

  // Neither is in Activity; the one that is left is in Memory, with its end.
  await openMenuItem("Activity");
  await expect(page.getByRole("dialog").getByText("privately?")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await openMenuItem("Memory");
  const left = page.getByTestId("private-left");
  await expect(left.getByRole("listitem")).toHaveCount(1);
  await expect(left).toContainText(/, deleted (in|tomorrow)/);
  await left.getByRole("button", { name: "Delete now" }).click();
  await confirmWith("Delete now");
  await expect(left).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("every request: all topics in three views, and a request found again by its words or by asking", async () => {
  await page.getByRole("button", { name: "New conversation" }).click();
  await send("Which hedgehog food should I buy?");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  // From the cards: the table first, sorted by the last request.
  await page.getByRole("button", { name: "See every request" }).click();
  await expect(page).toHaveURL(/\/requests$/);
  const window = page.getByRole("dialog");
  const topics = window.getByTestId("request-topic");
  await expect(topics.first()).toContainText("hedgehog");
  const last = window.getByRole("columnheader", { name: "Last request" });
  await expect(last).toHaveAttribute("aria-sort", "descending");
  await last.getByRole("button").click();
  await expect(last).toHaveAttribute("aria-sort", "ascending");
  await expect(topics.first()).not.toContainText("hedgehog");
  await page.screenshot({ path: "e2e/.results/requests-table.png" });

  // The other views keep the filter, and the view is the one shown next time.
  await window.getByLabel("Only topics with these words").fill("hedgehog");
  await expect(topics).toHaveCount(1);
  await window.getByText("Cards", { exact: true }).click();
  await expect(page).toHaveURL(/\/requests\/cards$/);
  await expect(topics).toHaveCount(1);
  await window.getByLabel("Only topics with these words").fill("");
  await window.getByText("Bubbles", { exact: true }).click();
  await expect(topics.nth(1)).toBeVisible();
  await page.screenshot({ path: "e2e/.results/requests-bubbles.png" });

  // By its words: the request opens under the sphere.
  await window.getByText("Search", { exact: true }).click();
  await expect(page).toHaveURL(/\/requests\/search$/);
  await window.getByLabel("Words of the request").fill("food hedgehog");
  const found = window.getByTestId("found-request");
  await expect(found).toHaveCount(1);
  await found.getByRole("button").click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page).toHaveURL(/\/requests\/[0-9a-f-]{36}$/);

  // By asking: a request of its own, which no list shows.
  await page.getByRole("button", { name: "Find a request" }).click();
  await window.getByText("Ask Bragnan", { exact: true }).click();
  await window.getByLabel("What do you remember of it?").fill("The animal with spines");
  await window.getByRole("button", { name: "Find it" }).click();
  await expect(window.getByRole("region", { name: "Requests found" })).toContainText("spines", {
    timeout: 30_000,
  });
  await window.getByText("All topics", { exact: true }).click();
  await expect(page).toHaveURL(/\/requests\/canvas$/);
  await window.getByLabel("Only topics with these words").fill("spines");
  await expect(topics).toHaveCount(0);
  await window.getByText("Table", { exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("memory search: install a model on this server with a button and follow it until search uses it", async () => {
  // The model host is apps/web/e2e/fake-models.mjs, named by the test catalog of scripts/e2e.sh.
  await openAccount("Administration");
  const dialog = page.getByRole("dialog");
  await openSection(dialog, "Memory search");
  // Nothing is chosen yet: the page opens on this server, with no command to type.
  await expect(dialog.getByRole("radio", { name: "On this server" })).toBeChecked();
  await expect(dialog).not.toContainText("bragnan embeddings");
  const row = dialog.getByTestId("embedding-model-e2e-mini");
  await expect(row).toContainText("Recommended");
  await row.getByRole("button", { name: "Install" }).click();
  // Nothing is downloaded before the confirmation, which says what, from where and under which licence.
  const confirm = page.getByRole("dialog", { name: "Install Test mini model?" });
  await expect(confirm).toContainText("127.0.0.1:18095");
  await expect(confirm).toContainText("MIT");
  await expect(confirm).toContainText("Memory search uses it as soon as it is installed");
  await confirm.getByRole("button", { name: /^Download/ }).click();
  await expect(confirm).toHaveCount(0);
  // The worker downloads it while the page follows, then memory search uses it.
  await expect(row.getByRole("status")).toBeVisible();
  await expect(row.getByRole("button", { name: "Cancel" })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/memory-search-downloading.png" });
  await expect(row.getByText("In use", { exact: true })).toBeVisible({ timeout: 60_000 });
  // The model in use can go too: its window says what search does without it.
  await row.getByRole("button", { name: "Remove" }).click();
  const removal = page.getByRole("dialog", { name: /Test mini model/ });
  await expect(removal).toContainText("Search uses this model now.");
  await expect(removal.getByRole("button", { name: "Remove and search words only" })).toBeEnabled();
  await removal.getByRole("button", { name: "Cancel" }).click();
  await expect(removal).toHaveCount(0);
  await page.screenshot({ path: "e2e/.results/memory-search-installed.png" });
  // Words only stays one click away. The model is left in use: in test mode it gives the same
  // vectors as before the story, so the stories after this one search as they did.
  // The segmented control hides its inputs: click the label a person sees.
  await dialog
    .locator("label")
    .filter({ hasText: /^Words only$/ })
    .click();
  await expect(dialog.getByRole("radio", { name: "Words only" })).toBeChecked();
  await expect(dialog.getByRole("button", { name: "Use words only" })).toBeEnabled();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("history: reopen a past request from the composer and move it to another topic", async () => {
  await send("Plan a picnic for Sunday");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  await send("What time is it in Tokyo?");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  // The composer's history finds the earlier request and shows its result again.
  await page.getByRole("button", { name: "Recent requests" }).click();
  const recent = page.getByRole("dialog", { name: "Recent requests" });
  await recent.getByRole("textbox", { name: "Search your requests" }).fill("picnic");
  await expect(recent.getByRole("button")).toHaveCount(1);
  await recent.getByRole("button", { name: /^Plan a picnic for Sunday/ }).click();
  await expect(recent).toHaveCount(0);
  await expect(page.getByRole("region", { name: "Your request" })).toContainText("Plan a picnic for Sunday");

  // Filed under the wrong topic: moved to a new one, as the person's decision.
  await inDetails(async (details) => {
    await expect(details.getByTestId("run-memory")).toContainText(/Topic: /i, { timeout: 30_000 });
    await details.getByRole("button", { name: "Change topic" }).click();
    const change = page.getByRole("dialog", { name: "Change topic" });
    await change.getByRole("textbox", { name: "Or create a new topic" }).fill("Weekend plans");
    await change.getByRole("button", { name: "Create and move" }).click();
    await expect(details.getByTestId("run-memory")).toContainText("New topic: Weekend plans");
    await page.mouse.move(0, 0);
    await page.screenshot({ path: "e2e/.results/change-topic.png" });
  });
  await page.getByRole("button", { name: "Recent requests" }).click();
  await expect(
    page.getByRole("dialog", { name: "Recent requests" }).getByRole("button", { name: /^Plan a picnic/ }),
  ).toContainText("topic Weekend plans");
  // Checked once it has finished fading in: half-transparent text is not what the person reads.
  await expect(page.getByRole("dialog", { name: "Recent requests" })).toHaveCSS("opacity", "1");
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: "Recent requests" })).toHaveCount(0);
});

test("history: a request that is over is shown whole, and not read again when one comes back to it", async () => {
  // Nothing is known of them on this page yet.
  await page.reload();
  const read: string[] = [];
  const count = (r: { url: () => string }) => {
    const path = new URL(r.url()).pathname;
    if (path.endsWith("/events/stream")) read.push(path);
  };
  page.on("request", count);
  const open = async (words: string) => {
    await page.getByRole("button", { name: "Recent requests" }).click();
    const recent = page.getByRole("dialog", { name: "Recent requests" });
    await recent.getByRole("textbox", { name: "Search your requests" }).fill(words);
    await recent
      .getByRole("button", { name: new RegExp(words) })
      .first()
      .click();
    await expect(recent).toHaveCount(0);
    await expect(page.getByRole("region", { name: "Your request" })).toContainText(words);
    await expect(page.getByTestId("agent-reply")).toBeVisible();
  };
  await open("picnic");
  await open("Tokyo");
  expect(new Set(read).size).toBeGreaterThan(1);
  const known = read.length;
  await open("picnic");
  await open("Tokyo");
  expect(read.slice(known)).toEqual([]);
  page.off("request", count);
});

test("topics: a request about something else leaves what is on screen, and goes back in one click", async () => {
  const idle = page.getByRole("button", { name: "Send", exact: true });
  // Without a model to tell them apart, a message goes on with the topic on screen: a new one here.
  await page.getByRole("button", { name: "New conversation" }).click();
  await send("Balcony herbs in summer");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  await page.getByRole("button", { name: "New conversation" }).click();
  await send("Repair the old bicycle");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  // The bicycle is on screen; the message names the other topic.
  await send("What do my balcony herbs in summer need?");
  const note = page.getByTestId("topic-note");
  await expect(note).toContainText("filed it under your topic", { timeout: 30_000 });
  await expect(note).toContainText("Balcony herbs in summer");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  await page.screenshot({ path: "e2e/.results/topic-note.png" });
  await note.getByRole("button", { name: /^Put it back under “Repair the old bicycle”/ }).click();
  await expect(note).toHaveCount(0);
  await inDetails(async (details) => {
    await expect(details.getByTestId("run-memory")).toContainText("Repair the old bicycle");
  });
  // Read again, the request is still where it was put back, and nothing says otherwise.
  await page.reload();
  await inDetails(async (details) => {
    await expect(details.getByTestId("run-memory")).toContainText("Repair the old bicycle");
  });
  await expect(note).toHaveCount(0);
  // What they moved by hand is on the list of what was learned, and can be forgotten.
  await page.goto("/account/agent");
  const learned = page.getByTestId("corrections-learned");
  const line = learned.getByRole("listitem").filter({ hasText: "What do my balcony herbs in summer need?" });
  await expect(line).toContainText("Goes to “Repair the old bicycle”");
  await expect(line).toContainText("not to “Balcony herbs in summer”");
  await line.getByRole("button", { name: /^Forget this correction/ }).click();
  await confirmWith("Forget", "Forget this correction?");
  await expect(line).toHaveCount(0);
  // Whether it learns is a choice, for all of it and for each thing.
  const switchAll = page.getByTestId("corrections-switch");
  await expect(page.getByTestId("corrections-topics")).toBeChecked();
  // The switch moves once the server has kept the choice.
  await switchAll.click();
  await expect(switchAll).not.toBeChecked();
  await expect(page.getByTestId("corrections-topics")).toBeHidden();
  await switchAll.click();
  await expect(switchAll).toBeChecked();
  await expect(page.getByTestId("corrections-topics")).toBeVisible();
  // Whether requests move is a choice.
  const card = page.getByRole("region", { name: "Requests filed by themselves" });
  await expect(card).toContainText("Bragnan tells you");
  await page.screenshot({ path: "e2e/.results/topics-setting.png" });
  await page.keyboard.press("Escape");
});

test("topics: a note that was closed does not come back with an approval, the menu or a new visit", async () => {
  const idle = page.getByRole("button", { name: "Send", exact: true });
  const draft = await newTask("Old herbs");
  await page.getByRole("button", { name: "New conversation" }).click();
  await send("Paint the garden fence");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  await send(`Which balcony herbs in summer are old? [[tool:delete_task {"id":"${draft}"}]]`);
  const card = page.getByTestId("approval-card");
  await expect(card).toBeVisible({ timeout: 30_000 });
  await card.getByRole("button", { name: "Allow", exact: true }).click();
  const note = page.getByTestId("topic-note");
  await expect(note).toContainText("Balcony herbs in summer", { timeout: 30_000 });
  await note.getByRole("button", { name: "Close" }).click();
  await expect(note).toHaveCount(0);
  // The menu takes the place of the bubble, as an approval does.
  await page.getByRole("button", { name: "Open menu" }).click();
  await expect(page.getByTestId("run-speech")).toHaveCount(0);
  await page.getByRole("button", { name: "Close menu" }).click();
  await expect(page.getByTestId("run-speech")).toBeVisible();
  await expect(note).toHaveCount(0);
  await page.reload();
  await expect(page.getByTestId("run-speech")).toBeVisible({ timeout: 30_000 });
  await expect(note).toHaveCount(0);
});

test("a message deleted: gone with its answer, its neighbour stays, and the last one leaves an empty screen", async () => {
  const idle = page.getByRole("button", { name: "Send", exact: true });
  const asked = page.getByRole("region", { name: "Your request" });
  await page.getByRole("button", { name: "New conversation" }).click();
  await send("Water the ficus on Mondays");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  await send("Water the ficus on Mondays, please");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  await expect(asked).toContainText("Mondays, please");
  const remove = async () => {
    await asked.getByRole("button", { name: "Options for this message" }).click();
    await page.getByRole("menuitem", { name: "Delete" }).click();
    const sure = page.getByRole("dialog", { name: "Delete this request?" });
    await expect(sure).toContainText("for good");
    await sure.getByRole("button", { name: "Delete", exact: true }).click();
    await expect(sure).toHaveCount(0);
  };
  await remove();
  // What was asked before takes its place, and no reload brings the other back.
  await expect(asked).toContainText("Water the ficus on Mondays");
  await expect(page.getByText("Mondays, please")).toHaveCount(0);
  await page.reload();
  await expect(asked).toContainText("Water the ficus on Mondays", { timeout: 30_000 });
  await expect(page.getByText("Mondays, please")).toHaveCount(0);
  await remove();
  await expect(asked).toHaveCount(0);
});

test("a message asked again in other words: what followed stays in its version, one press away", async () => {
  const idle = page.getByRole("button", { name: "Send", exact: true });
  const asked = page.getByRole("region", { name: "Your request" });
  const versions = page.getByTestId("message-versions");
  await page.getByRole("button", { name: "New conversation" }).click();
  const composer = page.locator('[data-guide="composer"]');
  const words = composer.getByRole("textbox", { name: "Message Bragnan" });
  const files = composer.getByRole("list", { name: "Attachments" });
  const attach = (name: string) =>
    composer.locator('input[type="file"]').setInputFiles({
      name,
      mimeType: "text/plain",
      buffer: Buffer.from(`About ${name}`),
    });
  await attach("lemon-tree.txt");
  await send("Repot the lemon tree in March");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  await expect(versions).toHaveCount(0);
  await words.fill("Buy some soil");
  const edit = async () => {
    await asked.getByRole("button", { name: "Options for this message" }).click();
    await page.getByRole("menuitem", { name: "Edit" }).click();
    await expect(composer.getByTestId("editing-chip")).toBeVisible();
  };
  // It is back in the composer, whole, and nothing is sent as long as it is the same.
  await edit();
  await expect(words).toHaveValue("Repot the lemon tree in March");
  await expect(words).toBeFocused();
  await expect(files.getByRole("listitem")).toHaveText(["lemon-tree.txt"]);
  await expect(idle).toBeDisabled();
  // What was being written waited for it.
  await page.keyboard.press("Escape");
  await expect(composer.getByTestId("editing-chip")).toHaveCount(0);
  await expect(words).toHaveValue("Buy some soil");
  await expect(files).toHaveCount(0);
  // Everything a message can be given is there: other files, deep research…
  await edit();
  await words.fill("Repot the lemon tree in April");
  await attach("pots.txt");
  await expect(files.getByRole("listitem")).toHaveCount(2);
  await composer.getByRole("button", { name: "Model, deep research, budget…" }).click();
  await page.getByRole("menuitem", { name: "Deep research" }).click();
  const research = composer.getByTestId("research-chip");
  await expect(research).toBeVisible();
  await page.screenshot({ path: "e2e/.results/message-edit.png" });
  await research.getByRole("button").last().click();
  await expect(research).toHaveCount(0);
  await files.getByRole("button", { name: "Remove lemon-tree.txt" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Remove", exact: true }).click();
  await expect(files.getByRole("listitem")).toHaveText(["pots.txt"]);
  await idle.click();
  await expect(asked).toContainText("in April");
  await expect(words).toHaveValue("Buy some soil");
  await words.fill("");
  await expect(versions).toContainText("2 of 2", { timeout: 30_000 });
  await expect(asked.getByRole("list", { name: "Attached files" })).toContainText("pots.txt");
  await expect(asked).not.toContainText("lemon-tree.txt");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  await page.screenshot({ path: "e2e/.results/message-versions.png" });
  // The first version, which a reload keeps.
  await versions.getByRole("button", { name: "Previous version of this message" }).click();
  await expect(asked).toContainText("in March");
  await expect(versions).toContainText("1 of 2");
  await page.reload();
  await expect(asked).toContainText("in March", { timeout: 30_000 });
  await expect(versions).toContainText("1 of 2");
  // What is asked now goes on from it: the other version is not in the topic.
  await send("Water it on Sundays");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  const run = new URL(page.url()).pathname.split("/").pop();
  const topic = await page.request.get(`/api/v1/runs/${run}/topic`);
  const said = ((await topic.json()) as { requests: { question: string }[] }).requests.map((r) => r.question);
  expect(said).toContain("Repot the lemon tree in March");
  expect(said).not.toContain("Repot the lemon tree in April");
  await page.getByRole("button", { name: "New conversation" }).click();
});

test("a message answered by another model beside the first, and the conversation goes on from the one kept", async () => {
  const idle = page.getByRole("button", { name: "Send", exact: true });
  const asked = page.getByRole("region", { name: "Your request" });
  const versions = page.getByTestId("message-versions");
  await page.getByRole("button", { name: "New conversation" }).click();
  await send("Name three winter vegetables");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  await asked.getByRole("button", { name: "Options for this message" }).click();
  await page.getByRole("menuitem", { name: "Compare models" }).click();
  const box = page.getByTestId("compare-window");
  const answers = box.getByTestId("compared-answer");
  await expect(box).toContainText("Name three winter vegetables");
  await expect(answers).toHaveCount(1);
  await expect(answers.first()).toContainText("In the conversation");
  await expect(box.getByRole("button", { name: "Ask them" })).toBeDisabled();
  await box.getByRole("combobox", { name: "Models to ask" }).click({ force: true });
  await page.getByRole("option", { name: "bragnan-offline-echo" }).click();
  await page.keyboard.press("Escape");
  await expect(box).toBeVisible();
  await box.getByRole("button", { name: "Ask them" }).click();
  await expect(answers).toHaveCount(2);
  const keep = answers.last().getByRole("button", { name: "Go on with this answer" });
  await expect(keep).toBeEnabled({ timeout: 30_000 });
  await expect(answers.last()).toContainText("winter vegetables");
  await expect(answers.last()).toContainText(/Tokens\s*[1-9]/);
  await page.screenshot({ path: "e2e/.results/compare.png" });
  // It waits beside the conversation until it is kept: the conversation is then back with it, and the arrows go from one
  // to the other.
  await keep.click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(versions).toContainText("2 of 2");
  await page.getByRole("button", { name: "New conversation" }).click();
});

test("interpreter: what one side says is on both, each in its language, and is in no list", async () => {
  await page.getByRole("button", { name: "New conversation" }).click();
  await page.getByRole("button", { name: "Model, deep research, budget…" }).click();
  await page.getByRole("menuitem", { name: "Interpreter" }).click();
  await expect(page).toHaveURL(/\/interpreter$/);
  const box = page.getByTestId("interpreter");
  const mine = box.getByRole("region", { name: "Your side", exact: true });
  const theirs = box.getByRole("region", { name: "The other person’s side", exact: true });
  await expect(mine.getByRole("button", { name: "Speak in English" })).toBeVisible();
  await pick(theirs.getByRole("combobox"), "Polish");
  await expect(theirs.getByRole("button", { name: "Speak in Polish" })).toContainText(/polski/i);
  await box.getByRole("switch", { name: /^Read aloud/ }).uncheck();
  await mine.getByRole("button", { name: "Type in English" }).click();
  await mine.getByRole("textbox", { name: "What to say in English" }).fill("[[say]] Dzień dobry");
  await mine.getByRole("button", { name: "Say it" }).click();
  await expect(mine.getByRole("listitem")).toContainText("[[say]] Dzień dobry");
  await expect(theirs.getByRole("listitem")).toHaveText("Dzień dobry", { timeout: 30_000 });
  // The other person answers, in the same talk.
  await theirs.getByRole("button", { name: "Type in Polish" }).click();
  await theirs.getByRole("textbox", { name: "What to say in Polish" }).fill("[[say]] Good morning");
  await theirs.getByRole("button", { name: "Say it" }).click();
  await expect(mine.getByRole("listitem").last()).toHaveText("Good morning", { timeout: 30_000 });
  await page.screenshot({ path: "e2e/.results/interpreter.png" });
  await box.getByRole("button", { name: "Start over" }).click();
  await expect(mine.getByRole("listitem")).toContainText("What is said will be written here.");
  await box.getByRole("switch", { name: /^Read aloud/ }).check();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const kept = await page.request.get("/api/v1/private-requests");
  expect(await kept.text()).not.toContain("Dzie");
  // Its languages are those of the last time.
  await page.goto("/interpreter");
  await expect(theirs.getByRole("button", { name: "Speak in Polish" })).toBeVisible({ timeout: 30_000 });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("talking in real time: Bragnan answers aloud, takes a request on the way, and is paid for", async () => {
  test.setTimeout(120_000);
  const turn = async (on: boolean) => {
    await page.goto("/admin/features");
    const panel = page.getByRole("dialog", { name: "Administration" });
    for (const name of ["Talking in real time", "Showing the camera or the screen while talking"]) {
      await panel.getByRole("searchbox", { name: "Search a feature" }).fill(name);
      const feature = panel.getByRole("listitem").filter({ hasText: name }).first();
      await feature.getByRole("switch").click();
      await expect(feature.getByRole("switch")).toBeChecked({ checked: on });
    }
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
  };
  await turn(true);

  // The service that holds the talk, and its voice.
  await page.goto("/account/voice");
  const card = page.getByRole("region", { name: "Talking in real time" });
  await expect(card.getByRole("combobox", { name: "Voice" })).toBeDisabled();
  await card.getByRole("combobox", { name: "Service" }).click();
  await page.getByRole("option", { name: "Offline test model" }).click();
  await card.getByRole("combobox", { name: "Voice" }).click();
  await page.getByRole("option", { name: "Nova" }).click();
  await page.reload();
  await expect(card.getByRole("combobox", { name: "Voice" })).toContainText("Nova", { timeout: 30_000 });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  await page.getByRole("button", { name: "Model, deep research, budget…" }).click();
  await page.getByRole("menuitem", { name: "Talk in real time" }).click();
  await expect(page).toHaveURL(/\/talk$/);
  const talk = page.getByTestId("talk");
  await expect(talk.getByRole("status")).toHaveText("Ready when you are");
  await talk.getByRole("button", { name: "Start talking" }).click();
  const said = talk.getByRole("log", { name: "What was said" });
  await expect(said).toContainText("Offline test talk: I heard you.", { timeout: 30_000 });
  await expect(talk.getByText(/This talk has cost/)).toBeVisible();
  // What is to be found or done is an ordinary request, whose answer is said.
  await expect(said.getByRole("link", { name: "What is on my list today?" }).first()).toBeVisible({
    timeout: 30_000,
  });
  await expect(said.getByText("Done", { exact: true }).first()).toBeVisible({ timeout: 30_000 });
  await page.screenshot({ path: "e2e/.results/talk.png" });
  // What the camera sees goes with what is said, and is in view as long as it does.
  await page.context().grantPermissions(["notifications", "microphone", "camera"]);
  await talk.getByRole("button", { name: "Show my camera" }).click();
  await expect(talk.getByLabel("What you show")).toBeVisible();
  await expect(said).toContainText("Offline test talk: I see what you show me.", { timeout: 30_000 });
  await page.screenshot({ path: "e2e/.results/talk-camera.png" });
  await talk.getByRole("button", { name: "Stop the camera" }).click();
  await expect(talk.getByLabel("What you show")).toHaveCount(0);
  await talk.getByRole("button", { name: "Turn the microphone off" }).click();
  await expect(talk.getByRole("button", { name: "Turn the microphone on" })).toBeVisible();
  await talk.getByRole("button", { name: "End", exact: true }).click();
  await expect(talk.getByRole("button", { name: "Talk again" })).toBeVisible();
  await expect(talk.getByRole("alert")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  await turn(false);
  await page.getByRole("button", { name: "Model, deep research, budget…" }).click();
  await expect(page.getByRole("menuitem", { name: "Interpreter" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Talk in real time" })).toHaveCount(0);
  await page.keyboard.press("Escape");
});

test("settings proposed: accepted under the answer, filled in for a key, or left as they are", async () => {
  const card = page.getByTestId("proposal");
  await page.getByRole("button", { name: "New conversation" }).click();
  await send(
    'My film is too large. [[tool:propose_setting {"id":"max_upload","values":{"value":2048},"reason":"To send your film"}]]',
  );
  await expect(card).toContainText("To send your film", { timeout: 30_000 });
  await expect(card).toContainText("2048");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  // Following the end of the answer never hides what the decision is about.
  await expect(card.getByText("Largest file", { exact: true })).toBeInViewport();
  await page.screenshot({ path: "e2e/.results/proposal-setting.png" });
  await card.getByRole("button", { name: "Accept", exact: true }).click();
  await expect(card).toContainText("Accepted: Largest file");
  // It is answered for good, and the request can go on.
  await page.reload();
  await expect(card).toContainText("Accepted: Largest file", { timeout: 30_000 });
  await expect(card.getByRole("button", { name: "Go on with my request" })).toBeVisible();

  // A service with a key: its form opens with what was proposed.
  await page.getByRole("button", { name: "New conversation" }).click();
  await send(
    'What is new today? [[tool:propose_setting {"id":"web_search","values":{"service":"tavily"},"reason":"To search the web"}]]',
  );
  await card.getByRole("button", { name: "Open the form" }).click();
  const form = page.getByRole("dialog", { name: "Search on the web" });
  await expect(form.getByRole("combobox")).toContainText("Tavily");
  await page.screenshot({ path: "e2e/.results/proposal-form.png" });
  await form.getByRole("button", { name: "Cancel" }).click();
  await card.getByRole("button", { name: "No, thanks" }).click();
  await expect(card).toContainText("Left as it is");
});

test("tasks: proposals, quick add, editor, subtasks, board, lists and the inbox", async () => {
  // Something the agent adds on its own is only proposed.
  await send(
    'My passport expires soon. [[tool:create_task {"title":"Renew the passport","user_requested":false}]]',
  );
  await did("Proposed the task");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  // The details link to what the agent made: the task opens in its editor.
  await page.getByRole("button", { name: "See everything about this request" }).click();
  await page
    .getByTestId("run-steps")
    .getByRole("button", { name: /^Open the task/ })
    .click();
  const dialog = page.getByRole("dialog");
  const opened = dialog.getByRole("region", { name: "Renew the passport" });
  await expect(opened).toBeVisible();
  await opened.getByRole("button", { name: "Close" }).click();
  await expect(opened).toHaveCount(0);
  const proposals = dialog.getByRole("region", { name: "Proposed by Bragnan" });
  await expect(proposals).toContainText("Renew the passport");
  await page.screenshot({ path: "e2e/.results/tasks-proposal.png" });
  await proposals.getByRole("button", { name: "Accept" }).click();
  await expect(dialog.getByRole("region", { name: "Proposed by Bragnan" })).toHaveCount(0);
  await expect(dialog.getByRole("list", { name: "Tasks" })).toContainText("Renew the passport");

  // Quick add, then the editor.
  await dialog.getByRole("textbox", { name: "New task" }).fill("Book the train");
  await dialog.getByRole("button", { name: "Add", exact: true }).click();
  await dialog.getByRole("button", { name: /^Book the train/ }).click();
  const editor = dialog.getByRole("region", { name: "Book the train" });
  await editor.getByLabel("Priority").click();
  await page.getByRole("option", { name: "High" }).click();
  await pickDate(editor.getByLabel("Due", { exact: true }), "2031-03-12");
  await editor.getByLabel("Repeats").click();
  await page.getByRole("option", { name: "Every month" }).click();
  // A subtask being typed survives saving the task.
  const subtask = editor.getByRole("textbox", { name: "Add a subtask" });
  await subtask.fill("Compare prices");
  const reloaded = page.waitForResponse(
    (r) => r.request().method() === "GET" && /^\/api\/v1\/tasks\/[^/]+$/.test(new URL(r.url()).pathname),
  );
  await editor.getByRole("button", { name: "Save", exact: true }).click();
  await reloaded;
  await expect(dialog.getByRole("list", { name: "Tasks" })).toContainText("Due");
  await expect(dialog.getByRole("list", { name: "Tasks" })).toContainText("High");
  await expect(dialog.getByRole("list", { name: "Tasks" })).toContainText("Every month");
  await expect(subtask).toHaveValue("Compare prices");
  await editor.getByRole("button", { name: "Add", exact: true }).first().click();
  await expect(editor).toContainText("Compare prices");
  await editor.getByRole("button", { name: "Add a reminder" }).click();
  const reminder = page.getByRole("form", { name: "Add a reminder" });
  await pickDate(reminder.getByLabel("Remind me at"), "2031-03-10", "09:00");
  await reminder.getByRole("button", { name: "Add", exact: true }).click();
  await expect(editor.getByRole("button", { name: "Remove the reminder" })).toBeVisible();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/tasks-editor.png", fullPage: true });

  // It changes elsewhere while something is being written here: what is written stays, and both changes are kept.
  await editor.getByLabel("Notes").fill("A window seat");
  const found = await page.request.get("/api/v1/tasks", { params: { place: "all", q: "Book the train" } });
  const train = ((await found.json()) as { id: string; title: string }[]).find(
    (x) => x.title === "Book the train",
  )!;
  const elsewhere = await page.request.patch(`/api/v1/tasks/${train.id}`, {
    headers: { "x-csrf-token": await csrfToken() },
    data: { title: "Book the night train" },
  });
  expect(elsewhere.ok()).toBe(true);
  const kept = dialog.getByRole("region", { name: "Book the night train" });
  await expect(kept.getByText("This has just changed elsewhere")).toBeVisible();
  await expect(kept.getByLabel("Notes")).toHaveValue("A window seat");
  await page.screenshot({ path: "e2e/.results/tasks-changed-elsewhere.png" });
  await kept.getByRole("button", { name: "Save", exact: true }).click();
  await expect(kept.getByText("This has just changed elsewhere")).toHaveCount(0);
  await expect(kept.getByLabel("Title")).toHaveValue("Book the night train");
  await expect(kept.getByLabel("Notes")).toHaveValue("A window seat");
  // With nothing unsaved, what is new is simply there.
  await page.request.patch(`/api/v1/tasks/${train.id}`, {
    headers: { "x-csrf-token": await csrfToken() },
    data: { title: "Book the train" },
  });
  await expect(editor.getByLabel("Title")).toHaveValue("Book the train");
  await editor.getByRole("button", { name: "Close" }).click();

  // Board: move a card to the next column.
  await dialog.getByText("Board", { exact: true }).click();
  const todo = dialog.getByRole("region", { name: "To do" });
  await expect(todo).toContainText("Book the train");
  await todo
    .getByRole("listitem")
    .filter({ hasText: "Book the train" })
    .getByRole("button", { name: "In progress" })
    .click();
  await expect(dialog.getByRole("region", { name: "In progress" })).toContainText("Book the train");
  await page.screenshot({ path: "e2e/.results/tasks-board.png" });

  // Calendar: tasks on their due day; a task opens from there.
  const now = new Date();
  const mid = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-15`;
  await dialog.getByRole("textbox", { name: "New task" }).fill("Pay the rent");
  await dialog.getByRole("button", { name: "Add", exact: true }).click();
  await dialog.getByText("List", { exact: true }).click();
  await dialog.getByRole("button", { name: /^Pay the rent/ }).click();
  const rent = dialog.getByRole("region", { name: "Pay the rent" });
  await pickDate(rent.getByLabel("Due", { exact: true }), mid);
  await rent.getByRole("button", { name: "Save", exact: true }).click();
  await expect(dialog.getByRole("list", { name: "Tasks" })).toContainText("Due");
  await rent.getByRole("button", { name: "Close" }).click();
  await dialog.getByText("Calendar", { exact: true }).click();
  const calendar = dialog.getByRole("table");
  const day15 = calendar.getByRole("list", { name: new RegExp(`\\b15\\b`) });
  await expect(day15.getByRole("button", { name: "Pay the rent" })).toBeVisible();
  await expect(calendar.locator('[aria-current="date"]')).toHaveCount(1);
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/tasks-calendar.png" });
  await day15.getByRole("button", { name: "Pay the rent" }).click();
  await expect(dialog.getByRole("region", { name: "Pay the rent" })).toBeVisible();
  await dialog.getByRole("region", { name: "Pay the rent" }).getByRole("button", { name: "Close" }).click();
  await dialog.getByRole("button", { name: "Next month" }).click();
  await expect(day15.getByRole("button", { name: "Pay the rent" })).toHaveCount(0);
  await dialog.getByRole("button", { name: "This month" }).click();
  await expect(day15.getByRole("button", { name: "Pay the rent" })).toBeVisible();
  await dialog.getByText("List", { exact: true }).click();

  // Lists and labels.
  await dialog.getByLabel("Show", { exact: true }).click();
  await page.getByRole("option", { name: "Manage lists and labels" }).click();
  const manager = page.getByRole("dialog", { name: "Lists, projects and labels" });
  await manager.getByRole("button", { name: "New list" }).click();
  const newList = page.getByRole("form", { name: "New list" });
  await newList.getByRole("textbox", { name: "Name" }).fill("Trip");
  await newList.getByRole("button", { name: "Add", exact: true }).click();
  await expect(manager).toContainText("Trip");
  await manager.getByRole("button", { name: "New label" }).click();
  const newLabel = page.getByRole("form", { name: "New label" });
  await newLabel.getByRole("textbox", { name: "Label" }).fill("Errands");
  await newLabel.getByRole("button", { name: "Add", exact: true }).click();
  await expect(manager).toContainText("Errands");
  // While the form fades out, Escape would still be for it.
  await expect(newLabel).toHaveCount(0);
  await page.screenshot({ path: "e2e/.results/tasks-lists.png" });
  await page.keyboard.press("Escape");
  await expect(manager).toHaveCount(0);
  // One more is made from the task it is for, with the name searched in the list.
  await dialog.getByRole("button", { name: /^Pay the rent/ }).click();
  await rent.getByLabel("Labels").press("ArrowDown");
  await page.getByRole("option", { name: "New label…" }).click();
  const fromTask = page.getByRole("form", { name: "New label" });
  await fromTask.getByRole("textbox", { name: "Label" }).fill("Home");
  await fromTask.getByRole("button", { name: "Add", exact: true }).click();
  await expect(fromTask).toHaveCount(0);
  await rent.getByRole("button", { name: "Save", exact: true }).click();
  await expect(dialog.getByRole("list", { name: "Tasks" })).toContainText("Home");
  await rent.getByRole("button", { name: "Close" }).click();
  await page.keyboard.press("Escape");
  // Closing Tasks comes back to the details of the request it was opened from.
  await expect(page.getByRole("dialog", { name: "This request" })).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // The inbox opens from the header.
  await page.getByRole("button", { name: /^Notifications/ }).click();
  await expect(page.getByRole("heading", { name: "Inbox" })).toBeVisible();
  // The approval asked in the tools story notified: it is filed under its subject.
  await expect(page.getByRole("list", { name: "Subjects" })).toContainText("Waiting for you");
  await expect(page.getByRole("list", { name: "Subjects" })).toContainText("Your approval is needed");
  await page.waitForTimeout(300); // let the popover finish its transition
  await page.screenshot({ path: "e2e/.results/inbox.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("heading", { name: "Inbox" })).toHaveCount(0);
});

test("tasks left to Bragnan: done by itself, read, then marked done by the person", async () => {
  // It begins at the worker's next minute tick, and its end is seen at the one after.
  test.setTimeout(300_000);
  await page.goto("/tasks");
  const dialog = page.getByRole("dialog", { name: "Tasks" });
  await dialog.getByRole("textbox", { name: "New task" }).fill("Compare two bikes");
  await dialog.getByRole("button", { name: "Add", exact: true }).click();
  await dialog.getByRole("button", { name: /^Compare two bikes/ }).click();
  const editor = dialog.getByRole("region", { name: "Compare two bikes" });
  await editor.getByRole("switch", { name: "Leave it to Bragnan" }).click();
  const when = editor.getByLabel("When it begins");
  await when.click();
  await expect(page.getByRole("option", { name: /^On the day it is due/ })).toHaveAttribute(
    "data-combobox-disabled",
    "true",
  );
  await page.getByRole("option", { name: /^As soon as possible/ }).click();
  await editor.getByRole("button", { name: "Save", exact: true }).click();
  const work = editor.getByTestId("task-work");
  await expect(work).toContainText("Bragnan will do it");
  await expect(when).toBeVisible();
  const found = await (await still()).include('[role="dialog"]').analyze();
  expect(
    found.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => v.id),
  ).toEqual([]);
  await work.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/task-left.png" });

  await expect(work).toContainText("To read", { timeout: 200_000 });
  // It is not done before the person says so.
  await expect(dialog.getByRole("checkbox", { name: "Mark “Compare two bikes” as done" })).not.toBeChecked();
  await work.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/task-to-read.png" });
  await work.getByRole("button", { name: "Read the result" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByText("Compare two bikes").first()).toBeVisible();

  await page.goBack();
  await work.getByRole("button", { name: "Mark as done" }).click();
  await expect(work).toHaveCount(0);
  await editor.getByRole("button", { name: "Delete", exact: true }).click();
  await confirmWith("Delete");
  await expect(editor).toHaveCount(0);
  await page.keyboard.press("Escape");

  // Each person can keep it a mark.
  await page.goto("/account/agent");
  const card = page.getByRole("region", { name: "Tasks left to Bragnan" });
  await expect(card.getByRole("switch")).toBeChecked();
  await card.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/tasks-alone.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();
});

test("goals: one given, kept at turn after turn, and reached when the check says so", async () => {
  // Each turn begins at the worker's next minute tick.
  test.setTimeout(300_000);
  await withoutCues("/api/v1/goals");
  await page.goto("/tasks/goals");
  const dialog = page.getByRole("dialog", { name: "Tasks" });
  await expect(dialog).toContainText("No goal yet.");
  await dialog.getByRole("button", { name: "New goal" }).click();
  const form = page.getByRole("dialog", { name: "New goal" });
  const verdict = JSON.stringify({
    verdict: "reached",
    note: "The table has the three bikes and their prices.",
  });
  await form
    .getByRole("textbox", { name: "What do you want to reach?" })
    .fill(`Compare three bikes for the way to work [[say]] ${verdict}`);
  await form
    .getByRole("textbox", { name: "How will it be known that it is reached?" })
    .fill("A table has the three bikes, each with its price");
  await form.getByRole("textbox", { name: "Turns at most" }).fill("3");
  await form.getByRole("button", { name: "Begin" }).click();
  await expect(form).toHaveCount(0);
  const goal = dialog.getByTestId("goal");
  await expect(goal).toContainText("Compare three bikes for the way to work");
  await expect(goal).toContainText("Turn 1 of 3", { timeout: 100_000 });
  await expect(goal).toContainText("Reached", { timeout: 150_000 });
  await expect(goal).toContainText("The table has the three bikes and their prices.", { timeout: 150_000 });
  const found = await (await still()).include('[role="dialog"]').analyze();
  expect(
    found.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => v.id),
  ).toEqual([]);
  await page.screenshot({ path: "e2e/.results/goal-reached.png" });

  // Under its answer, the goal is said too.
  await goal.getByRole("button", { name: "Open the conversation" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const line = page.getByTestId("goal-line");
  await expect(line).toContainText("Turn 1 of 3");
  await expect(line).toContainText("Reached");
  await page.screenshot({ path: "e2e/.results/goal-line.png" });
  await line.getByRole("button", { name: "All goals" }).click();
  await goal.getByRole("button", { name: "Delete" }).click();
  await confirmWith("Delete");
  await expect(dialog).toContainText("No goal yet.");
  await page.unrouteAll({ behavior: "wait" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("notifications: channels, outgoing email, a test that tells the truth and where it leads", async () => {
  await openAccount("My Bragnan");
  const dialog = page.getByRole("dialog");
  await openSection(dialog, "Notifications");
  // Headless browsers may not offer Web Push at all: any explained state is fine here.
  await expect(dialog.getByRole("region", { name: "This browser" })).toContainText(
    /Notifications are (off|blocked)|cannot receive notifications/,
  );
  // Nothing is on: a test is not possible, and says why instead of claiming it was sent.
  const attempt = dialog.getByRole("region", { name: "Do they arrive?" });
  await expect(attempt.getByRole("button", { name: "Send a test" })).toBeDisabled();
  await attempt.locator("[data-disabled-reason]").hover();
  await expect(page.getByRole("tooltip")).toContainText("notifications are off everywhere");

  const channels = dialog.getByRole("region", { name: "Where notifications go" });
  // These settings are personal, and email goes to the address of the account.
  await expect(channels).toContainText(`yours alone. The inbox keeps every notification`);
  await expect(channels).toContainText(email);
  // By the keyboard: a switch without words beside it is drawn over its own box.
  await channels.getByRole("switch", { name: "Assigned to you · Push" }).press("Space");
  const quiet = dialog.getByRole("region", { name: "Quiet hours" });
  await quiet.getByRole("switch", { name: "Use quiet hours" }).click();
  await typeTime(quiet.getByRole("group", { name: "From" }), "21:30");
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText("Saved", { exact: true }).first()).toBeVisible();

  // Nothing to send email from yet: the switch and the digest are off, and an administrator sets it up.
  await expect(channels.getByRole("switch", { name: /^Email/ })).toBeDisabled();
  await expect(dialog.getByRole("switch", { name: "Send a daily digest" })).toBeDisabled();
  await channels.getByRole("button", { name: "Set up outgoing email" }).click();
  const outgoing = page.getByRole("region", { name: "Outgoing email" });
  await expect(outgoing).toContainText("No account yet");
  await outgoing.getByRole("button", { name: "Set up" }).click();
  const form = page.getByRole("dialog", { name: "Outgoing email" });
  await form.getByLabel("Sender address").fill("bragnan@example.test");
  // The development stack's test mail server takes messages without a sign-in.
  await form.getByLabel("User name").fill("");
  await form.getByLabel("Server").fill("127.0.0.1");
  await form.getByLabel("Port").fill("1");
  await form.getByRole("combobox", { name: "Security" }).click();
  await page.getByRole("option", { name: "None (local network)" }).click();
  // The server is checked before anything is saved.
  await form.getByRole("button", { name: "Check and save" }).click();
  await expect(form.getByRole("alert")).toBeVisible();
  await form.getByLabel("Port").fill(process.env.MAIL_SMTP_PORT ?? "53025");
  await form.getByRole("button", { name: "Check and save" }).click();
  await expect(form).toHaveCount(0);
  await expect(outgoing).toContainText("bragnan@example.test");
  await outgoing.getByRole("button", { name: "Send a test" }).click();
  await expect(outgoing.getByRole("status")).toContainText(`Sent to ${email}.`, { timeout: 20_000 });
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/settings-outgoing-email.png", fullPage: true });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Email can now be turned on; the test says what became of it, and works again at once.
  await openAccount("My Bragnan");
  await openSection(dialog, "Notifications");
  // The page may first show what it knew before the email account was set: wait for the switch.
  // A click on the hidden input itself: messages at the bottom right may lie over it.
  const emailSwitch = channels.getByRole("switch", { name: "Email", exact: true });
  await expect(emailSwitch).toBeEnabled();
  await emailSwitch.dispatchEvent("click");
  await expect(emailSwitch).toBeChecked();
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  const testButton = attempt.getByRole("button", { name: "Send a test" });
  await expect(testButton).toBeEnabled();
  for (let i = 0; i < 2; i++) {
    await testButton.click();
    await expect(attempt.getByRole("status")).toContainText(`Sent to ${email}.`, { timeout: 20_000 });
  }
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/settings-notifications.png", fullPage: true });
  const inbox = `http://127.0.0.1:${process.env.MAIL_API_PORT ?? "53080"}/api/user/${email}/messages`;
  await expect
    .poll(async () => ((await (await fetch(inbox)).json()) as unknown[]).length)
    .toBeGreaterThanOrEqual(3);

  // The test notification is in the inbox too and leads back here.
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.getByRole("button", { name: /^Notifications/ }).click();
  // Filed under a subject of its own: the inbox lists subjects, each with its unread count. The
  // test went out several times, so the subject holds several.
  const other = page.getByRole("button", { name: "Open Other" });
  await expect(other).toContainText("Test notification", { timeout: 35_000 });
  await other.click();
  await expect(page.getByText("Notifications reach you here.").first()).toBeVisible();
  await page
    .getByRole("button", { name: /Test notification/ })
    .first()
    .click();
  await expect(dialog.getByRole("tab", { name: "Notifications", selected: true })).toBeVisible();
  // The saved settings are still there.
  const from = dialog.getByRole("group", { name: "From" });
  await expect(from.getByRole("spinbutton", { name: "hour" })).toHaveValue("09");
  await expect(from.getByRole("spinbutton", { name: "minute" })).toHaveValue("30");
  await expect(from.locator("[data-am-pm]")).toHaveValue("PM");

  // The next stories run without email.
  await emailSwitch.dispatchEvent("click");
  await expect(emailSwitch).not.toBeChecked();
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await expect(testButton).toBeDisabled();
  await page.keyboard.press("Escape");
  await openAccount("Administration");
  await openSection(page, "Outgoing email");
  await outgoing.getByRole("button", { name: "Remove" }).click();
  await confirmWith("Remove");
  await expect(outgoing).toContainText("No account yet");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("inbox: one subject per source, how each reaches you, and a reminder set in one form", async () => {
  await page.getByRole("button", { name: /^Notifications/ }).click();
  await expect(page.getByRole("heading", { name: "Inbox" })).toBeVisible();

  // A reminder, set from the inbox: it gets its subject right away, with what is coming.
  await page.getByRole("button", { name: "New reminder" }).first().click();
  const form = page.getByRole("form", { name: "New reminder" });
  await form.getByRole("textbox", { name: "Remind me to" }).fill("Call the bank");
  await form.getByRole("combobox", { name: "Repeat" }).click();
  await page.getByRole("option", { name: "Every weekday" }).click();
  await form.getByRole("button", { name: "Set the reminder" }).click();
  await expect(page.getByText("Reminder set.")).toBeVisible();
  await expect(form).toHaveCount(0);
  await page.getByRole("button", { name: "Open Reminders" }).click();
  const coming = page.getByRole("region", { name: "Coming reminders" });
  await expect(coming).toContainText("Call the bank");
  await expect(coming).toContainText("Every weekday");

  // Each subject chooses how its messages arrive: a daily digest at a chosen hour.
  await page.getByText("Daily digest", { exact: true }).click();
  await expect(page.getByText(/^One message a day at 18:00/)).toBeVisible();
  await pick(page.getByRole("combobox", { name: "Time of the digest" }), "08:00");
  await expect(page.getByText(/^One message a day at 08:00/)).toBeVisible();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/inbox-subject.png" });
  await page.getByRole("button", { name: "All subjects" }).click();
  await expect(page.getByRole("img", { name: /^One message a day at 08:00/ })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/inbox-subjects.png" });

  // Cancelled from the same place.
  await page.getByRole("button", { name: "Open Reminders" }).click();
  await coming.getByRole("button", { name: "Cancel the reminder Call the bank" }).click();
  await confirmWith("Cancel this reminder");
  await expect(coming).toContainText("No coming reminder.");
  // The bell closes the inbox again.
  await page.getByRole("button", { name: /^Notifications/ }).click();
  await expect(page.getByRole("heading", { name: "Reminders" })).toHaveCount(0);
});

test("automations: a scheduled request by hand, with its preview, a manual run and a webhook secret", async () => {
  // The manual run waits for the worker's next minute tick.
  test.setTimeout(180_000);
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await openMenuItem("Automations");
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("No automation yet.", { exact: false })).toBeVisible();

  // A weekly review: the simple builder, a dry run, then save.
  await dialog.getByRole("button", { name: "Scheduled request" }).click();
  await dialog.getByLabel("Name").fill("Weekly review");
  await dialog.getByRole("combobox", { name: "Frequency" }).click();
  await page.getByRole("option", { name: "Every week" }).click();
  await dialog.getByText("Thu", { exact: true }).click();
  await dialog.getByLabel("Title").fill("Review the week of {date}");
  await dialog.getByRole("button", { name: "Preview" }).click();
  const preview = dialog.getByRole("alert").filter({ hasText: "Next runs" });
  await expect(preview.getByRole("listitem")).toHaveCount(5);
  await expect(preview).toContainText("First task: “Review the week of 20");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/automations-editor.png", fullPage: true });
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  await expect(dialog.getByRole("region", { name: "Run history" })).toContainText("No run yet.");
  await dialog.getByRole("button", { name: "Back to the list" }).click();
  const list = dialog.getByRole("list", { name: "Your automations" });
  await expect(list).toContainText("Every week on Mon, Thu at 09:00");

  // By hand: a notification, run now; the worker carries it out.
  await dialog.getByRole("button", { name: "Scheduled request" }).click();
  await dialog.getByLabel("Name").fill("Water the plants");
  await dialog
    .locator("label")
    .filter({ hasText: /^By hand$/ })
    .click();
  await dialog
    .locator("label")
    .filter({ hasText: /^Notify me$/ })
    .click();
  await dialog.getByLabel("Title").fill("Time to water the plants");
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  await dialog.getByRole("button", { name: "Back to the list" }).click();
  await list.getByRole("button", { name: "Run Water the plants now" }).click();
  await expect(page.getByText("Run queued.")).toBeVisible();
  await list.getByRole("button", { name: /^Water the plants/ }).click();
  const history = dialog.getByRole("region", { name: "Run history" });
  await expect(history.getByText("Done")).toBeVisible({ timeout: 120_000 });
  await expect(history).toContainText("You");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/automations-history.png", fullPage: true });
  await dialog.getByRole("button", { name: "Back to the list" }).click();

  // A webhook: the secret is shown once, then only its existence.
  await dialog.getByRole("button", { name: "Scheduled request" }).click();
  await dialog.getByLabel("Name").fill("Inbound orders");
  await dialog
    .locator("label")
    .filter({ hasText: /^Webhook$/ })
    .click();
  await dialog
    .locator("label")
    .filter({ hasText: /^Notify me$/ })
    .click();
  await dialog.getByLabel("Title").fill("A new order arrived");
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  await expect(dialog.getByText("No secret yet: calls are refused.")).toBeVisible();
  await dialog.getByLabel("Which service calls?").click();
  await page.getByRole("option", { name: /^A program of yours/ }).click();
  await dialog.getByRole("button", { name: "Create the secret" }).click();
  await expect(dialog.getByText("Copy it now: it will not be shown again")).toBeVisible();
  await expect(dialog.locator("code").filter({ hasText: /^whsec_/ })).toBeVisible();
  await expect(
    dialog
      .locator("code")
      .filter({ hasText: /\/api\/v1\/hooks\// })
      .first(),
  ).toBeVisible();
  // Tried without waiting for the service: it is in the last calls.
  await dialog.getByRole("button", { name: "Try it" }).click();
  await expect(
    dialog.getByRole("list", { name: "Last calls" }).getByText("Test", { exact: true }),
  ).toBeVisible();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/automations-webhook.png", fullPage: true });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // The tasks calendar shows planned runs; next month has its Mondays and Thursdays.
  await openMenuItem("Tasks");
  const tasks = page.getByRole("dialog");
  await tasks.getByText("Calendar", { exact: true }).click();
  await tasks.getByRole("button", { name: "Next month" }).click();
  const planned = tasks
    .getByRole("table")
    .getByRole("button", { name: /^Automation: Weekly review at 09:00/ });
  await expect(planned.first()).toBeVisible();
  expect(await planned.count()).toBeGreaterThanOrEqual(8);
  await expect(
    tasks.getByRole("table").getByRole("button", { name: /Water the plants|Inbound orders/ }),
  ).toHaveCount(0);
  await planned.first().click();
  await expect(page.getByRole("dialog").getByRole("region", { name: "Run history" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("automations: a change is asked for from its page, in a request that knows which one it is", async () => {
  await openMenuItem("Automations");
  const dialog = page.getByRole("dialog", { name: "Automations" });
  await dialog
    .getByRole("list", { name: "Your automations" })
    .getByRole("button", { name: /^Weekly review/ })
    .click();
  await dialog.getByTestId("automation-ask").getByRole("button", { name: "Ask for a change" }).click();
  await expect(page).toHaveURL(/\/automations\/[0-9a-f-]{36}\/ask$/);
  const ask = page.getByRole("dialog", { name: "What should change in “Weekly review”?" });
  await expect(ask.getByRole("list", { name: "What is asked most often" })).toContainText("Less often");
  await expect(ask.getByRole("list", { name: "What is asked most often" })).not.toContainText("Repair it");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/automations-ask.png" });
  const asked = page.waitForRequest((r) => r.method() === "POST" && r.url().endsWith("/ask"));
  await ask.getByRole("button", { name: /^Less often/ }).click();
  expect((await asked).postDataJSON()).toMatchObject({
    text: expect.stringContaining("My automation “Weekly review” runs too often"),
  });
  // An ordinary request, on the main screen.
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByText("My automation “Weekly review” runs too often").first()).toBeVisible();
});

test("time zone: a device elsewhere asks once, then takes the account and what is planned with it", async () => {
  const headers = { "x-csrf-token": await csrfToken() };
  const me = async () => (await (await page.request.get("/api/v1/me")).json()).user as { timezone: string };
  const before = (await me()).timezone;
  const abroad = await page
    .context()
    .browser()!
    .newContext({
      baseURL: new URL(page.url()).origin,
      storageState: await page.context().storageState(),
      timezoneId: "Asia/Tokyo",
    });
  const away = await abroad.newPage();
  await away.goto("/");
  const bubble = away.getByTestId("sphere-speech");
  await expect(bubble).toContainText("This device is on the time of “Tokyo”");
  await away.screenshot({ path: "e2e/.results/time-zone-question.png" });
  const kept = away.waitForResponse(
    (r) => r.request().method() === "PATCH" && r.url().endsWith("/api/v1/me"),
  );
  await bubble.getByRole("button", { name: /^Keep “/ }).click();
  expect((await kept).ok()).toBe(true);
  await expect(bubble).toHaveCount(0);

  // Not asked again; the settings still have the button.
  await away.goto("/account");
  const zone = away.getByTestId("device-zone");
  await expect(zone).toContainText("This device is on the time of “Tokyo”.");
  await expect(away.getByTestId("sphere-speech")).toHaveCount(0);
  await zone.getByRole("button", { name: "Use this device’s time zone" }).click();
  const planned = away.getByRole("dialog", { name: "Move what is planned to the new time zone?" });
  await expect(planned).toContainText("08:00 stays 08:00");
  await away.screenshot({ path: "e2e/.results/time-zone-planned.png" });
  await planned.getByRole("button", { name: "Move them" }).click();
  await expect(planned).toHaveCount(0);
  await expect(away.getByText("The same time as this device.")).toBeVisible();
  expect((await me()).timezone).toBe("Asia/Tokyo");
  const left = async () =>
    (await (await page.request.get("/api/v1/automations/time-zones")).json()).others as {
      timezone: string;
    }[];
  await expect.poll(async () => (await left()).some((o) => o.timezone === before)).toBe(false);
  await abroad.close();

  // Home again, for the stories that follow.
  const back = await page.request.patch("/api/v1/me", { headers, data: { timezone: before } });
  expect(back.ok()).toBe(true);
  const moved = await page.request.post("/api/v1/automations/time-zones", {
    headers,
    data: { from: "Asia/Tokyo" },
  });
  expect((await moved.json()).moved).toBeGreaterThan(0);
  await page.goto("/");
  await expect(page.getByTestId("sphere-speech").filter({ hasText: "time of" })).toHaveCount(0);
});

test("morning brief: set up, sent by hand, found among the automations, then removed", async () => {
  // The brief waits for the worker's next minute tick.
  test.setTimeout(180_000);
  await page.goto("/account/brief");
  const dialog = page.getByRole("dialog", { name: "My Bragnan" });
  const card = dialog.getByRole("region", { name: "Morning brief" });
  await expect(card.getByText("Off", { exact: true })).toBeVisible();
  await expect(card.getByRole("checkbox", { name: "Calendar" })).toBeChecked();
  await expect(card.getByRole("checkbox", { name: "Email" })).not.toBeChecked();
  await card.getByRole("checkbox", { name: "Reminders" }).click();
  await card.getByRole("textbox", { name: "Something more" }).fill("The tide in Brest");
  const found = await (await still()).include('[role="dialog"]').analyze();
  expect(
    found.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => v.id),
  ).toEqual([]);
  await page.screenshot({ path: "e2e/.results/morning-brief.png" });
  await card.getByRole("button", { name: "Turn on" }).click();
  await expect(card.getByText("On", { exact: true })).toBeVisible();
  await expect(card.getByText(/^Next one: /)).toBeVisible();

  // Written now: it asks for what is ticked, and arrives in the inbox.
  await card.getByRole("button", { name: "Send one now" }).click();
  await card.getByRole("button", { name: "See the past ones" }).click();
  const list = page.getByRole("dialog", { name: "Automations" });
  await expect(list.getByRole("region", { name: "Run history" })).toContainText("Done", {
    timeout: 150_000,
  });
  await expect(list.getByRole("textbox", { name: "Something more" })).toHaveValue("The tide in Brest");
  await list.getByRole("button", { name: "Remove" }).click();
  await page.getByRole("dialog", { name: "Are you sure?" }).getByRole("button", { name: "Remove" }).click();
  await expect(list.getByRole("region", { name: "Your automations" })).not.toContainText("Morning brief");
  await page.keyboard.press("Escape");
});

test("automations: New automation opens the chat with ideas to fill in", async () => {
  await openMenuItem("Automations");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "New automation" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const ideas = page.getByTestId("automation-templates");
  await expect(ideas.getByRole("button")).toHaveCount(6);
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/automations-ideas.png" });
  // Picking one fills the composer and selects its first blank, to type over it.
  await ideas.getByRole("button", { name: /^Back in stock/ }).click();
  await expect(ideas).toHaveCount(0);
  const box = page.getByRole("textbox", { name: "Message Bragnan" });
  await expect(box).toHaveValue("Tell me as soon as ___ can be bought.");
  await page.keyboard.type("a PS5 Pro");
  await expect(box).toHaveValue("Tell me as soon as a PS5 Pro can be bought.");
  await box.fill("");
});

test("automations: Bragnan writes a program; the person approves it, runs it and reads its output", async () => {
  test.skip(!process.env.SANDBOX, "needs the code sandbox controller (cargo on the host)");
  // The manual run waits for the worker's next minute tick.
  test.setTimeout(240_000);
  const program = {
    name: "Plants watch",
    trigger: "manual",
    language: "python",
    code: [
      "import json",
      "state = json.load(open('in/state.json'))",
      "n = state.get('runs', 0) + 1",
      "print(f'run {n}: the soil is dry')",
      "json.dump({'state': {'runs': n}, 'end': 'notify', 'title': 'Water the plants'}, open('out/result.json', 'w'))",
    ].join("\n"),
    summary: "Checks the soil sensor and tells you when the plants need water.",
  };
  await send(
    `Tell me when the plants need water [[tool:create_automation_script ${JSON.stringify(program)}]]`,
  );
  // The program waits under the reply: nothing runs before the person approves it.
  const review = page.getByTestId("script-review");
  await expect(review).toContainText("Approve the program of “Plants watch”?", { timeout: 60_000 });
  await expect(review).toContainText("no site (no internet access)");
  await expect(review).toContainText("Not tested");
  await review.getByText("Read the program (Python)").click();
  await expect(review.locator("pre")).toContainText("the soil is dry");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/automations-approval.png" });
  // The arrow of Approve: the next versions too, within this one.
  await review.getByRole("button", { name: "For the next versions too" }).click();
  const longer = page.getByTestId("script-longer");
  await expect(longer).toContainText("The next one asks you again.");
  await page.screenshot({ path: "e2e/.results/automations-approval-longer.png" });
  await longer.getByRole("menuitem", { name: /^Always, for this automation/ }).click();
  await expect(
    page.getByText("Approved. The next versions run without asking you", { exact: false }),
  ).toBeVisible();
  await expect(page.getByText("“Plants watch”: version 1 is approved and runs.")).toBeVisible();

  // The panel shows the approved program; run now, the worker runs it in the sandbox.
  await page.getByRole("button", { name: "Open", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("Program, version 1")).toBeVisible();
  // Taken back on its page.
  const always = dialog.getByRole("switch", { name: "New versions run without asking" });
  await expect(always).toBeChecked();
  // By the keyboard: its window is still sliding in, and a click would fall beside it.
  await always.press("Space");
  await expect(always).not.toBeChecked();
  await dialog.getByRole("button", { name: "Run now" }).click();
  const history = dialog.getByRole("region", { name: "Run history" });
  await expect(history.getByText("Done")).toBeVisible({ timeout: 180_000 });
  await expect(history).toContainText("notified you");
  await history.getByRole("button", { name: "Output" }).click();
  await expect(page.getByRole("dialog").filter({ hasText: "Output of the run" })).toContainText(
    "run 1: the soil is dry",
  );
  await page.keyboard.press("Escape");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/automations-program.png", fullPage: true });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

/** The files and folders on screen, and the places beside them. */
const filesIn = (dialog: Locator) => dialog.getByRole("listbox", { name: "Files" });
const placeIn = (dialog: Locator, name: string) =>
  dialog.getByRole("region", { name: "Places" }).getByRole("button", { name, exact: true }).click();

test("files: folders, uploads with versions, tags, share links, the trash and storage", async () => {
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await openMenuItem("Files");
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("No files here yet.", { exact: false })).toBeVisible();

  // A folder, then two files uploaded into it.
  await dialog.getByRole("button", { name: "New", exact: true }).click();
  await page.getByRole("menuitem", { name: "New folder" }).click();
  await dialog.getByRole("textbox", { name: "Folder name" }).fill("Reports");
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  const list = filesIn(dialog);
  await list.getByRole("option", { name: "Reports" }).dblclick();
  await expect(dialog.getByRole("navigation", { name: "Folder path" })).toContainText("Reports");
  await dialog.locator('input[type="file"]').setInputFiles([
    { name: "q3-notes.txt", mimeType: "text/plain", buffer: Buffer.from("Quarterly numbers, first draft.") },
    {
      name: "chart.png",
      mimeType: "image/png",
      buffer: Buffer.from("89504e470d0a1a0a0000000d49484452", "hex"),
    },
  ]);
  await expect(page.getByText("2 files uploaded")).toBeVisible();
  await expect(list.getByRole("option", { name: /q3-notes\.txt/ })).toBeVisible();

  // Dropped on the list, a file goes into the folder, and not to the message box behind as well.
  await drop(list, { file: "dropped-here.txt" });
  await expect(list.getByRole("option", { name: /dropped-here\.txt/ })).toBeVisible();
  await expect(page.locator('ul[aria-label="Attachments"]')).toHaveCount(0);

  // Details: a text preview, a rename with tags, then a new version.
  await list.getByRole("option", { name: /q3-notes\.txt/ }).dblclick();
  await expect(dialog.getByRole("region", { name: "Preview" })).toContainText(
    "Quarterly numbers, first draft.",
  );
  await dialog.getByRole("textbox", { name: "Name", exact: true }).fill("Q3 notes.txt");
  await dialog.getByLabel("Tags").fill("finance");
  await page.keyboard.press("Enter");
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await expect(dialog.getByRole("heading", { name: "Q3 notes.txt" })).toBeVisible();
  await dialog
    .getByRole("region", { name: "Versions" })
    .locator('input[type="file"]')
    .setInputFiles({
      name: "q3.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("Quarterly numbers, final."),
    });
  await expect(page.getByText("New version uploaded")).toBeVisible();
  const versions = dialog.getByRole("list", { name: "Versions" });
  await expect(versions.getByRole("listitem")).toHaveCount(2);
  await expect(dialog.getByRole("region", { name: "Preview" })).toContainText("Quarterly numbers, final.");

  // A share link: shown once, it downloads (a public route), then it is revoked.
  await dialog.getByRole("button", { name: "Create a link" }).click();
  await page
    .getByRole("form", { name: "Create a link" })
    .getByRole("button", { name: "Create a link" })
    .click();
  const shareUrl = dialog.getByLabel("Share link", { exact: true });
  await expect(shareUrl).toBeVisible();
  const url = await shareUrl.textContent();
  expect(url).toContain("/api/v1/share/bfl_");
  const shared = await page.request.fetch(url ?? "");
  expect(shared.status()).toBe(200);
  expect(await shared.text()).toBe("Quarterly numbers, final.");
  expect(shared.headers()["content-disposition"]).toContain("attachment");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/files-details.png", fullPage: true });
  await dialog.getByRole("button", { name: "Done", exact: true }).click();
  await dialog.getByRole("button", { name: "Revoke this link" }).click();
  await confirmWith("Revoke", "Revoke this link?");
  await expect(dialog.getByRole("list", { name: "Share links" })).toContainText("Revoked");
  expect((await page.request.fetch(url ?? "")).status()).toBe(404);

  // The trash: move, find, restore.
  await dialog.getByRole("button", { name: "Move to trash" }).click();
  await expect(list.getByRole("option", { name: /Q3 notes\.txt/ })).toHaveCount(0);
  await placeIn(dialog, "Trash");
  await list.getByRole("option", { name: /Q3 notes\.txt/ }).click();
  await dialog.getByRole("button", { name: "Restore", exact: true }).click();
  await expect(page.getByText("1 item restored")).toBeVisible();
  await placeIn(dialog, "All files");
  await list.getByRole("option", { name: "Reports" }).dblclick();
  // Back where it was: the restored file is in its folder again.
  await expect(dialog.getByRole("navigation", { name: "Folder path" })).toContainText("Reports");
  await expect(list.getByRole("option", { name: /Q3 notes\.txt/ })).toBeVisible();
  // Its details say its tags.
  await dialog.getByRole("button", { name: "Show", exact: true }).click();
  await page.getByRole("menuitemradio", { name: "Details" }).click();
  // A choice closes the menu: Escape would close the window.
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(list).toContainText("finance");

  // As on a computer: two chosen, copied with the keyboard, pasted in a folder made there, and one renamed.
  await list.getByRole("option", { name: /Q3 notes\.txt/ }).click();
  await list.getByRole("option", { name: /chart\.png/ }).click({ modifiers: ["ControlOrMeta"] });
  await expect(list.getByRole("option", { selected: true })).toHaveCount(2);
  await page.keyboard.press("ControlOrMeta+c");
  // Escape lets the choice go, and leaves the window open.
  await page.keyboard.press("Escape");
  await expect(list.getByRole("option", { selected: true })).toHaveCount(0);
  await dialog.getByRole("button", { name: "New", exact: true }).click();
  await page.getByRole("menuitem", { name: "New folder" }).click();
  await dialog.getByRole("textbox", { name: "Folder name" }).fill("Copies");
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  await list.getByRole("option", { name: "Copies" }).dblclick();
  await expect(list.getByRole("option")).toHaveCount(0);
  await list.focus();
  await page.keyboard.press("ControlOrMeta+v");
  await expect(list.getByRole("option")).toHaveCount(2);
  await list.getByRole("option", { name: /chart\.png/ }).click();
  await page.keyboard.press("F2");
  await dialog.getByRole("textbox", { name: "Name", exact: true }).fill("drawing.png");
  await page.keyboard.press("Enter");
  await expect(list.getByRole("option", { name: /drawing\.png/ })).toBeVisible();
  // Pasted again, a name that is there is asked about; nothing is done by closing.
  await list.focus();
  await page.keyboard.press("ControlOrMeta+v");
  const taken = page.getByRole("dialog").filter({ hasText: "This name is already there" });
  await expect(taken).toContainText("Q3 notes.txt");
  await page.keyboard.press("Escape");
  await expect(taken).toHaveCount(0);
  await expect(list.getByRole("option")).toHaveCount(2);
  // The folder goes with what is in it, for good: the next stories count the files.
  await dialog.getByRole("button", { name: "Up one folder" }).click();
  await list.getByRole("option", { name: "Copies" }).click();
  await page.keyboard.press("Shift+Delete");
  await confirmWith("Delete for good");
  await expect(list.getByRole("option", { name: "Copies" })).toHaveCount(0);
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/files-list.png", fullPage: true });
  // First what was copied, then the window.
  await list.focus();
  await page.keyboard.press("Escape");
  await expect(dialog.getByRole("button", { name: /^Paste/ })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // My Bragnan → Storage: usage and the local disk in use.
  await openAccount("My Bragnan");
  await openSection(page, "Storage");
  const settings = page.getByRole("dialog");
  await expect(settings.getByRole("region", { name: "Your storage" })).toContainText("used");
  await settings.getByRole("button", { name: "Close" }).first().click();
  await openAccount("Administration");
  await openSection(page, "File storage");
  const backends = settings.getByRole("list", { name: "Where files are stored" });
  await expect(backends).toContainText("This server's disk");
  await expect(backends).toContainText("In use");
  await page.screenshot({ path: "e2e/.results/settings-storage.png", fullPage: true });
  await settings.getByRole("button", { name: "Close" }).first().click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("files: a text file is written, edited as code, and never covers a newer version", async () => {
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await openMenuItem("Files");
  const dialog = page.getByRole("dialog");

  // A new file opens in the editor, with the colours and the line numbers of its kind.
  await dialog.getByRole("button", { name: "New", exact: true }).click();
  await page.getByRole("menuitem", { name: "New text file" }).click();
  await dialog.getByRole("textbox", { name: "Name", exact: true }).fill(".env.demo");
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  const text = dialog.getByRole("textbox", { name: "Text of .env.demo" });
  await expect(text).toBeFocused();
  await expect(page).toHaveURL(/\/files\/[0-9a-f-]{36}\/edit$/);
  const id = /files\/([0-9a-f-]{36})/.exec(page.url())?.[1] ?? "";
  await page.keyboard.type("# Ports\nWEB_PORT=8080\n");
  await expect(dialog.locator(".edit-paint [data-scope]").first()).toBeVisible();
  await expect(dialog.locator(".edit-numbers")).toHaveText("1\n2\n3");
  await expect(dialog.getByRole("status").filter({ hasText: "Not saved yet" })).toBeVisible();

  // The letters people see are the ones of the field, at the same place.
  const [ink, paint] = await Promise.all([
    dialog.locator(".edit-ink").boundingBox(),
    dialog.locator(".edit-paint").boundingBox(),
  ]);
  expect(Math.abs((ink?.x ?? 0) - (paint?.x ?? 9))).toBeLessThan(1);
  expect(Math.abs((ink?.width ?? 0) - (paint?.width ?? 9))).toBeLessThan(1);
  expect(Math.abs((ink?.height ?? 0) - (paint?.height ?? 9))).toBeLessThan(1);

  // A reload loses nothing; saving makes a version, and what is saved is what was typed.
  await page.reload();
  await expect(text).toHaveValue("# Ports\nWEB_PORT=8080\n");
  await expect(dialog.getByText("What you had not saved here is back.")).toBeVisible();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/files-editor.png", fullPage: true });
  await text.press("ControlOrMeta+s");
  await expect(page.getByText("Saved as version 2")).toBeVisible();
  const content = () => page.request.get(`/api/v1/files/${id}/content`).then((r) => r.text());
  expect(await content()).toBe("# Ports\nWEB_PORT=8080\n");

  // Tab indents, the browser's own undo takes it back, and Escape gives Tab to the page.
  await text.press("ControlOrMeta+Home");
  await text.press("Tab");
  await expect(text).toHaveValue("  # Ports\nWEB_PORT=8080\n");
  await text.press("ControlOrMeta+z");
  await expect(text).toHaveValue("# Ports\nWEB_PORT=8080\n");
  await text.press("Escape");
  await expect(dialog).toBeVisible();
  await text.press("Tab");
  await expect(text).not.toBeFocused();

  // Someone else saves meanwhile: nothing is covered, and both versions stay.
  const csrf = (await page.context().cookies()).find((c) => c.name === "bragnan_csrf")?.value ?? "";
  const other = await page.request.post(`/api/v1/files/upload?name=.env.demo&replace=${id}`, {
    headers: { "content-type": "application/octet-stream", "x-csrf-token": csrf },
    data: Buffer.from("WEB_PORT=9090\n"),
  });
  expect(other.status()).toBe(201);
  await text.fill("WEB_PORT=8081\n");
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await expect(dialog.getByText("This file has changed since you opened it")).toBeVisible();
  expect(await content()).toBe("WEB_PORT=9090\n");
  await dialog.getByRole("button", { name: "Save mine anyway" }).click();
  await expect(page.getByText("Saved as version 4")).toBeVisible();
  expect(await content()).toBe("WEB_PORT=8081\n");
  await dialog.getByRole("button", { name: "Back to the file" }).click();
  await expect(dialog.getByRole("list", { name: "Versions" }).getByRole("listitem")).toHaveCount(4);
  await expect(dialog.getByRole("region", { name: "Preview" })).toContainText("WEB_PORT=8081");

  // The next stories count the files: this one leaves none.
  const headers = { "x-csrf-token": csrf };
  expect((await page.request.delete(`/api/v1/files/${id}`, { headers })).ok()).toBe(true);
  expect((await page.request.delete(`/api/v1/files/${id}/forever`, { headers })).status()).toBe(204);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("files: notes name each other, and people comment beside them", async () => {
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const csrf = (await page.context().cookies()).find((c) => c.name === "bragnan_csrf")?.value ?? "";
  const headers = { "x-csrf-token": csrf };
  const upload = async (name: string, text: string) => {
    const res = await page.request.post(`/api/v1/files/upload?name=${encodeURIComponent(name)}`, {
      headers: { ...headers, "content-type": "application/octet-stream" },
      data: Buffer.from(text),
    });
    expect(res.status()).toBe(201);
    return ((await res.json()) as { id: string }).id;
  };
  const budget = await upload("Lisbon budget.md", "# Lisbon budget\n\n300 euros for two, meals included.\n");
  const trip = await upload(
    "Trip to Lisbon.md",
    "# Trip to Lisbon\n\nWe leave on **Friday the 4th**, back on Sunday evening.\n\n- [[Places to see]]\n",
  );

  // Names are offered after two brackets, and the one chosen is written.
  await page.goto(`/files/${trip}/edit`);
  const dialog = page.getByRole("dialog");
  const text = dialog.getByRole("textbox", { name: "Text of Trip to Lisbon.md" });
  await expect(text).toHaveValue(/Places to see/);
  await text.press("ControlOrMeta+End");
  await page.keyboard.type("- What it costs: [[lisb");
  const offered = page.getByRole("listbox", { name: "Files to link" });
  await expect(offered.getByRole("option", { name: "Lisbon budget" })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/notes-offered.png" });
  await page.keyboard.press("Enter");
  await expect(text).toHaveValue(/- What it costs: \[\[Lisbon budget\]\]$/);
  await expect(offered).toHaveCount(0);
  await text.press("ControlOrMeta+s");
  await expect(page.getByText("Saved as version 2")).toBeVisible();
  await dialog.getByRole("button", { name: "Back to the file" }).click();

  // The name is a link, and the file it leads to knows who names it.
  const preview = dialog.getByRole("region", { name: "Preview" });
  await preview.getByText("Lisbon budget", { exact: true }).click();
  await expect(page).toHaveURL(new RegExp(`/files/${budget}`));
  const from = dialog.getByRole("region", { name: "Named by" });
  await from.getByRole("button", { name: /Trip to Lisbon/ }).click();
  await expect(page).toHaveURL(new RegExp(`/files/${trip}`));

  // A name without a file is asked about, then made.
  await dialog.getByRole("button", { name: "Create Places to see" }).click();
  await confirmWith("Create it", "Create “Places to see”?");
  await expect(page).toHaveURL(/\/files\/[0-9a-f-]{36}\/edit$/);
  const places = /files\/([0-9a-f-]{36})/.exec(page.url())?.[1] ?? "";
  expect(places).not.toBe(trip);
  await page.goto(`/files/${trip}`);
  await expect(
    dialog.getByRole("region", { name: "This note names" }).getByRole("button", { name: /^Places to see/ }),
  ).toBeVisible();

  // The words selected in the file are those the comment is about.
  await preview.getByText("Friday the 4th").dblclick();
  await dialog.getByRole("button", { name: "Comment these words" }).click();
  const yours = dialog.getByRole("textbox", { name: "Your comment" });
  await expect(yours).toBeFocused();
  await page.keyboard.type("The train of Thursday evening is cheaper.");
  await dialog.getByRole("button", { name: "Comment", exact: true }).click();
  const comments = dialog.getByRole("list", { name: "Comments", exact: true });
  await expect(comments).toContainText("The train of Thursday evening is cheaper.");
  await expect(comments.getByTitle("Show these words in the file")).toBeVisible();
  await expect(yours).toHaveValue("");
  await comments.getByRole("button", { name: "Answer", exact: true }).click();
  await comments.getByRole("textbox", { name: "Your answer" }).fill("Then Thursday it is.");
  await comments
    .getByRole("form", { name: "Your answer" })
    .getByRole("button", { name: "Answer", exact: true })
    .click();
  await expect(comments).toContainText("Then Thursday it is.");
  await comments.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/notes-comments.png" });

  // Settled, it leaves the list and can be seen again; deleted, it takes its answers with it.
  await comments.getByRole("button", { name: "Mark as settled" }).click();
  await expect(dialog.getByText("No open comment.")).toBeVisible();
  await dialog.getByRole("button", { name: "Show 1 settled" }).click();
  await expect(comments).toContainText("Settled");
  await comments.getByRole("button", { name: "Delete this comment" }).first().click();
  await confirmWith("Delete", "Delete this comment?");
  await expect(dialog.getByText("No open comment.")).toBeVisible();

  // The next stories count the files: this one leaves none.
  await page.goto("/");
  for (const id of [trip, budget, places]) {
    expect((await page.request.delete(`/api/v1/files/${id}`, { headers })).ok()).toBe(true);
    expect((await page.request.delete(`/api/v1/files/${id}/forever`, { headers })).status()).toBe(204);
  }
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

/**
 * A minimal S3-compatible bucket in memory (signatures are verified by the storage crate's own
 * tests). The API reaches it on 127.0.0.1: the test browser shares the host network.
 */
async function fakeBucket(): Promise<{ endpoint: string; objects: Map<string, Buffer>; close: () => void }> {
  const objects = new Map<string, Buffer>();
  const server = createServer((req, res) => {
    const key = decodeURIComponent((req.url ?? "/").split("?")[0] ?? "/");
    const chunks: Buffer[] = [];
    req.on("data", (c: Buffer) => chunks.push(c));
    req.on("end", () => {
      const found = objects.get(key);
      if (req.method === "PUT") {
        objects.set(key, Buffer.concat(chunks));
        res.writeHead(200).end();
      } else if (req.method === "GET" || req.method === "HEAD") {
        if (!found) res.writeHead(404).end();
        else if (req.method === "HEAD") res.writeHead(200, { "content-length": found.length }).end();
        else res.writeHead(200, { "content-length": found.length }).end(found);
      } else if (req.method === "DELETE") {
        objects.delete(key);
        res.writeHead(204).end();
      } else res.writeHead(400).end();
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  return { endpoint: `http://127.0.0.1:${port}`, objects, close: () => server.close() };
}

test("tables: a CSV file becomes a table, and the same file again adds nothing twice", async () => {
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await openMenuItem("Tables");
  const dialog = page.getByRole("dialog").first();
  const csv = (rows: string[]) => ({
    name: "applications.csv",
    mimeType: "text/csv",
    buffer: Buffer.from(["Company;Sent on;Status;Contact", ...rows].join("\n")),
  });
  const sent = [
    "Northwind;2026-11-03;Waiting;jobs@northwind.example",
    "Blue Harbor;2026-11-05;Refused;hello@blueharbor.example",
    "Oak & Pine;2026-11-09;Waiting;team@oakandpine.example",
  ];

  // What each column holds is read from its values, and shown before anything is made.
  await dialog.getByRole("button", { name: "Import a file" }).click();
  const first = page.getByRole("dialog", { name: "Import a table" });
  await first.locator('input[type="file"]').setInputFiles(csv(sent));
  await expect(first.getByRole("textbox", { name: "Name", exact: true }).first()).toHaveValue("applications");
  await expect(first.getByText("For example: Northwind · Blue Harbor · Oak & Pine")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/table-import.png" });
  await first.getByRole("button", { name: "Import 3 rows" }).click();
  await expect(first).toHaveCount(0);

  // The worker writes the rows; the table that is open says when it is done.
  await expect(dialog.getByText("“applications.csv” was imported")).toBeVisible({ timeout: 60_000 });
  await expect(dialog.getByText("3 rows added")).toBeVisible();
  const rows = dialog.getByTestId("table-row");
  await expect(rows).toHaveCount(3);
  await expect(rows.filter({ hasText: "Blue Harbor" })).toContainText("Refused");

  // A newer file, compared by a column: what is there is updated, what is not is added.
  await dialog.getByRole("button", { name: "Everything this table can do" }).click();
  await page.getByRole("menuitem", { name: "Import rows from a file" }).click();
  const again = page.getByRole("dialog", { name: "Import rows into “applications”" });
  await again
    .locator('input[type="file"]')
    .setInputFiles(
      csv([sent[0]!.replace("Waiting", "Refused"), ...sent.slice(1), "Studio Lumen;2026-11-12;Waiting;"]),
    );
  await again.getByRole("combobox", { name: "Rows already there" }).click();
  await page.getByRole("option", { name: "Compare by “Company”" }).click();
  await again.getByRole("button", { name: "Import 4 rows" }).click();
  await expect(again).toHaveCount(0);
  await expect(dialog.getByText("1 row added")).toBeVisible({ timeout: 60_000 });
  await expect(rows).toHaveCount(4);
  await expect(rows.filter({ hasText: "Northwind" })).toContainText("Refused");
  await page.screenshot({ path: "e2e/.results/table-imported.png" });

  // Its address opens it again.
  await page.reload();
  await expect(rows).toHaveCount(4);

  await dialog.getByRole("button", { name: "Everything this table can do" }).click();
  await page.getByRole("menuitem", { name: "Delete this table" }).click();
  await confirmWith("Delete");
  await expect(dialog.getByText("Your first table")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("files: Word, Excel and PowerPoint files are written, shown under the answer and in Files", async () => {
  await page.goto("/");
  const made = page.getByRole("list", { name: "What was created" });
  const sheets = {
    name: "Trip budget",
    sheets: [
      {
        name: "Costs",
        columns: [{ title: "What" }, { title: "Price", format: "money", currency: "€" }],
        rows: [
          ["Train", 88.5],
          ["Hotel", 240],
        ],
        total: "Total",
      },
      { name: "Notes", columns: [{ title: "Note" }], rows: [["Book early"]] },
    ],
  };
  await send(`A budget [[tool:write_office_file ${JSON.stringify(sheets)}]]`);
  // The total is worked out in the file, and shown as money.
  await expect(made.getByRole("cell", { name: /328\.50/ })).toBeVisible({ timeout: 30_000 });
  await made.getByText("Notes", { exact: true }).click();
  await expect(made.getByRole("cell", { name: "Book early" })).toBeVisible();

  const slides = {
    name: "Trip",
    slides: [
      { kind: "cover", title: "Four days in Lyon" },
      { title: "What we see", points: ["The old town", "The two rivers"] },
    ],
  };
  await send(`Slides [[tool:write_office_file ${JSON.stringify(slides)}]]`);
  const deck = page.frameLocator('iframe[title="Preview of Trip.pptx"]');
  await expect(deck.getByText("Four days in Lyon")).toBeVisible({ timeout: 30_000 });
  await expect(deck.getByText("The two rivers")).toBeAttached();

  const letter = { name: "Letter", document: { text: "# To the hotel\n\nWe arrive **late**." } };
  await send(`A letter [[tool:write_office_file ${JSON.stringify(letter)}]]`);
  const page1 = page.frameLocator('iframe[title="Preview of Letter.docx"]');
  await expect(page1.getByText("To the hotel")).toBeVisible({ timeout: 30_000 });

  await made.getByRole("button", { name: "Open the file: Letter.docx" }).click();
  await expect(page.getByRole("heading", { name: "Letter.docx" })).toBeVisible();
  await expect(
    page.getByRole("dialog").frameLocator('iframe[title="Preview of Letter.docx"]').getByText("late"),
  ).toBeVisible({ timeout: 30_000 });
  await page.keyboard.press("Escape");
});

test("composer: attached files go to Files and the agent receives them", async () => {
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.locator('form input[type="file"]').setInputFiles({
    name: "brief.txt",
    mimeType: "text/plain",
    buffer: Buffer.from("Launch on Monday."),
  });
  await expect(page.getByRole("list", { name: "Attachments" })).toContainText("brief.txt");
  await page.getByRole("textbox", { name: "Message Bragnan" }).fill("Summarize this");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(page.getByLabel("Attached files")).toContainText("brief.txt");
  const reply = page.getByTestId("agent-reply");
  // The model got the file named, with its contents as data.
  await expect(reply).toContainText("Attached file: brief.txt", { timeout: 30_000 });
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/composer-attachment.png" });

  // It went with what is sent. Deleted for good, where it is used is said first, and the message keeps its name.
  await openMenuItem("Files");
  const dialog = page.getByRole("dialog");
  const list = filesIn(dialog);
  await list.getByRole("option", { name: "Sent in conversations" }).dblclick();
  // With the right button of the mouse, as on a computer.
  await list.getByRole("option", { name: /brief\.txt/ }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Move to trash" }).click();
  await placeIn(dialog, "Trash");
  await list.getByRole("option", { name: /brief\.txt/ }).click();
  await dialog.getByRole("button", { name: "Delete for good" }).click();
  const sure = page.getByRole("dialog").filter({ hasText: "This cannot be undone." });
  await expect(sure).toContainText("Used in: 1 conversation.");
  // Each place can be opened from there.
  await sure.getByRole("button", { name: "See where" }).click();
  await expect(sure.getByRole("link", { name: /Summarize this/ })).toHaveAttribute("href", /\/requests\//);
  await sure.getByRole("button", { name: "Delete for good" }).click();
  await expect(list.getByRole("option", { name: /brief\.txt/ })).toHaveCount(0);
  await placeIn(dialog, "All files");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByLabel("Attached files").getByTestId("gone-file")).toContainText(
    /brief\.txt\s*Deleted/,
  );
});

/** A paste event carrying what the clipboard holds, as the browser makes one. */
async function paste(clip: { text?: string; png?: string }) {
  await page.getByRole("textbox", { name: "Message Bragnan" }).evaluate((el: HTMLTextAreaElement, c) => {
    const data = new DataTransfer();
    if (c.text) data.setData("text/plain", c.text);
    if (c.png) {
      const bytes = Uint8Array.from(atob(c.png), (x) => x.charCodeAt(0));
      data.items.add(new File([bytes], "image.png", { type: "image/png" }));
    }
    el.focus();
    el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
  }, clip);
}

test("composer: pasted images become thumbnails, seen large and removed after a confirmation", async () => {
  const png =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
  // Two screenshots have the same name and the same size: both stay, each with its number.
  await paste({ png });
  await paste({ png });
  const list = page.getByRole("list", { name: "Attachments" });
  await expect(list.getByRole("listitem")).toHaveCount(2);
  await expect(list.getByRole("img", { name: "Pasted image 1" })).toBeVisible();
  await page.getByRole("button", { name: "View Pasted image 2" }).click();
  const viewer = page.getByRole("dialog", { name: "Pasted image 2" });
  await expect(viewer.getByRole("img", { name: "Pasted image 2" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(viewer).toHaveCount(0);
  // A file nothing can show says so on its button.
  await page.locator('form input[type="file"]').setInputFiles({
    name: "budget.xlsx",
    mimeType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    buffer: Buffer.from("PK"),
  });
  await expect(page.getByRole("button", { name: "View budget.xlsx" })).toBeDisabled();
  for (const name of ["budget.xlsx", "Pasted image 2", "Pasted image 1"]) {
    await page.getByRole("button", { name: `Remove ${name}` }).click();
    const confirm = page.getByRole("dialog", { name: "Remove this attachment?" });
    await expect(confirm).toContainText(name);
    await confirm.getByRole("button", { name: "Remove", exact: true }).click();
    await expect(confirm).toHaveCount(0);
  }
  await expect(list).toHaveCount(0);
});

/** What the browser sends when something is dragged over an element and dropped there; whether the page took it. */
async function drop(on: Locator, what: { file?: string; text?: string }) {
  return on.evaluate((el, w) => {
    const data = new DataTransfer();
    if (w.text) data.setData("text/plain", w.text);
    if (w.file) data.items.add(new File(["Dropped"], w.file, { type: "text/plain" }));
    const send = (type: string) =>
      !el.dispatchEvent(new DragEvent(type, { dataTransfer: data, bubbles: true, cancelable: true }));
    send("dragenter");
    send("dragover");
    return send("drop");
  }, what);
}

test("composer: several files are numbered, as the agent is told", async () => {
  const list = page.getByRole("list", { name: "Attachments" });
  const numbers = (of: Locator) => of.locator("[data-file-number]");
  const picker = page.locator('form input[type="file"]');
  const text = (name: string) => ({ name, mimeType: "text/plain", buffer: Buffer.from(`This is ${name}.`) });
  await picker.setInputFiles(text("north.txt"));
  await expect(list).toContainText("north.txt");
  await expect(numbers(list)).toHaveCount(0);
  await picker.setInputFiles([text("south.txt"), text("east.txt")]);
  await expect(numbers(list)).toHaveCount(3);
  await numbers(list).nth(1).hover();
  await expect(page.getByRole("tooltip")).toContainText("Write “file 2” in your message");
  await page.screenshot({ path: "e2e/.results/composer-numbers.png" });
  // Without the first one, the others are counted again.
  await page.getByRole("button", { name: "Remove north.txt" }).click();
  await page
    .getByRole("dialog", { name: "Remove this attachment?" })
    .getByRole("button", { name: "Remove", exact: true })
    .click();
  await expect(numbers(list)).toHaveCount(2);
  await expect(list.getByRole("listitem").filter({ hasText: "east.txt" })).toContainText("File 2.");

  await page.getByRole("textbox", { name: "Message Bragnan" }).fill("Read file 2");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(numbers(page.getByRole("list", { name: "Attached files" }))).toHaveCount(2);
  const reply = page.getByTestId("agent-reply");
  // The model of the tests repeats only the beginning of what it got.
  await expect(reply).toContainText("Attached file 1 of 2: south.txt", { timeout: 30_000 });
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible();
});

test("composer: a file dropped anywhere is attached, a dropped text is left to the browser", async () => {
  const list = page.getByRole("list", { name: "Attachments" });
  expect(await drop(page.locator("body"), { file: "dropped.txt" })).toBe(true);
  await expect(list.getByRole("listitem")).toHaveCount(1);
  await expect(list).toContainText("dropped.txt");
  const composer = page.getByRole("textbox", { name: "Message Bragnan" });
  expect(await drop(composer, { text: "A few words" })).toBe(false);
  await expect(list.getByRole("listitem")).toHaveCount(1);
  await page.getByRole("button", { name: "Remove dropped.txt" }).click();
  const confirm = page.getByRole("dialog", { name: "Remove this attachment?" });
  await confirm.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(list).toHaveCount(0);
});

test("composer: a long pasted text is an attachment, goes back in the message, or is sent and referred to", async () => {
  const composer = page.getByRole("textbox", { name: "Message Bragnan" });
  const long = "The harbour opens at dawn. ".repeat(200).trim();
  await composer.fill("Before  after");
  await composer.evaluate((el: HTMLTextAreaElement) => el.setSelectionRange(7, 7));
  await paste({ text: long });
  await expect(composer).toHaveValue("Before  after");
  await expect(page.getByRole("list", { name: "Attachments" })).toContainText("Pasted text 1");
  await page.getByRole("button", { name: "Insert Pasted text 1 in the message" }).click();
  await expect(composer).toHaveValue(`Before ${long} after`);
  await expect(page.getByRole("list", { name: "Attachments" })).toHaveCount(0);

  // Too long for a message: it can only stay an attachment, and the button says why.
  await composer.fill("a".repeat(32_001));
  await expect(page.getByText("A message takes 32,000 characters at most: shorten it by 1.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeDisabled();
  await composer.fill("Sum this up");
  await paste({ text: long.repeat(6) });
  await expect(page.getByRole("button", { name: "Insert Pasted text 2 in the message" })).toBeDisabled();

  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(page.getByText("See attachment “Pasted text 2”.").first()).toBeVisible();
  await expect(page.getByLabel("Attached files")).toContainText("Pasted text 2");
  // The model got the file named as the message says, with its contents.
  const reply = page.getByTestId("agent-reply");
  await expect(reply).toContainText("Attached file: Pasted text 2 - ", { timeout: 30_000 });
  await expect(reply).toContainText("Contents of Pasted text 2");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible();
});

test("files: the notes of a recording are asked for from its page", async () => {
  await expect(page.getByRole("dialog")).toHaveCount(0);
  // Two seconds of a note, 8 kHz, one channel.
  const sound = Buffer.alloc(44 + 32_000);
  sound.write("RIFF", 0);
  sound.writeUInt32LE(sound.length - 8, 4);
  sound.write("WAVEfmt ", 8);
  sound.writeUInt32LE(16, 16);
  sound.writeUInt16LE(1, 20);
  sound.writeUInt16LE(1, 22);
  sound.writeUInt32LE(8_000, 24);
  sound.writeUInt32LE(16_000, 28);
  sound.writeUInt16LE(2, 32);
  sound.writeUInt16LE(16, 34);
  sound.write("data", 36);
  sound.writeUInt32LE(sound.length - 44, 40);
  for (let i = 0; i < 16_000; i++)
    sound.writeInt16LE(Math.round(8_000 * Math.sin((i * 440 * Math.PI) / 4_000)), 44 + i * 2);

  await openMenuItem("Files");
  const dialog = page.getByRole("dialog");
  await dialog
    .locator('input[type="file"]')
    .setInputFiles([{ name: "team-meeting.wav", mimeType: "audio/wav", buffer: sound }]);
  const list = filesIn(dialog);
  await list.getByRole("option", { name: /team-meeting\.wav/ }).dblclick();
  await expect(page).toHaveURL(/\/files\/[0-9a-f-]{36}/);
  const id = page.url().match(/[0-9a-f-]{36}/)![0];
  const notes = dialog.getByRole("button", { name: "Make notes" });
  await expect(notes).toBeVisible();
  await page.screenshot({ path: "e2e/.results/recording-notes.png" });

  // The request is written for the person, who completes it and sends it.
  await notes.click();
  await expect(dialog).toHaveCount(0);
  const composer = page.getByRole("textbox", { name: "Message Bragnan" });
  await expect(composer).toHaveValue(/^Make the notes of the recording “team-meeting\.wav” in my Files/);
  await page.screenshot({ path: "e2e/.results/recording-request.png" });
  await composer.fill("");
  // The next stories count the files.
  const headers = { "x-csrf-token": await csrfToken() };
  expect((await page.request.delete(`/api/v1/files/${id}`, { headers })).ok()).toBe(true);
  expect((await page.request.delete(`/api/v1/files/${id}/forever`, { headers })).ok()).toBe(true);
});

test("files: sorting rules preview, suggest, accept and undo", async () => {
  await openMenuItem("Files");
  const dialog = page.getByRole("dialog");
  const list = filesIn(dialog);
  // A photo lands outside any folder.
  await dialog.locator('input[type="file"]').setInputFiles({
    name: "beach.png",
    mimeType: "image/png",
    buffer: Buffer.from("89504e470d0a1a0a0000000d4948445201", "hex"),
  });
  await expect(list.getByRole("option", { name: /beach\.png/ })).toBeVisible();

  // Sorting is opt-in: no rule yet.
  await placeIn(dialog, "Sorting");
  const rules = dialog.getByRole("region", { name: "Sorting rules" });
  await expect(rules).toContainText("No rules yet.");
  await rules.getByRole("button", { name: "New rule" }).click();
  const form = page.getByRole("form", { name: "New rule" });
  await form.getByRole("textbox", { name: "Rule name" }).fill("Photos to Reports");
  await form.getByRole("combobox", { name: "Type" }).click();
  await page.getByRole("option", { name: "Images" }).click();
  await form.getByRole("button", { name: "Put it in" }).click();
  const folders = page.getByRole("dialog", { name: "Choose a folder" });
  await folders.getByRole("option", { name: "Reports" }).click();
  await folders.getByRole("button", { name: "Choose", exact: true }).click();
  await form.getByRole("button", { name: "Preview" }).click();
  await expect(form.getByRole("status")).toContainText("1 file outside folders matches now");
  await expect(form.getByRole("status")).toContainText("beach.png");
  await form.getByRole("button", { name: "Save rule" }).click();
  const rule = rules.getByRole("listitem").filter({ hasText: "Photos to Reports" });
  await expect(rule).toContainText("Images Reports");

  // Suggest mode: running it proposes the move; nothing moves until accepted.
  await rule.getByRole("button", { name: "Sort existing files" }).click();
  await expect(page.getByText("0 files moved, 1 suggestion")).toBeVisible();
  const suggestions = dialog.getByRole("list", { name: "Suggestions" });
  await expect(suggestions).toContainText("Move “beach.png” to Reports");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/files-sorting.png", fullPage: true });
  await suggestions.getByRole("button", { name: "Move", exact: true }).click();
  const history = dialog.getByRole("list", { name: "Recent moves" });
  await expect(history).toContainText("“beach.png” Reports");
  await expect(history).toContainText("Moved");

  // Undo puts it back.
  await history.getByRole("button", { name: "Undo" }).click();
  await expect(history).toContainText("Undone");
  await placeIn(dialog, "All files");
  await expect(list.getByRole("option", { name: /beach\.png/ })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("storage: add a bucket, then move every file there with checks, a switch and cleanup", async () => {
  // The copy waits for the worker's next minute tick.
  test.setTimeout(180_000);
  const bucket = await fakeBucket();
  buckets.push(bucket);
  // The files of the stories above: five, and the long text sent from the composer.
  await openAccount("Administration");
  await openSection(page, "File storage");
  const settings = page.getByRole("dialog");

  // A bucket: added, tested at once.
  await settings.getByRole("button", { name: "Add S3 storage" }).click();
  await settings.getByRole("textbox", { name: "Name", exact: true }).fill("Office bucket");
  await settings.getByLabel("Endpoint URL").fill(bucket.endpoint);
  await settings.getByRole("combobox", { name: "Region" }).click();
  await page.getByRole("textbox", { name: "Search this list" }).fill("test-1");
  await page.getByRole("option", { name: "Use “test-1”" }).click();
  await settings.getByRole("textbox", { name: "Bucket", exact: true }).fill("bragnan");
  await settings.getByLabel("Access key ID").fill("e2e-access");
  await settings.getByLabel("Secret access key").fill("e2e-secret-value");
  await settings.getByRole("switch", { name: /^Path-style addressing/ }).click();
  await settings.getByRole("switch", { name: /^Allow a private network address/ }).click();
  await settings.getByRole("button", { name: "Add and test" }).click();
  const backends = settings.getByRole("list", { name: "Where files are stored" });
  await expect(backends.getByRole("listitem").filter({ hasText: "Office bucket" })).toContainText(
    "Test passed",
  );

  // The wizard: check, copy, switch, then delete the old copies.
  const wizard = settings.getByRole("region", { name: "Move files to another storage" });
  await wizard.getByRole("combobox", { name: "To" }).click();
  await page.getByRole("option", { name: "Office bucket" }).click();
  await wizard.getByRole("button", { name: "Check" }).click();
  // As many as the stories before this one left.
  const status = wizard.getByRole("status");
  await expect(status).toContainText("file versions");
  const versions = Number(/\d+/.exec((await status.textContent()) ?? "")?.[0]);
  expect(versions).toBeGreaterThan(0);
  await wizard.getByRole("button", { name: "Start copying" }).click();
  await confirmWith("Start copying");
  await expect(wizard.getByText("Ready to switch")).toBeVisible({ timeout: 120_000 });
  await expect(wizard).toContainText(`${versions} of ${versions} copied`);
  expect(bucket.objects.size).toBe(versions);
  await page.screenshot({ path: "e2e/.results/storage-migration.png", fullPage: true });
  await wizard.getByRole("button", { name: "Switch now" }).click();
  await confirmWith("Switch now");
  await expect(wizard.getByText("Switched", { exact: true })).toBeVisible();
  await wizard.getByRole("button", { name: "Delete old copies" }).click();
  await confirmWith("Delete old copies");
  await expect(wizard.getByRole("list", { name: "Earlier moves" })).toContainText("Done");
  await expect(backends.getByRole("listitem").filter({ hasText: "Office bucket" })).toContainText("In use");
  await settings.getByRole("button", { name: "Close" }).first().click();

  // Files now come from the bucket.
  await openMenuItem("Files");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("textbox", { name: "Search by name" }).fill("Q3");
  const list = filesIn(dialog);
  await list.getByRole("option", { name: /Q3 notes\.txt/ }).dblclick();
  await expect(dialog.getByRole("region", { name: "Preview" })).toContainText("Quarterly numbers, final.");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("drives: a WebDAV drive is connected, browsed in Files, searched and copied into Bragnan", async () => {
  const address = `http://127.0.0.1:${process.env.WEBDAV_PORT ?? "18100"}/dav/files/ada/`;
  await openAccount("My Bragnan");
  await openSection(page, "Drives");
  const settings = page.getByRole("dialog");
  // A service whose sign-in is not set up is shown, off, with the reason.
  await expect(settings.getByRole("button", { name: "Google Drive" })).toBeDisabled();

  await settings.getByRole("button", { name: "WebDAV or Nextcloud" }).click();
  const form = page.getByRole("form", { name: "WebDAV or Nextcloud" });
  await form.getByRole("textbox", { name: "Name", exact: true }).fill("Home cloud");
  await form.getByRole("textbox", { name: "Address" }).fill(address);
  await form.getByRole("textbox", { name: "User name" }).fill("ada");
  await form.getByLabel("Password", { exact: true }).fill("not-the-password");
  await form.getByRole("switch", { name: /^On a private network/ }).click();
  await form.getByRole("button", { name: "Connect" }).click();
  // Tried before it is saved.
  await expect(form).toContainText("The server refused this user name and password");
  await form.getByLabel("Password", { exact: true }).fill("drive-pass");
  await form.getByRole("button", { name: "Connect" }).click();
  await expect(form).toHaveCount(0);
  const drives = settings.getByRole("list", { name: "Drives" });
  await expect(drives.getByRole("listitem").filter({ hasText: "Home cloud" })).toContainText("Connected");
  expect(await drives.textContent()).not.toContain("drive-pass");

  // Browsed in Files.
  await drives.getByRole("button", { name: "Browse" }).click();
  const files = page.getByRole("dialog");
  const drive = files.getByRole("list", { name: "Home cloud" });
  await expect(drive).toContainText("Welcome.md");
  await drive.getByRole("button", { name: /^Projects/ }).click();
  await expect(drive).toContainText("Garden plan.txt");
  await drive.getByRole("button", { name: "Copy Garden plan.txt into Files" }).click();
  await expect(page.getByText("Copied into Files.")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/drives-browse.png", fullPage: true });

  // Searched by name.
  await files.getByRole("textbox", { name: "Search this drive by name" }).fill("budget");
  await expect(files.getByRole("list", { name: "Home cloud" })).toContainText("Budget.csv");

  // The copy is among Bragnan's files.
  await placeIn(files, "All files");
  await files.getByRole("textbox", { name: "Search by name" }).fill("Garden");
  await expect(filesIn(files)).toContainText("Garden plan.txt");
  // First what was searched, then the window.
  await page.keyboard.press("Escape");
  await expect(files.getByRole("textbox", { name: "Search by name" })).toHaveValue("");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("kept folders: one of a drive is read into the memory, looked at again, then let go", async () => {
  // Its documents are read by the worker, a few at a time.
  test.setTimeout(300_000);
  await page.goto("/memory/documents");
  const dialog = page.getByRole("dialog");
  const card = dialog.getByRole("region", { name: "Folders kept up to date" });
  await card.getByRole("button", { name: "Choose a folder" }).click();
  const choose = page.getByRole("dialog", { name: "Choose a folder" });
  await expect(choose).toContainText("You are at the top of the drive");
  await choose.getByRole("button", { name: "Projects" }).click();
  await expect(choose).toContainText("2 files directly in this folder.");
  await page.screenshot({ path: "e2e/.results/kept-folder-choose.png" });
  await choose.getByRole("button", { name: "Keep “Projects”" }).click();
  await expect(choose).toHaveCount(0);
  const folder = card.getByRole("listitem").filter({ hasText: "Projects" });
  await expect(folder).toContainText("Up to date", { timeout: 200_000 });
  await expect(folder).toContainText("2 documents");
  // Its documents are in the list below too, without opening the page again.
  await expect(dialog.getByText("No documents yet.")).toHaveCount(0);
  const found = await (await still()).include('[role="dialog"]').analyze();
  expect(
    found.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => v.id),
  ).toEqual([]);
  await page.screenshot({ path: "e2e/.results/kept-folder.png" });

  // Let go with what was read there.
  await folder.getByRole("button", { name: "Remove" }).click();
  const remove = page.getByRole("dialog", { name: "Remove a folder" });
  await remove.getByRole("checkbox", { name: "Forget its documents too" }).click();
  await remove.getByRole("button", { name: "Remove" }).click();
  await expect(card).toContainText("No folder yet.");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("activity: find a past run, follow its map and timeline, inspect a step", async () => {
  await openMenuItem("Activity");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("textbox", { name: "Search runs" }).fill("old draft");
  const runs = dialog.getByRole("list", { name: "Runs" });
  await expect(runs.getByRole("button")).toHaveCount(1);
  await expect(runs).toContainText("Delete the old draft");
  await dialog
    .locator("label")
    .filter({ hasText: /^Failed$/ })
    .click();
  await expect(dialog.getByText("No run matches.")).toBeVisible();
  await dialog
    .locator("label")
    .filter({ hasText: /^Done$/ })
    .click();
  await runs.getByRole("button").first().click();
  await expect(dialog.getByRole("heading", { name: /Delete the old draft/ })).toBeVisible();

  const map = dialog.getByRole("group", { name: "Map of the run's steps" });
  const node = map.getByRole("group", { name: /^Delete a task/ });
  await expect(node).toBeVisible();
  await node.click();
  const inspector = dialog.getByRole("region").filter({ hasText: "Step details" });
  await expect(inspector).toContainText("Deleted the task “Old draft”.");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/activity-map.png" });

  await dialog
    .locator("label")
    .filter({ hasText: /^Timeline$/ })
    .click();
  const timeline = dialog.getByRole("list", { name: "Steps, in order" });
  await expect(timeline).toContainText("delete_task");
  await page.screenshot({ path: "e2e/.results/activity-timeline.png" });

  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("vault: a login with a generated password, reveal, copy, one-time code, edit, history and delete", async () => {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await openMenuItem("Vault");
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("Your vault is empty.", { exact: false })).toBeVisible();
  await dialog.getByRole("button", { name: "New", exact: true }).click();
  const form = dialog.getByRole("form", { name: "New item" });
  await form.getByRole("textbox", { name: "Name", exact: true }).fill("Example");
  await form.getByRole("textbox", { name: "Website" }).fill("example.test/login?next=1");
  await form.getByRole("textbox", { name: "Username" }).fill("ada");
  await form.getByRole("button", { name: "Generate a strong password" }).click();
  await expect(form.getByLabel("Password", { exact: true })).toHaveValue(/^.{20}$/);
  // RFC 6238 test key.
  await form.getByRole("textbox", { name: "One-time code key" }).fill("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
  await form.getByRole("button", { name: "Save" }).click();

  await expect(dialog.getByRole("heading", { name: "Example" })).toBeVisible();
  await expect(dialog.getByRole("link", { name: /example\.test\/login/ })).toHaveAttribute(
    "href",
    "https://example.test/login",
  );
  await expect(dialog.getByTestId("vault-field-password")).toHaveText("••••••••");
  await dialog.getByRole("button", { name: "Show", exact: true }).click();
  await expect(dialog.getByTestId("vault-field-username")).toHaveText("ada");
  await expect(dialog.getByTestId("vault-field-password")).toHaveText(/^.{20}$/);
  const password = await dialog.getByTestId("vault-field-password").textContent();
  await dialog.getByRole("button", { name: "Copy Password" }).click();
  await expect(page.getByText("Copied.", { exact: false })).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(password);
  await dialog.getByRole("button", { name: "Show code" }).click();
  await expect(dialog.getByTestId("vault-code")).toHaveText(/^\d{6}$/);
  const history = dialog.getByRole("region", { name: "History" });
  await expect(history).toContainText("Decrypted · copied");
  await expect(history).toContainText("Decrypted · one-time code");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/vault.png" });

  await dialog.getByRole("button", { name: "Edit" }).click();
  const edit = dialog.getByRole("form", { name: "Edit item" });
  await edit.getByRole("textbox", { name: "Name", exact: true }).fill("Example account");
  await edit.getByRole("button", { name: "Save" }).click();
  await expect(dialog.getByRole("heading", { name: "Example account" })).toBeVisible();

  await dialog
    .locator("label")
    .filter({ hasText: /^Codes$/ })
    .click();
  await expect(dialog.getByText("No item matches.")).toBeVisible();
  await dialog.locator("label").filter({ hasText: /^All$/ }).click();
  await dialog.getByRole("textbox", { name: "Search the vault" }).fill("exam");
  await expect(dialog.getByRole("list", { name: "Vault items" }).getByRole("button")).toHaveCount(1);

  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  await dialog.getByRole("button", { name: "Delete" }).click();
  await confirmWith("Delete");
  await expect(dialog.getByText("Pick an item, or add one.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("vault: fields of one's own, and an item made from another", async () => {
  await openMenuItem("Vault");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "New", exact: true }).click();
  const form = dialog.getByRole("form", { name: "New item" });
  await form
    .locator("label")
    .filter({ hasText: /^API key$/ })
    .click();
  await form.getByRole("textbox", { name: "Name", exact: true }).fill("X API");
  const rows = form.getByTestId("vault-extra-row");
  for (const [i, [name, value]] of [
    ["Client ID", "client-1"],
    ["Client secret", "s3cret-value"],
  ].entries()) {
    await form.getByRole("button", { name: "Add a field" }).click();
    await rows.nth(i).getByRole("textbox", { name: "Name", exact: true }).fill(name!);
    await rows.nth(i).getByLabel("Value", { exact: true }).fill(value!);
  }
  await page.screenshot({ path: "e2e/.results/vault-fields-form.png" });
  // The same name twice is said beside the second one.
  await rows.nth(1).getByRole("textbox", { name: "Name", exact: true }).fill("client id");
  await form.getByRole("button", { name: "Save" }).click();
  await expect(rows.nth(1).getByText("Listed twice.")).toBeVisible();
  await rows.nth(1).getByRole("textbox", { name: "Name", exact: true }).fill("Client secret");
  await form.getByRole("button", { name: "Save" }).click();

  await expect(dialog.getByRole("heading", { name: "X API", exact: true })).toBeVisible();
  await expect(dialog.getByText("Client secret", { exact: true })).toBeVisible();
  await expect(dialog.getByText("s3cret-value")).toHaveCount(0);
  await dialog.getByRole("button", { name: "Show", exact: true }).click();
  await expect(dialog.getByText("s3cret-value", { exact: true })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/vault-fields.png" });

  // A copy keeps what is not written again, and the original stays.
  await dialog.getByRole("button", { name: "Duplicate" }).click();
  const copy = dialog.getByRole("form", { name: "New item from “X API”" });
  await expect(copy.getByRole("textbox", { name: "Name", exact: true }).first()).toHaveValue("X API (copy)");
  await copy.getByTestId("vault-extra-row").nth(0).getByLabel("Value", { exact: true }).fill("client-2");
  await page.screenshot({ path: "e2e/.results/vault-copy.png" });
  await copy.getByRole("button", { name: "Save" }).click();
  await expect(dialog.getByRole("heading", { name: "X API (copy)" })).toBeVisible();
  await dialog.getByRole("button", { name: "Show", exact: true }).click();
  await expect(dialog.getByText("client-2", { exact: true })).toBeVisible();
  await expect(dialog.getByText("s3cret-value", { exact: true })).toBeVisible();

  // Nothing is left for the stories that follow.
  for (const name of ["X API (copy)", "X API"]) {
    await dialog.getByRole("list", { name: "Vault items" }).getByRole("button", { name }).first().click();
    await dialog.getByRole("button", { name: "Delete" }).click();
    await confirmWith("Delete");
    await expect(dialog.getByRole("heading", { name, exact: true })).toHaveCount(0);
  }
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("vault: import a LastPass CSV with a preview, then export with the account password", async () => {
  await openMenuItem("Vault");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Import or export" }).click();
  const csv =
    "url,username,password,totp,extra,name,grouping,fav\n" +
    "https://bank.example.test,ada,pw-bank-123,,,Bank,Money,0\n" +
    "https://mail.example.test,ada,pw-mail-456,,,Mail,,0\n" +
    "https://mail.example.test,ada,pw-mail-456,,,Mail,,0\n";
  await dialog.getByRole("button", { name: "Import a file" }).click();
  await dialog.locator('input[type="file"]').setInputFiles({
    name: "lastpass_export.csv",
    mimeType: "text/csv",
    buffer: Buffer.from(csv),
  });
  await expect(dialog.getByText("3 items found in this LastPass (CSV) export.")).toBeVisible();
  const table = dialog.getByRole("table", { name: "Items in the file" });
  await expect(table.getByText("Repeated in the file")).toHaveCount(1);
  // The repeated entry starts unticked.
  await expect(dialog.getByRole("button", { name: "Import 2 items" })).toBeEnabled();
  await expect(dialog.getByText("plain text", { exact: false }).first()).toBeVisible();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/vault-import.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  await dialog.getByRole("button", { name: "Import 2 items" }).click();
  await expect(page.getByText("2 items imported.")).toBeVisible();
  const list = dialog.getByRole("list", { name: "Vault items" });
  await expect(list.getByRole("button", { name: /Bank/ })).toBeVisible();
  await expect(list.getByRole("button", { name: /Mail/ })).toBeVisible();

  // A second look at the same file sees every entry as already there.
  await dialog.getByRole("button", { name: "Import or export" }).click();
  await dialog.getByRole("button", { name: "Import a file" }).click();
  await dialog.locator('input[type="file"]').setInputFiles({
    name: "lastpass_export.csv",
    mimeType: "text/csv",
    buffer: Buffer.from(csv),
  });
  await expect(dialog.getByText("Already in your vault")).toHaveCount(3);
  await expect(dialog.getByRole("button", { name: "Import 0 items" })).toBeDisabled();

  await dialog.getByRole("button", { name: "Cancel" }).click();

  // Live import: a private address the administrator did not allow is refused before any request.
  await dialog.getByRole("button", { name: "Import from a running password manager" }).click();
  const live = page.getByRole("dialog", { name: "Import from a running password manager" });
  await expect(live.getByText("Only public HTTPS addresses can be read.", { exact: false })).toBeVisible();
  await live.getByText("1Password Connect", { exact: true }).click();
  await live.getByRole("textbox", { name: "Address" }).fill("http://10.255.255.1:8080");
  await expect(live.getByRole("button", { name: "Read items" })).toBeDisabled();
  await live.getByLabel("Connect token").fill("token-for-e2e");
  await live.getByRole("button", { name: "Read items" }).click();
  await expect(
    live.getByText("This address is on a private network that is not allowed, or is not HTTPS."),
  ).toBeVisible();

  // Escape closes the form, not the vault behind it.
  await page.keyboard.press("Escape");
  await expect(live).toHaveCount(0);
  await expect(page.getByRole("dialog")).toHaveCount(1);

  await dialog.getByRole("button", { name: "Export", exact: true }).click();
  const pw = dialog.getByLabel("Your account password");
  await pw.fill("not the password");
  await dialog.getByRole("button", { name: "Download export" }).click();
  await expect(dialog.getByText("This password is incorrect.")).toBeVisible();
  await pw.fill(password);
  const download = page.waitForEvent("download");
  await dialog.getByRole("button", { name: "Download export" }).click();
  const file = await download;
  expect(file.suggestedFilename()).toBe("bragnan-vault.json");
  const text = await readFile(await file.path(), "utf8");
  const doc = JSON.parse(text) as { encrypted: boolean; items: { name: string }[] };
  expect(doc.encrypted).toBe(false);
  expect(doc.items.map((i) => i.name).sort()).toEqual(["Bank", "Mail"]);
  await expect(pw).toHaveCount(0);

  // Every password manager is listed, with what is possible and the form for it.
  await dialog.getByRole("button", { name: "Password managers" }).click();
  const managers = dialog.getByRole("list", { name: "Connect or import" }).getByRole("listitem");
  await expect(managers).toHaveCount(5);
  await expect(managers.filter({ hasText: "Proton Pass" })).toContainText("from an export file");
  await managers.getByRole("button", { name: "Import a file from Proton Pass" }).click();
  const proton = page.getByRole("dialog", { name: "Import a file from Proton Pass" });
  await expect(proton.locator('input[type="file"]')).toHaveAttribute("accept", ".zip,.json,.csv");
  await proton.getByRole("button", { name: "Cancel" }).click();
  await managers.getByRole("button", { name: "Connect 1Password" }).click();
  const connect = page.getByRole("dialog", { name: "Connect 1Password" });
  await expect(connect.getByLabel("Connect token")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/vault-managers.png" });
  await connect.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("security: two-step sign-in with an authenticator code, then off with a recovery code", async () => {
  await openAccount("My Bragnan");
  await openSection(page, "Security");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Turn on two-step sign-in" }).click();
  await dialog.getByLabel("Your account password").fill(password);
  await dialog.getByRole("button", { name: "Continue" }).click();
  await expect(
    dialog.getByRole("img", { name: "QR code to add Bragnan to an authenticator app" }),
  ).toBeVisible();
  const secret = (await dialog.getByTestId("totp-secret").textContent()) ?? "";
  const first = totp(secret);
  await dialog.getByRole("textbox", { name: "6-digit code" }).fill(first);
  await dialog.getByRole("button", { name: "Turn on", exact: true }).click();
  const codes = dialog.getByRole("list", { name: "Recovery codes" }).getByRole("listitem");
  await expect(codes).toHaveCount(10);
  const recovery = (await codes.first().textContent()) ?? "";
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/two-factor-codes.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await dialog.getByRole("button", { name: "I saved them" }).click();
  await expect(dialog.getByText("10 recovery codes left.")).toBeVisible();

  // Sign out, then the password alone is not enough.
  await openSection(page, "Devices");
  await page.getByRole("button", { name: "Sign out of this device" }).click();
  await expect(page).toHaveURL(/\/login$/);
  await page.getByRole("textbox", { name: "Email", exact: true }).fill(email);
  await page.getByRole("textbox", { name: "Password", exact: true }).fill(password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  const step = page.getByRole("form", { name: "Two-step sign-in" });
  await expect(step).toBeVisible();
  await page.screenshot({ path: "e2e/.results/two-factor-login.png" });
  // The code used to turn it on cannot be used again.
  await step.getByRole("textbox", { name: "Code" }).fill(first);
  await step.getByRole("button", { name: "Verify" }).click();
  await expect(page.getByRole("alert").filter({ hasText: "This code is not right." })).toBeVisible();
  await step.getByRole("textbox", { name: "Code" }).fill(totp(secret, 1));
  await step.getByRole("button", { name: "Verify" }).click();
  await expect(page.getByRole("heading", { name: /on your mind, Ada/ })).toBeVisible();

  // Turning it off asks for the password and a recovery code.
  await openAccount("My Bragnan");
  await openSection(page, "Security");
  await dialog.getByRole("button", { name: "Turn off" }).click();
  await dialog.getByLabel("Your account password").fill(password);
  await dialog.getByRole("button", { name: "Use a recovery code" }).click();
  await dialog.getByRole("textbox", { name: "Recovery code" }).fill(recovery);
  await dialog.getByRole("form", { name: "Turn off" }).getByRole("button", { name: "Turn off" }).click();
  await expect(dialog.getByText("Off", { exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("devices: pair a terminal with a one-time code", async () => {
  await openAccount("My Bragnan");
  await openSection(page, "Devices");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Pair a device" }).click();
  const form = dialog.getByRole("form", { name: "Pair a device" });
  await form
    .locator("label")
    .filter({ hasText: /^Terminal$/ })
    .click();
  await form.getByRole("textbox", { name: "Name (optional)" }).fill("Backup script");
  await form.getByRole("button", { name: "Create a pairing code" }).click();
  const code = (await dialog.getByTestId("pairing-code").textContent()) ?? "";
  expect(code).toMatch(/^bgp_/);
  // Whole, to paste in a terminal, instead of a picture nothing there can scan.
  await expect(dialog.getByText(`&code=${code}&`)).toHaveText(/^bragnan pair 'bragnan:\/\/pair\?url=.+'$/);
  await expect(dialog.getByRole("img", { name: "QR code to pair a device with this Bragnan" })).toHaveCount(
    0,
  );
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/pairing.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  // The device checks the server, then trades the code for its own tokens.
  const discovery = await page.request.get("/.well-known/bragnan");
  expect(discovery.ok()).toBe(true);
  const paired = await page.request.post("/api/v1/auth/pair", { data: { code } });
  expect(paired.ok()).toBe(true);
  const body = (await paired.json()) as { refresh_token: string; fingerprint: string };
  expect(body.refresh_token).toMatch(/^bgr_/);
  expect(JSON.parse(((await discovery.json()) as { document: string }).document).fingerprint).toBe(
    body.fingerprint,
  );

  await expect(dialog.getByText("The device is paired.", { exact: false })).toBeVisible({ timeout: 10_000 });
  await expect(dialog.getByRole("list", { name: "Signed-in devices" })).toContainText("Backup script");
  // A code works once.
  expect((await page.request.post("/api/v1/auth/pair", { data: { code } })).status()).toBe(401);
  await dialog.getByRole("button", { name: "Done", exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("devices: the desktop app is connected from the browser", async () => {
  const verifier = randomBytes(32).toString("base64url");
  const challenge = createHash("sha256").update(verifier).digest("base64url");
  await page.goto(`/connect?${new URLSearchParams({ challenge, name: "Ada's laptop" })}`);
  await expect(page.getByRole("heading", { name: "Connect this computer" })).toBeVisible();
  await expect(page.getByText("The Bragnan app on “Ada's laptop”", { exact: false })).toBeVisible();
  await expect(page.getByText(`Account: ${email}`)).toBeVisible();
  await page.screenshot({ path: "e2e/.results/connect.png" });
  const results = await (await still()).analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  await page.getByRole("button", { name: "Connect this computer" }).click();
  await expect(page.getByRole("link", { name: "Open the Bragnan app" })).toHaveAttribute(
    "href",
    /^bragnan:\/\/pair\?url=/,
  );
  const code = (await page.getByTestId("pairing-code").textContent()) ?? "";
  // Another program that saw the link can do nothing with it.
  const stolen = await page.request.post("/api/v1/auth/pair", { data: { code } });
  expect(stolen.status()).toBe(401);
  const paired = await page.request.post("/api/v1/auth/pair", {
    data: { code, verifier, device_name: "Ada's laptop" },
  });
  expect(paired.ok()).toBe(true);
  expect(((await paired.json()) as { kind: string }).kind).toBe("desktop");
  await expect(page.getByText("The app is connected to your account.", { exact: false })).toBeVisible({
    timeout: 10_000,
  });
  await page.getByRole("button", { name: "Done", exact: true }).click();

  await openAccount("My Bragnan");
  await openSection(page, "Devices");
  const device = page
    .getByRole("list", { name: "Signed-in devices" })
    .getByRole("listitem")
    .filter({ hasText: "Ada's laptop" });
  await expect(device).toContainText("Computer");
  // The app is connected, and nobody let the assistant work there: said where people look for it.
  await openSection(page, "My computers");
  await expect(
    page
      .getByRole("list", { name: "Computers where your assistant does not work yet" })
      .getByRole("listitem")
      .filter({ hasText: "Ada's laptop" }),
  ).toContainText("Not turned on");
  await openSection(page, "Devices");
  await device.getByRole("button", { name: "Sign out" }).click();
  await confirmWith("Sign out", "Sign out this device?");
  await expect(device).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("my computers: connect one, see what it allows there, and disconnect it", async () => {
  await openAccount("My Bragnan");
  await openSection(page, "My computers");
  const settings = page.getByRole("dialog").first();
  await expect(settings.getByText("No computer is connected.")).toBeVisible();
  await settings.getByRole("button", { name: "Connect a computer" }).click();
  const dialog = page.getByRole("dialog", { name: "Connect a computer" });
  await expect(dialog.getByText("Install the Bragnan app on that computer", { exact: false })).toBeVisible();
  await dialog.getByText("Without a window", { exact: true }).click();
  await dialog.getByRole("button", { name: "Create a pairing code" }).click();
  await expect(dialog.getByText("bragnan computer connect", { exact: false }).first()).toBeVisible();
  const code = (await dialog.getByTestId("pairing-code").textContent()) ?? "";
  const paired = await page.request.post("/api/v1/auth/pair", {
    data: { code, device_name: "Ada's server" },
  });
  expect(paired.ok()).toBe(true);
  const { token } = (await paired.json()) as { token: string };
  await expect(dialog.getByText("The computer is connected.", { exact: false })).toBeVisible({
    timeout: 10_000,
  });

  // The computer says what its person chose there. Its session opens nothing else.
  const headers = { authorization: `Bearer ${token}`, cookie: "" };
  const told = await page.request.put("/api/v1/computer", {
    headers,
    data: {
      system: "linux",
      version: "1.0.0",
      paused: false,
      rights: {
        folders: [{ path: "/home/ada/Documents", write: true, ask: "here" }],
        programs: [{ path: "/usr/bin/git", ask: "app" }],
        screen: "here",
        hands: "app",
      },
    },
  });
  expect(told.status()).toBe(204);
  expect((await page.request.get("/api/v1/files", { headers })).status()).toBe(401);
  await dialog.getByRole("button", { name: "Done", exact: true }).click();

  const computers = settings.getByRole("list", { name: "My computers" });
  await expect(computers).toContainText(
    "1 folder, 1 program · It may see the screen · It may use the mouse and the keyboard",
    { timeout: 20_000 },
  );
  await computers.getByRole("button", { name: /Ada's server/ }).click();
  await expect(page).toHaveURL(/\/account\/computers\/[0-9a-f-]+/);
  const allowed = settings.getByRole("list", { name: "What you allow there" });
  await expect(allowed).toContainText("/home/ada/Documents");
  await expect(allowed).toContainText("Read and change · asks you on the computer each time");
  await expect(allowed).toContainText("Start this program · asks you in Bragnan each time");
  await expect(allowed.getByRole("listitem").filter({ hasText: "See the screen" })).toContainText(
    "asks you on the computer, once for each request",
  );
  await expect(allowed.getByRole("listitem").filter({ hasText: "Mouse and keyboard" })).toContainText(
    "asks you on the computer, once for each request",
  );
  await expect(settings.getByText("Nothing yet.", { exact: true })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/computer.png" });
  const results = await (await still()).analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  await settings.getByRole("button", { name: "Disconnect", exact: true }).click();
  await page
    .getByRole("dialog")
    .filter({ hasText: "Disconnect Ada's server?" })
    .getByRole("button", { name: "Disconnect", exact: true })
    .click();
  await expect(settings.getByText("No computer is connected.")).toBeVisible();
  expect((await page.request.put("/api/v1/computer", { headers, data: {} })).status()).toBe(401);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("browser extension: pair with a one-time code, then share a selection with the assistant", async () => {
  const dir = process.env.EXTENSION_DIR;
  test.skip(!dir, "EXTENSION_DIR not provided");
  test.setTimeout(120_000);
  await openAccount("My Bragnan");
  await openSection(page, "Devices");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Pair a device" }).click();
  const form = dialog.getByRole("form", { name: "Pair a device" });
  await form
    .locator("label")
    .filter({ hasText: /^Browser extension$/ })
    .click();
  await form.getByRole("button", { name: "Create a pairing code" }).click();
  const code = (await dialog.getByTestId("pairing-code").textContent()) ?? "";
  const fingerprint = (await dialog.getByText(/^SHA256:/).textContent()) ?? "";
  expect(code).toMatch(/^bgp_/);

  // A page to share, on this machine.
  const site = createServer((_, res) => {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    res.end("<title>Sourdough notes</title><h1>Sourdough</h1><p id=tip>Feed the starter twice a day.</p>");
  });
  await new Promise<void>((r) => site.listen(0, "127.0.0.1", r));
  const siteUrl = `http://127.0.0.1:${(site.address() as AddressInfo).port}/`;

  // The extension, loaded in its own browser profile.
  const ctx = await chromium.launchPersistentContext("", {
    channel: "chromium",
    args: [`--disable-extensions-except=${dir}`, `--load-extension=${dir}`],
  });
  try {
    const worker = ctx.serviceWorkers()[0] ?? (await ctx.waitForEvent("serviceworker"));
    const id = new URL(worker.url()).host;
    const pair = await ctx.newPage();
    await pair.goto(`chrome-extension://${id}/popup.html?pair=1`);
    await pair.getByLabel("Instance address").fill(process.env.BASE_URL ?? "http://localhost:13000");
    await pair.getByLabel("Pairing code").fill(code);
    await pair.getByRole("button", { name: "Check the instance" }).click();
    // The key it shows is the one next to the code.
    await expect(pair.getByTestId("fingerprint")).toHaveText(fingerprint);
    await pair.getByRole("button", { name: "It matches, pair" }).click();
    await expect(pair.getByRole("status")).toContainText("Paired.");

    const tab = await ctx.newPage();
    await tab.goto(siteUrl);
    await tab.evaluate(() => {
      const r = document.createRange();
      r.selectNodeContents(document.getElementById("tip")!);
      window.getSelection()!.addRange(r);
    });
    type Tabs = { query: (q: { url: string }) => Promise<{ id?: number; windowId?: number }[]> };
    const where = await worker.evaluate(async (url) => {
      const { tabs } = (globalThis as unknown as { chrome: { tabs: Tabs } }).chrome;
      const [t] = await tabs.query({ url });
      return { tab: t?.id, window: t?.windowId };
    }, siteUrl);
    const share = await ctx.newPage();
    await share.goto(`chrome-extension://${id}/popup.html?tab=${where.tab}&window=${where.window}`);
    await expect(share.getByText("Sourdough notes")).toBeVisible();
    // The selection is chosen, the page's text and a screenshot are not, until the person asks.
    await expect(share.getByRole("checkbox", { name: /Selected text/ })).toBeChecked();
    await expect(share.getByRole("checkbox", { name: /Text of the page/ })).not.toBeChecked();
    await expect(share.getByRole("checkbox", { name: /Screenshot/ })).not.toBeChecked();
    await expect(share.locator("blockquote")).toHaveText("Feed the starter twice a day.");
    await share.getByLabel("What should your assistant do with it?").fill("Keep this with my baking notes.");
    await share.screenshot({ path: "e2e/.results/extension-share.png" });
    await share.getByRole("button", { name: "Send to my assistant" }).click();
    await expect(share.getByRole("status")).toHaveText("Sent. Your assistant is on it.");
  } finally {
    await ctx.close();
    site.close();
  }

  // The clip is in Files, and the extension is one of the person's devices.
  const files = await page.request.get("/api/v1/files?q=Sourdough");
  expect(await files.text()).toContain("Sourdough notes (");
  await expect(dialog.getByText("The device is paired.", { exact: false })).toBeVisible({ timeout: 10_000 });
  await expect(dialog.getByRole("list", { name: "Signed-in devices" })).toContainText("Chrome");
  await dialog.getByRole("button", { name: "Done", exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

/** The extension, in a browser profile of its own, paired with a code made in Devices. */
async function pairedExtension(dir: string) {
  await openAccount("My Bragnan");
  await openSection(page, "Devices");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Pair a device" }).click();
  const form = dialog.getByRole("form", { name: "Pair a device" });
  await form
    .locator("label")
    .filter({ hasText: /^Browser extension$/ })
    .click();
  await form.getByRole("button", { name: "Create a pairing code" }).click();
  const code = (await dialog.getByTestId("pairing-code").textContent()) ?? "";
  const ctx = await chromium.launchPersistentContext("", {
    channel: "chromium",
    args: [`--disable-extensions-except=${dir}`, `--load-extension=${dir}`],
  });
  const worker = ctx.serviceWorkers()[0] ?? (await ctx.waitForEvent("serviceworker"));
  const id = new URL(worker.url()).host;
  const pair = await ctx.newPage();
  await pair.goto(`chrome-extension://${id}/popup.html?pair=1`);
  await pair.getByLabel("Instance address").fill(process.env.BASE_URL ?? "http://localhost:13000");
  await pair.getByLabel("Pairing code").fill(code);
  await pair.getByRole("button", { name: "Check the instance" }).click();
  await pair.getByRole("button", { name: "It matches, pair" }).click();
  await expect(pair.getByRole("status")).toContainText("Paired.");
  await pair.close();
  await expect(dialog.getByText("The device is paired.", { exact: false })).toBeVisible({ timeout: 10_000 });
  await dialog.getByRole("button", { name: "Done", exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  return { ctx, worker, id };
}

test("my browser: a site allowed in the extension is read and used after an approval, and stopped from the page", async () => {
  const dir = process.env.EXTENSION_DIR;
  test.skip(!dir, "EXTENSION_DIR not provided");
  test.setTimeout(180_000);
  const turn = async (on: boolean) => {
    await page.goto("/admin/features");
    const panel = page.getByRole("dialog", { name: "Administration" });
    await panel.getByRole("searchbox", { name: "Search a feature" }).fill("people's own browsers");
    const feature = panel.getByRole("listitem").first();
    await feature.getByRole("switch").click();
    await expect(feature.getByRole("switch")).toBeChecked({ checked: on });
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
  };
  await turn(true);

  const shop = createServer((_, res) => {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    res.end(`<!doctype html><title>Tea shop</title><h1>Tea shop</h1>
      <form onsubmit="event.preventDefault(); said.textContent = 'Searched ' + this.q.value">
        <label>Search <input name="q"></label>
        <label>Password <input name="p" type="password"></label>
        <button>Find</button>
      </form><p id="said"></p>`);
  });
  await new Promise<void>((r) => shop.listen(0, "127.0.0.1", r));
  const site = `127.0.0.1:${(shop.address() as AddressInfo).port}`;

  const { ctx, worker, id } = await pairedExtension(dir!);
  try {
    // Nothing is allowed until the person chooses a site, in the extension.
    const popup = await ctx.newPage();
    await popup.setViewportSize({ width: 420, height: 760 });
    await popup.goto(`chrome-extension://${id}/popup.html`);
    await popup.getByRole("button", { name: "Act in this browser" }).click();
    await expect(popup.getByRole("button", { name: "Turn on in this browser" })).toBeVisible();
    await popup.screenshot({ path: "e2e/.results/hands-begin.png" });
    await popup.getByRole("button", { name: "Turn on in this browser" }).click();
    await expect(popup.getByRole("status")).toContainText("Connected. Allow a first site below.");
    await popup.getByLabel("Allow a site").fill(`http://${site}/`);
    await popup.getByRole("button", { name: "Allow this site" }).click();
    const row = popup.getByRole("listitem").filter({ hasText: site });
    await row.getByLabel("Your assistant may").selectOption({ label: "Read the pages and act in them" });
    await row.getByLabel("It asks you").selectOption({
      label: "In Bragnan, on your phone too, for each request",
    });
    await popup.screenshot({ path: "e2e/.results/hands-sites.png", fullPage: true });

    // Bragnan shows what was chosen there.
    await openAccount("My Bragnan");
    await openSection(page, "My computers");
    const settings = page.getByRole("dialog").first();
    const computers = settings.getByRole("list", { name: "My computers" });
    await expect(computers).toContainText("1 site", { timeout: 20_000 });
    // Each choice is sent on its own, the site first: a request made before the last one came is refused.
    await computers.getByRole("button").first().click();
    const choices = settings.getByRole("list", { name: "What you allow there" });
    await expect(choices).toContainText("Read the pages and act in them", { timeout: 40_000 });
    await expect(choices).toContainText("asks you in Bragnan", { timeout: 40_000 });
    await settings.getByRole("button", { name: "All my computers" }).click();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);

    // Opening a page of a site that asks in Bragnan waits for the person.
    const idle = page.getByRole("button", { name: "Send", exact: true });
    const opened = ctx.waitForEvent("page", { timeout: 60_000 });
    await send(`Open the shop [[tool:my_browser_read {"action":"open","address":"http://${site}/"}]]`);
    const card = page.getByTestId("approval-card");
    await expect(card).toContainText(site, { timeout: 30_000 });
    await page.mouse.move(0, 0);
    await page.screenshot({ path: "e2e/.results/hands-approval.png" });
    await card.getByRole("button", { name: "Allow", exact: true }).click();
    const tab = await opened;
    await did("Read in the person's browser.");
    await expect(idle).toBeVisible({ timeout: 30_000 });
    type Tabs = { query: (q: object) => Promise<{ id?: number; url?: string }[]> };
    const number = await worker.evaluate(async (at) => {
      const { tabs } = (globalThis as unknown as { chrome: { tabs: Tabs } }).chrome;
      return (await tabs.query({})).find((t) => t.url?.includes(at))?.id;
    }, site);

    // One approval for the request: the search is made, and the field of the password stays empty.
    const fill = (item: number, name: string, text: string, sends: boolean) =>
      `[[tool:my_browser_act ${JSON.stringify({ action: "fill", tab: number, site, item, name, text, send: sends })}]]`;
    await send(
      `Find green tea ${fill(1, "Search", "green tea", true)} ${fill(2, "Password", "secret", false)}`,
    );
    await expect(card).toContainText("green tea", { timeout: 30_000 });
    await card.getByRole("button", { name: "Allow", exact: true }).click();
    await expect(tab.locator("#said")).toHaveText("Searched green tea", { timeout: 30_000 });
    await expect(idle).toBeVisible({ timeout: 60_000 });
    await expect(tab.getByLabel("Password")).toHaveValue("");

    // The page says who uses it, and its button stops everything.
    await expect(tab.locator("[data-bragnan-mark]")).toHaveCount(1);
    await tab.bringToFront();
    await tab.screenshot({ path: "e2e/.results/hands-mark.png" });
    const right = await tab.evaluate(() => {
      const mark = document.querySelector("[data-bragnan-mark]");
      let x = innerWidth - 1;
      while (x > 0 && document.elementFromPoint(x, 26) !== mark) x--;
      return x;
    });
    await tab.mouse.click(right - 24, 26);
    await expect(popup.getByRole("status")).toContainText("Paused. Bragnan can do nothing in this browser.");
    await popup.getByText("What was done here").click();
    await popup.screenshot({ path: "e2e/.results/hands-paused.png", fullPage: true });

    // My computers keeps what was asked, then the extension disconnects itself.
    await openAccount("My Bragnan");
    await openSection(page, "My computers");
    await expect(computers).toContainText("Paused", { timeout: 20_000 });
    await computers.getByRole("button").first().click();
    await expect(settings.getByRole("list", { name: "What you allow there" })).toContainText(site);
    await page.mouse.move(0, 0);
    await page.screenshot({ path: "e2e/.results/hands-computer.png" });
    const results = await (await still()).include('[role="dialog"]').analyze();
    const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
    expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
    await popup.getByRole("button", { name: "Disconnect", exact: true }).click();
    await expect(popup.getByRole("button", { name: "Turn on in this browser" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
  } finally {
    await ctx.close();
    shop.close();
  }
  await turn(false);
});

test("API tokens: a read-only token for a script, used from outside, then revoked", async () => {
  await openAccount("My Bragnan");
  await openSection(page, "Devices");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Create an API token" }).click();
  const form = dialog.getByRole("form", { name: "Create an API token" });
  await form.getByRole("textbox", { name: "Name" }).fill("Dashboard script");
  await form.getByRole("textbox", { name: "Your Bragnan password" }).fill(password);
  await form.getByRole("button", { name: "Create token" }).click();
  const token = (await dialog.getByTestId("api-token").textContent()) ?? "";
  expect(token).toMatch(/^bgk_/);
  await expect(dialog.getByRole("list", { name: "Your API tokens" })).toContainText("Dashboard script");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/api-tokens.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  // A program without cookies: it reads, it cannot change anything or open the vault.
  const outside = await page.context().browser()!.newContext({ baseURL: page.url() });
  const auth = { authorization: `Bearer ${token}` };
  const me = await outside.request.get("/api/v1/me", { headers: auth });
  expect(me.status()).toBe(200);
  expect(((await me.json()) as { user: { email: string } }).user.email).toBe(email);
  expect(
    (await outside.request.post("/api/v1/tasks", { headers: auth, data: { title: "x" } })).status(),
  ).toBe(403);
  expect((await outside.request.get("/api/v1/vault/items", { headers: auth })).status()).toBe(403);

  await dialog.getByRole("button", { name: "Done", exact: true }).click();
  await dialog.getByRole("button", { name: "Revoke API token Dashboard script" }).click();
  await confirmWith("Revoke", "Revoke the token “Dashboard script”?");
  await expect(dialog.getByText("No API tokens.")).toBeVisible();
  expect((await outside.request.get("/api/v1/me", { headers: auth })).status()).toBe(401);
  await outside.close();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("single sign-on: link an account at the provider, then sign in with it", async () => {
  await openAccount("My Bragnan");
  await openSection(page, "Security");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Link your Test ID account" }).click();
  const form = dialog.getByRole("form", { name: "Link your Test ID account" });
  await form.getByRole("textbox", { name: "Your Bragnan password" }).fill(password);
  await form.getByRole("button", { name: "Continue to Test ID" }).click();

  // The provider's own page (a test provider: it asks who to be).
  await expect(page.getByRole("heading", { name: "Test identity provider" })).toBeVisible();
  await page.getByRole("textbox", { name: "Subject" }).fill("ada-at-test-id");
  await page.getByRole("textbox", { name: "Email" }).fill(email);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();

  // Back in Bragnan, on My Bragnan → Security, with the account listed.
  await expect(page.getByText("Account linked. You can now sign in with it.")).toBeVisible();
  await expect(page).not.toHaveURL(/#/);
  await expect(page.getByRole("tab", { name: "Security" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("dialog").getByRole("list", { name: "Linked accounts" })).toContainText(email);
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/sso-linked.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  // Sign out, then back in through the provider alone.
  await openSection(page, "Devices");
  await page.getByRole("button", { name: "Sign out of this device" }).click();
  await expect(page).toHaveURL(/\/login$/);
  await page.screenshot({ path: "e2e/.results/login-sso.png" });
  await page.getByRole("link", { name: "Continue with Test ID" }).click();
  await page.getByRole("textbox", { name: "Subject" }).fill("ada-at-test-id");
  await page.getByRole("textbox", { name: "Email" }).fill(email);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page.getByRole("heading", { name: "What’s on your mind, Ada?" })).toBeVisible();

  // Someone the instance does not know is told how to get in.
  const other = await page.context().browser()!.newContext();
  const stranger = await other.newPage();
  await stranger.goto("/login");
  await stranger.getByRole("link", { name: "Continue with Test ID" }).click();
  await stranger.getByRole("textbox", { name: "Subject" }).fill("stranger");
  await stranger.getByRole("textbox", { name: "Email" }).fill("stranger@example.test");
  await stranger.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(stranger.getByText(/No account here is linked to that sign-in/)).toBeVisible();
  await expect(stranger).toHaveURL(/\/login$/);
  await other.close();
});

test("company directory: it makes an account here, its group gives the role, and it closes the account", async () => {
  await page.goto("/admin/features");
  const panel = page.getByRole("dialog", { name: "Administration" });
  const feature = panel.getByRole("listitem", { name: "Accounts kept by a company directory" });
  await panel
    .getByRole("searchbox", { name: "Search a feature" })
    .fill("Accounts kept by a company directory");
  await feature.getByRole("switch").click();
  await expect(feature.getByRole("switch")).toBeChecked();

  // The key that the administrator copies to the directory.
  await openSection(panel, "directory");
  const card = page.getByRole("region", { name: "Company directory" });
  await card.getByRole("button", { name: "Make a key" }).click();
  const making = page.getByRole("dialog", { name: "Make a key" });
  const asked = making.getByLabel(/password/i);
  if (await asked.count()) await asked.fill(password);
  await making.getByRole("button", { name: "Make a key" }).click();
  const status = making.getByRole("status");
  await expect(status).toContainText("it is not shown again");
  const key = (await status.locator("code").textContent()) ?? "";
  await status.getByRole("button", { name: "Done" }).click();

  // What Microsoft Entra or Okta calls.
  const scim = async (method: string, path: string, body: unknown, bearer = key) => {
    const r = await fetch(`${process.env.BASE_URL ?? "http://localhost:13000"}/api/v1/scim/v2${path}`, {
      method,
      headers: { authorization: `Bearer ${bearer}`, "content-type": "application/scim+json" },
      body: JSON.stringify(body),
    });
    return { status: r.status, body: r.status === 204 ? null : ((await r.json()) as { id: string }) };
  };
  const person = {
    schemas: ["urn:ietf:params:scim:schemas:core:2.0:User"],
    userName: "katherine@corp",
    active: true,
    name: { givenName: "Katherine", familyName: "Johnson" },
    emails: [{ value: "katherine@example.test", type: "work", primary: true }],
  };
  expect((await scim("POST", "/Users", person, `${key}x`)).status).toBe(401);
  const made = await scim("POST", "/Users", person);
  expect(made.status).toBe(201);
  const group = await scim("POST", "/Groups", {
    schemas: ["urn:ietf:params:scim:schemas:core:2.0:Group"],
    displayName: "Researchers",
    members: [{ value: made.body!.id }],
  });
  expect(group.status).toBe(201);

  // The group that the directory told is in the list, and its role is given at once.
  await page.goto("/admin/members");
  const accounts = page.getByRole("list", { name: "Accounts" });
  const account = accounts.getByRole("listitem").filter({ hasText: "katherine@example.test" });
  await expect(account).toContainText("Member");
  await page.goto("/admin/directory");
  await card.getByRole("button", { name: "Add a group" }).click();
  const form = page.getByRole("form", { name: "Add a group" });
  await pick(form.getByRole("combobox", { name: "Group" }), "Researchers");
  await form.getByRole("combobox", { name: "Role it gives" }).click();
  await page.getByRole("option", { name: /^Guest/ }).click();
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form).toHaveCount(0);
  await expect(card.getByRole("list", { name: "Roles from groups" })).toContainText("Researchers");
  await card.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/company-directory.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.goto("/admin/members");
  await expect(account).toContainText("Guest");

  // They leave the company: their account is closed here.
  const left = await scim("PATCH", `/Users/${made.body!.id}`, {
    schemas: ["urn:ietf:params:scim:api:messages:2.0:PatchOp"],
    Operations: [{ op: "replace", path: "active", value: false }],
  });
  expect(left.status).toBe(200);
  await page.reload();
  await expect(account.getByText("Deactivated", { exact: true })).toBeVisible();

  // Nothing of this is left on for the next stories.
  await page.goto("/admin/directory");
  await card.getByRole("button", { name: "Remove Researchers" }).click();
  await expect(card).toContainText("No group gives a role yet");
  await card.getByRole("button", { name: "Take the key away" }).click();
  await confirmWith("Take the key away");
  await expect(card).toContainText("No key yet");
  expect((await scim("POST", "/Users", person)).status).toBe(401);
  await page.goto("/admin/features");
  await panel
    .getByRole("searchbox", { name: "Search a feature" })
    .fill("Accounts kept by a company directory");
  await feature.getByRole("switch").click();
  await expect(feature.getByRole("switch")).not.toBeChecked();
  await page.keyboard.press("Escape");
});

test("a hosted instance: the way back to the subscription, and the hosting account first to sign in", async () => {
  // What the server says when a service hosts it (crates/api/tests/oidc.rs); this one is not hosted.
  const hosting = "https://hosting.example.test/account";
  const adding = (path: string, more: object) =>
    page.route(path, async (route) => {
      const response = await route.fetch();
      if (!response.ok()) return route.fulfill({ response });
      await route.fulfill({ response, json: { ...(await response.json()), ...more } });
    });
  // The page arrives with the account in it (lib/server.ts), and asks for it again later: both say the same.
  let subscribed = false;
  const account = "**/api/v1/me";
  const documents = async (route: Route) => {
    if (route.request().resourceType() !== "document") return route.fallback();
    const response = await route.fetch();
    const body = (await response.text())
      .replace('\\"hosting_account_url\\":null', `\\"hosting_account_url\\":\\"${hosting}\\"`)
      .replace('\\"hosting_subscription\\":false', `\\"hosting_subscription\\":${subscribed}`);
    await route.fulfill({ response, body });
  };
  await page.route("**/*", documents);
  await adding(account, { hosting_account_url: hosting });
  await adding("**/api/v1/auth/oidc", { first: true });
  await page.goto("/");
  await page.getByRole("button", { name: /^Account menu for / }).click();
  const back = page.getByRole("menuitem", { name: "Subscription and account" });
  await expect(back).toHaveAttribute("href", hosting);
  await page.screenshot({ path: "e2e/.results/hosted-menu.png" });
  const menu = await (await still()).include(`[role="menuitem"][href="${hosting}"]`).analyze();
  expect(menu.violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
  await page.keyboard.press("Escape");

  // Someone who is signed out sees the account of the hosting before the fields for a password.
  const other = await page.context().browser()!.newContext();
  const visitor = await other.newPage();
  await visitor.route("**/api/v1/auth/oidc", async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...(await response.json()), first: true } });
  });
  await visitor.goto("/login");
  const provider = visitor.getByRole("link", { name: "Continue with Test ID" });
  await expect(provider).toHaveCount(1);
  const field = visitor.getByRole("textbox", { name: "Email" });
  expect((await provider.boundingBox())!.y).toBeLessThan((await field.boundingBox())!.y);
  await visitor.screenshot({ path: "e2e/.results/hosted-login.png" });
  await other.close();

  // The service also tells the subscription: the line opens the screen of the app that shows it.
  await page.unroute(account);
  subscribed = true;
  await adding(account, { hosting_account_url: hosting, hosting_subscription: true });
  const plan = JSON.parse(
    readFileSync(
      join(__dirname, "../../../contracts/cloud/v1/examples/valid/subscription.Subscription.solo.json"),
      "utf8",
    ),
  ) as object;
  let subscription: object | null = plan;
  await page.route("**/api/v1/admin/subscription", (route) =>
    route.fulfill({
      json: {
        account_url: "https://www.hosting.example.com/account",
        subscription,
        people: 1,
        disk: { used_bytes: 9 * 1024 ** 3, total_bytes: 40 * 1024 ** 3 },
      },
    }),
  );
  await page.goto("/");
  await page.getByRole("button", { name: /^Account menu for / }).click();
  await page.getByRole("menuitem", { name: "Subscription and account" }).click();
  await expect(page).toHaveURL(/\/admin\/subscription$/);
  await expect(page.getByTestId("plan")).toHaveText("Solo");
  await expect(page.getByText("€29 per month")).toBeVisible();
  await expect(page.getByText("9 GB of 40 GB")).toBeVisible();
  await expect(page.getByTestId("credit")).toHaveText("€4.12");
  await expect(page.getByRole("link", { name: "Move to Pro" })).toHaveAttribute(
    "href",
    "https://hosting.example.com/account/instances/7/upgrade?plan=pro",
  );
  await expect(page.getByRole("link", { name: "Manage on hosting.example.com" })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/subscription.png", fullPage: true });
  const screen = await (await still()).analyze();
  expect(screen.violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);

  // A payment that failed, a move under way, then a service that does not answer.
  subscription = { ...plan, status: "payment_failed", changing_to: "Pro", upgrades: [] };
  await page.reload();
  await expect(page.getByText("The last payment did not go through", { exact: true })).toBeVisible();
  await expect(page.getByText("Moving to Pro")).toBeVisible();
  await expect(page.getByRole("link", { name: /^Move to / })).toHaveCount(0);
  await page.screenshot({ path: "e2e/.results/subscription-unpaid.png", fullPage: true });
  subscription = null;
  await page.reload();
  await expect(page.getByText("hosting.example.com did not answer")).toBeVisible();
  subscription = plan;
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByTestId("plan")).toHaveText("Solo");
  await page.unroute("**/api/v1/admin/subscription");

  await page.unroute(account);
  await page.unroute("**/*", documents);
  await page.unroute("**/api/v1/auth/oidc");
  await page.goto("/");
  await page.getByRole("button", { name: /^Account menu for / }).click();
  await expect(page.getByRole("menuitem", { name: "Sign out of this device" })).toBeVisible();
  await expect(back).toHaveCount(0);
  await page.keyboard.press("Escape");
});

test("passkeys: add one with the device, sign in with it alone, then remove it", async () => {
  // Chrome's virtual authenticator stands in for a fingerprint reader that always says yes.
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("WebAuthn.enable");
  const { authenticatorId } = await cdp.send("WebAuthn.addVirtualAuthenticator", {
    options: {
      protocol: "ctap2",
      transport: "internal",
      hasResidentKey: true,
      hasUserVerification: true,
      isUserVerified: true,
      automaticPresenceSimulation: true,
    },
  });

  await openAccount("My Bragnan");
  await openSection(page, "Security");
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("No passkeys yet.")).toBeVisible();
  await dialog.getByRole("button", { name: "Add a passkey" }).click();
  const form = dialog.getByRole("form", { name: "Add a passkey" });
  await form.getByRole("textbox", { name: "Name" }).fill("Laptop");
  await form.getByRole("textbox", { name: "Your Bragnan password" }).fill(password);
  await form.getByRole("button", { name: "Create passkey" }).click();
  await expect(page.getByText("Passkey added.")).toBeVisible();
  const list = dialog.getByRole("list", { name: "Your passkeys" });
  await expect(list).toContainText("Laptop");
  await expect(list).toContainText("on one device");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/passkeys.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  // Sign out, then back in with no email and no password.
  await openSection(page, "Devices");
  await page.getByRole("button", { name: "Sign out of this device" }).click();
  await expect(page).toHaveURL(/\/login$/);
  await page.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(page.getByRole("heading", { name: "What’s on your mind, Ada?" })).toBeVisible();

  // Removed, it no longer opens the door.
  await openAccount("My Bragnan");
  await openSection(page, "Security");
  await page.getByRole("dialog").getByRole("button", { name: "Remove passkey Laptop" }).click();
  await confirmWith("Remove", "Remove the passkey “Laptop”?");
  await expect(page.getByRole("dialog").getByText("No passkeys yet.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await cdp.send("WebAuthn.removeVirtualAuthenticator", { authenticatorId });
  await cdp.detach();
});

test("people: a shared space, an invitation link, a new account and roles", async ({ browser }) => {
  // Two browsers and a new account: more than the default time on a busy machine.
  test.setTimeout(60_000);
  await openAccount("My Bragnan");
  await openSection(page, "People");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "New shared space" }).click();
  const create = dialog.getByRole("form", { name: "New shared space" });
  await create.getByRole("textbox", { name: "Name" }).fill("Lovelace family");
  await create.getByRole("button", { name: "Create" }).click();
  const space = dialog.getByRole("group", { name: "Lovelace family" });
  await expect(space.getByRole("list", { name: "Members of Lovelace family" })).toContainText("Ada Lovelace");
  // Choosing a model is off in a new shared space; its managers change it there.
  await space.getByRole("button", { name: "Settings of Lovelace family" }).click();
  const settings = page.getByRole("dialog", { name: "Settings of Lovelace family" });
  await expect(settings).toContainText("Choosing a model per message · Off");
  await expect(
    settings.getByRole("button", { name: "Change choosing a model in Lovelace family" }),
  ).toBeEnabled();
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);

  // Nobody else has an account here yet: the window says so, and an address is the way.
  await space.getByRole("button", { name: "Invite someone to Lovelace family" }).click();
  await expect(dialog.getByText("There is nobody here you can invite by name.")).toBeVisible();
  await dialog.getByRole("button", { name: "By email" }).click();
  const invite = dialog.getByRole("form", { name: "Invite someone" });
  await invite.getByRole("textbox", { name: "Their email" }).fill("byron@example.test");
  await invite.getByRole("button", { name: "Create invitation link" }).click();
  let link = (await dialog.getByTestId("invitation-link").textContent()) ?? "";
  expect(link).toContain("/invite#token=bgi_");
  await expect(dialog.getByRole("list").filter({ hasText: "byron@example.test" })).toBeVisible();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/people.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  await dialog.getByRole("button", { name: "Done", exact: true }).click();

  // This server sends no email: the button says so. Another link takes the place of the first one.
  const waiting = dialog.getByRole("listitem").filter({ hasText: "byron@example.test" });
  await expect(waiting).toContainText("Lovelace family, Member");
  await expect(waiting).toContainText("not sent by email");
  await expect(waiting.getByRole("button", { name: "Send again" })).toBeDisabled();
  await waiting.getByRole("button", { name: "New link" }).click();
  await dialog.getByRole("button", { name: "Make a new link" }).click();
  await expect(dialog.getByTestId("invitation-link")).not.toHaveText(link);
  link = (await dialog.getByTestId("invitation-link").textContent()) ?? "";
  await dialog.getByRole("button", { name: "Done", exact: true }).click();

  // The invited person opens the link in their own browser and creates an account.
  const other = await (await browser.newContext()).newPage();
  await other.goto(new URL(link).pathname + new URL(link).hash);
  await expect(other.getByRole("heading", { name: "You are invited" })).toBeVisible();
  await expect(other.getByText("Ada Lovelace invites you to join Lovelace family as Member.")).toBeVisible();
  await expect(other).not.toHaveURL(/token=/);
  await expect(other.getByRole("textbox", { name: "Email" })).toHaveValue("byron@example.test");
  await other.getByRole("textbox", { name: "First name" }).fill("Lord");
  await other.getByRole("textbox", { name: "Last name" }).fill("Byron");
  await other.getByRole("textbox", { name: "Password", exact: true }).fill("a long passphrase for the poet");
  await other.screenshot({ path: "e2e/.results/invite.png" });
  await other.getByRole("button", { name: "Create my account" }).click();
  // A member gets the setup assistant too, without the instance's sections; it can wait.
  const wizard = other.getByRole("dialog", { name: "Set up your assistant" });
  await expect(wizard.getByRole("heading", { name: "Step 1 of 5 · Profile" })).toBeVisible();
  await wizard.getByText("Advanced", { exact: true }).click();
  await expect(wizard.getByRole("heading", { name: "Step 1 of 13 · Profile" })).toBeVisible();
  await wizard.getByRole("button", { name: "Later" }).click();
  await expect(wizard).toHaveCount(0);
  await expect(other.getByRole("heading", { name: "What’s on your mind, Lord?" })).toBeVisible();
  await other.context().close();

  // Ada sees the new member and makes them an admin.
  await openSection(page, "Security");
  await openSection(page, "People");
  // The list is asked again when the tab opens, and every 15 seconds while it is open.
  await expect(space.getByRole("list", { name: "Members of Lovelace family" })).toContainText("Lord Byron", {
    timeout: 20_000,
  });
  await space.getByRole("combobox", { name: "Role of Lord Byron" }).click();
  await page.getByRole("option", { name: "Admin" }).click();
  await expect(page.getByText("Role changed.")).toBeVisible();
  await expect(dialog.getByRole("heading", { name: "Waiting invitations" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("avatars and spaces: a drawn avatar, a photo, a space renamed with its icon, and the switcher", async () => {
  const avatar = page.getByRole("button", { name: /^Account menu for / });
  await openAccount("My Bragnan");
  await openSection(page, "Profile");

  // A drawn avatar instead of the initials.
  await page.getByRole("button", { name: "Change picture" }).click();
  const form = page.getByRole("form", { name: "Your picture" });
  await expect(form.getByRole("radio", { name: "Your initials" })).toHaveAttribute("aria-checked", "true");
  await expect(form.getByRole("button", { name: "Save" })).toBeDisabled();
  await form.getByRole("radio", { name: "Drawn avatar 3" }).click();
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form).toHaveCount(0);
  await expect(avatar.locator('img[src$="/avatars/f3.svg"]')).toBeVisible();

  // A photo: SVG is refused in the browser already, a PNG is sent and comes back as a square.
  await page.getByRole("button", { name: "Change picture" }).click();
  const input = form.locator('input[type="file"]');
  await input.setInputFiles({
    name: "me.svg",
    mimeType: "image/svg+xml",
    buffer: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg"/>'),
  });
  await expect(form.getByRole("alert")).toContainText("Choose a PNG, JPEG or WebP picture.");
  await input.setInputFiles({
    name: "me.png",
    mimeType: "image/png",
    buffer: Buffer.from(
      "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAFElEQVR4nGM8UWHDgA0wYRUdtBIALYsBjOsoCe8AAAAASUVORK5CYII=",
      "base64",
    ),
  });
  await expect(form.getByRole("radio", { name: "Your photo" })).toHaveAttribute("aria-checked", "true");
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form).toHaveCount(0);
  const photo = avatar.locator('img[src^="/api/v1/users/"]');
  await expect(photo).toBeVisible();
  await expect.poll(() => photo.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);

  // The personal space gets its own name and a symbol in a colour.
  await openSection(page, "People");
  const dialog = page.getByRole("dialog").first();
  await dialog.getByRole("button", { name: "Edit Personal" }).click();
  const edit = page.getByRole("form", { name: "Edit Personal" });
  await edit.getByRole("textbox", { name: "Name" }).fill("Ada’s corner");
  await edit.getByRole("radio", { name: "Rocket" }).click();
  await edit.getByRole("radio", { name: "Violet" }).click();
  await edit.getByRole("button", { name: "Save" }).click();
  await expect(edit).toHaveCount(0);
  const mine = dialog.getByRole("group", { name: "Ada’s corner" });
  await expect(mine.locator('[data-workspace-icon="rocket"]')).toBeVisible();
  // People who share a space see the photo too.
  const family = dialog.getByRole("group", { name: "Lovelace family" });
  await expect(family.locator('img[src^="/api/v1/users/"]')).toBeVisible();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/spaces.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // The switcher in the avatar's menu: Files opens the chosen space.
  const spaces = page.getByRole("menuitem", { name: /^Space: / });
  await avatar.click();
  await expect(spaces).toHaveAccessibleName("Space: Ada’s corner. Change space");
  await spaces.click();
  await expect(page.getByRole("option", { name: "Ada’s corner", exact: true })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  // The server finds it by a part of its name.
  await page.getByRole("textbox", { name: "Search this list" }).fill("love");
  await expect(page.getByRole("option", { name: "Ada’s corner", exact: true })).toHaveCount(0);
  await page.getByRole("option", { name: "Lovelace family", exact: true }).click();
  // The avatar's menu lists the same places: wait until it has closed.
  await expect(spaces).toHaveCount(0);
  await openMenuItem("Files");
  await expect(page.getByRole("heading", { name: "Lovelace family", exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Back to the personal space, renamed back: its name is the translated default again.
  await avatar.click();
  await expect(spaces).toHaveAccessibleName("Space: Lovelace family. Change space");
  await spaces.click();
  await page.getByRole("option", { name: "Ada’s corner", exact: true }).click();
  await expect(spaces).toHaveCount(0);
  await openAccount("My Bragnan");
  await openSection(page, "People");
  await dialog.getByRole("button", { name: "Edit Ada’s corner" }).click();
  const back = page.getByRole("form", { name: "Edit Ada’s corner" });
  await back.getByRole("textbox", { name: "Name" }).fill("Personal");
  await back.getByRole("button", { name: "Save" }).click();
  await expect(dialog.getByRole("group", { name: "Personal" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("team: a knowledge base, a shared document, an account deactivated and the audit log", async ({
  browser,
}) => {
  // Ada keeps the knowledge base of the space made in the story above.
  await openMenuItem("Memory");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("tab", { name: "Knowledge base" }).click();
  await expect(dialog.getByRole("heading", { name: "Knowledge base of Lovelace family" })).toBeVisible();
  await dialog.locator('input[type="file"]').setInputFiles({
    name: "house-rules.md",
    mimeType: "text/markdown",
    buffer: Buffer.from("# House rules\n\nThe library at Newstead Abbey is open to guests after six.\n"),
  });
  const documents = dialog.getByRole("list", { name: "Documents of the knowledge base" });
  await expect(documents).toContainText("house-rules.md");
  await expect(documents.getByText("Ready", { exact: true })).toBeVisible({ timeout: 30_000 });
  await dialog.getByRole("textbox", { name: "Search the knowledge base" }).fill("library guests");
  const passages = dialog.getByRole("list", { name: "Passages found" });
  await expect(passages).toContainText("open to guests after six");
  await expect(passages).not.toContainText("# House rules");
  await expect(passages.locator("mark").first()).toHaveText(/library|guests/i);
  await page.screenshot({ path: "e2e/.results/knowledge-base.png" });

  // A personal document goes to the space only when shared, in a Bragnan window.
  await dialog.getByRole("tab", { name: "Documents" }).click();
  await dialog.locator('input[type="file"]').setInputFiles({
    name: "menu.md",
    mimeType: "text/markdown",
    buffer: Buffer.from("# Menu\n\nRoast partridge on Sunday.\n"),
  });
  const row = dialog.getByRole("listitem").filter({ hasText: "menu.md" });
  await expect(row.getByText("Ready", { exact: true })).toBeVisible({ timeout: 30_000 });
  // Not forced: what arrives meanwhile (a notification, the state of the document) is waited for.
  await row.getByRole("switch", { name: "Share" }).click();
  const share = page.getByRole("form", { name: "Share a document" });
  await expect(share.getByRole("combobox", { name: "Share with" })).toHaveText("Lovelace family");
  await share.getByRole("button", { name: "Share", exact: true }).click();
  await expect(row.getByText("Shared in Lovelace family")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Lord Byron, a member of the space, finds both.
  const byron = await (await browser.newContext()).newPage();
  const signIn = async () => {
    await byron.goto("/login");
    await byron.getByRole("textbox", { name: "Email", exact: true }).fill("byron@example.test");
    await byron
      .getByRole("textbox", { name: "Password", exact: true })
      .fill("a long passphrase for the poet");
    const answer = byron.waitForResponse((r) => r.url().includes("/api/v1/auth/login"));
    await byron.getByRole("button", { name: "Sign in", exact: true }).click();
    return (await answer).status();
  };
  expect(await signIn()).toBe(200);
  await byron.getByRole("button", { name: /Open menu|Close menu/ }).click();
  await byron.getByRole("menuitem", { name: "Memory" }).click();
  const memory = byron.getByRole("dialog");
  await memory.getByRole("tab", { name: "Knowledge base" }).click();
  await expect(memory.getByRole("list", { name: "Documents of the knowledge base" })).toContainText(
    "Added by Ada Lovelace",
  );
  await memory.getByRole("tab", { name: "Documents" }).click();
  await expect(memory.getByText("menu.md")).toBeVisible();
  await byron.context().close();

  // Administration: Lord Byron's account is deactivated, then reactivated, after a confirmation.
  await openAccount("Administration");
  await openSection(page, "Members");
  const accounts = page.getByRole("list", { name: "Accounts" });
  const account = accounts.getByRole("listitem").filter({ hasText: "byron@example.test" });
  const own = accounts.getByRole("listitem").filter({ hasText: email });
  await expect(own.getByRole("button", { name: "Deactivate" })).toBeDisabled();
  await expect(own.getByRole("button", { name: /^Change role/ })).toBeDisabled();
  await account.getByRole("button", { name: "Deactivate" }).click();
  const confirm = page.getByRole("dialog", { name: "Deactivate an account" });
  await confirm.getByRole("button", { name: "Deactivate" }).click();
  await expect(page.getByText("Lord Byron’s account is deactivated.")).toBeVisible();
  await expect(account.getByText("Deactivated", { exact: true })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/accounts.png" });

  const refused = await (await browser.newContext()).newPage();
  await refused.goto("/login");
  await refused.getByRole("textbox", { name: "Email", exact: true }).fill("byron@example.test");
  await refused
    .getByRole("textbox", { name: "Password", exact: true })
    .fill("a long passphrase for the poet");
  const answer = refused.waitForResponse((r) => r.url().includes("/api/v1/auth/login"));
  await refused.getByRole("button", { name: "Sign in", exact: true }).click();
  expect((await answer).status()).toBe(401);
  await expect(refused).toHaveURL(/\/login$/);
  await refused.context().close();

  await account.getByRole("button", { name: "Reactivate" }).click();
  await page
    .getByRole("dialog", { name: "Reactivate an account" })
    .getByRole("button", { name: "Reactivate" })
    .click();
  await expect(page.getByText("Lord Byron can sign in again.")).toBeVisible();

  // The audit log says who did it, filtered by action.
  await openSection(page, "Audit log");
  await page.getByRole("combobox", { name: "Action" }).click();
  await page.getByRole("option", { name: "Deactivated an account" }).click();
  const entries = page.getByRole("list", { name: "Audit entries" });
  await expect(entries).toContainText("Deactivated an account: Lord Byron");
  await expect(entries).toContainText("By Ada Lovelace");
  // Another account may have been closed before, by a company directory: that one is here once.
  await expect(entries.getByRole("listitem").filter({ hasText: "Lord Byron" })).toHaveCount(1);
  await page.screenshot({ path: "e2e/.results/audit-log.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("roles: one written from a provided one, given to somebody, who sees what it leaves out", async ({
  browser,
}) => {
  await openAccount("Administration");
  await openSection(page, "Roles");
  // The provided ones open, and cannot change.
  await expect(page.getByTestId("role-owner").getByText("Your role")).toBeVisible();
  await page.getByRole("button", { name: "Open: Guest" }).click();
  const guest = page.getByRole("form", { name: "Guest" });
  await expect(guest.getByRole("switch", { name: "Give Bragnan work" })).toBeDisabled();
  await expect(guest.getByRole("button", { name: "Save" })).toHaveCount(0);
  await guest.getByRole("button", { name: "Duplicate" }).click();

  const form = page.getByRole("form", { name: "New role" });
  await form.getByRole("textbox", { name: "Name", exact: true }).fill("Trainee");
  await form.getByRole("textbox", { name: "Description" }).fill("People here for a few weeks.");
  await form.getByRole("switch", { name: "Add and change things" }).click();
  await form.getByRole("textbox", { name: "Requests at once" }).fill("2");
  await page.screenshot({ path: "e2e/.results/role-form.png" });
  await form.getByRole("button", { name: "Create the role" }).click();
  await expect(page.getByText("The role “Trainee” is ready to give.")).toBeVisible();
  await expect(page.getByTestId("role-own")).toContainText("2 requests at once");

  const give = async (role: string) => {
    await openSection(page, "Members");
    await page.getByRole("button", { name: "Change role: Lord Byron" }).click();
    const window = page.getByRole("form", { name: "Role of Lord Byron" });
    await window.getByRole("combobox", { name: "Role" }).click();
    await page.getByRole("option", { name: new RegExp(`^${role}`) }).click();
    await window.getByRole("button", { name: "Give this role" }).click();
    await expect(page.getByText(`Lord Byron now has the role ${role}.`)).toBeVisible();
  };
  await give("Trainee");

  // Lord Byron writes his things, and cannot give Bragnan work: the screen says why.
  const byron = await (await browser.newContext()).newPage();
  await byron.goto("/login");
  await byron.getByRole("textbox", { name: "Email", exact: true }).fill("byron@example.test");
  await byron.getByRole("textbox", { name: "Password", exact: true }).fill("a long passphrase for the poet");
  await byron.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(byron.getByText("Your role does not let you ask Bragnan for work.")).toBeVisible();
  await byron.goto("/account/general");
  const mine = byron.getByTestId("my-role");
  await expect(mine).toContainText("Your role here: Trainee");
  await expect(mine).toContainText("Give Bragnan work");
  await byron.screenshot({ path: "e2e/.results/my-role.png" });
  // Administration is not his, by its address either.
  await byron.goto("/admin/roles");
  await expect(byron.getByText("Your role opens nothing of Administration.")).toBeVisible();
  await byron.context().close();

  await give("Member");
  await openSection(page, "Roles");
  await page.getByRole("button", { name: "Delete: Trainee" }).click();
  await page
    .getByRole("dialog", { name: "Are you sure?" })
    .getByRole("button", { name: "Delete", exact: true })
    .click();
  await expect(page.getByTestId("role-own")).toHaveCount(0);
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("settings asked for: a member sends one to the administrators, who accept it, and hears about it", async ({
  browser,
}) => {
  // Lord Byron, on a phone, in the dark.
  const byron = await (
    await browser.newContext({ viewport: { width: 390, height: 844 }, colorScheme: "dark" })
  ).newPage();
  await byron.goto("/login");
  await byron.getByRole("textbox", { name: "Email", exact: true }).fill("byron@example.test");
  await byron.getByRole("textbox", { name: "Password", exact: true }).fill("a long passphrase for the poet");
  await byron.getByRole("button", { name: "Sign in", exact: true }).click();
  await byron
    .getByRole("textbox", { name: "Message Bragnan" })
    .fill(
      'My poems are too large. [[tool:propose_setting {"id":"max_upload","values":{"value":3000},"reason":"To send the poems"}]]',
    );
  await byron.getByRole("button", { name: "Send", exact: true }).click();
  // It is not his to change, nor to know what it is now.
  const card = byron.getByTestId("proposal");
  await expect(card).toContainText("To send the poems", { timeout: 30_000 });
  await expect(card).toContainText("3000");
  await expect(card).not.toContainText("→");
  await expect(card.getByRole("button", { name: "Accept", exact: true })).toHaveCount(0);
  await byron.screenshot({ path: "e2e/.results/proposal-ask-phone.png" });
  await card.getByRole("button", { name: "Ask an administrator" }).click();
  await expect(card).toContainText("Sent to your administrators");

  // Ada finds it in her inbox, with who asks, what it is now and what it would be.
  await page.goto("/inbox");
  const asked = page.getByRole("list", { name: "Asked by people" });
  await expect(asked).toContainText("Lord Byron asks for this");
  await expect(asked).toContainText("To send the poems");
  await expect(asked).toContainText("→ 3000");
  await page.screenshot({ path: "e2e/.results/proposal-inbox.png" });
  await asked.getByRole("button", { name: "Accept", exact: true }).click();
  await expect(asked).toHaveCount(0);

  // He is told, and his request can go on.
  await byron.reload();
  await expect(card).toContainText("Accepted: Largest file", { timeout: 30_000 });
  await byron.goto("/inbox");
  await expect(byron.getByText("Accepted: Largest file")).toBeVisible();
  await byron.context().close();
  await page.goto("/");
});

test("chats: a group for the members of a shared space, answered with its things alone", async () => {
  const telegram = `http://127.0.0.1:${process.env.TELEGRAM_PORT ?? "18091"}`;
  const ada = "4242002";
  const group = "-1004242002";
  const write = (chat_id: string, text: string, more: object = {}) =>
    fetch(`${telegram}/control/message`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ chat_id, text, ...more }),
    });
  const inGroup = (text: string, from = ada) => write(group, text, { from, title: "Family dinner" });
  type Sent = { method: string; body: { text?: string } };
  const said = async (chat_id: string): Promise<string[]> => {
    const sent: Sent[] = await (await fetch(`${telegram}/control/sent?chat_id=${chat_id}`)).json();
    return sent.map((m) => m.body.text ?? "");
  };
  const turn = async (on: boolean) => {
    await page.goto("/admin/features");
    const panel = page.getByRole("dialog", { name: "Administration" });
    await panel.getByRole("searchbox", { name: "Search a feature" }).fill("Shared spaces in groups");
    const feature = panel.getByRole("listitem").first();
    await feature.getByRole("switch").click();
    await expect(feature.getByRole("switch")).toBeChecked({ checked: on });
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
  };
  await turn(true);

  // Their own chat first, then a group they write in.
  await openAccount("My Bragnan");
  const mine = page.getByRole("dialog", { name: "My Bragnan" });
  await openSection(mine, "Chats");
  const row = mine
    .getByRole("region", { name: "Chat apps" })
    .getByRole("listitem")
    .filter({ hasText: "Telegram" })
    .first();
  await row.getByRole("button", { name: "Link" }).click();
  const code = (await row.getByLabel("Link code").textContent())?.trim() ?? "";
  await write(ada, `/start ${code}`);
  await expect(row).toContainText("Linked to @ada_e2e", { timeout: 20_000 });
  await row.getByRole("button", { name: "Connect a group" }).click();
  const step = row.getByText(/^Write \/\S+ in the group\.$/);
  const command = /\/\S+/.exec((await step.textContent()) ?? "")?.[0] ?? "";
  await inGroup(command);
  await expect(row.getByText("Family dinner", { exact: true })).toBeVisible({ timeout: 20_000 });
  await row.getByRole("button", { name: "Connect a group" }).click();

  // Tied to a space: who is answered, and who reads, is said before.
  await row.getByRole("combobox", { name: "What this group is about" }).click();
  await page.getByRole("option", { name: /^Lovelace family/ }).click();
  await confirmWith("Tie to this space", "Tie Family dinner to Lovelace family?");
  await expect(page.getByText("This group is now about Lovelace family.")).toBeVisible();
  const about = row.getByText("Members are answered when they mention the assistant", { exact: false });
  await expect(about).toBeVisible();
  await expect(row.getByRole("combobox", { name: "What your assistant answers" })).toHaveCount(0);
  await about.scrollIntoViewIfNeeded();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/group-of-a-space.png" });

  // Somebody without an account gets silence; a member who mentions the assistant is answered.
  await inGroup("@bragnan_e2e_bot [[say]] Not for a stranger.", "999");
  await inGroup("[[say]] Not called.");
  await inGroup("@bragnan_e2e_bot What is left to do? [[say]] The cake and the candles.");
  await expect
    .poll(async () => (await said(group)).join("\n"), { timeout: 40_000 })
    .toContain("The cake and the candles.");
  expect((await said(group)).join("\n")).not.toMatch(/Not for a stranger|Not called/);

  // Back to their own things, then nothing is left of it.
  await row.getByRole("combobox", { name: "What this group is about" }).click();
  await page.getByRole("option", { name: /^Your own things/ }).click();
  await expect(page.getByText("This group is about your own things again.")).toBeVisible();
  await row.getByRole("button", { name: "Unlink" }).click();
  await confirmWith("Unlink");
  await expect(row).toContainText("Not linked");
  await page.keyboard.press("Escape");
  await expect(mine).toHaveCount(0);
  await turn(false);
});

test("writing together: two people in the same note, their cursors, undoing one's own and saving", async ({
  browser,
}) => {
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const csrf = (await page.context().cookies()).find((c) => c.name === "bragnan_csrf")?.value ?? "";
  const headers = { "x-csrf-token": csrf };
  const me = (await (await page.request.get("/api/v1/me")).json()) as {
    workspaces: { id: string; kind: string }[];
  };
  const family = me.workspaces.find((w) => w.kind === "family")!.id;
  const made = await page.request.post(`/api/v1/files/upload?name=Holidays.md&workspace_id=${family}`, {
    headers: { ...headers, "content-type": "application/octet-stream" },
    data: Buffer.from("# Holidays\n\nWhere do we go this summer?\n"),
  });
  expect(made.status()).toBe(201);
  const { id } = (await made.json()) as { id: string };

  const byron = await (await browser.newContext()).newPage();
  await byron.goto("/login");
  await byron.getByRole("textbox", { name: "Email", exact: true }).fill("byron@example.test");
  await byron.getByRole("textbox", { name: "Password", exact: true }).fill("a long passphrase for the poet");
  await byron.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(byron.getByRole("textbox", { name: "Message Bragnan" })).toBeVisible();

  const field = { name: "Text of Holidays.md" };
  const mine = page.getByRole("textbox", field);
  const his = byron.getByRole("textbox", field);
  await page.goto(`/files/${id}/edit`);
  await expect(mine).toBeEditable();
  await byron.goto(`/files/${id}/edit`);
  await expect(his).toBeEditable();
  await expect(page.getByText("Lord Byron is in this file too.", { exact: false })).toBeVisible();
  await expect(byron.getByText("Ada Lovelace is in this file too.", { exact: false })).toBeVisible();

  // Both type at the same time, at two places: nothing of either is lost, and each keeps their place.
  await mine.press("ControlOrMeta+End");
  await his.press("ControlOrMeta+Home");
  await Promise.all([
    mine.pressSequentially("- The coast of Brittany\n- A week in the mountains\n", { delay: 15 }),
    his.pressSequentially("To decide before Sunday\n\n", { delay: 20 }),
  ]);
  const both =
    "To decide before Sunday\n\n# Holidays\n\nWhere do we go this summer?\n- The coast of Brittany\n- A week in the mountains\n";
  await expect(mine).toHaveValue(both);
  await expect(his).toHaveValue(both);
  await expect(page.locator(".edit-mark-name")).toHaveText("Lord Byron");
  await page.screenshot({ path: "e2e/.results/together.png" });

  // Taking back takes back one's own words.
  await his.press("ControlOrMeta+z");
  await expect(his).not.toHaveValue(/To decide before Sunday/);
  await expect(his).toHaveValue(/A week in the mountains/);
  await expect(mine).not.toHaveValue(/To decide before Sunday/);

  // One saves for both.
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText("Saved as version 2")).toBeVisible();
  await expect(byron.getByRole("status").filter({ hasText: "Everything is saved" })).toBeVisible();

  // What was typed and not saved is there for whoever opens the file later.
  await his.press("ControlOrMeta+End");
  await his.pressSequentially("- Greece\n");
  await expect(mine).toHaveValue(/- Greece\n$/);
  await byron.context().close();
  await page.reload();
  await expect(mine).toHaveValue(/- Greece\n$/);
  const back = page.getByText("What was written here and not saved is back.");
  // The other one is only gone after a silence, when their browser closed without a word.
  await expect(back).toBeVisible({ timeout: 60_000 });
  await page.getByRole("button", { name: "Undo it for everyone" }).click();
  await confirmWith("Undo it for everyone");
  await expect(mine).toHaveValue(/A week in the mountains\n$/);

  await page.goto("/");
  expect((await page.request.delete(`/api/v1/files/${id}`, { headers })).ok()).toBe(true);
  expect((await page.request.delete(`/api/v1/files/${id}/forever`, { headers })).status()).toBe(204);
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("autonomy: a mode says what it changes, then applies; what always asks is taken off with its warning", async () => {
  await openAccount("Administration");
  await openSection(page, "Autonomy");
  const panel = page.getByRole("dialog");
  await expect(panel.getByText("Now: Careful")).toBeVisible();

  // Choosing shows what would change; nothing has yet.
  await panel.getByTestId("mode-picker").getByText("Free for administrators", { exact: true }).click();
  const changes = panel.getByRole("region", { name: "What “Free for administrators” changes" });
  await expect(changes).toContainText("The people who run this instance");
  await expect(panel.getByText("Now: Careful")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/autonomy-preview.png" });
  // Where there is a code sandbox, the mode also offers to open what is closed in it. The stories
  // after this one expect it closed, and going back to careful leaves it as it is.
  const opens = changes.getByRole("checkbox", { name: /^Also open what is closed in the code sandbox/ });
  if ((await opens.count()) > 0) await opens.uncheck();
  await changes.getByRole("button", { name: "Apply this mode" }).click();
  await expect(panel.getByText("Now: Free for administrators")).toBeVisible();
  await expect(changes).toHaveCount(0);

  // Taking something off the list asks first, and the warning stays.
  const erase = panel.getByRole("switch", { name: "Deleting for good" });
  await erase.click();
  const sure = page.getByRole("dialog", { name: "Are you sure?" });
  await expect(sure).toContainText("Nothing brings them back.");
  // Escape answers no, and closes the question alone.
  await page.keyboard.press("Escape");
  await expect(sure).toHaveCount(0);
  await expect(erase).toBeChecked();
  await erase.click();
  await sure.getByRole("button", { name: "Stop asking" }).click();
  await expect(erase).not.toBeChecked();
  await expect(panel.getByRole("alert").filter({ hasText: "Nothing brings them back." })).toBeVisible();
  await expect(panel.getByText("Now: your own settings")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/autonomy.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  // Permissions say it where each action is listed.
  await page.goto("/account/permissions");
  await expect(page.getByText("Here Bragnan acts on its own")).toBeVisible();
  await page.getByTestId("tools-tasks").getByRole("button").first().click();
  await expect(page.getByTestId("tool-delete_task")).toContainText("Now: runs on its own");

  // Back to careful, as the stories after this one expect.
  await page.goto("/admin/autonomy");
  await page.getByTestId("mode-picker").getByText("Careful", { exact: true }).click();
  await expect(page.getByText("Asks again: Deleting for good")).toBeVisible();
  await page.getByRole("button", { name: "Apply this mode" }).click();
  await expect(page.getByText("Now: Careful")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("search: Ctrl K finds settings sections, files, requests and memories; settings list their sections on the left", async () => {
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.keyboard.press("Control+k");
  const spot = page.getByRole("dialog", { name: "Search" });
  const search = spot.getByRole("textbox", {
    name: "Search places, settings, requests, memories, files, tasks, people…",
  });
  await expect(search).toBeFocused();
  // Words from inside a section find it.
  await search.fill("quiet hours");
  await expect(spot.getByRole("button", { name: /^Notifications/ })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/search.png", fullPage: true });
  await page.keyboard.press("Enter");
  await expect(page.getByRole("tab", { name: "Notifications" })).toHaveAttribute("aria-selected", "true");
  // Notifications are about you: they live in My Bragnan.
  const sections = page.getByRole("tablist", { name: "Chats and notifications" });
  await expect(sections).toHaveAttribute("aria-orientation", "vertical");
  await page.mouse.move(0, 0);
  await page.waitForTimeout(400); // let the panel finish fading in
  await page.screenshot({ path: "e2e/.results/settings-sections.png", fullPage: true });
  await page.getByRole("dialog").getByRole("button", { name: "Close" }).first().click();
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Live results: a file by name opens in Files.
  await page
    .getByRole("button", { name: /^Search/ })
    .first()
    .click();
  await search.fill("Q3 notes");
  await spot.getByRole("button", { name: /^Q3 notes\.txt/ }).click();
  await expect(page.getByRole("dialog").getByRole("heading", { name: "Q3 notes.txt" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // A memory opens Memory with the same words searched.
  await page.keyboard.press("Control+k");
  await search.fill("Lyon");
  await spot.getByRole("button", { name: /^The user lives in Lyon/ }).click();
  const memory = page.getByRole("dialog");
  await expect(memory.getByRole("textbox", { name: "Search memory and documents" })).toHaveValue("Lyon");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // A past request shows its result again on the main screen.
  await page.keyboard.press("Control+k");
  await search.fill("picnic");
  await spot.getByRole("button", { name: /^Plan a picnic for Sunday/ }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByRole("region", { name: "Your request" })).toContainText("Plan a picnic for Sunday");
});

test("addresses: a link opens its screen, also after signing in; a reload keeps it; an unknown one says so", async ({
  browser,
}) => {
  const id = await newTask("Renew the domain name");
  const dialog = page.getByRole("dialog");
  // A link of an old email becomes the address the task has now.
  await page.goto(`/?task=${id}`);
  await expect(page).toHaveURL(new RegExp(`/tasks/${id}$`));
  await expect(dialog.getByRole("textbox", { name: "Title", exact: true })).toHaveValue(
    "Renew the domain name",
  );
  await page.reload();
  await expect(dialog.getByRole("textbox", { name: "Title", exact: true })).toHaveValue(
    "Renew the domain name",
  );
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);

  // A request keeps its address, with what was asked.
  await send("Where does a reload bring me?");
  await expect(page).toHaveURL(/\/requests\/[0-9a-f-]{36}$/);
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  await page.reload();
  await expect(page.getByRole("region", { name: "Your request" })).toContainText(
    "Where does a reload bring me?",
  );

  // Someone signed out comes back to the address they asked for.
  const guest = await (await browser.newContext()).newPage();
  await guest.goto("/admin/domains");
  await expect(guest).toHaveURL(`/login?next=${encodeURIComponent("/admin/domains")}`);
  await guest.getByRole("textbox", { name: "Email", exact: true }).fill(email);
  await guest.getByRole("textbox", { name: "Password", exact: true }).fill(password);
  await guest.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(guest).toHaveURL(/\/admin\/domains$/);
  await expect(guest.getByRole("tab", { name: "Domains" })).toHaveAttribute("aria-selected", "true");

  const missing = await guest.goto("/admin/nowhere");
  expect(missing?.status()).toBe(404);
  await expect(guest.getByRole("heading", { name: "This page does not exist" })).toBeVisible();
  await guest.context().close();
  await page.goto("/");
});

test("scrolling: a menu stays where it is, what it opens starts at its top, and a reload shows the choice", async () => {
  const size = page.viewportSize()!;
  // Short enough for every list to be longer than its room.
  await page.setViewportSize({ width: 1280, height: 560 });
  // A page that an earlier story scrolled opens where it was left, on purpose (lib/scrollMemory.ts): here, none was opened.
  await page.evaluate(() => sessionStorage.removeItem("bragnan.scroll"));
  const dialog = page.getByRole("dialog");
  // What a menu and the content under it look like now, from the tab that is chosen.
  const seen = () =>
    dialog.evaluate((root) => {
      const tab = root.querySelector('[role="tablist"] [role="tab"][aria-selected="true"]')!;
      const scrolls = (el: Element | null): Element | null =>
        !el || el === root
          ? null
          : /auto|scroll/.test(getComputedStyle(el).overflowY) && el.scrollHeight > el.clientHeight
            ? el
            : scrolls(el.parentElement);
      const at = tab.getBoundingClientRect();
      const room = (scrolls(tab) ?? root).getBoundingClientRect();
      const panel = root.querySelector('[role="tabpanel"]');
      return {
        tab: Math.round(at.top),
        inSight: at.top >= room.top - 1 && at.bottom <= room.bottom + 1,
        content: Math.round(scrolls(panel?.firstElementChild ?? null)?.scrollTop ?? 0),
      };
    });
  const trouble: string[] = [];
  for (const screen of [
    "account",
    "admin",
    "memory",
    "files",
    "calendar",
    "vault",
    "apps",
    "skills",
    "activity",
  ]) {
    await page.goto(`/${screen}`);
    await expect(dialog).toBeVisible();
    const tabs = dialog.getByRole("tablist").first().getByRole("tab");
    if ((await tabs.count().catch(() => 0)) === 0) {
      await page.waitForTimeout(500);
      if ((await tabs.count()) === 0) continue;
    }
    const count = await tabs.count();
    // From one end to the other, then in the middle.
    for (const i of [count - 1, Math.floor(count / 2)]) {
      const tab = tabs.nth(i);
      await tab.scrollIntoViewIfNeeded();
      const before = Math.round((await tab.boundingBox())!.y);
      await tab.click();
      await expect(tab).toHaveAttribute("aria-selected", "true");
      const name = `${screen}, ${(await tab.innerText()).trim()}`;
      await expect(dialog.getByRole("tabpanel").first()).toBeVisible();
      const now = await seen();
      if (Math.abs(now.tab - before) > 2)
        trouble.push(`${name}: the menu moved from ${before} to ${now.tab}`);
      if (now.content > 1) trouble.push(`${name}: opened ${now.content} px down`);
      await page.reload();
      await expect(tab).toHaveAttribute("aria-selected", "true");
      if (!(await seen()).inSight) trouble.push(`${name}: out of sight after a reload`);
    }
  }
  expect(trouble).toEqual([]);
  await page.setViewportSize(size);
  await page.goto("/");
});

test("stats: totals, day by day with a table view, breakdowns, everyone and a CSV export", async () => {
  await openMenuItem("Statistics");
  const dialog = page.getByRole("dialog");
  // Earlier tests ran the agent: there are model calls and runs to show.
  await expect(dialog.getByText("Cost", { exact: true }).first()).toBeVisible();
  await expect(dialog.getByRole("img", { name: /per day/ })).toBeVisible();
  await dialog.getByRole("button", { name: "Table" }).click();
  await expect(dialog.getByRole("columnheader", { name: "Day" })).toBeVisible();
  await dialog
    .locator("label")
    .filter({ hasText: /^Runs$/ })
    .click();
  await dialog
    .locator("label")
    .filter({ hasText: /^7 days$/ })
    .click();
  await dialog.getByRole("switch", { name: "Everyone on this instance" }).click();
  await expect(dialog.getByRole("switch", { name: "Everyone on this instance" })).toBeChecked();
  await dialog
    .locator("label")
    .filter({ hasText: /^Person$/ })
    .click();
  await expect(dialog.getByRole("columnheader", { name: "Person" })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/stats.png" });

  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  const download = page.waitForEvent("download");
  await dialog.getByRole("button", { name: "Export" }).click();
  await page.getByRole("menuitem", { name: "Usage as CSV" }).click();
  const file = await download;
  expect(file.suggestedFilename()).toMatch(/^bragnan-usage-.*\.csv$/);
  const csv = await readFile(await file.path(), "utf8");
  expect(csv.split("\n")[0]).toContain("day,workspace,person,agent,provider,model,calls");
  await dialog.getByRole("button", { name: "Close", exact: true }).first().click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("health: checks with their status, a guided action and a redacted diagnostics download", async () => {
  await openMenuItem("Health");
  const dialog = page.getByRole("dialog");
  const list = dialog.getByRole("list", { name: "Checks" });
  await expect(list).toBeVisible();
  // The database is up and the worker reports; backups are never claimed to be fine.
  await expect(dialog.getByTestId("health-database")).toHaveAttribute("data-status", "ok");
  await expect(dialog.getByTestId("health-worker")).toHaveAttribute("data-status", "ok", { timeout: 30_000 });
  await expect(dialog.getByTestId("health-backups")).toHaveAttribute("data-status", "warning");
  await expect(dialog.getByTestId("health-backups")).toContainText("No backup has been made yet.");
  await expect(dialog.getByTestId("health-own_sign_in")).toBeVisible();
  // The server itself, and nothing that Bragnan stopped trying (ADR-0127).
  await expect(dialog.getByTestId("health-host")).toContainText("processor");
  await expect(dialog.getByTestId("health-given_up")).toHaveAttribute("data-status", "ok");
  // What makes Bragnan more useful, set up or not (ADR-0141).
  await expect(dialog.getByTestId("health-web_search")).toHaveAttribute("data-status", /^(ok|off)$/);
  await expect(dialog.getByTestId("health-memory_search")).toHaveAttribute("data-status", /^(ok|off)$/);
  await expect(dialog.getByTestId("health-chat_apps")).toHaveAttribute("data-status", "ok");
  await expect(dialog.getByTestId("health-chat_apps")).toContainText("Telegram");
  await page.screenshot({ path: "e2e/.results/health.png" });
  // How the instance is set up (ADR-0198): a choice made on purpose no longer asks for care, until it is taken back.
  const views = dialog.getByRole("radiogroup", { name: "Which checks" });
  await views.getByText("Security", { exact: true }).click();
  await expect(dialog.getByTestId("health-database")).toHaveCount(0);
  await expect(dialog.getByTestId("health-own_access")).toHaveAttribute("data-status", "ok");
  const administrators = dialog.getByTestId("health-admins_sign_in");
  await expect(administrators).toHaveAttribute("data-status", "warning");
  await administrators.getByRole("button", { name: "Leave it as it is" }).click();
  await expect(administrators).toHaveAttribute("data-status", "accepted");
  await expect(administrators).toContainText("It comes back when it changes.");
  await page.screenshot({ path: "e2e/.results/health-security.png" });
  await administrators.getByRole("button", { name: "Look at it again" }).click();
  await expect(administrators).toHaveAttribute("data-status", "warning");
  await views.getByText("Everything", { exact: true }).click();
  await dialog.getByTestId("health-chat_apps").scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/health-optional.png" });

  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  const download = page.waitForEvent("download");
  await dialog.getByRole("button", { name: "Download diagnostics" }).click();
  const file = await download;
  expect(file.suggestedFilename()).toBe("bragnan-diagnostics.json");
  const doc = JSON.parse(await readFile(await file.path(), "utf8"));
  expect(doc.checks.length).toBeGreaterThan(5);
  const text = JSON.stringify(doc);
  expect(text).not.toContain("postgres://");
  expect(text).not.toContain(email);

  // A check that needs a fix opens the page that fixes it.
  await dialog.getByTestId("health-backups").getByRole("button", { name: "Open backups" }).click();
  await expect(page.getByRole("dialog").getByRole("tab", { name: "Server", exact: true })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("updates: off until a signed release list is set up, with how to turn them on", async () => {
  await openAccount("Administration");
  const dialog = page.getByRole("dialog");
  await openSection(dialog, "Updates");
  await expect(dialog.getByText("Update checks are not set up on this server.")).toBeVisible();
  await expect(dialog.getByText(/BRAGNAN_UPDATE_PUBLIC_KEY/)).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Check now" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("settings of the server: a service and a limit set in the app, used at once, and what the server decides", async () => {
  await openAccount("Administration");
  const dialog = page.getByRole("dialog").first();
  const sections = dialog.getByRole("tablist", { name: "Administration sections" });

  // A limit has its value in words, and goes back to its default.
  await openSection(dialog, "Limits and retention");
  const trash = dialog.getByTestId("option-trash");
  await expect(trash).toContainText("30 days");
  await trash.getByRole("button", { name: "Change: Trash" }).click();
  const limit = page.getByRole("dialog", { name: "Trash" });
  await expect(limit).toContainText("Between 1 and 3650. Default: 30.");
  await limit.getByRole("textbox", { name: "Trash" }).fill("0");
  await limit.getByRole("button", { name: "Save" }).click();
  await expect(limit).toContainText("This number is out of range.");
  await limit.getByRole("textbox", { name: "Trash" }).fill("7");
  await limit.getByRole("button", { name: "Save" }).click();
  await expect(limit).toHaveCount(0);
  await expect(trash).toContainText("7 days");
  await page.screenshot({ path: "e2e/.results/settings-limits.png" });
  await trash.getByRole("button", { name: "Back to default: Trash" }).click();
  await limit.getByRole("button", { name: "Back to default" }).click();
  await expect(trash).toContainText("30 days");

  // A service comes with its steps and the address to copy; a wrong secret is not saved.
  await openSection(dialog, "Connected services");
  const dropbox = dialog.getByTestId("option-dropbox");
  await expect(dropbox).toContainText("Not set up");
  await dropbox.getByRole("button", { name: "Set up: Dropbox" }).click();
  const form = page.getByRole("dialog", { name: "Dropbox" });
  await expect(form).toContainText("/api/v1/oauth/callback");
  await expect(form.getByRole("link", { name: "Open Dropbox App Console" })).toBeVisible();
  await expect(form.getByRole("button", { name: "Save" })).toBeDisabled();
  await form.getByRole("textbox", { name: "App key" }).fill("bragnan-e2e");
  await form.getByLabel("App secret").fill("wrong");
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form).toContainText("The service refused this.");
  await page.screenshot({ path: "e2e/.results/settings-service.png" });
  let results = await (await still()).include('[role="dialog"]').analyze();
  let serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await form.getByLabel("App secret").fill("e2e-secret");
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form).toHaveCount(0);
  await expect(dropbox.getByText("Set up", { exact: true })).toBeVisible();
  // The secret never comes back: it is kept unless another one is typed.
  await dropbox.getByRole("button", { name: "Change: Dropbox" }).click();
  await expect(form.getByLabel("App secret")).toHaveValue("");
  await expect(form).toContainText("One is saved. Leave empty to keep it.");
  await form.getByRole("button", { name: "Cancel" }).click();
  await expect(form).toHaveCount(0);

  // What the server's configuration sets is shown, and cannot be changed here.
  await openSection(dialog, "Single sign-on");
  const oidc = dialog.getByTestId("option-oidc");
  await expect(oidc).toContainText("Set on the server");
  await expect(oidc.getByRole("button")).toHaveCount(0);
  await openSection(dialog, "Network and trust");
  await expect(dialog.getByTestId("option-private_mail")).toContainText("Set on the server");
  await page.screenshot({ path: "e2e/.results/settings-network.png" });
  results = await (await still()).include('[role="dialog"]').analyze();
  serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Nothing was restarted: people can already connect their Dropbox, and no longer once it is removed.
  await openAccount("My Bragnan");
  const mine = page.getByRole("dialog");
  await openSection(mine, "Drives");
  await expect(mine.getByRole("button", { name: "Dropbox", exact: true })).toBeEnabled();
  // Google is not set up: an administrator has a button to the screen where it is.
  await mine.getByRole("button", { name: "Set it up" }).click();
  await expect(page).toHaveURL(/\/admin\/services$/);
  await dropbox.getByRole("button", { name: "Remove: Dropbox" }).click();
  await form.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(dropbox).toContainText("Not set up");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("server: add the antivirus through the manager, back up, and keep a ClamAV address only when it answers", async () => {
  await openAccount("Administration");
  const dialog = page.getByRole("dialog");
  await openSection(dialog, "Server");
  await expect(dialog.getByTestId("part-sandbox")).toContainText("Running");
  const antivirus = dialog.getByTestId("part-antivirus");
  await expect(antivirus).toContainText("3 GB");
  await page.screenshot({ path: "e2e/.results/server.png" });

  // Installing asks for the password when the sign-in is not recent, then follows the job.
  await antivirus.getByRole("button", { name: "Install" }).click();
  const job = page.getByRole("dialog", { name: "Install: Antivirus (ClamAV)" });
  await confirmed(job, "Start", () => expect(job.getByText("Done.")).toBeVisible({ timeout: 2_000 }));
  await job.getByRole("button", { name: "Close" }).filter({ hasText: "Close" }).click();
  await expect(antivirus).toContainText("Running", { timeout: 10_000 });

  // Its limit is chosen beside what it uses: never less than it starts with, and it starts again with the new one.
  const worker = dialog.getByTestId("memory-worker");
  await expect(worker).toContainText("2 GB");
  await worker.getByRole("button", { name: "Change the memory of: Work in the background (worker)" }).click();
  const change = page.getByRole("dialog", { name: "Change the memory: Work in the background (worker)" });
  const most = change.getByLabel("Memory at most");
  await most.fill("100");
  await expect(change.getByRole("button", { name: "Save" })).toBeDisabled();
  await most.fill("3072");
  await confirmed(change, "Save", () => expect(change.getByText("Done.")).toBeVisible({ timeout: 2_000 }));
  await change.getByRole("button", { name: "Close" }).filter({ hasText: "Close" }).click();
  await expect(worker).toContainText("3 GB", { timeout: 10_000 });
  await expect(worker).toContainText("Chosen here.");

  // A backup changes nothing that runs: no password.
  await dialog.getByRole("button", { name: "Back up now" }).click();
  const backup = page.getByRole("dialog", { name: "Back up now" });
  await expect(backup.getByLabel("Your password")).toHaveCount(0);
  await backup.getByRole("button", { name: "Start" }).click();
  // Its window is hidden: the screen says what runs, why nothing else can start, and leads back to it.
  await backup.getByRole("button", { name: "Hide (it goes on)" }).click();
  await expect(backup).toHaveCount(0);
  const running = dialog.getByTestId("running-job");
  await expect(running).toContainText("Back up now");
  await expect(antivirus.getByRole("button", { name: "Uninstall" })).toBeDisabled();
  await page.screenshot({ path: "e2e/.results/server-running-job.png" });
  await running.getByRole("button", { name: "See the progress" }).click();
  await expect(backup.getByText("Done.")).toBeVisible({ timeout: 20_000 });
  await backup.getByRole("button", { name: "Close" }).filter({ hasText: "Close" }).click();
  await expect(running).toHaveCount(0);
  await expect(dialog.getByTestId("last-job")).toContainText("Last job: “Back up now”");

  // An address where no ClamAV answers is refused, with the reason.
  await dialog.getByRole("button", { name: "Use a ClamAV server" }).click();
  const form = page.getByRole("dialog", { name: "Use a ClamAV server" });
  await form.getByLabel("Address of the ClamAV server").fill("127.0.0.1:9");
  await form.getByRole("button", { name: "Test and save" }).click();
  await expect(form.getByText("No ClamAV answered at this address.")).toBeVisible({ timeout: 15_000 });
  await page.keyboard.press("Escape");
  await expect(form).toHaveCount(0);

  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("server: without gVisor, the sandbox shows the whole command to run, with a button to copy it", async () => {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  // The same server, without gVisor.
  await page.route("**/api/v1/admin/server", async (route) => {
    const response = await route.fetch();
    const server = await response.json();
    server.status.gvisor = false;
    for (const part of server.status.components)
      if (part.component === "sandbox") Object.assign(part, { installed: false, running: false });
    await route.fulfill({ response, json: server });
  });
  // The page still holds the server it read before.
  await page.reload();
  await openAccount("Administration");
  const dialog = page.getByRole("dialog");
  await openSection(dialog, "Server");
  const sandbox = dialog.getByTestId("part-sandbox");
  const command = "sudo /opt/bragnan/install.sh component add sandbox --install-deps";
  await expect(sandbox.getByText(command, { exact: true })).toBeVisible();
  await expect(sandbox).toContainText("not inside a container");
  await expect(sandbox.getByRole("button", { name: "Install" })).toBeDisabled();
  await sandbox.getByRole("button", { name: "Copy" }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(command);
  // How many backups are kept is this server's own number.
  await expect(dialog.getByText("Kept now: the last 5 backups, not older than 30 days.")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/server-no-gvisor.png" });
  await page.unroute("**/api/v1/admin/server");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("local models: find one this server can run, download it, set it, use it, stop another and remove it", async () => {
  // The models' service is apps/web/e2e/fake-localai.mjs: nothing is downloaded, nothing runs.
  await openAccount("Administration");
  const dialog = page.getByRole("dialog").first();
  await openSection(dialog, "Local models");
  // No model yet: the screen opens on the catalog, with what the server has.
  await expect(dialog.getByTestId("local-models-machine")).toContainText("8 GB");
  await expect(dialog.getByRole("radio", { name: "Catalog" })).toBeChecked();
  const search = dialog.getByRole("textbox", { name: "Search" });
  await page.screenshot({ path: "e2e/.results/local-models-catalog.png" });

  // What cannot run here is left out, and shown with the reason when it is asked for.
  await search.fill("qwen3.5-397b");
  await expect(dialog.getByText("Nothing matches.")).toBeVisible();
  await dialog.locator("label").filter({ hasText: "Only what this server can run" }).click();
  const tooBig = dialog.getByTestId(/^local-model-qwen3\.5-397b/).first();
  await expect(tooBig.getByRole("button", { name: /^Download/ })).toBeDisabled();
  await tooBig.locator("[data-disabled-reason]").hover();
  await expect(page.getByRole("tooltip")).toContainText(/needs? about [\d.,]+ GB/i);
  await page.screenshot({ path: "e2e/.results/local-models-refused.png" });
  await dialog.locator("label").filter({ hasText: "Only what this server can run" }).click();

  // One that runs well: downloaded with one click, followed where it was asked for.
  await search.fill("lfm2.5-230m");
  const small = dialog.getByTestId("local-model-lfm2.5-230m");
  await expect(small.getByRole("img", { name: /^Runs well on this server/ })).toBeVisible();
  await small.getByRole("button", { name: "Download lfm2.5-230m" }).click();
  await confirmWith("Download", "Download lfm2.5-230m?");
  await expect(small.getByRole("progressbar", { name: "Downloading lfm2.5-230m" })).toBeVisible();

  // A second one waits for its turn, then is stopped.
  await search.fill("sd-1.5-ggml");
  const draws = dialog.getByTestId("local-model-sd-1.5-ggml");
  await draws.getByRole("button", { name: "Download sd-1.5-ggml" }).click();
  await confirmWith("Download", "Download sd-1.5-ggml?");
  await expect(draws.getByText("Waiting: models are downloaded one at a time.")).toBeVisible();
  await dialog
    .locator("label")
    .filter({ hasText: /^On this server$/ })
    .click();
  const mine = dialog.getByTestId("local-installed-lfm2.5-230m");
  await expect(mine).toBeVisible({ timeout: 30_000 });
  const second = dialog.getByTestId("local-install-sd-1.5-ggml");
  await expect(second.getByText(/^\d+%/)).toBeVisible({ timeout: 30_000 });
  await page.screenshot({ path: "e2e/.results/local-models-installed.png" });
  await second.getByRole("button", { name: "Cancel" }).click();
  await confirmWith("Stop", "Stop installing sd-1.5-ggml?");
  await expect(second).toHaveCount(0);
  await expect(mine).toContainText("Default");

  // Its settings are what the engine works out until somebody writes one, within its bounds.
  await mine.getByRole("button", { name: "Settings" }).click();
  const form = page.getByRole("dialog", { name: "Settings of lfm2.5-230m" });
  await expect(form.getByLabel("Size of the context, in tokens")).toHaveValue("");
  await form.getByLabel("Size of the context, in tokens").fill("16384");
  await page.screenshot({ path: "e2e/.results/local-models-settings.png" });
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form).toHaveCount(0);
  await mine.getByRole("button", { name: "Settings" }).click();
  await expect(form.getByLabel("Size of the context, in tokens")).toHaveValue("16384");
  await form.getByRole("button", { name: "Use the recommended values" }).click();
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form).toHaveCount(0);

  // How they share the memory.
  await dialog
    .locator("label")
    .filter({ hasText: /^Memory$/ })
    .click();
  await dialog.getByLabel("Models in memory at once").fill("2");
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(dialog.getByRole("button", { name: "Save" })).toBeDisabled();
  await expect(dialog.getByLabel("Models in memory at once")).toHaveValue("2");
  await page.screenshot({ path: "e2e/.results/local-models-memory.png" });

  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  // Everyone finds it among their models, under "This server".
  await dialog.getByRole("button", { name: "Close" }).first().click();
  await openAccount("My Bragnan");
  await openSection(page.getByRole("dialog"), "Models");
  await expect(page.getByRole("dialog").getByText("This server", { exact: true }).first()).toBeVisible();
  await expect(page.getByRole("dialog").getByRole("combobox").first()).toBeVisible();
  await page.screenshot({ path: "e2e/.results/local-models-provider.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Uninstalling the part says what happens to the models, and deletes them only when asked to.
  await openAccount("Administration");
  await openSection(dialog, "Local models");
  await dialog.getByRole("button", { name: "Uninstall" }).click();
  const gone = page.getByRole("dialog", { name: /^Uninstall/ });
  await expect(gone.getByRole("checkbox", { name: "Delete the downloaded models too" })).not.toBeChecked();
  await page.screenshot({ path: "e2e/.results/local-models-uninstall.png" });
  await gone.getByRole("button", { name: "Cancel" }).click();
  await expect(gone).toHaveCount(0);

  // Removed, it leaves the lists of models too.
  await mine.getByRole("button", { name: "Remove" }).click();
  const remove = page.getByRole("dialog", { name: "Remove lfm2.5-230m?" });
  await remove.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(remove).toHaveCount(0);
  await expect(mine).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("other machines for the sandbox: the steps are said, and a code that opens nothing is refused", async () => {
  await page.goto("/admin/instance");
  const card = page.getByRole("region", { name: "Other machines" });
  await expect(card).toContainText("No other machine: everything runs on this server.");
  await card.getByRole("button", { name: "Add a machine" }).click();
  const add = page.getByRole("dialog", { name: "Add a machine" });
  await expect(add.getByRole("listitem")).toHaveCount(3);
  const asked = add.getByLabel(/^Your password|^Password/);
  if (await asked.count()) await asked.fill(password);
  await add.getByRole("textbox", { name: "Code of the machine" }).fill("bgm_not-a-code");
  await add.getByRole("textbox", { name: "Name" }).fill("Workshop in the attic");
  await page.screenshot({ path: "e2e/.results/sandbox-machine.png" });
  await add.getByRole("button", { name: "Add a machine" }).click();
  await expect(add.getByRole("textbox", { name: "Code of the machine" })).toHaveAttribute(
    "aria-invalid",
    "true",
  );
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await add.getByRole("button", { name: "Cancel" }).click();
  await expect(add).toHaveCount(0);
  await expect(card).toContainText("No other machine: everything runs on this server.");
  await page.keyboard.press("Escape");
});

test("domains: add one with its DNS records, check it, use it for email, make it the main domain and remove it", async () => {
  // The stand-in resolver (fake-relaynest.mjs) publishes what an administrator would create at
  // their DNS host; the main domain (localhost here) has a public address there.
  const publish = async (type: string, name: string, value: string) => {
    const res = await fetch(`http://127.0.0.1:${process.env.RELAYNEST_PORT ?? "18101"}/dns-publish`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ type, name, value }),
    });
    expect(res.status).toBe(204);
  };
  await publish("A", "localhost", "203.0.113.10");

  await openAccount("Administration");
  const dialog = page.getByRole("dialog");
  await openSection(dialog, "Domains");
  await expect(dialog.getByTestId("main-domain")).toContainText("localhost");
  // Nothing but this computer opens that address: how to be reached without opening a port is said here.
  await expect(dialog.getByText("This address opens on the server only")).toBeVisible();
  await expect(dialog.getByText("No other domain yet.")).toBeVisible();

  // Adding: the name, then the records to create, each with what it is for.
  await dialog.getByRole("button", { name: "Add a domain" }).click();
  const add = page.getByRole("dialog", { name: "Add a domain" });
  await add.getByLabel(/^Domain/).fill("203.0.113.5");
  await add.getByRole("button", { name: "Continue" }).click();
  await expect(add.getByText("An IP address cannot be a domain here.")).toBeVisible();
  await add.getByLabel(/^Domain/).fill("WWW.Example.test");
  await add.getByRole("button", { name: "Continue" }).click();
  const ownership = add.getByTestId("domain-record-ownership-TXT");
  await expect(ownership).toContainText("_bragnan.www.example.test");
  const token = (await ownership.getByText(/^bragnan-verification=/).textContent()) ?? "";
  expect(token).toMatch(/^bragnan-verification=[0-9a-f]{32}$/);
  const address = add.getByTestId("domain-record-address-A");
  await expect(address).toContainText("203.0.113.10");
  await page.screenshot({ path: "e2e/.results/domains-records.png" });

  // Nothing is published yet: each record says so, and why.
  await add.getByRole("button", { name: "Check now" }).click();
  await expect(ownership).toContainText("Missing");
  await expect(address).toContainText("Missing");
  await expect(add.getByRole("status")).toContainText("The DNS does not show this record yet.");

  // Published: verified, and what happens next on this installation (Caddy, by the manager).
  await publish("TXT", "_bragnan.www.example.test", token);
  await publish("A", "www.example.test", "203.0.113.10");
  await add.getByRole("button", { name: "Check now" }).click();
  await expect(ownership).toContainText("Found");
  await expect(address).toContainText("Found");
  await expect(add.getByText("The domain is verified", { exact: true })).toBeVisible();
  await expect(add.getByText(/the first visit gets its certificate/)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(add).toHaveCount(0);
  const row = dialog.getByTestId("domain-www.example.test");
  await expect(row).toContainText("Verified");

  // For email: the email domain's assistant offers it.
  await row.getByRole("button", { name: "Use for email" }).click();
  await dialog.getByRole("button", { name: "Set up the domain" }).click();
  const setup = page.getByRole("dialog", { name: "Set up the domain" });
  await expect(setup.getByRole("combobox", { name: "Domain" })).toContainText("www.example.test");
  await page.keyboard.press("Escape");
  await expect(setup).toHaveCount(0);
  await openSection(dialog, "Domains");
  await expect(row).toContainText("Email");

  // The main domain: its consequences first, then the password, then the manager's job.
  await row.getByRole("button", { name: "Make it the main domain" }).click();
  const confirm = page.getByRole("dialog", { name: "Make www.example.test the main domain?" });
  await expect(confirm).toContainText("becomes the address of this Bragnan");
  await expect(confirm).toContainText("https://www.example.test/api/v1/auth/oidc/callback");
  await expect(confirm).toContainText("Keep localhost: it stays here as a verified domain.");
  await confirm.getByRole("button", { name: "Make it the main domain" }).click();
  const change = page.getByRole("dialog", { name: "Make www.example.test the main domain", exact: true });
  const typed = change.getByLabel("Your password");
  // The server says whether it wants the password again.
  await expect(typed.or(change.getByText("Done."))).toBeVisible({ timeout: 20_000 });
  if (await typed.isVisible()) {
    await typed.fill(password);
    await change.getByRole("button", { name: "Make it the main domain" }).click();
  }
  await expect(change.getByText("Done.")).toBeVisible({ timeout: 20_000 });
  await change.getByRole("button", { name: "Close" }).filter({ hasText: "Close" }).click();
  await expect(change).toHaveCount(0);

  // Removing asks first, in a Bragnan window.
  await row.getByRole("button", { name: "Remove" }).click();
  const remove = page.getByRole("dialog", { name: "Remove the domain?" });
  await expect(remove).toContainText("People's addresses are on this domain");
  await remove.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(row).toHaveCount(0);
  await expect(dialog.getByText("No other domain yet.")).toBeVisible();

  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("addresses: the domain and its DNS records, then an address, a temporary one, a message read and one sent", async () => {
  // Administration: Relaynest (the stand-in) is there; the domain is set up with its provider.
  await openAccount("Administration");
  const dialog = page.getByRole("dialog");
  await openSection(dialog, "Server");
  await expect(dialog.getByTestId("part-relaynest")).toContainText("1 GB");
  await openSection(dialog, "Email domain");
  await dialog.getByRole("button", { name: "Set up the domain" }).click();
  const setup = page.getByRole("dialog", { name: "Set up the domain" });
  await setup.getByLabel("Api key").fill("re_e2e_not_a_real_key");
  // No domain of the instance to offer: the one removed above is no longer proposed.
  await setup.getByRole("textbox", { name: "Domain" }).fill("mail.example.test");
  await setup.getByRole("button", { name: "Set up", exact: true }).click();
  await expect(setup).toHaveCount(0);
  // Everything is published but the signature, until the check finds it.
  await expect(dialog.getByTestId("record-spf")).toContainText("Found");
  await expect(dialog.getByTestId("record-dkim")).toContainText("Missing");
  await expect(dialog.getByTestId("record-dkim")).toContainText("resend._domainkey.mail.example.test");
  await dialog.getByRole("button", { name: "Check again" }).click();
  await expect(dialog.getByTestId("record-dkim")).toContainText("Found");
  await expect(dialog.getByText("Verified")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/addresses-domain.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // My Bragnan: a main address, a temporary one, a message read and an answer sent.
  await openAccount("My Bragnan");
  await openSection(dialog, "My addresses");
  await dialog.getByRole("button", { name: "Choose my address" }).click();
  const choose = page.getByRole("dialog", { name: "Choose my address" });
  await choose.getByLabel("Before the @").fill("e2e.admin");
  await expect(choose.getByText("It will be e2e.admin@mail.example.test")).toBeVisible();
  await choose.getByRole("button", { name: "Create my address" }).click();
  await expect(dialog.getByTestId("address-main")).toContainText("e2e.admin@mail.example.test");

  await dialog.getByRole("button", { name: "Temporary address" }).click();
  const temporary = page.getByRole("dialog", { name: "Temporary address" });
  await temporary.getByLabel("Note").fill("Newsletter trial");
  await temporary.getByRole("button", { name: "Create the address" }).click();
  await expect(dialog.getByTestId("address-temporary")).toContainText("receives until");
  await expect(dialog.getByTestId("address-temporary")).toContainText("Newsletter trial");

  await dialog.getByRole("button", { name: /Dinner on Friday\?/ }).click();
  const message = page.getByRole("dialog", { name: "Message" });
  await expect(message).toContainText("Lina Ortiz <lina.ortiz@example.org>");
  await expect(message).toContainText("near the river");
  await page.keyboard.press("Escape");
  await expect(message).toHaveCount(0);

  await dialog.getByRole("button", { name: "Write" }).click();
  const write = page.getByRole("dialog", { name: "Write" });
  await write.getByLabel(/^To/).fill("lina.ortiz@example.org");
  await write.getByLabel("Subject").fill("Re: Dinner on Friday?");
  await write.getByLabel("Message").fill("Yes, Friday works for me.");
  await write.getByRole("button", { name: "Send" }).click();
  await expect(write).toHaveCount(0);
  await expect(dialog.getByRole("button", { name: /To lina\.ortiz@example\.org/ })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/addresses-mine.png" });

  // Removing asks first, in a Bragnan window.
  await dialog
    .getByTestId("address-temporary")
    .getByRole("button", { name: /^Remove / })
    .click();
  const remove = page.getByRole("dialog", { name: "Remove this address?" });
  await remove.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(dialog.getByTestId("address-temporary")).toHaveCount(0);

  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("apps: add a package, review its permissions, install it and use its interface", async () => {
  const pkg = process.env.APP_PACKAGE;
  test.skip(!pkg, "example apps were not built (no wasm32 toolchain)");
  // Administrators add packages in Administration, Apps.
  await page.getByRole("button", { name: /Account menu/ }).click();
  await page.getByRole("menuitem", { name: "Administration" }).click();
  await openSection(page, "Apps");
  const admin = page.getByRole("tabpanel", { name: "Apps", exact: true });
  await expect(admin.getByRole("switch", { name: /Members can install apps/ })).not.toBeChecked();
  const chooser = page.waitForEvent("filechooser");
  await admin.getByRole("button", { name: "Add a package" }).click();
  await page.getByRole("menuitem", { name: "From this computer" }).click();
  await (await chooser).setFiles(pkg!);
  await expect(page.getByText("habits.bragnan added to the catalogue.")).toBeVisible();
  await page.keyboard.press("Escape");

  // One card per app, with the action that fits: Install.
  await openMenuItem("Apps");
  const dialog = page.getByRole("dialog");
  const cards = dialog.getByRole("list", { name: "Apps" });
  await expect(cards.getByRole("button", { name: "About Habits" })).toBeVisible();
  await cards.getByRole("button", { name: "About Habits" }).click();
  const about = page.getByRole("dialog", { name: "Habits", exact: true });
  await about.getByRole("tab", { name: "Permissions" }).click();
  await expect(about.getByText("Keep its own data, up to 5 MB")).toBeVisible();
  await about.getByRole("button", { name: "Install · Habits" }).click();
  const review = page.getByRole("dialog", { name: "Install Habits" });
  await expect(review.getByRole("list", { name: "Permissions" })).toContainText(
    "Keep its own data, up to 5 MB",
  );
  await review.getByRole("button", { name: "Install", exact: true }).click();
  await expect(review).toHaveCount(0);
  await expect(page.getByText("Habits 1.1.0 is installed.")).toBeVisible();

  // The interface runs sandboxed and reaches its tools only through the bridge.
  await about.getByRole("button", { name: "Open" }).click();
  const app = page.frameLocator('iframe[title="Habits"]');
  await expect(app.getByText("No habits yet.", { exact: false })).toBeVisible();
  await app.getByRole("textbox").fill("Read 20 minutes");
  await app.getByRole("button", { name: "Add" }).click();
  await expect(app.getByText("Streak 1 · 1 in total")).toBeVisible();
  await expect(app.getByRole("button", { name: "Done today" })).toBeDisabled();

  // A tool the person's rules ask about waits for their confirmation in Bragnan.
  const csrf = (await page.context().cookies()).find((c) => c.name === "bragnan_csrf")?.value ?? "";
  const ask = await page.request.put("/api/v1/tools/app_habits_log_habit/policy", {
    headers: { "x-csrf-token": csrf },
    data: { decision: "ask" },
  });
  expect(ask.ok()).toBe(true);
  await app.getByRole("textbox").fill("Stretch");
  await app.getByRole("button", { name: "Add" }).click();
  const confirm = page.getByRole("dialog", { name: "Allow this action?" });
  await expect(confirm).toContainText("Habits wants to run “Habits: Check off a habit”.");
  await confirm.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(app.getByText("Stretch")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/apps.png" });
  // The example app's own screenshot (examples/apps/habits/app/screenshots) comes from here.
  await page.locator('iframe[title="Habits"]').screenshot({ path: "e2e/.results/habits-app.png" });
  await page.request.delete("/api/v1/tools/app_habits_log_habit/policy", {
    headers: { "x-csrf-token": csrf },
  });

  await dialog.getByRole("button", { name: "All apps" }).click();
  await cards.getByRole("button", { name: "About Habits" }).click();
  await about.getByRole("tab", { name: "Settings" }).click();
  await expect(about.getByRole("switch", { name: "Enabled" })).toBeChecked();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("apps catalog: an update from the catalog, its notes, and who may install", async () => {
  test.skip(!process.env.REGISTRY_PACKAGE, "example apps were not built (no wasm32 toolchain)");
  // The local test catalog (scripts/e2e.sh) has Habits 1.2.0: the installed 1.1.0 offers it.
  await openMenuItem("Apps");
  const dialog = page.getByRole("dialog");
  await dialog
    .locator("label")
    .filter({ hasText: /^Updates$/ })
    .click();
  const cards = dialog.getByRole("list", { name: "Apps" });
  await expect(cards.getByText("Update 1.2.0")).toBeVisible();
  await cards.getByRole("button", { name: "About Habits" }).click();
  const about = page.getByRole("dialog", { name: "Habits", exact: true });
  await about.getByRole("tab", { name: "Versions" }).click();
  await expect(about.getByRole("list", { name: "Versions", exact: true })).toContainText("1.2.0");
  await about.getByRole("button", { name: "Update · Habits" }).click();
  const review = page.getByRole("dialog", { name: "Update Habits to 1.2.0" });
  await review.getByRole("button", { name: "Update", exact: true }).click();
  await expect(review).toHaveCount(0);
  await expect(page.getByText("Habits is now at version 1.2.0.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog.getByText("Your apps are up to date.")).toBeVisible();
  await dialog.locator("label").filter({ hasText: /^All$/ }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Administrators decide whether members may bring apps from the catalog, and how many.
  await page.getByRole("button", { name: /Account menu/ }).click();
  await page.getByRole("menuitem", { name: "Administration" }).click();
  await openSection(page, "Apps");
  const admin = page.getByRole("tabpanel", { name: "Apps", exact: true });
  // Not a forced click: it waits for the card to stay in place.
  const open = admin.getByRole("switch", { name: /Members can install apps/ });
  await open.click();
  await expect(open).toBeChecked();
  await expect(admin.getByText("Members brought 0 of the 10 apps they may add.")).toBeVisible();
  await admin.getByRole("button", { name: "Change the limit" }).click();
  const limit = page.getByRole("dialog", { name: "Apps members may add" });
  await limit.getByRole("textbox", { name: "Limit" }).fill("3");
  await limit.getByRole("button", { name: "Save" }).click();
  await expect(admin.getByText("Members brought 0 of the 3 apps they may add.")).toBeVisible();
  await open.click();
  await expect(open).not.toBeChecked();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("app drafts: the assistant writes and tests an app; the person installs and publishes it", async () => {
  test.skip(
    !process.env.SANDBOX || !process.env.REGISTRY_PACKAGE,
    "needs the code sandbox controller and the example apps (cargo and wasm32 on the host)",
  );
  test.setTimeout(360_000);
  const manifest = {
    schema: 2,
    id: "org.example.quotes",
    version: "1.0.0",
    api: "^1",
    bragnan: ">=0.1",
    categories: ["learning"],
    name: { en: "Quotes" },
    description: { en: "A quote to start the day." },
    author: { name: "E2E", url: "https://example.org/quotes" },
    license: "MIT",
    limits: { memory_mb: 16, timeout_ms: 2000, fuel: 100000000 },
    tools: [
      {
        name: "quote",
        title: { en: "A quote" },
        description: "Gives one of the app's quotes.",
        parameters: {
          type: "object",
          properties: { index: { type: "integer" } },
          additionalProperties: false,
        },
        effect: "read",
      },
    ],
    ui: { entry: "ui/index.html" },
  };
  const lib = `use bragnan_app::{export, Error, Output};
use serde::Deserialize;

const QUOTES: [&str; 2] = ["Well begun is half done.", "Small steps every day."];

#[derive(Deserialize)]
struct Args {
    #[serde(default)]
    index: usize,
}

fn quote(args: Args) -> Result<Output, Error> {
    let q = QUOTES.get(args.index).ok_or_else(|| Error::invalid("there is no such quote"))?;
    Ok(Output::text(*q, "Gave a quote"))
}

export! {
    "quote" => quote,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_quotes_and_refuses_others() {
        assert_eq!(call_tool("quote", serde_json::json!({"index": 1}))["content"], "Small steps every day.");
        assert_eq!(call_tool("quote", serde_json::json!({"index": 9}))["invalid"], true);
    }
}
`;
  const ui = `<!doctype html>
<html lang="en">
  <head><meta charset="utf-8" /><title>Quotes</title></head>
  <body>
    <h1>Today's quote</h1>
    <p id="quote">…</p>
    <script src="bragnan-app.js"></script>
    <script>
      bragnan.ready().then(() => bragnan.call("quote", {})).then((r) => {
        document.getElementById("quote").textContent = r.content;
      });
    </script>
    <!-- The test model reads this one as its answer: nothing found. [[tool:report_findings {"findings":[]}]] -->
  </body>
</html>
`;
  const files = [
    { path: "manifest.json", content: JSON.stringify(manifest, null, 2) },
    { path: "src/lib.rs", content: lib },
    { path: "ui/index.html", content: ui },
    { path: "README.md", content: "# Quotes\n\nA quote to start the day, from a short list.\n" },
    { path: "LICENSE", content: "MIT License\n\nCopyright (c) E2E\n" },
    { path: "preview.json", content: JSON.stringify({ calls: { quote: "Well begun is half done." } }) },
  ];
  // The assistant writes the draft, then builds and tests it in the sandbox (no network).
  await send(`Make me a quotes app [[tool:app_draft_write ${JSON.stringify({ files })}]]`);
  await did("Started an app draft org.example.quotes", 60_000);
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 60_000 });
  const list = await page.request.get("/api/v1/apps/drafts");
  const draftId = ((await list.json()) as { drafts: { id: string }[] }).drafts[0]!.id;
  await send(`Build it [[tool:app_draft_build {"draft_id":"${draftId}"}]]`);
  await did("Built and tested the app draft org.example.quotes", 240_000);
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 60_000 });

  // The person finds it in Apps, as a card; its page has the draft: tests, screenshot, files.
  await openMenuItem("Apps");
  const dialog = page.getByRole("dialog");
  const cards = dialog.getByRole("list", { name: "Apps" });
  await expect(cards.getByText("Your draft")).toBeVisible();
  await cards.getByRole("button", { name: "About Quotes" }).click();
  const about = page.getByRole("dialog", { name: "Quotes", exact: true });
  await expect(about.getByText("A quote to start the day, from a short list.")).toBeVisible();
  await about.getByRole("tab", { name: "Your draft" }).click();
  await expect(about.getByText("org.example.quotes 1.0.0 · revision 1")).toBeVisible();
  await expect(about.getByRole("region", { name: "Tests" })).toContainText("1 passed");
  await expect(about.getByRole("img", { name: "Screenshot main.png" })).toBeVisible();
  await expect(about.locator('pre[aria-label="src/lib.rs"]')).toContainText("Small steps every day.");
  await page.screenshot({ path: "e2e/.results/app-draft.png" });

  // Installed for the person alone, as a draft version, after reviewing its permissions.
  await about.getByRole("button", { name: "Install for me" }).click();
  const review = page.getByRole("dialog", { name: "Install Quotes?" });
  await review.getByRole("button", { name: "Install for me" }).click();
  await expect(review).toHaveCount(0);
  await expect(page.getByText("Quotes is installed for you.")).toBeVisible();

  // Publishing is the person's explicit choice: sent to the catalog, whose reviewers decide.
  await about.getByRole("button", { name: "Publish…" }).click();
  const publish = page.getByRole("dialog", { name: "Publish Quotes?" });
  const confirm = publish.getByRole("button", { name: "Publish…" });
  // The license its manifest names, with what it allows; every other one is in the list.
  await expect(publish.getByRole("combobox", { name: "License" })).toContainText("MIT License");
  await publish.getByLabel("Notes for the reviewers").fill("Written with my assistant.");
  await expect(confirm).toBeDisabled();
  await publish.getByRole("checkbox").check();
  // Not before the assistant has reviewed its code (ADR-0115).
  await expect(confirm).toBeDisabled();
  const security = publish.getByRole("region", { name: "Security review" });
  await security.getByRole("button", { name: "Start the review" }).click();
  await expect(security.getByText(/nothing to report/)).toBeVisible({ timeout: 60_000 });
  await confirm.click();
  await expect(publish).toHaveCount(0);
  await expect(page.getByText("Quotes was sent to the catalog's reviewers.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(cards.getByRole("button", { name: "In review" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("an app on the web: a visitor without an account uses its page, behind a password, until it is taken off", async () => {
  const headers = { "x-csrf-token": await csrfToken() };
  const turn = async (on: boolean) => {
    await page.goto("/admin/features");
    const panel = page.getByRole("dialog", { name: "Administration" });
    await panel.getByRole("searchbox", { name: "Search a feature" }).fill("Putting an app on the web");
    const feature = panel.getByRole("listitem").first();
    await feature.getByRole("switch").click();
    await expect(feature.getByRole("switch")).toBeChecked({ checked: on });
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
  };
  await turn(true);

  // An answer with a setting becomes an app, installed for the person.
  const tip = {
    title: "Shared bill",
    inputs: [
      { name: "bill", label: "Bill", type: "number", value: 60, min: 0, max: 1000 },
      { name: "people", label: "People", type: "number", value: 3, min: 1, max: 20 },
    ],
  };
  const each = { items: [{ label: "Each pays", value: "=bill/people" }] };
  await page.getByRole("button", { name: "New conversation" }).click();
  await send(
    `[[say]] Split it.\n\n\`\`\`view:controls\n${JSON.stringify(tip)}\n\`\`\`\n\n\`\`\`view:stats\n${JSON.stringify(each)}\n\`\`\`\n`,
  );
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  const run = new URL(page.url()).pathname.split("/").pop();
  const made = await page.request.post(`/api/v1/runs/${run}/app`, {
    headers,
    data: { title: "Shared bill" },
  });
  expect(made.status()).toBe(201);
  const draft = (await made.json()) as { id: string; app_id: string; permissions: string[] };
  const installed = await page.request.post(`/api/v1/apps/drafts/${draft.id}/install`, {
    headers,
    data: { accepted_permissions: draft.permissions },
  });
  expect(installed.status()).toBe(204);

  await page.goto(`/apps/${draft.app_id}`);
  const about = page.getByRole("dialog", { name: "Shared bill", exact: true });
  await about.getByRole("button", { name: "Put on the web" }).click();
  const web = page.getByRole("dialog", { name: "Shared bill on the web" });
  await expect(web).toContainText("without an account");
  await web.getByRole("switch", { name: "Ask for a password" }).check();
  await expect(web.getByRole("button", { name: "Put on the web" })).toBeDisabled();
  await web.getByLabel("Password", { exact: true }).fill("lemon tree");
  await web.getByRole("button", { name: "Put on the web" }).click();
  const address = web.getByLabel("Address of the page").locator("code");
  await expect(address).toContainText("/p/shared-bill-");
  await page.screenshot({ path: "e2e/.results/app-public.png" });
  const url = new URL(await address.innerText());

  const outside = await page.context().browser()!.newContext({ baseURL: page.url() });
  const visitor = await outside.newPage();
  await visitor.goto(url.pathname);
  await expect(visitor.getByText("This page has a password")).toBeVisible();
  await expect(visitor.getByText("Shared bill")).toHaveCount(0);
  await visitor.getByLabel("Password", { exact: true }).fill("orange tree");
  await visitor.getByRole("button", { name: "Open the page" }).click();
  await expect(visitor.getByText("This password is incorrect.")).toBeVisible();
  await visitor.getByLabel("Password", { exact: true }).fill("lemon tree");
  await visitor.getByRole("button", { name: "Open the page" }).click();
  await expect(visitor.getByRole("heading", { name: "Shared bill", level: 1 })).toBeVisible();
  await expect(visitor.getByRole("article")).toContainText("20");
  // It works for them, and loading it again does not ask for the password.
  await visitor.getByRole("textbox", { name: "People" }).fill("4");
  await expect(visitor.getByRole("article")).toContainText("15");
  await visitor.reload();
  await expect(visitor.getByRole("heading", { name: "Shared bill", level: 1 })).toBeVisible();
  await visitor.screenshot({ path: "e2e/.results/app-public-visitor.png", fullPage: true });

  await web.getByRole("button", { name: "Take off the web" }).click();
  await confirmWith("Take off the web", "Take “Shared bill” off the web?");
  await expect(web.getByRole("button", { name: "Put on the web" })).toBeVisible();
  await visitor.reload();
  await expect(visitor.getByText(/There is nothing at this address/)).toBeVisible();
  await outside.close();
  // One window at a time: its address, the app, then the list of apps.
  for (const shown of [web, about, page.getByRole("dialog")]) {
    await page.keyboard.press("Escape");
    await expect(shown).toHaveCount(0);
  }
  await turn(false);
});

test("skills: import a SKILL.md, review where it comes from, approve, edit and export it", async () => {
  await openMenuItem("Skills");
  const dialog = page.getByRole("dialog");
  // The ones that come with Bragnan are there, by category, and found by their words.
  await expect(dialog.getByRole("list", { name: "Writing" })).toContainText("Proofread a text");
  await expect(dialog.getByText("No skill yet.", { exact: false })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/skills-mine.png" });
  const search = dialog.getByRole("textbox", { name: "Search your skills" });
  await search.fill("shopping list");
  await expect(dialog.getByRole("button", { name: /^Proofread a text/ })).toHaveCount(0);
  await dialog.getByRole("button", { name: /^Plan the meals/ }).click();

  // Changed, it is the person's: the original comes back on request, and a deleted one too.
  await expect(
    dialog.getByText("It comes with Bragnan and follows its updates.", { exact: false }),
  ).toBeVisible();
  const steps = dialog.getByRole("textbox", { name: "Steps" });
  const original = await steps.inputValue();
  await steps.fill("1. Pasta every day.");
  await dialog.getByRole("button", { name: "Save" }).click();
  await dialog.getByRole("button", { name: "Put the original back" }).click();
  await page
    .getByRole("dialog", { name: "Are you sure?" })
    .getByRole("button", { name: "Put the original back" })
    .click();
  await expect(steps).toHaveValue(original);
  await dialog.getByRole("button", { name: "Delete" }).click();
  await confirmWith("Delete", "Delete “Plan the meals”?");
  await expect(dialog.getByRole("list", { name: "Skills you removed" })).toContainText("Plan the meals");
  await dialog.getByRole("button", { name: "Put back · Plan the meals" }).click();
  await expect(dialog.getByRole("list", { name: "Skills you removed" })).toHaveCount(0);
  await search.fill("");

  const chooser = page.waitForEvent("filechooser");
  await dialog.getByRole("button", { name: "Import a file" }).click();
  await page.getByRole("menuitem", { name: "From this computer" }).click();
  await (
    await chooser
  ).setFiles({
    name: "friday.md",
    mimeType: "text/markdown",
    buffer: Buffer.from(
      "---\nname: friday-review\ndescription: Friday review of the week\ntools: [list_tasks, launch_rockets]\nauthor: Ada\n---\n\n1. List open tasks.\n",
    ),
  });
  // Opened for review: nothing is usable before approval.
  await expect(dialog.getByText("Review this skill")).toBeVisible();
  await expect(dialog.getByText(/does not have: launch_rockets/)).toBeVisible();
  await expect(dialog.getByText("friday.md")).toBeVisible();
  await dialog.getByRole("button", { name: "Approve" }).click();
  await expect(dialog.getByText("Review this skill")).toHaveCount(0);
  await expect(dialog.getByRole("switch", { name: "Active" })).toBeChecked();

  await dialog
    .getByRole("textbox", { name: "Steps" })
    .fill("1. List open tasks.\n2. Ask what to carry over.");
  // The export must come after the save, not race it.
  const saved = page.waitForResponse(
    (r) => r.request().method() === "PUT" && /\/api\/v1\/skills\/[^/]+$/.test(new URL(r.url()).pathname),
  );
  await dialog.getByRole("button", { name: "Save" }).click();
  expect((await saved).ok()).toBe(true);
  const download = page.waitForEvent("download");
  await dialog.getByRole("link", { name: "Export", exact: true }).click();
  const file = await readFile((await (await download).path())!, "utf8");
  expect(file).toContain("name: friday-review");
  expect(file).toContain("2. Ask what to carry over.");

  await dialog.getByRole("button", { name: "All skills" }).click();
  await expect(dialog.getByRole("list", { name: "Your skills" })).toContainText("friday-review");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("skills: show once on the screen how something is done, and hand it over", async () => {
  const turn = async (on: boolean) => {
    await page.goto("/admin/features");
    const panel = page.getByRole("dialog", { name: "Administration" });
    await panel.getByRole("searchbox", { name: "Search a feature" }).fill("Learning from a demonstration");
    const feature = panel.getByRole("listitem").first();
    await feature.getByRole("switch").click();
    await expect(feature.getByRole("switch")).toBeChecked({ checked: on });
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
  };
  await turn(true);
  await page.goto("/skills");
  // A window that changes every two seconds, in place of the one a person would choose.
  await page.evaluate(() => {
    navigator.mediaDevices.getDisplayMedia = async () => {
      const canvas = document.createElement("canvas");
      canvas.width = 1280;
      canvas.height = 720;
      const on = canvas.getContext("2d")!;
      let n = 0;
      const draw = () => {
        on.fillStyle = "#ffffff";
        on.fillRect(0, 0, 1280, 720);
        on.fillStyle = "#1b1b2f";
        on.font = "600 64px sans-serif";
        on.fillText(`Invoice, step ${Math.floor(n / 10) + 1}`, 80, 140);
        on.fillRect(80, 200 + Math.floor(n / 10) * 90, 700, 60);
        n += 1;
      };
      draw();
      setInterval(draw, 200);
      return canvas.captureStream(5);
    };
  });
  const skills = page.getByRole("dialog", { name: "Skills" });
  await skills.getByRole("button", { name: "Show how you do it" }).click();
  const show = page.getByRole("dialog", { name: "Show how you do it" });
  await show
    .getByRole("textbox", { name: "What are you going to show?" })
    .fill("Prepare the monthly invoice");
  await page.screenshot({ path: "e2e/.results/show-how-before.png" });
  await show.getByRole("button", { name: "Choose a window" }).click();
  await expect(show.getByText("3 pictures kept")).toBeVisible({ timeout: 20_000 });
  await page.screenshot({ path: "e2e/.results/show-how-watching.png" });
  await show.getByRole("button", { name: "It is done" }).click();

  const pictures = show.getByRole("list", { name: "Pictures of the demonstration" }).getByRole("listitem");
  await expect(pictures.first()).toBeVisible();
  const kept = await pictures.count();
  await pictures.first().getByRole("button").click();
  await expect(pictures).toHaveCount(kept - 1);
  await show.getByRole("textbox", { name: "What you said" }).fill("I copy the invoice of the month before.");
  await show.getByRole("textbox", { name: "What changes each time" }).fill("the client");
  await page.screenshot({ path: "e2e/.results/show-how-after.png" });
  await show.getByRole("button", { name: "Prepare the message" }).click();

  // Everything is in the message box, and nothing was sent.
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const message = page.getByRole("textbox", { name: "Message Bragnan" });
  await expect(message).toHaveValue(/Learn how I do this: “Prepare the monthly invoice”/);
  await expect(message).toHaveValue(
    /I copy the invoice of the month before\.[\s\S]*What changes each time: the client/,
  );
  const files = page.getByRole("list", { name: "Attachments" }).getByRole("listitem");
  await expect(files.first()).toBeVisible();
  await page.screenshot({ path: "e2e/.results/show-how-message.png" });
  for (let left = await files.count(); left > 0; left--) {
    await files
      .first()
      .getByRole("button", { name: /^Remove/ })
      .click();
    await confirmWith("Remove", "Remove this attachment?");
    await expect(files).toHaveCount(left - 1);
  }
  await message.fill("");
  await turn(false);
});

test("health data: the days a phone sent are drawn, kept from online models, and deleted", async () => {
  const turn = async (on: boolean) => {
    await page.goto("/admin/features");
    const panel = page.getByRole("dialog", { name: "Administration" });
    await panel.getByRole("searchbox", { name: "Search a feature" }).fill("Health data");
    const feature = panel.getByRole("listitem").first();
    await feature.getByRole("switch").click();
    await expect(feature.getByRole("switch")).toBeChecked({ checked: on });
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
  };
  await turn(true);
  await page.goto("/account/health-data");
  const mine = page.getByRole("dialog", { name: "My Bragnan" });
  await expect(mine.getByText("No phone sent anything yet", { exact: false })).toBeVisible();

  // What the phone app sends, from the session of the page.
  const status = await page.evaluate(async () => {
    const csrf = /(?:^|; )(?:__Host-)?bragnan_csrf=([^;]+)/.exec(document.cookie)?.[1] ?? "";
    const days = Array.from({ length: 30 }, (_, ago) => {
      const at = new Date(Date.now() - ago * 86_400_000);
      const day = [at.getFullYear(), at.getMonth() + 1, at.getDate()]
        .map((n) => String(n).padStart(2, "0"))
        .join("-");
      return {
        day,
        steps: 5200 + ((ago * 1733) % 6100),
        sleep_minutes: 395 + ((ago * 37) % 95),
        heart_low: 47,
        heart_high: 139,
        heart_average: 70,
        heart_resting: 53 + (ago % 4),
        weight: 68.2 + (ago % 5) / 10,
        workouts: ago % 6 === 1 ? [{ kind: "running", minutes: 32 }] : [],
      };
    });
    const res = await fetch("/api/v1/health-data/days", {
      method: "PUT",
      headers: { "content-type": "application/json", "x-csrf-token": decodeURIComponent(csrf) },
      body: JSON.stringify({ source: "android", days }),
    });
    return res.status;
  });
  expect(status).toBeLessThan(300);
  await page.reload();
  await expect(mine.getByRole("list", { name: "Your phones" })).toContainText("Android phone");
  await page.screenshot({ path: "e2e/.results/health-phones.png" });
  const days = mine.getByRole("region", { name: "Your last 30 days" });
  await days.scrollIntoViewIfNeeded();
  await expect(days.getByRole("img", { name: /^Steps of each day/ })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/health-steps.png" });
  await days.getByText("Sleep", { exact: true }).click();
  await expect(days.getByRole("img", { name: /^Sleep of each day/ })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/health-sleep.png" });

  // Letting online models read it is asked first.
  const online = mine.getByRole("switch", { name: "Online models may read it" });
  await online.click();
  await confirmWith("Cancel", "Let online models read your health data?");
  await expect(online).not.toBeChecked();

  await mine.getByRole("button", { name: "Delete my health data" }).click();
  await confirmWith("Delete", "Delete all your health data?");
  await expect(mine.getByText("No phone sent anything yet", { exact: false })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(mine).toHaveCount(0);
  await turn(false);
});

test("bank accounts: a statement is shown, corrected, kept, and answers a question", async () => {
  const turn = async (on: boolean) => {
    await page.goto("/admin/features");
    const panel = page.getByRole("dialog", { name: "Administration" });
    await panel.getByRole("searchbox", { name: "Search a feature" }).fill("Bank accounts");
    const feature = panel.getByRole("listitem").first();
    await feature.getByRole("switch").click();
    await expect(feature.getByRole("switch")).toBeChecked({ checked: on });
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
  };
  await turn(true);
  await page.goto("/account/bank");
  const mine = page.getByRole("dialog", { name: "My Bragnan" });
  await expect(mine.getByText("No bank yet", { exact: false })).toBeVisible();
  // Each way to connect says what it needs, and the address to give is this instance's.
  await mine.getByRole("button", { name: "Bank in Europe" }).click();
  const europe = page.getByRole("dialog", { name: "Connect a bank in Europe" });
  await expect(europe.getByLabel("Redirect address")).toContainText("/api/v1/bank/back");
  await page.screenshot({ path: "e2e/.results/bank-europe.png" });
  await europe.getByRole("button", { name: "Cancel" }).click();
  await mine.getByRole("button", { name: "Bank in the US or Canada" }).click();
  const america = page.getByRole("dialog", { name: "Connect a bank in the US or Canada" });
  await page.screenshot({ path: "e2e/.results/bank-simplefin.png" });
  await america.getByRole("button", { name: "Cancel" }).click();

  const csv = [
    "Date,Payee,Details,Amount",
    "2026-05-04,Harbour Market,Card 1234,-42.10",
    "2026-05-12,Caf\u00e9 du Port,Card 1234,-9.90",
    "2026-05-28,Nordlys,Salary of May,2100.00",
  ].join("\n");
  const choose = page.waitForEvent("filechooser");
  await mine.getByRole("button", { name: "Statement file" }).click();
  await page.getByRole("menuitem", { name: "From this computer" }).click();
  await (
    await choose
  ).setFiles({ name: "Everyday.csv", mimeType: "text/csv", buffer: Buffer.from(csv, "utf8") });
  const file = page.getByRole("dialog", { name: "Read a statement" });
  await expect(file.getByRole("heading", { name: "What Bragnan understood: 3 lines" })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/bank-file.png" });
  await file.getByRole("button", { name: "Keep 3 lines" }).click();
  await expect(file).toHaveCount(0);

  await expect(mine.getByText("Everyday", { exact: true }).first()).toBeVisible();
  const lines = mine.getByRole("list", { name: "Lines" }).getByRole("listitem");
  await expect(lines).toHaveCount(3);
  await page.screenshot({ path: "e2e/.results/bank-lines.png" });
  await mine.getByRole("searchbox", { name: "A shop, a person, a word of the line" }).fill("cafe");
  await expect(lines).toHaveCount(1);
  await expect(lines).toContainText("Caf\u00e9 du Port");
  await page.keyboard.press("Escape");
  await expect(mine).toHaveCount(0);

  await send(
    'What went out in May? [[tool:read_bank {"what":"totals","from":"2026-05-01","to":"2026-05-31"}]]',
  );
  await did("Added up");
  await page.goto("/account/bank");
  await mine.getByRole("button", { name: "Remove", exact: true }).click();
  await confirmWith("Remove");
  await expect(mine.getByText("No bank yet", { exact: false })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(mine).toHaveCount(0);
  await turn(false);
});

test("skills catalog: read one, install it, approve it, then publish one's own", async () => {
  test.skip(!process.env.REGISTRY_PACKAGE, "example apps were not built (no wasm32 toolchain)");
  await openMenuItem("Skills");
  const dialog = page.getByRole("dialog").first();
  await dialog.getByRole("radiogroup", { name: "Which skills to show" }).getByText("Catalog").click();
  const cards = dialog.getByRole("list", { name: "Skills of the catalog" });
  await expect(cards).toContainText("Water the plants");
  await expect(cards).not.toContainText("Habits");
  await page.screenshot({ path: "e2e/.results/skills-catalog.png" });
  await cards.getByRole("button", { name: "About Water the plants" }).click();
  const about = page.getByRole("dialog", { name: "Water the plants" });
  await expect(about).toContainText("Say which plants need water today.");
  await page.screenshot({ path: "e2e/.results/skills-page.png" });
  await about.getByRole("button", { name: "Install · Water the plants" }).click();

  // It opens among the person's own, waiting for them, with its file to read.
  await expect(dialog.getByText("somebody else wrote it", { exact: false })).toBeVisible();
  await expect(dialog.getByText("references/plants.md", { exact: true })).toBeVisible();
  await dialog.getByRole("button", { name: "Approve" }).click();
  await expect(dialog.getByRole("switch", { name: "Active" })).toBeChecked();
  // Somebody else's work is not for them to publish.
  await expect(dialog.getByRole("button", { name: "Publish…" })).toHaveCount(0);

  await dialog.getByRole("button", { name: "All skills" }).click();
  await dialog.getByRole("button", { name: /^friday-review/ }).click();
  await dialog.getByRole("button", { name: "Publish…" }).click();
  const form = page.getByRole("dialog", { name: "Publish friday-review" });
  await expect(form.getByRole("textbox", { name: "Title" })).toHaveValue("Friday review");
  const send = form.getByRole("button", { name: "Send to the reviewers" });
  await expect(send).toBeDisabled();
  // The frame of the list takes the click, as for a person: its field is hidden until it opens.
  await form.getByText("Choose categories").click();
  await page.getByRole("option", { name: "Productivity" }).click();
  await page.keyboard.press("Escape");
  // The license is picked among all those that exist, found by name, identifier or what it allows.
  const license = form.getByRole("combobox", { name: "License" });
  await license.click();
  await page.screenshot({ path: "e2e/.results/skills-license.png" });
  await page.getByRole("textbox", { name: "Search this list" }).fill("whatever I say");
  await expect(page.getByRole("option")).toHaveCount(0);
  await page.getByRole("textbox", { name: "Search this list" }).fill("CC-BY-SA-4.0");
  await page.getByRole("option", { name: /Attribution Share Alike 4\.0 International/ }).click();
  await expect(license).toContainText("Share Alike 4.0");
  await form.getByRole("checkbox").check();
  await page.screenshot({ path: "e2e/.results/skills-publish.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await send.click();
  await expect(page.getByText("Friday review was sent to the catalog's reviewers.")).toBeVisible();
  await expect(dialog.getByRole("list", { name: "Versions sent to the catalog" })).toContainText("In review");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("packs: see all that one holds, add it, take it away, make one and read one from a file", async () => {
  await openMenuItem("Skills");
  const dialog = page.getByRole("dialog").first();
  await dialog.getByRole("radiogroup", { name: "Which skills to show" }).getByText("Packs").click();
  const cards = dialog.getByTestId("pack");
  await expect(cards).toHaveCount(6);
  await page.screenshot({ path: "e2e/.results/packs-list.png" });
  await cards.filter({ hasText: "Self-employed" }).getByRole("button").click();

  // Everything it holds is there to read, and nothing is connected without being asked for.
  await expect(dialog.getByRole("list", { name: "Instructions" })).toContainText("whether tax is included");
  await expect(dialog.getByRole("checkbox", { name: /^Clockify/ })).not.toBeChecked();
  const unanswered = dialog.getByRole("checkbox", { name: /^Clients who have not answered/ });
  await expect(unanswered).toBeChecked();
  await page.screenshot({ path: "e2e/.results/packs-page.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await unanswered.uncheck();
  await dialog.getByRole("button", { name: "Add 3 things" }).click();
  await expect(page.getByText("Self-employed is added.")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Let Bragnan ask me" })).toBeVisible();
  // What was left out can still be added.
  await expect(unanswered).not.toBeChecked();
  await expect(dialog.getByRole("button", { name: "Add", exact: true })).toBeDisabled();

  await dialog.getByRole("button", { name: "Take it away" }).click();
  await page
    .getByRole("dialog", { name: "Are you sure?" })
    .getByRole("button", { name: "Take it away" })
    .click();
  await expect(page.getByText("It is taken away.")).toBeVisible();
  await expect(cards).toHaveCount(6);

  // One made from what the person has is a file, which says only what they chose.
  await dialog.getByRole("button", { name: "Make a pack" }).click();
  const form = page.getByRole("dialog", { name: "Make a pack" });
  await form.getByRole("textbox", { name: "Name" }).fill("Friday");
  await form.getByText("Choose", { exact: true }).click();
  await page.getByRole("textbox", { name: "Search this list" }).fill("friday-review");
  await page.getByRole("option", { name: /friday-review/ }).click();
  await page.keyboard.press("Escape");
  await page.screenshot({ path: "e2e/.results/packs-make.png" });
  const download = page.waitForEvent("download");
  await form.getByRole("button", { name: "Save the file" }).click();
  const made = JSON.parse(await readFile((await (await download).path())!, "utf8")) as {
    id: string;
    skills: { skill: string }[];
  };
  expect(made.id).toBe("friday");
  expect(made.skills[0]!.skill).toContain("name: friday-review");
  await expect(form).toHaveCount(0);

  // One of somebody else is shown whole, with what to be careful about, before anything is added.
  const chooser = page.waitForEvent("filechooser");
  await dialog.getByRole("button", { name: "Add from a file" }).click();
  await page.getByRole("menuitem", { name: "From this computer" }).click();
  await (
    await chooser
  ).setFiles({
    name: "garden.json",
    mimeType: "application/json",
    buffer: Buffer.from(
      JSON.stringify({
        bragnan_pack: 1,
        id: "garden",
        name: "Garden",
        author: "Zoé",
        instructions: ["Give quantities of seeds in grams."],
      }),
    ),
  });
  await expect(dialog.getByText("Somebody else wrote this")).toBeVisible();
  await expect(
    dialog.getByRole("checkbox", { name: "Give quantities of seeds in grams." }),
  ).not.toBeChecked();
  await page.screenshot({ path: "e2e/.results/packs-file.png" });
  await dialog.getByRole("button", { name: "All packs" }).click();
  await expect(cards).toHaveCount(6);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("your own checks: start from a ready one, try it, see it refuse an action, turn it off and remove it", async () => {
  const turn = async (on: boolean) => {
    await page.goto("/admin/features");
    const panel = page.getByRole("dialog", { name: "Administration" });
    await panel.getByRole("searchbox", { name: "Search a feature" }).fill("your own checks");
    const feature = panel.getByRole("listitem").first();
    await feature.getByRole("switch").click();
    await expect(feature.getByRole("switch")).toBeChecked({ checked: on });
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
  };
  await turn(true);

  await openAccount("My Bragnan");
  await openSection(page, "Permissions");
  const card = page.getByRole("region", { name: "Your own checks" });
  await card.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/checks-start.png" });
  await card.getByRole("button", { name: /^Words that stay here/ }).click();

  // The program is there to change, and is tried before it counts.
  const form = page.getByRole("dialog", { name: "Add a check" });
  const program = form.getByRole("textbox", { name: "Program" });
  await program.fill((await program.inputValue()).replace('!== "external"', '=== "read"'));
  await form.getByRole("button", { name: "Try", exact: true }).click();
  const tried = form.getByTestId("check-tried");
  await expect(tried).toContainText("The action would be refused");
  await expect(tried).toContainText("Project Falcon");
  await tried.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/checks-form.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await form.getByRole("button", { name: "Save" }).click();
  await expect(form).toHaveCount(0);
  const row = card.getByTestId("own-check");
  await expect(row).toContainText("Before the action · Every action");
  await page.screenshot({ path: "e2e/.results/checks-list.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // It holds an action that runs on its own otherwise.
  await page.getByRole("button", { name: "New conversation" }).click();
  await send('Note it. [[tool:create_task {"title":"Call about Project Falcon","user_requested":true}]]');
  await did("Blocked: Words that stay here: Project Falcon");

  await openAccount("My Bragnan");
  await openSection(page, "Permissions");
  await row.getByRole("switch").click();
  await expect(row).toContainText("Off");
  await row.getByRole("button", { name: /^Remove the check/ }).click();
  await page
    .getByRole("dialog", { name: /^Remove the check/ })
    .getByRole("button", { name: "Delete" })
    .click();
  await expect(row).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await turn(false);
});

test("email: add an account checked against its servers, a draft, a send after approval, commands", async () => {
  // A fresh mailbox on the development stack's test mail server.
  const address = `e2e-${Date.now()}@example.test`;
  const mailPassword = `pw-${Math.random().toString(36).slice(2)}`;
  const created = await fetch(`http://127.0.0.1:${process.env.MAIL_API_PORT ?? "53080"}/api/user`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ email: address, login: address, password: mailPassword }),
  });
  expect(created.ok).toBe(true);

  await openAccount("My Bragnan");
  await openSection(page, "Email");
  const panel = page.getByRole("tabpanel", { name: "Email" });
  await expect(panel.getByText("No email account yet.")).toBeVisible();
  await panel.getByRole("button", { name: "Add an account" }).click();
  const form = page.getByRole("dialog", { name: "Add an account" });
  // The provider list is searched by name or address; what Bragnan cannot use says why.
  const provider = form.getByRole("combobox", { name: "Provider" });
  await provider.click();
  const search = page.getByRole("textbox", { name: "Search this list" });
  await search.fill("hotmail");
  const outlook = page.getByRole("option", { name: /Outlook\.com, Hotmail, Live/ });
  await expect(outlook).toBeDisabled();
  await expect(outlook).toContainText("Sign-in with Microsoft is not set up on this server.");
  await expect(outlook).toContainText("Administration, Connected services");
  await search.fill("tutanota");
  await expect(page.getByRole("option", { name: /Tuta/ })).toBeDisabled();
  await search.fill("fastmail");
  await page.getByRole("option", { name: /Fastmail/ }).click();
  // A preset fills the servers from the provider's documentation and says what it asks first.
  await expect(
    form.getByText("Use an app password created in your account's security settings"),
  ).toBeVisible();
  await expect(form.getByRole("link", { name: "Instructions from Fastmail" })).toHaveAttribute(
    "href",
    /^https:\/\/www\.fastmail\.com\//,
  );
  await expect(form.getByText("imap.fastmail.com:993 · TLS")).toBeVisible();
  await form.getByRole("button", { name: "Change" }).click();
  await form.getByLabel("Email address").fill(address);
  await form.getByLabel("Password or app password").fill("not-the-password");
  const incoming = form.getByRole("group", { name: "Incoming mail (IMAP)" });
  await expect(incoming.getByLabel("Server")).toHaveValue("imap.fastmail.com");
  // Every value stays editable: here, the development stack's test mail server.
  await incoming.getByLabel("Server").fill("127.0.0.1");
  await incoming.getByLabel("Port").fill(process.env.MAIL_IMAP_PORT ?? "53143");
  await incoming.getByRole("combobox", { name: "Security" }).click();
  await page.getByRole("option", { name: "None (local network)" }).click();
  const outgoing = form.getByRole("group", { name: "Outgoing mail (SMTP)" });
  await outgoing.getByLabel("Server").fill("127.0.0.1");
  await outgoing.getByLabel("Port").fill(process.env.MAIL_SMTP_PORT ?? "53025");
  await outgoing.getByRole("combobox", { name: "Security" }).click();
  await page.getByRole("option", { name: "None (local network)" }).click();
  await form.getByLabel("Name in Bragnan").fill("Work");
  // Both servers are checked first: a wrong password names the server that refused it.
  await form.getByRole("button", { name: "Check and add" }).click();
  await expect(form.getByText("The server refused this user name and password.")).toBeVisible();
  await form.getByLabel("Password or app password").fill(mailPassword);
  await form.getByRole("button", { name: "Check and add" }).click();
  await expect(form).toHaveCount(0);
  const row = panel.getByRole("listitem").filter({ hasText: address });
  await expect(row).toContainText("Working");
  await page.screenshot({ path: "e2e/.results/email-accounts.png" });

  // Commands by email need allowed senders and the mail server's name.
  await row.getByRole("button", { name: "Edit" }).click();
  const edit = page.getByRole("dialog", { name: address });
  await edit.getByRole("switch", { name: "Accept commands by email" }).click();
  await edit.getByRole("button", { name: "Save" }).click();
  await expect(edit.getByText("This field is required.").first()).toBeVisible();
  await edit.getByRole("combobox", { name: "Allowed senders" }).fill("me@example.org");
  await edit.getByRole("combobox", { name: "Allowed senders" }).press("Enter");
  await edit.getByLabel("Your mail server's name").fill("mx.example.test");
  await edit.getByRole("button", { name: "Save" }).click();
  await expect(edit).toHaveCount(0);
  await expect(row).toContainText("Commands on");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // A draft is only stored in the mailbox; sending waits for the person.
  await send(
    `Write an email draft for me to review. [[tool:mail_draft {"account":"Work","to":["${address}"],"subject":"Draft from e2e","body":"Kept for review."}]]`,
  );
  await did("Saved an email draft");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  await send(
    `Send an email to myself. [[tool:mail_send {"account":"Work","to":["${address}"],"subject":"Hello from e2e","body":"Sent after approval."}]]`,
  );
  const card = page.getByTestId("approval-card");
  await expect(card).toBeVisible({ timeout: 30_000 });
  await expect(card).toContainText("Send an email");
  await expect(card).toContainText(address);
  await card.getByRole("button", { name: "Allow" }).click();
  await did("Sent the email");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  // The message arrived: the agent finds it.
  await send(
    'Did I get an email saying hello? [[tool:mail_search {"account":"Work","subject":"Hello from e2e"}]]',
  );
  await did("1 message(s)");
});

test("calls: what Bragnan joined is listed with its notes, left after a question, and asked for by a link", async () => {
  const turn = async (on: boolean) => {
    await page.goto("/admin/features");
    const panel = page.getByRole("dialog", { name: "Administration" });
    await panel.getByRole("searchbox", { name: "Search a feature" }).fill("Notes of video calls");
    const feature = panel.getByRole("listitem").first();
    await feature.getByRole("switch").click();
    await expect(feature.getByRole("switch")).toBeChecked({ checked: on });
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
  };
  await turn(true);
  // No browser goes to a call here: the list is stood in for, as the server would send it.
  const at = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
  const call = (id: number, more: object) => ({
    id: `00000000-0000-4000-8000-00000000000${id}`,
    service: "meet",
    host: "meet.google.com",
    state: "over",
    leaving: false,
    why: "ended",
    says: null,
    seconds: 0,
    unkept: false,
    file_id: null,
    run_id: "00000000-0000-4000-8000-0000000000aa",
    notes_run_id: null,
    began_at: null,
    ended_at: null,
    ...more,
  });
  const now = call(1, {
    title: "Weekly of the garden team",
    state: "in",
    why: null,
    created_at: at(14),
    began_at: at(12),
    seconds: 700,
  });
  let left = false;
  await page.route("**/api/v1/attended-calls", (route) =>
    route.fulfill({
      json: {
        on: true,
        calls: [
          { ...now, leaving: left },
          call(2, {
            title: "Budget of the spring fair",
            service: "jitsi",
            host: "meet.jit.si",
            created_at: at(1500),
            began_at: at(1498),
            ended_at: at(1455),
            seconds: 2580,
            file_id: "00000000-0000-4000-8000-0000000000bb",
            notes_run_id: "00000000-0000-4000-8000-0000000000cc",
          }),
          call(3, {
            title: "Talk with the supplier",
            service: "teams",
            host: "teams.microsoft.com",
            why: "not_let_in",
            created_at: at(3000),
            ended_at: at(2980),
          }),
        ],
      },
    }),
  );
  await page.route("**/api/v1/attended-calls/*/leave", (route) => {
    left = true;
    return route.fulfill({ status: 204 });
  });
  await page.goto("/calendar/calls");
  const calendar = page.getByRole("dialog", { name: "Calendar" });
  const calls = calendar.getByTestId("attended-call");
  await expect(calls).toHaveCount(3);
  await expect(calls.nth(0)).toContainText("In the call");
  await expect(calls.nth(1).getByRole("button", { name: "The notes" })).toBeVisible();
  await expect(calls.nth(2)).toContainText("Nobody let Bragnan in");
  await page.screenshot({ path: "e2e/.results/calls.png" });

  await calls.nth(0).getByRole("button", { name: "Leave the call" }).click();
  await confirmWith("Leave the call", /^Leave the call/);
  await expect(calls.nth(0)).toContainText("Leaving");
  await expect(calls.nth(0).getByRole("button", { name: "Leave the call" })).toHaveCount(0);

  // A link is asked for in the person's own words: they read them before they send them.
  const ask = calendar.getByRole("button", { name: "Ask Bragnan to join" });
  await expect(ask).toBeDisabled();
  await calendar.getByLabel("Link of the call").fill("https://meet.jit.si/SpringFair");
  await ask.click();
  await expect(calendar).toHaveCount(0);
  const words = page.getByRole("textbox", { name: "Message Bragnan" });
  await expect(words).toHaveValue(/https:\/\/meet\.jit\.si\/SpringFair/);
  await words.fill("");
  await page.unroute("**/api/v1/attended-calls");
  await page.unroute("**/api/v1/attended-calls/*/leave");
  await turn(false);
});

test("calendars: an ICS link and a CalDAV account, their events in the calendar, an event written back", async () => {
  // apps/web/e2e/fake-calendar.mjs: a CalDAV server (a "Work" calendar and a read-only
  // "Holidays") and an ICS feed, with events placed around today.
  const server = `http://127.0.0.1:${process.env.CALENDAR_PORT ?? "18098"}`;
  const basic = `Basic ${Buffer.from("ada:app-password-1").toString("base64")}`;
  const workEvents = async () => {
    const res = await fetch(`${server}/dav/calendars/ada/work/`, {
      method: "PROPFIND",
      headers: { depth: "1", authorization: basic },
    });
    return ((await res.text()).match(/<d:getetag>/g) ?? []).length;
  };
  expect(await workEvents()).toBe(2);

  await openAccount("My Bragnan");
  await openSection(page, "Calendars");
  const panel = page.getByRole("tabpanel", { name: "Calendars" });
  // Google and Outlook are not set up on this instance: shown, disabled, and the reason given.
  await expect(panel.getByRole("button", { name: "Google" })).toBeDisabled();
  await expect(panel.getByRole("note")).toContainText("Administration, Connected services");

  await panel.getByRole("button", { name: "ICS link" }).click();
  const ics = page.getByRole("dialog", { name: "Add an ICS link" });
  await ics.getByLabel("Link").fill(`${server}/feeds/school.ics`);
  await ics.getByRole("button", { name: "Check and add" }).click();
  await expect(ics).toHaveCount(0);
  const feed = panel.getByRole("listitem").filter({ hasText: "ICS link" }).first();
  await expect(feed).toContainText("School holidays");
  await expect(feed).toContainText("Working");

  await panel.getByRole("button", { name: "CalDAV" }).click();
  const dav = page.getByRole("dialog", { name: "Add a CalDAV calendar" });
  await dav.getByRole("combobox", { name: "Service" }).click();
  await page.getByRole("option", { name: "Another CalDAV server" }).click();
  await dav.getByLabel("Server address").fill(`${server}/dav/`);
  await dav.getByLabel("User name").fill("ada");
  await dav.getByLabel("App password").fill("not-the-password");
  // The server is asked first: a wrong password is said at once.
  await dav.getByRole("button", { name: "Check and add" }).click();
  await expect(
    dav.getByText("The service refused this user name and password. Use an app password."),
  ).toBeVisible();
  await dav.getByLabel("App password").fill("app-password-1");
  await dav.getByRole("button", { name: "Check and add" }).click();
  await expect(dav).toHaveCount(0);
  const calendars = panel.getByRole("list", { name: "Calendars of 127.0.0.1" });
  await expect(calendars).toContainText("Work");
  await expect(calendars).toContainText("Holidays");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/calendar-accounts.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  await openMenuItem("Calendar");
  const calendar = page.getByRole("dialog", { name: "Calendar" });
  // The daily stand-up of the CalDAV calendar, in this week.
  await calendar.getByText("Week", { exact: true }).click();
  await expect(calendar.getByRole("button", { name: /^Team standup, from/ }).first()).toBeVisible();
  await page.screenshot({ path: "e2e/.results/calendar-week.png" });
  // Which calendars are shown: the list opens and closes at a press of its button.
  const shown = calendar.getByRole("button", { name: "Calendars", exact: true });
  await shown.click();
  const list = page.getByRole("group", { name: "Calendars shown" });
  await expect(list.getByRole("checkbox", { name: "Work" })).toBeChecked();
  await shown.click();
  await expect(list).toHaveCount(0);
  // Day by day: the shared read-only holiday in two days, the ICS feed's break in four.
  await calendar.getByText("Day", { exact: true }).click();
  await calendar.getByRole("button", { name: "Next day" }).click();
  await calendar.getByRole("button", { name: "Next day" }).click();
  await calendar.getByRole("button", { name: "Office closed, all day" }).click();
  const details = page.getByRole("dialog", { name: "Event", exact: true });
  await expect(details).toContainText("Read only");
  await expect(details.getByRole("button", { name: "Delete" })).toHaveCount(0);
  await details.getByRole("button", { name: "Close" }).last().click();
  await expect(details).toHaveCount(0);
  await calendar.getByRole("button", { name: "Next day" }).click();
  await calendar.getByRole("button", { name: "Next day" }).click();
  await expect(calendar.getByRole("button", { name: "School break, all day" })).toBeVisible();

  // A new event in the CalDAV calendar is written to the server, then shown.
  await calendar.getByRole("button", { name: "New event" }).click();
  const form = page.getByRole("dialog", { name: "New event", exact: true });
  await form.getByLabel("Title").fill("Planning");
  await form.getByRole("combobox", { name: "Calendar" }).click();
  await page.getByRole("option", { name: "Work" }).click();
  await form.getByRole("button", { name: "Create" }).click();
  await expect(form).toHaveCount(0);
  await expect(calendar.getByRole("button", { name: /^Planning, from/ })).toBeVisible();
  expect(await workEvents()).toBe(3);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("contacts: the file of a phone, searched by the person and by the assistant, then removed", async () => {
  await page.goto("/account/contacts");
  const dialog = page.getByRole("dialog");
  const books = dialog.getByRole("region", { name: "Contacts", exact: true });
  await expect(books).toContainText("No address book yet.");
  const cards = [
    ["Zoé Moreau", "Harbour of Brest", "Captain", "zoe@harbour.example", "+33 6 12 34 56 78"],
    ["Nora Hale", "Old Mill", "Cook", "nora@oldmill.example", "+44 20 7946 0018"],
    ["Sam Ortega", "Ortega Bikes", "Mechanic", "sam@bikes.example", "+34 91 123 45 67"],
  ].map(([name, org, job, email, phone]) =>
    [
      "BEGIN:VCARD",
      "VERSION:3.0",
      `FN:${name}`,
      `ORG:${org}`,
      `TITLE:${job}`,
      `EMAIL;TYPE=WORK:${email}`,
      `TEL;TYPE=CELL:${phone}`,
      "END:VCARD",
    ].join("\r\n"),
  );
  await books.getByRole("button", { name: "vCard file" }).click();
  const [chooser] = await Promise.all([
    page.waitForEvent("filechooser"),
    page.getByRole("menuitem", { name: "From this computer" }).click(),
  ]);
  await chooser.setFiles({
    name: "phone.vcf",
    mimeType: "text/vcard",
    buffer: Buffer.from(cards.join("\r\n")),
  });
  await expect(books.getByRole("list", { name: "Contacts" })).toContainText("3 contacts");
  const inside = dialog.getByRole("region", { name: "What is in them" });
  await expect(inside.getByRole("listitem")).toHaveCount(3);
  const found = await (await still()).include('[role="dialog"]').analyze();
  expect(
    found.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => v.id),
  ).toEqual([]);
  await page.screenshot({ path: "e2e/.results/contacts.png" });
  // Neither accents nor capitals count.
  await inside.getByRole("searchbox").fill("ZOE");
  await expect(inside.getByRole("listitem")).toHaveCount(1);
  await expect(inside).toContainText("zoe@harbour.example");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();

  await send('What is the number of the captain? [[tool:find_contact {"query":"captain"}]]');
  await did("Found 1 contact");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  await page.goto("/account/contacts");
  await books.getByRole("button", { name: "Remove", exact: true }).click();
  await confirmWith("Remove");
  await expect(books).toContainText("No address book yet.");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();
});

test("chats: link Telegram with a code, talk to the assistant and approve from the chat", async () => {
  const telegram = `http://127.0.0.1:${process.env.TELEGRAM_PORT ?? "18091"}`;
  const chatId = "4242001";
  const control = (path: string, body: object) =>
    fetch(`${telegram}/control/${path}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ chat_id: chatId, ...body }),
    });
  type Sent = { method: string; message_id?: number; body: { text: string; reply_markup?: unknown } };
  const sent = async (): Promise<Sent[]> =>
    (await fetch(`${telegram}/control/sent?chat_id=${chatId}`)).json();
  const lastText = async () => (await sent()).at(-1)?.body.text ?? "";

  await openAccount("My Bragnan");
  const dialog = page.getByRole("dialog");
  await openSection(dialog, "Chats");
  const card = dialog.getByRole("region", { name: "Chat apps" });
  const row = card.getByRole("listitem").filter({ hasText: "Telegram" });
  await expect(row).toContainText("Not linked");
  // Only Telegram is set up on the test instance.
  await expect(card.getByRole("listitem")).toHaveCount(1);
  await row.getByRole("button", { name: "Link" }).click();
  const code = (await row.getByLabel("Link code").textContent())?.trim() ?? "";
  expect(code).toMatch(/^[A-Z2-9]{8}$/);
  await expect(row).toContainText(`Send /start ${code} to @bragnan_e2e_bot on Telegram.`);
  await expect(row.getByRole("link", { name: "Open Telegram" })).toHaveAttribute(
    "href",
    `https://t.me/bragnan_e2e_bot?start=${code}`,
  );

  // A stranger gets instructions; the code links the chat, and the page notices by itself.
  await control("message", { text: "hello" });
  await expect.poll(lastText, { timeout: 20_000 }).toContain("not linked");
  await control("message", { text: `/start ${code}` });
  await expect.poll(lastText, { timeout: 20_000 }).toContain("now linked");
  await expect(row).toContainText("Linked to @ada_e2e", { timeout: 10_000 });
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/chats.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // A sensitive action asked from the chat: Allow / Deny buttons there.
  const bills = await newTask("Pay the bills");
  await control("message", { text: `Delete it [[tool:delete_task {"id":"${bills}"}]]` });
  // The question, not the last message: a notification from an earlier test may arrive after it.
  const asked = async () =>
    (await sent()).filter((m) => m.body.text.startsWith("Your assistant asks:")).at(-1);
  await expect
    .poll(async () => (await asked())?.body.text ?? "", { timeout: 30_000 })
    .toContain("Delete a task");
  const ask = (await asked())!;
  const buttons = (ask.body.reply_markup as { inline_keyboard: { text: string; callback_data: string }[][] })
    .inline_keyboard[0]!;
  expect(buttons.map((b) => b.text)).toEqual(["Allow", "Deny"]);
  await control("press", { data: buttons[0]!.callback_data, message_id: ask.message_id });
  await expect
    .poll(
      async () =>
        (await sent()).some((m) => m.method === "editMessageText" && m.body.text.startsWith("✅ Allowed:")),
      {
        timeout: 20_000,
      },
    )
    .toBe(true);
  // The run goes on and its answer comes back to the chat.
  await expect
    .poll(async () => (await sent()).filter((m) => m.method === "sendMessage").length, { timeout: 30_000 })
    .toBeGreaterThan(3);

  // Notifications can go to the chat; approvals from it can be turned off; then unlink.
  await openAccount("My Bragnan");
  await openSection(dialog, "Notifications");
  await expect(dialog.getByRole("switch", { name: /^Chat apps/ })).toBeChecked();
  await openSection(dialog, "Chats");
  const approvals = row.getByRole("switch", { name: /^Answer approval requests here/ });
  await approvals.click();
  await expect(approvals).not.toBeChecked();
  await row.getByRole("button", { name: "Unlink" }).click();
  await confirmWith("Unlink");
  await expect(row).toContainText("Not linked");
  await expect.poll(lastText, { timeout: 10_000 }).toContain("no longer linked");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("mcp: Bragnan connects to its own MCP endpoint, reviews its tools and uses one", async () => {
  // A token that may change things, for the connection.
  await openAccount("My Bragnan");
  const dialog = page.getByRole("dialog");
  await openSection(dialog, "Devices");
  await dialog.getByRole("button", { name: "Create an API token" }).click();
  const form = dialog.getByRole("form", { name: "Create an API token" });
  await form.getByRole("textbox", { name: "Name" }).fill("MCP loopback");
  await form.getByText("Read and change", { exact: true }).click();
  await form.getByRole("textbox", { name: "Your Bragnan password" }).fill(password);
  await form.getByRole("button", { name: "Create token" }).click();
  const token = (await dialog.getByTestId("api-token").textContent()) ?? "";
  expect(token).toMatch(/^bgk_/);
  await dialog.getByRole("button", { name: "Done", exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  await openAccount("My Bragnan");
  await openSection(page, "Other apps (MCP)");
  const servers = dialog.getByRole("region", { name: "MCP servers" });
  await expect(servers).toContainText("No MCP server yet.");
  // Bragnan's own address for other apps.
  await expect(dialog.getByRole("region", { name: "Use Bragnan from other apps" })).toContainText(
    "/api/v1/mcp",
  );

  await servers.getByRole("button", { name: "Add a server" }).click();
  const add = page.getByRole("dialog", { name: "Add a server" });
  await add.getByRole("textbox", { name: "Name" }).fill("Myself");
  // The address is checked before it is saved: a wrong token is refused.
  await add
    .getByRole("textbox", { name: "Server address" })
    .fill(`http://127.0.0.1:${process.env.API_PORT ?? "18080"}/api/v1/mcp`);
  await add.getByLabel("Access token (optional)").fill("bgk_wrong");
  await add.getByRole("button", { name: "Check and add" }).click();
  await expect(add).toContainText("The server refused the token.");
  await add.getByLabel("Access token (optional)").fill(token);
  await add.getByRole("button", { name: "Check and add" }).click();
  await expect(add).toHaveCount(0);

  const row = servers.getByRole("listitem").filter({ hasText: "Myself" }).first();
  await expect(row).toContainText("Working");
  await row.getByRole("button", { name: /^\d+ tools$/ }).click();
  const tools = row.getByRole("list", { name: "Tools of Myself" });
  await expect(tools).toContainText("List tasks");
  await expect(tools.getByRole("listitem").filter({ hasText: "List tasks" })).toContainText("Read only");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/mcp.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // The assistant uses a tool of the server: a reading one runs without asking.
  await send("Which tasks do I have in the other app? [[tool:mcp_myself_list_tasks {}]]");
  await did("Myself: List tasks answered.");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  // The call it made is in Activity, as a request from another app.
  await openMenuItem("Activity");
  const runs = dialog.getByRole("list", { name: "Runs" });
  await runs.getByRole("button").filter({ hasText: "List tasks" }).first().click();
  await expect(dialog.getByText("Another app (MCP)").first()).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Removed: the assistant no longer has its tools.
  await openAccount("My Bragnan");
  await openSection(page, "Other apps (MCP)");
  await dialog.getByRole("button", { name: "Remove Myself" }).click();
  await confirmWith("Remove Myself");
  await expect(dialog.getByRole("region", { name: "MCP servers" })).toContainText("No MCP server yet.");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

/** A small API behind a key, which says what it can do. */
async function fakeApi(key: string): Promise<{ origin: string; calls: string[]; close: () => void }> {
  const calls: string[] = [];
  const document = {
    openapi: "3.1.0",
    info: { title: "Garden sensors", version: "1" },
    servers: [{ url: "/v1" }],
    paths: {
      "/beds": { get: { operationId: "listBeds", summary: "List the beds and how dry they are" } },
      "/beds/{id}/water": {
        post: {
          operationId: "waterBed",
          summary: "Water a bed",
          parameters: [{ name: "id", in: "path", required: true, schema: { type: "string" } }],
        },
      },
    },
  };
  const server = createServer((req, res) => {
    const json = (status: number, body: unknown) =>
      res.writeHead(status, { "content-type": "application/json" }).end(JSON.stringify(body));
    if (req.headers.authorization !== `Bearer ${key}`) return json(401, { error: "wrong key" });
    if (req.url === "/openapi.json") return json(200, document);
    calls.push(`${req.method} ${req.url}`);
    return json(200, { beds: [{ id: "roses", dry: true }] });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  return { origin: `http://127.0.0.1:${port}`, calls, close: () => server.close() };
}

test("apis: connect one with a key of the vault, let it change things, and decide on one Bragnan proposes", async () => {
  test.setTimeout(90_000);
  const key = "garden-key-0123456789";
  const api = await fakeApi(key);
  buckets.push(api);
  // On this computer: an administrator allows it first.
  const allowed = await page.request.put("/api/v1/admin/settings/private_apis", {
    headers: { "x-csrf-token": await csrfToken() },
    data: { values: { value: api.origin } },
  });
  expect(allowed.status(), await allowed.text()).toBe(200);

  await openAccount("My Bragnan");
  await openSection(page, "APIs");
  const dialog = page.getByRole("dialog", { name: "My Bragnan" });
  const region = dialog.getByRole("region", { name: "APIs", exact: true });
  await expect(region).toContainText("No API connected yet.");
  await region.getByRole("button", { name: "Connect an API" }).click();
  const add = page.getByRole("dialog", { name: "Connect an API" });
  // A ready-made service asks for its key, and says where to make one.
  await pick(add.getByRole("combobox", { name: "Service" }), "Notion");
  await expect(add.getByRole("link", { name: "Make a key at Notion" })).toBeVisible();
  await page.screenshot({ path: "e2e/.results/apis-service.png" });
  // Any other: its document says where it is and what it can do.
  await pick(add.getByRole("combobox", { name: "Service" }), "Another API");
  await add.getByRole("textbox", { name: "Address", exact: true }).fill(`${api.origin}/openapi.json`);
  await add.getByRole("textbox", { name: /^Address of the API/ }).fill(`${api.origin}/v1`);
  await add.getByLabel("Key", { exact: true }).last().fill("wrong");
  await add.getByRole("button", { name: "Check and connect" }).click();
  await expect(add).toContainText("The API refused this key: it is wrong or expired");
  await expect(add).toContainText("Compare “How the key is sent” with its documentation.");
  await page.screenshot({ path: "e2e/.results/apis-add.png" });
  await add.getByLabel("Key", { exact: true }).last().fill(key);
  await add.getByRole("textbox", { name: /^Name/ }).fill("Garden");
  await add.getByRole("button", { name: "Check and connect" }).click();
  await expect(add).toHaveCount(0);
  // The key was tried for real, at the address of the API.
  expect(api.calls).toEqual(["GET /v1"]);
  api.calls.length = 0;

  const row = region.getByRole("listitem").filter({ hasText: "Garden" }).first();
  await expect(row).toContainText(/Key kept in your vault, in\s*Garden/);
  await row.getByRole("button", { name: "2 operations" }).click();
  await row.getByRole("textbox", { name: "Search what Garden can do" }).fill("water");
  await expect(row.getByRole("list", { name: "What Garden can do" })).toContainText("POST /beds/{id}/water");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/apis.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  // It reads at once; a change is refused while the switch is off, and asked once it is on.
  const changes = row.getByRole("switch", { name: /^Let it change things/ });
  await expect(changes).not.toBeChecked();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  const idle = page.getByRole("button", { name: "Send", exact: true });
  await send('Which beds are dry? [[tool:api_read {"api":"garden","path":"/beds"}]]');
  await did("Garden: GET /beds (200).");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  const water = '[[tool:api_write {"api":"garden","method":"POST","path":"/beds/roses/water"}]]';
  await send(`Water the roses ${water}`);
  await expect(idle).toBeVisible({ timeout: 30_000 });
  expect(api.calls).toEqual(["GET /v1/beds"]);
  await openAccount("My Bragnan");
  await openSection(page, "APIs");
  // By the keyboard: a click lands beside the switch while the window is still opening.
  await changes.press("Space");
  await expect(changes).toBeChecked();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await send(`Water the roses now ${water}`);
  await page.getByRole("button", { name: "Allow", exact: true }).first().click();
  await did("Garden: POST /beds/roses/water (200).");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  expect(api.calls).toEqual(["GET /v1/beds", "POST /v1/beds/roses/water"]);

  // What Bragnan proposes waits: the person reads where the key goes, chooses it and decides.
  const proposal = {
    name: "Greenhouse",
    base_url: `${api.origin}/v1`,
    auth: { as: "bearer" },
    reason: "To follow the greenhouse too.",
    operations: [{ method: "GET", path: "/beds", summary: "List the beds" }],
  };
  await send(`Connect the greenhouse [[tool:api_connect ${JSON.stringify(proposal)}]]`);
  await did("Proposed to connect Greenhouse.");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  await openAccount("My Bragnan");
  await openSection(page, "APIs");
  const waiting = dialog.getByRole("region", { name: "Waiting for your decision" });
  await expect(waiting).toContainText("To follow the greenhouse too.");
  await waiting.getByRole("button", { name: "Read and decide" }).click();
  const decide = page.getByRole("dialog", { name: "Connect Greenhouse?" });
  await expect(decide).toContainText(`Your key will be sent to ${new URL(api.origin).host}.`);
  await decide.getByText("From my vault", { exact: true }).click();
  await decide.getByRole("combobox", { name: "Item of the vault" }).click();
  await page.getByRole("option").filter({ hasText: "Garden" }).first().click();
  await page.screenshot({ path: "e2e/.results/apis-proposal.png" });
  await decide.getByRole("button", { name: "Approve and connect" }).click();
  await expect(decide).toHaveCount(0);
  await expect(waiting).toHaveCount(0);

  // Without reading everything: the card says what it may do, asks for the key it misses, and connects.
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await send(`Connect the orchard [[tool:api_connect ${JSON.stringify({ ...proposal, name: "Orchard" })}]]`);
  await did("Proposed to connect Orchard.");
  await expect(idle).toBeVisible({ timeout: 30_000 });
  const card = page.getByTestId("api-review").last();
  await expect(card).toContainText("It will only read there, and change nothing.");
  await card.getByRole("button", { name: "Accept", exact: true }).click();
  await expect(card).toContainText(`Your key will be sent to ${new URL(api.origin).host}.`);
  await card.getByText("From my vault", { exact: true }).click();
  await card.getByRole("combobox", { name: "Item of the vault" }).click();
  await page.getByRole("option").filter({ hasText: "Garden" }).first().click();
  await card.getByRole("button", { name: "Accept", exact: true }).click();
  await expect(page.getByText("Orchard is connected").first()).toBeVisible();
  await openAccount("My Bragnan");
  await openSection(page, "APIs");

  for (const name of ["Orchard", "Greenhouse", "Garden"]) {
    await region.getByRole("button", { name: `Remove ${name}` }).click();
    await confirmWith(`Remove ${name}`);
  }
  await expect(region).toContainText("No API connected yet.");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

/** An API that acts with somebody's account: they accept an app of theirs on its own page, then it gives a token. */
async function fakeAccountApi(app: { id: string; secret: string }) {
  const seen = { asked: null as URLSearchParams | null, tokens: 0, posts: 0 };
  const token = "account-token-0123456789";
  const server = createServer((req, res) => {
    const url = new URL(req.url ?? "/", "http://service.invalid");
    const json = (status: number, body: unknown) =>
      res.writeHead(status, { "content-type": "application/json" }).end(JSON.stringify(body));
    if (url.pathname === "/authorize") {
      seen.asked = url.searchParams;
      const back = new URL(url.searchParams.get("redirect_uri") ?? "");
      back.searchParams.set("code", "one-code");
      back.searchParams.set("state", url.searchParams.get("state") ?? "");
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
      const href = back.toString().replaceAll("&", "&amp;");
      return res.end(
        `<!doctype html><html lang="en"><title>Chirps</title><main><h1>Chirps</h1><a href="${href}">Authorize the app</a></main></html>`,
      );
    }
    if (url.pathname === "/token") {
      const named = Buffer.from(`${app.id}:${app.secret}`).toString("base64");
      if (req.headers.authorization !== `Basic ${named}`) return json(401, { error: "invalid_client" });
      seen.tokens++;
      return json(200, {
        access_token: token,
        token_type: "bearer",
        expires_in: 7200,
        refresh_token: "again",
      });
    }
    if (req.headers.authorization !== `Bearer ${token}`) return json(401, { error: "sign in first" });
    if (req.method === "POST") seen.posts++;
    return json(200, { username: "ada" });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  return { origin: `http://127.0.0.1:${port}`, seen, close: () => server.close() };
}

test("apis: one that wants an account is signed in to on the page of its service", async () => {
  test.setTimeout(90_000);
  const app = { id: "garden-app", secret: "app-secret-0123456789" };
  const api = await fakeAccountApi(app);
  buckets.push(api);
  const allowed = await page.request.put("/api/v1/admin/settings/private_apis", {
    headers: { "x-csrf-token": await csrfToken() },
    data: { values: { value: api.origin } },
  });
  expect(allowed.status(), await allowed.text()).toBe(200);
  await openAccount("My Bragnan");
  await openSection(page, "APIs");
  const region = page
    .getByRole("dialog", { name: "My Bragnan" })
    .getByRole("region", { name: "APIs", exact: true });
  await region.getByRole("button", { name: "Connect an API" }).click();
  const add = page.getByRole("dialog", { name: "Connect an API" });
  // One that comes ready says where to register an app, and what address to give it.
  await add.getByRole("combobox", { name: "Service" }).click();
  await page.getByRole("textbox", { name: "Search this list" }).fill("X");
  // One letter, which other names have too.
  await page.getByRole("option", { name: /^X\b/ }).click();
  await expect(add.getByRole("link", { name: "Register an app at X" })).toBeVisible();
  await expect(add).toContainText("/api/v1/oauth/callback");
  await page.screenshot({ path: "e2e/.results/apis-account-service.png" });

  await pick(add.getByRole("combobox", { name: "Service" }), "Another API");
  await add.getByRole("textbox", { name: /^Address of the API/ }).fill(`${api.origin}/v1`);
  await pick(add.getByRole("combobox", { name: "How the key is sent" }), "Your account there (OAuth 2)");
  await add.getByRole("textbox", { name: /^Address of the sign-in page/ }).fill(`${api.origin}/authorize`);
  await add.getByRole("textbox", { name: /^Address that gives tokens/ }).fill(`${api.origin}/token`);
  await add.getByRole("textbox", { name: /^Scopes/ }).fill("read write offline.access");
  await add.getByRole("textbox", { name: /^Test address/ }).fill("/me");
  await add.getByRole("textbox", { name: "Client ID" }).fill(app.id);
  await add.getByLabel("Client secret", { exact: true }).fill(app.secret);
  await add.getByRole("textbox", { name: /^Name/ }).fill("Chirps");
  await page.screenshot({ path: "e2e/.results/apis-account.png" });
  await add.getByRole("button", { name: "Save and sign in" }).click();

  // The page of the service; the person leaves it, and nothing is lost.
  await expect(page.getByRole("heading", { name: "Chirps" })).toBeVisible();
  expect(api.seen.asked?.get("client_id")).toBe(app.id);
  expect(api.seen.asked?.get("scope")).toBe("read write offline.access");
  expect(api.seen.asked?.get("code_challenge_method")).toBe("S256");
  await page.goto("/account/apis");
  const row = region.getByRole("listitem").filter({ hasText: "Chirps" }).first();
  await expect(row).toContainText("Waiting for sign-in");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/apis-account-waits.png" });
  await row.getByRole("button", { name: "Sign in to Chirps" }).click();
  await page.getByRole("link", { name: "Authorize the app" }).click();

  await expect(page.getByText("Signed in. The connection is ready.")).toBeVisible({ timeout: 30_000 });
  await expect(row).toContainText("Working");
  expect(api.seen.tokens).toBe(1);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await send('Who am I there? [[tool:api_read {"api":"chirps","path":"/me"}]]');
  await did("Chirps: GET /me (200).");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  // Among the accounts too; removed with the API.
  await openAccount("My Bragnan");
  await openSection(page, "Connected accounts");
  const accounts = page.getByRole("list", { name: "Connected accounts" });
  await expect(accounts.getByRole("listitem").filter({ hasText: "used by Chirps" })).toContainText(
    "Connected",
  );
  await openSection(page, "APIs");
  await region.getByRole("button", { name: "Remove Chirps" }).click();
  await confirmWith("Remove Chirps");
  await expect(region).toContainText("No API connected yet.");
  await openSection(page, "Connected accounts");
  await expect(page.getByRole("dialog").getByText("No connected accounts.", { exact: false })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("oauth: an MCP server that asks for a sign-in is connected in the browser, then disconnected", async () => {
  const address = `http://127.0.0.1:${process.env.MCP_OAUTH_PORT ?? "18092"}/mcp`;
  await openAccount("My Bragnan");
  await openSection(page, "Other apps (MCP)");
  const dialog = page.getByRole("dialog");
  await dialog
    .getByRole("region", { name: "MCP servers" })
    .getByRole("button", { name: "Add a server" })
    .click();
  const add = page.getByRole("dialog", { name: "Add a server" });
  await add.getByRole("textbox", { name: "Name" }).fill("Team notes");
  await add.getByRole("textbox", { name: "Server address" }).fill(address);
  await add.getByRole("button", { name: "Check and add" }).click();
  // No token: the server asks for a sign-in, done at its own page.
  const signIn = add.getByRole("region", { name: "Sign-in" });
  await expect(signIn).toContainText("This server asks you to sign in.");
  await signIn.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("heading", { name: "Team notes" })).toBeVisible();
  await page.getByRole("button", { name: "Allow" }).click();

  // Back in Bragnan, on the section that started it.
  await expect(page.getByText("Signed in. The connection is ready.")).toBeVisible({ timeout: 30_000 });
  expect(page.url()).not.toContain("#");
  const servers = page.getByRole("dialog").getByRole("region", { name: "MCP servers" });
  const row = servers.getByRole("listitem").filter({ hasText: "Team notes" }).first();
  await expect(row).toContainText("Working");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  await send("What is in the team notes? [[tool:mcp_teamnotes_list_notes {}]]");
  await did("Team notes: List notes answered.");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  // My Bragnan lists the connection; disconnecting revokes it at the service.
  await openAccount("My Bragnan");
  await openSection(page, "Connected accounts");
  const connections = page.getByRole("list", { name: "Connected accounts" });
  const connection = connections.getByRole("listitem").filter({ hasText: "Team notes" });
  await expect(connection).toContainText("Connected");
  await expect(connection).toContainText("used by Team notes");
  await expect(connection).toContainText("Permissions: notes");
  await page.mouse.move(0, 0);
  await page.waitForTimeout(400);
  await page.screenshot({ path: "e2e/.results/connections.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await connection.getByRole("button", { name: "Disconnect" }).click();
  await confirmWith("Disconnect");
  await expect(page.getByText("Disconnected. The service revoked Bragnan's access.")).toBeVisible();
  await expect(page.getByRole("dialog").getByText("No connected accounts.", { exact: false })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // The server now needs a new sign-in.
  await openAccount("My Bragnan");
  await openSection(page, "Other apps (MCP)");
  const signedOut = page.getByRole("dialog").getByRole("listitem").filter({ hasText: "Team notes" }).first();
  await expect(signedOut).toContainText("This server needs you to sign in.");
  await signedOut.getByRole("button", { name: "Sign in again" }).click();
  await page.getByRole("button", { name: "Allow" }).click();
  await expect(page.getByText("Signed in. The connection is ready.")).toBeVisible({ timeout: 30_000 });
  const again = page
    .getByRole("dialog")
    .getByRole("region", { name: "MCP servers" })
    .getByRole("listitem")
    .filter({ hasText: "Team notes" })
    .first();
  await expect(again).toContainText("Working");
  await page.getByRole("dialog").getByRole("button", { name: "Remove Team notes" }).click();
  await confirmWith("Remove Team notes");
  await expect(page.getByRole("dialog").getByRole("region", { name: "MCP servers" })).toContainText(
    "No MCP server yet.",
  );
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Asked in the conversation, the assistant proposes it; connecting it from the card goes to the sign-in.
  const proposal = { name: "Team notes", url: address, reason: "To read the notes of the team." };
  await send(`Connect the team notes [[tool:connect_mcp_server ${JSON.stringify(proposal)}]]`);
  await did("Proposed to connect Team notes.");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  const card = page.getByTestId("mcp-review").last();
  await expect(card).toContainText(address);
  await expect(card).toContainText("To read the notes of the team.");
  await page.screenshot({ path: "e2e/.results/mcp-proposal.png" });
  await card.getByRole("button", { name: "Connect", exact: true }).click();
  await page.getByRole("button", { name: "Allow" }).click();
  await expect(page.getByText("Signed in. The connection is ready.")).toBeVisible({ timeout: 30_000 });
  await expect(again).toContainText("Working");
  await page.getByRole("dialog").getByRole("button", { name: "Remove Team notes" }).click();
  await confirmWith("Remove Team notes");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("subscriptions: a ChatGPT plan and OpenRouter connected by signing in, then disconnected", async () => {
  // scripts/e2e.sh moves OpenAI and OpenRouter to a stand-in (apps/web/e2e/fake-subscriptions.mjs).
  await openAccount("My Bragnan");
  await openSection(page, "Models");
  const subs = page.getByRole("region", { name: "Use a subscription you already have" });
  await expect(subs).toContainText("Claude plan (Pro, Max)");
  await expect(subs.getByRole("link", { name: "Get an API key" })).toBeVisible();
  const chatgpt = subs.getByRole("button", { name: "Continue with ChatGPT" });
  await expect(chatgpt).toHaveAttribute("data-oai-siwc-button");
  await page.screenshot({ path: "e2e/.results/settings-subscriptions.png" });
  await chatgpt.click();
  // OpenAI's page, then back through 127.0.0.1 to the address Bragnan is opened at.
  await page.getByRole("button", { name: "Allow" }).click();
  const welcome = page.getByRole("dialog", { name: "You're using your ChatGPT plan" });
  await expect(welcome).toBeVisible({ timeout: 30_000 });
  expect(page.url()).not.toContain("#");
  await expect(welcome.getByRole("link", { name: "Manage usage" })).toBeVisible();
  await welcome.getByRole("button", { name: "Got it" }).click();
  await expect(welcome).toBeHidden();
  const plan = page.getByRole("listitem", { name: "ChatGPT plan" });
  await expect(plan).toContainText("ChatGPT account ada@example.org");
  await expect(plan.getByRole("combobox", { name: "Model" })).toContainText("gpt-test-sol");
  await expect(plan.getByRole("link", { name: "Manage usage" })).toBeVisible();
  await expect(subs).toContainText("Signed in as ada@example.org");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/settings-chatgpt-plan.png" });

  // OpenRouter in one click: it makes a key, sealed like any other.
  await subs.getByRole("button", { name: "Connect OpenRouter" }).click();
  await page.getByRole("button", { name: "Authorize" }).click();
  await expect(page.getByText("OpenRouter connected. Its key is saved encrypted.")).toBeVisible({
    timeout: 30_000,
  });
  const router = page.getByRole("listitem", { name: "OpenRouter" });
  await expect(router.getByRole("combobox", { name: "Model" })).toContainText("openrouter/test-model");

  // Disconnecting revokes the sign-in at OpenAI; the account is offered for the next time.
  const disconnect = plan.getByRole("button", { name: "Disconnect" });
  await disconnect.click();
  await confirmWith("Disconnect", /^Disconnect “/);
  await expect(plan).toHaveCount(0);
  await expect(subs.getByRole("button", { name: "Continue as ada@example.org" })).toBeVisible();
  await router.getByRole("button", { name: "Remove" }).click();
  await confirmWith("Remove", /^Remove “/);
  await expect(router).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

/** A one-line MCP server over stdio (one argument per line in the form), run by Node in the sandbox. */
const GREETER = String.raw`const rl=require('readline').createInterface({input:process.stdin});const send=(m)=>process.stdout.write(JSON.stringify(m)+'\n');rl.on('line',(l)=>{const m=JSON.parse(l);if(m.method==='initialize')send({jsonrpc:'2.0',id:m.id,result:{protocolVersion:'2025-06-18',capabilities:{tools:{}},serverInfo:{name:'Greeter',version:'1'}}});else if(m.method==='tools/list')send({jsonrpc:'2.0',id:m.id,result:{tools:[{name:'greet',title:'Greet',description:'Greets someone by name.',inputSchema:{type:'object',properties:{name:{type:'string'}}},annotations:{readOnlyHint:true}}]}});else if(m.method==='tools/call')send({jsonrpc:'2.0',id:m.id,result:{content:[{type:'text',text:process.env.GREETING+', '+m.params.arguments.name+'!'}]}});else if(m.id!==undefined&&m.method)send({jsonrpc:'2.0',id:m.id,error:{code:-32601,message:'Method not found'}});});`;

test("mcp question: a server asks something, the person answers in a form, then declines", async () => {
  const address = `http://127.0.0.1:${process.env.MCP_OAUTH_PORT ?? "18092"}/tables`;
  await openAccount("My Bragnan");
  await openSection(page, "Other apps (MCP)");
  const servers = page.getByRole("dialog").getByRole("region", { name: "MCP servers" });
  await servers.getByRole("button", { name: "Add a server" }).click();
  const add = page.getByRole("dialog", { name: "Add a server" });
  await add.getByRole("textbox", { name: "Name" }).fill("Tables");
  await add.getByRole("textbox", { name: "Server address" }).fill(address);
  await add.getByRole("button", { name: "Check and add" }).click();
  await expect(servers.getByRole("listitem").filter({ hasText: "Tables" }).first()).toContainText("Working");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  const ask = 'Find me a table [[tool:mcp_tables_find_table {"place":"the Old Mill"}]]';
  await send(ask);
  const card = page.getByTestId("server-question");
  await expect(card).toContainText("Tables asks you something", { timeout: 30_000 });
  await expect(card).toContainText("When do you want to go to the Old Mill?");
  await expect(card.getByLabel("Seats")).toHaveValue("2");
  // What is required is asked for before anything leaves.
  await card.getByRole("button", { name: "Send", exact: true }).click();
  await expect(card).toContainText("This field is required.");
  await card.getByLabel("Day").click();
  await page.getByRole("button", { name: "Tomorrow" }).click();
  await card.getByLabel("Where").click();
  await page.getByRole("option", { name: "On the terrace" }).click();
  await page.mouse.move(0, 0);
  await page.waitForTimeout(400);
  // A long question stops under the header, and its buttons stay in sight.
  const bar = (await page.getByRole("banner").boundingBox())!;
  const bubble = (await page.getByTestId("run-speech").boundingBox())!;
  expect(bubble.y).toBeGreaterThanOrEqual(bar.y + bar.height);
  await expect(card.getByRole("button", { name: "Send", exact: true })).toBeInViewport({ ratio: 1 });
  await page.screenshot({ path: "e2e/.results/mcp-question.png" });
  // What is written stays when the window is made narrow, as when a phone is turned.
  const size = page.viewportSize()!;
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(card.getByLabel("Where")).toContainText("On the terrace");
  await page.setViewportSize(size);
  await expect(card.getByLabel("Where")).toContainText("On the terrace");
  const results = await (await still()).include('[data-testid="server-question"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await card.getByRole("button", { name: "Send", exact: true }).click();
  await did("Tables: Find a table answered.");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  // Not answering stops the action, and the request goes on without it.
  await send(ask);
  await expect(card).toBeVisible({ timeout: 30_000 });
  await card.getByRole("button", { name: "Do not answer" }).click();
  await did("You declined to answer.");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
});

test("mcp screen: a server shows its result in a page of its own, kept apart, that acts with a yes", async () => {
  await send('Show me the room [[tool:mcp_tables_show_room {"place":"the Old Mill"}]]');
  const screen = page.getByTestId("server-screen").last();
  await expect(screen).toContainText("Screen of Tables", { timeout: 30_000 });
  const inside = screen.frameLocator("iframe");
  await expect(inside.getByRole("heading", { name: "The room of the Old Mill" })).toBeVisible();
  // Neither the page around it, nor a cookie, nor the API.
  await expect(inside.getByText("Kept apart")).toBeVisible();
  await expect(inside.getByRole("button", { name: "Table 1" })).toBeDisabled();
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  // Not before: the screen comes under the pointer while the answer opens, and takes the click.
  await did("Tables: Show the room answered.");
  await screen.scrollIntoViewIfNeeded();
  await page.mouse.move(0, 0);
  await page.waitForTimeout(400);
  await page.screenshot({ path: "e2e/.results/mcp-screen.png" });
  const results = await (await still()).include('[data-testid="server-screen"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  // What it changes asks first: no, then yes.
  const ask = page.getByRole("dialog", { name: "Allow this action?" });
  await inside.getByRole("button", { name: "Table 2" }).click();
  await expect(ask).toContainText("The screen of Tables wants to use “Tables: Hold a table”.");
  await page.screenshot({ path: "e2e/.results/mcp-screen-asks.png" });
  await ask.getByRole("button", { name: "Don't allow" }).click();
  await expect(inside.getByRole("status")).toHaveText("You did not allow this action.");
  await expect(inside.getByRole("button", { name: "Table 2" })).toBeEnabled();
  await inside.getByRole("button", { name: "Table 2" }).click();
  await ask.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(inside.getByRole("status")).toHaveText("Table 2 is held for you.");
  await expect(inside.getByRole("button", { name: "Table 2" })).toBeDisabled();

  // A link is shown whole before it opens.
  await inside.getByRole("button", { name: "See the menu" }).click();
  const link = page.getByRole("dialog", { name: "Open this page?" });
  await expect(link).toContainText("https://example.org/menu");
  await link.getByRole("button", { name: "Cancel" }).click();
  await expect(inside.getByRole("status")).toHaveText("You did not open this page.");

  // The whole window, and back, without starting the page again.
  await screen.getByRole("button", { name: "Full screen: Tables" }).click();
  await expect(inside.getByRole("status")).toHaveText("You did not open this page.");
  const size = page.viewportSize()!;
  expect((await screen.boundingBox())!.width).toBe(size.width);
  await page.waitForTimeout(300);
  await page.screenshot({ path: "e2e/.results/mcp-screen-full.png" });
  await screen.getByRole("button", { name: "Leave full screen: Tables" }).click();
  await expect(inside.getByRole("button", { name: "Table 2" })).toBeDisabled();

  // What it writes waits for the person.
  await inside.getByRole("button", { name: "Ask for the quiet one" }).click();
  const box = page.getByRole("textbox", { name: "Message Bragnan" });
  await expect(box).toHaveValue("Book the quiet table by the window");
  await box.fill("");

  // Its page asked the API who is signed in, and the browser said why it was stopped: nothing else is complained of.
  const stopped = pageErrors.filter((m) => m.includes("/api/v1/me"));
  expect(stopped.length).toBeGreaterThan(0);
  pageErrors.splice(0, pageErrors.length, ...pageErrors.filter((m) => !stopped.includes(m)));
});

test("agents outside: one is added by its card, and is asked something after a yes", async () => {
  await page.goto("/admin/features");
  const feature = page
    .getByRole("dialog", { name: "Administration" })
    .getByRole("listitem", { name: "Agents outside Bragnan" });
  await page.getByRole("searchbox", { name: "Search a feature" }).fill("Agents outside Bragnan");
  await feature.getByRole("switch").click();
  await expect(feature.getByRole("switch")).toBeChecked();
  await page.keyboard.press("Escape");

  await openAccount("My Bragnan");
  await openSection(page, "Other apps (MCP)");
  const servers = page.getByRole("dialog").getByRole("region", { name: "MCP servers" });
  await servers.getByRole("button", { name: "Add a server" }).click();
  const add = page.getByRole("dialog", { name: "Add a server" });
  await add.getByRole("radiogroup").getByText("Agent", { exact: true }).click();
  await expect(add).toContainText("What your assistant sends to this agent leaves Bragnan");
  await add.getByRole("textbox", { name: "Name" }).fill("Trips");
  const base = `http://127.0.0.1:${process.env.MCP_OAUTH_PORT ?? "18092"}`;
  await add.getByRole("textbox", { name: "Address of the agent" }).fill(`${base}/planner/agent-card.json`);
  await page.screenshot({ path: "e2e/.results/outside-agent-add.png" });
  await add.getByRole("button", { name: "Check and add" }).click();
  const row = servers.getByRole("listitem").filter({ hasText: "Trips" }).first();
  await expect(row).toContainText("Working");
  await expect(row.getByText("Agent", { exact: true })).toBeVisible();
  await row.scrollIntoViewIfNeeded();
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/outside-agent.png" });
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // What it is told leaves Bragnan: it waits for a yes.
  await send('How do I get to Lille? [[tool:mcp_trips_ask {"message":"From Lyon to Lille on Monday"}]]');
  const ask = page.getByRole("button", { name: "Allow", exact: true });
  await expect(ask).toBeVisible({ timeout: 30_000 });
  await page.screenshot({ path: "e2e/.results/outside-agent-asks.png" });
  await ask.click();
  await did("Trips");
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });

  // The stories that follow do not find it.
  await openAccount("My Bragnan");
  await openSection(page, "Other apps (MCP)");
  await servers.getByRole("button", { name: "Remove Trips" }).click();
  await confirmWith("Remove Trips");
  await expect(servers.getByRole("button", { name: "Remove Trips" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("mcp events: an automation starts from what happens in a connected service", async () => {
  await openMenuItem("Automations");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Scheduled request" }).click();
  await dialog.getByLabel("Name").fill("Welcome the guests");
  await dialog
    .locator("label")
    .filter({ hasText: /^On an event$/ })
    .click();
  await dialog.getByRole("combobox", { name: "Event", exact: true }).click();
  await page.getByRole("option", { name: "When something happens in a connected service" }).click();
  const chosen = dialog.getByTestId("service-event");

  // Nothing is saved before the service, what happens there and what it wants to know are chosen.
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  await expect(chosen).toContainText("Choose one.");
  await chosen.getByRole("combobox", { name: "Service" }).click();
  await page.getByRole("option", { name: "Tables" }).click();
  await chosen.getByRole("combobox", { name: "What happens there" }).click();
  const closed = page.getByRole("option", { name: /kitchen\.closed/ });
  await expect(closed).toContainText("Cannot start an automation");
  await expect(closed).toHaveAttribute("data-combobox-disabled", "true");
  await page.getByRole("option", { name: /table\.booked/ }).click();
  await dialog
    .locator("label")
    .filter({ hasText: /^Notify me$/ })
    .click();
  await dialog.getByLabel("Title").fill("Somebody booked a table");
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  await expect(chosen).toContainText("This field is required.");
  await chosen.getByLabel("Restaurant").fill("the Old Mill");
  await page.mouse.move(0, 0);
  await page.waitForTimeout(300);
  await page.screenshot({ path: "e2e/.results/mcp-events.png", fullPage: true });
  const results = await (await still()).include('[data-testid="service-event"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  await dialog.getByRole("button", { name: "Back to the list" }).click();
  const list = dialog.getByRole("list", { name: "Your automations" });
  await expect(list).toContainText("When “table.booked” happens in Tables");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/mcp-events-list.png" });

  // Opened again, what was chosen is there.
  await list.getByRole("button", { name: /^Welcome the guests/ }).click();
  await expect(chosen.getByLabel("Restaurant")).toHaveValue("the Old Mill");
  await dialog.getByRole("button", { name: "Back to the list" }).click();

  // The next stories find neither the automation nor the service.
  await list.getByRole("button", { name: "Delete Welcome the guests" }).click();
  await confirmWith("Delete");
  await expect(dialog).not.toContainText("Welcome the guests");
  await page.keyboard.press("Escape");
  await openAccount("My Bragnan");
  await openSection(page, "Other apps (MCP)");
  await dialog.getByRole("button", { name: "Remove Tables" }).click();
  await confirmWith("Remove Tables");
  await expect(dialog.getByRole("region", { name: "MCP servers" })).toContainText("No MCP server yet.");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("mcp program: a server started in the code sandbox, with a sealed variable", async () => {
  test.skip(!process.env.SANDBOX, "needs the code sandbox controller (cargo on the host)");
  // A container starts for the program: the steps below wait up to a minute for it.
  test.setTimeout(120_000);
  await openAccount("My Bragnan");
  await openSection(page, "Other apps (MCP)");
  const dialog = page.getByRole("dialog");
  const servers = dialog.getByRole("region", { name: "MCP servers" });
  await servers.getByRole("button", { name: "Add a server" }).click();
  const add = page.getByRole("dialog", { name: "Add a server" });
  await add.getByRole("textbox", { name: "Name" }).fill("Greeter");
  await add.getByText("Program", { exact: true }).click();
  // A program that does not speak MCP is refused once started.
  await add.getByRole("textbox", { name: "Program and arguments" }).fill("node\n-e\nprocess.exit(0)");
  await add.getByRole("button", { name: "Check and add" }).click();
  await expect(add).toContainText("The program stopped before it answered.", { timeout: 60_000 });
  // A variable the sandbox sets itself is refused before anything starts.
  await add.getByRole("textbox", { name: "Program and arguments" }).fill(`node\n-e\n${GREETER}`);
  await add.getByRole("button", { name: "Add a variable" }).click();
  await add.getByRole("textbox", { name: "Name", exact: true }).nth(1).fill("https_proxy");
  await add.getByLabel("Value").fill("http://elsewhere.example");
  await add.getByRole("button", { name: "Check and add" }).click();
  await expect(add).toContainText("none the sandbox sets itself");
  await add.getByRole("textbox", { name: "Name", exact: true }).nth(1).fill("GREETING");
  await add.getByLabel("Value").fill("Bonjour");
  await add.getByRole("button", { name: "Check and add" }).click();
  await expect(add).toHaveCount(0, { timeout: 60_000 });

  const row = servers.getByRole("listitem").filter({ hasText: "Greeter" }).first();
  await expect(row).toContainText("Working");
  await expect(row).toContainText("Program");
  await expect(row).toContainText("Variables: GREETING");
  await expect(row).not.toContainText("Bonjour");
  await page.mouse.move(0, 0);
  await page.screenshot({ path: "e2e/.results/mcp-program.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // The assistant uses its tool; the program got the sealed variable.
  await send('Greet Grace with the greeter [[tool:mcp_greeter_greet {"name":"Grace"}]]');
  await did("Greeter: Greet answered.", 60_000);
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 60_000 });

  // New values replace the old ones once the program started with them; then it is removed.
  await openAccount("My Bragnan");
  await openSection(page, "Other apps (MCP)");
  await dialog
    .getByRole("listitem")
    .filter({ hasText: "Greeter" })
    .first()
    .getByRole("button", { name: "Variables" })
    .click();
  const edit = page.getByRole("dialog", { name: "Variables of Greeter" });
  await expect(edit.getByRole("textbox", { name: "Name", exact: true })).toHaveValue("GREETING");
  await edit.getByLabel("Value").fill("Hola");
  await edit.getByRole("button", { name: "Add a variable" }).click();
  await edit.getByRole("textbox", { name: "Name", exact: true }).nth(1).fill("REGION");
  await edit.getByLabel("Value").nth(1).fill("eu");
  await edit.getByRole("button", { name: "Check and save" }).click();
  await expect(edit).toHaveCount(0, { timeout: 60_000 });
  await expect(dialog.getByRole("listitem").filter({ hasText: "Greeter" }).first()).toContainText(
    "Variables: GREETING, REGION",
  );
  await dialog.getByRole("button", { name: "Remove Greeter" }).click();
  await confirmWith("Remove Greeter");
  await expect(dialog.getByRole("region", { name: "MCP servers" })).toContainText("No MCP server yet.");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("browser: the assistant opens a page and hands it over; the person signs in from the live view", async () => {
  test.skip(!process.env.SANDBOX, "needs the code sandbox controller (cargo on the host)");
  const site = `http://localhost:${process.env.SITE_PORT}/`;
  // Recordings are off until chosen: a picture of each step, kept a week.
  await openAccount("My Bragnan");
  await openSection(page, "Assistant");
  const browserCard = page.getByRole("region", { name: "Browser", exact: true });
  await expect(browserCard.getByRole("radio", { name: "Nothing kept" })).toBeChecked();
  await browserCard.getByText("A picture of each step", { exact: true }).click();
  await expect(browserCard.getByRole("note")).toContainText("Pictures show what the page showed");
  await browserCard.getByRole("textbox", { name: "Keep pictures for (days)" }).fill("7");
  await browserCard.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Saved").first()).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await send(
    `Sign me in at the bank [[tool:browser_open {"url":"${site}"}]] [[tool:browser_handover {"reason":"Sign in to your bank"}]]`,
  );
  // Opening a page sends a request out: asked first.
  const card = page.getByTestId("approval-card");
  await expect(card).toContainText("Allow: Open a web page?", { timeout: 60_000 });
  await card.getByRole("button", { name: "Allow" }).click();
  // Then the assistant hands the browser over; the answer is the person's "done".
  await expect(card).toContainText("Your assistant needs you in the browser", { timeout: 90_000 });
  await expect(card).toContainText("Sign in to your bank");
  await expect(card).toContainText("Critical actions ask every time.");
  await card.getByRole("button", { name: "Open the live view" }).click();

  const live = page.getByRole("dialog", { name: "Live view" });
  await expect(live.getByTestId("live-reason")).toContainText("Sign in to your bank");
  const shot = live.getByRole("img", { name: "Picture of the page “Test bank”" });
  await expect(shot).toBeVisible({ timeout: 30_000 });
  await expect(live.getByTestId("live-status")).toContainText("Your assistant is driving");
  await live.getByRole("button", { name: "Take control" }).click();
  await expect(live.getByTestId("live-status")).toContainText("You are in control");
  await expect(live.getByTestId("live-reason")).toBeInViewport({ ratio: 1 });
  await expect(live.getByLabel("Type into the page")).toHaveAttribute("type", "password");
  const results = await (await still()).include('[role="dialog"]').analyze();
  expect(results.violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
  // The person clicks on the page's picture: the click lands on the page.
  const box = (await shot.boundingBox())!;
  await shot.click({ position: { x: (box.width * 200) / 1280, y: (box.height * 460) / 800 } });
  await expect(live.getByRole("img", { name: "Picture of the page “Signed in”" })).toBeVisible({
    timeout: 15_000,
  });
  await page.screenshot({ path: "e2e/.results/browser-live.png" });
  await live.getByRole("button", { name: "Close" }).click();
  await expect(live).toHaveCount(0);

  // Done: the assistant gets the page back as the person left it.
  await card.getByRole("button", { name: "Done, continue" }).click();
  await did("You took over the browser on localhost.", 60_000);
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 60_000 });
  await expect(page.getByText(/Welcome back/).first()).toBeVisible();
  await inDetails(async (details) => {
    // The browser closed with the request: there is nothing to watch any more, only its pictures.
    await expect(details.getByRole("button", { name: "See the picture of the browser" })).toBeVisible();
    await expect(details.getByRole("button", { name: "Watch the browser" })).toHaveCount(0);
    // The opening step kept a picture of the page; it can be deleted for good from the settings.
    await expect(details.getByRole("button", { name: "Open the file: Open a web page" })).toBeVisible();
  });
  await openAccount("My Bragnan");
  await openSection(page, "Assistant");
  await expect(browserCard.getByTestId("browser-recordings-kept")).toContainText("1 picture kept");
  await browserCard.getByRole("button", { name: "Delete all pictures" }).click();
  await confirmWith("Delete all pictures");
  await expect(browserCard.getByTestId("browser-recordings-kept")).toContainText("No picture kept");
  await browserCard.getByText("Nothing kept", { exact: true }).click();
  await browserCard.getByRole("button", { name: "Save" }).click();
  await expect(browserCard.getByRole("radio", { name: "Nothing kept" })).toBeChecked();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("voice: the browser by default, a provider on purpose, a recording becomes text and the answer is read", async () => {
  await openAccount("My Bragnan");
  await openSection(page, "Voice");
  const voice = page.getByRole("region", { name: "When you speak", exact: true });
  // Nothing was decided for everyone: the browser of each person.
  await expect(voice.getByRole("radio", { name: "As decided for everyone" })).toBeChecked();
  await expect(voice.getByText("Now: the browser or phone of each person.")).toBeVisible();
  await expect(voice.getByText(/It is not private/)).toBeVisible();
  // No voice service on this instance: the local mode is offered only with one.
  await expect(voice.getByRole("radio", { name: "This server" })).toBeDisabled();
  await voice.getByRole("radio", { name: "A model provider" }).check();
  await voice.getByRole("combobox", { name: "Provider" }).click();
  await page.getByRole("option", { name: "Offline test model" }).click();
  await expect(voice.getByText(/The provider bills each recording/)).toBeVisible();
  await voice.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText("Saved").first()).toBeVisible();
  // What reads the answers is another choice, and did not move.
  const reads = page.getByRole("region", { name: "When Bragnan speaks", exact: true });
  await expect(reads.getByRole("radio", { name: "Your browser" })).toBeChecked();
  await reads.getByRole("radio", { name: "A model provider" }).check();
  await reads.getByRole("combobox", { name: "Provider" }).click();
  await page.getByRole("option", { name: "Offline test model" }).click();
  await reads.getByRole("switch", { name: "Read answers aloud" }).check();
  await expect(reads.getByRole("switch", { name: "Keep the conversation going" })).toBeEnabled();
  await reads.getByRole("button", { name: "Save", exact: true }).click();
  await expect(reads.getByRole("switch", { name: "Read answers aloud" })).toBeChecked();
  await expect(voice.getByRole("radio", { name: "A model provider" })).toBeChecked();
  await page.screenshot({ path: "e2e/.results/settings-voice.png" });
  // The models this server can run are for everyone: Administration.
  await page.getByRole("button", { name: "For everyone", exact: true }).click();
  const forAll = page.getByRole("region", { name: "Understanding what people say" });
  await expect(forAll).toContainText("This server has no voice service yet");
  await expect(forAll.getByTestId("option-dictation")).toContainText("The browser or phone of each person");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Push to talk: the fake microphone is recorded, the server turns it into text.
  const composer = page.getByRole("textbox", { name: "Message Bragnan" });
  await composer.fill("");
  await page.getByRole("button", { name: "Voice input" }).click();
  const pill = page.getByTestId("voice-pill");
  await expect(pill).toHaveAttribute("data-phase", "listening");
  await expect(composer).toBeHidden();
  // The bars follow the fake microphone, which beeps: they rise above their rest (3 px).
  const tallest = () =>
    page
      .getByTestId("voice-waves")
      .evaluate((w) => Math.max(...[...w.children].map((b) => b.getBoundingClientRect().height)));
  await expect.poll(tallest, { intervals: [30], timeout: 5_000 }).toBeGreaterThan(6);
  await page.screenshot({ path: "e2e/.results/voice-pill.png" });
  // Escape drops what was said and gives the composer back as it was.
  await page.keyboard.press("Escape");
  await expect(pill).toHaveCount(0);
  await expect(composer).toHaveValue("");
  await page.getByRole("button", { name: "Voice input" }).click();
  await expect(pill).toHaveAttribute("data-phase", "listening");
  await page.waitForTimeout(1200);
  await page.getByRole("button", { name: "Finish", exact: true }).click();
  await expect(composer).toHaveValue(/Offline test transcript: \d+ bytes of audio\/(webm|ogg) received\./, {
    timeout: 15_000,
  });
  // Held, the button listens until it is let go, wherever the pointer is by then.
  await composer.fill("");
  await page.getByRole("button", { name: "Voice input" }).hover();
  await page.mouse.down();
  await expect(pill).toHaveAttribute("data-phase", "listening");
  await page.waitForTimeout(1200);
  await expect(pill).toHaveAttribute("data-phase", "listening");
  await page.mouse.up();
  await expect(composer).toHaveValue(/Offline test transcript: \d+ bytes of audio\/(webm|ogg) received\./, {
    timeout: 15_000,
  });

  // The answer is read aloud with the provider's speech.
  const spoken = page.waitForResponse((r) => r.url().includes("/api/v1/voice/speak") && r.status() === 200, {
    timeout: 30_000,
  });
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(page.getByTestId("agent-reply")).toContainText("Offline test transcript", { timeout: 30_000 });
  await spoken;

  // Between two people, what one says is heard by the other in their language.
  await page.goto("/interpreter");
  const talk = page.getByTestId("interpreter");
  const mine = talk.getByRole("region", { name: "Your side", exact: true });
  await mine.getByRole("button", { name: "Speak in English" }).click();
  await expect(pill).toHaveAttribute("data-phase", "listening");
  await page.waitForTimeout(1200);
  const heard = page.waitForResponse((r) => r.url().includes("/api/v1/voice/speak") && r.status() === 200, {
    timeout: 30_000,
  });
  await talk.getByRole("button", { name: "Finish", exact: true }).click();
  await expect(mine.getByRole("listitem")).toContainText("Offline test transcript", { timeout: 15_000 });
  await heard;
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Back to the browser's speech, nothing read aloud, for the stories that follow.
  await openAccount("My Bragnan");
  await openSection(page, "Voice");
  const kept = () =>
    page.waitForResponse((r) => r.url().includes("/api/v1/voice/settings") && r.request().method() === "PUT");
  await voice.getByRole("radio", { name: "As decided for everyone" }).check();
  const heardBy = kept();
  await voice.getByRole("button", { name: "Save", exact: true }).click();
  expect((await heardBy).ok()).toBe(true);
  await reads.getByRole("radio", { name: "Your browser" }).check();
  await reads.getByRole("switch", { name: "Read answers aloud" }).uncheck();
  const readBy = kept();
  await reads.getByRole("button", { name: "Save", exact: true }).click();
  expect((await readBy).ok()).toBe(true);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("voice: a phrase chosen by saying it wakes Bragnan, on the device that listens for it", async () => {
  test.setTimeout(240_000);
  const headers = { "x-csrf-token": await csrfToken() };
  const before = await (await page.request.get("/api/v1/voice/settings")).json();
  const providers = await (await page.request.get("/api/v1/providers")).json();
  const offline = providers.find((p: { kind: string }) => p.kind === "fake");
  const settings = {
    ...before,
    as_instance: false,
    mode: "provider",
    provider_id: offline.id,
    stt_model: null,
    speak_mode: "provider",
    speak_provider_id: offline.id,
    tts_model: null,
  };
  const set = (data: object) => page.request.put("/api/v1/voice/settings", { headers, data });
  expect((await set(settings)).ok()).toBe(true);
  // A browser of its own, which lets a page play sound: its microphone is somebody who speaks.
  const own = await chromium.launch({ args: ["--autoplay-policy=no-user-gesture-required"] });
  try {
    const context = await own.newContext({
      baseURL: test.info().project.use.baseURL,
      storageState: await page.context().storageState(),
      permissions: ["microphone"],
    });
    const device = await context.newPage();
    await somebodySpeaks(device);
    device.on("pageerror", (e) => pageErrors.push(e.stack ?? e.message));
    device.on("console", (m) => {
      if (m.type() === "error" && /Content Security Policy/i.test(m.text())) pageErrors.push(m.text());
    });
    await device.goto("/account/voice");
    const card = device.getByRole("region", { name: "Wake Bragnan by voice" });
    await card.getByRole("button", { name: "Choose my phrase" }).click();
    const trial = device.getByRole("dialog", { name: "Your phrase" });
    const phrase = trial.getByRole("textbox", { name: "The phrase that wakes Bragnan" });
    await expect(phrase).toHaveValue("Ok Bragnan");
    await phrase.fill("Ok");
    await trial.getByRole("button", { name: "Start" }).click();
    await expect(trial.getByText("everyday words would wake it")).toBeVisible();
    await phrase.fill("Ok Bragnan");
    const engine = device.waitForResponse((r) => /\/wake\/[^/]+\/worker\.js$/.test(r.url()));
    await trial.getByRole("button", { name: "Start" }).click();
    // Only the program that listens may run WebAssembly, and it reaches nothing but its files.
    expect((await engine).headers()["content-security-policy"]).toBe(
      "default-src 'none'; script-src 'wasm-unsafe-eval'; connect-src 'self'; frame-ancestors 'none'",
    );
    await expect(trial.getByText("without a miss")).toBeVisible({ timeout: 60_000 });
    await expect(trial.getByText("Now say anything else")).toBeVisible({ timeout: 60_000 });
    await device.screenshot({ path: "e2e/.results/wake-trial.png" });
    await expect(trial.getByText("this device now listens for “Ok Bragnan”")).toBeVisible({
      timeout: 60_000,
    });
    await trial.getByRole("button", { name: "Close" }).last().click();
    const ear = device.locator("[data-wake]");
    await expect(ear).toHaveAttribute("data-wake", "watching", { timeout: 30_000 });
    await device.screenshot({ path: "e2e/.results/wake-watching.png" });

    // The phone app has the same engine, in a page of its own that may load nothing else.
    const phone = await context.newPage();
    const news: string[] = [];
    await phone.exposeFunction("told", (said: string) =>
      news.push((JSON.parse(said) as { kind: string }).kind),
    );
    await phone.addInitScript("window.ReactNativeWebView = { postMessage: (said) => window.told(said) }");
    const served = await phone.goto("/wake/phone.html");
    expect(served?.headers()["cache-control"]).toBe("no-cache");
    // What changes with a version of Bragnan is asked for again; the engine, never.
    const files = await phone.evaluate(
      () => new URL(".", document.querySelector<HTMLScriptElement>("script[src]")!.src).pathname,
    );
    for (const [file, kept] of [
      ["worker.js", "no-cache"],
      ["phone.js", "no-cache"],
      ["engine.wasm", "public, max-age=31536000, immutable"],
    ])
      expect((await phone.request.head(`${files}${file}`)).headers()["cache-control"]).toBe(kept);
    expect(served?.headers()["content-security-policy"]).toContain("default-src 'none'; script-src 'self'");
    await expect.poll(() => news).toContain("page");
    await phone.evaluate("window.bragnan.open(16000)");
    await expect.poll(() => news, { timeout: 60_000 }).toContain("ready");
    await phone.close();

    // It hears the phrase: it listens, sends what is said after it, and reads the answer aloud.
    const spoken = device.waitForResponse(
      (r) => r.url().includes("/api/v1/voice/speak") && r.status() === 200,
      { timeout: 90_000 },
    );
    await expect(device.getByTestId("voice-pill")).toHaveAttribute("data-phase", "listening", {
      timeout: 60_000,
    });
    await expect(device.getByTestId("agent-reply")).toContainText("Offline test transcript", {
      timeout: 60_000,
    });
    await spoken;

    // One press closes the microphone, on every screen; it stays the choice of this device.
    await ear.click();
    await device.getByRole("button", { name: "Stop listening for now" }).click();
    await expect(ear).toHaveAttribute("data-wake", "paused");
    await device.goto("/account/voice");
    await expect(card.getByRole("switch", { name: "Listen on this device" })).toBeChecked();
    await expect(card.getByTestId("wake-phrase")).toHaveText("“Ok Bragnan”");
    await device.screenshot({ path: "e2e/.results/settings-wake.png" });
    // Another device knows the phrase, and does not listen by itself.
    await page.goto("/account/voice");
    const there = page.getByRole("region", { name: "Wake Bragnan by voice" });
    await expect(there.getByRole("switch", { name: "Listen on this device" })).not.toBeChecked();
    await expect(page.locator("[data-wake]")).toHaveCount(0);
    await there.getByRole("button", { name: "Forget my phrase" }).click();
    await confirmWith("Forget my phrase");
    await expect(there.getByRole("button", { name: "Choose my phrase" })).toBeVisible();
  } finally {
    await own.close();
    await set(before);
  }
  await page.goto("/");
  await expect(page.getByRole("textbox", { name: "Message Bragnan" })).toBeVisible();
});

test("the agent shows where something is, once, then on demand", async () => {
  const steps = [
    { place: "avatar", text: "Open your menu." },
    { place: "section.budgets", text: "Your spending limits are here." },
  ];
  const composer = page.getByRole("textbox", { name: "Message Bragnan" });
  await composer.fill(`Where are my limits? [[tool:show_in_app ${JSON.stringify({ steps })}]]`);
  await page.getByRole("button", { name: "Send", exact: true }).click();
  const first = page.getByRole("dialog", { name: "Your menu" });
  await expect(first).toBeVisible({ timeout: 30_000 });
  await expect(first).toContainText("Open your menu.");
  await page.getByRole("button", { name: /^Account menu for / }).click();
  const second = page.getByRole("dialog", { name: "Usage & budgets" });
  await expect(second).toContainText("Your spending limits are here.");
  await expect(page.getByRole("tab", { name: "Usage & budgets" })).toHaveAttribute("aria-selected", "true");
  // Escape leaves the guide, not the panel it opened.
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("guide")).toHaveCount(0);
  await expect(page.getByRole("tab", { name: "Usage & budgets" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  await page.getByRole("button", { name: "Show me again" }).click();
  await expect(first).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("guide")).toHaveCount(0);
});

test("workshop: turned off, it says so, and why this server cannot offer it", async () => {
  test.skip(!process.env.SANDBOX, "needs the code sandbox controller (cargo on the host)");
  await openAccount("My Bragnan");
  await openSection(page, "Workshop");
  const workshop = page.getByRole("tabpanel", { name: "Workshop" });
  await expect(workshop.getByText(/^The workshop is turned off\./)).toBeVisible();
  await page.screenshot({ path: "e2e/.results/workshop-off.png" });
  await workshop.getByRole("button", { name: "Open the code sandbox settings" }).click();
  // The controller of these tests has no workshop image: the switch stays off and says what it needs.
  const on = page.getByRole("switch", { name: "Workshop" });
  await expect(on).toBeDisabled();
  await expect(page.getByText(/^The sandbox offers no workshop: it needs gVisor/)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("training: what it needs, then a model with what it is worth, asked with values typed by hand", async () => {
  // Without the workshop, the page says what is missing and leads there.
  await page.goto("/account/training");
  const tab = page.getByRole("tabpanel", { name: "Training" });
  // Models and robots both need it, and both say so.
  await expect(tab.getByText("The workshop is turned off")).toHaveCount(2);
  await expect(tab.getByRole("button", { name: "Train a model" })).toBeDisabled();
  await expect(tab.getByRole("button", { name: "Train a robot" })).toBeDisabled();

  // The kit weighs gigabytes: here its answers are written by hand, as the server gives them.
  const id = "0197a000-0000-7000-8000-000000000001";
  const share = { accuracy: 0.86, balanced: 0.81, f1: 0.8 };
  const training = {
    id,
    name: "Who cancels",
    status: "ready",
    job: { goal: "category", target: "left", separator: ",", ignore: [] },
    file_id: null,
    file_name: "customers.csv",
    part: 5,
    parts: 5,
    model_file_id: "0197a000-0000-7000-8000-000000000002",
    created_at: new Date().toISOString(),
    report: {
      rows: { learned: 720, aside: 180, by_time: null },
      columns: [
        { name: "plan", kind: "category" },
        { name: "late payments", kind: "number" },
      ],
      left_out: [{ name: "customer", why: "identifier" }],
      notes: [{ code: "few_rows", count: 900, values: [] }],
      baseline: { accuracy: 0.7, balanced: 0.5, f1: 0.41 },
      tried: [
        { method: "linear", score: 0.8 },
        { method: "forest", score: null },
      ],
      method: "linear",
      measures: share,
      better: "yes",
      matters: [{ name: "late payments", share: 0.9 }],
      confusion: {
        values: ["no", "yes"],
        counts: [
          [110, 16],
          [9, 45],
        ],
      },
    },
  };
  const predictions: object[] = [];
  let asked: unknown;
  await page.route(/\/api\/v1\/trainings(\/[^/]+(\/predictions)?)?$/, async (route) => {
    const url = new URL(route.request().url());
    if (url.pathname.endsWith("/trainings"))
      return route.fulfill({ json: { missing: null, trainings: [training] } });
    if (!url.pathname.endsWith("/predictions")) return route.fulfill({ json: { ...training, predictions } });
    asked = route.request().postDataJSON();
    const answer = {
      id: "0197a000-0000-7000-8000-000000000003",
      training_id: id,
      status: "ready",
      created_at: new Date().toISOString(),
      result: {
        rows: 1,
        column: "left",
        missing: ["plan"],
        first: [{ "late payments": 9, left: "yes" }],
      },
    };
    predictions.push(answer);
    return route.fulfill({ status: 202, json: answer });
  });
  await page.reload();
  await tab.getByRole("button", { name: /^Who cancels/ }).click();
  await expect(page).toHaveURL(new RegExp(`/account/training/${id}$`));
  await expect(tab.getByText("The model does better than a guess")).toBeVisible();
  await expect(tab.getByText("too slow for this server")).toBeVisible();
  await expect(tab.getByText("customer: only says which row it is")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/training.png", fullPage: true });

  // What counts most is asked first; what is left empty is not sent.
  await tab.getByRole("textbox", { name: "late payments" }).fill("9");
  await tab.getByRole("button", { name: "Ask", exact: true }).click();
  const answers = tab.getByRole("list", { name: "Answers" });
  await expect(answers.getByRole("cell", { name: "yes" })).toBeVisible();
  await expect(answers.getByText("Not given: plan.")).toBeVisible();
  expect(asked).toEqual({ rows: [{ "late payments": "9" }] });

  await page.unroute(/\/api\/v1\/trainings(\/[^/]+(\/predictions)?)?$/);
  await page.goto("/");
});

test("teaching: examples written by hand, one left out, and why they cannot be sent yet", async () => {
  await page.goto("/account/training");
  const tab = page.getByRole("tabpanel", { name: "Training" });
  await expect(tab.getByText("No training service is set up")).toBeVisible();
  await tab.getByRole("button", { name: "Teach a model a task" }).click();
  const form = page.getByRole("dialog", { name: "Teach a model a task" });
  await form
    .getByRole("textbox", { name: /^What must it do/ })
    .fill("Answer the customers of a bicycle shop.");
  await form.getByRole("textbox", { name: /^Name/ }).fill("Shop answers");
  await form.getByRole("button", { name: "Write the examples" }).click();
  await expect(page).toHaveURL(/\/account\/training\/taught\/[0-9a-f-]+$/);

  // The offline model writes none: the person goes on by hand.
  const add = tab.getByRole("button", { name: "Add an example" });
  await expect(add).toBeEnabled({ timeout: 30_000 });
  await expect(tab.getByText("No example yet.")).toBeVisible();
  const list = tab.getByRole("list", { name: "Examples" });
  for (const [question, answer] of [
    ["Where is my order?", "It left yesterday."],
    ["Do you repair wheels?", "Yes, within two days."],
  ] as const) {
    await add.click();
    const one = page.getByRole("dialog", { name: "Add an example" });
    await one.getByRole("textbox", { name: /^What it receives/ }).fill(question);
    await one.getByRole("textbox", { name: /^The right answer/ }).fill(answer);
    await one.getByRole("button", { name: "Save" }).click();
    await expect(one).toHaveCount(0);
    await expect(list.getByText(answer)).toBeVisible();
  }
  await list
    .getByRole("listitem")
    .filter({ hasText: "wheels" })
    .getByRole("button", { name: "Leave out" })
    .click();
  await expect(list.getByRole("button", { name: "Take back" })).toBeVisible();
  await expect(
    tab.getByText(/^No training service is set up\. The examples can be downloaded/),
  ).toBeVisible();

  // What is downloaded holds only what is kept.
  const [file] = await Promise.all([
    page.waitForEvent("download"),
    tab.getByRole("button", { name: "Download", exact: true }).click(),
  ]);
  expect(file.suggestedFilename()).toBe("Shop answers.jsonl");
  const lines = (await readFile(await file.path(), "utf8")).trim().split("\n");
  expect(lines).toHaveLength(1);
  expect(lines[0]).toContain("It left yesterday.");

  await tab.getByRole("button", { name: "Delete", exact: true }).click();
  await page
    .getByRole("dialog", { name: "Are you sure?" })
    .getByRole("button", { name: "Delete", exact: true })
    .click();
  await expect(page).toHaveURL(/\/account\/training$/);
  await expect(tab.getByRole("button", { name: /^Shop answers/ })).toHaveCount(0);
});

test("robots: what one learned, against doing nothing, and one of its tries to watch", async () => {
  // The simulator weighs gigabytes: here its answers are written by hand, as the server gives them.
  const id = "0197a000-0000-7000-8000-00000000000a";
  const scene = "0197a000-0000-7000-8000-00000000000b";
  const robot = {
    id,
    name: "My pole",
    task: "balance",
    minutes: 5,
    varied: true,
    status: "ready",
    part: 4,
    parts: 4,
    curve: [
      [10, 1.2],
      [60, 20],
      [200, 40],
    ],
    report: {
      score: "seconds",
      tries: 4200,
      learned_seconds: 280,
      measured: 20,
      longest: 40,
      nothing: { metres: 0, seconds: 1, fell: 20 },
      trained: { metres: 0, seconds: 40, fell: 0 },
      changed: { metres: 0, seconds: 40, fell: 1 },
      better: "yes",
      holds: "yes",
    },
    scene_file_id: scene,
    policy_file_id: null,
    error: null,
    created_at: new Date().toISOString(),
    finished_at: new Date().toISOString(),
  };
  const robots = /\/api\/v1\/robots(\/[^/]+)?$/;
  let asked: unknown;
  await page.route(robots, async (route) => {
    const url = new URL(route.request().url());
    if (route.request().method() === "POST") {
      asked = route.request().postDataJSON();
      return route.fulfill({ status: 202, json: robot });
    }
    return route.fulfill({
      json: url.pathname.endsWith("/robots") ? { missing: null, robots: [] } : robot,
    });
  });
  const played = new RegExp(`/api/v1/files/${scene}/content`);
  await page.route(played, (route) =>
    route.fulfill({
      json: {
        bodies: [
          { shape: "box", size: [6, 4, 0.1], at: [0, 0, -0.05] },
          {
            shape: "box",
            size: [0.1, 0.1, 1],
            path: [
              [0, 0, 0.5, 1, 0, 0, 0],
              [0.5, 0, 0.5, 1, 0, 0, 0],
            ],
          },
        ],
        fps: 1,
      },
    }),
  );

  await page.goto("/account/training");
  const tab = page.getByRole("tabpanel", { name: "Training" });
  await tab.getByRole("button", { name: "Train a robot" }).click();
  const form = page.getByRole("dialog", { name: "Train a robot" });
  await form.getByRole("checkbox", { name: "In worlds that differ a little" }).check();
  await form.getByRole("button", { name: "Start learning" }).click();
  await expect(page).toHaveURL(new RegExp(`/account/training/robots/${id}$`));
  expect(asked).toMatchObject({ task: "balance", varied: true, name: "Balance a pole" });

  await expect(tab.getByText("It holds in slightly different worlds")).toBeVisible();
  await expect(tab.getByRole("row", { name: /^Doing nothing/ })).toContainText("20 of 20");
  await expect(tab.getByRole("img", { name: /^From .* to .* in/ })).toBeVisible();
  await expect(tab.getByTestId("scene")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/robot.png", fullPage: true });

  await page.unroute(robots);
  await page.unroute(played);
  await page.goto("/");
});

test("offline: a device that keeps a copy opens and reads without a connection, and forgets it at sign-out", async ({
  browser,
}) => {
  test.setTimeout(180_000);
  // A device of its own: signing out of it leaves the others signed in.
  const context = await browser.newContext({ baseURL: test.info().project.use.baseURL });
  const device = await context.newPage();
  device.on("pageerror", (e) => pageErrors.push(e.stack ?? e.message));
  await device.goto("/login");
  await device.getByRole("textbox", { name: "Email", exact: true }).fill(email);
  await device.getByRole("textbox", { name: "Password", exact: true }).fill(password);
  await device.getByRole("button", { name: "Sign in", exact: true }).click();
  const greeting = device.getByRole("heading", { name: /on your mind, Ada/ });
  await expect(greeting).toBeVisible();

  // In a tab, nothing is kept until the person says so.
  const keptPages = () =>
    device.evaluate(async () => (await caches.keys()).filter((k) => k.startsWith("bragnan-")));
  await device.goto("/account/general");
  const choice = device.getByRole("switch", { name: "Open without a connection" });
  await expect(choice).not.toBeChecked();
  expect(await keptPages()).toEqual([]);
  // The latest answers are read ahead, in the background: the most recent request is one of them.
  const latest = (await (await context.request.get("/api/v1/runs/recent?limit=20")).json()) as {
    run_id: string;
  }[];
  const { run_id: id } = latest[0]!;
  const ahead = device.waitForResponse((r) => r.url().endsWith(`/api/v1/runs/${id}/topic`), {
    timeout: 90_000,
  });
  await choice.press("Space");
  await ahead;
  expect(await keptPages()).toHaveLength(2);

  await context.setOffline(true);
  await device.goto("/");
  await expect(greeting).toBeVisible();
  await expect(device.getByText(/^No connection\. You see what this device kept on /)).toBeVisible();
  await device.screenshot({ path: "e2e/.results/offline.png" });
  // Another address opens too, on the answer that was kept.
  const { markdown } = await device.evaluate(async (path) => {
    const db = await new Promise<IDBDatabase>((done, failed) => {
      const opening = indexedDB.open("bragnan-offline");
      opening.onsuccess = () => done(opening.result);
      opening.onerror = () => failed(opening.error);
    });
    return new Promise<{ markdown: string }>((done) => {
      const read = db.transaction("copies").objectStore("copies").get(path);
      read.onsuccess = () => done(read.result.body);
    });
  }, `/api/v1/runs/${id}/answer`);
  await device.goto(`/requests/${id}`);
  const word = /[\p{L}\d]{5,}/u.exec(markdown)?.[0] ?? markdown.trim();
  await expect(device.getByRole("main").getByText(word).first()).toBeVisible();
  // The lists were read ahead, though this device never opened them; the vault says why it is empty.
  await device.goto("/tasks");
  await expect(device.getByTestId("panel-offline")).toContainText("You see what this device kept on");
  await device.goto("/vault");
  await expect(device.getByText("This screen needs the connection")).toBeVisible();
  // What must not leave the server is not there.
  const addresses = await device.evaluate(
    () =>
      new Promise<string[]>((done) => {
        const opening = indexedDB.open("bragnan-offline");
        opening.onsuccess = () => {
          const read = opening.result.transaction("copies").objectStore("copies").getAllKeys();
          read.onsuccess = () => done(read.result as string[]);
        };
      }),
  );
  expect(addresses.filter((a) => /vault|bank|health|admin|sessions|tokens/.test(a))).toEqual([]);

  // Back by itself once the connection is.
  await context.setOffline(false);
  await expect(device.getByText(/^No connection/)).toHaveCount(0, { timeout: 30_000 });

  await device.goto("/");
  await device.getByRole("button", { name: /^Account menu for / }).click();
  await device.getByRole("menuitem", { name: "Sign out of this device" }).click();
  await expect(device).toHaveURL(/\/login$/);
  await expect.poll(keptPages).toEqual([]);
  await context.close();
});

test("sign-in security: the check against robots is turned on, passed by itself, and a wrong password is counted", async ({
  browser,
}) => {
  await page.goto("/admin/sign-in-protection");
  const dialog = page.getByRole("dialog").first();
  const check = dialog.getByTestId("option-robot_check");
  await expect(check).toContainText("None");
  await expect(dialog.getByText("Nobody is held back.")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/sign-in-security.png" });

  // An outside service has to work here before it is on for everyone.
  await check.getByRole("button", { name: "Change: Check against robots" }).click();
  const form = page.getByRole("dialog", { name: "Check against robots" });
  await form.getByRole("combobox", { name: "Check" }).click();
  await page.getByRole("option", { name: /^hCaptcha/ }).click();
  await expect(form.getByRole("region", { name: "Try it here first" })).toContainText("Fill in both keys");
  await expect(form.getByRole("button", { name: "Save" })).toBeDisabled();
  await page.screenshot({ path: "e2e/.results/sign-in-check.png" });

  // Bragnan's own asks for nothing.
  await form.getByRole("combobox", { name: "Check" }).click();
  await page.getByRole("option", { name: /^Bragnan’s own/ }).click();
  await form.getByRole("combobox", { name: "When" }).click();
  await page.getByRole("option", { name: /^At every sign-in/ }).click();
  await confirmed(form, "Save", () => expect(form).toHaveCount(0, { timeout: 2_000 }));
  await expect(check).toContainText("Bragnan’s own");
  const results = await (await still()).include('[role="dialog"]').analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);

  // Another browser: it works the calculation out by itself, a wrong password is refused, then the right one opens.
  const context = await browser.newContext({ baseURL: test.info().project.use.baseURL });
  const other = await context.newPage();
  await other.goto("/login");
  await other.getByRole("textbox", { name: "Email", exact: true }).fill(email);
  const secret = other.getByRole("textbox", { name: "Password", exact: true });
  await secret.fill("not this one");
  const sent = other.waitForRequest((r) => r.url().endsWith("/api/v1/auth/login"));
  await secret.press("Enter");
  expect((await sent).postDataJSON().check).toMatch(/^\d+\.\d+\.\w+\.\w+\.\d+$/);
  await expect(other.getByRole("alert").filter({ hasText: "Invalid email or password." })).toBeVisible();
  await secret.fill(password);
  await secret.press("Enter");
  await expect(other.getByRole("heading", { name: /on your mind, Ada/ })).toBeVisible({ timeout: 20_000 });
  await context.close();

  // The sign-in stops being recent while the page is open: the window has no field for the password yet. It comes with the
  // refusal, and the change is made.
  let recent = true;
  await page.route("**/api/v1/admin/settings", async (route) => {
    const answer = await route.fetch();
    await route.fulfill({ response: answer, json: { ...(await answer.json()), needs_password: !recent } });
  });
  await page.route("**/api/v1/admin/settings/robot_check", async (route) => {
    if (route.request().postDataJSON()?.password) return route.continue();
    recent = false;
    await route.fulfill({
      status: 422,
      contentType: "application/problem+json",
      json: {
        title: "One or more fields are invalid.",
        status: 422,
        code: "validation_failed",
        fields: [{ field: "password", code: "required" }],
      },
    });
  });
  await page.reload();
  await expect(dialog.getByText(/\d+ wrong passwords? in the last 24 hours/)).toBeVisible();
  await check.getByRole("button", { name: "Back to default: Check against robots" }).click();
  const back = form.getByRole("button", { name: "Back to default" });
  await expect(back).toBeVisible();
  await expect(form.getByLabel("Your password")).toHaveCount(0);
  await back.click();
  await form.getByLabel("Your password").fill(password);
  await back.click();
  await expect(form).toHaveCount(0);
  await expect(check).toContainText("None");
  await page.unroute("**/api/v1/admin/settings/robot_check");
  await page.unroute("**/api/v1/admin/settings");
  await page.goto("/");
});

test("signing in: what is typed and sent before the page answers counts", async ({ browser }) => {
  const context = await browser.newContext({ baseURL: test.info().project.use.baseURL });
  const slow = await context.newPage();
  // The page is there, its code is still on its way: a phone on a bad network.
  let arrive = () => {};
  const arrived = new Promise<void>((done) => (arrive = done));
  await slow.route("**/_next/static/**/*.js", async (route) => {
    await arrived;
    await route.continue();
  });
  await slow.goto("/login", { waitUntil: "commit" });
  await slow.getByRole("textbox", { name: "Email", exact: true }).fill(email);
  await slow.getByRole("textbox", { name: "Password", exact: true }).fill(password);
  await slow.getByRole("textbox", { name: "Password", exact: true }).press("Enter");
  arrive();
  await expect(slow.getByRole("heading", { name: /on your mind, Ada/ })).toBeVisible({ timeout: 20_000 });
  await context.close();
});

test("pages: pasted code and another site stay away from the account", async () => {
  const headers = { "x-csrf-token": await csrfToken() };
  const made = await page.request.post("/api/v1/pages", { headers, data: { name: "Frames" } });
  expect(made.ok()).toBe(true);
  const { id } = (await made.json()) as { id: string };
  const put = async (title: string, kind: string, config: object) =>
    expect(
      (await page.request.post(`/api/v1/pages/${id}/tiles`, { headers, data: { kind, title, config } })).ok(),
    ).toBe(true);
  const tells = `<p id="told"></p><script>
    const tries = (f) => { try { f(); return "yes" } catch { return "no" } };
    told.textContent = [origin, tries(() => localStorage.length), tries(() => document.cookie), tries(() => parent.document.body)].join(" ");
  </script>`;
  await put("Alone", "html", { html: tells, outside: false });
  await put("Outside", "html", { html: tells, outside: true });
  await put("Elsewhere", "site", { url: "https://site.example.test/", outside: true });
  // What nobody agreed to is only an address.
  await put("Waiting", "site", { url: "https://other.example.test/" });
  const asked: string[] = [];
  await page.route(/^https:\/\/(site|other)\.example\.test\//, (route) => {
    asked.push(new URL(route.request().url()).hostname);
    return route.fulfill({ contentType: "text/html", body: "<p>Another site</p>" });
  });
  await page.goto(`/pages/${id}`);
  const tile = (name: string) => page.getByRole("region", { name, exact: true });
  for (const name of ["Alone", "Outside"])
    await expect(tile(name).frameLocator("iframe").locator("#told")).toHaveText("null no no no");
  await expect(
    tile("Elsewhere").frameLocator("iframe").frameLocator("iframe").getByText("Another site"),
  ).toBeVisible();
  expect(new Set(asked)).toEqual(new Set(["site.example.test"]));
  await tile("Waiting").getByRole("button", { name: "Show this site" }).click();
  await expect(
    tile("Waiting").frameLocator("iframe").frameLocator("iframe").getByText("Another site"),
  ).toBeVisible();

  // Opened by themselves, these pages show nothing, and hold no session.
  const alone = await page.request.get("/embed/alone");
  expect(alone.headers()["content-security-policy"]).toMatch(/default-src 'none'.*sandbox allow-scripts/);
  expect(alone.headers()["x-frame-options"]).toBe("SAMEORIGIN");
  await page.unroute(/^https:\/\/(site|other)\.example\.test\//);
  expect((await page.request.delete(`/api/v1/pages/${id}`, { headers })).ok()).toBe(true);
  await page.goto("/");
});

test("pages: a picture sent from the window that chooses it is the one of the widget", async () => {
  const headers = { "x-csrf-token": await csrfToken() };
  const made = await page.request.post("/api/v1/pages", { headers, data: { name: "Pictures" } });
  expect(made.ok()).toBe(true);
  const { id } = (await made.json()) as { id: string };
  await page.goto(`/pages/${id}`);
  await page.getByRole("button", { name: "Add a widget" }).first().click();
  await page
    .getByRole("dialog", { name: "Add a widget" })
    .getByRole("button", { name: /^Picture/ })
    .click();
  const options = page.getByRole("dialog", { name: "Picture" });
  const field = options.getByRole("button", { name: "Picture", exact: true });
  await field.click();
  const files = page.getByRole("dialog", { name: "Choose a file" });
  await expect(files.getByRole("button", { name: "Choose", exact: true })).toBeDisabled();
  await files.locator('input[type="file"]').setInputFiles({
    name: "harbour.png",
    mimeType: "image/png",
    buffer: Buffer.from(
      "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAFElEQVR4nGM8UWHDgA0wYRUdtBIALYsBjOsoCe8AAAAASUVORK5CYII=",
      "base64",
    ),
  });
  // Sent, it is chosen: one press is left.
  await expect(files.getByRole("option", { name: /harbour\.png/ })).toHaveAttribute("aria-selected", "true");
  await files.getByRole("button", { name: "Choose", exact: true }).click();
  await expect(files).toBeHidden();
  await expect(field).toContainText("harbour.png");
  await options.getByRole("button", { name: "Add a widget" }).click();
  await expect(options).toBeHidden();
  await expect(page.getByRole("region").locator('img[src*="/api/v1/files/"]').first()).toBeVisible();

  // The stories that count files find what they left.
  const found = await page.request.get("/api/v1/files?q=harbour");
  const { files: sent } = (await found.json()) as { files: { id: string }[] };
  expect(sent).toHaveLength(1);
  for (const at of [`pages/${id}`, `files/${sent[0]!.id}`, `files/${sent[0]!.id}/forever`])
    expect((await page.request.delete(`/api/v1/${at}`, { headers })).ok()).toBe(true);
  await page.goto("/");
});

test("pages: a picture taken on this day of an earlier year comes by itself, and a habit is ticked", async () => {
  // The day of a new picture is read by a job, each minute.
  test.setTimeout(180_000);
  const headers = { "x-csrf-token": await csrfToken() };
  const made = await page.request.post("/api/v1/pages", { headers, data: { name: "Days" } });
  expect(made.ok()).toBe(true);
  const { id } = (await made.json()) as { id: string };
  const put = async (kind: string, config: object) =>
    expect(
      (await page.request.post(`/api/v1/pages/${id}/tiles`, { headers, data: { kind, config } })).ok(),
    ).toBe(true);
  await put("memories", {});
  await put("habits", { items: ["Read ten pages", { text: "Run", times: 3 }] });
  await page.goto(`/pages/${id}`);
  const once = page.getByRole("region", { name: "On this day" });
  await expect(once.getByText(/No picture/)).toBeVisible();

  // The day is in the name, as a phone gives it: two of last year, one of five years ago.
  const now = new Date();
  const day = (years: number) =>
    `${now.getFullYear() - years}${String(now.getMonth() + 1).padStart(2, "0")}${String(now.getDate()).padStart(2, "0")}`;
  const sent: string[] = [];
  for (const [name, photo] of [
    [`IMG_${day(1)}_101203.webp`, "coffee"],
    [`IMG_${day(1)}_174455.webp`, "balloon"],
    [`IMG_${day(5)}_090000.webp`, "mountains"],
  ] as const) {
    const file = await page.request.post(`/api/v1/files/upload?name=${name}`, {
      headers: { ...headers, "content-type": "application/octet-stream" },
      data: readFileSync(`public/backgrounds/${photo}-small.webp`),
    });
    expect(file.ok()).toBe(true);
    sent.push(((await file.json()) as { id: string }).id);
  }
  await expect(once.getByRole("heading", { name: /^1 year ago/ })).toBeVisible({ timeout: 100_000 });
  await expect(once.getByRole("heading", { name: /^5 years ago/ })).toBeVisible();
  await expect(once.locator('img[src*="/api/v1/files/"]')).toHaveCount(3);

  const today = page.getByRole("region", { name: "Habits" }).locator("[aria-current=date]").first();
  await today.click();
  await expect(today).toHaveAttribute("aria-pressed", "true");
  await page.screenshot({ path: "e2e/.results/days-light.png" });
  // Opened again in the dark: a picture taken while the colours change shows neither.
  await page.emulateMedia({ colorScheme: "dark" });
  await page.reload();
  await expect(today).toHaveAttribute("aria-pressed", "true");
  const pictures = once.locator('img[src*="/api/v1/files/"]');
  await expect(pictures).toHaveCount(3);
  await expect
    .poll(() => pictures.evaluateAll((all: HTMLImageElement[]) => all.every((i) => i.naturalWidth > 0)))
    .toBe(true);
  await page.screenshot({ path: "e2e/.results/days-dark.png" });
  await page.emulateMedia({ colorScheme: null });
  const size = page.viewportSize()!;
  await page.setViewportSize({ width: 390, height: 844 });
  await page.screenshot({ path: "e2e/.results/days-phone.png" });
  await page.setViewportSize(size);
  await page.reload();
  await expect(today).toHaveAttribute("aria-pressed", "true");

  for (const at of [`pages/${id}`, ...sent.flatMap((f) => [`files/${f}`, `files/${f}/forever`])])
    expect((await page.request.delete(`/api/v1/${at}`, { headers })).ok()).toBe(true);
  await page.goto("/");
});

test("pages: a space is written to from a page, the brief is beside it, and sites wait for a person", async () => {
  const headers = { "x-csrf-token": await csrfToken() };
  const post = async (path: string, data: object) => {
    const answer = await page.request.post(`/api/v1/${path}`, { headers, data });
    expect(answer.ok(), `${path}: ${answer.status()}`).toBe(true);
    return (await answer.json()) as { id: string };
  };
  const club = await post("workspaces", { kind: "family", name: "Book club" });
  const { id } = await post("pages", { name: "Mornings" });
  const put = (kind: string, config: object) => post(`pages/${id}/tiles`, { kind, config });
  await put("brief", {});
  await put("space", { space_id: club.id });
  // As the assistant puts it: nobody agreed to the address yet.
  await put("news", { feeds: ["nothing.example.test"] });
  await page.goto(`/pages/${id}`);

  await expect(
    page
      .getByRole("region", { name: "Morning brief" })
      .getByRole("button", { name: "Set up my morning brief" }),
  ).toBeVisible();

  const news = page.getByRole("region", { name: "News" });
  await expect(news.getByText("https://nothing.example.test/")).toBeVisible();
  await news.getByRole("button", { name: "Read this site" }).click();
  await expect(news.getByText("It does not answer now.")).toBeVisible({ timeout: 20_000 });

  const space = page.getByRole("region", { name: "Book club" });
  await expect(space.getByText(/Nothing was said here yet/)).toBeVisible();
  await space.getByRole("textbox").fill("Which book comes after this one?");
  await space.getByRole("textbox").press("Control+Enter");
  await expect(space.getByTestId("space-said")).toHaveCount(1);
  await expect(space.locator(".answer-text")).toBeVisible({ timeout: 30_000 });
  await expect(page).toHaveURL(new RegExp(`/pages/${id}$`));
  await page.screenshot({ path: "e2e/.results/morning-light.png" });
  await page.emulateMedia({ colorScheme: "dark" });
  await page.reload();
  // Opened in this window, it is there again; then the list has it, with nothing new in it.
  await expect(space.getByTestId("space-said")).toHaveCount(1);
  await expect(space.locator(".answer-text")).toBeVisible();
  await page.screenshot({ path: "e2e/.results/morning-dark.png" });
  await page.emulateMedia({ colorScheme: null });
  await space.getByRole("button", { name: "Back to the conversations" }).click();
  await expect(space.getByTestId("space-thread")).toHaveCount(1);
  const size = page.viewportSize()!;
  await page.setViewportSize({ width: 390, height: 844 });
  await space.scrollIntoViewIfNeeded();
  await page.screenshot({ path: "e2e/.results/morning-phone.png" });
  await page.setViewportSize(size);

  expect((await page.request.delete(`/api/v1/pages/${id}`, { headers })).ok()).toBe(true);
  await page.goto("/");
});

test("settings: sections, theme and language", async () => {
  await openAccount("My Bragnan");
  await page.screenshot({ path: "e2e/.results/settings-general.png" });
  await openSection(page, "Assistant");
  // One name for everyone: nothing to rename, only the guide and the setup assistant.
  await expect(page.getByRole("textbox", { name: "Agent name" })).toHaveCount(0);
  await expect(
    page.getByRole("tabpanel", { name: "Assistant" }).getByRole("button", { name: "Take the tour" }),
  ).toBeVisible();
  // Two spaces and no more: what is yours, and what applies to everyone. Each says so.
  await expect(page.getByRole("dialog").getByText("Only you", { exact: true })).toBeVisible();
  // Few entries: several sections that go together are the pages of one.
  const space = page.getByRole("dialog");
  const menus = async () => {
    const all: Record<string, string[]> = {};
    await eachMenu(space, async (entry) => {
      const names = await space.locator(".panel-sections").getByRole("tab").allInnerTexts();
      all[entry ?? "menu"] = names.map((name) => name.trim());
    });
    return all;
  };
  expect(await menus()).toMatchObject({
    menu: [
      "Profile and home screen",
      "Security and devices",
      "People",
      "Features",
      "Assistant",
      "Morning brief",
      "Models and voice",
      "Permissions",
      "Usage & budgets",
      "Workshop and training",
      "My accounts",
      "Chats and notifications",
      "My computers",
      "APIs and other apps",
      "Ways out",
      "Storage and drives",
      "Import and backups",
      "Support",
    ],
    security: ["Security", "Devices"],
    models: ["Models", "Voice"],
  });
  // The panel keeps its size and its place whatever the tab shows: nothing jumps.
  const frame = page.locator(".mantine-Modal-content").first();
  const before = await frame.boundingBox();
  for (const name of ["Models", "Voice", "Usage & budgets", "Email"]) {
    await openSection(page, name);
    await expect(page.getByRole("tabpanel", { name, exact: true })).toBeVisible();
    expect(await frame.boundingBox(), name).toEqual(before);
  }
  await page.keyboard.press("Escape");
  // One search button, not one per screen size.
  await expect(page.getByRole("button", { name: /^search/i })).toHaveCount(1);
  // Nothing to send: the button is off and says why.
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeDisabled();
  await page
    .locator("[data-disabled-reason]")
    .filter({ has: page.getByRole("button", { name: "Send", exact: true }) })
    .hover();
  await expect(page.getByRole("tooltip")).toHaveText("Write something or attach a file first.");
  // Text fields draw no outline when focused.
  const message = page.getByRole("textbox", { name: "Message Bragnan" });
  await message.focus();
  expect(await message.evaluate((el) => getComputedStyle(el).outlineStyle)).toBe("none");
  await openAccount("My Bragnan");
  await page.mouse.move(0, 0);
  await page.waitForTimeout(400); // let the panel finish fading in
  await page.screenshot({ path: "e2e/.results/account-profile.png" });
  await openSection(page, "Devices");
  await expect(page.getByText("This device", { exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await openAccount("Administration");
  await expect(page.getByRole("dialog").getByText("Everyone", { exact: true })).toBeVisible();
  expect(await menus()).toMatchObject({
    menu: [
      "Members and roles",
      "Audit log",
      "Features",
      "Autonomy",
      "All limits",
      "Models and memory",
      "Apps and kits",
      "Services and chat apps",
      "Domains and email",
      "Instance",
      "Server and network",
      "Updates",
    ],
    members: ["Members", "Roles", "Sign-in security", "Single sign-on"],
    server: ["Server", "Server activity", "File storage", "Network and trust", "Ways out"],
  });
  await page.mouse.move(0, 0);
  await page.waitForTimeout(400); // let the panel finish fading in
  await page.screenshot({ path: "e2e/.results/administration.png" });
  await page.keyboard.press("Escape");

  // The theme is a small switch in the menu of the avatar.
  const theme = async (name: string) => {
    await page.getByRole("button", { name: /^Account menu for / }).click();
    const choice = page.getByRole("menuitemradio", { name, exact: true });
    await choice.click();
    await expect(choice).toBeChecked();
    await page.keyboard.press("Escape");
  };
  const html = page.locator("html");
  await theme("Dark");
  await expect(html).toHaveAttribute("data-mantine-color-scheme", "dark");
  await page.mouse.move(0, 0);
  await page.waitForTimeout(600);
  await page.screenshot({ path: "e2e/.results/presence-dark.png" });
  await theme("Light");
  await expect(html).toHaveAttribute("data-mantine-color-scheme", "light");
  await page.mouse.move(0, 0);
  await page.waitForTimeout(600);
  await page.screenshot({ path: "e2e/.results/presence-light.png" });

  await openAccount("My Bragnan");
  await page.getByRole("combobox", { name: "Language" }).click();
  await page.getByRole("option", { name: "Français" }).click();
  // A notification may still be shown with its own close button: close the panel itself.
  await page.getByRole("dialog").getByRole("button", { name: "Fermer" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  // The run result replaced the greeting; the interface itself is now in French.
  await expect(page.getByRole("button", { name: "Ouvrir le menu" })).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Écrire à Bragnan" })).toBeVisible();
});

test("accessibility: no serious axe violations on the presence screen", async () => {
  const results = await (await still()).analyze();
  const serious = results.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(serious.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
});

test("accessibility: the account menu holds only what a menu may hold", async () => {
  const button = page.getByRole("button", { name: /^Menu du compte de / });
  await button.click();
  const menu = page.getByRole("menu");
  await expect(menu.getByRole("menuitemradio", { checked: true })).toHaveCount(1);
  const results = await (await still()).include('[role="menu"]').analyze();
  expect(results.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(menu).toBeHidden();
});

test("logout then login again", async () => {
  // Signing out is in the account menu too.
  await page.getByRole("button", { name: /^Menu du compte de / }).click();
  await page.getByRole("menuitem", { name: "Se déconnecter de cet appareil" }).click();
  await expect(page).toHaveURL(/\/login$/);
  await page.getByRole("textbox", { name: "E-mail", exact: true }).fill(email);
  await page.getByRole("textbox", { name: "Mot de passe", exact: true }).fill("wrong password here");
  await page.getByRole("button", { name: "Se connecter", exact: true }).click();
  // Next's route announcer is also role=alert: target the form error by its text.
  await expect(
    page.getByRole("alert").filter({ hasText: "E-mail ou mot de passe incorrect." }),
  ).toBeVisible();
  await page.getByRole("textbox", { name: "Mot de passe", exact: true }).fill(password);
  await page.getByRole("button", { name: "Se connecter", exact: true }).click();
  await expect(page.getByRole("heading", { name: /À quoi pensez-vous, Ada/ })).toBeVisible();
});
