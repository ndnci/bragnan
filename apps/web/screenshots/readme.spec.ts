import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { expect, test, type Browser, type Locator, type Page, type Request } from "@playwright/test";
import type { Schemas } from "@bragnan/sdk";
import layouts from "../../../contracts/layouts.json";
import { documentText, replyTo, type DemoTexts } from "../../../packages/demo/src/words";
import type { DemoAccount, RecordedRun } from "../../../packages/demo/src/types";
import { ABOUT_ME, CARD, LEARNED, PEOPLE, TASKS, TOPICS } from "./history";
import { fixedIds, type FixedIds } from "./ids";
import { withFiles, withInbox } from "./lived";
import {
  listen,
  recordRuns,
  tour,
  visitEverything,
  withLearned,
  withoutOrder,
  type ViewPath,
} from "./record";
import { shelves } from "./shelves";
import { BROWSER_NOW, fixedDates, showFixed } from "./time";
import { tellTrip, TRIP } from "./trip";
import { openSection } from "../e2e/sections";

// Screenshots of the real product, in light and dark, on a fresh demo instance with fictional
// data. Run through scripts/screenshots.sh (the Screenshots workflow); the pictures go to docs/public/screenshots/.
// The named ones illustrate the README and the documentation; the `screen-*` ones are every
// screen and tab of the menu, read from the page, for the previews of pull requests.
test.describe.configure({ mode: "serial" });

const OUT = process.env.SCREENSHOTS_DIR ?? "../../docs/public/screenshots";
const email = "demo@example.test";
const password = `river-${Math.random().toString(36).slice(2)}-passphrase`;
let page: Page;
/** Requests sent while capturing, and the ones the static demo answers. */
const REQUESTS = [
  "What should I prepare before the trip to Lisbon?",
  "Summarise where the garden project stands.",
  "Which tasks are due this week?",
  "What will the trip to Lisbon cost, depending on who comes?",
  "Show me how the Earth and the Moon move around the Sun.",
  "How many plants does the garden need, and what will they cost?",
];
const { demo } = JSON.parse(readFileSync("../../packages/i18n/messages/en.json", "utf8")) as {
  demo: DemoTexts;
};
/** The tasks of the account, by title. */
const taskIds = new Map<string, string>();
/** Ids that stay the same from one capture to the next, for what the universe shows (see ids.ts). */
let ids: FixedIds;
/** Gives a page the hour and the dates of the pictures. */
let fixed: (on: Page) => Promise<void>;
/** What the static demo keeps: its runs, and the answers of the account with history. */
/** The account as it was recorded, without the skills it learned (`withLearned`). */
let recorded: { runs: RecordedRun[]; account: DemoAccount } | undefined;

/**
 * What the offline model does for each request, in order (crates/providers/src/fake.rs): the first
 * one follows a plan, so the demo shows the steps of a request.
 */
function doneFor(request: string): string {
  const call = (tool: string, args: unknown) => `[[tool:${tool} ${JSON.stringify(args)}]]`;
  const icons = ["think", "task", "compare", "write"];
  // The plan with its step `at` under way, those before it done.
  const plan = (at: number) =>
    call("update_plan", {
      steps: Object.values(demo.plan).map((step, i) => ({
        ...step,
        icon: icons[i],
        status: i < at ? "done" : i === at ? "in_progress" : "pending",
      })),
    });
  const calls: Record<string, string[]> = {
    [REQUESTS[0]!]: [
      plan(0),
      call("recall", { query: "trip to Lisbon" }),
      plan(1),
      call("list_tasks", { query: "Lisbon" }),
      plan(2),
      call("update_task", { id: taskIds.get("Renew the passport"), priority: 4 }),
      plan(3),
      plan(4),
    ],
    [REQUESTS[1]!]: [call("recall", { query: "garden" }), call("list_tasks", { query: "garden" })],
    [REQUESTS[2]!]: [call("list_tasks", {})],
  };
  return (calls[request] ?? []).join(" ");
}

test.beforeAll(async ({ browser }) => {
  mkdirSync(OUT, { recursive: true });
  page = await (await browser.newContext()).newPage();
});

async function api(method: "GET" | "POST" | "PATCH" | "PUT" | "DELETE", path: string, data?: unknown) {
  const csrf = (await page.context().cookies()).find((c) => c.name === "bragnan_csrf")?.value ?? "";
  const res = await page.request.fetch(`/api/v1${path}`, {
    method,
    data,
    headers: { "x-csrf-token": csrf },
  });
  expect(res.ok(), `${method} ${path}: ${res.status()} ${await res.text()}`).toBeTruthy();
  return res.status() === 204 ? undefined : res.json();
}

/** Puts a file in Files, in a folder or in none. */
async function upload(name: string, content: Buffer, folder?: string) {
  const csrf = (await page.context().cookies()).find((c) => c.name === "bragnan_csrf")?.value ?? "";
  const where = new URLSearchParams({ name, ...(folder && { folder_id: folder }) });
  const res = await page.request.post(`/api/v1/files/upload?${where.toString()}`, {
    data: content,
    headers: { "x-csrf-token": csrf, "content-type": "application/octet-stream" },
  });
  expect(res.ok(), `upload of ${name}: ${res.status()}`).toBeTruthy();
  return ((await res.json()) as { id: string }).id;
}

