/** What the editors of a file written by several people share, without the browser (ADR-0219). */

/** The largest file written together, in bytes (`MAX_FILE` of `crates/files/src/together.rs`). */
export const MAX_TOGETHER_BYTES = 256 * 1024;

/** What changed in a text: `remove` letters after `from`, then `insert` in their place. */
export interface Edit {
  from: number;
  remove: number;
  insert: string;
}

const high = (code: number) => code >= 0xd800 && code < 0xdc00;
const low = (code: number) => code >= 0xdc00 && code < 0xe000;

/**
 * The one change that makes `now` of `old`. Where it was made is not always in the texts ("aa" from "a"): `caret`, where the
 * cursor is after it, says it. No half of a letter written with two units (an emoji) is ever cut off.
 */
export function changeBetween(old: string, now: string, caret = now.length): Edit | null {
  if (old === now) return null;
  let end = 0;
  const same = (most: number) => {
    while (end < most && old.charCodeAt(old.length - 1 - end) === now.charCodeAt(now.length - 1 - end)) end++;
  };
  same(Math.min(now.length - Math.min(caret, now.length), old.length));
  let from = 0;
  const most = Math.min(old.length, now.length) - end;
  while (from < most && old.charCodeAt(from) === now.charCodeAt(from)) from++;
  same(Math.min(old.length, now.length) - from);
  if (from > 0 && high(old.charCodeAt(from - 1))) from--;
  if (end > 0 && low(old.charCodeAt(old.length - end))) end--;
  return { from, remove: old.length - end - from, insert: now.slice(from, now.length - end) };
}

/** Somebody else in the same file: one open editor. */
export interface Writer {
  client: string;
  name: string;
  /** Where their cursor is, as their editor says it. */
  at: string | null;
  /** When they were last heard of, in milliseconds. */
  heard: number;
}

/** How often an editor says that it is there, and how long it is believed to be there without a word. */
export const HERE_MS = 20_000;
export const SILENT_MS = 50_000;

/** Those who are there after one of them said so, or left. */
export function heard(
  writers: readonly Writer[],
  said: { client: string; name: string; at?: string | null; gone?: boolean },
  now: number,
): Writer[] {
  const there = writers.filter((w) => now - w.heard < SILENT_MS || w.client === said.client);
  if (said.gone) return there.filter((w) => w.client !== said.client);
  const before = there.find((w) => w.client === said.client);
  const writer = { client: said.client, name: said.name, at: said.at ?? before?.at ?? null, heard: now };
  // Each keeps their place in the line.
  return before ? there.map((w) => (w === before ? writer : w)) : [...there, writer];
}

/** The names to show: a person with two editors open is written once. */
export function namesOf(writers: readonly Writer[]): string[] {
  return [...new Set(writers.map((w) => w.name))];
}

/** One of the colours of the cursors, the same for one editor on every screen. */
export function colourOf(client: string, colours: number): number {
  let n = 0;
  for (const c of client) n = (n * 31 + c.charCodeAt(0)) >>> 0;
  return n % colours;
}
