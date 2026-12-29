// @ts-check
// Sample two-step key in a comment. cspell:ignore jbsw ehpk
// What the driver accepts and what it gives back, without a browser: addresses, element targets,
// keys, redaction and size limits (ADR-0028).
import { createHash } from "node:crypto";
import { BlockList, isIP } from "node:net";

/** Longest page text or accessibility tree given back, in characters. */
export const MAX_READ = 40_000;
/** Largest screenshot or download carried in one answer (messages are at most 4 MB, base64). */
export const MAX_BYTES = 2_900_000;
/** Tabs open at once. */
export const MAX_TABS = 5;
/** Longest text typed into a field. */
export const MAX_FILL = 10_000;

/** @param {string} message @param {string} code */
export function refusal(message, code) {
  const e = /** @type {Error & { code: string }} */ (new Error(message));
  e.code = code;
  return e;
}

/**
 * An address the browser may open: http or https only, without credentials in it.
 * @param {unknown} raw
 * @returns {string}
 */
export function checkUrl(raw) {
  if (typeof raw !== "string" || raw.length === 0 || raw.length > 4096) {
    throw refusal("An address is required.", "invalid_url");
  }
  let url;
  try {
    url = new URL(raw);
  } catch {
    throw refusal("This is not an address.", "invalid_url");
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") {
    throw refusal("Only http and https addresses can be opened.", "invalid_url");
  }
  if (url.username || url.password) {
    throw refusal("Addresses with a user name or password are refused.", "invalid_url");
  }
  return url.href;
}

/** Everything that is not an address of the internet, for a browser that no filter of ours stands before (ADR-0154). */
const INSIDE = new BlockList();
for (const [net, bits] of /** @type {[string, number][]} */ ([
  ["0.0.0.0", 8],
  ["10.0.0.0", 8],
  ["100.64.0.0", 10],
  ["127.0.0.0", 8],
  ["169.254.0.0", 16],
  ["172.16.0.0", 12],
  ["192.0.0.0", 24],
  ["192.168.0.0", 16],
  ["198.18.0.0", 15],
  ["224.0.0.0", 3],
]))
  INSIDE.addSubnet(net, bits, "ipv4");
const INTERNET6 = new BlockList();
INTERNET6.addSubnet("2000::", 3, "ipv6");

/**
 * Whether Chrome itself kept a page that is not encrypted: it does in its private windows, where one's own browser
 * opens everything (ADR-0154). @param {string} url @param {string} said
 */
export function refusedInClear(url, said) {
  return url.startsWith("http:") && said.includes("ERR_BLOCKED_BY_CLIENT");
}

/** Whether an address belongs to a home, an office or the computer itself. @param {string} ip */
export function isInside(ip) {
  const bare = ip.replace(/^\[|\]$/g, "");
  const kind = isIP(bare);
  if (kind === 4) return INSIDE.check(bare, "ipv4");
  // An IPv4 address written as an IPv6 one is not of the internet either: nobody has to write it so.
  return kind !== 6 || !INTERNET6.check(bare, "ipv6");
}

/** The lists of sites the server gives, each of which has to allow one. @param {string | undefined} raw */
export function siteLists(raw) {
  return (raw ?? "").split("|").map((list) => list.split(",").filter(Boolean));
}

/**
 * Why somebody's own browser may not go there: `null` when it may.
 * @param {string} raw @param {string[][]} lists @returns {"private_network" | "site_not_allowed" | null}
 */
export function keptFrom(raw, lists) {
  const host = new URL(raw).hostname.toLowerCase().replace(/\.$/, "");
  const bare = host.replace(/^\[|\]$/g, "");
  // A name without a dot is one of the network it is on, as are those kept for that.
  const local = !host.includes(".") || /\.(localhost|local|lan|internal|home|corp|arpa)$/.test(host);
  if (isIP(bare) ? isInside(bare) : local) return "private_network";
  const named = (/** @type {string} */ s) =>
    s === "*" || s === host || (s.startsWith("*.") && host.endsWith(s.slice(1)));
  return lists.every((list) => list.some(named)) ? null : "site_not_allowed";
}

/** ARIA roles Playwright can look up (lower-case words). */
const ROLE = /^[a-z]{2,20}$/;

/**
 * An element to act on: a role and an accessible name, or visible text; `nth` picks among several.
 * @param {Record<string, unknown>} p
 * @returns {{ role?: string, name?: string, text?: string, exact: boolean, nth?: number }}
 */