/** Fills Files (shelves.ts), and says where each file is and how to empty it again. */
async function fillFiles(browser: Browser) {
  const made: string[] = [];
  const ids = new Map<string, string>();
  for (const { name, favorite, files } of await shelves(browser)) {
    const folder = name ? ((await api("POST", "/folders", { name })) as { id: string }).id : undefined;
    if (folder) made.push(`/folders/${folder}`);
    if (folder && favorite) await api("PUT", `/folders/${folder}/favorite`, { favorite });
    for (const [file, content] of files) {
      const id = await upload(file, content, folder);
      ids.set(file, id);
      if (!folder) made.push(`/files/${id}`);
    }
  }
  const empty = async () => {
    for (const path of made) await api("DELETE", path);
    await api("POST", "/files/trash/empty");
  };
  return { ids, empty };
}

async function openMenuItem(name: string) {
  const orb = page.getByRole("button", { name: /Open menu|Close menu/ });
  if ((await orb.getAttribute("aria-expanded")) !== "true") await orb.click();
  await page.getByRole("menuitem", { name }).click();
}

async function closeDialogs() {
  for (let i = 0; i < 3 && (await page.getByRole("dialog").count()) > 0; i++)
    await page.keyboard.press("Escape");
  // Escape belongs to the text in an editor: its window closes with the cross.
  const cross = page.getByRole("dialog").getByRole("button", { name: "Close", exact: true });
  // One that is closing already can be gone before the click.
  if (await cross.count())
    await cross
      .first()
      .click({ timeout: 5_000 })
      .catch(() => undefined);
  await expect(page.getByRole("dialog")).toHaveCount(0);
}

/** The same view in both themes: `light` and `dark` files named after it. */
async function shoot(name: string, open?: () => Promise<void>) {
  // The last address that `open` asked for: a click beside a window closes it, and the home screen would be in the picture
  // without anybody knowing.
  let asked = "/";
  const follow = (request: Request) => {
    if (request.isNavigationRequest() && request.frame() === page.mainFrame())
      asked = new URL(request.url()).pathname;
  };
  for (const theme of ["light", "dark"] as const) {
    await api("PATCH", "/me", { theme });
    // The pages are the other side of the home screen, without its message box: from there, back to it.
    if (new URL(page.url()).pathname.startsWith("/pages")) await page.goto("/");
    else await page.reload();
    await expect(page.getByRole("textbox", { name: "Message Bragnan" })).toBeVisible();
    asked = "/";
    page.on("request", follow);
    if (open) await open();
    page.off("request", follow);
    await page.mouse.move(0, 0);
    // Under reduced motion the sphere draws a few still frames and the panels open without
    // transitions: let them settle.
    await page.waitForTimeout(1500);
    // What was opened keeps the keyboard, with a frame around it: right for a person, odd in a picture.
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    expect(new URL(page.url()).pathname, `${name}: its screen was closed`).toContain(asked);
    await page.screenshot({ path: `${OUT}/${name}-${theme}.png`, animations: "disabled", caret: "hide" });
    await closeDialogs();
  }
}

async function send(text: string) {
  const runs = async () => (await api("GET", "/activity/runs?limit=40")) as { status: string }[];
  const before = (await runs()).length;
  await page.getByRole("textbox", { name: "Message Bragnan" }).fill(text);
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(page.getByTestId("agent-reply")).toBeVisible({ timeout: 30_000 });
  await expect(page.getByRole("button", { name: "Send", exact: true })).toBeVisible({ timeout: 30_000 });
  // The run is over before anything else happens, so the order of the dates is the same every time.
  // It is counted first: just after the click the server may not know it yet, and the answer on
  // screen may be the one before.
  const live = /^(queued|running|waiting_user|paused)$/;
  const over = async () => {
    const now = await runs();
    return now.length > before && !now.some((r) => live.test(r.status));
  };
  await expect.poll(over, { timeout: 30_000 }).toBe(true);
}

