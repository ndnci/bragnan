/**
 * Where the parts of a chart go on a surface, for a client without a chart library (the phone). The
 * web has its own library; both read the same numbers (`chart.ts`).
 */
import type { Series } from "./chart";

/** Round numbers that hold what goes from `low` to `high`, about `count` of them. `whole`: there is no half of what is counted. */
export function ticks(low: number, high: number, count = 4, whole = false): number[] {
  if (low === high) [low, high] = low === 0 ? [0, 1] : [Math.min(0, low), Math.max(0, high)];
  const rough = Math.max((high - low) / count, whole ? 1 : 0);
  const power = 10 ** Math.floor(Math.log10(rough));
  const step =
    power *
    ([1, 2, 2.5, 5, 10].find(
      (m) => m * power >= rough - power * 1e-9 && (!whole || Number.isInteger(m * power)),
    ) ?? 10);
  const first = Math.floor(low / step + 1e-9);
  const last = Math.ceil(high / step - 1e-9);
  // Without the dust of divisions: 0.3, never 0.30000000000000004.
  return Array.from({ length: last - first + 1 }, (_, i) => Number(((first + i) * step).toPrecision(12)));
}

export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}
export interface Bar {
  series: number;
  at: number;
  x: number;
  y: number;
  width: number;
  height: number;
}
type Point = [number, number];

/** A scale: values from the first to the last tick, over a length. */
const over = (marks: number[], from: number, to: number) => (n: number) =>
  from + ((n - marks[0]!) / (marks.at(-1)! - marks[0]!)) * (to - from);

const numbers = (series: Series[]) =>
  series.flatMap((s) => s.points.flatMap(([, y]) => (y === null ? [] : [y])));

/** The values along the height, from zero when that loses nothing of what there is to see. */
function rise(series: Series[], fromZero: boolean): number[] {
  const all = numbers(series);
  const [low, high] = [Math.min(...all), Math.max(...all)];
  if (!all.length) return ticks(0, 1);
  const near = fromZero || (low > 0 && low < high * 0.6) || (high < 0 && high > low * 0.6);
  const whole = all.every(Number.isInteger);
  return near ? ticks(Math.min(0, low), Math.max(0, high), 4, whole) : ticks(low, high, 4, whole);
}

export interface Lines {
  marks: { value: number; y: number }[];
  /** Where each place along the chart is. */
  across: number[];
  lines: { path: string; area: string; dots: (Point | null)[] }[];
}

/** Lines, and the areas under them: a missing value leaves a gap. */
export function plotLines(series: Series[], area: boolean, box: Box): Lines {
  const marks = rise(series, area);
  const y = over(marks, box.bottom, box.top);
  const count = Math.max(...series.map((s) => s.points.length));
  const across = Array.from({ length: count }, (_, i) =>
    count === 1 ? (box.left + box.right) / 2 : box.left + ((box.right - box.left) * i) / (count - 1),
  );
  const ground = y(Math.min(Math.max(0, marks[0]!), marks.at(-1)!));
  return {
    marks: marks.map((value) => ({ value, y: y(value) })),
    across,
    lines: series.map((s) => {
      const dots = s.points.map(([, v], i): Point | null => (v === null ? null : [across[i]!, y(v)]));
      const runs: Point[][] = [[]];
      for (const dot of dots) {
        if (dot) runs.at(-1)!.push(dot);
        else if (runs.at(-1)!.length) runs.push([]);
      }
      const drawn = runs.filter((run) => run.length > 0);
      return {
        dots,
        path: drawn.map(smooth).join(""),
        area: drawn
          .map((run) => `${smooth(run)}L${n(run.at(-1)![0])} ${n(ground)}L${n(run[0]![0])} ${n(ground)}Z`)
          .join(""),
      };
    }),
  };
}

