/**
 * Bragnan in this browser (ADR-0169): what the person chose here, the connection that waits for orders, and what is
 * done with each one. One order at a time. Nothing the instance sends changes what is allowed: only the window of the
 * extension does.
 */
import { browser } from "wxt/browser";
import { Instances, Session, SignedOut, SseParser, type Instance, type Tokens } from "@bragnan/client";
import { actInPage, markPage, readPage, type Refused, type Seen } from "./inPage";
import {
  about,
  covers,
  decide,
  HOLDS,
  kind,
  readOrder,
  siteIn,
  siteOf,
  type Accepted,
  type Order,
  type Signed,
  type Site,
  type What,
} from "./orders";
import { extensionStore } from "./storage";
import { inTurn } from "./inTurn";

/** The texts of the mark, in the person's language: the window of the extension writes them here. */
export interface Words {
  using: string;
  stop: string;
  rtl: boolean;
}

/** One line of the journal of this browser. */
export interface Line {
  at: number;
  /** What was done, in one word, and on what. */
  kind: ReturnType<typeof kind>;
  about: string;
  how: string;
}

export interface Hands {
  instance: Instance;
  /** The key that signs the orders, pinned when it was connected. */
  key: string;
  computer: string;
  sites: Site[];
  paused: boolean;
  /** The number of the last order, kept before it is followed. */
  last: number;
  words: Words;
  journal: Line[];
}

/** A question in the window of the extension. */
export interface Question {
  id: string;
  site: string;
  what: What;
}

export type Message =
  | { bragnan: "changed" }
  | { bragnan: "stop" }
  | { bragnan: "disconnect" }
  | { bragnan: "answer"; id: string; yes: boolean };

const STATE = "bragnan.hands";
const QUESTION = "bragnan.question";
/** The most lines of the journal. */
const LINES = 200;
/** What is told of a page at once. */
const PART = 20_000;
const ITEMS = 250;
/** How long a page may take to load, and how long the person has to answer. */
const LOADS = 15_000;
const ANSWERS = 5 * 60_000;
/** How long the instance may take to hear what is allowed here. */
const TELLS = 20_000;
/** The mark goes away this long after the last thing done. */
const MARKED = 60_000;

/** The session of this browser as a computer: it opens nothing else, and is kept apart from the person's own. */
export const handsTokens = new Instances({
  get: (key) => extensionStore.get(`hands.${key}`),
  set: (key, value) => extensionStore.set(`hands.${key}`, value),
  remove: (key) => extensionStore.remove(`hands.${key}`),
});

export async function hands(): Promise<Hands | null> {
  return ((await browser.storage.local.get(STATE))[STATE] as Hands | undefined) ?? null;
}

/** Changes are made one after the other: two at once would lose one. */
const writing = inTurn();
export function change(how: (h: Hands) => Hands): Promise<Hands | null> {
  return writing(async () => {
    const now = await hands();
    if (!now) return null;
    const then = how(now);
    await browser.storage.local.set({ [STATE]: then });
    return then;
  });
}

export async function begin(h: Hands, tokens: Tokens): Promise<void> {
  await handsTokens.saveTokens(h.instance.id, tokens);
  await browser.storage.local.set({ [STATE]: h });
}

/** Forgets the connection here. The sites that the browser let the extension reach are given back. */
export async function forget(): Promise<void> {
  const h = await hands();
  if (!h) return;
  await handsTokens.clearTokens(h.instance.id);
  await browser.storage.local.remove(STATE);
  const instance = new URL(h.instance.url).hostname;
  for (const s of h.sites) await giveBack(s.name, instance);
}

/** The instance itself may be one of the sites: the extension still needs to reach it. */
export async function giveBack(site: string, instance: string): Promise<void> {
  if (site.split(":")[0] === instance.replace(/^www\./, "")) return;
  await browser.permissions.remove({ origins: patterns(site) }).catch(() => false);
}

/** What the browser is asked for a site: its pages, with and without `www.`. A pattern has no port. */
export function patterns(site: string): string[] {
  const [host = site, port] = site.split(":");
  const names = /^[\d.]+$/.test(host) || !host.includes(".") ? [host] : [host, `www.${host}`];
  // Without a certificate only on this very computer, or where a port says that it is not the usual web.
  const own = /^(localhost|127\.[\d.]+)$/.test(host);
  return (own ? ["http"] : port ? ["http", "https"] : ["https"]).flatMap((s) =>
    names.map((n) => `${s}://${n}/*`),
  );
}