test("a fresh instance with fictional data", async () => {
  const token = process.env.SETUP_TOKEN;
  expect(token, "SETUP_TOKEN").toBeTruthy();
  await page.goto(`/setup#token=${token}`);
  await page.getByRole("textbox", { name: "First name" }).fill("Alex");
  await page.getByRole("textbox", { name: "Last name" }).fill("Demo");
  await page.getByRole("textbox", { name: "Email", exact: true }).fill(email);
  await page.getByRole("textbox", { name: "Password", exact: true }).fill(password);
  await page.getByRole("button", { name: "Create my instance" }).click();
  const wizard = page.getByRole("dialog", { name: "Set up your assistant" });
  await expect(wizard).toBeVisible();
  const next = wizard.getByRole("button", { name: "Next" });
  const finish = wizard.getByRole("button", { name: "Finish" });
  // As many steps as this version has.
  for (let i = 0; i < 20; i++) {
    await expect(next.or(finish)).toBeVisible();
    if (await finish.isVisible()) break;
    await next.click();
  }
  await finish.click();
  const guide = page.getByRole("dialog", { name: "This is Bragnan" });
  await expect(guide).toBeVisible();
  await guide.getByRole("button", { name: "Leave the guide" }).click();
  await closeDialogs();

  // The offline model of the demo mode answers without any provider or key.
  await openMenuItem("My Bragnan");
  await openSection(page, "Models");
  await page.getByRole("button", { name: "Add a provider" }).click();
  const adding = page.getByRole("dialog", { name: "Add a provider" });
  await adding.getByRole("combobox", { name: "Provider" }).click();
  await page.getByRole("option", { name: "Offline test model" }).click();
  await adding.getByRole("button", { name: "Test and save" }).click();
  await expect(adding).toHaveCount(0);
  await expect(page.getByRole("listitem", { name: "Offline test model" })).toBeVisible();
  await closeDialogs();

  const today = new Date();
  const day = (offset: number) => new Date(today.getTime() + offset * 86_400_000).toISOString().slice(0, 10);
  for (const [title, status, priority, due] of TASKS) {
    const task = { title, status, priority, due: due === null ? null : day(due) };
    const { id } = (await api("POST", "/tasks", task)) as { id: string };
    taskIds.set(title, id);
  }

  for (const person of PEOPLE) await api("POST", "/people", person);
  for (const content of ABOUT_ME) await api("POST", "/memory/items", { content });
  for (const { title, kind, note, memories } of TOPICS) {
    const topic = (await api("POST", "/memory/contexts", { title, kind })) as { id: string };
    if (note)
      await api("POST", "/memory/sources/note", {
        title: note.title,
        text: documentText(note),
        context_id: topic.id,
      });
    for (const [content, ...about] of memories) {
      await api("POST", "/memory/items", {
        content,
        context_id: topic.id,
        about: about.map(([name, kind]) => ({ name, kind })),
      });
    }
  }
  // The worker reads the documents: they are in the memory map once it has.
  const waiting = async () =>
    ((await api("GET", "/memory/sources")) as { status: string }[]).filter((d) => d.status !== "indexed")
      .length;
  await expect.poll(waiting, { timeout: 60_000 }).toBe(0);
  // A card (the payment networks' test number), a purchase rule and the card's limits.
  const card = (await api("POST", "/vault/items", {
    kind: "card",
    name: CARD,
    fields: { number: "4111 1111 1111 1111", expiry: "12/30", cvc: "123", holder: "Demo User" },
  })) as { id: string };
  await api("POST", "/vault/purchase-rules", {
    merchant: "books.example",
    max_amount: "30",
    currency: "EUR",
    monthly_cap: "90",
  });
  await api("PUT", `/vault/cards/${card.id}/limits`, {
    currency: "EUR",
    payment: "50",
    week: "120",
    month: "300",
  });

  // A few requests, so that Activity and Statistics have something to show.
  for (const text of REQUESTS) await send(text);

  // The dates the pictures show, moved onto a fixed moment (see time.ts).
  const runs = (await api("GET", "/activity/runs?limit=40")) as { id: string }[];
  const shown = [
    runs,
    ...(await Promise.all(runs.map((r) => api("GET", `/activity/runs/${r.id}`)))),
    await api("GET", "/memory/items?limit=200"),
    await api("GET", "/tasks?place=all&status=todo,in_progress,done"),
  ];
  const { nodes } = (await api("GET", "/memory/graph?depth=2&limit=400")) as {
    nodes: { id: string; kind: string; label: string }[];
  };
  ids = fixedIds(nodes);
  const dates = fixedDates(shown);
  fixed = (on) => showFixed(on, (s) => dates(withoutOrder(s)), ids);
  await fixed(page);
});

test("tasks", async () => {
  await shoot("tasks", async () => {
    await openMenuItem("Tasks");
    await page.getByRole("dialog").getByText("Board", { exact: true }).click();
  });
});

test("memory", async () => {
  await shoot("memory", () => openMenuItem("Memory"));
});

test("activity", async () => {
  await shoot("activity", async () => {
    await openMenuItem("Activity");
    const dialog = page.getByRole("dialog");
    await dialog.getByRole("list", { name: "Runs" }).getByRole("button").first().click();
    // The offline model answers in one step: the timeline shows it better than the map.
    await dialog
      .locator("label")
      .filter({ hasText: /^Timeline$/ })
      .click();
    await expect(dialog.getByRole("list", { name: "Steps, in order" })).toBeVisible();
  });
});

test("statistics", async () => {
  await shoot("statistics", async () => {
    await openMenuItem("Statistics");
    // The demo model has no price: show tokens rather than an unknown cost.
    const days = page.getByRole("dialog").getByRole("region", { name: "Day by day" });
    await days
      .locator("label")
      .filter({ hasText: /^Tokens$/ })
      .click();
    await expect(days.getByRole("img", { name: /per day/ })).toBeVisible();
  });
});

/**
 * Back to the top of what the tab shows: clicking one at the bottom of a long list can scroll the window
 * just enough to reach it, sometimes before the new tab puts it back, sometimes after. A list of
 * sections that scrolls by itself stays where it is, as people see it.
 */
async function fromTheTop(dialog: Locator) {
  await dialog.evaluate((el) => {
    let at = (el.querySelector('[role="tabpanel"]') ?? el.querySelector('[role="tab"], [data-views]'))
      ?.firstElementChild?.parentElement;
    while (at && !/auto|scroll/.test(getComputedStyle(at).overflowY)) at = at.parentElement;
    if (at) at.scrollTop = 0;
  });
}

/** `screen-<screen>[-<tab>]`: the file name of a view, from what the page calls it. */
function viewName(path: ViewPath, taken: Set<string>) {
  const slug = (text: string) =>
    text
      .normalize("NFKD")
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "");
  const base = ["screen", ...path.map(slug)].join("-").slice(0, 54).replace(/-+$/, "");
  let name = base;
  for (let i = 2; taken.has(name); i++) name = `${base}-${i}`;
  taken.add(name);
  return name;
}

