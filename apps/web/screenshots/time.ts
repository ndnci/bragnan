import type { Page } from "@playwright/test";
import type { FixedIds } from "./ids";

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

/**
 * An instant in microseconds, as the database keeps it: two things done within the same millisecond
 * are still two instants, whether the millisecond ended between them or not.
 */
function micros(s: string): number {
  const fraction = /\.(\d+)/.exec(s)?.[1] ?? "";
  return Date.parse(s.replace(/\.\d+/, "")) * 1000 + Number(fraction.padEnd(6, "0").slice(0, 6));
}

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
 * A calendar date moves by whole days, and so does the start of a UTC day, which is how an
 * all-day due date comes back. Any other instant up to now becomes NOW minus GAP for each later
 * instant of that data; later ones (a session refreshed while shooting, an expiry) keep their
 * distance from now when it is more than a day, and become NOW otherwise.
 */
export function fixedDates(data: unknown[]) {
  const now = Date.now();
  const days = Math.floor(NOW / DAY) - Math.floor(now / DAY);
  const isDay = (t: number) => t % DAY === 0;
  const seen = new Set<number>();
  for (const d of data)
    strings(d, (s) => {
      const t = INSTANT.test(s) ? Date.parse(s) : NaN;
      if (t <= now && !isDay(t)) seen.add(micros(s));
    });
  const instants = [...seen].sort((a, b) => a - b);
  return (s: string) => {
    if (DATE.test(s)) return new Date(Date.parse(`${s}T00:00:00Z`) + days * DAY).toISOString().slice(0, 10);
    if (!INSTANT.test(s)) return s;
    const t = Date.parse(s);
    if (isDay(t)) return new Date(t + days * DAY).toISOString();
    if (t > now) return new Date(t - now < DAY ? NOW : NOW + (t - now)).toISOString();
    const at = micros(s);
    return new Date(NOW - instants.filter((i) => i > at).length * GAP).toISOString();
  };
}

/**
 * From now on, the page runs at BROWSER_NOW and receives the API's dates moved by `map` and the
 * fixed ids; what it asks for goes to the server with the ids it knows.
 */
export async function showFixed(page: Page, map: (s: string) => string, ids: FixedIds) {
  await page.clock.setFixedTime(BROWSER_NOW);
  await page.route("**/api/v1/**", async (route) => {
    const request = route.request();
    const url = ids.real(request.url());
    if (request.method() !== "GET" || request.resourceType() === "eventsource") {
      const sent = request.postData();
      return route.fallback({ url, ...(sent === null ? {} : { postData: ids.real(sent) }) });
    }
    let response;
    try {
      response = await route.fetch({ url });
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
    return route.fulfill({
      response,
      headers,
      json: rewrite(JSON.parse(body), (s) => ids.shown(map(s))),
    });
  });
  // The cards also come by themselves, with their real dates, once the page has been open for a moment.
  await page.route("**/api/v1/runs/board/stream", (route) =>
    route.fulfill({ contentType: "text/event-stream", body: "retry: 600000\n\n" }),
  );
}
