/**
 * The orders this browser follows (ADR-0169): how one is checked, and what the sites chosen here say of it. The same
 * rules as `crates/computer` (order.rs, pages.rs, rights.rs), which the instance uses to know when it asks:
 * `contracts/browser-orders.json` holds the cases both are tested with. What is decided here is what counts.
 */
import { nobleCrypto } from "@bragnan/client";

/** When a site asks: here, each request; in Bragnan, each request; or not, to read. */
export type Ask = "here" | "app" | "never";

/** A site the person allowed: `example.com`, without `www.`; a site inside it is another one. */
export interface Site {
  name: string;
  /** Also press, write and choose in its pages. */
  write: boolean;
  ask: Ask;
}

export type PageAct =
  | { act: "press"; item: number; name: string }
  | { act: "fill"; item: number; name: string; text: string; send?: boolean }
  | { act: "choose"; item: number; name: string; choice: string }
  | { act: "scroll"; up?: boolean }
  | { act: "back" };

export type What =
  | { do: "tabs" }
  | { do: "open"; address: string }
  | { do: "page"; site: string; tab: number; part?: number }
  | { do: "use"; site: string; tab: number; act: PageAct };

export interface Order {
  protocol: string;
  computer: string;
  number: number;
  ends: string;
  approved: boolean;
  request: string;
  outside: boolean;
  what: What;
}

export interface Signed {
  document: string;
  signature: string;
  number: number;
}

export type Invalid = "signature" | "unknown" | "other_computer" | "ended" | "again";
export type Decision = "go" | "ask_here" | "unapproved" | "refused";

const PROTOCOL = "bragnan-computer/1";
/** The longest life of an order. */
const LASTS = 2 * 60_000;
/** How long an acceptance holds for the request it was given to. */
export const HOLDS = 15 * 60_000;
const LONGEST = 4096;
const NAMED = 400;
const WRITTEN = 5000;

const bytes = (text: string) => new TextEncoder().encode(text);

function fromBase64Url(text: string): Uint8Array<ArrayBuffer> {
  const raw = atob(text.replace(/-/g, "+").replace(/_/g, "/"));
  return Uint8Array.from(raw, (c) => c.charCodeAt(0));
}

/** Whether this can be the name of a site: a host in small letters, without `www.`, with its port if it needs one. */
export function isSite(name: string): boolean {
  const [host = "", port, more] = name.split(":");
  return (
    name.length <= 260 &&
    more === undefined &&
    /^[a-z0-9.-]+$/.test(host) &&
    !/^[.-]|[.-]$|\.\.|^www\./.test(host) &&
    (port === undefined || (/^[1-9][0-9]{0,4}$/.test(port) && Number(port) <= 65_535))
  );
}

