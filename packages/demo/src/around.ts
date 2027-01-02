// cspell:ignore Castelo Avenida Esplanada
// What the widgets of a page read (ADR-0260) and that a recording has not: the weather is made up, as nothing leaves the
// page of a visitor, and it says nothing true of these cities.

import { RATED } from "@bragnan/client/pages";
import type { Item } from "./contract";
import type { State } from "./state";

const V1 = "/api/v1";
const DAY_MS = 86_400_000;

const PLACES = [
  { name: "Lisbon", region: "Lisbon", country: "Portugal", lat: 38.72, lon: -9.13 },
  { name: "Paris", region: "Île-de-France", country: "France", lat: 48.85, lon: 2.35 },
  { name: "Montréal", region: "Quebec", country: "Canada", lat: 45.51, lon: -73.59 },
  { name: "Tokyo", region: "Tokyo", country: "Japan", lat: 35.69, lon: 139.69 },
];
export const LISBON = { place: "Lisbon", lat: PLACES[0]!.lat, lon: PLACES[0]!.lon };

/** What to see there: real places, where they are. */
export const SIGHTS = [
  { name: "São Jorge Castle", address: "Rua de Santa Cruz do Castelo, Lisbon", lat: 38.7139, lon: -9.1335 },
  { name: "Senhora do Monte viewpoint", address: "Largo Monte, Lisbon", lat: 38.7191, lon: -9.1328 },
  { name: "Belém Tower", address: "Avenida Brasília, Lisbon", lat: 38.6916, lon: -9.216 },
  { name: "Lisbon Oceanarium", address: "Esplanada Dom Carlos I, Lisbon", lat: 38.7635, lon: -9.0937 },
];

/** Code, low, high and chance of rain, from today on. */
const DAYS = [
  [1, 11, 18, 5],
  [0, 12, 19, 0],
  [3, 12, 17, 20],
  [61, 11, 15, 80],
  [2, 10, 16, 15],
  [0, 11, 18, 0],
] as const;

const RATES: Record<string, number> = {
  EUR: 1,
  USD: 1.2,
  GBP: 0.85,
  CHF: 0.95,
  JPY: 170,
  CAD: 1.6,
  AUD: 1.75,
};

/** What two made-up sites published: title, first words, hours ago. */
const SITES: Record<string, { name: string; items: [title: string, about: string | null, ago: number][] }> = {
  "post.example": {
    name: "The Riverside Post",
    items: [
      [
        "The old market hall opens again in spring",
        "Twenty stalls, a kitchen for everyone and a roof made of glass: the work ends in March.",
        3,
      ],
      [
        "Twelve kilometres of new cycle paths along the river",
        "The first part, from the station to the mill, opens this month.",
        27,
      ],
      ["The library now opens on Sundays", "From 10 to 4, with a story for children at 11.", 52],
    ],
  },
  "gardener.example": {
    name: "Notes of a gardener",
    items: [
      ["What to sow before the last frosts", "Broad beans, peas and spinach do not mind the cold.", 20],
      ["Roses: when to prune, and how short", null, 74],
    ],
  },
};
export const READ_SITES = Object.keys(SITES).map((host) => `https://${host}/`);
/** Said in the place of the news of a site that somebody typed: nothing is asked of it. */
const ELSE = "What this site publishes would be here: the demo reads no site.";

function news(address: string, now: number): unknown {
  const host = URL.canParse(address) ? new URL(address).hostname : address;
  const { name, items } = SITES[host] ?? { name: host, items: [[ELSE, null, 0] as const] };
  return {
    name,
    items: items.map(([title, about, ago], i) => ({
      title,
      about,
      url: host in SITES ? `https://${host}/${i + 1}` : address,
      at: new Date(now - ago * 3_600_000).toISOString(),
    })),
  };
}

const plain = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

export function around(url: URL, state: State, now: number): unknown {
  switch (url.pathname) {
    case `${V1}/weather/places`: {
      const q = plain(url.searchParams.get("q") ?? "").trim();
      return PLACES.filter((p) => plain(`${p.name} ${p.country}`).includes(q));
    }
    case `${V1}/places`: {
      const q = plain(url.searchParams.get("q") ?? "").trim();
      return SIGHTS.filter((p) => plain(`${p.name} ${p.address}`).includes(q));
    }
    case `${V1}/weather`:
      return {
        temperature: 17,
        feels_like: 16,
        wind: 14,
        code: 1,
        daylight: true,
        days: DAYS.map(([code, low, high, rain], i) => ({
          day: new Date(now + i * DAY_MS).toISOString().slice(0, 10),
          code,
          low,
          high,
          rain,
        })),
      };
    case `${V1}/news`:
      return news(url.searchParams.get("url") ?? "", now);
    // Round numbers, true of no day.
    case `${V1}/rates`:
      return {
        day: new Date(now).toISOString().slice(0, 10),
        per_euro: Object.fromEntries(RATED.map((code) => [code, RATES[code] ?? 10])),
      };
    // No server asks the site here: nobody knows whether it can be shown.
    case `${V1}/framing`:
      return { allowed: null };
    // No account can be connected here.
    case `${V1}/mail/unread`:
      return { messages: [], failed: [], accounts: 0 };
    // No picture of a visitor is here.
    case `${V1}/files/on-this-day`:
      return { pictures: [], around: false };
    case `${V1}/files`:
      return url.searchParams.get("recent") === "true" ? recent(state) : undefined;
    case `${V1}/usage`:
      // The last days, however many are asked: the recording is younger than a month.
      return state.keysOf(url.pathname).length > 0
        ? state.entries.get(state.keysOf(url.pathname)[0]!)?.body
        : undefined;
    default:
      return undefined;
  }
}

/** The files of every folder, the last changed first. */
function recent(state: State): unknown {
  const root = state.object(`${V1}/files`);
  if (!root) return undefined;
  const files = new Map<unknown, Item>();
  for (const k of state.keysOf(`${V1}/files`)) {
    const body = state.entries.get(k)?.body as { files?: Item[] } | undefined;
    for (const f of body?.files ?? []) if (typeof f.deleted_at !== "string") files.set(f.id, f);
  }
  const last = (f: Item) => String(f.updated_at);
  const newest = [...files.values()].sort((a, b) => last(b).localeCompare(last(a)));
  return { ...root, folder: null, path: [], folders: [], files: newest };
}
