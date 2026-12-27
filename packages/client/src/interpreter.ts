/** Two people, two languages, one device (ADR-0201): what the web and the phone share of it. */

import languages from "../../reference/languages.json";

export interface Language {
  /** ISO 639-1, such as `fr`. */
  code: string;
  /** Its English name. */
  name: string;
  /** Its own name, when it is another one. */
  own?: string;
}

export const LANGUAGES: readonly Language[] = languages;

/** The most that is interpreted at once, as the server counts it: a few minutes of speech. */
export const MAX_CHARACTERS = 4000;

/** Who speaks: the person the device belongs to, or the one across from them. */
export type Side = 0 | 1;
export type Pair = readonly [string, string];

export const other = (side: Side): Side => (side === 0 ? 1 : 0);

const known = (code: unknown): code is string => LANGUAGES.some((l) => l.code === code);

/** The name a language has among those who speak it: what somebody who reads nothing else looks for. */
export function ownName(code: string): string {
  const l = LANGUAGES.find((x) => x.code === code);
  return l?.own ?? l?.name ?? code;
}

/** The two languages kept on this device, or that of the app and the one most people meet elsewhere. */
export function pairFrom(kept: unknown, mine: string): Pair {
  if (Array.isArray(kept) && kept.length === 2 && known(kept[0]) && known(kept[1]) && kept[0] !== kept[1])
    return [kept[0], kept[1]];
  return [mine, mine === "en" ? "es" : "en"];
}

/** Another language on one side. That of the other side: the two change places. */
export function withLanguage(pair: Pair, side: Side, code: string): Pair {
  const there = pair[other(side)];
  const next = code === there ? pair[side] : there;
  return side === 0 ? [code, next] : [next, code];
}

/** The regions of Bragnan's own languages where the most likely one is not theirs. */
const REGIONS: Record<string, string> = { pt: "pt-PT", no: "nb-NO" };

/** A language as recognitions and voices name it: with the region where most people speak it. */
export function speechTag(code: string): string {
  if (REGIONS[code]) return REGIONS[code];
  try {
    const { language, region } = new Intl.Locale(code).maximize();
    return region ? `${language}-${region}` : code;
  } catch {
    return code;
  }
}

/** Whether a voice speaks a language: `fr-CA` and `fr_FR` speak `fr`. */
export function speaks(voice: string, code: string): boolean {
  const base = (tag: string) => {
    const l = tag.toLowerCase().split(/[-_]/)[0] ?? "";
    // The two writings of Norwegian are spoken by the same voices, and Filipino is Tagalog.
    return l === "nb" || l === "nn" ? "no" : l === "fil" ? "tl" : l;
  };
  return base(voice) === base(code);
}

/** What was said once, in both languages. */
export interface Line {
  /** The request that interprets it. */
  run: string;
  side: Side;
  /** The languages it was said in and into: they may be changed afterwards. */
  pair: Pair;
  said: string;
  /** The same thing for the other person; null until it is known. */
  interpreted: string | null;
}

/** What a side reads of a line: their own words, or what the other person said in their language. */
export const readBy = (line: Line, side: Side): string | null =>
  line.side === side ? line.said : line.interpreted;
