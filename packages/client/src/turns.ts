// Whose turn it is (ADR-0304): people in an order, a rhythm, and what was passed or exchanged. The server does the same
// (`crates/pages/src/turns.rs`), and `contracts/turns.json` holds cases for both.

import { addDays } from "./calendar";
import { daysTo, type TileConfig, type TileItem } from "./pages";

/** How the turn goes on: every so many days, weeks or months, or when it is done. */
export const RHYTHMS = ["day", "week", "month", "done"] as const;
export type Rhythm = (typeof RHYTHMS)[number];
/** People of one widget, the words of what there is to do, and how many days, weeks or months at most (`crates/pages/src/turns.rs`). */
export const LEAST_PEOPLE = 2;
export const MOST_PEOPLE = 50;
export const DUTY_WORDS = 120;
export const MOST_EACH = 31;

/** What a widget keeps: where the order began, and what was exchanged since, by the number of the turn. */
export interface Turn {
  from: string;
  first?: string;
  /** Turns that are over, when they go by what is done. */
  count?: number;
  swaps?: { n: number; who: string }[];
  /** The last day it was done. */
  done?: string;
}

export interface TurnNow {
  who: TileItem;
  /** The first day of this turn and of the one after; none when it goes by what is done. */
  since: string | null;
  until: string | null;
  /** It has not begun yet. */
  ahead: boolean;
  /** Those after, each once, with the day it is theirs. */
  then: { who: TileItem; day: string | null }[];
}

export const rhythmOf = (config: TileConfig): Rhythm => RHYTHMS.find((r) => r === config.every) ?? "week";

/** The same day so many months later, or the last one of a shorter month. */
export function monthsLater(day: string, months: number): string {
  const [y = 0, m = 1, d = 1] = day.split("-").map(Number);
  const last = new Date(Date.UTC(y, m + months, 0)).getUTCDate();
  return new Date(Date.UTC(y, m - 1 + months, Math.min(d, last))).toISOString().slice(0, 10);
}

/** Those who take turns: without who has a closed account, or one that is out of reach (ADR-0308). */
export const taking = (config: TileConfig): TileItem[] => (config.items ?? []).filter((p) => !p.gone);

/** Whose turn it is on that day; nothing without people. */
export function turnNow(config: TileConfig, today: string): TurnNow | null {
  const people = taking(config);
  const turn = config.turn;
  if (!turn || people.length === 0) return null;
  const every = rhythmOf(config);
  const each = Math.max(1, config.each ?? 1);
  const days = each * (every === "week" ? 7 : 1);
  const starts = (n: number): string | null => {
    if (every === "done") return null;
    return every === "month" ? monthsLater(turn.from, n * each) : addDays(turn.from, n * days);
  };
  let now = 0;
  if (every === "done") now = turn.count ?? 0;
  else if (every === "month") {
    const months = (d: string) => Number(d.slice(0, 4)) * 12 + Number(d.slice(5, 7));
    now = Math.max(0, Math.floor((months(today) - months(turn.from)) / each));
    if (now > 0 && starts(now)! > today) now--;
  } else now = Math.max(0, Math.floor(daysTo(today, turn.from) / days));
  const begins = people.findIndex((p) => p.id === turn.first);
  const first = Math.max(0, begins);
  const on = (n: number): TileItem => {
    const swapped = turn.swaps?.find((s) => s.n === n)?.who;
    return people.find((p) => p.id !== undefined && p.id === swapped) ?? people[(first + n) % people.length]!;
  };
  const who = on(now);
  const then: TurnNow["then"] = [];
  for (let n = now + 1; n <= now + 2 * people.length && then.length < people.length - 1; n++) {
    const after = on(n);
    if (after !== who && !then.some((t) => t.who === after)) then.push({ who: after, day: starts(n) });
  }
  const since = starts(now);
  return { who, since, until: starts(now + 1), ahead: since !== null && since > today, then };
}

/** Somebody looked for with an `@` and not found: to be chosen in the list, or taken off. */
export const isStranger = (person: TileItem): boolean => !person.user && person.text.startsWith("@");

/** What it needs before it can be kept is there: without anyone said, it is the turn of the first, from today. */
export function turnsReady(config: TileConfig): boolean {
  const people = config.items ?? [];
  // A group can be one person for now: the others come to it later.
  const least = config.with?.length ? 1 : LEAST_PEOPLE;
  const enough = people.length >= least && people.length <= MOST_PEOPLE;
  return !!config.text?.trim() && enough && !people.some(isStranger);
}