export function checkTarget(p) {
  const role = p.role;
  const name = p.name;
  const text = p.text;
  const nth = p.nth;
  if (role !== undefined && (typeof role !== "string" || !ROLE.test(role))) {
    throw refusal("The role is not a valid ARIA role.", "invalid_target");
  }
  for (const v of [name, text]) {
    if (v !== undefined && (typeof v !== "string" || v.length === 0 || v.length > 500)) {
      throw refusal("Names and texts have 1 to 500 characters.", "invalid_target");
    }
  }
  if (role === undefined && text === undefined) {
    throw refusal("Give a role (with a name) or a text.", "invalid_target");
  }
  if (role !== undefined && text !== undefined) {
    throw refusal("Give a role or a text, not both.", "invalid_target");
  }
  if (
    nth !== undefined &&
    (!Number.isInteger(nth) || /** @type {number} */ (nth) < 0 || /** @type {number} */ (nth) > 100)
  ) {
    throw refusal("nth is a number from 0 to 100.", "invalid_target");
  }
  return {
    role: /** @type {string | undefined} */ (role),
    name: /** @type {string | undefined} */ (name),
    text: /** @type {string | undefined} */ (text),
    exact: p.exact === true,
    nth: /** @type {number | undefined} */ (nth),
  };
}

/** Keys and combinations such as `Enter`, `Tab`, `Control+a`, `ArrowDown`. */
const KEY =
  /^(?:(?:Control|Shift|Alt|Meta)\+){0,3}(?:[A-Za-z0-9]|F[1-9]|F1[0-2]|Enter|Tab|Escape|Backspace|Delete|Space|Home|End|PageUp|PageDown|ArrowUp|ArrowDown|ArrowLeft|ArrowRight)$/;

/** @param {unknown} key */
export function checkKey(key) {
  if (typeof key !== "string" || !KEY.test(key)) {
    throw refusal("This key is not supported.", "invalid_key");
  }
  return key;
}

/**
 * Replaces secrets (what password fields hold) wherever they appear in `text`.
 * @param {string} text
 * @param {string[]} secrets
 */
export function redact(text, secrets) {
  let out = text;
  for (const s of [...secrets].sort((a, b) => b.length - a.length)) {
    if (s.length > 0) out = out.split(s).join("[hidden]");
  }
  return out;
}

