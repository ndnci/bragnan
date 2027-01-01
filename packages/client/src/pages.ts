// What a page of the person can hold (ADR-0260), for the web and the phone: `contracts/page-tiles.json`.

import contract from "../../../contracts/page-tiles.json";
import { inOrder, type Place } from "./grid";
import { parseMarkdown } from "./markdown";
import { blankNames, type FollowedColumn } from "./values";
import { readView } from "./views";

export const TILE_KINDS = [
  "answer",
  "note",
  "table",
  "values",
  "app",
  "agenda",
  "tasks",
  "inbox",
  "automations",
  "clock",
  "ask",
  "requests",
  "files",
  "folder",
  "file",
  "mail",
  "reminders",
  "birthdays",
  "goals",
  "month",
  "weather",
  "links",
  "countdown",
  "timer",
  "image",
  "spending",
  "health",
  "bank",
  "server",
  "terminal",
] as const;
export type TileKind = (typeof TILE_KINDS)[number];

interface TileRule {
  id: string;
  w: number;
  h: number;
  /** The fewest columns and rows. */
  least: readonly number[];
  /** One per page is enough. */
  once: boolean;
  /** Visitors of a page on the web see it. */
  public?: boolean;
}

/** Pages of a person at most, and tiles on one. */
export const { pages: MOST_PAGES, tiles: MOST_TILES } = contract.most;

const RULES = new Map<string, TileRule>(contract.tiles.map((t) => [t.id, t]));

/** One of a later version of the server is not known here. */
export const isTileKind = (kind: string): kind is TileKind =>
  (TILE_KINDS as readonly string[]).includes(kind);

/** Columns and rows of a table that are on a page: all of them are on its own screen. */
export const { columns: TABLE_COLUMNS, rows: TABLE_ROWS } = contract.table;

/** What visitors of a page on the web would see, and what stays out of it (ADR-0270). */
export function forVisitors<T extends { kind: string }>(tiles: readonly T[]): { seen: T[]; kept: T[] } {
  const seen = (t: T) => RULES.get(t.kind)?.public === true;
  return { seen: tiles.filter(seen), kept: tiles.filter((t) => !seen(t)) };
}

export function leastOf(kind: string): readonly [number, number] {
  const [w = 1, h = 1] = RULES.get(kind)?.least ?? [];
  return [w, h];
}

export const STARTS = ["blank", "day", "work"] as const;
/** Wishes offered to who asks Bragnan for a page: `pages.wish.ideas` has their words. */
export const WISHES = ["week", "project", "news"] as const;
export type Start = (typeof STARTS)[number];

/** The kinds a page can still take. An answer comes from under an answer, never from the list. */
export const addable = (there: readonly { kind: string }[]): TileKind[] =>
  TILE_KINDS.filter((k) => k !== "answer" && !(RULES.get(k)?.once && there.some((t) => t.kind === k)));

/** The symbol of a new page, until another one is chosen. */
export const startIcon = (start: Start): string | null =>
  contract.starts.find((s) => s.id === start)?.icon ?? null;

/** What a new page would hold, as tiles to draw. */
export const startTiles = (start: Start): (Place & { kind: string })[] =>
  (contract.starts.find((s) => s.id === start)?.tiles ?? []).map(({ kind, at }, i) => {
    const [x = 0, y = 0, w = 1, h = 1] = at;
    return { id: `${i}`, kind, x, y, w, h };
  });

/** What a tile holds, as the server gives it. */
export interface TileConfig {
  text?: string;
  run_id?: string;
  table_id?: string;
  view_id?: string;
  app?: string;
  zone?: string;
  /** Of the weather: the name of the place, and where it is. */
  place?: string;
  lat?: number;
  lon?: number;
  /** Celsius when nothing is said. */
  unit?: "fahrenheit";
  links?: TileLink[];
  /** The day a countdown goes to, `2027-07-14`. */
  day?: string;
  /** Of a timer. */
  minutes?: number;
  file_id?: string;
  /** Data that widgets share, by name (`values.ts`): what a widget of data shows, and what the formulas of an answer follow. */
  values?: string[];
  follows?: string[];
  /** Of a table: only the rows whose column is what the value is worth. */
  where?: FollowedColumn[];
  /** Of the weather and of a countdown, in the place of their own. */
  place_value?: string;
  day_value?: string;
  folder_id?: string;
  /** Of the explorer: it opens on the folder left last, on this device. */
  last?: true;
}
/** A site of a widget of shortcuts. */
export interface TileLink {
  name: string;
  url: string;
}
/** Shortcuts of a widget at most (`MAX_LINKS`). */
export const MOST_LINKS = 24;
/** The longest timer, in minutes (`MAX_MINUTES`). */
export const LONGEST_TIMER = 1440;

