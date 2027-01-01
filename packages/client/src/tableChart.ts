// The chart of a table: what its rows are put together by, what is counted of them, and how that is drawn. The web and the phone
// show the same one; for visitors of a page, `crates/pages/src/chart.rs` chooses the columns the same way.

import { addDays, addMonths, utc } from "./calendar";
import { MEASURES } from "./values";
import type { ChartView } from "./views";

export const PERIODS = ["day", "week", "month", "year"] as const;
export type Period = (typeof PERIODS)[number];
export type Measure = (typeof MEASURES)[number];

/** How a chart is drawn, as a view of a table keeps it, and the name of it in an answer. */
export const SHAPES = {
  bars: "bar",
  stacked: "stacked",
  line: "line",
  area: "area",
  pie: "pie",
  donut: "donut",
  radar: "radar",
  funnel: "funnel",
  heatmap: "heatmap",
  scatter: "scatter",
} as const;
export type ChartShape = keyof typeof SHAPES;
/** In the order of the list; `CHARTS` of `crates/tables/src/views.rs`. */
export const CHART_SHAPES = Object.keys(SHAPES) as ChartShape[];
/** Those that show a second column: stacked, side by side, or crossed with the first. */
const SPLIT: readonly ChartShape[] = ["bars", "stacked", "line", "area", "radar", "heatmap"];
/** Shares of a whole: a month when nothing happened has none. */
const SHARES: readonly ChartShape[] = ["pie", "donut", "funnel"];
/** Series of one chart at most: the last one is all the others. */
const MOST_SERIES = 12;

/** What is chosen of a chart, by a view of a table or by a widget of a page. */
export interface ChartLooks {
  chart?: string | null;
  group_by?: string | null;
  period?: Period | null;
  /** The second column of those that show one. */
  split_by?: string | null;
  /** Of a cloud of points: the numbers across. Those up are what is measured. */
  against?: string | null;
  /** What is measured; without it, how many rows. */
  measure?: { field: string; measure: Measure } | null;
}

interface Column {
  key: string;
  kind: string;
}
export interface ChartColumn extends Column {
  name: string;
  options: {
    currency?: string | null;
    unit?: string | null;
    decimals?: number | null;
    choices?: readonly { id?: string }[];
  };
}

/** What rows are counted by: what several of them can have in common. */
const PARTS = ["choice", "tags", "date", "date_time", "checkbox", "person", "row", "text"];
const NUMBERS = ["number", "money", "formula"];

/** Those of these kinds, in the order of the kinds: a choice says more than a box. */
export const ofKinds = <F extends Column>(fields: readonly F[], kinds: readonly string[]): F[] =>
  kinds.flatMap((k) => fields.filter((f) => f.kind === k));
export const partFields = <F extends Column>(fields: readonly F[]): F[] => ofKinds(fields, PARTS);
export const numberFields = <F extends Column>(fields: readonly F[]): F[] => ofKinds(fields, NUMBERS);

/** Whether a table has what a chart needs: something to count by, or two columns of numbers. */
export const canDraw = (fields: readonly Column[]): boolean =>
  partFields(fields).length > 0 || numberFields(fields).length > 1;

/** The column that is named, or the first that suits: the one that was named may be gone since. */
export const chosenField = <F extends Column>(
  fitting: readonly F[],
  key: string | null | undefined,
): F | undefined => fitting.find((f) => f.key === key) ?? fitting[0];

export const isDay = (field: Column): boolean => field.kind === "date" || field.kind === "date_time";
export const shapeOf = (looks: ChartLooks): ChartShape =>
  CHART_SHAPES.find((s) => s === looks.chart) ?? "bars";
export const splits = (shape: ChartShape): boolean => SPLIT.includes(shape);
export const periodOf = (looks: ChartLooks): Period => looks.period ?? "month";

/** What a chart measures; nothing when it counts the rows. */
export function measureOf<F extends Column>(
  looks: ChartLooks,
  fields: readonly F[],
): { field: F; measure: Measure } | null {
  const field = numberFields(fields).find((f) => f.key === looks.measure?.field);
  return field && looks.measure ? { field, measure: looks.measure.measure } : null;
}

/** What can be the second column: any of them but the first one. */
export function splitFields<F extends Column>(looks: ChartLooks, fields: readonly F[]): F[] {
  const all = partFields(fields);
  const by = chosenField(all, looks.group_by);
  return all.filter((f) => f.key !== by?.key);
}
/** The second column, when one is chosen and this chart shows it. */
export const splitOf = <F extends Column>(looks: ChartLooks, fields: readonly F[]): F | undefined =>
  splits(shapeOf(looks)) ? splitFields(looks, fields).find((f) => f.key === looks.split_by) : undefined;

