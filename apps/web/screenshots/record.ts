import {
  expect,
  type APIRequestContext,
  type Locator,
  type Page,
  type Request,
  type Response,
} from "@playwright/test";
import type { Schemas } from "@bragnan/sdk";
import { key } from "../../../packages/demo/src/api";
import { blocks } from "../../../packages/demo/src/play";
import type { DemoAccount, Recorded, RecordedRun } from "../../../packages/demo/src/types";
import { LEARNED } from "./history";

// The static demo's recording (ADR-0047): what the API answered while a person looked through
// every screen, and the runs of a few requests. Fictional data on a throwaway instance; even so,
// answers about sign-in are left out and every answer is checked for anything that looks like a
// token before it is kept.

/** Prefixes of the instance's tokens and keys (crates/core, crates/identity). */
const SECRET = /\bbg[a-z]_[A-Za-z0-9_-]{8,}|-----BEGIN [A-Z ]*PRIVATE KEY-----/;
/**
 * Answers the demo does not need, or that are about the browser's own session. Of sign-in, only
 * the list of devices (Devices: names and dates) and whether single sign-on is on are kept.
 */
const SKIPPED = [/^\/api\/v1\/auth\/(?!sessions$|oidc$)/, /\/stream$/, /\/frames$/, /\/content$/];
/**
 * Reads the server makes for the first page (lib/server.ts `loadHome`): a static page cannot, so
 * the browser reads them once while recording. The app does not ask again for what came with the page:
 * without these, the demo had no list of model providers, and no count of the inbox.
 */
export const PRELOADED = [
  "/api/v1/setup/status",
  "/api/v1/me",
  "/api/v1/providers",
  "/api/v1/providers/catalog",
  "/api/v1/notifications/count",
];

function ours(page: Page, r: Response): URL | null {
  const url = new URL(r.url());
  if (url.origin !== new URL(page.url()).origin) return null;
  if (!url.pathname.startsWith("/api/") && url.pathname !== "/healthz" && url.pathname !== "/readyz")
    return null;
  if (r.request().method() !== "GET" || SKIPPED.some((s) => s.test(url.pathname))) return null;
  return url;
}

/** Collects the answers to the page's API reads until `stop` is called. */
export function listen(page: Page) {
  const responses: Record<string, Recorded> = {};
  const pending: Promise<void>[] = [];
  const on = (r: Response) => {
    const url = ours(page, r);
    if (!url) return;
    const type = (r.headers()["content-type"] ?? "").split(";")[0]!.trim();
    if (type === "text/event-stream") return;
    pending.push(
      r
        .text()
        .then((body) => {
          if (SECRET.test(body)) throw new Error(`a token in the answer to ${url.pathname}`);
          // The first answer is kept: what a first visit sees, before the setup assistant changes it.
          responses[key("GET", url)] ??= { status: r.status(), type, body };
        })
        .catch((e: unknown) => {
          // A page that moved on drops its pending bodies; a token must stop the recording.
          if (e instanceof Error && e.message.startsWith("a token")) throw e;
        }),
    );
  };
  page.on("response", on);
  return async (): Promise<DemoAccount> => {
    page.off("response", on);
    await Promise.all(pending);
    return { responses };
  };
}

async function closeDialogs(page: Page) {
  for (let i = 0; i < 4 && (await page.getByRole("dialog").count()) > 0; i++)
    await page.keyboard.press("Escape");
}

/** The API reads of each page still waiting for their answer (live streams left out). */
const inFlight = new WeakMap<Page, Set<Request>>();

function pending(page: Page): Set<Request> {
  let reads = inFlight.get(page);
  if (!reads) {
    const open = new Set<Request>();
    const done = (r: Request) => open.delete(r);
    page.on("request", (r) => {
      if (r.resourceType() !== "eventsource" && new URL(r.url()).pathname.startsWith("/api/")) open.add(r);
    });
    page.on("requestfinished", done);
    page.on("requestfailed", done);
    inFlight.set(page, open);
    reads = open;
  }
  return reads;
}

/**
 * Lets the screen's reads finish: live streams stay open, so "network idle" never comes; the
 * reads a screen makes once its first ones answered (a list under another) are waited for too.
 */
async function settle(page: Page) {
  const reads = pending(page);
  await page.waitForTimeout(400);
  for (const until = Date.now() + 5_000; reads.size > 0 && Date.now() < until;) {
    await page.waitForTimeout(100);
  }
}

