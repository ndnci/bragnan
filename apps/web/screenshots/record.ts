import { expect, type APIRequestContext, type Page, type Response } from "@playwright/test";
import { key } from "../../../packages/demo/src/api";
import type { DemoAccount, Recorded, RecordedRun } from "../../../packages/demo/src/types";

// The static demo's recording (ADR-0047): what the API answered while a person looked through
// every screen, and the runs of a few requests. Fictional data on a throwaway instance; even so,
// answers about sign-in are left out and every answer is checked for anything that looks like a
// token before it is kept.

/** Prefixes of the instance's tokens and keys (crates/core, crates/identity). */
const SECRET = /\bbg[a-z]_[A-Za-z0-9_-]{8,}|-----BEGIN [A-Z ]*PRIVATE KEY-----/;
/** Answers the demo does not need, or that are about the browser's own session. */
const SKIPPED = [/^\/api\/v1\/auth\//, /\/stream$/, /\/frames$/, /\/content$/];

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

/** The menu's screens (menu.items in the English catalog). */
const SCREENS = [
  "Activity",
  "Files",
  "Memory",
  "Vault",
  "Tasks",
  "Automations",
  "Statistics",
  "Apps",
  "Health",
  "Settings",
  "Your account",
  "Administration",
];

async function closeDialogs(page: Page) {
  for (let i = 0; i < 4 && (await page.getByRole("dialog").count()) > 0; i++)
    await page.keyboard.press("Escape");
}

/** Lets the screen's reads finish (live streams stay open, so "network idle" never comes). */
async function settle(page: Page) {
  await page.waitForTimeout(400);
}

/** A new account's first visit opens the setup assistant, then the guide: both are closed. */
async function leaveFirstVisit(page: Page) {
  const wizard = page.getByRole("dialog", { name: "Set up your assistant" });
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
  const guide = page.getByRole("dialog", { name: /^Meet / });
  if (await guide.isVisible({ timeout: 2_000 }).catch(() => false)) {
    await guide.getByRole("button", { name: "Dismiss" }).click({ timeout: CLICK });
  }
  await closeDialogs(page);
}

/** Clicks that wait longer than this are skipped: the recording goes on without that view. */
const CLICK = 5_000;

/** Opens every screen of the menu and every tab in it, so their reads are recorded. */
export async function visitEverything(page: Page) {
  await page.goto("/");
  await settle(page);
  await leaveFirstVisit(page);
  const orb = page.getByRole("button", { name: /Open menu|Close menu/ });
  await expect(orb).toBeVisible();
  for (const name of SCREENS) {
    try {
      if ((await orb.getAttribute("aria-expanded")) !== "true") await orb.click({ timeout: CLICK });
      const item = page.getByRole("menuitem", { name: new RegExp(`^${name}`) }).first();
      // Administration is shown to administrators only.
      if (!(await item.isVisible())) {
        await closeDialogs(page);
        continue;
      }
      await item.click({ timeout: CLICK });
      const dialog = page.getByRole("dialog").last();
      await expect(dialog).toBeVisible();
      await settle(page);
      // Every tab, and the first runs of Activity (their details).
      const tabs = dialog.getByRole("tab");
      for (let i = 0; i < (await tabs.count()); i++) {
        await tabs.nth(i).click({ timeout: CLICK });
        await settle(page);
      }
      const runs = dialog.getByRole("list", { name: "Runs" }).getByRole("button");
      for (let i = 0; i < Math.min(await runs.count(), 6); i++) {
        await runs.nth(i).click({ timeout: CLICK });
        await settle(page);
      }
    } catch (e) {
      // One screen that does not open leaves it out of the demo, not the whole recording.
      console.warn(`recording ${name}: ${e instanceof Error ? e.message.split("\n")[0] : String(e)}`);
    }
    await closeDialogs(page);
  }
}

/** Runs `requests` and records, for each, the run's creation and its whole event stream. */
export async function recordRuns(request: APIRequestContext, csrf: string, requests: string[]) {
  const runs: RecordedRun[] = [];
  for (const text of requests) {
    const created = await request.post("/api/v1/runs", { data: { text }, headers: { "x-csrf-token": csrf } });
    expect(created.ok(), `POST /runs: ${created.status()}`).toBeTruthy();
    const body = await created.text();
    const id = (JSON.parse(body) as { run: { id: string } }).run.id;
    // The stream ends after the run's last status: the whole run, as the page would follow it.
    const events = await request.get(`/api/v1/runs/${id}/events/stream`, { timeout: 60_000 });
    const stream = await events.text();
    if (SECRET.test(body) || SECRET.test(stream)) throw new Error("a token in a recorded run");
    runs.push({ request: text, created: body, events: stream });
  }
  return runs;
}
