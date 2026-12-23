/** A chart of an answer as numbers to draw, whatever draws them. */
import colors from "../../../contracts/answer-colors.json";
import type { Scope } from "./formula";
import { chartPoints, type Cell, type ChartView, type TableView } from "./views";

export interface Series {
  name: string;
  points: [number, number | null][];
}

/** The colours of the series, in their order: a ninth would be no colour of its own. */
export const chartColors: { light: readonly string[]; dark: readonly string[] } = colors;
export const CHART_COLORS = colors.light.length;

/** Always the same colour for the same name: which of them, from 0. */
export const chartColorOf = (name: string) =>
  [...name].reduce((sum, letter) => (sum * 31 + letter.codePointAt(0)!) % 9973, 7) % CHART_COLORS;

/** The series with a name each and their formulas computed. */
export function seriesOf(
  chart: ChartView,
  scope: Scope,
  words: { series: (n: number) => string; value: string },
): Series[] {
  return chart.series.map((s, i) => ({
    name: s.name ?? (chart.series.length > 1 ? words.series(i + 1) : (chart.y?.label ?? words.value)),
    points: chartPoints(chart, s, scope),
  }));
}

export const longestOf = (series: Series[]) =>
  series.reduce((a, b) => (b.points.length > a.points.length ? b : a), series[0]!);

/** What is said of a point along the chart: its label, else its number. */
export const labelOf = (chart: ChartView, x: number, i: number): string | number =>
  chart.labels ? (chart.labels[i] ?? "") : x;

/** The numbers of a chart as a table. */
export function chartTable(chart: ChartView, series: Series[], words: { seriesName: string }): TableView {
  const measure = { unit: chart.unit, decimals: chart.decimals, type: "number" as const };
  if (chart.type === "scatter" && !chart.labels)
    return {
      columns: [
        { label: words.seriesName },
        { label: chart.x?.label ?? "x", type: "number" },
        { label: chart.y?.label ?? "y", ...measure },
      ],
      rows: series.flatMap((s) => s.points.map(([x, y]): Cell[] => [s.name, x, y])),
    };
  return {
    columns: [
      { label: chart.x?.label ?? "", type: chart.labels ? "text" : "number" },
      ...series.map((s) => ({ label: s.name, ...measure })),
    ],
    rows: longestOf(series).points.map(([x], i): Cell[] => [
      labelOf(chart, x, i),
      ...series.map((s) => s.points[i]?.[1] ?? null),
    ]),
  };
}

/** One value per name, for a circle or a funnel. Past the colours there are, the rest is one part. */
export function partsOf(
  chart: ChartView,
  series: Series[],
  others: string,
): { name: string; value: number }[] {
  const all = (series[0]?.points ?? []).flatMap(([x, y], i) =>
    y !== null && y > 0 ? [{ name: String(labelOf(chart, x, i)), value: y }] : [],
  );
  const ordered = chart.type === "funnel" ? all : [...all].sort((a, b) => b.value - a.value);
  if (ordered.length <= CHART_COLORS) return ordered;
  const rest = ordered.slice(CHART_COLORS - 1);
  return [
    ...ordered.slice(0, CHART_COLORS - 1),
    { name: others, value: rest.reduce((sum, p) => sum + p.value, 0) },
  ];
}

/** How strong the shade of a value is in a heat map, from 0 to 1: none too strong for ink over it. */
export function heatOf(series: Series[]): (value: number) => number {
  const values = series.flatMap((s) => s.points.flatMap(([, y]) => (y === null ? [] : [y])));
  const [low, high] = [Math.min(...values), Math.max(...values)];
  return (value) => 0.1 + 0.6 * (high === low ? 1 : (value - low) / (high - low));
}

/** Long names are read on the side of lying bars, not slanted under standing ones. */
export const liesDown = (names: readonly string[]) =>
  names.length <= 14 && Math.max(0, ...names.map((n) => n.length)) > 12;

/** About a hundred stops between two ends, at round values. */
export const niceStep = (range: number) => (range <= 0 ? 1 : 10 ** Math.floor(Math.log10(range / 50)));

/** A colour between two, as `#rrggbb`: `part` of the first. */
export function mix(first: string, second: string, part: number): string {
  const read = (c: string) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16));
  const [a, b] = [read(first), read(second)];
  const channel = (i: number) =>
    Math.round(a[i]! * part + b[i]! * (1 - part))
      .toString(16)
      .padStart(2, "0");
  return `#${channel(0)}${channel(1)}${channel(2)}`;
}
