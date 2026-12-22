/** Circles around a middle, side by side: where the topics are on the canvas (ADR-0119). */
export interface Bubble {
  x: number;
  y: number;
  r: number;
}

const GAP = 7;
const SMALLEST = 38;
const BIGGEST = 92;
/** A few topics fill the canvas, but do not become balloons. */
const MOST_GROWTH = 1.7;
const DIRECTIONS = 180;

/** A topic's circle grows with its requests: their number is its area, up to a limit. */
export function radiusOf(requests: number): number {
  return Math.min(BIGGEST, SMALLEST + 11 * Math.sqrt(Math.max(0, requests - 1)));
}

/** How far to go in this direction for a circle that touches none of the others. */
function free(places: readonly Bubble[], r: number, dx: number, dy: number): number {
  const taken: [number, number][] = [];
  const a = dx * dx + dy * dy;
  for (const p of places) {
    const reach = p.r + r + GAP;
    const b = p.x * dx + p.y * dy;
    const inside = b * b - a * (p.x * p.x + p.y * p.y - reach * reach);
    if (inside <= 0) continue;
    const half = Math.sqrt(inside);
    if (b + half > 0) taken.push([(b - half) / a, (b + half) / a]);
  }
  taken.sort((x, y) => x[0] - y[0]);
  let at = 0;
  for (const [from, to] of taken) {
    if (from > at) break;
    at = Math.max(at, to);
  }
  return at;
}

/**
 * Lays circles out around the middle of a box, in the order given: the first in the middle, each of the others
 * as close to it as it can be. Few circles grow to fill the box; many make it higher, never wider. The same
 * sizes always give the same places.
 */
export function packed(
  radii: readonly number[],
  width: number,
  room: number,
): { places: Bubble[]; height: number } {
  if (radii.length === 0 || width <= 0) return { places: [], height: 0 };
  const stretch = Math.min(2.2, Math.max(0.6, width / Math.max(1, room)));
  const places: Bubble[] = [];
  for (const wanted of radii) {
    const r = Math.min(wanted, Math.max(8, width / 2 - GAP));
    const side = width / 2 - r;
    let best: { x: number; y: number; far: number } | null = null;
    for (let i = 0; i < DIRECTIONS; i++) {
      // From straight down on: that way there is always room.
      const angle = Math.PI / 2 + (2 * Math.PI * i) / DIRECTIONS;
      const dx = i === 0 ? 0 : stretch * Math.cos(angle);
      const dy = Math.sin(angle);
      const far = free(places, r, dx, dy);
      if (Math.abs(far * dx) > side) continue;
      if (!best || far < best.far - 0.01) best = { x: far * dx, y: far * dy, far };
    }
    places.push({ x: best!.x, y: best!.y, r });
  }
  const edge = (of: (p: Bubble) => number) => places.reduce((m, p) => Math.max(m, of(p)), -Infinity);
  const left = edge((p) => p.r - p.x);
  const right = edge((p) => p.x + p.r);
  const top = edge((p) => p.r - p.y);
  const bottom = edge((p) => p.y + p.r);
  const scale = Math.max(1, Math.min(MOST_GROWTH, width / (left + right), room / (top + bottom)));
  const height = Math.max(room, Math.ceil((top + bottom) * scale));
  const x0 = (width - (left + right) * scale) / 2 + left * scale;
  const y0 = (height - (top + bottom) * scale) / 2 + top * scale;
  return {
    places: places.map((p) => ({ x: x0 + p.x * scale, y: y0 + p.y * scale, r: p.r * scale })),
    height,
  };
}

/** The size of the letters in a circle: its longest word fits on a line. */
export function lettersOf(title: string, r: number): number {
  const longest = title.split(/\s+/).reduce((n, word) => Math.max(n, [...word].length), 1);
  return Math.max(10, Math.min(16, r / 4.2, (r * 1.62) / (longest * 0.58)));
}