/** Days from one day to another, both written `2027-07-14`: under zero once it is behind. */
export const daysTo = (day: string, today: string): number =>
  Math.round((Date.parse(`${day}T00:00:00Z`) - Date.parse(`${today}T00:00:00Z`)) / 86_400_000);

/** What a person typed as the address of a site, completed; null when it is not one. */
export function siteAddress(typed: string): string | null {
  const said = typed.trim();
  if (!said || /\s/.test(said)) return null;
  try {
    const url = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(said) ? said : `https://${said}`);
    const named = url.hostname.includes(".") || url.hostname === "localhost" || url.hostname.startsWith("[");
    return /^https?:$/.test(url.protocol) && !url.username && !url.password && named ? url.href : null;
  } catch {
    return null;
  }
}

/** What the sky does, from a code of the World Meteorological Organization. */
export const SKIES = [
  "clear",
  "fewClouds",
  "clouds",
  "fog",
  "drizzle",
  "rain",
  "snow",
  "showers",
  "storm",
] as const;
export type Sky = (typeof SKIES)[number];
export function skyOf(code: number | null | undefined): Sky | null {
  if (code === null || code === undefined) return null;
  if (code === 0) return "clear";
  if (code <= 2) return "fewClouds";
  if (code === 3) return "clouds";
  if (code <= 48) return "fog";
  if (code <= 57) return "drizzle";
  if (code <= 67) return "rain";
  if (code <= 77 || code === 85 || code === 86) return "snow";
  if (code <= 82) return "showers";
  return "storm";
}

/** Degrees and speed as the person reads them; the server says Celsius and kilometres an hour. */
export const degrees = (celsius: number, unit?: string): number =>
  // Never "-0".
  Math.round(unit === "fahrenheit" ? (celsius * 9) / 5 + 32 : celsius) + 0;
export const windIn = (kmh: number, unit?: string): number =>
  Math.round(unit === "fahrenheit" ? kmh / 1.609344 : kmh);

/** What a timer shows: `1:05:09`, `24:59`. */
export function clockOf(seconds: number): string {
  const s = Math.max(0, Math.ceil(seconds));
  const two = (n: number) => String(n).padStart(2, "0");
  const hours = Math.floor(s / 3600);
  const minutes = Math.floor((s % 3600) / 60);
  return hours > 0 ? `${hours}:${two(minutes)}:${two(s % 60)}` : `${minutes}:${two(s % 60)}`;
}

export const configOf = (config: unknown): TileConfig =>
  typeof config === "object" && config !== null ? (config as TileConfig) : {};

/** The first words of a text, without what draws it: for a small picture of the tile. */
export function firstWords(text: string, most = 90): string {
  const plain = blankNames(text)
    .replace(/(`{3,}|~{3,})[\s\S]*?(\1|$)/g, " ")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/^[\s>#*+-]+|[*_`|]/gm, " ")
    .replace(/\s+/g, " ")
    .trim();
  return plain.length > most ? `${plain.slice(0, most).trimEnd()}…` : plain;
}

/** One view of an answer, written as an answer of its own. */
export interface Piece {
  /** The title it was given. */
  title: string | null;
  text: string;
}

/** The views of an answer that can be pinned alone: none when they follow the controls of that answer. */
export function piecesOf(answer: string): Piece[] {
  const pieces: Piece[] = [];
  for (const block of parseMarkdown(answer, { whole: true })) {
    const read = block.kind === "code" ? readView(block) : null;
    if (block.kind !== "code" || (read?.state !== "ready" && read?.state !== "live")) continue;
    if (read.state === "ready" && read.view.name === "controls") return [];
    const data: unknown = read.state === "ready" ? read.view.data : read;
    const title = (data as { title?: unknown }).title;
    pieces.push({
      title: typeof title === "string" && title.trim() ? title.trim() : null,
      // A longer fence than any of the text.
      text: `~~~~~~${block.lang}\n${block.text}\n~~~~~~`,
    });
  }
  return pieces;
}

/** The pages whose name, or whose tiles, have these words. */
export function pagesWith<T extends { name: string; tiles: readonly { title?: string | null }[] }>(
  pages: readonly T[],
  words: string,
  fold: (text: string) => string = (t) => t.toLowerCase(),
): T[] {
  const wanted = fold(words).split(/\s+/).filter(Boolean);
  return pages.filter((p) => {
    const text = fold([p.name, ...p.tiles.map((t) => t.title ?? "")].join(" "));
    return wanted.every((w) => text.includes(w));
  });
}

export { inOrder };

/** Of the checks of Health, how many need care, and whether one of them cannot wait: what the widget of the server says. */
export function careOf(checks: readonly { status: string }[]): { count: number; critical: boolean } {
  const found = checks.filter((c) => c.status === "critical" || c.status === "warning");
  return { count: found.length, critical: found.some((c) => c.status === "critical") };
}