// Every screen of the menu and every tab in it, so that a pull request shows what it changes,
// including a screen or a tab that did not exist before.
test("every screen and tab", async ({ browser }) => {
  test.setTimeout(15 * 60_000);
  const { empty: emptyFiles } = await fillFiles(browser);
  // An install has the manager, whose buttons install and uninstall the optional parts; this one, made for
  // the pictures, has none.
  const server = "**/api/v1/admin/server";
  await page.route(server, async (route) => {
    const response = await route.fetch();
    const here = (await response.json()) as Schemas["ServerInfo"];
    const on = ["antivirus", "sandbox", "search"];
    const components = (
      ["antivirus", "voice", "models", "sandbox", "relaynest", "search", "signal"] as const
    ).map((component) => ({ component, installed: on.includes(component), running: on.includes(component) }));
    const night = (n: number) => new Date(Date.now() - n * 86_400_000).toISOString().slice(0, 10);
    const backups = [1, 2, 3].map((n) => ({
      file: `bragnan-${night(n).replaceAll("-", "")}T030000Z.tar`,
      made_at: `${night(n)}T03:00:00Z`,
      bytes: 1.4e9 - n * 2e7,
    }));
    const status: Schemas["ServerStatus"] = {
      backups,
      backups_encrypted: false,
      backups_kept: 7,
      components,
      disk_free_bytes: 90e9,
      folder: "/opt/bragnan",
      gvisor: true,
      memory_available_bytes: 9e9,
      memory_bytes: 16e9,
    };
    await route.fulfill({ response, json: { ...here, manager: true, status } });
  });
  for (const theme of ["light", "dark"] as const) {
    await api("PATCH", "/me", { theme });
    const taken = new Set<string>();
    await tour(page, async (path, dialog) => {
      await page.mouse.move(0, 0);
      await page.waitForTimeout(700);
      await fromTheTop(dialog);
      await page.waitForTimeout(100);
      const name = viewName(path, taken);
      await page.screenshot({ path: `${OUT}/${name}-${theme}.png`, animations: "disabled", caret: "hide" });
    });
  }
  await page.unroute(server);
  // The static demo, recorded next, has documents of its own.
  await emptyFiles();
});

/** A new browser signed in as the given account, with the real dates (no fixed time). */
async function signedIn(browser: Browser, login: { email: string; password: string }) {
  const context = await browser.newContext();
  const res = await context.request.post("/api/v1/auth/login", { data: { ...login, client: "web" } });
  expect(res.ok(), `login: ${res.status()}`).toBeTruthy();
  const csrf = (await context.cookies()).find((c) => c.name === "bragnan_csrf")?.value ?? "";
  return { page: await context.newPage(), csrf };
}

// The static demo (ADR-0047): the answers of this instance for an account with history and for a
// new one, and the runs of the requests it can replay. Written only when DEMO_DATA names a file.
test("the static demo's recording", async ({ browser }) => {
  const out = process.env.DEMO_DATA;
  test.skip(!out, "DEMO_DATA is not set");
  // Every screen and tab of two accounts, then three runs: longer than one screenshot.
  test.setTimeout(15 * 60_000);
  const recordedAt = new Date().toISOString();

  const lived = await signedIn(browser, { email, password });
  const stopLived = listen(lived.page);
  await visitEverything(lived.page);
  const livedAsIs = await stopLived();

  // A person invited a moment ago: the first visit, with the setup assistant.
  const invitation = (await api("POST", "/invitations", { email: "sam@example.test" })) as { link: string };
  const token = /token=([^&]+)/.exec(new URL(invitation.link).hash)?.[1];
  expect(token, "invitation token").toBeTruthy();
  const freshPassword = `meadow-${Math.random().toString(36).slice(2)}-passphrase`;
  // Accepted from a browser of its own: accepting signs that browser in.
  const accepted = await (
    await browser.newContext()
  ).request.post("/api/v1/invitations/accept", {
    data: {
      token,
      display_name: "Sam Rivera",
      password: freshPassword,
      locale: "en",
      timezone: "UTC",
    },
  });
  expect(accepted.ok(), `accept: ${accepted.status()}`).toBeTruthy();
  const fresh = await signedIn(browser, { email: "sam@example.test", password: freshPassword });
  const stopFresh = listen(fresh.page);
  await visitEverything(fresh.page);
  const freshAccount = await stopFresh();

  // Recorded last, so that the demo's Activity shows the requests sent above, once each.
  const asked = Object.entries(demo.requests).map(([name, text]) => ({
    text,
    does: doneFor(text),
    reply: replyTo(demo, name),
  }));
  const runs = await recordRuns(lived.page.request, lived.csrf, asked);
  // The one about the tasks asks to remove those that are done.
  const { run } = JSON.parse(runs[2]!.created) as { run: { id: string } };
  const livedAccount = withInbox(
    withFiles(withLearned(livedAsIs, recordedAt), recordedAt),
    recordedAt,
    run.id,
  );
  const data = { version: 1, recordedAt, accounts: { fresh: freshAccount, lived: livedAccount }, runs };
  writeFileSync(out!, ids.shown(JSON.stringify(data)));
  recorded = { runs, account: livedAsIs };
});

/**
 * The address of a recorded request, whose answer is the one of the demo: the offline model answers
 * nothing worth a picture. These pictures come last, so that Activity and the demo have each request once.
 */
async function answered(name: keyof typeof demo.requests, view = "") {
  test.skip(!recorded, "DEMO_DATA is not set");
  const { created, events } = recorded!.runs.find((r) => r.request === demo.requests[name])!;
  const { id } = (JSON.parse(created) as { run: { id: string } }).run;
  await page.route(`**/api/v1/runs/${id}/events/stream*`, (route) =>
    route.fulfill({ contentType: "text/event-stream", body: events }),
  );
  return `/requests/${id}${view}`;
}