export async function question(): Promise<Question | null> {
  return ((await browser.storage.session.get(QUESTION))[QUESTION] as Question | undefined) ?? null;
}

export function browserName(ua = navigator.userAgent): string {
  const known = [/(Firefox)\/(\d+)/, /(Edg)\/(\d+)/, /(OPR)\/(\d+)/, /(Chrome)\/(\d+)/];
  const found = known.map((k) => k.exec(ua)).find(Boolean);
  if (!found?.[1]) return "";
  const names: Record<string, string> = { Edg: "Edge", OPR: "Opera" };
  return `${names[found[1]] ?? found[1]} ${found[2]}`;
}

// ── In the background ───────────────────────────────────────────────────────

type Outcome =
  | { outcome: "done"; result: Record<string, unknown> }
  | { outcome: "failed"; why: { code: string; said?: string } }
  | { outcome: "invalid"; why: string }
  | { outcome: "not_allowed" | "unapproved" | "declined" | "paused" | "let_go" | "trouble" };

const failed = (code: string): Outcome => ({ outcome: "failed", why: { code } });
const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/** The order at work, and what stops it: the person here, or whoever waited for it. */
class Work {
  private readonly stopper = new AbortController();
  constructor(readonly number: number) {}
  stop(why: "stopped" | "let_go") {
    if (!this.stopped) this.stopper.abort(why);
  }
  get stopped(): "stopped" | "let_go" | null {
    return this.stopper.signal.aborted ? (this.stopper.signal.reason as "stopped" | "let_go") : null;
  }
  whenStopped(then: () => void) {
    this.stopper.signal.addEventListener("abort", then, { once: true });
  }
}

let connection: AbortController | null = null;
let work: Work | null = null;
let accepted: Accepted | null = null;

/** One session for each connection: two at once would use the same refresh token twice. */
let session: Session | null = null;
function sessionOf(h: Hands): Session {
  if (session?.instance.id !== h.instance.id || session.instance.url !== h.instance.url) {
    session = new Session(h.instance, handsTokens, fetch.bind(globalThis), () => void forget());
  }
  return session;
}

function send(
  h: Hands,
  method: string,
  path: string,
  body?: unknown,
  signal?: AbortSignal,
): Promise<Response> {
  return sessionOf(h).fetch(`${h.instance.url}/api/v1/computer${path}`, {
    method,
    signal,
    headers: { "content-type": "application/json" },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });
}

/**
 * Tells the instance what is allowed here now. One at a time, each with what is chosen when it leaves: two at once could
 * arrive in the other order, and the instance would keep the older choice.
 */
const telling = inTurn();
function tell(starts: boolean): Promise<Response | null> {
  return telling(async () => {
    const h = await hands();
    if (!h) return null;
    const now = {
      system: "browser",
      version: browserName(),
      rights: { folders: [], programs: [], sites: h.sites },
      paused: h.paused,
      starts,
    };
    // One that never ends would hold back every choice after it.
    return send(h, "PUT", "", now, AbortSignal.timeout(TELLS));
  });
}

/** Opens the connection unless there is one. Called when the browser starts, each minute, and at each change. */
export async function connect(): Promise<void> {
  if (connection || !(await hands())) return;
  const mine = new AbortController();
  connection = mine;
  // The browser puts the background to sleep when it does nothing for half a minute: a call keeps it awake.
  const awake = setInterval(() => void browser.runtime.getPlatformInfo(), 20_000);
  try {
    await listen(mine.signal);
  } catch (e) {
    if (e instanceof SignedOut) await forget();
    // Offline, or the instance starts again: the alarm of each minute tries once more.
  } finally {
    clearInterval(awake);
    connection = null;
  }
}

async function listen(signal: AbortSignal): Promise<void> {
  let starts = true;
  while (!signal.aborted) {
    const h = await hands();
    if (!h || !(await tell(starts && !work))?.ok) return;
    starts = false;
    const r = await sessionOf(h).fetch(`${h.instance.url}/api/v1/computer/orders`, {
      headers: { accept: "text/event-stream" },
      signal,
    });
    if (!r.ok || !r.body) return;
    const reader = r.body.getReader();
    const decoder = new TextDecoder();
    const parser = new SseParser();
    const began = Date.now();
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      for (const e of parser.push(decoder.decode(value, { stream: true }))) {
        const data = JSON.parse(e.data) as Signed;
        if (e.event === "let_go" && work?.number === data.number) work.stop("let_go");
        if (e.event === "order") void take(data);
      }
    }
    // The instance ends it after ten minutes, and it opens again at once. One that ends sooner waits for the alarm.
    if (Date.now() - began < 60_000) return;
  }
}

