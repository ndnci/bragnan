// @ts-check
// The browser driver (ADR-0028, ADR-0151), started by the sandbox controller as a session: the browser of its
// image (engine.mjs, ADR-0153), driven with JSON-RPC 2.0, one message per line on standard input and output. It
// runs as `nobody` in a read-only container without capabilities; its only way out is the session's egress proxy,
// when the session has network at all. Nothing stays here: the profile lives in /tmp and goes with the
// container. What the sites left is asked for by the server before that, and
// given back one site at a time, when that site is opened (ADR-0152).
//
// It is what it says it is: a real browser on Linux, in the language and at the time of the person, that
// does not hide that it is driven. It does not solve CAPTCHAs: a page that asks for a person is reported,
// and the person can take over (ADR-0151).

import { createInterface } from "node:readline";
import { contextOf, engineOf, startBrowser, VIEWPORT } from "./engine.mjs";
import {
  bankCheck,
  checkPay,
  hideCardValues,
  keepable,
  showsAmount,
  showsCurrency,
  MAX_BYTES,
  MAX_FILL,
  MAX_TABS,
  bounded,
  checkInput,
  checkKey,
  checkUpload,
  checkTarget,
  checkPreview,
  checkUrl,
  contentType,
  fileName,
  isInside,
  refusedInClear,
  keptFrom,
  KEY_TEXT,
  maskKeys,
  pastTheErrorPage,
  personCheck,
  PREVIEW_ORIGIN,
  previewHost,
  redact,
  showsKey,
  siteLists,
  refusal,
  restOf,
  twoFactorKeys,
  UploadParts,
  versionOf,
} from "./rules.mjs";
import { decodeQr, isKeyCode } from "./qr.mjs";
import { attend } from "./calls.mjs";
import { Handed, MAX_AT_ONCE } from "./handed.mjs";
import { listen, startSound, wav } from "./sound.mjs";

const ACTION_TIMEOUT = 10_000;
const NAVIGATION_TIMEOUT = 30_000;

/** @typedef {import("playwright-core").Page} Page */
/** @typedef {{ name: string, size: number, data?: string, refused?: string }} Download */

const proxy = process.env.HTTPS_PROXY || process.env.HTTP_PROXY;
const locale = process.env.BROWSER_LOCALE || "en-US";
const engine = engineOf(process.env.BROWSER_ENGINE);
/** What a program is told of the sound card, when this browser is here to listen to a call (ADR-0222). */
const sound = process.env.BROWSER_CALL === "1" && engine.window ? await startSound() : undefined;
const browser = await startBrowser(engine, {
  proxy,
  locale,
  timezone: process.env.BROWSER_TIMEZONE || "UTC",
  camouflage: process.env.BROWSER_CAMOUFLAGE === "1",
  sound,
}).catch(async (e) => {
  if (!engine.remote) throw e;
  // Somebody's own browser is off, or its address changed: said to whoever asks, rather than a driver that
  // stops and is started again.
  process.stderr.write("browser out of reach\n");
  for await (const line of createInterface({ input: process.stdin })) {
    const id = askedBy(line);
    const message = `This instance's own browser does not answer: ${/** @type {Error} */ (e).message}`;
    if (id !== undefined)
      send({ jsonrpc: "2.0", id, error: { code: -32000, message, data: { reason: "own_browser" } } });
  }
  process.exit(0);
});
// Gone without us: the next page starts again from the beginning.
if (engine.remote) browser.on("disconnected", () => process.exit(1));
const context = await browser.newContext(contextOf(engine, locale));
/** The sites somebody's own browser may show: no filter stands between it and them but this one (ADR-0154). */
const lists = siteLists(process.env.BROWSER_SITES);
/** Why the last page was kept from it, until it is said. @type {ReturnType<typeof keptFrom>} */
let kept = null;
/** What the last pages turned out to be, looked at before anything is read from them. */
let looked = Promise.resolve();
if (engine.remote) {
  await context.route("**/*", (route) => {
    const q = route.request();
    if (!/^https?:/.test(q.url())) return route.continue();
    const why = keptFrom(q.url(), lists);
    if (!why) return route.continue();
    if (q.isNavigationRequest()) kept = why;
    return route.abort("blockedbyclient");
  });
}
context.setDefaultTimeout(ACTION_TIMEOUT);
context.setDefaultNavigationTimeout(NAVIGATION_TIMEOUT);

/** @type {Page[]} */
const tabs = [];
/** @type {Page | null} */
let current = null;
/** @type {Download[]} */
const downloads = [];
/** The file being sent for an upload (ADR-0052), part by part, in memory only. */
const uploadParts = new UploadParts();
/** The files a person gives to a page while they drive it (ADR-0242), on the disk of this container. */
const handed = new Handed(process.env.BROWSER_FILES || "/files");
/**
 * What a page asks files for, since a person pressed something in it: they choose them in the live view.
 * @type {{ id: number, chooser: import("playwright-core").FileChooser, page: Page, host: string, multiple: boolean, folder: boolean, accept: string } | null}
 */
let choosing = null;
let choices = 0;
/** Whether the last thing done here was done by a person. */
let byPerson = false;
/** What the live view asks for: it says nothing of who drives. */
const LOOKING = new Set(["frame", "ping", "call_state", "call_sound"]);
/** What a person does while they drive. */
const DRIVING = new Set(["input", "file_part", "files_give", "files_drop"]);

/** The page opened the choice of a file. @param {Page} page @param {import("playwright-core").FileChooser} chooser */
async function asksForFiles(page, chooser) {
  // For the assistant, `upload` answers it itself.
  if (!byPerson) return;
  const field = chooser.element();
  // The part of the page it is in: a file goes there, whatever the address above says.
  const frame = await field.ownerFrame().catch(() => null);
  const how = await field
    .evaluate((e) => ({
      accept: /** @type {HTMLInputElement} */ (e).accept ?? "",
      folder: /** @type {HTMLInputElement} */ (e).webkitdirectory === true,
    }))
    .catch(() => ({ accept: "", folder: false }));
  if (!byPerson || page.isClosed()) return;
  choices += 1;
  choosing = {
    id: choices,
    chooser,
    page,
    host: hostOf((frame ?? page.mainFrame()).url()) || hostOf(page.url()),
    multiple: chooser.isMultiple(),
    folder: how.folder,
    accept: how.accept.slice(0, 500),
  };
}