test("presence", async () => {
  const address = await answered("budget");
  await shoot("presence", async () => {
    await page.goto(address);
    await expect(page.getByTestId("answer-card").getByRole("slider").first()).toBeVisible();
  });
});

test("a whole answer", async () => {
  const address = await answered("budget", "/answer");
  await shoot("answer", async () => {
    await page.goto(address);
    await expect(page.getByTestId("answer-full").getByRole("table").first()).toBeVisible();
  });
});

test("the steps of a request", async () => {
  const address = await answered("trip", "/details");
  await shoot("steps", async () => {
    await page.goto(address);
    await expect(page.getByRole("dialog").getByText(demo.plan.recall!.title).first()).toBeVisible();
    // The plan at the top, then the map of what was done.
    const plan = page.getByRole("dialog").getByRole("region", { name: "Plan" });
    await plan.evaluate((e) => {
      // Below the title of the window, which stays in place.
      e.style.scrollMarginTop = "72px";
      e.scrollIntoView({ block: "start" });
    });
  });
});

/** Moves a scene on: it never starts by itself. */
async function moveTo(part: number, scene: Locator) {
  const moment = scene.getByRole("slider", { name: "Moment of the scene" });
  await expect(moment).toBeVisible();
  const track = moment.locator("xpath=ancestor::*[contains(@class,'Slider-root')]");
  const width = (await track.boundingBox())!.width;
  // Through the slider itself, which comes into view first: a click at its place on the screen falls beside the window when
  // the scene is further down.
  await track.click({ position: { x: width * part, y: 4 } });
  await expect(moment).not.toHaveAttribute("aria-valuenow", "0");
  // The whole scene above it, and not only the feet of who walks in it.
  await moment.evaluate((e) => e.scrollIntoView({ block: "end" }));
}

test("an answer in 3D", async () => {
  const address = await answered("orbits", "/answer");
  await shoot("scene", async () => {
    await page.goto(address);
    // The Earth beside the Sun, neither before nor behind it.
    await moveTo(0.13, page.getByTestId("answer-full"));
  });
});

test("quantities that fill a document", async () => {
  const address = await answered("plants", "/answer");
  await shoot("document", async () => {
    await page.goto(address);
    const answer = page.getByTestId("answer-full");
    await expect(answer.getByRole("table")).toBeVisible();
    // One more than it proposed: the order follows.
    await answer
      .getByRole("button", { name: /lavender/i })
      .last()
      .click();
  });
});

