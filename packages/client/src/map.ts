/** The world an answer shows (ADR-0093): where a place is on it. Its countries are in `world.json`. */
export const WORLD = { width: 1000, height: 440 };

const HALF_WIDTH = Math.PI * 0.8707;
const SCALE = WORLD.width / (2 * HALF_WIDTH);
/** The north of the map; Antarctica is left out. */
const TOP = rawY((84 * Math.PI) / 180) * SCALE;

// Natural Earth I, by Tom Patterson: nothing at the poles is stretched out of shape.
function rawY(phi: number): number {
  const p2 = phi * phi;
  const p4 = p2 * p2;
  return phi * (1.007226 + p2 * (0.015085 + p4 * (-0.044475 + 0.028874 * p2 - 0.005916 * p4)));
}
function rawX(lambda: number, phi: number): number {
  const p2 = phi * phi;
  const p4 = p2 * p2;
  return lambda * (0.8707 - 0.131979 * p2 + p4 * (-0.013791 + p4 * (0.003971 * p2 - 0.001529 * p4)));
}

/** Where a latitude and a longitude are, in a map of `WORLD`'s size. */
export function project(lat: number, lng: number): [number, number] {
  const phi = (lat * Math.PI) / 180;
  const lambda = (lng * Math.PI) / 180;
  return [WORLD.width / 2 + rawX(lambda, phi) * SCALE, TOP - rawY(phi) * SCALE];
}

/** The countries of `world.json`: the shapes of those with one, a place for the smallest. */
export interface World {
  shapes: Record<string, string>;
  dots: Record<string, number[]>;
}

/** As close as the shapes of the countries bear. */
const CLOSEST = 130;

/** The corners of the largest piece of a country: islands an ocean away do not widen the map. */
function mainland(shape: string): number[][] {
  const pieces = shape
    .split("M")
    .filter(Boolean)
    .map((piece) => {
      const numbers = (piece.match(/-?[\d.]+/g) ?? []).map(Number);
      const [xs, ys] = [numbers.filter((_, i) => i % 2 === 0), numbers.filter((_, i) => i % 2 === 1)];
      return [
        [Math.min(...xs), Math.min(...ys)],
        [Math.max(...xs), Math.max(...ys)],
      ];
    });
  const size = ([a, b]: number[][]) => (b![0]! - a![0]!) * (b![1]! - a![1]!);
  return pieces.reduce((a, b) => (size(b) > size(a) ? b : a));
}

/** The part of the world that matters to a map, in the shape of its frame: x, y, width, height. */
export function framed(
  points: readonly { lat: number; lng: number }[],
  countries: readonly { code: string }[],
  world: World | null,
): [number, number, number, number] {
  const seen: number[][] = points.map((p) => project(p.lat, p.lng));
  for (const { code } of countries) {
    const shape = world?.shapes[code];
    if (shape) seen.push(...mainland(shape));
    else if (world?.dots[code]) seen.push(world.dots[code]);
  }
  if (seen.length === 0) return [0, 0, WORLD.width, WORLD.height];
  const [xs, ys] = [seen.map((p) => p[0]!), seen.map((p) => p[1]!)];
  const [left, right, top, bottom] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  const ratio = WORLD.width / WORLD.height;
  const w = Math.min(WORLD.width, Math.max(CLOSEST, (right - left) * 1.3, (bottom - top) * 1.3 * ratio));
  const h = w / ratio;
  const within = (from: number, size: number, whole: number) => Math.max(0, Math.min(whole - size, from));
  return [
    within((left + right - w) / 2, w, WORLD.width),
    within((top + bottom - h) / 2, h, WORLD.height),
    w,
    h,
  ];
}

/** How strong the shade of a country is, from 0 to 1. */
export function shades(countries: readonly { value?: number }[]): (value?: number) => number {
  const values = countries.flatMap((c) => (c.value === undefined ? [] : [c.value]));
  const [low, high] = [Math.min(...values), Math.max(...values)];
  return (value) =>
    value === undefined || high === low ? 0.7 : 0.22 + ((value - low) / (high - low)) * 0.68;
}

/** A public map of one place, for who wants its streets. */
export const mapLink = ({ lat, lng }: { lat: number; lng: number }) =>
  `https://www.openstreetmap.org/?mlat=${lat}&mlon=${lng}#map=13/${lat}/${lng}`;