/** Bars, side by side or one on the other, standing or lying. */
export function plotBars(
  series: Series[],
  { stacked, lying }: { stacked: boolean; lying: boolean },
  box: Box,
): { marks: { value: number; at: number }[]; across: number[]; band: number; bars: Bar[] } {
  const count = Math.max(...series.map((s) => s.points.length));
  const value = (s: Series, i: number) => s.points[i]?.[1] ?? 0;
  const sums = Array.from({ length: count }, (_, i) => {
    const all = series.map((s) => value(s, i));
    const add = (some: number[]) => some.reduce((a, b) => a + b, 0);
    return [add(all.filter((v) => v < 0)), add(all.filter((v) => v > 0))];
  }).flat();
  const all = stacked ? sums : numbers(series);
  const marks = ticks(Math.min(0, ...all), Math.max(0, ...all), 4, all.every(Number.isInteger));
  const scale = lying ? over(marks, box.left, box.right) : over(marks, box.bottom, box.top);
  const [from, to] = lying ? [box.top, box.bottom] : [box.left, box.right];
  const band = (to - from) / count;
  const across = Array.from({ length: count }, (_, i) => from + band * (i + 0.5));
  const side = stacked ? 1 : series.length;
  const thick = Math.min(lying ? 26 : 40, (band * 0.72) / side);
  const bars: Bar[] = [];
  for (let i = 0; i < count; i++) {
    const reached: [number, number] = [0, 0];
    series.forEach((s, n) => {
      const v = value(s, i);
      if (!v) return;
      const start = stacked ? reached[v > 0 ? 1 : 0] : 0;
      if (stacked) reached[v > 0 ? 1 : 0] += v;
      const [a, b] = [scale(start), scale(start + v)];
      const edge = across[i]! - (thick * side) / 2 + (stacked ? 0 : n * thick);
      // A little of the surface between two bars that touch.
      const [along, length] = [Math.min(a, b), Math.max(1, Math.abs(a - b) - (stacked ? 1.5 : 0))];
      const size = Math.max(1, thick - (side > 1 ? 2 : 0));
      bars.push({
        series: n,
        at: i,
        ...(lying
          ? { x: along, y: edge, width: length, height: size }
          : { x: edge, y: along, width: size, height: length }),
      });
    });
  }
  return { marks: marks.map((v) => ({ value: v, at: scale(v) })), across, band, bars };
}

/** Points, where both directions are numbers. */
export function plotPoints(series: Series[], box: Box) {
  const across = series.flatMap((s) => s.points.flatMap(([x, y]) => (y === null ? [] : [x])));
  const below = across.length ? ticks(Math.min(...across), Math.max(...across)) : ticks(0, 1);
  const marks = rise(series, false);
  const [x, y] = [over(below, box.left, box.right), over(marks, box.bottom, box.top)];
  return {
    marks: marks.map((value) => ({ value, y: y(value) })),
    below: below.map((value) => ({ value, x: x(value) })),
    dots: series.flatMap((s, n) =>
      s.points.flatMap(([px, py], i) => (py === null ? [] : [{ series: n, at: i, x: x(px), y: y(py) }])),
    ),
  };
}

/** The slices of a circle, the first at the top; a hole makes it a ring. */
export function slices(values: number[], radius: number, hole = 0): string[] {
  const whole = values.reduce((a, b) => a + b, 0);
  const on = (r: number, part: number): string => {
    const angle = part * 2 * Math.PI - Math.PI / 2;
    return `${n(radius + r * Math.cos(angle))} ${n(radius + r * Math.sin(angle))}`;
  };
  let from = 0;
  return values.map((value) => {
    const part = whole ? value / whole : 0;
    // A whole circle has no two ends to draw an arc between.
    const to = from + Math.min(part, 0.99999);
    const large = to - from > 0.5 ? 1 : 0;
    const path = hole
      ? `M${on(radius, from)}A${radius} ${radius} 0 ${large} 1 ${on(radius, to)}L${on(hole, to)}A${hole} ${hole} 0 ${large} 0 ${on(hole, from)}Z`
      : `M${radius} ${radius}L${on(radius, from)}A${radius} ${radius} 0 ${large} 1 ${on(radius, to)}Z`;
    from += part;
    return path;
  });
}

/** A web of values around a centre: the rings, the spokes' ends and the shape of each series. */
export function radar(series: Series[], radius: number, center: Point) {
  const count = Math.max(3, ...series.map((s) => s.points.length));
  const high = ticks(0, Math.max(1e-9, ...numbers(series))).at(-1)!;
  const on = (i: number, part: number): Point => {
    const angle = (i / count) * 2 * Math.PI - Math.PI / 2;
    return [center[0] + radius * part * Math.cos(angle), center[1] + radius * part * Math.sin(angle)];
  };
  const shape = (points: Point[]) => `M${points.map(([x, y]) => `${n(x)} ${n(y)}`).join("L")}Z`;
  const round = (part: (i: number) => number) =>
    shape(Array.from({ length: count }, (_, i) => on(i, part(i))));
  return {
    rings: [0.25, 0.5, 0.75, 1].map((part) => round(() => part)),
    spokes: Array.from({ length: count }, (_, i) => on(i, 1)),
    names: Array.from({ length: count }, (_, i) => on(i, 1.13)),
    shapes: series.map((s) => round((i) => Math.max(0, s.points[i]?.[1] ?? 0) / high)),
  };
}