/** What the live view shows of it. */
function asksNow() {
  if (choosing?.page.isClosed()) choosing = null;
  if (!choosing) return null;
  const { id, host, multiple, folder, accept } = choosing;
  return { id, host, multiple, folder, accept };
}

/** Card values filled in pages (ADR-0054): hidden from every read while the browser lives. */
const cardValues = new Set();
/** Of those, the ones that mean a payment is ready (number, code, expiry): while one is in a
 * field of the page, only `pay` may click. */
const cardGate = new Set();
/** A payment was clicked: until the page shows no bank confirmation, the assistant waits. */
let payPending = false;

/** The call that is attended, and what is heard of it. @type {{ at: ReturnType<typeof attend>, ear: ReturnType<typeof listen> } | null} */
let call = null;
/** Why it is no longer heard. */
let deaf = "";

/** @returns {NonNullable<typeof call>} */
function attended() {
  if (!call) throw refusal("No call is attended here.", "not_found");
  return call;
}

/** Says why a page was kept from somebody's own browser, once. */
function sayKept() {
  const why = kept;
  kept = null;
  if (why === "private_network")
    throw refusal(
      "This page is on the private network of this instance's own browser, which the assistant does not visit.",
      why,
    );
  if (why)
    throw refusal("This site is not one of those an administrator allows the assistant's browser.", why);
}

/** A public name can lead to a private network: the page is left before it is read.
 * @param {Page} page @param {import("playwright-core").Response} r */
async function lookAt(page, r) {
  const at = await r.serverAddr().catch(() => null);
  if (!at || !isInside(at.ipAddress)) return;
  kept = "private_network";
  await page.goto("about:blank").catch(() => undefined);
}

/** The last answer to the address of each page, for what only it says. */
const answers = /** @type {WeakMap<Page, { status: number, headers: Record<string, string> }>} */ (
  new WeakMap()
);
/** Sites that asked to be left alone, and until when. @type {Map<string, number>} */
const resting = new Map();
/** How many times each site asked for a person, whoever was asked to answer. @type {Map<string, number>} */
const asked = new Map();
/** The sites whose pages were shown here, by their host: only what those left is kept. @type {Set<string>} */
const visited = new Set();
const MAX_VISITED = 200;
/** While true, a new page is the driver's own: never a tab. */
let ownPage = false;
/** A site that asks for a person this many times is not opened again in this browser. */
const MAX_ASKED = 3;

/** A picture of a page, from a browser that draws none (ADR-0153). */
function needsPicture() {
  if (engine.draws) return;
  throw refusal(
    `This instance's browser (${engine.name}) reads pages and draws none: there is no picture, and nobody can take it over.`,
    "no_picture",
  );
}

/** @param {Page} page */
function track(page) {
  if (ownPage) return;
  if (tabs.length >= MAX_TABS) {
    void page.close();
    return;
  }
  tabs.push(page);
  current = page;
  page.on("response", (r) => {
    const q = r.request();
    if (q.isNavigationRequest() && r.frame() === page.mainFrame() && (r.status() < 300 || r.status() >= 400))
      answers.set(page, { status: r.status(), headers: r.headers() });
    // Not only of pages: one could ask a name of its own that leads there.
    if (engine.remote) looked = looked.then(() => lookAt(page, r));
  });
  page.on("framenavigated", (f) => {
    const host = f === page.mainFrame() ? hostOf(f.url()) : "";
    if (host && visited.size < MAX_VISITED) visited.add(host);
  });
  // Listened to in every page: no window of the system ever opens.
  page.on("filechooser", (chooser) => void asksForFiles(page, chooser));
  page.on("close", () => {
    const i = tabs.indexOf(page);
    if (i >= 0) tabs.splice(i, 1);
    if (current === page) current = tabs.at(-1) ?? null;
  });
  page.on("download", (d) => {
    void (async () => {
      const name = fileName(d.suggestedFilename());
      if (engine.remote) {
        // It is written where that browser is, and nothing brings it here.
        await d.cancel().catch(() => undefined);
        downloads.push({ name, size: 0, refused: "own_browser" });
        return;
      }
      try {
        const path = await d.path();
        const { readFile, stat } = await import("node:fs/promises");
        const size = (await stat(path)).size;
        if (size > MAX_BYTES) {
          downloads.push({ name, size, refused: "too_large" });
        } else {
          downloads.push({ name, size, data: (await readFile(path)).toString("base64") });
        }
        await d.delete();
      } catch {
        downloads.push({ name, size: 0, refused: "failed" });
      }
    })();
  });
}
context.on("page", track);

async function page() {
  await looked;
  if (kept) sayKept();
  if (!current) {
    await context.newPage(); // tracked by the "page" event
  }
  return /** @type {Page} */ (current);
}

/** What password fields hold, so it never comes back. @param {Page} p */
async function secrets(p) {
  try {
    return await p.$$eval("input[type=password], input[autocomplete=one-time-code]", (els) =>
      els.map((e) => /** @type {HTMLInputElement} */ (e).value).filter((v) => v.length > 0),
    );
  } catch {
    return [];
  }
}

/** @param {Page} p */
async function where(p) {
  let title = "";
  try {
    title = await p.title();
  } catch {
    title = "";
  }
  return { url: p.url(), title, tab: tabs.indexOf(p), tabs: tabs.length };
}

/** @param {Page} p */
async function settle(p) {
  try {
    await p.waitForLoadState("domcontentloaded", { timeout: 5_000 });
  } catch {
    // Still loading: the next read shows what is there.
  }
}