/** The two columns of a cloud of points: the numbers across, then those up. */
export function pointFields<F extends Column>(looks: ChartLooks, fields: readonly F[]): [F, F] | null {
  const all = numberFields(fields);
  const named = (key: string | null | undefined) => all.find((f) => f.key === key);
  const up = named(looks.measure?.field);
  const across = named(looks.against) ?? all.find((f) => f.key !== up?.key);
  const other = up ?? all.find((f) => f.key !== across?.key);
  return across && other ? [across, other] : null;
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

/** What is asked of the table for a chart, beside the filter. `null`: it has no column this chart could draw. */
export const chartAsked = (looks: ChartLooks, fields: readonly Column[]) => {
  if (shapeOf(looks) === "scatter") {
    const two = pointFields(looks, fields);
    return two && { points: two.map((f) => f.key), measures: [] };
  }
  const by = chosenField(partFields(fields), looks.group_by);
  const measured = measureOf(looks, fields);
  return (
    by && {
      group_by: by.key,
      split_by: splitOf(looks, fields)?.key,
      period: periodOf(looks),
      measures: measured ? [{ field: measured.field.key, measure: measured.measure }] : [],
    }
  );
};

interface Counted {
  value?: string | null;
  count: number;
  measures: readonly (number | null)[];
}
/** What the server counted, or the demo. */
export interface Summary {
  groups: readonly Counted[];
  parts?: readonly (Counted & { split?: string | null })[];
  points?: readonly (readonly number[])[];
}
export interface ChartWords<F> {
  count: string;
  measured: (measure: Measure, field: string) => string;
  title: (what: string, by: string) => string;
  /** With a second column. */
  split: (what: string, by: string, split: string) => string;
  part: (by: F, period: Period, value: string | null) => string;
  /** The series too small for a colour of their own, together. */
  others: string;
}

/** What was counted, as a chart; `null` when there is nothing to draw. The words are those of the screen that shows it. */
export function chartOf<F extends ChartColumn>(
  fields: readonly F[],
  looks: ChartLooks,
  summary: Summary,
  words: ChartWords<F>,
): ChartView | null {
  const shape = shapeOf(looks);
  if (shape === "scatter") return cloudOf(fields, looks, summary, words);
  const by = chosenField(partFields(fields), looks.group_by);
  if (!by) return null;
  const period = periodOf(looks);
  const measured = measureOf(looks, fields);
  const worth = (g: Counted) => (measured ? (g.measures[0] ?? null) : g.count);
  const found: Part[] = summary.groups.map((g) => ({ value: g.value ?? null, amount: worth(g) }));
  const adds = !measured || measured.measure === "sum";
  const nothing = adds ? 0 : null;
  const parts = isDay(by) && !SHARES.includes(shape) ? withoutGaps(found, period, nothing) : found;
  if (!parts.some((p) => p.amount)) return null;
  const what = measured ? words.measured(measured.measure, measured.field.name) : words.count;
  const split = splitOf(looks, fields);
  // Counted before the second column was chosen: the parts are still to come.
  if (split && !summary.parts?.length) return null;
  const { currency, unit, decimals } = measured?.field.options ?? {};
  return {
    type: SHAPES[shape],
    title: split ? words.split(what, by.name, split.name) : words.title(what, by.name),
    labels: parts.map((p) => words.part(by, period, p.value)),
    series: split
      ? seriesBy(split, summary.parts ?? [], parts, { worth, nothing }).map(({ value, values }) => ({
          name: value === undefined ? words.others : words.part(split, period, value),
          values,
        }))
      : [{ name: what, values: parts.map((p) => p.amount) }],
    unit: (measured?.field.kind === "money" ? currency : unit) ?? undefined,
    decimals: measured ? (decimals ?? undefined) : 0,
  };
}

/** One series per value of the second column. Without a `value` of its own: all those beyond the last colour. */
function seriesBy(
  split: ChartColumn,
  counted: NonNullable<Summary["parts"]>,
  along: readonly Part[],
  { worth, nothing }: { worth: (g: Counted) => number | null; nothing: 0 | null },
): { value?: string | null; values: (number | null)[] }[] {
  const all = new Map<string | null, { rows: number; at: Map<string | null, number | null> }>();
  for (const part of counted) {
    const value = part.split ?? null;
    const one = all.get(value) ?? { rows: 0, at: new Map<string | null, number | null>() };
    one.rows += part.count;
    one.at.set(part.value ?? null, worth(part));
    all.set(value, one);
  }
  const choices = split.options.choices?.map((c) => c.id ?? "") ?? [];
  const place = (value: string | null) =>
    value === null ? Infinity : choices.includes(value) ? choices.indexOf(value) : choices.length;
  const most = [...all].sort(([, a], [, b]) => b.rows - a.rows);
  const values = (at: Map<string | null, number | null>) =>
    along.map((p) => (at.has(p.value) ? at.get(p.value)! : nothing));
  // What is added up can be put together; an average or the largest cannot, and the smallest series stay out.
  const shown = most.slice(0, most.length > MOST_SERIES && nothing === 0 ? MOST_SERIES - 1 : MOST_SERIES);
  const left = nothing === 0 ? most.slice(shown.length) : [];
  const named = shown
    .sort(([a], [b]) => place(a) - place(b) || (isDay(split) ? String(a).localeCompare(String(b)) : 0))
    .map(([value, { at }]) => ({ value, values: values(at) }));
  if (left.length === 0) return named;
  const rest = along.map((p) => left.reduce((sum, [, { at }]) => sum + (at.get(p.value) ?? 0), 0));
  return [...named, { values: rest }];
}

/** Each row as a point between two columns of numbers. */
function cloudOf<F extends ChartColumn>(
  fields: readonly F[],
  looks: ChartLooks,
  { points = [] }: Summary,
  words: ChartWords<F>,
): ChartView | null {
  const two = pointFields(looks, fields);
  if (!two || points.length === 0) return null;
  const [across, up] = two;
  const { currency, unit, decimals } = up.options;
  return {
    type: SHAPES.scatter,
    title: words.title(up.name, across.name),
    series: [{ name: up.name, points: points.map(([x = 0, y = 0]): [number, number] => [x, y]) }],
    x: { label: across.name },
    y: { label: up.name },
    unit: (up.kind === "money" ? currency : unit) ?? undefined,
    decimals: decimals ?? undefined,
  };
}