/** The stages of a funnel, each as wide as its value where it starts. */
export function funnel(values: number[], width: number, height: number): string[] {
  const largest = Math.max(1e-9, ...values);
  const tall = height / Math.max(1, values.length);
  return values.map((value, i) => {
    const [top, bottom] = [value, values[i + 1] ?? value * 0.7].map((v) => (v / largest) * width);
    const [y, end] = [i * tall, (i + 1) * tall - 2];
    const x = (wide: number, side: 1 | -1) => n(width / 2 + (side * wide) / 2);
    return `M${x(top!, -1)} ${n(y)}L${x(top!, 1)} ${n(y)}L${x(bottom!, 1)} ${n(end)}L${x(bottom!, -1)} ${n(end)}Z`;
  });
}

/** A small line without axes, for the way a figure went. */
export function sparkline(values: number[], width: number, height: number): string {
  const [low, high] = [Math.min(...values), Math.max(...values)];
  return smooth(
    values.map((v, i): Point => [
      (i / Math.max(1, values.length - 1)) * width,
      high === low ? height / 2 : height - 2 - ((v - low) / (high - low)) * (height - 4),
    ]),
  );
}

/** Which names fit under the chart, every how many. */
export const every = (names: readonly string[], room: number, wide = 6.2) =>
  Math.max(1, Math.ceil((Math.max(1, ...names.map((s) => s.length)) * wide + 10) / Math.max(1, room)));

const n = (value: number) => String(Number(value.toFixed(2)));

/** A curve through the points that never goes past them (Fritsch and Carlson). */
function smooth(points: Point[]): string {
  const start = `M${n(points[0]![0])} ${n(points[0]![1])}`;
  if (points.length < 3)
    return (
      start +
      points
        .slice(1)
        .map(([x, y]) => `L${n(x)} ${n(y)}`)
        .join("")
    );
  const wide = points.slice(1).map((p, i) => p[0] - points[i]![0]);
  const slope = points.slice(1).map((p, i) => (p[1] - points[i]![1]) / wide[i]!);
  const lean = points.map((_, i) => {
    const [before, after] = [slope[i - 1], slope[i]];
    if (before === undefined) return after!;
    if (after === undefined) return before;
    if (before * after <= 0) return 0;
    const [a, b] = [wide[i - 1]!, wide[i]!];
    return (3 * (a + b)) / ((2 * b + a) / before + (b + 2 * a) / after);
  });
  return (
    start +
    points
      .slice(1)
      .map(([x, y], i) => {
        const [from, third] = [points[i]!, wide[i]! / 3];
        return `C${n(from[0] + third)} ${n(from[1] + lean[i]! * third)} ${n(x - third)} ${n(y - lean[i + 1]! * third)} ${n(x)} ${n(y)}`;
      })
      .join("")
  );
}

/** Numbers along an axis, short, and with the digits it takes to tell them apart. */
export function axisNumbers(marks: readonly number[], locale: string): (n: number) => string {
  for (const maximumFractionDigits of [1, 2, 3]) {
    const format = new Intl.NumberFormat(locale, { notation: "compact", maximumFractionDigits });
    if (new Set(marks.map((m) => format.format(m))).size === marks.length) return (n) => format.format(n);
  }
  return (n) => new Intl.NumberFormat(locale, { maximumFractionDigits: 6 }).format(n);
}

/** A name on two lines at most, for the corners of a radar, where a long one would leave the picture. */
export function onTwoLines(name: string, most = 12): string[] {
  const short = (text: string) => (text.length > most ? `${text.slice(0, most - 1).trimEnd()}…` : text);
  const lines: string[] = [];
  for (const word of name.trim().split(/\s+/)) {
    const last = lines.at(-1);
    if (last !== undefined && (last.length + 1 + word.length <= most || lines.length === 2))
      lines[lines.length - 1] = `${last} ${word}`;
    else lines.push(word);
  }
  return lines.map(short);
}
