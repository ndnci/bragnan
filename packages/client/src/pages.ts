// What a page of the person can hold (ADR-0260), for the web and the phone: `contracts/page-tiles.json`.

import contract from "../../../contracts/page-tiles.json";
import { addDays } from "./calendar";
import type { Gauge } from "./gauge";
import { inOrder, type Place } from "./grid";
import { parseMarkdown } from "./markdown";
import {
  blankNames,
  placeOf,
  placesOf,
  within,
  type FollowedColumn,
  type NamedPlace,
  type Worth,
} from "./values";
import type { ChartLooks } from "./tableChart";
import type { TileStep } from "./timeline";
import type { Turn } from "./turns";
import { readView, type MapPoint, type MapView } from "./views";

export const TILE_KINDS = [
  "answer",
  "note",
  "table",
  "form",
  "chart",
  "values",
  "map",
  "timeline",
  "checklist",
  "poll",
  "habits",
  "turns",
  "buttons",
  "album",
  "app",
  "agenda",
  "tasks",
  "inbox",
  "automations",
  "clock",
  "brief",
  "space",
  "ask",
  "requests",
  "files",
  "memories",
  "folder",
  "file",
  "mail",
  "reminders",
  "birthdays",
  "goals",
  "month",
  "written",
  "devices",
  "news",
  "weather",
  "currencies",
  "links",
  "qr",
  "countdown",
  "timer",
  "image",
  "media",
  "scene",
  "site",
  "html",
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
  /** The section of the window that adds a widget. */
  group: string;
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
export function forVisitors<T extends { kind: string; config?: unknown }>(
  tiles: readonly T[],
): { seen: T[]; kept: T[] } {
  // A timeline that only shows a calendar shows that of whoever looks: a visitor has none here.
  const theirs = ({ calendar, steps, values, table_id }: TileConfig) =>
    !!calendar && !steps && !values && !table_id;
  const seen = (t: T) =>
    RULES.get(t.kind)?.public === true && !(t.kind === "timeline" && theirs(configOf(t.config)));
  return { seen: tiles.filter(seen), kept: tiles.filter((t) => !seen(t)) };
}

/** The sections of the window that adds a widget, in their order. */
export const TILE_GROUPS = ["mine", "write", "data", "files", "time", "web", "server"] as const;
export type TileGroup = (typeof TILE_GROUPS)[number];

/** Those kinds under their sections, in the order of each; a section without any is not there. */
export function grouped(kinds: readonly TileKind[]): { group: TileGroup; kinds: TileKind[] }[] {
  return TILE_GROUPS.map((group) => ({
    group,
    kinds: kinds.filter((k) => RULES.get(k)?.group === group),
  })).filter((g) => g.kinds.length > 0);
}

/** How large one is when it is added: columns and rows. */
export const sizeOf = (kind: TileKind): readonly [number, number] => {
  const { w = 1, h = 1 } = RULES.get(kind) ?? {};
  return [w, h];
};

export function leastOf(kind: string): readonly [number, number] {
  const [w = 1, h = 1] = RULES.get(kind)?.least ?? [];
  return [w, h];
}

export const STARTS = [
  "blank",
  "day",
  "work",
  "trip",
  "budget",
  "event",
  "project",
  "home",
  "open_source",
] as const;

/** What a change of a page did, from what matters most: how many widgets, or only its looks (ADR-0291). */
export function changesOf(change: {
  added: number;
  removed: number;
  changed: number;
  moved: number;
  looks: boolean;
}): ["added" | "removed" | "changed" | "moved" | "looks", number][] {
  const counted = (["added", "removed", "changed", "moved"] as const)
    .filter((what) => change[what] > 0)
    .map((what): ["added" | "removed" | "changed" | "moved", number] => [what, change[what]]);
  return change.looks ? [...counted, ["looks", 1]] : counted;
}

/** Wishes offered to who asks Bragnan for a page: `pages.wish.ideas` has their words. */
export const WISHES = ["week", "project", "news"] as const;
/** What may be asked to change on a page that is there. */
export const CHANGES = ["today", "tidy", "missing"] as const;
export type Start = (typeof STARTS)[number];

/** The kinds a page can still take. An answer comes from under an answer, never from the list. */
export const addable = (there: readonly { kind: string }[]): TileKind[] =>
  TILE_KINDS.filter((k) => k !== "answer" && !(RULES.get(k)?.once && there.some((t) => t.kind === k)));

/** What a new page begins with, as the contract has it: `crates/pages/src/begin.rs` says how it is read. */
export interface StartRule {
  id: string;
  icon?: string;
  /** A part of the instance, or `connect`: the right to connect an API. */
  needs?: string;
  values?: readonly Record<string, unknown>[];
  table?: Record<string, unknown>;
  api?: Record<string, unknown>;
  tiles: readonly {
    kind: string;
    at: readonly number[];
    title?: string;
    needs?: string;
    config?: Record<string, unknown>;
  }[];
}
export const START_RULES = contract.starts as readonly StartRule[];
const ruleOf = (start: Start) => START_RULES.find((s) => s.id === start);

/** What decides whether somebody has what a start needs, as `GET /me` says it. */
interface Someone {
  features?: readonly string[];
  role?: { capabilities: readonly string[] };
}
const has = (me: Someone | undefined, needs: string | undefined) =>
  !needs ||
  !me ||
  !!(needs === "connect" ? me.role?.capabilities.includes(needs) : me.features?.includes(needs));

/** What a page can begin with for somebody: not with a table where tables are off. */
export const startsFor = (me: Someone | undefined): Start[] =>
  STARTS.filter((s) => has(me, ruleOf(s)?.needs));

/** The symbol of a new page, until another one is chosen. */
export const startIcon = (start: Start): string | null => ruleOf(start)?.icon ?? null;

/** What a new page would hold, as tiles to draw: without those the instance does not have. */
export const startTiles = (start: Start, me?: Someone): (Place & { kind: string })[] =>
  (ruleOf(start)?.tiles ?? [])
    .filter((t) => has(me, t.needs))
    .map(({ kind, at }, i) => {
      const [x = 0, y = 0, w = 1, h = 1] = at;
      return { id: `${i}`, kind, x, y, w, h };
    });

/** Those that can have a symbol before their figure. */
export const SYMBOLLED: readonly string[] = ["clock", "countdown", "timer"];
/** The symbol a widget of time has by itself. */
export const USUAL_SYMBOL = "usual";

/** The days a widget of tasks or of the calendar can keep to; without one, it shows all it has. */
export const WHENS = ["today", "tomorrow", "week"] as const;
export type When = (typeof WHENS)[number];
/** The days of "week", today included: what the calendar of a page shows by itself. */
export const WEEK_DAYS = 7;
/** Those that can keep to some days. */
export const DATED: readonly string[] = ["agenda", "tasks"];
export const whenOf = (config: TileConfig): When | null => WHENS.find((w) => w === config.when) ?? null;

/** Whether a day, `2027-01-31`, is among them. What was for an earlier day and is still there is for today. */
export function isWhen(day: string | null, when: When, today: string): boolean {
  if (!day) return false;
  if (when === "today") return day <= today;
  if (when === "tomorrow") return day === addDays(today, 1);
  return day < addDays(today, WEEK_DAYS);
}

/** What a 3D object is made from: a model, or a scene Bragnan made. */
export const isSceneFile = (mime: string, name: string): boolean =>
  mime.startsWith("model/") || name.toLowerCase().endsWith(".scene.json");

/** What a tile holds, as the server gives it. */
export interface TileConfig extends ChartLooks {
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
  /** Of a clock, a countdown and a timer: the symbol before the figure, `usual` for that of the widget. None without it. */
  symbol?: string;
  /** Of the tasks and the calendar: only those of these days (`WHENS`). */
  when?: string;
  file_id?: string;
  /** Of a video or a sound that is not one of the files: its page on the site that plays it. The address of a site. */
  url?: string;
  /** Code somebody wrote or pasted. */
  html?: string;
  /** A person let it reach other sites (ADR-0295): a site is not shown before that. */
  outside?: boolean;
  /** Data that widgets share, by name (`values.ts`): what a widget of data shows, and what the formulas of an answer follow. */
  values?: string[];
  follows?: string[];
  /** Of the data shown: the numbers drawn against what they should reach. */
  gauges?: Gauge[];
  /** Of a form: the columns of its table it asks for, all of them without it, and the words of its button. */
  fields?: string[];
  button?: string;
  /** Of a table: only the rows whose column is what the value is worth. */
  where?: FollowedColumn[];
  /** Of the weather, of a countdown and of an amount, in the place of their own. */
  place_value?: string;
  day_value?: string;
  amount_value?: string;
  /** Of an amount told in other currencies: the one it is in, and those. */
  currency?: string;
  into?: string[];
  amount?: number;
  /** Of a map: its own places. Those of the data are in `values`. */
  places?: NamedPlace[];
  way?: MapView["way"];
  /** The device says where it is, to this map only. */
  me?: boolean;
  /** Of a timeline (`timeline.ts`): its own steps, and the columns of a table it reads. */
  steps?: TileStep[];
  day_field?: string;
  what_field?: string;
  note_field?: string;
  /** Only what is still to come. */
  coming?: boolean;
  /** The events of whoever looks at it, too. */
  calendar?: boolean;
  /** The lines of a checklist, the choices of a poll, the habits, those who take turns. */
  items?: TileItem[];
  /** Of turns (`turns.ts`): how they go on, every how many of them, and where they are. */
  every?: string;
  each?: number;
  turn?: Turn;
  /** Of turns: everyone of these takes part, `page` (whoever can open the page) or the id of a shared space. */
  with?: string[];
  /** Of a poll: several choices each. */
  many?: boolean;
  /** Of a checklist on the web: what is ticked. */
  done?: string[];
  buttons?: TileButton[];
  /** Of the news: the sites that are read, once a person agreed (`outside`). */
  feeds?: string[];
  /** Of a text kept up to date: the automation that writes it. */
  automation_id?: string;
  /** Of the devices of a home: the connection to its Home Assistant, and which ones (`light.kitchen`). */
  connection_id?: string;
  /** The home whose devices it shows (ADR-0309). */
  home_id?: string;
  devices?: string[];
  /** Of the conversations of a shared space: that space, and one of them when it is always the same. */
  space_id?: string;
  thread_id?: string;
  /** Of an album, of the explorer, and of a shortcut to a folder. */
  folder_id?: string;
  /** Of the explorer: it opens on the folder left last, on this device. */
  last?: true;
}
/** A line of a checklist, or a choice of a poll; without `id`, a new one. */
export interface TileItem {
  id?: string;
  text: string;
  /** Of a habit: how many days of a week, each day without it. */
  times?: number;
  /** Of somebody who takes turns: their account here; `group`, when everyone of a group brought them. */
  user?: string;
  group?: boolean;
  /** Their account is closed or out of reach: they take no turn until they are back. */
  gone?: boolean;
}
/** What a button does (ADR-0288). */
export const ACTS = ["page", "value", "ask", "automation"] as const;
export type Act = (typeof ACTS)[number];
export interface TileButton {
  name: string;
  act: Act;
  page_id?: string;
  automation_id?: string;
  /** What is put in the message to Bragnan. */
  text?: string;
  /** The data it changes, by name: `add` to a number, `set` anything else. A yes or no turns when neither is there. */
  value?: string;
  add?: number;
  set?: unknown;
}
/** Lines of a checklist, choices of a poll, and the words of one (`crates/pages/src/items.rs`). */
export const MOST_ITEMS = 100;
export const MOST_OPTIONS = 20;
export const ITEM_WORDS = 200;
/** The code of one widget, in bytes (`MAX_CODE` of `crates/pages/src/kinds.rs`). */
export const MOST_CODE = 60_000;
/** What a QR code holds, in bytes (`MAX_QR`): with more, the squares are too small for a phone. */
export const MOST_QR = 1000;
/** The words of the button of a form (`MAX_BUTTON`). */
export const BUTTON_WORDS = 60;
/** Buttons of one widget at most (`MAX_BUTTONS`). */
export const MOST_BUTTONS = 12;
/** How a way is gone, as in the maps of an answer. */
export const WAYS = ["walk", "bike", "car", "transit"] as const;
/** A site of a widget of shortcuts. */
export interface TileLink {
  name: string;
  url: string;
}
/** Shortcuts of a widget at most (`MAX_LINKS`). */
export const MOST_LINKS = 24;
/** The longest timer, in minutes (`MAX_MINUTES`). */
export const LONGEST_TIMER = 1440;

/** The currencies whose rates the European Central Bank publishes, the euro first. */
export const RATED: readonly string[] = contract.rates;
/** Currencies of one widget at most, and the largest amount (`MAX_INTO`, `MAX_AMOUNT`). */
export const MOST_INTO = 12;
export const MOST_AMOUNT = 1e12;
/** When nothing is said. */
export const USUAL_AMOUNT = 100;

/** An amount in another currency, from what a euro is worth in each; `null` when one of them has no rate. */
export function converted(
  amount: number,
  from: string,
  to: string,
  perEuro: Readonly<Record<string, number>>,
): number | null {
  const [a, b] = [perEuro[from], perEuro[to]];
  return a && b ? (amount / a) * b : null;
}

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

/** One tick or one vote; `by` is missing when it is the reader's own. */
export interface Mark {
  item: string;
  by?: string | null;
}

export interface Listed {
  id: string;
  text: string;
  /** Who ticked it, when it is somebody else. */
  by: string | null;
}

/** The lines still to do, in their order, and those that are done. */
export function listed(config: TileConfig, marks: readonly Mark[] = []): { left: Listed[]; done: Listed[] } {
  const by = new Map(marks.map((m) => [m.item, m.by ?? null]));
  const ticked = new Set([...by.keys(), ...(config.done ?? [])]);
  const all = (config.items ?? []).map((i) => {
    const id = i.id ?? i.text;
    return { id, text: i.text, by: by.get(id) ?? null };
  });
  return { left: all.filter((i) => !ticked.has(i.id)), done: all.filter((i) => ticked.has(i.id)) };
}

export interface Counted {
  id: string;
  text: string;
  /** The reader chose it. */
  mine: boolean;
  /** The others who did. */
  names: string[];
  votes: number;
  /** From 0 to 1, of all the votes. */
  share: number;
}

/** What a poll says so far: who chose what, and how many votes there are. */
export function counted(
  config: TileConfig,
  marks: readonly Mark[] = [],
): { choices: Counted[]; votes: number } {
  const choices = (config.items ?? []).map((i) => {
    const those = marks.filter((m) => m.item === i.id);
    return {
      id: i.id ?? i.text,
      text: i.text,
      mine: those.some((m) => m.by === null || m.by === undefined),
      names: those.flatMap((m) => (m.by ? [m.by] : [])),
      votes: those.length,
      share: marks.length ? those.length / marks.length : 0,
    };
  });
  return { choices, votes: marks.length };
}

/** Where a map puts its points: its own places, then those of the data it follows, each once. */
export function pointsOf(
  config: TileConfig,
  values: readonly Worth[],
  day: (iso: string) => string,
): MapPoint[] {
  const shared = (config.values ?? []).flatMap((name) => {
    const worth = values.find((v) => v.name === name)?.value;
    const one = placeOf(worth);
    return one ? [one] : placesOf(worth);
  });
  const seen = new Set<string>();
  return [...(config.places ?? []), ...shared].flatMap((p) => {
    const key = `${p.name}/${p.lat}/${p.lon}`;
    if (seen.has(key)) return [];
    seen.add(key);
    const text = [p.day && day(p.day), p.note].filter(Boolean).join(" · ");
    return [{ lat: p.lat, lng: p.lon, label: p.name, ...(text && { text }) }];
  });
}

/** What data is worth once a button is pressed; `undefined` when the button changes nothing. */
export function pressed(button: TileButton, value: Worth): unknown {
  if (button.add !== undefined) {
    if (value.kind !== "number") return undefined;
    const now = typeof value.value === "number" ? value.value : 0;
    // 0.1 + 0.2 is 0.3 here.
    const then = within(Number((now + button.add).toFixed(10)), value.shape);
    return then === value.value ? undefined : then;
  }
  if (button.set !== undefined) return button.set;
  return value.kind === "switch" ? value.value !== true : undefined;
}

/** Every button has a name and what it needs. */
export const buttonsReady = (buttons: readonly TileButton[] = []): boolean =>
  buttons.length > 0 &&
  buttons.every(
    (b) =>
      b.name.trim() !== "" &&
      { page: b.page_id, automation: b.automation_id, ask: b.text?.trim(), value: b.value }[b.act],
  );

/** The lines somebody wrote, one under the other. One that was there keeps its name, and so what was ticked: the same words, or
 *  the same place when only words changed. */
export function linesOf(text: string, was: readonly TileItem[] = []): TileItem[] {
  const words = text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);
  const free = [...was];
  const take = (find: (i: TileItem) => boolean) => {
    const at = free.findIndex(find);
    return at < 0 ? undefined : free.splice(at, 1)[0];
  };
  const kept = words.map((w) => take((i) => i.text === w)?.id);
  return words.map((w, i) => {
    const id = kept[i] ?? (words.length === was.length ? take((x) => x.id === was[i]?.id)?.id : undefined);
    return id ? { id, text: w } : { text: w };
  });
}
