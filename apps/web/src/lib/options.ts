import type { ReactNode } from "react";

/** One choice of a list (`components/Select.tsx`). */
export type Option = {
  value: string;
  label: string;
  disabled?: boolean;
  icon?: ReactNode;
  /** A second line: what the option is, or why it is off. */
  hint?: string;
  /** Other words that find it. */
  keywords?: string;
  /** Stays in the list whatever is searched ("Another provider"). */
  always?: boolean;
};
export type OptionGroup = { group: string; items: Option[] };
export type OptionData = readonly (Option | OptionGroup)[];

/** From this many options, a list can be searched. */
export const SEARCH_FROM = 7;

/** Every option, out of its group. */
export const optionsOf = (data: OptionData): Option[] => data.flatMap((x) => ("group" in x ? x.items : [x]));

export const hasSearch = (data: OptionData) => optionsOf(data).length >= SEARCH_FROM;

/** Lower case, without accents: "sao" finds "São Paulo". */
const fold = (s: string) =>
  s
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();

/** The options that have every word of the search, in their own order; empty groups go. */
export function filterOptions(
  data: OptionData,
  search: string,
  filter?: (option: Option, search: string) => boolean,
): (Option | OptionGroup)[] {
  const words = fold(search).split(/\s+/).filter(Boolean);
  const matches = (o: Option, group = "") => {
    if (o.always || !words.length) return true;
    if (filter) return filter(o, search);
    const text = fold([o.label, o.hint, o.keywords, group].filter(Boolean).join(" "));
    return words.every((w) => text.includes(w));
  };
  return data.flatMap((x): (Option | OptionGroup)[] => {
    if (!("group" in x)) return matches(x) ? [x] : [];
    const items = x.items.filter((o) => matches(o, x.group));
    return items.length ? [{ ...x, items }] : [];
  });
}
