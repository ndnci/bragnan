import type { Page } from "@playwright/test";

// The same commit must give the same pictures, whatever the day and however long each step took.
// The browser's clock is fixed, and the dates the server sends are moved onto that moment: dates
// keep their distance in days from today, instants keep their order with a fixed gap between
// them. Only what is shown changes; the data and the product stay as they are.

/** The moment the pictures show. */
const NOW = Date.parse("2026-04-20T10:00:00Z");
/** The browser's clock: a little after the latest data. */
export const BROWSER_NOW = NOW + 30_000;
/** The gap between two consecutive instants of the data. */
const GAP = 5_000;
const DAY = 86_400_000;
const INSTANT = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:?\d{2})$/;
const DATE = /^\d{4}-\d{2}-\d{2}$/;

function strings(value: unknown, visit: (s: string) => void) {
  if (typeof value === "string") visit(value);
  else if (Array.isArray(value)) value.forEach((v) => strings(v, visit));
  else if (value && typeof value === "object") Object.values(value).forEach((v) => strings(v, visit));
}

function rewrite(value: unknown, map: (s: string) => string): unknown {
  if (typeof value === "string") return map(value);
  if (Array.isArray(value)) return value.map((v) => rewrite(v, map));
  if (value && typeof value === "object")
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, rewrite(v, map)]));
  return value;
}

/**
 * Moves the dates of the given responses, the data the pictures show, onto the fixed moment.
 * An instant becomes NOW minus GAP for each later instant of that data (later ones, such as a
 * session refreshed while shooting, become NOW); a calendar date moves by whole days.
 */
export function fixedDates(data: unknown[]) {
  const seen = new Set<number>();
  for (const d of data) strings(d, (s) => INSTANT.test(s) && seen.add(Date.parse(s)));
  const instants = [...seen].sort((a, b) => a - b);
  const last = instants.at(-1) ?? Date.now();
  const today = Math.floor(Date.now() / DAY) * DAY;
  const days = Math.round((Math.floor(NOW / DAY) * DAY - today) / DAY);
  return (s: string) => {
    if (DATE.test(s)) return new Date(Date.parse(`${s}T00:00:00Z`) + days * DAY).toISOString().slice(0, 10);
    if (!INSTANT.test(s)) return s;
    const t = Date.parse(s);
    // Far ahead, such as an expiry: keep the distance, so nothing expires early.
    if (t > last) return new Date(t - last < DAY ? NOW : NOW + (t - last)).toISOString();
    return new Date(NOW - instants.filter((i) => i > t).length * GAP).toISOString();
  };
}

/** From now on, the page runs at BROWSER_NOW and receives the API's dates moved by `map`. */
export async function showFixedTime(page: Page, map: (s: string) => string) {
  await page.clock.setFixedTime(BROWSER_NOW);
  await page.route("**/api/v1/**", async (route) => {
    const request = route.request();
    if (request.method() !== "GET" || request.resourceType() === "eventsource") return route.fallback();
    let response;
    try {
      response = await route.fetch();
    } catch {
      // The page reloaded meanwhile: nobody waits for this answer any more.
      return route.abort().catch(() => {});
    }
    const headers = response.headers();
    const body = await response.text();
    if (!(headers["content-type"] ?? "").includes("application/json") || !body)
      return route.fulfill({ response });
    delete headers["content-length"];
    delete headers["content-encoding"];
    return route.fulfill({ response, headers, json: rewrite(JSON.parse(body), map) });
  });
}