/**
 * Puts back what a site left the last time, before its first page: later, what it has here is newer.
 * @param {unknown} kept @returns {Promise<boolean>} whether there was something
 */
async function giveBack(kept) {
  const k = keepable(kept);
  if (!k || [...visited].some((h) => h === k.site || h.endsWith(`.${k.site}`))) return false;
  try {
    await context.addCookies(k.cookies);
    for (const o of k.origins) {
      ownPage = true;
      const p = await context.newPage().finally(() => {
        ownPage = false;
      });
      try {
        // An empty page of ours at that address: the site is not asked for anything.
        await p.route("**/*", (r) => r.fulfill({ contentType: "text/html", body: "" }));
        await p.goto(o.origin);
        await p.evaluate((items) => {
          for (const { name, value } of items) localStorage.setItem(name, value);
        }, o.localStorage);
      } finally {
        await p.close();
      }
    }
  } catch {
    // Signed in again, at worst.
    return false;
  }
  return true;
}

/** Whether the page asks for a person (rules.mjs). @param {Page} p */
async function check(p) {
  const { status, headers } = answers.get(p) ?? { status: null, headers: {} };
  const frames = [];
  for (const f of p.frames().filter((x) => x !== p.mainFrame() && /captcha|challenges/.test(x.url()))) {
    const box = await f
      .frameElement()
      .then((e) => e.boundingBox())
      .catch(() => null);
    if (box && box.width > 40 && box.height > 40 && box.y > -1000) frames.push(f.url());
  }
  const answered = await p
    .$$eval("[name=cf-turnstile-response], [name=g-recaptcha-response], [name=h-captcha-response]", (els) =>
      els.some((e) => /** @type {HTMLInputElement} */ (e).value.length > 0),
    )
    .catch(() => false);
  const page = status !== null && status >= 400 ? (await p.content().catch(() => "")).slice(0, 20_000) : "";
  return personCheck({ status, headers, url: p.url(), page, frames, answered });
}

/**
 * The same, once the page had the time to be sure by itself: with a real browser, many of these pages leave
 * after a few seconds without asking anything.
 * @param {Page} p
 */
async function checkAfterAWhile(p) {
  let found = await check(p);
  for (let i = 0; i < 10 && found?.whole; i += 1) {
    await p.waitForTimeout(1_000);
    found = await check(p);
  }
  return found;
}

/** Nobody does two things in the same instant, and a site is not hurried. @param {Page} p */
async function pause(p) {
  await p.waitForTimeout(150 + Math.random() * 350);
}

/**
 * The elements a target names in one frame.
 * @param {import("playwright-core").Frame} f @param {ReturnType<typeof checkTarget>} t
 */
function locate(f, t) {
  return t.role
    ? f.getByRole(/** @type {any} */ (t.role), t.name ? { name: t.name, exact: t.exact } : {})
    : f.getByText(/** @type {string} */ (t.text), { exact: t.exact });
}

/** A key's base32 secret, to tell whether two finds are the same key. @param {string} k */
function keyOf(k) {
  if (/^otpauth:/i.test(k)) {
    try {
      return (new URL(k).searchParams.get("secret") ?? k).toUpperCase();
    } catch {
      return k;
    }
  }
  return k.replace(/[ -]/g, "").toUpperCase();
}

/** Pictures on a page that may hold a QR code: at most this many are looked at. */
const MAX_PICTURES = 20;

/**
 * Two-step keys shown as QR codes (ADR-0042): each square-ish picture of the page, then the
 * visible page as a whole (a code drawn as a background).
 * @param {Page} p
 * @returns {Promise<string[]>}
 */
async function qrKeys(p) {
  if (!engine.draws) return [];
  const keys = [];
  const pictures = p.locator("img, canvas, svg, [role=img], object, picture");
  const count = Math.min(await pictures.count(), 200);
  let looked = 0;
  for (let i = 0; i < count && looked < MAX_PICTURES; i += 1) {
    const el = pictures.nth(i);
    const box = await el.boundingBox().catch(() => null);
    if (!box || box.width < 40 || box.height < 40) continue;
    const ratio = box.width / box.height;
    if (ratio < 0.6 || ratio > 1.7) continue;
    looked += 1;
    const png = await el.screenshot({ type: "png", timeout: 3_000 }).catch(() => null);
    let code = null;
    try {
      code = png ? decodeQr(png) : null;
    } catch {
      code = null;
    }
    if (code && isKeyCode(code.text)) keys.push(code.text.trim());
  }
  if (keys.length === 0) {
    const code = decodeQr(await p.screenshot({ type: "png" }));
    if (code && isKeyCode(code.text)) keys.push(code.text.trim());
  }
  return keys;
}

const COVER = "data-bragnan-cover";
const KEY = "data-bragnan-key";

/**
 * Marks the elements that hold a written two-step key; returns how many were not marked yet. The pattern
 * finds what may be one, and `showsKey` says whether it is: ordinary sentences look like keys too.
 * @param {Page} p
 */
async function markKeys(p) {
  let marked = 0;
  for (const e of /** @type {import("playwright-core").ElementHandle<HTMLElement>[]} */ (
    await p.getByText(KEY_TEXT).elementHandles()
  )) {
    const texts = await e
      .evaluate((x, key) => (x.hasAttribute(key) ? [] : [x.innerText ?? "", x.textContent ?? ""]), KEY)
      .catch(() => /** @type {string[]} */ ([]));
    if (!texts.some(showsKey)) continue;
    await e.evaluate((x, key) => x.setAttribute(key, ""), KEY).catch(() => undefined);
    marked += 1;
  }
  return marked;
}

/**
 * A screenshot with two-step keys covered: the written ones by Playwright's mask, the QR codes by
 * a black box drawn over each one found in the picture, until none is left.
 * @param {Page} p @param {{ fullPage: boolean, type: "png" | "jpeg", quality?: number }} o
 */
