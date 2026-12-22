/** The strokes of an icon as points, from the `d` of its SVG paths: what Tabler Icons use of it. */

export type Point = [x: number, y: number];

/** Degrees between two points of an arc. */
const STEP = 6;

/** The points an SVG path goes through; curves are cut in short lines. One stroke per path. */
export function pointsOf(d: string): Point[] {
  const tokens = d.match(/[a-zA-Z]|-?(?:\d+\.?\d*|\.\d+)/g) ?? [];
  const points: Point[] = [];
  let [x, y] = [0, 0];
  let i = 0;
  let command = "";
  const next = () => Number(tokens[i++]);
  const go = (to: Point) => {
    [x, y] = to;
    points.push(to);
  };
  while (i < tokens.length) {
    if (/[a-zA-Z]/.test(tokens[i]!)) command = tokens[i++]!;
    const relative = command === command.toLowerCase();
    const [ox, oy] = relative ? [x, y] : [0, 0];
    switch (command.toLowerCase()) {
      case "m":
      case "l":
        go([ox + next(), oy + next()]);
        break;
      case "h":
        go([ox + next(), y]);
        break;
      case "v":
        go([x, oy + next()]);
        break;
      case "a": {
        const [r, , , large, sweep] = [next(), next(), next(), next(), next()];
        const to: Point = [ox + next(), oy + next()];
        for (const p of arc([x, y], to, r, large === 1, sweep === 1)) go(p);
        break;
      }
      case "z":
        go(points[0]!);
        break;
      default:
        throw new Error(`a path command these icons do not use: ${command}`);
    }
  }
  return points;
}

/** A part of a circle between two points, without the first one. */
function arc(from: Point, to: Point, radius: number, large: boolean, sweep: boolean): Point[] {
  const [dx, dy] = [(to[0] - from[0]) / 2, (to[1] - from[1]) / 2];
  const half = Math.hypot(dx, dy);
  if (half === 0) return [];
  // Too small to join them, a circle grows until it does.
  const r = Math.max(radius, half);
  const away = ((large === sweep ? -1 : 1) * Math.sqrt(Math.max(0, r * r - half * half))) / half;
  const [cx, cy] = [from[0] + dx - away * dy, from[1] + dy + away * dx];
  const start = Math.atan2(from[1] - cy, from[0] - cx);
  let turn = Math.atan2(to[1] - cy, to[0] - cx) - start;
  if (sweep && turn < 0) turn += Math.PI * 2;
  if (!sweep && turn > 0) turn -= Math.PI * 2;
  const steps = Math.max(1, Math.ceil(Math.abs(turn) / ((STEP * Math.PI) / 180)));
  return Array.from({ length: steps }, (_, i): Point => {
    if (i === steps - 1) return to;
    const a = start + (turn * (i + 1)) / steps;
    return [cx + r * Math.cos(a), cy + r * Math.sin(a)];
  });
}

export function lengthOf(points: readonly Point[]): number {
  return points
    .slice(1)
    .reduce((sum, p, i) => sum + Math.hypot(p[0] - points[i]![0], p[1] - points[i]![1]), 0);
}

/** The same line through points at equal distances: `parts` pieces, so one point more. */
export function spaced(points: readonly Point[], parts: number): Point[] {
  const step = lengthOf(points) / parts;
  const out: Point[] = [points[0]!];
  let left = step;
  for (let i = 1; i < points.length; i++) {
    let [ax, ay] = points[i - 1]!;
    const [bx, by] = points[i]!;
    let d = Math.hypot(bx - ax, by - ay);
    while (d > 0 && d >= left && out.length < parts) {
      const k = left / d;
      [ax, ay] = [ax + (bx - ax) * k, ay + (by - ay) * k];
      out.push([ax, ay]);
      d -= left;
      left = step;
    }
    left -= d;
  }
  out.push(points.at(-1)!);
  return out;
}
