/** What the page of the streets is told, and what it says back (ADR-0280). */

/** Where the streets come from: the only address outside this Bragnan that the page may ask. */
export const STREETS = { name: "OpenFreeMap", origin: "https://tiles.openfreemap.org" } as const;
/** The page, whose address does not change with a version: an app installed long ago finds it. */
export const PAGE = "/maps/streets.html";
/**
 * How long the page has to say that it is ready, and then the map to have its style: after that it has failed. A page
 * that cannot even start, in a phone whose browser is too old for the map, says nothing by itself.
 */
export const PATIENCE_MS = 15_000;

export interface Spot {
  lat: number;
  lng: number;
  label: string;
}

export interface Streets {
  points: Spot[];
  /** Where the person is, when their device says so: it moves without the map being drawn again (`here`). */
  here?: Spot | null;
  /** The points in their order are the stops of a way: a line goes from one to the next. */
  way: boolean;
  dark: boolean;
  /** The names of towns and countries are written in this one when the map has them. */
  language: string;
  /** The words of the buttons, by the names the library gives them. */
  words: Record<string, string>;
}

export type Order = { show: Streets } | { go: number } | { here: Spot | null };
export type News = { news: "ready" | "failed" } | { news: "chosen"; point: number };

/** What came from the page, or nothing: other scripts write to a window too. */
export function newsOf(data: unknown): News | null {
  if (typeof data !== "object" || data === null || !("news" in data)) return null;
  const { news } = data;
  if (news === "ready" || news === "failed") return { news };
  return news === "chosen" && "point" in data && Number.isInteger(data.point)
    ? { news, point: data.point as number }
    : null;
}

/** An expression of the style that writes a name, in the language asked for first. */
export function named(field: unknown, language: string): unknown {
  // Those that write a number (the one of a road) stay as they are.
  if (!JSON.stringify(field ?? null).includes('"name')) return field;
  return ["coalesce", ["get", `name:${language}`], field];
}