/** A new account's first visit opens the setup assistant, then the guide: both are closed. */
async function leaveFirstVisit(page: Page) {
  const wizard = page.getByRole("dialog", { name: "Set up your assistant" });
  // It opens once the page knows who visits: waited for when this is a first visit, or it would open over the
  // first click. Asked in the page, the only place where the static demo answers.
  const first = await page.evaluate(async () => {
    const r = await fetch("/api/v1/me", { credentials: "same-origin" });
    return (
      r.ok && ((await r.json()) as { user: { onboarding_done: boolean } }).user.onboarding_done === false
    );
  });
  if (first) await expect(wizard).toBeVisible();
  if (await wizard.isVisible().catch(() => false)) {
    for (let i = 0; i < 8; i++) {
      const finish = wizard.getByRole("button", { name: "Finish" });
      if (await finish.isVisible().catch(() => false)) {
        await finish.click({ timeout: CLICK });
        break;
      }
      await wizard.getByRole("button", { name: "Next" }).click({ timeout: CLICK });
    }
  }
  if (!guided.has(page)) {
    guided.add(page);
    // It opens by itself a moment later, sometimes between two clicks: left whenever it is in the way.
    const guide = page.getByRole("dialog", { name: /^This is Bragnan$/ });
    await page.addLocatorHandler(guide, () =>
      guide.getByRole("button", { name: "Leave the guide" }).click({ timeout: CLICK }),
    );
  }
  await closeDialogs(page);
}

/** The pages where the guide is already watched for. */
const guided = new WeakSet<Page>();

/** Clicks that wait longer than this are skipped: the recording goes on without that view. */
const CLICK = 5_000;

/** The menus that open screens: the round menu, and the account menu in the header. */
const MENUS = [/^(Open menu|Close menu)$/, /^Account menu for /];

/** Opens a menu; false when this account does not have it. */
async function openMenu(page: Page, menu: RegExp) {
  const button = page.getByRole("button", { name: menu }).first();
  if (!(await button.isVisible().catch(() => false))) return false;
  if ((await button.getAttribute("aria-expanded")) !== "true") await button.click({ timeout: CLICK });
  await expect(page.getByRole("menuitem").first()).toBeVisible();
  return true;
}

/**
 * The screens the menus open, read from the menus themselves: a screen added to a menu is visited
 * too. An item marked `data-tour="skip"` (signing out) is never clicked.
 */
async function menuScreens(page: Page): Promise<{ menu: RegExp; name: string }[]> {
  const screens: { menu: RegExp; name: string }[] = [];
  for (const menu of MENUS) {
    if (!(await openMenu(page, menu))) continue;
    const names = await page.getByRole("menuitem").evaluateAll((els) =>
      els
        .filter((el) => el.getAttribute("data-tour") !== "skip")
        .map((el) => (el.getAttribute("aria-label") ?? (el as HTMLElement).innerText ?? "").trim())
        .filter(Boolean),
    );
    for (const name of names) if (!screens.some((s) => s.name === name)) screens.push({ menu, name });
    await closeDialogs(page);
    await page.keyboard.press("Escape");
  }
  return screens;
}

/** Where a view is: the screen, then the tab open in it, then the view chosen in it, if any. */
export type ViewPath = string[];

/**
 * The views of the part of a screen shown now: one per choice of a control marked `data-views`
 * (a control that switches between views, as opposed to a setting the tour must not change).
 * The control is a segmented one (a label per view), or a group of buttons that each open a view
 * (`aria-pressed`), visited after the screen as it opens. A view may have views of its own, further down.
 */
async function eachView(page: Page, dialog: Locator, path: ViewPath, view: Visit, at = 0) {
  const control = dialog.locator("[data-views]").nth(at);
  if (!(await control.isVisible().catch(() => false))) return view(path, dialog);
  const choices = control.locator("label");
  if ((await choices.count()) === 0) {
    await view(path, dialog);
    const buttons = control.locator("button[aria-pressed]");
    for (let i = 0; i < (await buttons.count()); i++) {
      const button = buttons.nth(i);
      const name = (await button.getAttribute("aria-label")) ?? (await button.innerText()).trim();
      await button.click({ timeout: CLICK });
      await settle(page);
      await view([...path, name], dialog);
    }
    return;
  }
  for (let i = 0; i < (await choices.count()); i++) {
    const choice = choices.nth(i);
    const name = (await choice.innerText()).trim();
    await choice.click({ timeout: CLICK });
    await settle(page);
    await eachView(page, dialog, [...path, name], view, at + 1);
  }
  // Back to the first view, as the screen opens.
  await choices.first().click({ timeout: CLICK });
}

