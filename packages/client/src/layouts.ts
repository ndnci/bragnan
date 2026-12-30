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
  /** One that somebody made (ADR-0259): its settings, and the name its owner gave it. */
  made?: Made;
  name?: string;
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

/** An arrangement made by a person, as the server gives it. */
export interface OwnLayout {
  id: string;
  name: string;
  /** Every setting, always written the same way: two that look the same are the same text. */
  settings: string;
}

/** What one is made of (ADR-0259), each with its values: the first one is the usual one. */
export const MADE: readonly { id: string; phone: boolean; values: readonly string[] }[] = contract.made;
export type Made = Readonly<Record<string, string>>;
const USUAL: Made = Object.fromEntries(MADE.map((m) => [m.id, m.values[0]!]));

/** Settings with what would change nothing at its usual value, as `crates/core/src/layouts.rs` keeps them. */
export function settled(made: Made): Made {
  const all = { ...USUAL, ...made };
  if (all.answer === "side")
    return { ...all, flow: "thread", sphere: all.sphere === "side" ? "above" : all.sphere! };
  return all.flow === "thread" ? { ...all, fit: USUAL.fit! } : all;
}
export const madeText = (made: Made) => {
  const all = settled(made);
  return MADE.map(({ id }) => `${id}=${all[id]}`).join(",");
};
/** Read back; a setting or a value of a later version of the server has its usual value. */
export function madeOf(text: string): Made {
  const said = new Map(text.split(",").map((part) => part.split("=", 2) as [string, string]));
  return settled(
    Object.fromEntries(
      MADE.map(({ id, values }) => [id, values.find((v) => v === said.get(id)) ?? values[0]!]),
    ),
  );
}

/** What an arrangement of the list would be made of: where making one's own starts from. */
export function settingsOf(layout: Layout): Made {
  if (layout.made) return layout.made;
  const focus = layout.id === "focus";
  return settled({
    flow: layout.flow,
    list: layout.list === "column" ? "left" : layout.list,
    sphere: !layout.sphere ? "none" : layout.split === "sphere" ? "side" : "above",
    answer: layout.split === "answer" ? "side" : "here",
    width: focus ? "wide" : "usual",
    swipe: focus ? "yes" : "no",
  });
}

const OWN = "own:";
const OF_ADMINISTRATORS = "made:";
export const ownChoice = ({ id }: Pick<OwnLayout, "id">) => OWN + id;
export const instanceChoice = (made: Made) => OF_ADMINISTRATORS + madeText(made);

/** An arrangement on a wide screen, from its settings. */
export function layoutFrom(id: string, made: Made, name?: string): Layout {
  const { flow, sphere, list, answer } = made as Record<string, string>;
  return {
    id,
    name,
    made,
    flow: flow!,
    sphere: sphere !== "none",
    list: list === "left" || list === "right" ? "column" : list!,
    split: sphere === "side" ? "sphere" : answer === "side" ? "answer" : "none",
    zones: zonesOf(made),
  };
}

/** The one a choice names, when it was made by somebody. */
function madeBy(choice: string | undefined, own: readonly OwnLayout[]): Layout | undefined {
  if (choice?.startsWith(OF_ADMINISTRATORS))
    return layoutFrom(choice, madeOf(choice.slice(OF_ADMINISTRATORS.length)));
  const one = own.find((l) => ownChoice(l) === choice);
  return one && layoutFrom(ownChoice(one), madeOf(one.settings), one.name);
}

/** The arrangement on screen, from what the person chose, what they made and what the instance starts with. */
export function layoutOf(
  chosen: string | undefined,
  instance: string | undefined,
  own: readonly OwnLayout[] = [],
): Layout {
  const find = (id: string | undefined) => LAYOUTS.find((l) => l.id === id) ?? madeBy(id, own);
  // One from a later version of the server, or one deleted a moment ago: the one of the instance, then the usual one.
  return (chosen === OF_THE_INSTANCE ? undefined : find(chosen)) ?? find(instance) ?? LAYOUTS[0]!;
}

/** What is left on a phone of an arrangement somebody made: nothing is side by side there. */
export function onPhone(layout: Layout): Layout {
  const made = phoneMade(layout.made!);
  return { ...layout, made, list: "button", split: "none", zones: zonesOf(made, { phone: true }) };
}
/** The settings that mean something on a phone, the others at their usual value. */
export function phoneMade(made: Made): Made {
  const kept = MADE.map(({ id, phone, values }) => [id, phone ? made[id]! : values[0]!]);
  const all: Made = Object.fromEntries(kept);
  return settled(all.sphere === "side" ? { ...all, sphere: "above" } : all);
}

/** The arrangement on a phone, from what the person chose for it and what they have on a wide screen. */
export function phoneLayoutOf(
  chosen: string | undefined,
  wide: Layout,
  own: readonly OwnLayout[] = [],
): Layout {
  const made = madeBy(chosen, own);
  if (made) return onPhone(made);
  const listed = PHONES.find((l) => l.id === chosen);
  if (!listed && wide.made) return onPhone(wide);
  return (
    listed ??
    PHONES.find((l) => l.id === wide.id) ??
    // Side by side is for wide screens: what is left of it there.
    PHONES.find((l) => l.flow === wide.flow && l.sphere === wide.sphere) ??
    PHONES[0]!
  );
}

