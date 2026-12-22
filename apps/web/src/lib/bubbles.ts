/** Circles side by side, the biggest first: where the topics are on the canvas (ADR-0119). */
export interface Bubble {
  x: number;
  y: number;
  r: number;
}

const GAP = 6;
const SMALLEST = 34;
const BIGGEST = 84;

/** A topic's circle grows with its requests: their number is its area, up to a limit. */
export function radiusOf(requests: number): number {
  return Math.min(BIGGEST, SMALLEST + 10 * Math.sqrt(Math.max(0, requests - 1)));
}

/**
 * Lays circles out in a box of this width, in the order given: each goes as high as it can, then as close to
 * the middle. The height follows. The same sizes always give the same places.
 */
export function packed(radii: readonly number[], width: number): { places: Bubble[]; height: number } {
  const places: Bubble[] = [];
  for (const wanted of radii) {
    const r = Math.min(wanted, Math.max(8, width / 2 - GAP));
    let best: Bubble | null = null;
    // For each column, the first height where nothing is in the way.
    const from = r;
    const to = Math.max(from, width - r);
    const step = Math.max(4, (to - from) / 60);
    for (let x = from; x <= to + 0.01; x += step) {
      let y = r;
      for (let moved = true; moved;) {
        moved = false;
        for (const p of places) {
          const reach = p.r + r + GAP;
          const dx = x - p.x;
          if (Math.abs(dx) >= reach) continue;
          const dy = Math.sqrt(reach * reach - dx * dx);
          if (y > p.y - dy + 1e-6 && y < p.y + dy - 1e-6) {
            y = p.y + dy;
            moved = true;
          }
        }
      }
      const middle = Math.abs(x - width / 2);
      const bestMiddle = best ? Math.abs(best.x - width / 2) : 0;
      if (!best || y < best.y - 1 || (Math.abs(y - best.y) <= 1 && middle < bestMiddle)) best = { x, y, r };
    }
    places.push(best!);
  }
  const height = places.reduce((h, p) => Math.max(h, p.y + p.r), 0);
  return { places, height: Math.ceil(height) };
}