/** Tells the instance what was changed here. */
export async function changed(): Promise<void> {
  const h = await hands();
  if (!h) return;
  if (h.paused) stop();
  if (!connection) {
    void connect();
    return;
  }
  // Untold, the instance would go on showing the older choice until the connection opens again: three tries.
  for (const wait of [0, 1000, 4000]) {
    await sleep(wait);
    const r = await tell(false).catch(() => undefined);
    if (r === null || (r && r.status < 500)) return;
  }
}

/** What is at work stops, and what was accepted is not any more. */
export function stop(): void {
  accepted = null;
  work?.stop("stopped");
}

export async function disconnect(): Promise<void> {
  const h = await hands();
  if (!h) return;
  stop();
  await send(h, "DELETE", "").catch(() => undefined);
  await forget();
  session = null;
  connection?.abort();
}

let before: Promise<void> = Promise.resolve();
/** The instance gives one at a time; this keeps it true if it did not. */
function take(signed: Signed): Promise<void> {
  before = before.then(() => followed(signed)).catch(() => undefined);
  return before;
}

async function followed(signed: Signed): Promise<void> {
  const now = new Work(signed.number);
  work = now;
  let how: Outcome;
  try {
    how = await follow(signed, now);
  } catch {
    how = { outcome: "trouble" };
  }
  work = null;
  const h = await hands();
  if (!h) return;
  // Without the answer, the instance says that it does not know: three tries, then it is left so.
  for (const wait of [0, 1000, 4000]) {
    await sleep(wait);
    const r = await send(h, "POST", "/answers", { number: signed.number, ...how }).catch(() => null);
    if (r && r.status < 500) return;
  }
}

async function follow(signed: Signed, now: Work): Promise<Outcome> {
  const h = await hands();
  if (!h) return { outcome: "not_allowed" };
  const order = await readOrder(signed, h, Date.now());
  if (typeof order === "string") return { outcome: "invalid", why: order };
  // Kept before anything is done: the same order never works twice, whatever happens.
  await change((x) => ({ ...x, last: order.number }));
  const how = await judged(h, order, now);
  const word = how.outcome === "failed" ? how.why.code : how.outcome;
  await change((x) => ({
    ...x,
    journal: [
      { at: Date.now(), kind: kind(order.what), about: about(order.what), how: word },
      ...x.journal,
    ].slice(0, LINES),
  }));
  return how;
}

async function judged(h: Hands, order: Order, now: Work): Promise<Outcome> {
  if (h.paused) return { outcome: "paused" };
  const said = decide(h.sites, order);
  if (said === "refused") return { outcome: "not_allowed" };
  const held = accepted !== null && covers(accepted, order, Date.now());
  if (said === "unapproved" && !held) return { outcome: "unapproved" };
  if (said === "ask_here" && !held) {
    const yes = await ask(order, now);
    if (now.stopped === "let_go") return { outcome: "let_go" };
    if (!yes) return { outcome: "declined" };
  }
  if (!held && (said === "ask_here" || order.approved)) {
    accepted = { request: order.request, what: order.what, until: Date.now() + HOLDS };
  }
  // What was allowed may have changed while the person answered.
  const latest = await hands();
  if (!latest || latest.paused) return { outcome: "paused" };
  if (decide(latest.sites, order) === "refused") return { outcome: "not_allowed" };
  if (now.stopped) return now.stopped === "let_go" ? { outcome: "let_go" } : failed("stopped");
  return done(latest, order.what, now);
}

/** Asks in a window of the extension. Closing it is a no. */
async function ask(order: Order, now: Work): Promise<boolean> {
  const id = crypto.randomUUID();
  const asked: Question = { id, site: siteIn(order.what) ?? "", what: order.what };
  await browser.storage.session.set({ [QUESTION]: asked });
  const url = browser.runtime.getURL("/popup.html?ask=1");
  const opened = await browser.windows.create({ url, type: "popup", width: 440, height: 520 });
  try {
    return await new Promise<boolean>((answer) => {
      const end = (yes: boolean) => {
        clearTimeout(timer);
        browser.runtime.onMessage.removeListener(heard);
        browser.windows.onRemoved.removeListener(closed);
        answer(yes);
      };
      const heard = (m: Message, from: { url?: string }) => {
        // Only the window of the extension answers, never what runs in a page.
        if (m.bragnan !== "answer" || m.id !== id || !from.url?.startsWith(browser.runtime.getURL("/")))
          return;
        end(m.yes);
      };
      const closed = (window: number) => {
        if (window === opened?.id) end(false);
      };
      const timer = setTimeout(() => end(false), ANSWERS);
      browser.runtime.onMessage.addListener(heard);
      browser.windows.onRemoved.addListener(closed);
      now.whenStopped(() => end(false));
      if (now.stopped) end(false);
    });
  } finally {
    await browser.storage.session.remove(QUESTION);
    if (opened?.id !== undefined) await browser.windows.remove(opened.id).catch(() => undefined);
  }
}