/** The site of an address, or null for what is not a page of the web that can be allowed. */
export function siteOf(address: string): string | null {
  if (address.length > LONGEST || !/^[\x21-\x7e]+$/.test(address)) return null;
  const said = /^https?:\/\/([^/?#\\]*)/.exec(address)?.[1];
  if (said === undefined || said.includes("@")) return null;
  const usual = address.startsWith("https") ? /:443$/ : /:80$/;
  const host = said
    .toLowerCase()
    .replace(/^www\./, "")
    .replace(usual, "");
  return isSite(host) ? host : null;
}

function record(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

/** Exactly these fields, `optional` ones apart: an order that says more than what is understood is not followed. */
function only(v: Record<string, unknown>, needed: string[], optional: string[] = []): boolean {
  return (
    needed.every((k) => k in v) && Object.keys(v).every((k) => needed.includes(k) || optional.includes(k))
  );
}

const natural = (v: unknown): v is number => Number.isSafeInteger(v) && (v as number) >= 0;
const flag = (v: unknown) => v === undefined || typeof v === "boolean";
/** On one line: a new line in a name would look like another one. */
const oneLine = (v: unknown): v is string =>
  typeof v === "string" && bytes(v).length <= NAMED && !/\p{Cc}/u.test(v);

function readAct(v: unknown): PageAct | null {
  if (!record(v)) return null;
  const on = () => natural(v.item) && oneLine(v.name);
  const rules: Record<string, () => boolean> = {
    press: () => only(v, ["act", "item", "name"]) && on(),
    fill: () =>
      only(v, ["act", "item", "name", "text"], ["send"]) &&
      on() &&
      flag(v.send) &&
      typeof v.text === "string" &&
      [...v.text].length <= WRITTEN &&
      !/\p{Cc}/u.test(v.text.replaceAll("\n", "")),
    choose: () => only(v, ["act", "item", "name", "choice"]) && on() && oneLine(v.choice) && v.choice !== "",
    scroll: () => only(v, ["act"], ["up"]) && flag(v.up),
    back: () => only(v, ["act"]),
  };
  // Of its own: every object of JavaScript also has a "constructor".
  return Object.hasOwn(rules, String(v.act)) && rules[String(v.act)]?.() ? (v as unknown as PageAct) : null;
}

function readWhat(v: unknown): What | null {
  if (!record(v)) return null;
  const at = () => typeof v.site === "string" && isSite(v.site) && natural(v.tab);
  const rules: Record<string, () => boolean> = {
    tabs: () => only(v, ["do"]),
    open: () => only(v, ["do", "address"]) && typeof v.address === "string" && siteOf(v.address) !== null,
    page: () => only(v, ["do", "site", "tab"], ["part"]) && at() && (v.part === undefined || natural(v.part)),
    use: () => only(v, ["do", "site", "tab", "act"]) && at() && readAct(v.act) !== null,
  };
  return Object.hasOwn(rules, String(v.do)) && rules[String(v.do)]?.() ? (v as unknown as What) : null;
}

/** The instance this browser obeys, what it calls it, and the number of the last order. */
export interface Known {
  /** The raw Ed25519 key, in Base64: pinned when this browser was paired. */
  key: string;
  computer: string;
  last: number;
}

async function signedBy(signed: Signed, key: string): Promise<boolean> {
  try {
    const [k, s] = [fromBase64Url(key), fromBase64Url(signed.signature)];
    return await nobleCrypto.verifyEd25519(k, s, bytes(signed.document));
  } catch {
    return false;
  }
}

/** Reads an order: signed by that key, for this browser, now, for the first time. */
export async function readOrder(signed: Signed, known: Known, now: number): Promise<Order | Invalid> {
  if (!(await signedBy(signed, known.key))) return "signature";
  let o: unknown;
  try {
    o = JSON.parse(signed.document);
  } catch {
    return "unknown";
  }
  const fields = ["protocol", "computer", "number", "ends", "approved", "request", "outside", "what"];
  if (!record(o) || !only(o, fields) || o.protocol !== PROTOCOL) return "unknown";
  if (o.computer !== known.computer) return "other_computer";
  if (!natural(o.number) || typeof o.approved !== "boolean" || typeof o.outside !== "boolean")
    return "unknown";
  if (typeof o.request !== "string" || typeof o.ends !== "string" || !readWhat(o.what)) return "unknown";
  const left = Date.parse(o.ends) - now;
  // One that would live longer than any order is not one either.
  if (!(left > 0 && left <= LASTS + 60_000)) return "ended";
  if (o.number <= known.last) return "again";
  return o as unknown as Order;
}

/** The site of a page it is about. */
export function siteIn(what: What): string | null {
  if (what.do === "open") return siteOf(what.address);
  return what.do === "tabs" ? null : what.site;
}

/** What the sites chosen here say of an order, before anything is touched. */
export function decide(sites: Site[], o: Pick<Order, "what" | "approved" | "outside">): Decision {
  if (o.what.do === "tabs") return sites.length > 0 ? "go" : "refused";
  const name = siteIn(o.what);
  const site = sites.find((s) => s.name === name);
  if (!site || (o.what.do === "use" && !site.write)) return "refused";
  if (site.ask === "here") return "ask_here";
  // What is done in the person's name is always asked. Opening an address tells it to its site: a page could have
  // asked for that, once one was read.
  const asks = site.ask === "app" || o.what.do === "use" || (o.what.do === "open" && o.outside);
  return asks && !o.approved ? "unapproved" : "go";
}

/** What was accepted, and until when it holds. */
export interface Accepted {
  request: string;
  what: What;
  until: number;
}

/** Whether the acceptance of one order is one of another: for the same request and the same site, never for more. */
export function covers(a: Accepted, o: Pick<Order, "what" | "request">, now: number): boolean {
  if (a.request !== o.request || now >= a.until || siteIn(a.what) === null) return false;
  if (siteIn(a.what) !== siteIn(o.what)) return false;
  const allows = { tabs: [], page: ["page"], open: ["page", "open"], use: ["page", "open", "use"] }[
    a.what.do
  ];
  return (allows as string[]).includes(o.what.do);
}

/** What the journal of this browser says it was about: never what was written. */
export function about(what: What): string {
  if (what.do === "tabs") return "";
  if (what.do === "open") return what.address;
  if (what.do === "use" && "name" in what.act && what.act.name) return `${what.site} · ${what.act.name}`;
  return what.site;
}

/** One word for what was done, that the window has a text for. */
export function kind(what: What): "tabs" | "open" | "page" | PageAct["act"] {
  return what.do === "use" ? what.act.act : what.do;
}