/** Everyone who can open the page, among the groups of a widget (`with`); the others are ids of shared spaces. */
export const WHOLE_PAGE = "page";

/** What shows somebody: their picture, else a drawn avatar, else their initials. */
export interface PersonLook {
  drawn?: string | null;
  picture_url?: string | null;
}
/** Somebody with an account, and whom a form can name (`crates/pages/src/people.rs`). */
export interface PagePerson {
  user: string;
  name: string;
  avatar?: PersonLook;
}
export interface PagePeople {
  page: PagePerson[];
  spaces: { id: string; name: string; people: PagePerson[] }[];
}

/** The line of an account: the same on every device, before the server keeps it. */
export const lineOf = ({ user, name }: PagePerson): TileItem => ({
  id: user.replaceAll("-", "").slice(20),
  text: name,
  user,
});

const everyone = (offered: PagePeople | undefined): PagePerson[] => [
  ...(offered?.page ?? []),
  ...(offered?.spaces ?? []).flatMap((s) => s.people),
];

/** How each account looks, from what the widget and the lists of the form say. */
export const looksOf = (...all: (readonly PagePerson[] | undefined)[]): Map<string, PersonLook> =>
  new Map(all.flatMap((people) => (people ?? []).flatMap((p) => (p.avatar ? [[p.user, p.avatar]] : []))));

/** What is looked for among the accounts from what is typed, and whether only an account is meant (`@`). */
export function soughtIn(typed: string): { said: string; account: boolean } {
  const words = typed.trimStart();
  const account = words.startsWith("@");
  return { said: (account ? words.slice(1) : words).trim(), account };
}

/**
 * The people in what was typed or pasted, one per line or between commas: names, and the whole name of an account after an `@`
 * when only one has it. `left`: what is after an `@` and names nobody, to be chosen in the list.
 */
export function peopleTyped(
  text: string,
  offered: PagePeople | undefined,
): { people: TileItem[]; left: string } {
  const people: TileItem[] = [];
  const left: string[] = [];
  for (const part of text.split(/[\n,;]/)) {
    const { said, account } = soughtIn(part);
    if (!account) {
      if (said) people.push({ text: said });
      continue;
    }
    const called = everyone(offered).filter((p) => p.name.toLowerCase() === said.toLowerCase());
    const [one] = called;
    if (one && called.every((p) => p.user === one.user)) people.push(lineOf(one));
    else left.push(part.trim());
  }
  return { people, left: left.join(", ") };
}

/** Those a person chose, one by one: not those a group brings. */
export const chosenIn = (people: readonly TileItem[] | undefined): TileItem[] =>
  (people ?? []).filter((p) => !p.group);

/** `chosen`, with more people at the end: the same account once. */
export function withMore(chosen: readonly TileItem[], more: readonly TileItem[]): TileItem[] {
  const all = [...chosen];
  for (const p of more) if (!p.user || !all.some((a) => a.user === p.user)) all.push(p);
  return all;
}

/** Everyone of a widget: those who were chosen, then everyone of the groups, each account once. */
export function withGroups(
  chosen: readonly TileItem[],
  was: readonly TileItem[],
  groups: readonly string[],
  offered: PagePeople | undefined,
): TileItem[] {
  const all = withMore([], chosen);
  for (const g of groups) {
    const people = g === WHOLE_PAGE ? offered?.page : offered?.spaces.find((s) => s.id === g)?.people;
    // Not read yet, or a space this person is not in: those who were there stay.
    const brought = people ? people.map((p) => ({ ...lineOf(p), group: true })) : was.filter((w) => w.group);
    for (const p of brought) if (all.length < MOST_PEOPLE && !all.some((a) => a.user === p.user)) all.push(p);
  }
  return all;
}

/** What a person is called in a form: one that was just typed has no id yet, and goes by its words. */
export const keyOf = (person: TileItem): string => person.id ?? person.text;

/**
 * Whose turn it is in a form, and since when. As it was when the form was opened (`was`), the turn stays that of the same
 * person until somebody says otherwise, whoever is added and whatever the rhythm becomes.
 */
export function turnInForm(
  config: TileConfig,
  was: TileConfig,
  today: string,
): { who: TileItem | undefined; since: string } {
  const people = taking(config);
  const whose = turnNow(was, today);
  const same = whose !== null && config.turn === was.turn;
  const first = same
    ? [whose.who, ...whose.then.map((a) => a.who)].find((w) => people.some((p) => p.id === w.id))?.id
    : config.turn?.first;
  return {
    who: people.find((p) => keyOf(p) === first) ?? people[0],
    since: (same ? whose.since : config.turn?.from) ?? today,
  };
}
