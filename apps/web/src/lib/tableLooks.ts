import { addDays, addMonths, utc } from "@bragnan/client/calendar";
import type { Field, FieldKind, View, ViewConfig } from "./tables";

/** How the rows of a table are shown (`ViewKind`, `crates/tables/src/views.rs`). */
export type Look = View["kind"];
export const LOOKS = ["grid", "columns", "calendar", "chart"] as const satisfies readonly Look[];

/** One lane per value: a choice, or a box ticked or not. */
const LANES: readonly FieldKind[] = ["choice", "checkbox"];
const DAYS: readonly FieldKind[] = ["date", "date_time"];
/** What rows are counted by: what several of them can have in common. */
const PARTS: readonly FieldKind[] = [
  "choice",
  "tags",
  "date",
  "date_time",
  "checkbox",
  "person",
  "row",
  "text",
];
const NUMBERS: readonly FieldKind[] = ["number", "money", "formula"];

/** Those of these kinds, in the order of the kinds: a choice says more than a box. */
const ofKinds = (fields: readonly Field[], kinds: readonly FieldKind[]) =>
  kinds.flatMap((k) => fields.filter((f) => f.kind === k));

export const laneFields = (fields: readonly Field[]) => ofKinds(fields, LANES);
export const dayFields = (fields: readonly Field[]) => ofKinds(fields, DAYS);
export const partFields = (fields: readonly Field[]) => ofKinds(fields, PARTS);
export const numberFields = (fields: readonly Field[]) => ofKinds(fields, NUMBERS);

/** The column a view names, or the first that suits: the one it named may be gone since. */
export const chosenField = (fitting: readonly Field[], key: string | null | undefined) =>
  fitting.find((f) => f.key === key) ?? fitting[0];

/** Why a table cannot be shown this way: the column it lacks. */
export function lacks(look: Look, fields: readonly Field[]): "choice" | "date" | "part" | null {
  if (look === "columns" && laneFields(fields).length === 0) return "choice";
  if (look === "calendar" && dayFields(fields).length === 0) return "date";
  if (look === "chart" && partFields(fields).length === 0) return "part";
  return null;
}

export type Period = NonNullable<ViewConfig["period"]>;
export const PERIODS = ["day", "week", "month", "year"] as const satisfies readonly Period[];
export const MEASURES = ["sum", "average", "least", "most"] as const;

/** The first day of the period after this one. */
function after(day: string, period: Period): string {
  switch (period) {
    case "day":
      return addDays(day, 1);
    case "week":
      return addDays(day, 7);
    case "month":
      return `${addMonths(day.slice(0, 7), 1)}-01`;
    case "year":
      return `${Number(day.slice(0, 4)) + 1}-01-01`;
  }
}

/** What a chart draws at most: beyond, a period this short says nothing any more. */
const MOST = 400;

export interface Part {
  /** The value of the group; null for the rows without any. */
  value: string | null;
  amount: number | null;
}

/**
 * The periods between the first and the last, those without a row too: a month when nothing happened is seen as such.
 * `nothing`: what they are worth, 0 for a count or a sum, nothing for an average.
 */
export function withoutGaps(parts: readonly Part[], period: Period, nothing: 0 | null): Part[] {
  const dated = parts.filter((p): p is Part & { value: string } => p.value !== null);
  const undated = parts.filter((p) => p.value === null);
  const last = dated.at(-1)?.value;
  if (!last || Number.isNaN(utc(last).getTime())) return [...parts];
  const there = new Map(dated.map((p) => [p.value, p.amount]));
  const out: Part[] = [];
  for (let day = dated[0]!.value; day <= last; day = after(day, period)) {
    if (out.length === MOST) return [...parts];
    out.push({ value: day, amount: there.has(day) ? there.get(day)! : nothing });
  }
  return [...out, ...undated];
}