/** What the sphere projects while it works: the newest action in front. */
test("the hologram of a request under way", async () => {
  const address = await answered("trip");
  const id = address.split("/").pop()!;
  const event = (name: string, payload: object) => `event: ${name}\ndata: ${JSON.stringify({ payload })}\n\n`;
  const { events } = recorded!.runs.find((r) => r.request === demo.requests.trip)!;
  // Its beginning as it was recorded, then what it has under way.
  const begun = events.slice(0, events.indexOf("event: step.created"));
  await page.unroute(`**/api/v1/runs/${id}/events/stream*`);
  await page.route(`**/api/v1/runs/${id}/events/stream*`, (route) =>
    route.fulfill({
      contentType: "text/event-stream",
      body: [
        // No second try: it would tell the same again.
        "retry: 600000\n\n",
        begun,
        event("run.status", { status: "running" }),
        ...["web_search", "calendar_list_events"].map((tool, i) =>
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
  // Its real light, which moves: where motion is reduced a plain picture takes its place. The only picture
  // here that is not the same twice.
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await shoot("hologram", async () => {
    await page.goto(address);
    await expect(page.getByTestId("hologram")).toHaveAttribute("data-scene", "calendar");
    await expect(page.locator(".hologram-beam")).toHaveCount(0);
    // It opens, and the sky and the sphere take their places: slowly where a processor draws them.
    await page.waitForTimeout(8_000);
  });
  await page.emulateMedia({ reducedMotion: "reduce" });
});

test("the memory map", async () => {
  await shoot("graph", async () => {
    await page.goto("/memory/graph");
    await expect(page.getByRole("dialog")).toBeVisible();
  });
});

/** `phone-<name>`: the same account in the browser of a phone, as sharp as its screen. */
async function onPhone(browser: Browser, look: () => Promise<void>) {
  const computer = page;
  const context = await browser.newContext({
    storageState: await page.context().storageState(),
    viewport: { width: 390, height: 844 },
    deviceScaleFactor: 2,
    isMobile: true,
    hasTouch: true,
  });
  page = await context.newPage();
  await page.goto("/");
  try {
    await look();
  } finally {
    page = computer;
    await context.close();
  }
}

test("on a phone", async ({ browser }) => {
  test.setTimeout(5 * 60_000);
  await onPhone(browser, async () => {
    await shoot("phone-home", async () => {
      await page.goto("/");
      await page.getByRole("button", { name: "Open menu" }).click();
      await expect(page.getByRole("menuitem").first()).toBeVisible();
    });
    const budget = await answered("budget", "/answer");
    await shoot("phone-answer", async () => {
      await page.goto(budget);
      await expect(page.getByTestId("answer-full").getByRole("slider").first()).toBeVisible();
    });
    const plants = await answered("plants", "/answer");
    await shoot("phone-document", async () => {
      await page.goto(plants);
      const order = page.getByTestId("answer-full").getByRole("table");
      await expect(order).toBeVisible();
      await order.evaluate((e) => e.scrollIntoView({ block: "center" }));
    });
    await shoot("phone-tasks", async () => {
      await page.goto("/tasks");
      await expect(page.getByRole("dialog").getByText("Renew the passport")).toBeVisible();
    });
  });
});

test("skills it learned", async () => {
  test.skip(!recorded, "DEMO_DATA is not set");
  const path = "GET /api/v1/skills";
  const { body } = withLearned(recorded!.account, new Date(BROWSER_NOW).toISOString()).responses[path]!;
  await page.route("**/api/v1/skills", (route) =>
    route.fulfill({ contentType: "application/json", body: ids.shown(body) }),
  );
  await shoot("skills", async () => {
    await page.goto("/skills/learned");
    await expect(page.getByRole("dialog").getByText(LEARNED.project.name).first()).toBeVisible();
  });
});

test("what it may do alone, and the apps one writes to it from", async () => {
  // No chat app is set up here: these are, for the picture.
  const linked = [
    { channel: "telegram", display_name: "@alex_demo", days: 40 },
    { channel: "whatsapp", display_name: "Alex", days: 12 },
    { channel: "signal", display_name: "Alex", days: 3 },
  ];
  await page.route("**/api/v1/chats/channels", async (route) => {
    const response = await route.fetch();
    const apps = (await response.json()) as { id: string; configured: boolean; address: string | null }[];
    const on = apps.map((a) => (linked.some((l) => l.channel === a.id) ? { ...a, configured: true } : a));
    await route.fulfill({ response, json: on });
  });
  await page.route("**/api/v1/chats", (route) =>
    route.fulfill({
      json: {
        links: linked.map(({ days, ...link }, i) => ({
          ...link,
          id: `0197a000-0000-7000-8000-0000000000c${i}`,
          approvals: true,
          created_at: new Date(BROWSER_NOW - days * 86_400_000).toISOString(),
        })),
        groups: [],
        places: [],
      },
    }),
  );
  for (const [name, address] of [
    ["autonomy", "/admin/autonomy"],
    ["chats", "/account/chats"],
  ] as const)
    await shoot(name, async () => {
      await page.goto(address);
      await expect(page.getByRole("dialog").getByRole("tabpanel")).toBeVisible();
    });
});

/** A file worth colours: what the trip costs, as in the answer. */
const PROGRAM = `# What the trip to Lisbon costs, by number of people.
from math import ceil

TRAIN = 68
MEALS = 32
VISITS = 9


def cost(people: int, nights: int, room: int = 72) -> int:
    """Two people share a room."""
    rooms = ceil(people / 2) * nights * room
    days = people * nights * (MEALS + VISITS)
    return people * TRAIN + rooms + days


for people in range(1, 7):
    total = cost(people, nights=4)
    print(f"{people} people: {total} EUR, {total / people:.0f} each")
`;

test("a file being edited", async () => {
  const id = await upload("lisbon-costs.py", Buffer.from(PROGRAM));
  await shoot("editor", async () => {
    await page.goto(`/files/${id}/edit`);
    await expect(page.getByRole("dialog").getByRole("textbox", { name: /lisbon-costs\.py/ })).toBeVisible();
  });
});

test("the files", async ({ browser }) => {
  const { ids } = await fillFiles(browser);
  await shoot("files", async () => {
    await page.goto("/files");
    await expect(page.getByRole("dialog").getByText("Garden shed.glb")).toBeVisible();
  });
  await shoot("object", async () => {
    await page.goto(`/files/${ids.get("Garden shed.glb")}`);
    await expect(page.getByRole("dialog").locator("canvas")).toBeVisible();
  });
});

/** A search for a job, in a table: invented companies, their state, and the days before an answer is late. */
const APPLICATIONS: [string, string, string, number | null, number, string[], boolean][] = [
  ["Northwind Studio", "Product designer", "Interview", 46_000, -12, ["Remote", "Design"], true],
  ["Harbour Labs", "Design lead", "Sent", 52_000, -4, ["Hybrid", "Design"], false],
  ["Kestrel Maps", "UX researcher", "Offer", 48_500, -21, ["Remote", "Research"], true],
  ["Lumen Garden", "Product designer", "Sent", null, -2, ["On site"], false],
  ["Paper Trail Press", "Art director", "Refused", 41_000, -30, ["On site", "Design"], true],
  ["Tidewater Energy", "Service designer", "Interview", 50_000, -9, ["Hybrid", "Research"], true],
  ["Orchard Bank", "UX researcher", "To send", 49_000, 2, ["Hybrid", "Research"], false],
  ["Blue Lantern", "Product designer", "To send", null, 4, ["Remote"], false],
];

test("a table of one's own", async () => {
  const choices = (names: [string, string][]) => ({
    choices: names.map(([name, color]) => ({ id: "", name, color })),
  });
  const { id } = (await api("POST", "/tables", {
    name: "Job applications",
    description: "Where each one stands.",
    icon: "briefcase",
    fields: [
      { name: "Company", kind: "text", required: true, unique: true },
      { name: "Job", kind: "text" },
      {
        name: "State",
        kind: "choice",
        options: choices([
          ["To send", "grey"],
          ["Sent", "blue"],
          ["Interview", "violet"],
          ["Offer", "green"],
          ["Refused", "red"],
        ]),
      },
      { name: "Salary", kind: "money", options: { currency: "EUR" } },
      { name: "Date", kind: "date" },
      {
        name: "Where",
        kind: "tags",
        options: choices([
          ["Remote", "green"],
          ["Hybrid", "amber"],
          ["On site", "blue"],
          ["Design", "violet"],
          ["Research", "grey"],
        ]),
      },
      { name: "Answered", kind: "checkbox" },
    ],
  })) as { id: string };
  await api("POST", `/tables/${id}/rows`, {
    rows: APPLICATIONS.map(([Company, Job, State, Salary, days, Where, Answered]) => ({
      cells: {
        Company,
        Job,
        State,
        Salary,
        Date: new Date(BROWSER_NOW + days * 86_400_000).toISOString().slice(0, 10),
        Where,
        Answered,
      },
    })),
  });
  await shoot("tables", async () => {
    await page.goto(`/tables/${id}`);
    await expect(page.getByRole("dialog").getByText("Kestrel Maps")).toBeVisible();
  });
});

/** What a page of the pictures holds: the kind of each widget, its place, and what it needs. */
type Widget = [kind: string, at: [number, number, number, number], more?: Record<string, unknown>];

async function makePage(look: { name: string; icon: string; colour: string }, widgets: Widget[]) {
  const { id } = (await api("POST", "/pages", look)) as { id: string };
  const places: { id: string; x: number; y: number; w: number; h: number }[] = [];
  for (const [kind, [x, y, w, h], more] of widgets) {
    const known = new Set(places.map((p) => p.id));
    const { tiles } = (await api("POST", `/pages/${id}/tiles`, { kind, ...more })) as {
      tiles: { id: string }[];
    };
    places.push({ id: tiles.find((t) => !known.has(t.id))!.id, x, y, w, h });
  }
  await api("PUT", `/pages/${id}/places`, { places });
  return id;
}

const DAY_MS = 86_400_000;
const dayAfter = (now: number, offset: number) => new Date(now + offset * DAY_MS).toISOString().slice(0, 10);

/**
 * The weather, the currencies and the appointments of the pictures, around the day the page shows: a capture asks nothing outside, and
 * always shows the same sky and the same day.
 */
async function sameDays(on: Page, now: number) {
  const days = [
    [1, 11, 18, 5],
    [0, 12, 19, 0],
    [3, 12, 17, 20],
    [61, 11, 15, 80],
    [2, 10, 16, 15],
    [0, 11, 18, 0],
  ].map(([code, low, high, rain], i) => ({ day: dayAfter(now, i), code, low, high, rain }));
  // What a euro is worth, rounded: no day of the market is meant.
  const rates = { day: dayAfter(now, 0), per_euro: { EUR: 1, USD: 1.15, GBP: 0.86, CHF: 0.93 } };
  await on.route(/\/api\/v1\/rates$/, (route) => route.fulfill({ json: rates }));
  const weather = { temperature: 17, feels_like: 16, wind: 14, code: 1, daylight: true, days };
  await on.route(/\/api\/v1\/weather\?/, (route) => route.fulfill({ json: weather }));

  const all = APPOINTMENTS.map(([title, offset, from, to, location], i) => ({
    event_id: `0198c0de-0260-7000-8000-${String(i).padStart(12, "0")}`,
    calendar_id: "0198c0de-0260-7000-8000-0000000000ff",
    title,
    location,
    all_day: false,
    start: `${dayAfter(now, offset)}T${from}:00Z`,
    end: `${dayAfter(now, offset)}T${to}:00Z`,
    recurring: false,
    status: "confirmed",
    writable: true,
  }));
  await on.route(/\/api\/v1\/calendar\/events\?/, (route) => {
    const asked = new URL(route.request().url()).searchParams;
    const [from, to] = [Date.parse(asked.get("from") ?? ""), Date.parse(asked.get("to") ?? "")];
    const occurrences = all.filter((e) => Date.parse(e.start) < to && Date.parse(e.end) > from);
    return route.fulfill({ json: { occurrences, cut: false } });
  });
}

/** Title, days from today, beginning, end and place. */
const APPOINTMENTS: [string, number, string, string, string | null][] = [
  ["Garden plan with Leo", 0, "09:30", "10:15", "At home"],
  ["Lunch with Sam", 0, "12:30", "13:30", "Riverside Café"],
  ["Portuguese with Grace", 0, "18:30", "19:30", null],
  ["The plumber, for the kitchen tap", 1, "08:30", "09:30", "At home"],
  ["Visit for the roof", 3, "14:00", "15:00", "At home"],
  ["Reading club", 6, "19:00", "21:00", "Old Town Library"],
  ["Train to Lisbon", 12, "08:10", "17:40", null],
];

/** The page the pictures open, on the computer and on the phone. */
let myDay = "";

test("pages of one's own", async () => {
  await sameDays(page, BROWSER_NOW);
  // As the server counts: what it sends is moved onto the day of the pictures.
  const leaves = dayAfter(Date.now(), 12);
  const tables = (await api("GET", "/tables?archived=false")) as { id: string; name: string }[];
  const table_id = tables.find((t) => t.name === "Job applications")!.id;

  const lisbon = { place: "Lisbon", lat: 38.72, lon: -9.13 };
  const words = "Greetings, numbers, ordering at a café, asking the way, buying a train ticket.";
  await makePage({ name: "Lisbon", icon: "plane", colour: "teal" }, [
    ["weather", [0, 0, 5, 5], { config: lisbon }],
    ["countdown", [5, 0, 3, 5], { config: { day: leaves } }],
    ["month", [8, 0, 4, 7]],
    ["note", [0, 5, 8, 4], { title: "Words for the trip", config: { text: words } }],
  ]);
  await makePage({ name: "Finding a job", icon: "briefcase", colour: "amber" }, [
    ["table", [0, 0, 8, 8], { config: { table_id } }],
    ["reminders", [8, 0, 4, 4]],
    ["files", [8, 4, 4, 4]],
  ]);
  const state = { table_id, group_by: "State" };
  const roof: [number, string, string?][] = [
    [-9, "Three quotes asked for"],
    [3, "Visit for the roof", "14:00"],
    [10, "A roofer chosen"],
    [24, "The work begins", "08:00"],
  ];
  myDay = await makePage({ name: "My day", icon: "coffee", colour: "violet" }, [
    ["clock", [0, 0, 3, 3]],
    ["weather", [3, 0, 4, 5], { config: lisbon }],
    ["chart", [7, 0, 5, 6], { title: "Applications", config: { ...state, chart: "donut" } }],
    ["countdown", [0, 3, 3, 4], { title: "Lisbon", colour: "teal", config: { day: leaves } }],
    ["agenda", [3, 5, 4, 6]],
    ["currencies", [0, 7, 3, 5], { colour: "green", config: { amount: 100, into: ["USD", "GBP", "CHF"] } }],
    [
      "chart",
      [7, 6, 5, 7],
      {
        title: "Week by week",
        colour: "blue",
        config: { table_id, group_by: "Date", period: "week", split_by: "State", chart: "stacked" },
      },
    ],
    [
      "timeline",
      [3, 11, 4, 6],
      {
        title: "The roof",
        colour: "amber",
        config: {
          steps: roof.map(([days, text, time]) => ({ text, day: dayAfter(Date.now(), days), time })),
        },
      },
    ],
    ["tasks", [7, 13, 5, 7]],
    ["month", [0, 12, 3, 6]],
    ["requests", [3, 17, 4, 5]],
  ]);

  await shoot("pages", async () => {
    await page.goto(`/pages/${myDay}`);
    await expect(page.getByText("Lunch with Sam")).toBeVisible();
  });
  await shoot("all-pages", async () => {
    await page.goto("/pages");
    await expect(page.getByTestId("page-card")).toHaveCount(3);
  });
  await page.goto("/");
});

test("a page on a phone", async ({ browser }) => {
  await onPhone(browser, async () => {
    // At the hour of the pictures, as on the computer: by the real one, the lunch is over every afternoon.
    await fixed(page);
    await sameDays(page, BROWSER_NOW);
    await shoot("phone-pages", async () => {
      await page.goto(`/pages/${myDay}`);
      await expect(page.getByText("Lunch with Sam")).toBeVisible();
    });
  });
});

// What a robot learned in fifteen minutes on four processors: the simulator is not installed here, so
// walker.json keeps what a real training gave.
test("a robot that learned to walk", async () => {
  const { report, scene } = JSON.parse(readFileSync("screenshots/walker.json", "utf8")) as {
    report: { curve: number[][] };
    scene: unknown;
  };
  const { curve, ...measured } = report;
  const [id, played] = ["0197a000-0000-7000-8000-00000000000a", "0197a000-0000-7000-8000-00000000000b"];
  const robot = {
    id,
    name: "Two legs",
    task: "walk",
    minutes: 15,
    varied: false,
    status: "ready",
    part: 4,
    parts: 4,
    curve,
    report: measured,
    scene_file_id: played,
    policy_file_id: null,
    error: null,
    created_at: new Date(BROWSER_NOW - 20 * 60_000).toISOString(),
    finished_at: new Date(BROWSER_NOW - 4 * 60_000).toISOString(),
  };
  await page.route(/\/api\/v1\/robots(\/[^/]+)?$/, (route) =>
    route.fulfill({
      json: route.request().url().endsWith("/robots") ? { missing: null, robots: [robot] } : robot,
    }),
  );
  await page.route(`**/api/v1/files/${played}/content*`, (route) => route.fulfill({ json: scene }));
  // Off on a new instance, and its screen with it.
  await api("PUT", "/admin/features/training", { on: true });
  await shoot("training", async () => {
    await page.goto(`/account/training/robots/${id}`);
    await moveTo(0.4, page.getByRole("dialog"));
  });
});

// What the window that chooses one shows (ADR-0156): `layout-<id>` on a wide screen, `layout-phone-<id>` on a phone.
// They go into the image of the web app (scripts/screenshots/layouts.sh). The answer is being written: what each one does with
// the steps, the work and the answer is what tells them apart.
test("the arrangements of the home screen", async () => {
  test.setTimeout(10 * 60_000);
  await tellTrip(page, () => "writing");
  const wide = page.viewportSize()!;
  const open = async () => {
    await page.goto(TRIP);
    await expect(page.getByTestId("agent-reply").last()).toBeVisible();
  };
  for (const { id } of layouts.layouts) {
    await api("PATCH", "/me", { preferences: { layout: id } });
    await shoot(`layout-${id}`, open);
  }
  await page.setViewportSize({ width: 390, height: 844 });
  for (const { id } of layouts.phones) {
    await api("PATCH", "/me", { preferences: { layout_phone: id } });
    await shoot(`layout-phone-${id}`, open);
  }
  await api("PATCH", "/me", { preferences: { layout: "instance", layout_phone: "same" } });
  await page.setViewportSize(wide);
});
