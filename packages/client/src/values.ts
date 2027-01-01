// Data that the widgets of pages share (ADR-0285), for the web and the phone: `crates/pages/src/values.rs` says the rules.

import { valueOf, type Scope } from "./formula";
import { writeNumber } from "./measure";

export const VALUE_KINDS = ["number", "text", "date", "choice", "switch", "place", "places"] as const;
export type ValueKind = (typeof VALUE_KINDS)[number];

/** Those that can come from a formula; only a number comes from a table. */
export const WORKED_OUT: readonly ValueKind[] = ["number", "date", "switch"];

export interface ValueShape {
  unit?: string | null;
  min?: number | null;
  max?: number | null;
  step?: number | null;
  choices?: string[];
}

/** What one person has at most (`MAX_VALUES`). */
export const MOST_VALUES = 200;
/** Places of one list at most (`MAX_PLACES`), and choices of one value (`MAX_CHOICES`). */
export const MOST_PLACES = 200;
export const MOST_CHOICES = 50;

/** What a number counts, written the same in every language; a currency or a word of the person is another. */
export const UNITS = [
  "%",
  "km",
  "m",
  "cm",
  "km²",
  "m²",
  "kg",
  "g",
  "l",
  "ml",
  "h",
  "min",
  "°C",
  "°F",
  "kWh",
] as const;
/** What is made of the numbers of a column. */
export const MEASURES = ["sum", "average", "least", "most"] as const;

/** What is needed to write one. */
export interface Worth {
  name: string;
  kind: string;
  value?: unknown;
  shape: ValueShape;
}

export interface NamedPlace {
  name: string;
  lat: number;
  lon: number;
  note?: string;
  day?: string;
}

/** The words that no number, date or place says by itself. */
export interface ValueWords {
  locale: string;
  yes: string;
  no: string;
}

const NAME = /\{\{\s*([a-z][a-z0-9_]{0,59})\s*\}\}/g;

export const placeOf = (value: unknown): NamedPlace | null => {
  const p = value as Partial<NamedPlace> | null;
  return typeof p === "object" &&
    p !== null &&
    typeof p.name === "string" &&
    typeof p.lat === "number" &&
    typeof p.lon === "number"
    ? (p as NamedPlace)
    : null;
};
export const placesOf = (value: unknown): NamedPlace[] =>
  Array.isArray(value) ? value.flatMap((p) => placeOf(p) ?? []) : [];

/** A day, `2027-05-01`, as the person reads it; `null` when it is not one. */
export function writeDay(day: unknown, locale: string): string | null {
  if (typeof day !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(day)) return null;
  const at = Date.parse(`${day}T00:00:00Z`);
  return Number.isNaN(at)
    ? null
    : new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeZone: "UTC" }).format(at);
}

/** What a value is worth, in the person's language; `null` when it is worth nothing now. */
export function writeValue({ kind, value, shape }: Worth, { locale, yes, no }: ValueWords): string | null {
  if (value === null || value === undefined) return null;
  switch (kind) {
    case "number":
      return typeof value === "number" ? writeNumber(value, { unit: shape.unit ?? undefined }, locale) : null;
    case "date":
      return writeDay(value, locale);
    case "switch":
      return typeof value === "boolean" ? (value ? yes : no) : null;
    case "place":
      return placeOf(value)?.name ?? null;
    case "places": {
      const names = placesOf(value).map((p) => p.name);
      return names.length > 0 ? new Intl.ListFormat(locale, { type: "conjunction" }).format(names) : null;
    }
    default:
      return typeof value === "string" && value !== "" ? value : null;
  }
}

/**
 * A text with what its data is worth: `For {{travellers}} people`. What is worth nothing is a dash; a name that is no
 * data of the page stays as it was typed, so that it is seen.
 */
export function fillNames(text: string, values: readonly Worth[], words: ValueWords): string {
  return text.includes("{{")
    ? text.replace(NAME, (whole, name: string) => {
        const value = values.find((v) => v.name === name);
        return value ? (writeValue(value, words) ?? "–") : whole;
      })
    : text;
}

/** Where nothing says what the data is worth, as in the small picture of a page. */
export const blankNames = (text: string): string => (text.includes("{{") ? text.replace(NAME, "…") : text);

