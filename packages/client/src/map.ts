import type { Way } from "./views";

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

/** A name on the map, and whether it is written before its place: near the end of the map, there is no room after it. */
export interface Name {
  text: string;
  before: boolean;
}

/**
 * The name to write beside each place, or nothing when it would cover the one of a place already named: that one then says
 * how many more are there. `unit` is a pixel of the screen, in the units of the map; `box` is the part that is shown.
 */
export function namesOf(
  places: readonly { lat: number; lng: number; label: string }[],
  [left, , width]: readonly [number, number, number, number],
  unit: number,
): (Name | null)[] {
  const named: { from: number; to: number; y: number; i: number; before: boolean; more: number }[] = [];
  places.forEach(({ lat, lng, label }, i) => {
    const [x, y] = project(lat, lng);
    const before = x > left + width * 0.7;
    // As wide as its letters, with room for the number, and one line high.
    const wide = (label.length * 7 + 30) * unit;
    const [from, to] = before ? [x - wide, x] : [x, x + wide];
    const over = named.find((n) => from < n.to && n.from < to && Math.abs(y - n.y) < 17 * unit);
    if (over) over.more += 1;
    else named.push({ from, to, y, i, before, more: 0 });
  });
  return places.map(({ label }, i) => {
    const mine = named.find((n) => n.i === i);
    return mine ? { text: mine.more ? `${label} +${mine.more}` : label, before: mine.before } : null;
  });
}

/** How strong the shade of a country is, from 0 to 1. */
export function shades(countries: readonly { value?: number }[]): (value?: number) => number {
  const values = countries.flatMap((c) => (c.value === undefined ? [] : [c.value]));
  const [low, high] = [Math.min(...values), Math.max(...values)];
  return (value) =>
    value === undefined || high === low ? 0.7 : 0.22 + ((value - low) / (high - low)) * 0.68;
}

interface At {
  lat: number;
  lng: number;
}
const at = ({ lat, lng }: At) => `${lat},${lng}`;
const withQuery = (url: string, query: Record<string, string>) => `${url}?${new URLSearchParams(query)}`;

/** The maps a place or a way opens in; none is asked anything before the person presses. */
export const MAPS = {
  google: "Google Maps",
  apple: "Apple Maps",
  waze: "Waze",
  osm: "OpenStreetMap",
} as const;
export type MapApp = keyof typeof MAPS;
export interface MapLink {
  app: MapApp;
  url: string;
}

/** Whose data the addresses are, said under them as their license asks. The page of the streets says it by itself. */
export const CREDIT = {
  name: "© OpenStreetMap contributors",
  url: "https://www.openstreetmap.org/copyright",
};

/** One place, in each map. */
export function placeLinks(p: At & { label: string; address?: string }): MapLink[] {
  return [
    // With its name and its address, Google opens the page of the place; its position alone is a bare pin.
    {
      app: "google",
      url: withQuery("https://www.google.com/maps/search/", {
        api: "1",
        query: p.address ? `${p.label}, ${p.address}` : at(p),
      }),
    },
    { app: "apple", url: withQuery("https://maps.apple.com/", { ll: at(p), q: p.label }) },
    { app: "waze", url: withQuery("https://waze.com/ul", { ll: at(p), navigate: "yes" }) },
    {
      app: "osm",
      url: `https://www.openstreetmap.org/?mlat=${p.lat}&mlon=${p.lng}#map=17/${p.lat}/${p.lng}`,
    },
  ];
}

/** Stops between the two ends that Google takes. */
const GOOGLE_BETWEEN = 9;
const BY = {
  walk: { google: "walking", apple: "w", osm: "fossgis_osrm_foot" },
  bike: { google: "bicycling", apple: "b", osm: "fossgis_osrm_bike" },
  car: { google: "driving", apple: "d", osm: "fossgis_osrm_car" },
  transit: { google: "transit", apple: "r", osm: null },
} as const;

/**
 * The whole way, in the maps that take all its stops: they work out the streets themselves. Google goes by public
 * transport between two places only, and the others know no stop on the way.
 */
export function wayLinks(stops: readonly At[], way: Way): MapLink[] {
  const [from, to] = [stops[0], stops.at(-1)];
  if (stops.length < 2 || !from || !to) return [];
  const between = stops.slice(1, -1);
  const by = BY[way];
  const links: MapLink[] = [];
  if (between.length === 0 || (way !== "transit" && between.length <= GOOGLE_BETWEEN))
    links.push({
      app: "google",
      url: withQuery("https://www.google.com/maps/dir/", {
        api: "1",
        origin: at(from),
        destination: at(to),
        ...(between.length > 0 && { waypoints: between.map(at).join("|") }),
        travelmode: by.google,
      }),
    });
  if (between.length === 0) {
    links.push({
      app: "apple",
      url: withQuery("https://maps.apple.com/", { saddr: at(from), daddr: at(to), dirflg: by.apple }),
    });
    if (by.osm)
      links.push({
        app: "osm",
        url: withQuery("https://www.openstreetmap.org/directions", {
          engine: by.osm,
          route: `${at(from)};${at(to)}`,
        }),
      });
  }
  return links;
}

/** Between two places in kilometres, in a straight line. */
export function apart(a: At, b: At): number {
  const rad = (d: number) => (d * Math.PI) / 180;
  const half = (from: number, to: number) => Math.sin(rad(to - from) / 2) ** 2;
  const h = half(a.lat, b.lat) + Math.cos(rad(a.lat)) * Math.cos(rad(b.lat)) * half(a.lng, b.lng);
  return 2 * 6371 * Math.asin(Math.min(1, Math.sqrt(h)));
}

/** All its legs, in a straight line. */
export const straight = (stops: readonly At[]) =>
  stops.slice(1).reduce((sum, stop, i) => sum + apart(stops[i]!, stop), 0);
