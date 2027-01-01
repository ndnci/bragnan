// What a timeline on a page shows (ADR-0288): steps of its own, the days of the data it follows, the rows of a table that has a
// day, and the calendar of whoever looks at it. The web and the phone put them in order here; for visitors of a page, `crates/pages/src/timeline.rs` reads the rows.

import contract from "../../../contracts/page-tiles.json";
import { daysTo, type TileConfig } from "./pages";
import { placesOf, type Worth } from "./values";

/** Something that happens. Without a day, it keeps its place in the list. */
export interface TileStep {
  /** `2027-07-14` */
  day?: string;
  /** `09:30` */
  time?: string;
  text: string;
  note?: string;
  /** In the place of its day, for visitors: what is in the cell of the row it comes from. */
  at?: string;
}
export interface Step extends TileStep {
  /** The row of the table it comes from. */
  row?: string;
  /** The event of the calendar it is. */
  event?: string;
}
export interface StepDay {
  day: string | null;
  steps: Step[];
}

/** Steps of its own at most, and the words of one (`crates/pages/src/timeline.rs`). */
export const MOST_STEPS = 60;
export const STEP_WORDS = 200;
export const STEP_NOTE = 500;
/** Rows of a table that are shown: those to come, and the last ones that are behind. */
export const { ahead: ROWS_AHEAD, behind: ROWS_BEHIND } = contract.timeline;
/** Days of the calendar that are shown, around today. */
export const { ahead: DAYS_AHEAD, behind: DAYS_BEHIND } = contract.timeline.days;

/** It has something to show. */
export const timelineReady = (c: TileConfig): boolean =>
  (!!c.steps?.length || !!c.values?.length || !!c.table_id || !!c.calendar) &&
  (c.steps ?? []).every((s) => s.text.trim() !== "") &&
  (!c.table_id || !!c.day_field);

/** The days of the data a timeline follows: those of a date, and of places that have one. */
export const sharedSteps = (
  names: readonly string[] | undefined,
  values: readonly (Worth & { label?: string })[],
): Step[] =>
  (names ?? []).flatMap((name) => {
    const value = values.find((v) => v.name === name);
    if (!value) return [];
    if (value.kind === "date")
      return typeof value.value === "string" ? [{ day: value.value, text: value.label ?? value.name }] : [];
    return placesOf(value.value).flatMap((p) =>
      p.day ? [{ day: p.day, text: p.name, ...(p.note && { note: p.note }) }] : [],
    );
  });

/** How far a day is, in the words of a language: "today", "tomorrow", "in 6 days". */
export const dayAway = (locale: string, day: string, today: string): string =>
  new Intl.RelativeTimeFormat(locale, { numeric: "auto" }).format(daysTo(day, today), "day");

/** What the server says of an event. */
interface Occurrence {
  event_id: string;
  title: string;
  all_day: boolean;
  start: string;
  end: string;
  location?: string | null;
}
/** The events of a calendar. One that began on another day and is not over is under today. */
export const eventSteps = (
  events: readonly Occurrence[],
  today: string,
  parts: (instant: string) => { date: string; time: string },
): Step[] =>
  events.map((e) => {
    // An event of the whole day has no zone: its days are the ones that are written, the last one not included.
    const at = e.all_day ? { date: e.start.slice(0, 10), time: undefined } : parts(e.start);
    const goesOn = e.all_day ? e.end.slice(0, 10) > today : parts(e.end).date >= today;
    const since = at.date < today && goesOn;
    return {
      day: since ? today : at.date,
      ...(!since && at.time && { time: at.time }),
      text: e.title,
      ...(e.location && { note: e.location }),
      event: e.event_id,
    };
  });

/** The kinds of columns that are read as words: what a step says. */
export const WORDED: readonly string[] = [
  "text",
  "long_text",
  "url",
  "email",
  "phone",
  "choice",
  "tags",
  "person",
  "file",
  "row",
  "task",
];

interface Column {
  key: string;
  kind: string;
}

/** The columns a timeline reads; `null` when the one with the day is gone. */
export function stepColumns<F extends Column>(
  config: TileConfig,
  fields: readonly F[],
): { day: F; what: F | undefined; note: F | undefined } | null {
  const of = (key: string | undefined) => fields.find((f) => f.key === key);
  const day = of(config.day_field);
  if (!day || (day.kind !== "date" && day.kind !== "date_time")) return null;
  return {
    day,
    what: of(config.what_field) ?? fields.find((f) => f.kind === "text") ?? fields[0],
    note: of(config.note_field),
  };
}

interface Asked<C> {
  also: C[];
  sort: { field: string; descending: boolean }[];
  limit: number;
}
/** What is asked of the table: the rows to come, the closest first, and the last ones that are behind. */
export function rowsAsked<C>(day: string, also: readonly C[] = []): { ahead: Asked<C>; behind: Asked<C> } {
  const when = (op: "at_least" | "less") => ({ field: day, op, value: "today" }) as C;
  return {
    ahead: {
      also: [...also, when("at_least")],
      sort: [{ field: day, descending: false }],
      limit: ROWS_AHEAD,
    },
    behind: { also: [...also, when("less")], sort: [{ field: day, descending: true }], limit: ROWS_BEHIND },
  };
}

/** The day and the time of a cell: a day has no zone, an instant has that of the person. */
export function momentOf(
  cell: unknown,
  parts: (instant: string) => { date: string; time: string },
): { day: string; time?: string } | null {
  if (typeof cell !== "string") return null;
  if (/^\d{4}-\d{2}-\d{2}$/.test(cell)) return { day: cell };
  if (Number.isNaN(Date.parse(cell))) return null;
  const { date, time } = parts(cell);
  return { day: date, time };
}

/** The time somebody typed, `9:30`, `9h30` or `9`, as a step keeps it; nothing when it is not one. */
export function hourIn(typed: string): string | undefined {
  const said = /^(\d{1,2})(?:[:h.](\d{2})?)?$/i.exec(typed.trim());
  const [hour, minute] = [Number(said?.[1]), Number(said?.[2] ?? 0)];
  if (!said || hour > 23 || minute > 59) return undefined;
  return `${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;
}

/** Steps of its own, as they are written and as visitors are given them. `fill` puts the data in what somebody wrote, never in
 *  what comes from a table. */
export const ownSteps = (
  steps: readonly TileStep[] | undefined,
  fill: (text: string) => string,
  parts: (instant: string) => { date: string; time: string },
): Step[] =>
  (steps ?? []).map((s) => {
    if (s.at) return { text: s.text, ...(s.note && { note: s.note }), ...momentOf(s.at, parts) };
    return { ...s, text: fill(s.text), ...(s.note && { note: fill(s.note) }) };
  });

/** The steps by day, those that are behind apart. Those without a day come last, as they were written. */
export function daysOf(steps: readonly Step[], today: string): { behind: StepDay[]; ahead: StepDay[] } {
  const key = (s: Step) => `${s.day ?? ""}T${s.time ?? ""}`;
  const dated = steps.filter((s) => s.day).sort((a, b) => (key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0));
  const days: StepDay[] = [];
  for (const step of dated) {
    const last = days.at(-1);
    if (last && last.day === step.day) last.steps.push(step);
    else days.push({ day: step.day!, steps: [step] });
  }
  const without = steps.filter((s) => !s.day);
  return {
    behind: days.filter((d) => d.day! < today),
    ahead: [
      ...days.filter((d) => d.day! >= today),
      ...(without.length ? [{ day: null, steps: without }] : []),
    ],
  };
}