type Visit = (path: ViewPath, dialog: Locator) => Promise<void>;

/**
 * Opens every screen of the menus, every window of the home screen (`data-tour="window"`) and every tab in it, calling `view` on each view: a screen
 * without tabs once, a screen with tabs once per tab, and once per choice of a view switch. All
 * of it is read from the page, so a new screen, tab or view is visited without changing this
 * file. A view that does not open is reported and skipped. `start` is the home page (the static
 * demo lives under its own path).
 */
export async function tour(page: Page, view: Visit, start = "/") {
  await page.goto(start);
  await settle(page);
  await leaveFirstVisit(page);
  const items = (await menuScreens(page)).map(({ menu, name }) => ({
    screen: name,
    open: async () => {
      await openMenu(page, menu);
      await page.getByRole("menuitem", { name, exact: true }).first().click({ timeout: CLICK });
    },
  }));
  // The windows a button of the home screen opens, which no menu has.
  const openers = page.locator('[data-tour="window"]');
  const windows = (
    await openers.evaluateAll((all) => all.map((b) => b.getAttribute("aria-label") ?? ""))
  ).map((name) => ({
    screen: name,
    open: () => openers.and(page.getByRole("button", { name, exact: true })).click({ timeout: CLICK }),
  }));
  for (const { screen, open } of [...items, ...windows]) {
    try {
      await open();
      const dialog = page.getByRole("dialog").last();
      await expect(dialog).toBeVisible();
      await settle(page);
      const tabs = dialog.getByRole("tab");
      const eachTab = async (from: number) => {
        const count = await tabs.count();
        for (let i = from; i < count; i++) {
          const tab = tabs.nth(i);
          const name = ((await tab.getAttribute("aria-label")) ?? (await tab.innerText())).trim();
          await tab.click({ timeout: CLICK });
          await settle(page);
          // An entry of the menu with pages of its own: each of them, then the menu again.
          const back = dialog.locator(".panel-sections .menu-back");
          if (await back.isVisible()) {
            const pages = await dialog.locator('.panel-sections [role="tab"]').count();
            for (let j = 0; j < pages; j++) {
              const one = dialog.locator('.panel-sections [role="tab"]').nth(j);
              const called = (await one.innerText()).trim();
              await one.click({ timeout: CLICK });
              await settle(page);
              await eachView(page, dialog, [screen, called], view);
            }
            await back.click({ timeout: CLICK });
            await settle(page);
          } else await eachView(page, dialog, [screen, name], view);
        }
      };
      const menu = dialog.locator(".panel-sections .menu-back");
      if (await menu.isVisible()) await menu.click({ timeout: CLICK });
      if ((await tabs.count()) === 0) await eachView(page, dialog, [screen], view);
      await eachTab(0);
    } catch (e) {
      console.warn(`${screen}: ${e instanceof Error ? e.message.split("\n")[0] : String(e)}`);
    }
    await closeDialogs(page);
  }
}

/**
 * What the home screen opens outside the menu: the inbox and the composer's history. Opened and
 * closed again, so the demo has what they read; a first visit's assistant is closed before.
 */
export async function visitCorners(page: Page) {
  await leaveFirstVisit(page);
  for (const opener of ['[data-guide="inbox"]', '[data-testid="recent-requests"]']) {
    await page.locator(opener).click({ timeout: CLICK });
    await settle(page);
    await page.keyboard.press("Escape");
  }
}

/** Opens every screen of the menu and every tab in it, so their reads are recorded. */
export async function visitEverything(page: Page) {
  pending(page);
  await page.goto("/");
  // Each answer is read to its end here, so that the page moving on cannot drop its body.
  const answered = PRELOADED.map((path) => page.waitForResponse((r) => new URL(r.url()).pathname === path));
  await page.evaluate(async (paths) => {
    await Promise.all(paths.map((p) => fetch(p, { credentials: "same-origin" }).then((r) => r.text())));
  }, PRELOADED);
  await Promise.all((await Promise.all(answered)).map((r) => r.text()));
  await visitCorners(page);
  await tour(page, async ([screen], dialog) => {
    if (screen !== "Activity") return;
    // The first runs of Activity: their details are read too.
    const runs = dialog.getByRole("list", { name: "Runs" }).getByRole("button");
    for (let i = 0; i < Math.min(await runs.count(), 6); i++) {
      await runs.nth(i).click({ timeout: CLICK });
      await settle(page);
    }
  });
}

