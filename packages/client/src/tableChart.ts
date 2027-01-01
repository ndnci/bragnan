// The chart of a table: what its rows are put together by, what is counted of them, and how that is drawn. The web and the phone
// show the same one; for visitors of a page, `crates/pages/src/chart.rs` chooses the columns the same way.

import { addDays, addMonths, utc } from "./calendar";
import { MEASURES } from "./values";
import type { ChartView } from "./views";

export const PERIODS = ["day", "week", "month", "year"] as const;
export type Period = (typeof PERIODS)[number];
export type Measure = (typeof MEASURES)[number];

/** How a chart is drawn, as a view of a table keeps it, and the name of it in an answer. */
export const SHAPES = { bars: "bar", line: "line", pie: "pie" } as const;
export type ChartShape = keyof typeof SHAPES;
export const CHART_SHAPES = Object.keys(SHAPES) as ChartShape[];

/** What is chosen of a chart, by a view of a table or by a widget of a page. */
export interface ChartLooks {
  chart?: string | null;
  group_by?: string | null;
  period?: Period | null;
  /** What is measured; without it, how many rows. */
  measure?: { field: string; measure: Measure } | null;
}

interface Column {
  key: string;
  kind: string;
}
export interface ChartColumn extends Column {
  name: string;
  options: { currency?: string | null; unit?: string | null; decimals?: number | null };
}

/** What rows are counted by: what several of them can have in common. */
const PARTS = ["choice", "tags", "date", "date_time", "checkbox", "person", "row", "text"];
const NUMBERS = ["number", "money", "formula"];

/** Those of these kinds, in the order of the kinds: a choice says more than a box. */
export const ofKinds = <F extends Column>(fields: readonly F[], kinds: readonly string[]): F[] =>
  kinds.flatMap((k) => fields.filter((f) => f.kind === k));
export const partFields = <F extends Column>(fields: readonly F[]): F[] => ofKinds(fields, PARTS);
export const numberFields = <F extends Column>(fields: readonly F[]): F[] => ofKinds(fields, NUMBERS);

/** The column that is named, or the first that suits: the one that was named may be gone since. */
export const chosenField = <F extends Column>(
  fitting: readonly F[],
  key: string | null | undefined,
): F | undefined => fitting.find((f) => f.key === key) ?? fitting[0];

export const isDay = (field: Column): boolean => field.kind === "date" || field.kind === "date_time";
export const shapeOf = (looks: ChartLooks): ChartShape =>
  looks.chart === "line" || looks.chart === "pie" ? looks.chart : "bars";
export const periodOf = (looks: ChartLooks): Period => looks.period ?? "month";

/** What a chart measures; nothing when it counts the rows. */
export function measureOf<F extends Column>(
  looks: ChartLooks,
  fields: readonly F[],
): { field: F; measure: Measure } | null {
  const field = numberFields(fields).find((f) => f.key === looks.measure?.field);
  return field && looks.measure ? { field, measure: looks.measure.measure } : null;
}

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

/** What is asked of the table for a chart, beside the filter. */
export const chartAsked = (looks: ChartLooks, fields: readonly Column[]) => {
  const measured = measureOf(looks, fields);
  return {
    group_by: chosenField(partFields(fields), looks.group_by)?.key,
    period: periodOf(looks),
    measures: measured ? [{ field: measured.field.key, measure: measured.measure }] : [],
  };
};

/** What was counted, as a chart; `null` when there is nothing to draw. The words are those of the screen that shows it. */
export function chartOf<F extends ChartColumn>(
  fields: readonly F[],
  looks: ChartLooks,
  groups: readonly { value?: string | null; count: number; measures: readonly (number | null)[] }[],
  words: {
    count: string;
    measured: (measure: Measure, field: string) => string;
    title: (what: string, by: string) => string;
    part: (by: F, period: Period, value: string | null) => string;
  },
): ChartView | null {
  const by = chosenField(partFields(fields), looks.group_by);
  if (!by) return null;
  const period = periodOf(looks);
  const shape = shapeOf(looks);
  const measured = measureOf(looks, fields);
  const found: Part[] = groups.map((g) => ({
    value: g.value ?? null,
    amount: measured ? (g.measures[0] ?? null) : g.count,
  }));
  const nothing = !measured || measured.measure === "sum" ? 0 : null;
  const parts = isDay(by) && shape !== "pie" ? withoutGaps(found, period, nothing) : found;
  if (!parts.some((p) => p.amount)) return null;
  const what = measured ? words.measured(measured.measure, measured.field.name) : words.count;
  const { currency, unit, decimals } = measured?.field.options ?? {};
  return {
    type: SHAPES[shape],
    title: words.title(what, by.name),
    labels: parts.map((p) => words.part(by, period, p.value)),
    series: [{ name: what, values: parts.map((p) => p.amount) }],
    unit: (measured?.field.kind === "money" ? currency : unit) ?? undefined,
    decimals: measured ? (decimals ?? undefined) : 0,
  };
}