async function coveredScreenshot(p, o) {
  const mask = [p.locator(`[${KEY}]`)];
  try {
    await markKeys(p);
    for (let pass = 0; ; pass += 1) {
      const png = await p.screenshot({ fullPage: o.fullPage, type: "png", mask });
      const code = decodeQr(png);
      // A key that appeared while the picture was taken: it is taken again.
      const late = await markKeys(p);
      if (late === 0 && (!code || !isKeyCode(code.text))) {
        return o.type === "png" ? png : await p.screenshot({ ...o, mask });
      }
      if (pass >= 4) throw refusal("The page shows two-step keys that could not be covered.", "secret");
      if (!code || !isKeyCode(code.text)) continue;
      // Viewport pictures start at the scroll position, full-page ones at the document's corner.
      await p.evaluate(([box, attribute, full]) => {
        const d = document.createElement("div");
        d.setAttribute(attribute, "");
        const dx = full ? 0 : window.scrollX;
        const dy = full ? 0 : window.scrollY;
        d.style.cssText = `position:absolute;left:${box.x + dx}px;top:${box.y + dy}px;width:${box.width}px;height:${box.height}px;background:#000;z-index:2147483647;pointer-events:none`;
        document.documentElement.appendChild(d);
      }, /** @type {const} */ ([code.box, COVER, o.fullPage]));
    }
  } finally {
    await p
      .evaluate(([cover, key]) => {
        for (const e of document.querySelectorAll(`[${cover}]`)) e.remove();
        for (const e of document.querySelectorAll(`[${key}]`)) e.removeAttribute(key);
      }, /** @type {const} */ ([COVER, KEY]))
      .catch(() => undefined);
  }
}

/** The lowercase host name of a page's address, or "" when it has none. @param {string} url */
function hostOf(url) {
  try {
    return new URL(url).hostname.toLowerCase();
  } catch {
    return "";
  }
}

/**
 * One element, or a refusal that says how many match. The page itself first; when nothing in it
 * matches, its frames (a payment provider's card fields live in one, ADR-0054).
 * @param {Page} p @param {Record<string, unknown>} params
 */
async function one(p, params) {
  const t = checkTarget(params);
  const main = p.mainFrame();
  for (const f of [main, ...p.frames().filter((x) => x !== main)]) {
    const all = locate(f, t);
    const count = await all.count().catch(() => 0);
    if (count === 0) continue;
    if (t.nth !== undefined) {
      if (t.nth >= count) throw refusal(`Only ${count} elements match.`, "not_found");
      return all.nth(t.nth);
    }
    if (count > 1) throw refusal(`${count} elements match: give nth (from 0).`, "ambiguous");
    return all;
  }
  throw refusal("No element matches.", "not_found");
}

/** The visible text of the page and of its frames. @param {Page} p */
async function pageText(p) {
  const parts = [];
  for (const f of p.frames().slice(0, 10)) {
    parts.push(
      await f
        .locator("body")
        .innerText({ timeout: 2_000 })
        .catch(() => ""),
    );
  }
  return parts.join("\n");
}

/** The accessibility tree or text of the frames of a page, each under its site. @param {Page} p @param {"aria" | "text"} mode */
async function framesContent(p, mode) {
  const main = p.mainFrame();
  const parts = [];
  for (const f of p
    .frames()
    .filter((x) => x !== main)
    .slice(0, 5)) {
    const body = f.locator("body");
    const content =
      mode === "text"
        ? await body.innerText({ timeout: 2_000 }).catch(() => "")
        : await body.ariaSnapshot({ timeout: 2_000 }).catch(() => "");
    if (content.trim().length > 0) parts.push(`- frame from ${hostOf(f.url()) || "this page"}:\n${content}`);
  }
  return parts.join("\n");
}

/** Whether a card value that makes a payment ready is still in a field of the page. @param {Page} p */
async function cardFilled(p) {
  if (cardGate.size === 0) return false;
  const wanted = [...cardGate].map((v) => v.replace(/[\s-]/g, ""));
  for (const f of p.frames()) {
    const values = await f
      .$$eval("input, textarea", (els) => els.map((e) => /** @type {HTMLInputElement} */ (e).value))
      .catch(() => /** @type {string[]} */ ([]));
    if (values.some((v) => wanted.includes(v.replace(/[\s-]/g, "")))) return true;
  }
  return false;
}

/** Refuses an action that could pay while card details are filled in: that is `pay`'s. @param {Page} p */
async function refuseWithCard(p) {
  if (await cardFilled(p)) {
    throw refusal(
      "Card details are filled in on this page: the step that pays is `pay`, with the amount. Nothing was done.",
      "card_filled",
    );
  }
}

/** Whether the page shows a bank's confirmation. @param {Page} p */
async function bankShown(p) {
  const frames = p.frames().map((f) => ({ url: f.url(), name: f.name() }));
  const text = await p
    .locator("body")
    .innerText({ timeout: 2_000 })
    .catch(() => "");
  return bankCheck({ text: text.slice(0, 20_000), frames });
}

/** After a payment, the assistant waits while the bank asks the person to confirm. @param {Page} p */
async function refuseWhileBankAsks(p) {
  if (!payPending) return;
  if (await bankShown(p)) {
    throw refusal(
      "The bank asks the person to confirm this payment: call browser_handover so they do it. Nothing was done.",
      "bank_confirmation",
    );
  }
  payPending = false;
}

