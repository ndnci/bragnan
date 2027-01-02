// Whose turn it is (ADR-0304): people in an order, a rhythm, and what was passed or exchanged. The server does the same
// (`crates/pages/src/turns.rs`), and `contracts/turns.json` holds cases for both.

import { addDays } from "./calendar";
import { daysTo, linesOf, type TileConfig, type TileItem } from "./pages";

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

/** Whose turn it is on that day; nothing without people. */
export function turnNow(config: TileConfig, today: string): TurnNow | null {
  const people = config.items ?? [];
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

/** What it needs before it can be kept is there: without anyone said, it is the turn of the first, from today. */
export function turnsReady(config: TileConfig): boolean {
  const people = config.items ?? [];
  // A group can be one person for now: the others come to it later.
  const least = config.with?.length ? 1 : LEAST_PEOPLE;
  const enough = people.length >= least && people.length <= MOST_PEOPLE;
  return !!config.text?.trim() && enough && strangers(people).length === 0;
}

/** Everyone who can open the page, among the groups of a widget (`with`); the others are ids of shared spaces. */
export const WHOLE_PAGE = "page";

/** Somebody with an account, and whom a form can name (`crates/pages/src/people.rs`). */
export interface PagePerson {
  user: string;
  name: string;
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

/** The people of a widget as they are written in a form: one per line, `@` before an account. Those of a group are not there. */
export const writtenPeople = (people: readonly TileItem[]): string =>
  people
    .filter((p) => !p.group)
    .map((p) => (p.user ? `@${p.text}` : p.text))
    .join("\n");

/** `@` lines that name nobody of the list: a person is chosen in it. */
export const strangers = (people: readonly TileItem[]): TileItem[] =>
  people.filter((p) => !p.user && p.text.startsWith("@"));

/**
 * Who takes turns from what is written in a form: the names, the accounts (`picked`: those the person chose, and those that
 * were there), then everyone of the groups, each person once.
 */
export function peopleIn(
  text: string,
  was: readonly TileItem[],
  picked: readonly PagePerson[],
  groups: readonly string[],
  offered: PagePeople | undefined,
): TileItem[] {
  const known = [...was.flatMap((w) => (w.user ? [{ user: w.user, name: w.text }] : [])), ...picked];
  const near = [...(offered?.page ?? []), ...(offered?.spaces ?? []).flatMap((s) => s.people)];
  // A whole name typed by hand, when only one account has it.
  const alone = (name: string) => {
    const called = near.filter((p) => p.name === name);
    return called.every((p) => p.user === called[0]?.user) ? called.slice(0, 1) : [];
  };
  const taken = new Set<string>();
  const written = linesOf(
    text,
    was.filter((w) => !w.user),
  ).flatMap((line): TileItem[] => {
    if (!line.text.startsWith("@")) return [line];
    const name = line.text.slice(1).trim();
    const same = [...known, ...alone(name)].filter((k) => k.name === name);
    // Two people with the same name: the first line is the first one.
    const who = same.find((k) => !taken.has(k.user));
    if (!who) return same.length ? [] : [{ text: line.text }];
    taken.add(who.user);
    return [lineOf(who)];
  });
  const brought = groups.flatMap((g): PagePerson[] => {
    const people = g === WHOLE_PAGE ? offered?.page : offered?.spaces.find((s) => s.id === g)?.people;
    // Not read yet, or a space this person is not in: those who were there stay.
    return people ?? was.flatMap((w) => (w.group && w.user ? [{ user: w.user, name: w.text }] : []));
  });
  const others = brought.flatMap((p): TileItem[] => {
    if (taken.has(p.user)) return [];
    taken.add(p.user);
    return [{ ...lineOf(p), group: true }];
  });
  return [...written, ...others.slice(0, Math.max(0, MOST_PEOPLE - written.length))];
}

/** What is typed after an `@` on the line of the cursor, and where that line is; nothing without one. */
export function mentionAt(text: string, at: number): { said: string; from: number; to: number } | null {
  const from = text.lastIndexOf("\n", at - 1) + 1;
  const end = text.indexOf("\n", at);
  const to = end < 0 ? text.length : end;
  const line = text.slice(from, at);
  const words = line.trimStart();
  return words.startsWith("@") ? { said: words.slice(1).trim(), from, to } : null;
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
  const people = config.items ?? [];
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