type Skill = Schemas["Skill"];
type Version = Schemas["SkillVersion"];

/**
 * The recorded account with the skills it learned (history.ts), as the API gives them: one corrected two
 * days ago and used since, one that waits for the person.
 */
export function withLearned(account: DemoAccount, recordedAt: string): DemoAccount {
  const path = "GET /api/v1/skills";
  const recorded = account.responses[path];
  if (!recorded) throw new Error("the skills were not recorded");
  const ago = (days: number) => new Date(Date.parse(recordedAt) - days * 86_400_000).toISOString();
  const skill = (id: string, { name, description, instructions }: typeof LEARNED.week): Skill => ({
    id: `0198c0de-0095-7000-8000-00000000000${id}`,
    name,
    description,
    instructions,
    tools: ["recall", "list_tasks"],
    unknown_tools: [],
    source: "agent",
    shipped: null,
    origin: {},
    status: "review",
    version: 1,
    files: [],
    updated_at: ago(0),
    changed_at: ago(0),
    learned: true,
    changed_by: "agent",
    change_reason: null,
    restored_from: null,
    uses: { count: 0, worked: 0, failed: 0, last_at: null },
    proposal: null,
  });
  const project: Skill = {
    ...skill("1", LEARNED.project),
    status: "active",
    version: 2,
    change_reason: LEARNED.project.reason,
    changed_at: ago(2),
    updated_at: ago(2),
    uses: { count: 4, worked: 4, failed: 0, last_at: ago(1) },
  };
  const first: Version = {
    version: 1,
    name: project.name,
    description: project.description,
    instructions: LEARNED.project.before,
    tools: project.tools,
    changed_by: "agent",
    reason: null,
    restored_from: null,
    changed_at: ago(9),
  };
  const json = (value: unknown): Recorded => ({ ...recorded, body: JSON.stringify(value) });
  const all = JSON.parse(recorded.body) as Skill[];
  return {
    responses: {
      ...account.responses,
      [path]: json([project, skill("2", LEARNED.week), ...all]),
      [`${path}/${project.id}/versions`]: json([first]),
    },
  };
}

/**
 * What the offline model is told to do is not part of a request, nor of the title its first words give when the model
 * was too slow to name it: there it has no brackets left.
 */
export const withoutOrder = (text: string) => text.replace(/\s*(?:\[\[|(?<=\s))tool:[\s\S]*$/, "");

/** The same, taken out of every text. */
function withoutOrders(value: unknown): unknown {
  if (typeof value === "string") return withoutOrder(value);
  if (Array.isArray(value)) return value.map(withoutOrders);
  if (value && typeof value === "object")
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, withoutOrders(v)]));
  return value;
}

/**
 * Runs each request and records the run's creation and its whole event stream. `does` is what the
 * offline model is told to do (its `[[tool:…]]` orders); `reply` is what it says when it has no
 * order, kept in place of its report of the tools' raw results.
 */
export async function recordRuns(
  request: APIRequestContext,
  csrf: string,
  requests: { text: string; does: string; reply: string }[],
) {
  const runs: RecordedRun[] = [];
  for (const { text, does, reply } of requests) {
    const created = await request.post("/api/v1/runs", {
      data: { text: `${text} ${does}`.trim() },
      headers: { "x-csrf-token": csrf },
    });
    expect(created.ok(), `POST /runs: ${created.status()}`).toBeTruthy();
    const body = JSON.stringify(withoutOrders(await created.json()));
    const id = (JSON.parse(body) as { run: { id: string } }).run.id;
    // The stream ends after the run's last status: the whole run, as the page would follow it.
    const events = await request.get(`/api/v1/runs/${id}/events/stream`, { timeout: 60_000 });
    const stream = blocks(await events.text())
      // The demo types the whole message (packages/demo/src/play.ts).
      .filter((b) => b.type !== "message.delta")
      .map((b) => {
        const event = withoutOrders(JSON.parse(b.data)) as { payload?: Record<string, unknown> };
        if (b.type === "message.created" && event.payload?.role !== "user" && event.payload?.content)
          event.payload.content = reply;
        return `${b.id ? `id: ${b.id}\n` : ""}event: ${b.type}\ndata: ${JSON.stringify(event)}\n\n`;
      })
      .join("");
    if (SECRET.test(body) || SECRET.test(stream)) throw new Error("a token in a recorded run");
    expect(stream, text).toContain('"succeeded"');
    runs.push({ request: text, created: body, events: stream });
  }
  return runs;
}
