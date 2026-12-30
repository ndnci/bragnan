// Every screen on a phone, with a finger, under the clock of the phone, with the long texts people write
// and in the language with the longest words. Nobody looks at a hundred screens after each change: this
// does, for what makes a screen painful whatever it says. A text squeezed into a column beside its
// buttons, something that sticks out of its window, a button under the clock.
import { expect, test, type Page } from "@playwright/test";
import table from "../../../contracts/app-routes.json";

test.use({ viewport: { width: 375, height: 812 }, hasTouch: true, isMobile: true, reducedMotion: "reduce" });

/** How high the clock of a phone is, when Bragnan is on its home screen. */
const CLOCK = 59;
const MORE = " with many more words than in a picture, as people write them when they explain what they want";
/** What people write, in the answers of the server. */
const WRITTEN = /^(title|question|description|subject|summary|name|label|text|content|note)$/;

type Recording = { accounts: Record<string, { responses: Record<string, { body: string }> }> };

function longer(value: unknown, key = ""): unknown {
  if (Array.isArray(value)) return value.map((v) => longer(v));
  if (value && typeof value === "object")
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, longer(v, k)]));
  if (typeof value !== "string" || !WRITTEN.test(key)) return value;
  return value.includes(" ") && value.length < 200 && !/^[{[<]/.test(value) ? value + MORE : value;
}

/** The first of a list of the recording: its page is looked at too. */
const FIRST: Record<string, string> = {
  "/activity/{id}": "/api/v1/activity/runs",
  "/requests/{id}/details": "/api/v1/activity/runs",
  "/requests/{id}/answer": "/api/v1/activity/runs",
  "/memory/topics/{id}": "/api/v1/memory/contexts",
  "/memory/knowledge/{id}": "/api/v1/memory/sources",
  "/vault/{id}": "/api/v1/vault/items",
  "/tasks/{id}": "/api/v1/tasks",
  "/skills/{id}": "/api/v1/skills",
};

function address(path: string, recording: Recording): string | null {
  if (!path.includes("{")) return path;
  if (path.endsWith("{date}")) return path.replace("{date}", new Date().toISOString().slice(0, 10));
  const list = FIRST[path];
  if (!list) return null;
  for (const [asked, r] of Object.entries(recording.accounts.lived?.responses ?? {})) {
    if (asked.split("?")[0] !== `GET ${list}`) continue;
    const id = r.body.match(/"id":\s*"([0-9a-f-]{36})"/)?.[1];
    if (id) return path.replace("{id}", id);
  }
  throw new Error(`nothing recorded for ${path}`);
}

/** The screen has what it shows: nothing in it moves any more. */
async function settled(page: Page) {
  // The sphere, or what is there instead of it on the pages.
  await expect(page.locator('[data-guide="sphere"], .pages-screen')).toBeAttached();
  await page.waitForFunction(
    () => {
      const w = window as unknown as { seen?: string; same?: number };
      const now = `${document.body.innerText.length} ${document.querySelectorAll("*").length}`;
      w.same = now === w.seen ? (w.same ?? 0) + 1 : 0;
      w.seen = now;
      // What the recording does not hold yet stays a skeleton: it is not waited for without an end.
      return w.same >= (document.querySelector(".mantine-Skeleton-root") ? 25 : 4);
    },
    undefined,
    { polling: 200, timeout: 30_000 },
  );
}

/** What is wrong on the screen, in words that say where to look. */
function look(clock: number): string[] {
  const found = new Set<string>();
  const say = (what: string, el: Element) => {
    const text = ((el as HTMLElement).innerText || el.getAttribute("aria-label") || "").trim();
    found.add(`${what}: <${el.tagName.toLowerCase()}> ${text.replace(/\s+/g, " ").slice(0, 60)}`);
  };
  const wider = document.documentElement.scrollWidth - innerWidth;
  if (wider > 0) found.add(`the page is ${wider}px wider than the screen`);
  const windows = [...document.querySelectorAll('[role="dialog"]')].filter(
    (d) => d.getBoundingClientRect().height > 0,
  );
  const scope = windows.at(-1) ?? document.body;
  const box = scope.getBoundingClientRect();
  const width = Math.min(box.width, innerWidth);
  /** Something around it scrolls or cuts what is too wide, on purpose. */
  const held = (el: Element) => {
    for (let a = el.parentElement; a && a !== scope; a = a.parentElement)
      if (getComputedStyle(a).overflowX !== "visible") return true;
    return false;
  };
  for (const el of scope.querySelectorAll("*")) {
    const r = el.getBoundingClientRect();
    if (!r.width || !r.height || getComputedStyle(el).visibility === "hidden") continue;
    if (el.closest('[aria-hidden="true"], .sr-only, table')) continue;
    const words = [...el.childNodes].filter((n) => n.nodeType === Node.TEXT_NODE);
    if (words.map((n) => n.textContent!.trim()).join("").length > 20) {
      const range = document.createRange();
      range.selectNodeContents(el);
      // A text cut after some lines on purpose has the others below its own box, where nobody sees them.
      const cut = getComputedStyle(el).overflowY !== "visible";
      const seen = [...range.getClientRects()].filter((q) => !cut || q.top < r.bottom - 1);
      const lines = new Set(seen.map((q) => Math.round(q.top / 4))).size;
      if (lines >= 5 && r.width < width / 2) say(`${lines} lines in ${Math.round(r.width)}px`, el);
    }
    if (windows.length > 0 && r.right > box.right + 2 && r.left < box.right && !held(el))
      say(`sticks out by ${Math.round(r.right - box.right)}px`, el);
    if (el.matches("button, a, input") && r.bottom > 0 && r.top < clock - 4 && !held(el))
      say(`under the clock, at ${Math.round(r.top)}px`, el);
  }
  return [...found];
}

/** By their first word, and those of the settings by eight: a test has a few screens to open. */
const groups = new Map<string, string[]>();
/** Pages of someone who is not signed in (an answer somebody shared too), or who comes from the app for computers:
 *  the demo has none. */
const OUTSIDE = /^\/(login|setup|invite|connect|shared)/;
for (const path of table.paths) {
  if (OUTSIDE.test(path)) continue;
  if (path.includes("{") && !path.endsWith("{date}") && !FIRST[path]) continue;
  const first = path.split("/")[1] || "home";
  for (let part = 1; ; part++) {
    const group = groups.get(`${first} ${part}`) ?? [];
    if (group.length === 8) continue;
    groups.set(`${first} ${part}`, [...group, path]);
    break;
  }
}

for (const [group, paths] of groups) {
  test(`nothing is squeezed, cut or out of reach on a phone: ${group}`, async ({ page }) => {
    test.setTimeout(150_000);
    const recording = (await (await page.request.get("./demo-data.json")).json()) as Recording;
    const long = structuredClone(recording);
    for (const account of Object.values(long.accounts))
      for (const [asked, r] of Object.entries(account.responses)) {
        if (/\/me$|catalog/.test(asked)) continue;
        try {
          r.body = JSON.stringify(longer(JSON.parse(r.body)));
        } catch {
          // Not JSON: a file.
        }
      }
    await page.route("**/demo-data.json", (route) => route.fulfill({ json: long }));
    await page.addInitScript((clock) => {
      sessionStorage.setItem("bragnan-demo-locale", "de");
      sessionStorage.setItem("bragnan-demo-note", "small");
      addEventListener("DOMContentLoaded", () =>
        document.documentElement.style.setProperty("--safe-top", `${clock}px`),
      );
    }, CLOCK);
    for (const path of paths) {
      const at = address(path, recording);
      await test.step(path, async () => {
        await page.goto(`.${at}`);
        await settled(page);
        expect.soft(await page.evaluate(look, CLOCK), path).toEqual([]);
      });
    }
  });
}