async function done(h: Hands, what: What, now: Work): Promise<Outcome> {
  if (what.do === "tabs") return { outcome: "done", result: { kind: "tabs", tabs: await tabs(h) } };
  if (what.do === "open") {
    const tab = await browser.tabs.create({ url: what.address, active: false });
    if (tab.id === undefined) return failed("gone");
    await loaded(tab.id, now);
    return page(h, tab.id, siteOf(what.address) ?? "", 1);
  }
  const there = await siteOfTab(what.tab);
  if (there === undefined) return failed("gone");
  if (there !== what.site) return failed("away");
  if (what.do === "page") return page(h, what.tab, what.site, what.part || 1);
  await mark(h, what.tab);
  const refused = await inPage(what.tab, actInPage, [what.act]);
  if (refused === undefined) return failed("unreadable");
  if (refused) return outcomeOf(refused);
  // Time for the page to begin what it does, going to another one included.
  await sleep(500);
  await loaded(what.tab, now);
  return page(h, what.tab, what.site, 1);
}

function outcomeOf(why: Refused): Outcome {
  return why === "system"
    ? { outcome: "failed", why: { code: "system", said: "this cannot be done in a page" } }
    : failed(why);
}

/** Runs a function in the page. Undefined when the browser does not let it. */
async function inPage<A extends unknown[], R>(
  tab: number,
  func: (...args: A) => R,
  args: A,
): Promise<R | undefined> {
  try {
    const [ran] = await browser.scripting.executeScript({ target: { tabId: tab }, func, args });
    return ran?.result as R | undefined;
  } catch {
    return undefined;
  }
}

/** The tabs of an allowed site. The browser hides the address of the others from the extension. */
async function tabs(h: Hands) {
  const open = await browser.tabs.query({});
  return open.flatMap((t) => {
    const name = t.url ? siteOf(t.url) : null;
    const site = h.sites.find((s) => s.name === name);
    if (!site || t.id === undefined || t.incognito) return [];
    // What a title says is already a page that was read: not told of a site that asks.
    const more = site.ask === "never" ? { title: t.title ?? "", address: t.url } : {};
    return [{ tab: t.id, site: site.name, front: t.active, ...more }];
  });
}

/** The site a tab shows: null for one that cannot be allowed, undefined when there is no such tab. */
async function siteOfTab(id: number): Promise<string | null | undefined> {
  const tab = await browser.tabs.get(id).catch(() => undefined);
  if (!tab || tab.incognito) return undefined;
  return tab.url ? siteOf(tab.url) : null;
}

/** Waits until the page is there, or long enough. */
async function loaded(id: number, now: Work): Promise<void> {
  const end = Date.now() + LOADS;
  while (Date.now() < end && !now.stopped) {
    const tab = await browser.tabs.get(id).catch(() => undefined);
    if (!tab || (tab.status === "complete" && tab.url !== "about:blank")) return;
    await sleep(150);
  }
}

async function mark(h: Hands, tab: number): Promise<void> {
  await inPage(tab, markPage, [h.words, MARKED]);
}

async function page(h: Hands, tab: number, wanted: string, part: number): Promise<Outcome> {
  const site = await siteOfTab(tab);
  if (site === undefined) return failed("gone");
  if (site !== wanted) {
    // Named when it is allowed too: it is read with an order of its own.
    const known = h.sites.some((s) => s.name === site) ? site : "";
    return { outcome: "done", result: { kind: "page", tab, site: known, left: true } };
  }
  const seen: Seen | undefined = await inPage(tab, readPage, [ITEMS]);
  if (!seen) return failed("unreadable");
  // The tab may have gone to another site since it was looked at: what was read there is told to nobody.
  if (siteOf(seen.address) !== site) return failed("away");
  await mark(h, tab);
  return {
    outcome: "done",
    result: {
      kind: "page",
      tab,
      site,
      address: seen.address,
      title: seen.title,
      text: seen.text.slice((part - 1) * PART, part * PART),
      part,
      parts: Math.max(1, Math.ceil(seen.text.length / PART)),
      items: part === 1 ? seen.items : [],
      more: seen.more,
    },
  };
}