// Two-step keys shown during a sign-up (ADR-0042): an `otpauth://` address, or a base32 key
// written out for typing by hand, often in groups ("JBSW Y3DP EHPK 3PXP").
const OTPAUTH = /otpauth:\/\/[^\s"'<>]+/gi;
// Read once from end to end: a separator is never a letter of a group, so there is one way only to cut a text. A page
// chooses what is searched here, and one with a long run of letters must not keep the driver busy for ever.
const KEY_RUN = /(?<![A-Za-z0-9])[A-Za-z2-7]+(?:[ -][A-Za-z2-7]+)*(?![A-Za-z0-9])/g;

/**
 * Whether a run of base32 characters looks like a two-step key rather than words: 16 to 128
 * characters in one case, at least one digit, and groups of one size when it is split.
 * @param {string} run
 */
function looksLikeKey(run) {
  const groups = run.split(/[ -]/);
  const key = groups.join("");
  if (key.length < 16 || key.length > 128 || !/[2-7]/.test(key)) return false;
  if (key !== key.toUpperCase() && key !== key.toLowerCase()) return false;
  if (groups.length > 1) {
    const size = /** @type {string} */ (groups[0]).length;
    if (size < 3 || groups.slice(0, -1).some((g) => g.length !== size)) return false;
    if (/** @type {string} */ (groups.at(-1)).length > size) return false;
  }
  return true;
}

/** Longest key there is, in groups of three. */
const MAX_GROUPS = 43;

/**
 * The keys of a run, which may be a whole sentence with one in it: the run itself, one of its words, or
 * groups of one size and one case, of which every third one at least has a digit (words rarely do).
 * @param {string} run @returns {string[]}
 */
function keysOf(run) {
  if (run.length < 16) return [];
  if (looksLikeKey(run)) return [run];
  const words = run.split(/[ -]/);
  /** Where each word starts. @type {number[]} */
  const at = [];
  for (let i = 0, from = 0; i < words.length; from += /** @type {string} */ (words[i]).length + 1, i += 1)
    at.push(from);
  const word = (/** @type {number} */ i) => words[i] ?? "";
  const cut = (/** @type {number} */ i, /** @type {number} */ end) =>
    run.slice(at[i], /** @type {number} */ (at[end - 1]) + word(end - 1).length);
  const found = [];
  for (let i = 0; i < words.length;) {
    const sameCase = word(i) === word(i).toUpperCase() ? /^[A-Z2-7]+$/ : /^[a-z2-7]+$/;
    let end = i + 1;
    while (end - i < MAX_GROUPS && word(end).length === word(i).length && sameCase.test(word(end))) end += 1;
    const digits = words.slice(i, end).filter((w) => /[2-7]/.test(w)).length;
    if (digits * 3 >= end - i) {
      // The last group of a key may be shorter; the word after a key is not always one of its groups.
      const short = word(end).length < word(i).length && sameCase.test(word(end)) && end - i > 1;
      const key = [...(short ? [cut(i, end + 1)] : []), cut(i, end)].find(looksLikeKey);
      if (key) found.push(key);
    }
    i = end;
  }
  return found;
}

/**
 * The two-step keys in `text`: `otpauth://` addresses and written-out base32 keys.
 * @param {string} text
 * @returns {string[]}
 */
export function twoFactorKeys(text) {
  const found = [...text.matchAll(OTPAUTH)].map((m) => m[0]);
  for (const m of text.replace(OTPAUTH, " ").matchAll(KEY_RUN)) found.push(...keysOf(m[0]));
  return found;
}

/**
 * Hides two-step keys from what the model reads; the browser saves them to the vault instead.
 * @param {string} text
 */
export function maskKeys(text) {
  return text
    .replace(OTPAUTH, "[two-step key]")
    .replace(KEY_RUN, (run) => keysOf(run).reduce((r, key) => r.replace(key, "[two-step key]"), run));
}

/** For screenshots: elements whose text may hold a key. Sentences do too ("that this will take"). */
export const KEY_TEXT =
  /otpauth:\/\/|(?<![A-Za-z0-9])(?:[A-Z2-7]{4}[ -]?){4,}|(?<![A-Za-z0-9])(?:[a-z2-7]{4}[ -]?){4,}/;
const CAPITALS = /(?<![A-Za-z0-9])(?:[A-Z2-7]{4}[ -]?){4,}(?![A-Za-z0-9])/;

/**
 * Whether one of these is really a key, to cover it: as in what is read, and one in capitals without any
 * digit too, since a picture is seen by more than the model.
 * @param {string} text
 */
export function showsKey(text) {
  return CAPITALS.test(text) || twoFactorKeys(text).length > 0;
}

/**
 * Cuts long text, saying so.
 * @param {string} text
 * @param {number} [max]
 */
export function bounded(text, max = MAX_READ) {
  if (text.length <= max) return { text, truncated: false };
  return { text: text.slice(0, max), truncated: true };
}

/**
 * A file name safe to show and store: no folders, no control characters, at most 200 characters.
 * @param {string} name
 */
export function fileName(name) {
  const base = name.split(/[\\/]/).pop() ?? "";
  // eslint-disable-next-line no-control-regex
  const clean = base
    .replace(/[\u0000-\u001f\u007f]/g, "")
    .trim()
    .slice(0, 200);
  return clean.length > 0 && clean !== "." && clean !== ".." ? clean : "download";
}

/** The longest text typed or pasted at once. */
export const MAX_TYPED = 20_000;

/**
 * A live-view input (BR-002): a click, a move or a wheel turn at viewport coordinates, a key, or
 * text typed as is.
 * @param {Record<string, unknown>} p
 * @returns {{ kind: "click", x: number, y: number, count: number } | { kind: "move", x: number, y: number } | { kind: "wheel", x: number, y: number, delta: number } | { kind: "key", key: string } | { kind: "text", text: string }}
 */
export function checkInput(p) {
  const at = () => {
    const x = p.x;
    const y = p.y;
    if (typeof x !== "number" || typeof y !== "number" || !(x >= 0 && x <= 4096 && y >= 0 && y <= 4096)) {
      throw refusal("x and y are viewport coordinates.", "invalid_input");
    }
    return { x, y };
  };
  switch (p.kind) {
    case "click": {
      const count = p.count === 2 ? 2 : 1;
      return { kind: "click", ...at(), count };
    }
    case "move":
      return { kind: "move", ...at() };
    case "wheel": {
      const delta = p.delta;
      if (typeof delta !== "number" || !(Math.abs(delta) <= 5000)) {
        throw refusal("delta is a scroll distance in pixels.", "invalid_input");
      }
      return { kind: "wheel", ...at(), delta };
    }
    case "key":
      return { kind: "key", key: checkKey(p.key) };
    case "text": {
      const text = p.text;
      if (typeof text !== "string" || text.length === 0 || text.length > MAX_TYPED) {
        throw refusal(`text has 1 to ${MAX_TYPED} characters.`, "invalid_input");
      }
      return { kind: "text", text };
    }
    default:
      throw refusal("kind is click, move, wheel, key or text.", "invalid_input");
  }
}

/** The origin app previews are served from, inside the browser only: nothing is fetched. */
export const PREVIEW_ORIGIN = "https://app.preview";
/** Files of one preview: how many, and their total size once decoded. */
const PREVIEW_FILES = 100;
const PREVIEW_BYTES = 2_000_000;

const CONTENT_TYPES = /** @type {Record<string, string>} */ ({
  html: "text/html; charset=utf-8",
  js: "text/javascript; charset=utf-8",
  mjs: "text/javascript; charset=utf-8",
  css: "text/css; charset=utf-8",
  json: "application/json",
  svg: "image/svg+xml",
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  webp: "image/webp",
  woff2: "font/woff2",
  txt: "text/plain; charset=utf-8",
  md: "text/plain; charset=utf-8",
});

/** @param {string} path */
export function contentType(path) {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  return CONTENT_TYPES[ext] ?? "application/octet-stream";
}

/**
 * @typedef {{ files: Map<string, Buffer>, entry: string, appId: string, calls: Record<string, unknown>,
 *   theme: "light" | "dark", locale: string, width: number, height: number }} Preview
 */

/**
 * An app preview to render (ADR-0032): the app's interface files (base64), its entry page, the
 * sample output of each tool, and the size and look of the capture.
 * @param {Record<string, unknown>} p
 * @returns {Preview}
 */
export function checkPreview(p) {
  const bad = (/** @type {string} */ m) => refusal(m, "invalid_preview");
  if (!p.files || typeof p.files !== "object" || Array.isArray(p.files)) throw bad("files is required.");
  const entries = Object.entries(/** @type {Record<string, unknown>} */ (p.files));
  if (entries.length === 0 || entries.length > PREVIEW_FILES) throw bad("Between 1 and 100 files.");
  const files = new Map();
  let total = 0;
  for (const [path, data] of entries) {
    if (
      !/^[A-Za-z0-9_][A-Za-z0-9_./-]{0,199}$/.test(path) ||
      path.split("/").some((s) => s === ".." || s === "")
    ) {
      throw bad(`Invalid file path: ${path.slice(0, 100)}`);
    }
    if (typeof data !== "string") throw bad(`${path}: base64 content expected.`);
    const buf = Buffer.from(data, "base64");
    total += buf.length;
    if (total > PREVIEW_BYTES) throw bad("The files are larger than 2 MB.");
    files.set(path, buf);
  }
  const entry = typeof p.entry === "string" ? p.entry : "";
  if (!files.has(entry) || !entry.endsWith(".html")) throw bad("entry must be one of the HTML files.");
  const appId = typeof p.app_id === "string" && p.app_id.length <= 100 ? p.app_id : "app";
  const calls = p.calls && typeof p.calls === "object" && !Array.isArray(p.calls) ? p.calls : {};
  const theme = p.theme === "dark" ? "dark" : "light";
  const locale = typeof p.locale === "string" && /^[a-z]{2}(-[A-Z]{2})?$/.test(p.locale) ? p.locale : "en";
  const size = (
    /** @type {unknown} */ v,
    /** @type {number} */ min,
    /** @type {number} */ max,
    /** @type {number} */ d,
  ) => (typeof v === "number" && Number.isInteger(v) ? Math.min(max, Math.max(min, v)) : d);
  return {
    files,
    entry,
    appId,
    calls: /** @type {Record<string, unknown>} */ (calls),
    theme,
    locale,
    width: size(p.width, 320, 1600, 800),
    height: size(p.height, 240, 1200, 600),
  };
}

/**
 * The page that hosts a preview: the app's interface in a sandboxed frame, as Bragnan shows it, and
 * a bridge (host API 1) that answers each tool call with its sample output.
 * @param {Preview} v
 */
export function previewHost(v) {
  // JSON inside a script element: "<" is escaped so no value can close the element.
  const data = JSON.stringify({ app_id: v.appId, calls: v.calls, theme: v.theme, locale: v.locale }).replace(
    /</g,
    "\\u003c",
  );
  const bg = v.theme === "dark" ? "#1a1b1e" : "#ffffff";
  return `<!doctype html><html><head><meta charset="utf-8"><style>html,body{margin:0;height:100%;background:${bg}}iframe{border:0;width:100%;height:100%;display:block}</style></head><body>
<iframe id="app" sandbox="allow-scripts" src="${PREVIEW_ORIGIN}/${v.entry}"></iframe>
<script>
const d = ${data};
const f = document.getElementById("app");
const post = (m) => f.contentWindow.postMessage(Object.assign({ bragnan: 1 }, m), "*");
window.addEventListener("message", (e) => {
  if (e.source !== f.contentWindow) return;
  const m = e.data;
  if (!m || m.bragnan !== 1) return;
  if (m.type === "ready") post({ type: "context", app_id: d.app_id, locale: d.locale, theme: d.theme });
  if (m.type === "call" && typeof m.id === "string") {
    if (Object.prototype.hasOwnProperty.call(d.calls, m.tool)) {
      // As from Bragnan: the content is text, JSON values as JSON text.
      const c = d.calls[m.tool];
      post({ id: m.id, ok: { content: typeof c === "string" ? c : JSON.stringify(c), summary: "" } });
    }
    else post({ id: m.id, error: "No sample output for this tool." });
  }
});
</script></body></html>`;
}

/** Largest file put into a page (ADR-0052). */
export const MAX_UPLOAD = 10 * 1024 * 1024;

/**
 * The parts of a file to upload, sent one message each (a message carries at most 4 MB): part 0
 * starts a new file, the others follow in order. Kept in memory until `take`.
 */
export class UploadParts {
  /** @type {Buffer[]} */
  #parts = [];
  #size = 0;

  /** @param {unknown} seq @param {unknown} data */
  add(seq, data) {
    if (typeof data !== "string" || !/^[A-Za-z0-9+/]*={0,2}$/.test(data)) {
      throw refusal("A part is base64 data.", "invalid_upload");
    }
    if (seq === 0) {
      this.#parts = [];
      this.#size = 0;
    } else if (seq !== this.#parts.length) {
      throw refusal("The parts of the file came out of order.", "invalid_upload");
    }
    const buf = Buffer.from(data, "base64");
    if (this.#size + buf.length > MAX_UPLOAD) {
      this.#parts = [];
      this.#size = 0;
      throw refusal("The file is larger than 10 MB.", "too_large");
    }
    this.#parts.push(buf);
    this.#size += buf.length;
  }

  /**
   * The whole file, once its size and SHA-256 match what the server sent; the parts are dropped
   * either way.
   * @param {{ size: number, sha256: string }} expected
   */
  take(expected) {
    const parts = this.#parts;
    this.#parts = [];
    this.#size = 0;
    if (parts.length === 0) throw refusal("No file was sent for this upload.", "invalid_upload");
    const file = Buffer.concat(parts);
    if (file.length !== expected.size)
      throw refusal("The file arrived with the wrong size.", "invalid_upload");
    if (createHash("sha256").update(file).digest("hex") !== expected.sha256) {
      throw refusal("The file arrived with the wrong digest.", "invalid_upload");
    }
    return file;
  }
}

/** Media types as `type/subtype`, with common parameters left out. */
const MIME = /^[a-z0-9][a-z0-9!#$&^_.+-]{0,63}\/[a-z0-9][a-z0-9!#$&^_.+-]{0,126}$/;

/**
 * An upload (ADR-0052): the file's name, media type, size and SHA-256, the site the page must be
 * on, and the field (a target as for other actions) or none when the page has one file field.
 * @param {Record<string, unknown>} p
 */
export function checkUpload(p) {
  const size = p.size;
  if (
    !Number.isInteger(size) ||
    /** @type {number} */ (size) < 1 ||
    /** @type {number} */ (size) > MAX_UPLOAD
  ) {
    throw refusal("The file is empty or larger than 10 MB.", "invalid_upload");
  }
  if (typeof p.sha256 !== "string" || !/^[0-9a-f]{64}$/.test(p.sha256)) {
    throw refusal("The file's digest is missing.", "invalid_upload");
  }
  if (typeof p.host !== "string" || p.host.length === 0) {
    throw refusal("The site the file is for is missing.", "invalid_upload");
  }
  const mime = typeof p.mime === "string" && MIME.test(p.mime) ? p.mime : "application/octet-stream";
  const target =
    p.target && typeof p.target === "object"
      ? checkTarget(/** @type {Record<string, unknown>} */ (p.target))
      : null;
  return {
    name: fileName(typeof p.name === "string" ? p.name : ""),
    mime,
    size: /** @type {number} */ (size),
    sha256: p.sha256,
    host: p.host,
    target,
  };
}

// ── Payments (ADR-0054) ─────────────────────────────────────────────────────

/** Numbers written with thousands separators: `1 234,50`, `1,234.50`, `1.234,50`, `1'234.50`. */
const GROUPED = /(?<![\d.,'])\d{1,3}(?:[   '.,]\d{3})+(?:[.,]\d{1,2})?(?![\d])/g;
/** Other numbers, with at most two decimals: `12`, `4,99`, `49.9`. */
const PLAIN = /(?<![\d])\d+(?:[.,]\d{1,2}(?!\d))?/g;

/** @param {string} n the digits after any separators @returns {number | null} */
function hundredths(n) {
  const m = /^(.*?)(?:[.,](\d{1,2}))?$/.exec(n);
  if (!m) return null;
  const whole = (m[1] ?? "").replace(/[^\d]/g, "");
  if (whole.length === 0 || whole.length > 12) return null;
  const frac = (m[2] ?? "").padEnd(2, "0");
  return Number(whole) * 100 + Number(frac || "0");
}

/**
 * Whether the page shows this amount (in hundredths), written in any usual way.
 * @param {string} text @param {number} amount
 */
export function showsAmount(text, amount) {
  const found = new Set();
  const rest = text.replace(GROUPED, (g) => {
    const v = hundredths(g);
    if (v !== null) found.add(v);
    return " ";
  });
  for (const m of rest.matchAll(PLAIN)) {
    const v = hundredths(m[0]);
    if (v !== null) found.add(v);
  }
  return found.has(amount);
}

/** Symbols of common currencies; the ISO code is always accepted. */
const SYMBOLS = /** @type {Record<string, string[]>} */ ({
  EUR: ["€"],
  USD: ["$"],
  GBP: ["£"],
  JPY: ["¥", "円"],
  CNY: ["¥", "元"],
  CHF: ["Fr."],
  CAD: ["$"],
  AUD: ["$"],
  NZD: ["$"],
  INR: ["₹"],
  KRW: ["₩"],
  BRL: ["R$"],
  PLN: ["zł"],
  SEK: ["kr"],
  NOK: ["kr"],
  DKK: ["kr"],
  RUB: ["₽"],
  TRY: ["₺"],
  ILS: ["₪"],
  UAH: ["₴"],
  MXN: ["$"],
});

/**
 * Whether the page shows the currency, by its code or its symbol.
 * @param {string} text @param {string} code
 */
export function showsCurrency(text, code) {
  if (new RegExp(`(?<![A-Za-z])${code}(?![A-Za-z])`).test(text)) return true;
  return (SYMBOLS[code] ?? []).some((s) => text.includes(s));
}

const BANK_FRAME_URL =
  /(?:^|[^a-z0-9])(?:acs|3ds2?|threeds|three-?ds(?:-?2)?)(?:[^a-z0-9]|$)|challenge|authenticat|securecode/i;
const BANK_FRAME_NAME = /3ds|three-?d|threeds|challenge|authenticat|(?:^|[^a-z])acs(?:[^a-z]|$)/i;
const BANK_TEXT =
  /3-?D[ -]?Secure|\b3DS\b|Verified by Visa|Visa Secure|Mastercard (?:Identity Check|ID Check|SecureCode)|SafeKey|ProtectBuy|J\/Secure|(?:confirm|approve|authori[sz]e)[^.\n]{0,40}\b(?:in|with|using|on) your (?:bank|banking|mobile banking)/i;

/**
 * Whether the page shows a bank's confirmation (3-D Secure, an approval in a banking app), by
 * the frames it holds or its wording. A heuristic: what it misses, the model is told to hand over.
 * @param {{ text: string, frames: { url: string, name: string }[] }} page
 */
export function bankCheck(page) {
  if (page.frames.some((f) => BANK_FRAME_URL.test(f.url) || BANK_FRAME_NAME.test(f.name))) return true;
  return BANK_TEXT.test(page.text);
}

/** Runs of 12 to 19 digits, spaces or dashes between them. */
const CARD_RUN = /(?<!\d)\d(?:[ -]?\d){11,18}(?!\d)/g;

/** @param {string} digits */
function luhn(digits) {
  let sum = 0;
  for (let i = 0; i < digits.length; i += 1) {
    let d = Number(digits[digits.length - 1 - i]);
    if (i % 2 === 1) {
      d *= 2;
      if (d > 9) d -= 9;
    }
    sum += d;
  }
  return digits.length > 0 && sum % 10 === 0;
}

/** @param {string} s */
const escapeRe = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Lines of a page read that describe a form field and its value. */
const FIELD_LINE = /^\s*- (?:textbox|spinbutton|combobox|searchbox)\b/;

/**
 * A page read without the card values filled in it (ADR-0054): each value wherever it appears
 * (short ones, a security code, only as the value of a field), and any card number the page
 * shows, by the Luhn check, whatever its spacing.
 * @param {string} text @param {Iterable<string>} values
 */
export function hideCardValues(text, values) {
  const list = [...values].filter((v) => v.length > 0).sort((a, b) => b.length - a.length);
  let out = text.replace(CARD_RUN, (run) => (luhn(run.replace(/[ -]/g, "")) ? "[hidden]" : run));
  for (const v of list) {
    if (v.length >= 4) out = out.split(v).join("[hidden]");
  }
  const short = list.filter((v) => v.length < 4);
  if (short.length === 0) return out;
  return out
    .split("\n")
    .map((line) => {
      if (!FIELD_LINE.test(line)) return line;
      for (const v of short) {
        line = line.replace(new RegExp(`(:\\s*"?)${escapeRe(v)}("?\\s*)$`), "$1[hidden]$2");
      }
      return line;
    })
    .join("\n");
}

/**
 * A payment (ADR-0054): the site the page must be on, the amount in hundredths and the currency
 * it must show, and the element that pays.
 * @param {Record<string, unknown>} p
 */
export function checkPay(p) {
  if (typeof p.host !== "string" || p.host.length === 0) {
    throw refusal("The site the payment is for is missing.", "invalid_payment");
  }
  const amount = p.amount;
  if (
    !Number.isInteger(amount) ||
    /** @type {number} */ (amount) < 1 ||
    /** @type {number} */ (amount) > 100_000_000_000
  ) {
    throw refusal("The amount is a positive number of hundredths.", "invalid_payment");
  }
  if (typeof p.currency !== "string" || !/^[A-Z]{3}$/.test(p.currency)) {
    throw refusal("The currency is a three-letter code.", "invalid_payment");
  }
  return {
    host: p.host,
    amount: /** @type {number} */ (amount),
    currency: p.currency,
    target: checkTarget(p),
  };
}

/** Who asks for a person, by what only their pages hold. The first that matches is the one. */
const WHOLE = [
  { by: "cloudflare", header: /^cf-mitigated: challenge/im },
  { by: "aws", header: /^x-amzn-waf-action: (challenge|captcha)/im },
  { by: "google", url: /^https?:\/\/([a-z0-9-]+\.)*google\.[a-z.]+\/sorry\// },
  { by: "datadome", page: /captcha-delivery\.com/i },
  { by: "human", page: /px-captcha/i },
  { by: "imperva", page: /_Incapsula_Resource|Incapsula incident ID/i },
];

/** A box to tick or pictures to choose, inside a page that shows the rest. */
const WIDGETS = [
  { by: "cloudflare", url: /^https:\/\/challenges\.cloudflare\.com\// },
  { by: "hcaptcha", url: /^https:\/\/([a-z0-9-]+\.)*hcaptcha\.com\// },
  // Without its size, it is the kind nobody sees, which most sites have on every page.
  {
    by: "recaptcha",
    url: /^https:\/\/www\.(google|recaptcha)\.[a-z.]+\/recaptcha\/(api2|enterprise)\/anchor\?.*size=(normal|compact)/,
  },
  {
    by: "recaptcha",
    url: /^https:\/\/www\.(google|recaptcha)\.[a-z.]+\/recaptcha\/(api2|enterprise)\/bframe/,
  },
];

/**
 * Whether a page asks that a person is there (ADR-0151), and who asks: `whole` when it shows nothing else.
 * Nothing answers in the place of the person.
 * @param {{ status: number | null, headers: Record<string, string>, url: string, page: string,
 *   frames: string[], answered: boolean }} seen `page`: its start, read only when the site refused;
 *   `frames`: the addresses of those one can see; `answered`: a box of the page is ticked already.
 * @returns {{ by: string, whole: boolean } | null}
 */
export function personCheck({ status, headers, url, page, frames, answered }) {
  const head = Object.entries(headers)
    .map(([k, v]) => `${k.toLowerCase()}: ${v}`)
    .join("\n");
  const refused = status !== null && status >= 400;
  for (const w of WHOLE) {
    if (w.header?.test(head) || w.url?.test(url) || (refused && w.page?.test(page)))
      return { by: w.by, whole: true };
  }
  if (answered) return null;
  const widget = WIDGETS.find((w) => frames.some((f) => w.url.test(f)));
  return widget ? { by: widget.by, whole: false } : null;
}

/** Longest a site is left alone when it says how long; without a word, `REST` seconds. */
const LONGEST_REST = 30 * 60;
const REST = 60;

/**
 * How many seconds to leave a site alone after "too many requests", from its `Retry-After`: seconds or a date.
 * @param {string | undefined} header @param {number} now in milliseconds
 */
export function restOf(header, now) {
  const said = header?.trim() ?? "";
  const seconds = /^\d+$/.test(said) ? Number(said) : Math.ceil((Date.parse(said) - now) / 1000);
  return Number.isFinite(seconds) && seconds > 0 ? Math.min(seconds, LONGEST_REST) : REST;
}

/**
 * What a site left the last time (ADR-0152), as the server gives it back; null when it is not that.
 * @param {unknown} v
 * @returns {{ site: string, cookies: any[], origins: { origin: string, localStorage: { name: string, value: string }[] }[] } | null}
 */
export function keepable(v) {
  const k = /** @type {{ site?: unknown, cookies?: unknown, origins?: unknown } | null} */ (v);
  if (!k || typeof k !== "object" || typeof k.site !== "string" || k.site === "") return null;
  const cookies = Array.isArray(k.cookies) ? k.cookies : [];
  const origins = (Array.isArray(k.origins) ? k.origins : [])
    .filter((o) => /^https?:\/\//.test(o?.origin) && Array.isArray(o.localStorage))
    .map((o) => ({ origin: o.origin, localStorage: o.localStorage }));
  return cookies.length + origins.length > 0 ? { site: k.site, cookies, origins } : null;
}

/**
 * The version of the browser a user agent names: its own, not those it lists to be served the same pages.
 * @param {string} agent @returns {string}
 */
export function versionOf(agent) {
  return (/(?:Lightpanda|HeadlessChrome|Chrome)\/([\d.]+)/.exec(agent)?.[1] ?? "").replace(/(\.0)+$/, "");
}

/** How many times an address is asked again because of the page that failed before it. */
const PAST_ERRORS = 2;
/** Milliseconds before the first of those, four times as many before the next. */
const PAST_ERRORS_PAUSE = 250;

/** What Playwright says when an error page, or the same address once more, takes the place of what is opened. */
const OVERTAKEN = /Navigation to "([^"]*)" is interrupted by another navigation to "(?:chrome-error:|\1")/;

/**
 * Opens an address, also right after one that failed: the error page the browser shows for the first may still be on its
 * way, and takes the place of the second. So does the browser's own second try at the same address. Only that is tried
 * again, a few times, once what took its place had time to end: asked at once, it would be overtaken again.
 * @template T
 * @param {() => Promise<T>} open
 * @param {number} [pause]
 * @returns {Promise<T>}
 */
export async function pastTheErrorPage(open, pause = PAST_ERRORS_PAUSE) {
  for (let left = PAST_ERRORS; ; left--, pause *= 4) {
    try {
      return await open();
    } catch (e) {
      if (left === 0 || !OVERTAKEN.test(String(e))) throw e;
      await new Promise((r) => setTimeout(r, pause));
    }
  }
}
