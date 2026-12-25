/** The arrangements of the home screen (ADR-0156), for the web and the phone: what `contracts/layouts.json` lists,
 * which one a person has, and finding one. */

import contract from "../../../contracts/layouts.json";
import { fold } from "./table";

export interface Zone {
  kind: string;
  /** Left, top, width and height, in a frame of `FRAME`. */
  at: number[];
}
export interface Layout {
  id: string;
  flow: string;
  sphere: boolean;
  /** The requests: beside the sphere, in a column of their own, or behind a button. */
  list: string;
  /** What a wide screen puts side by side: `none`, the `sphere` and the answer, or the thread and its `answer` (`joined`: with no line). */
  split: string;
  zones: readonly Zone[];
}

export const LAYOUTS: readonly Layout[] = contract.layouts;
export const FRAME = { width: 64, height: 40 } as const;

/** Those that differ on a phone, where nothing is side by side, with a drawing of their own. */
export const PHONES: readonly Layout[] = contract.phones.map(({ id, zones }) => ({
  ...LAYOUTS.find((l) => l.id === id)!,
  list: "button",
  split: "none",
  zones,
}));
export const PHONE_FRAME = { width: 24, height: 40 } as const;

/** Follows the instance, whatever its administrators choose. */
export const OF_THE_INSTANCE = "instance";
/** On a phone, follows the arrangement of the wide screen. */
export const SAME = "same";

/** The arrangement on screen, from what the person chose and what the instance starts with. */
export function layoutOf(chosen: string | undefined, instance: string | undefined): Layout {
  const id = !chosen || chosen === OF_THE_INSTANCE ? instance : chosen;
  // One from a later version of the server: the usual one.
  return LAYOUTS.find((l) => l.id === id) ?? LAYOUTS[0]!;
}

/** The arrangement on a phone, from what the person chose for it and what they have on a wide screen. */
export function phoneLayoutOf(chosen: string | undefined, wide: Layout): Layout {
  return (
    PHONES.find((l) => l.id === chosen) ??
    PHONES.find((l) => l.id === wide.id) ??
    // Side by side is for wide screens: what is left of it there.
    PHONES.find((l) => l.flow === wide.flow && l.sphere === wide.sphere) ??
    PHONES[0]!
  );
}

/** Whether the sphere is there, from what the person said of it. */
export const withSphere = (layout: Layout, said: string | undefined) =>
  said === "on" || (said !== "off" && layout.sphere);

/** What the home screen shows, on a screen of this width; `request`: there is one on it. */
export function arrangement(
  layout: Layout,
  { wide, request, menu }: { wide: boolean; request: boolean; menu: boolean },
) {
  const split = wide && request ? layout.split : "none";
  return {
    threaded: layout.flow === "thread",
    /** The thread, and the answer of the request on screen beside it. */
    apart: split === "answer" || split === "joined",
    /** The sphere on the left of the answer. The menu around it needs the whole width. */
    aside: split === "sphere" && !menu,
    /** The requests are always in sight. */
    listed: wide && layout.list !== "button",
  };
}

/** What tells them apart, by subject: two traits of one subject widen what is found, two subjects narrow it. */
const TRAITS = {
  one: ["flow", (l: Layout) => l.flow === "one"],
  thread: ["flow", (l: Layout) => l.flow === "thread"],
  sphere: ["sphere", (l: Layout) => l.sphere],
  noSphere: ["sphere", (l: Layout) => !l.sphere],
  oneColumn: ["columns", (l: Layout) => l.split === "none"],
  sideBySide: ["columns", (l: Layout) => l.split !== "none"],
} as const;
export type Trait = keyof typeof TRAITS;

/** The traits worth a filter: some have it, some do not. */
export function traitsOf(layouts: readonly Layout[]): Trait[] {
  return (Object.keys(TRAITS) as Trait[]).filter((trait) => {
    const having = layouts.filter(TRAITS[trait][1]).length;
    return having > 0 && having < layouts.length;
  });
}

/** Those whose words hold every word looked for, and that have the traits asked for. */
export function findLayouts(
  layouts: readonly Layout[],
  words: string,
  traits: readonly Trait[],
  textOf: (layout: Layout) => string,
): Layout[] {
  const looked = fold(words).split(/\s+/).filter(Boolean);
  const subjects = new Set(traits.map((trait) => TRAITS[trait][0]));
  return layouts.filter((layout) => {
    const text = fold(textOf(layout));
    return (
      looked.every((word) => text.includes(word)) &&
      [...subjects].every((subject) =>
        traits.some((trait) => TRAITS[trait][0] === subject && TRAITS[trait][1](layout)),
      )
    );
  });
}

/**
 * Those the assistant suggests (`POST /me/layouts/suggest`), line by line: `- classic: why it suits`. Lines still
 * being written wait for their end; `rest` is what it said besides.
 */
export function suggestedLayouts(text: string, layouts: readonly Layout[]) {
  const suggested: { layout: Layout; why: string }[] = [];
  const rest: string[] = [];
  for (const line of text.split("\n")) {
    const m = /^\s*(?:[-*]|\d+[.)])?\s*[`*"]*([a-z]+(?:-[a-z]+)*)[`*"]*\s*[:：–]\s*(.+)$/.exec(line);
    const layout = m && layouts.find((l) => l.id === m[1]);
    if (layout) {
      if (!suggested.some((s) => s.layout === layout)) suggested.push({ layout, why: m[2]!.trim() });
    } else if (line.trim() && !/^\s*[-*]?\s*[`*"]*[a-z-]*$/.test(line)) rest.push(line.trim());
  }
  return { suggested, rest: rest.join("\n") };
}
