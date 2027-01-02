// Habits on a page (ADR-0304): what somebody wants to do each day, or some days of a week, and the days they did.

import { addDays, utc } from "./calendar";
import type { TileConfig, TileItem } from "./pages";

/** Habits of one widget at most, and how many days back one can be corrected (`crates/pages/src/habits.rs`). */
export const MOST_HABITS = 30;
export const DAYS_BACK = 31;

/** How many days of a week: all of them when nothing is said. */
export const timesOf = (item: TileItem): number => Math.min(7, Math.max(1, item.times ?? 7));

export interface HabitDay {
  day: string;
  done: boolean;
  /** It is not there yet. */
  ahead: boolean;
}
export interface Habit {
  id: string;
  text: string;
  times: number;
  /** Done today. */
  today: boolean;
  /** The seven days of the week that today is in. */
  week: HabitDay[];
  /** Days of this week it was done. */
  count: number;
  /** In a row, today or this week included once it is done: days for a habit of each day, weeks that reached their number otherwise. */
  streak: number;
}

/** The first day of the week a day is in; `weekStart` is 0 for Sunday. */
export const weekOf = (day: string, weekStart: number): string =>
  addDays(day, -((utc(day).getUTCDay() - weekStart + 7) % 7));

/** What the widget shows, from the days each habit was done. */
export function habitsOf(
  config: TileConfig,
  days: Readonly<Record<string, readonly string[]>>,
  today: string,
  weekStart: number,
): Habit[] {
  const begins = weekOf(today, weekStart);
  return (config.items ?? []).map((item) => {
    const id = item.id ?? item.text;
    const done = new Set(days[id] ?? []);
    const times = timesOf(item);
    const weekFrom = (first: string) => Array.from({ length: 7 }, (_, i) => addDays(first, i));
    const inWeek = (first: string) => weekFrom(first).filter((d) => done.has(d)).length;
    const count = inWeek(begins);
    let streak = 0;
    if (times === 7) {
      for (let d = done.has(today) ? today : addDays(today, -1); done.has(d); d = addDays(d, -1)) streak++;
    } else {
      for (let w = count >= times ? begins : addDays(begins, -7); inWeek(w) >= times; w = addDays(w, -7))
        streak++;
    }
    return {
      id,
      text: item.text,
      times,
      today: done.has(today),
      week: weekFrom(begins).map((day) => ({ day, done: done.has(day), ahead: day > today })),
      count,
      streak,
    };
  });
}

/** The days once one is ticked or taken back. */
export function ticked(
  days: Readonly<Record<string, string[]>>,
  item: string,
  day: string,
  on: boolean,
): Record<string, string[]> {
  const others = (days[item] ?? []).filter((d) => d !== day);
  return { ...days, [item]: on ? [...others, day].sort() : others };
}