/** The same in Markdown: what somebody typed as a value is read as words, never as what draws them. */
export const fillMarkdown = (text: string, values: readonly Worth[], words: ValueWords): string =>
  text.includes("{{")
    ? text.replace(NAME, (whole, name: string) => {
        const value = values.find((v) => v.name === name);
        return value ? asWords(writeValue(value, words) ?? "–") : whole;
      })
    : text;

const asWords = (text: string): string => text.replace(/\s*\n\s*/g, " ").replace(/[\\`*_[\]<>|~#$]/g, "\\$&");

/** The names a text says, in their order, each once. */
export const namesIn = (text: string): string[] => [
  ...new Set([...text.matchAll(NAME)].map((m) => m[1] ?? "")),
];

/** What a value is in the formulas of an answer, as the server counts it: a date is a number of days. */
export function countedAs({ kind, value }: Worth): number | null {
  if (typeof value === "number") return value;
  if (typeof value === "boolean") return value ? 1 : 0;
  if (kind === "date" && typeof value === "string") {
    const at = Date.parse(`${value}T00:00:00Z`);
    return Number.isNaN(at) ? null : Math.round(at / 86_400_000);
  }
  return Array.isArray(value) ? value.length : null;
}

/** What the formulas of an answer find under the names it follows. */
export function scopeOf(values: readonly Worth[], names: readonly string[]): Scope {
  const scope: Record<string, number> = {};
  for (const v of values) {
    const n = names.includes(v.name) ? countedAs(v) : null;
    if (n !== null) scope[v.name] = n;
  }
  return scope;
}

/** What a person typed as a number of this value, kept between its limits. */
export function within(n: number, { min, max }: ValueShape): number {
  return Math.min(max ?? Infinity, Math.max(min ?? -Infinity, n));
}

/** A slider is drawn for a number with both limits and few enough steps to stop on one. */
export function slides({ min, max, step }: ValueShape): boolean {
  return typeof min === "number" && typeof max === "number" && (max - min) / (step ?? 1) <= 200;
}

/** One that may come from a formula. */
export interface Sourced extends Worth {
  source?: { from: string; formula?: string } | null;
}

/** Where a value comes from. */
export type ValueWay = "typed" | "formula" | "table" | "api";

/** Where one of this kind can come from: a place is always chosen by somebody. */
export function waysOf(kind: ValueKind): ValueWay[] {
  if (kind === "place" || kind === "places") return ["typed"];
  return [
    "typed",
    ...(WORKED_OUT.includes(kind) ? (["formula"] as const) : []),
    ...(kind === "number" ? (["table"] as const) : []),
    "api",
  ];
}

/** Minutes between two readings of an API that are proposed; the server takes any between the least and the most. */
export const READ_EVERY = [5, 15, 30, 60, 180, 720, 1440, 10_080] as const;

/** One that may be read in an API (ADR-0289). */
export interface Reads extends Sourced {
  id: string;
  access?: string;
  used_on?: readonly string[];
  reading?: { read_at?: string | null; next_at?: string | null; problem?: string | null } | null;
}

/**
 * What has to be read next in an API among the data that a page shows, and when: only its owner's screen asks, and only for
 * what a widget uses, through a formula too. `null` when nothing does.
 */
export function nextReading(values: readonly Reads[], page: string): { id: string; at: number } | null {
  const shown = new Set(values.filter((v) => v.used_on?.includes(page)).map((v) => v.name));
  // Each pass adds at least one, or it is over.
  for (let size = -1; size !== shown.size;) {
    size = shown.size;
    for (const v of values)
      if (shown.has(v.name) && v.source?.from === "formula")
        for (const word of v.source.formula?.match(/[a-z_][a-z0-9_]*/g) ?? [])
          if (values.some((x) => x.name === word)) shown.add(word);
  }
  let next: { id: string; at: number } | null = null;
  for (const v of values) {
    if (!shown.has(v.name) || v.access !== "own" || v.source?.from !== "api" || !v.reading?.next_at) continue;
    const at = Date.parse(v.reading.next_at);
    if (!Number.isNaN(at) && (next === null || at < next.at)) next = { id: v.id, at };
  }
  return next;
}

/** One thing an API answered, and where it is: `["current", "level"]`. */
export interface AnswerPart {
  pointer: string;
  trail: string[];
  value: string | number | boolean;
}

/** Those that are listed: whoever has more asks the API for less. */
const MOST_PARTS = 500;

function takes(kind: ValueKind, value: string | number | boolean, choices: readonly string[]): boolean {
  switch (kind) {
    case "number":
      return (
        typeof value === "number" || (typeof value === "string" && /^\s*[-+]?\d+(\.\d+)?\s*$/.test(value))
      );
    case "date":
      return typeof value === "string" && /^\d{4}-\d{2}-\d{2}/.test(value);
    case "switch":
      return typeof value !== "string";
    case "choice":
      return typeof value === "string" && choices.includes(value);
    default:
      return true;
  }
}

/** What an answer holds that a value of this kind can take, in its order. */
export function partsOf(answer: unknown, kind: ValueKind, choices: readonly string[] = []): AnswerPart[] {
  const out: AnswerPart[] = [];
  const look = (value: unknown, pointer: string, trail: string[]) => {
    if (out.length >= MOST_PARTS || value === null || value === undefined) return;
    if (typeof value === "object")
      for (const [key, inside] of Object.entries(value))
        look(inside, `${pointer}/${key.replaceAll("~", "~0").replaceAll("/", "~1")}`, [...trail, key]);
    else if (typeof value === "string" || typeof value === "number" || typeof value === "boolean")
      if (takes(kind, value, choices)) out.push({ pointer, trail, value });
  };
  look(answer, "", []);
  return out;
}

/** Where a pointer goes, as people read it. */
export const trailOf = (pointer: string): string[] =>
  pointer
    .split("/")
    .slice(1)
    .map((part) => part.replaceAll("~1", "/").replaceAll("~0", "~"));

/** What a formula gave, as a value of this kind. */
function givenBy(kind: string, n: number): unknown {
  if (kind === "switch") return n !== 0;
  if (kind !== "date") return n;
  const at = new Date(Math.floor(n) * 86_400_000);
  return Number.isNaN(at.getTime()) || Math.abs(n) >= 1_000_000 ? null : at.toISOString().slice(0, 10);
}

/**
 * The values with their formulas worked out again, while something typed is on its way to the server: what follows a slider moves
 * with it. The server says the same a moment later. One that needs something nobody has here keeps what the server said.
 */
export function recount<T extends Sourced>(values: readonly T[], today: string): T[] {
  const scope: Record<string, number> = {};
  const day = countedAs({ name: "today", kind: "date", value: today, shape: {} });
  if (day !== null) scope.today = day;
  const formulas = new Map<string, string>();
  for (const v of values) {
    if (v.source?.from === "formula" && v.source.formula) formulas.set(v.name, v.source.formula);
    else {
      const n = countedAs(v);
      if (n !== null) scope[v.name] = n;
    }
  }
  const found = new Map<string, unknown>();
  // Each pass finds at least one, or it is over.
  for (let more = true; more;) {
    more = false;
    for (const [name, formula] of formulas) {
      const n = valueOf(formula, scope);
      const kind = n === null ? undefined : values.find((v) => v.name === name)?.kind;
      if (n === null || kind === undefined) continue;
      const value = givenBy(kind, n);
      const counted = countedAs({ name, kind, value, shape: {} });
      found.set(name, value);
      if (counted !== null) scope[name] = counted;
      formulas.delete(name);
      more = true;
    }
  }
  return values.map((v) => (found.has(v.name) ? { ...v, value: found.get(v.name) } : v));
}

/** One condition of a table that follows a value: the key of the column, and the name of the value. */
export interface FollowedColumn {
  field: string;
  value: string;
}

/** The kinds of columns that can hold what a value is worth. */
export const COLUMNS_FOR: Readonly<Record<string, readonly string[]>> = {
  number: ["number", "money", "formula"],
  text: ["text", "choice", "tags", "email", "phone", "url"],
  choice: ["choice", "tags", "text"],
  date: ["date", "date_time"],
  switch: ["checkbox"],
};

/** The filter of a table widget with what its values are worth; `null` when one is worth nothing, or is not there. */
export function followed(
  where: readonly FollowedColumn[] | undefined,
  values: readonly Worth[],
): { field: string; op: "is"; value: unknown }[] | null {
  const out: { field: string; op: "is"; value: unknown }[] = [];
  for (const { field, value: name } of where ?? []) {
    const value = values.find((v) => v.name === name)?.value;
    if (value === null || value === undefined) return null;
    out.push({ field, op: "is", value });
  }
  return out;
}
