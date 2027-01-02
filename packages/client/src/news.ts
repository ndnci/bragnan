// What several sites published, put together for the web and the phone (ADR-0305). The server reads each site
// (`crates/agent/src/news.rs`).

import type { Schemas } from "@bragnan/sdk";
import { siteAddress } from "./pages";

/** Sites of one widget at most, and the longest address (`MAX_FEEDS`, `MAX_FEED` of `crates/pages/src/kinds.rs`). */
export const MOST_FEEDS = 12;
const LONGEST = 500;
/** What one widget shows at most: of them all, and of each of several sites, so that none hides the others. */
const MOST_SHOWN = 60;
const MOST_OF_ONE = 20;

/** The address of a site whose news are read, as the server keeps it; `null` when it is not one. */
export function feedAddress(typed: string): string | null {
  const bare = typed
    .trim()
    .replace(/^feed:(\/\/)?/i, "")
    .replace(/^http:\/\//i, "https://");
  const url = siteAddress(bare);
  return url?.startsWith("https://") && url.length <= LONGEST && new URL(url).hostname.includes(".")
    ? url
    : null;
}

export interface Story {
  key: string;
  title: string;
  url: string | null;
  about: string | null;
  at: string | null;
  /** The name of its site. */
  site: string;
}

/** The last one first. What several sites give is there once; what has no date comes after the others, as its site orders it. */
export function storiesOf(sites: readonly Schemas["News"][]): Story[] {
  const seen = new Set<string>();
  const each = sites.length > 1 ? MOST_OF_ONE : MOST_SHOWN;
  const all = sites.flatMap(({ name, items }) =>
    items.slice(0, each).flatMap(({ title, url = null, about = null, at = null }) => {
      const key = url ?? `${name} ${title}`;
      if (seen.has(key)) return [];
      seen.add(key);
      return [{ key, title, url, about, at, site: name }];
    }),
  );
  const when = (s: Story) => (s.at ? Date.parse(s.at) : -Infinity);
  // Two without a date are equal: the order they came in is kept.
  return all.sort((a, b) => (when(a) === when(b) ? 0 : when(b) - when(a))).slice(0, MOST_SHOWN);
}