/** @type {Record<string, (params: Record<string, unknown>) => Promise<unknown>>} */
const methods = {
  async open(params) {
    const url = checkUrl(params.url);
    const site = hostOf(url);
    const rest = Math.ceil(((resting.get(site) ?? 0) - Date.now()) / 1000);
    if (rest > 0)
      throw refusal(`This site asked to be left alone: ${rest} seconds more.`, "too_many_requests");
    if ((asked.get(site) ?? 0) >= MAX_ASKED) {
      throw refusal(
        `This site asked ${MAX_ASKED} times for a person: it is not opened again in this browser.`,
        "asks_person",
      );
    }
    const remembers = await giveBack(params.kept);
    const p = params.new_tab === true ? await context.newPage() : await page();
    const opened = pastTheErrorPage(() => p.goto(url, { waitUntil: "domcontentloaded" }));
    const response = await opened.catch((e) => {
      if (kept) sayKept();
      if (engine.remote && refusedInClear(url, String(e)))
        throw refusal(
          "This instance's own browser does not open sites without encryption (http) in a private window. " +
            "The guide of the code sandbox says how to start it so that it does.",
          "not_encrypted",
        );
      throw e;
    });
    await looked;
    if (kept) sayKept();
    const status = response?.status() ?? null;
    // What tells a site that refuses the server's address from a page that is private (ADR-0137): the
    // server reads it, the assistant never does.
    const refused =
      response && (status === 403 || status === 409)
        ? {
            headers: Object.fromEntries(
              Object.entries(response.headers()).filter(([name]) =>
                ["cf-ray", "cf-mitigated"].includes(name),
              ),
            ),
            page: (await response.text().catch(() => "")).slice(0, 20_000),
          }
        : undefined;
    const asks = await checkAfterAWhile(p);
    if (asks?.whole) asked.set(site, (asked.get(site) ?? 0) + 1);
    const now = answers.get(p)?.status ?? status;
    if (now === 429 && !asks)
      resting.set(site, Date.now() + restOf(response?.headers()["retry-after"], Date.now()) * 1000);
    return {
      ...(await where(p)),
      status: now,
      remembers,
      draws: engine.draws,
      refused,
      asks,
      rest: now === 429 && !asks ? Math.ceil(((resting.get(site) ?? 0) - Date.now()) / 1000) : undefined,
    };
  },
  async read(params) {
    const p = await page();
    const mode = params.mode === "text" ? "text" : "aria";
    const own =
      mode === "text" ? await p.locator("body").innerText() : await p.locator("body").ariaSnapshot();
    const frames = await framesContent(p, mode);
    const raw = frames ? `${own}\n${frames}` : own;
    const { text, truncated } = bounded(hideCardValues(maskKeys(redact(raw, await secrets(p))), cardValues));
    return { ...(await where(p)), mode, content: text, truncated, asks: await check(p) };
  },
  async click(params) {
    const p = await page();
    await refuseWhileBankAsks(p);
    await refuseWithCard(p);
    await pause(p);
    await (await one(p, params)).click();
    await settle(p);
    return where(/** @type {Page} */ (current ?? p));
  },
  async fill(params) {
    const p = await page();
    const value = params.value;
    if (typeof value !== "string" || value.length > MAX_FILL) {
      throw refusal(`The value is text of at most ${MAX_FILL} characters.`, "invalid_value");
    }
    // A saved value (ADR-0041) is only for the site it was released for: checked here, right before
    // filling, so a page that changed site in between never receives it.
    if (typeof params.host === "string" && hostOf(p.url()) !== params.host) {
      throw refusal("The page is on another site now: nothing was filled in.", "wrong_site");
    }
    await refuseWhileBankAsks(p);
    if (params.submit === true) await refuseWithCard(p);
    const field = await one(p, params);
    await pause(p);
    await field.fill(value);
    // A card value (ADR-0054): hidden from reads from now on; the number, code and expiry mean
    // the page is ready to pay.
    if (typeof params.card === "string") {
      cardValues.add(value);
      if (
        ["number", "cvc", "expiry", "expiry_month", "expiry_year"].includes(params.card) &&
        value.length >= 3
      ) {
        cardGate.add(value);
      }
    }
    if (params.submit === true) {
      await field.press("Enter");
      await settle(p);
    }
    return where(/** @type {Page} */ (current ?? p));
  },
  // The two-step key a sign-up page shows (ADR-0042), for the server to save in the vault; the
  // model only ever sees "[two-step key]". Only on the site the login is for.
  async two_factor_key(params) {
    const p = await page();
    if (typeof params.host !== "string" || hostOf(p.url()) !== params.host) {
      throw refusal("The page is on another site: no key was read.", "wrong_site");
    }
    const text = await p.locator("body").innerText();
    const attributes = await p.$$eval("a[href], img[src], input, [data-secret], [data-key], [value]", (els) =>
      els.flatMap((e) => [
        e.getAttribute("href") ?? "",
        // A QR code drawn by a chart service carries the address in its own: decoded once.
        (() => {
          const src = e.tagName === "IMG" ? (e.getAttribute("src") ?? "") : "";
          if (!/otpauth%3A/i.test(src)) return "";
          try {
            return decodeURIComponent(src);
          } catch {
            return "";
          }
        })(),
        /** @type {HTMLInputElement} */ (e).value ?? "",
        e.getAttribute("data-secret") ?? "",
        e.getAttribute("data-key") ?? "",
      ]),
    );
    let found = twoFactorKeys([text, ...attributes].join("\n"));
    // Shown only as a QR code: read from the pictures of the page.
    if (found.length === 0) found = await qrKeys(p);
    const normalized = new Map(found.map((k) => [keyOf(k), k]));
    if (normalized.size === 0) {
      throw refusal(
        'No two-step key is on the page, written or as a QR code. Open the option to enter the key by hand (often "Can\'t scan?"), then try again.',
        "not_found",
      );
    }
    if (normalized.size > 1) throw refusal("Several keys are on the page.", "ambiguous");
    return { ...(await where(p)), key: [...normalized.values()][0] };
  },
  // A file of the person's Files for a file field (ADR-0052): its parts first, then the upload,
  // only on the site it was approved for. The bytes stay in memory; the page gets the file under
  // its name in Files.
  async upload_part(params) {
    uploadParts.add(params.seq, params.data);
    return {};
  },
  async upload(params) {
    const u = checkUpload(params);
    const file = uploadParts.take(u);
    const p = await page();
    if (hostOf(p.url()) !== u.host) {
      throw refusal("The page is on another site now: no file was sent.", "wrong_site");
    }
    await refuseWhileBankAsks(p);
    await refuseWithCard(p);
    const payload = { name: u.name, mimeType: u.mime, buffer: file };
    if (u.target === null) {
      const inputs = p.locator("input[type=file]");
      const count = await inputs.count();
      if (count === 0) throw refusal("The page has no file field: name the upload button.", "not_found");
      if (count > 1) throw refusal(`${count} file fields: name the one to use.`, "ambiguous");
      await inputs.setInputFiles(payload);
    } else {
      const el = await one(p, /** @type {Record<string, unknown>} */ (u.target));
      const isFileInput = await el.evaluate((e) => e instanceof HTMLInputElement && e.type === "file");
      if (isFileInput) {
        await el.setInputFiles(payload);
      } else {
        // A styled button, a label or a drop zone: it opens the file chooser, which gets the file.
        const [chooser] = await Promise.all([
          p.waitForEvent("filechooser", { timeout: 5_000 }),
          el.click(),
        ]).catch(() => {
          throw refusal("This element does not open a file chooser: name the file field.", "not_found");
        });
        await chooser.setFiles(payload);
      }
    }
    await settle(p);
    return { ...(await where(p)), name: u.name, size: u.size };
  },
  // What a checkout shows (ADR-0054), for the server to tell whether a purchase rule covers a
  // payment: the amount, the currency and the products named by the rules for this site.
  async checkout(params) {
    const p = await page();
    const text = await pageText(p);
    const lower = `${text}\n${p.url()}`.toLowerCase();
    const products = Array.isArray(params.products) ? params.products.slice(0, 50) : [];
    return {
      ...(await where(p)),
      host: hostOf(p.url()),
      amount_shown:
        Number.isInteger(params.amount) && showsAmount(text, /** @type {number} */ (params.amount)),
      currency_shown: typeof params.currency === "string" && showsCurrency(text, params.currency),
      products: products.map((x) => typeof x === "string" && x.length > 0 && lower.includes(x.toLowerCase())),
    };
  },
  // A payment (ADR-0054): on the approved site only, when the page shows its amount and currency,
  // by a click on the element that pays. Then the bank may ask the person to confirm.
  async pay(params) {
    const v = checkPay(params);
    const p = await page();
    if (hostOf(p.url()) !== v.host) {
      throw refusal("The page is on another site now: nothing was paid.", "wrong_site");
    }
    await refuseWhileBankAsks(p);
    const text = await pageText(p);
    if (!showsAmount(text, v.amount)) {
      throw refusal(
        "The page does not show this amount: nothing was paid. Read the page again.",
        "amount_not_shown",
      );
    }
    if (!showsCurrency(text, v.currency)) {
      throw refusal("The page does not show this currency: nothing was paid.", "currency_not_shown");
    }
    const el = await one(p, /** @type {Record<string, unknown>} */ (v.target));
    await el.click();
    await settle(p);
    payPending = true;
    // A bank's check takes a moment to appear.
    let bank = false;
    for (let i = 0; i < 6 && !bank; i += 1) {
      await p.waitForTimeout(500);
      bank = await bankShown(/** @type {Page} */ (current ?? p));
    }
    return { ...(await where(/** @type {Page} */ (current ?? p))), bank_check: bank };
  },
  async select(params) {
    const p = await page();
    const value = params.value;
    if (typeof value !== "string" || value.length === 0 || value.length > 500) {
      throw refusal("The option is text of 1 to 500 characters.", "invalid_value");
    }
    await refuseWhileBankAsks(p);
    await refuseWithCard(p);
    await pause(p);
    await (await one(p, params)).selectOption({ label: value });
    return where(p);
  },
  async press(params) {
    const p = await page();
    const key = checkKey(params.key);
    await refuseWhileBankAsks(p);
    await refuseWithCard(p);
    await pause(p);
    await p.keyboard.press(key);
    await settle(p);
    return where(/** @type {Page} */ (current ?? p));
  },
  async back() {
    const p = await page();
    await refuseWhileBankAsks(p);
    await refuseWithCard(p);
    await p.goBack({ waitUntil: "domcontentloaded" });
    return where(p);
  },
  async tabs() {
    return {
      current: current ? tabs.indexOf(current) : null,
      tabs: await Promise.all(tabs.map(async (t, i) => ({ index: i, ...(await where(t)) }))),
    };
  },
  async tab(params) {
    const i = params.index;
    if (!Number.isInteger(i) || /** @type {number} */ (i) < 0 || /** @type {number} */ (i) >= tabs.length) {
      throw refusal("No such tab.", "not_found");
    }
    current = /** @type {Page} */ (tabs[/** @type {number} */ (i)]);
    await current.bringToFront();
    return where(current);
  },
  async screenshot(params) {
    needsPicture();
    const p = await page();
    if (await cardFilled(p)) {
      throw refusal("Card details are filled in on this page: no picture is taken of it.", "secret");
    }
    const fullPage = params.full_page === true;
    // Two-step keys on the page, written or as QR codes, are covered, as they are hidden from
    // page reads.
    let data = await coveredScreenshot(p, { fullPage, type: "png" });
    let type = "image/png";
    if (data.length > MAX_BYTES) {
      data = await coveredScreenshot(p, { fullPage, type: "jpeg", quality: 60 });
      type = "image/jpeg";
    }
    if (data.length > MAX_BYTES) throw refusal("The page is too large to capture whole.", "too_large");
    return { ...(await where(p)), type, data: data.toString("base64") };
  },
  // App previews (ADR-0032): an app's interface rendered offline in its own context, with its
  // tools answered by sample outputs, captured as a PNG. Only the given files are served; any
  // other request is refused. The browser's tabs are not touched.
  async render(params) {
    needsPicture();
    const v = checkPreview(params);
    const own = await browser.newContext({
      viewport: { width: v.width, height: v.height },
      serviceWorkers: "block",
      locale: v.locale,
      colorScheme: v.theme,
    });
    try {
      await own.route("**/*", (route) => {
        const url = route.request().url();
        if (url === `${PREVIEW_ORIGIN}/__host__.html`) {
          return route.fulfill({
            status: 200,
            contentType: "text/html; charset=utf-8",
            body: previewHost(v),
          });
        }
        const path = url.startsWith(`${PREVIEW_ORIGIN}/`)
          ? decodeURIComponent(url.slice(PREVIEW_ORIGIN.length + 1).split(/[?#]/)[0] ?? "")
          : "";
        const body = v.files.get(path);
        if (!body) return route.abort("blockedbyclient");
        return route.fulfill({ status: 200, contentType: contentType(path), body });
      });
      const p = await own.newPage();
      await p.goto(`${PREVIEW_ORIGIN}/__host__.html`, { waitUntil: "load" });
      await p.waitForLoadState("networkidle").catch(() => undefined);
      // Time for the interface to ask for its data and draw it.
      await p.waitForTimeout(700);
      const data = await p.screenshot({ type: "png" });
      if (data.length > MAX_BYTES) throw refusal("The capture is too large.", "too_large");
      // What the interface shows, as text: enough to tell an empty or broken page.
      const frame = p.frames().find((f) => f !== p.mainFrame());
      const text = frame
        ? await frame
            .locator("body")
            .innerText({ timeout: 2000 })
            .catch(() => "")
        : "";
      return { type: "image/png", data: data.toString("base64"), text: text.slice(0, 2000) };
    } finally {
      await own.close();
    }
  },
  // Recordings (BR-003): a small picture of the visible page after a step, never while a password
  // field holds something.
  async capture() {
    const p = await page();
    if (!engine.draws) return { ...(await where(p)), skipped: "no_picture" };
    if ((await secrets(p)).length > 0 || (await cardFilled(p)))
      return { ...(await where(p)), skipped: "secret" };
    const data = await p.screenshot({ type: "jpeg", quality: 60 });
    return { ...(await where(p)), type: "image/jpeg", data: data.toString("base64") };
  },
  // What the visited sites left (ADR-0152), for the server alone: the assistant has no tool for it.
  async keep() {
    const { cookies, origins } = await context.storageState();
    const state = { visited: [...visited], cookies, origins };
    // One line of the session holds four megabytes at most.
    return JSON.stringify(state).length < 3_000_000 ? state : { ...state, origins: [] };
  },
  // What this browser is, and what a site sees of it (ADR-0153): on an empty page of ours, nothing is asked of
  // anybody.
  async about() {
    // Lightpanda has one context: a page of ours beside the assistant's, there.
    const own = engine.draws ? await browser.newContext(contextOf(engine, locale)) : null;
    ownPage = !own;
    const p = await (own ?? context).newPage().finally(() => {
      ownPage = false;
    });
    try {
      await p.route("**/*", (r) => r.fulfill({ contentType: "text/html", body: "<!doctype html>" }));
      await p.goto(PREVIEW_ORIGIN);
      const seen = await p.evaluate(() => ({
        user_agent: navigator.userAgent,
        language: navigator.language,
        time_zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
        automated: navigator.webdriver === true,
      }));
      // Its own number, where the image knows it better than what sites are told.
      const version = (!engine.remote && process.env.BROWSER_VERSION) || versionOf(seen.user_agent);
      return { engine: engine.id, name: engine.name, version, draws: engine.draws, ...seen };
    } finally {
      await (own ?? p).close();
    }
  },
  async downloads() {
    return { downloads: downloads.splice(0) };
  },
  // Live view (BR-002): the latest screencast frame of the current tab, when newer than `after`.
  /** Joins a call as a guest (ADR-0222). It goes on by itself: `call_state` says where it is. @param {Record<string, unknown>} params */
  async call_join(params) {
    if (!sound) throw refusal("This browser cannot listen to a call.", "no_sound");
    if (call) throw refusal("A call is attended already.", "busy");
    /** @param {string} name @param {number} most */
    const word = (name, most) => {
      const said = params[name];
      if (typeof said !== "string" || !said || said.length > most)
        throw refusal(`${name}: some words, ${most} characters at most.`, "invalid");
      return said;
    };
    const asked = {
      service: word("service", 20),
      link: checkUrl(params.link),
      name: word("name", 80),
      password: typeof params.password === "string" ? word("password", 200) : undefined,
      hello: typeof params.hello === "string" ? word("hello", 1000) : undefined,
    };
    const ear = listen(sound, (why) => (deaf = why));
    // A call has a page of its own, in the language its rules know.
    const own = await browser.newContext({ ...contextOf(engine, "en-US"), serviceWorkers: "allow" });
    call = { at: attend(await own.newPage(), asked, ear.cutter), ear };
    return {};
  },
  async call_state() {
    const { at, ear } = attended();
    if (at.now.phase === "over") ear.stop();
    const { cutter } = ear;
    return {
      ...at.now,
      seconds: cutter.seconds,
      silence: cutter.silence,
      parts: cutter.parts.length,
      lost: cutter.lost,
      deaf,
    };
  },
  /** The oldest part that was heard, given once the one before it was received. @param {Record<string, unknown>} params */
  async call_sound(params) {
    const { cutter } = attended().ear;
    if (typeof params.had === "number" && cutter.parts[0]?.at === params.had) cutter.parts.shift();
    const part = cutter.parts[0];
    return part ? { at: part.at, seconds: part.seconds, sound: wav(part.sound).toString("base64") } : {};
  },
  async call_leave() {
    const { at, ear } = attended();
    await at.leave();
    ear.stop();
    return {};
  },
  async frame(params) {
    const p = await page();
    const after = Number.isInteger(params.after) ? /** @type {number} */ (params.after) : -1;
    const shown = { ...(await where(p)), files: asksNow() };
    if (!engine.draws) {
      // No picture: where it is, each time that changes.
      const at = `${shown.url} ${shown.title}`;
      if (at !== live.at) live.seq += 1;
      live.at = at;
      return { ...shown, seq: live.seq, changed: live.seq > after };
    }
    await screencast(p);
    if (!live.frame || live.page !== p) {
      // Nothing painted since the screencast started: take one picture.
      const data = await p.screenshot({ type: "jpeg", quality: 55 });
      live.seq += 1;
      live.frame = { data: data.toString("base64"), width: VIEWPORT.width, height: VIEWPORT.height };
      live.page = p;
    }
    if (live.seq <= after) return { ...shown, seq: live.seq, changed: false };
    return { ...shown, seq: live.seq, changed: true, type: "image/jpeg", ...live.frame };
  },
  // Live view: what the person does while in control. Coordinates are CSS pixels of the viewport.
  async input(params) {
    needsPicture();
    const p = await page();
    const input = checkInput(params);
    // They went on with the page instead: it asks again when they press it again.
    if (input.kind !== "move") choosing = null;
    // The person is there: what the site asked for is being answered.
    asked.delete(hostOf(p.url()));
    switch (input.kind) {
      case "click":
        await p.mouse.click(input.x, input.y, { clickCount: input.count });
        break;
      case "move":
        await p.mouse.move(input.x, input.y);
        break;
      case "wheel":
        await p.mouse.move(input.x, input.y);
        await p.mouse.wheel(0, input.delta);
        break;
      case "key":
        await p.keyboard.press(input.key);
        break;
      case "text":
        await p.keyboard.insertText(input.text);
        break;
    }
    return where(/** @type {Page} */ (current ?? p));
  },
  // A file for the page the person drives, part by part (ADR-0242).
  async file_part(params) {
    return handed.add(params);
  },
  async files_drop(params) {
    if (Array.isArray(params.refs)) for (const ref of params.refs) await handed.drop(String(ref));
    if (params.id === choosing?.id) choosing = null;
    return {};
  },
  // They go where the person was told, and nowhere else.
  async files_give(params) {
    const asks = asksNow();
    if (!asks || !choosing || params.id !== asks.id)
      throw refusal("The page no longer asks for a file: press its button again.", "invalid_over");
    const { chooser, page: at } = choosing;
    const paths = handed.paths(params.refs);
    if (paths.length > (asks.multiple ? MAX_AT_ONCE : 1))
      throw refusal("The page takes one file at a time.", "invalid_file");
    const frame = await chooser.element().ownerFrame();
    if ((hostOf((frame ?? at.mainFrame()).url()) || hostOf(at.url())) !== asks.host)
      throw refusal("The page is on another site now: no file was given.", "invalid_over");
    choosing = null;
    await chooser.setFiles(paths);
    await settle(at);
    return where(at);
  },
};

/** Screencast state: one page at a time, the latest frame kept. */
const live = {
  /** @type {Page | null} */ page: null,
  /** @type {import("playwright-core").CDPSession | null} */ cdp: null,
  /** @type {{ data: string, width: number, height: number } | null} */ frame: null,
  seq: 0,
  /** Where a browser that draws nothing is. */ at: "",
};

/** Starts the CDP screencast on `p` (stopping it on the previous tab). @param {Page} p */
async function screencast(p) {
  if (live.page === p && live.cdp) return;
  if (live.cdp) {
    await live.cdp.send("Page.stopScreencast").catch(() => {});
    await live.cdp.detach().catch(() => {});
  }
  const cdp = await context.newCDPSession(p);
  live.cdp = cdp;
  live.page = p;
  live.frame = null;
  cdp.on("Page.screencastFrame", (f) => {
    live.seq += 1;
    live.frame = {
      data: f.data,
      width: Math.round(f.metadata.deviceWidth),
      height: Math.round(f.metadata.deviceHeight),
    };
    void cdp.send("Page.screencastFrameAck", { sessionId: f.sessionId }).catch(() => {});
  });
  await cdp.send("Page.startScreencast", {
    format: "jpeg",
    quality: 55,
    maxWidth: VIEWPORT.width,
    maxHeight: VIEWPORT.height,
  });
}

/** The one a line waits for an answer to. @param {string} line @returns {unknown} */
function askedBy(line) {
  try {
    return JSON.parse(line).id;
  } catch {
    return undefined;
  }
}

/** @param {unknown} m */
function send(m) {
  process.stdout.write(JSON.stringify(m) + "\n");
}

let queue = Promise.resolve();
const lines = createInterface({ input: process.stdin });
lines.on("line", (line) => {
  // One message at a time, in order: a click finishes before the next read starts.
  queue = queue.then(() => handle(line));
});
lines.on("close", () => {
  void queue.then(() => browser.close()).finally(() => process.exit(0));
});

/** @param {string} line */
async function handle(line) {
  /** @type {{ id?: unknown, method?: unknown, params?: unknown }} */
  let m;
  try {
    m = JSON.parse(line);
  } catch {
    return;
  }
  const id = m.id;
  if (m.method === "ping")
    return send({ jsonrpc: "2.0", id, result: { engine: engine.id, draws: engine.draws } });
  if (m.method === "close") {
    if (id !== undefined) send({ jsonrpc: "2.0", id, result: {} });
    await browser.close();
    process.exit(0);
  }
  const fn = typeof m.method === "string" ? methods[m.method] : undefined;
  if (!fn) {
    if (id !== undefined) send({ jsonrpc: "2.0", id, error: { code: -32601, message: "Unknown method." } });
    return;
  }
  const method = /** @type {string} */ (m.method);
  if (DRIVING.has(method)) byPerson = true;
  else if (!LOOKING.has(method)) {
    byPerson = false;
    choosing = null;
  }
  const params =
    m.params && typeof m.params === "object" ? /** @type {Record<string, unknown>} */ (m.params) : {};
  try {
    send({ jsonrpc: "2.0", id, result: await fn(params) });
  } catch (e) {
    const err = /** @type {Error & { code?: string }} */ (e);
    // Playwright's messages name selectors and call logs, never page content or typed values.
    const reason = err.code ?? (err.name === "TimeoutError" ? "timeout" : "failed");
    const message = err.code ? err.message : (err.message ?? "").split("\n")[0]?.slice(0, 300);
    send({ jsonrpc: "2.0", id, error: { code: -32000, message, data: { reason } } });
  }
}

process.stderr.write("browser ready\n");
