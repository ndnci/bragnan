// @ts-check
// What the driver accepts and what it gives back, without a browser: addresses, element targets,
// keys, redaction and size limits (ADR-0028).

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
      if (typeof text !== "string" || text.length === 0 || text.length > 1000) {
        throw refusal("text has 1 to 1000 characters.", "invalid_input");
      }
      return { kind: "text", text };
    }
    default:
      throw refusal("kind is click, move, wheel, key or text.", "invalid_input");
  }
}