/** Whether the sphere is there, from what the person said of it. One somebody made says it itself. */
export const withSphere = (layout: Layout, said: string | undefined) =>
  layout.made ? layout.sphere : said === "on" || (said !== "off" && layout.sphere);

/** How wide the conversation may be, in pixels, by the setting `width`. */
export const COLUMNS: Readonly<Record<string, number>> = { usual: 680, narrow: 560, wide: 940, full: 1600 };
/** Pixels of a screen of 1440 in one unit of `FRAME`. */
const UNIT = 1440 / FRAME.width;

/**
 * Where each part is, in `FRAME` or `PHONE_FRAME`: what is drawn of an arrangement somebody makes. `rest`: before
 * anything was asked, with the greeting; otherwise with a conversation.
 */
export function zonesOf(made: Made, { phone = false, rest = false } = {}): Zone[] {
  const { flow, list, sphere, answer, greeting, box, steps, width } = made as Record<string, string>;
  const zones: Zone[] = [];
  const put = (kind: string, ...at: number[]) =>
    zones.push({ kind, at: at.map((n) => Math.round(n * 10) / 10) });
  const frame = phone ? PHONE_FRAME : FRAME;
  let from = 0;
  let to: number = frame.width;
  // The room of the list: the conversation is in the middle of the screen while it does not touch it.
  const wanted = Math.min(COLUMNS[width!]! / UNIT, frame.width);
  if (!phone && (list === "left" || list === "right")) {
    const at = list === "left" ? 0 : to - 12.4;
    put("panel", at, 0, 12.4, 40);
    put("list", at + 1.4, 6, 9.6, 31);
    if (list === "left") from = 12.4;
    else to -= 12.4;
  } else if (!phone && list === "beside") {
    put("list", 2, 8, 10.4, 24);
    if (wanted > 38 || (!rest && sphere === "side") || answer === "side") from = 12.4;
  }
  const side = !phone && !rest && answer === "side";
  if (side) {
    to -= 26;
    put("panel", to, 0, 26, 40);
    if (steps === "open") put("steps", to + 1.5, 4, 14, 2);
    const top = steps === "open" ? 7.5 : 4;
    put("answer", to + 1.5, top, 23, 38 - top);
  }
  const margin = phone ? 1 : 1.5;
  const aside = !phone && !rest && sphere === "side";
  if (aside) {
    put("sphere", from + 4, 14, 8, 8);
    put("steps", from + 2, 25, 12, 2);
    from += 15;
  }
  const wide = Math.min(wanted, to - from - 2 * margin);
  const left = from + (to - from - wide) / 2;
  const middle = left + wide / 2;
  const foot = phone ? 4 : 5;
  const boxAt = rest && !phone && box === "middle" ? 24 : frame.height - foot - 2;
  if (rest) {
    const big = sphere === "small" ? 5 : sphere === "none" ? 0 : phone ? 12 : boxAt < 30 ? 12 : 17;
    const said = greeting === "hidden" ? 0 : 2.4;
    const high = big + (big && said ? 1.5 : 0) + said;
    let y = Math.max(3, (boxAt + (phone ? 2 : 0) - high) / 2);
    if (big) put("sphere", middle - big / 2, y, big, big);
    y += big ? big + 1.5 : 0;
    if (said) put("greeting", middle - (phone ? 8 : 8.5), y, phone ? 16 : 17, said);
    put("box", left, boxAt, wide, foot);
    return zones;
  }
  let y = phone ? 4 : 3;
  if (!aside && sphere !== "none") {
    const big = sphere === "small" ? (phone ? 3.6 : 4.4) : flow === "thread" ? 5.6 : phone ? 6 : 8;
    put("sphere", middle - big / 2, y, big, big);
    y += big + 1.4;
  }
  const end = boxAt - 1.5;
  const exchange = (until: number, last: boolean) => {
    const asked = Math.min(wide * 0.52, 15);
    put("question", flow === "thread" ? left + wide - asked : middle - asked / 2, y, asked, 2);
    y += 3;
    // The one on screen is whole beside: a word in the thread says so.
    if (side && last) return put("brief", left, y, Math.min(wide * 0.6, 9), 2);
    if (last && steps === "open" && !aside) {
      put("steps", left, y, Math.min(wide, 14), 2);
      y += 3;
    }
    put("answer", left, y, wide, until - y);
    y = until + 1.6;
  };
  if (flow === "thread") exchange(y + (end - y) * 0.42, false);
  exchange(end, true);
  put("box", left, boxAt, wide, foot);
  return zones;
}

/** What the home screen shows, on a screen of this width; `request`: there is one on it. */
export function arrangement(
  layout: Layout,
  { wide, request, menu }: { wide: boolean; request: boolean; menu: boolean },
) {
  const split = wide && request ? layout.split : "none";
  return {
    threaded: layout.flow === "thread",
    /** The thread, and the answer of the request on screen beside it. */
    apart: split === "answer",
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
