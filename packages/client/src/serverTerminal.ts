/** What the web and the phone share of a terminal of the server (ADR-0263). */

/** Between two sends: fast typing goes together, far under what the server takes in a minute. */
export const TYPING_EVERY = 80;

/** The server takes this much at once (`MOST_TYPED` of the manager, in bytes; a character is four at most). */
const PIECE = 16_000;

/**
 * What is typed, in the order it was typed: one send at a time, and what comes meanwhile goes together in the next one.
 * What could not be sent is forgotten, never sent again: it may have arrived, and a command must not run twice.
 */
export class Typing {
  private waiting = "";
  private busy = false;
  private stopped = false;

  constructor(
    private readonly send: (text: string) => Promise<unknown>,
    private readonly lost: (error: unknown) => void,
    private readonly every = TYPING_EVERY,
  ) {}

  type(text: string): void {
    if (this.stopped) return;
    this.waiting += text;
    if (!this.busy) void this.go();
  }

  stop(): void {
    this.stopped = true;
    this.waiting = "";
  }

  private async go(): Promise<void> {
    this.busy = true;
    while (this.waiting) {
      const piece = cut(this.waiting);
      this.waiting = this.waiting.slice(piece.length);
      try {
        await this.send(piece);
      } catch (e) {
        this.waiting = "";
        if (!this.stopped) this.lost(e);
      }
      await new Promise((done) => setTimeout(done, this.every));
    }
    this.busy = false;
  }
}

/** The first piece of a text, never between the two halves of a character. */
function cut(text: string): string {
  if (text.length <= PIECE) return text;
  const last = text.charCodeAt(PIECE - 1);
  return text.slice(0, last >= 0xd800 && last <= 0xdbff ? PIECE - 1 : PIECE);
}

/** The bytes of a Base64 text: a character may be cut between two events, so they are not read as text here. */
export function bytesOf(base64: string): Uint8Array {
  const raw = atob(base64);
  const out = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
  return out;
}

/** A letter typed while Ctrl is held on the row of keys: `c` gives what Ctrl+C gives. */
export function withCtrl(text: string): string {
  const c = text.length === 1 ? text.toUpperCase().charCodeAt(0) : 0;
  // From @ to _, as terminals have done since the first ones.
  return c >= 0x40 && c <= 0x5f ? String.fromCharCode(c - 0x40) : text;
}

/** What the keys a phone does not have send. */
export const KEYS = {
  esc: "\x1b",
  tab: "\t",
  up: "\x1b[A",
  down: "\x1b[B",
  left: "\x1b[D",
  right: "\x1b[C",
} as const;

export type TerminalKey = keyof typeof KEYS;

/** Editors and pagers ask for other arrows while they run (`applicationCursorKeysMode` of xterm.js). */
export const keyOf = (key: TerminalKey, application: boolean): string =>
  application ? KEYS[key].replace("\x1b[", "\x1bO") : KEYS[key];

/** What the page that draws it on the phone says (`apps/web/scripts/terminal/phone.js`); null for anything else. */
export type FromPage =
  { kind: "page" } | { kind: "typed"; text: string } | { kind: "size"; cols: number; rows: number };

export function readPage(said: string): FromPage | null {
  try {
    const m = JSON.parse(said) as Partial<Record<string, unknown>> | null;
    if (m?.kind === "page") return { kind: "page" };
    if (m?.kind === "typed" && typeof m.text === "string") return { kind: "typed", text: m.text };
    if (m?.kind === "size" && Number.isInteger(m.cols) && Number.isInteger(m.rows))
      return { kind: "size", cols: m.cols as number, rows: m.rows as number };
    return null;
  } catch {
    return null;
  }
}

/** Why a terminal ended (`End` of the manager). */
export const ENDS = ["left", "closed", "idle", "unseen", "too_long", "stopped"] as const;
export type TerminalEnd = (typeof ENDS)[number];
export const endOf = (said: string): TerminalEnd =>
  (ENDS as readonly string[]).includes(said) ? (said as TerminalEnd) : "closed";

/** How many digits the code of an authenticator app has. */
export const DIGITS = 6;

/** How long a code is good, in the unit people would say it in. */
export const lasting = (minutes: number): { value: number; unit: "hour" | "minute" } =>
  minutes >= 60 ? { value: Math.floor(minutes / 60), unit: "hour" } : { value: minutes, unit: "minute" };

/** A text as one word of a command line. */
const word = (text: string): string =>
  /^[\w./-]+$/.test(text) ? text : `'${text.replaceAll("'", "'\\''")}'`;

/**
 * What is written in the terminal once a file is on the server: its path, ready to go in a command. Nothing for a path that a
 * terminal would take for something else, such as one with a line break: a folder can be named by anybody.
 */
export const typedPath = (path: string): string | null =>
  /[\p{Cc}\p{Cf}\u2028\u2029]/u.test(path) ? null : `${word(path)} `;

/** The installer of this server as a command: from any folder, by who owns the install. */
export function installerOf(
  status: { folder?: string | null; folder_of_root?: boolean | null } | null | undefined,
): string {
  if (!status?.folder) return "./install.sh"; // An older manager does not say where it is.
  const path = `${status.folder}/install.sh`;
  return status.folder_of_root ? `sudo ${word(path)}` : word(path);
}
