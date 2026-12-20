/** Where events go in the calendar views: their days, and their place in a day's time grid. */

import { addDays, utc } from "@bragnan/client/calendar";
import { zonedParts } from "@/lib/zoned";

export type View = "day" | "week" | "month";

/** Something shown in the calendar: an event's occurrence or a task with a due date. */
export interface Item {
  key: string;
  kind: "event" | "task";
  /** The event (or task) it opens. */
  id: string;
  title: string;
  allDay: boolean;
  /** Instants (ms) for timed items. */
  start: number;
  end: number;
  /** `YYYY-MM-DD`; all-day items: the first day, and the day after the last. */
  startDate?: string;
  endDate?: string;
  color: string;
  calendarId?: string;
  writable: boolean;
  recurring: boolean;
  tentative: boolean;
  location?: string | null;
  done?: boolean;
}

/** Colours given to calendars without one, in order. */
export const PALETTE = [
  "#4f7cff",
  "#16a37f",
  "#e0663b",
  "#a855f7",
  "#d6336c",
  "#c08a00",
  "#0e9fb5",
  "#6b7280",
];

/** The colour of a calendar: its own, or one of the palette by its place in the list. */
export function colorOf(calendars: { id: string; color?: string | null }[], id: string | undefined): string {
  const i = calendars.findIndex((c) => c.id === id);
  return calendars[i]?.color ?? PALETTE[Math.max(i, 0) % PALETTE.length]!;
}

/** The days a view shows around `anchor` (`YYYY-MM-DD`). */
export function daysOf(view: View, anchor: string, weekStart: number): string[] {
  if (view === "day") return [anchor];
  if (view === "week") {
    const lead = (utc(anchor).getUTCDay() - weekStart + 7) % 7;
    const first = addDays(anchor, -lead);
    return Array.from({ length: 7 }, (_, i) => addDays(first, i));
  }
  const month = anchor.slice(0, 7);
  const first = `${month}-01`;
  const lead = (utc(first).getUTCDay() - weekStart + 7) % 7;
  let day = addDays(first, -lead);
  const days: string[] = [];
  while (days.length === 0 || day.slice(0, 7) === month || days.length % 7 !== 0) {
    days.push(day);
    day = addDays(day, 1);
  }
  return days;
}

/** The anchor moved by one view forward (`1`) or back (`-1`). */
export function step(view: View, anchor: string, by: 1 | -1): string {
  if (view === "day") return addDays(anchor, by);
  if (view === "week") return addDays(anchor, 7 * by);
  const d = utc(`${anchor.slice(0, 7)}-01`);
  d.setUTCMonth(d.getUTCMonth() + by);
  return d.toISOString().slice(0, 10);
}

/** The local days (`YYYY-MM-DD`) an item covers in `tz`. */
export function daysCovered(item: Item, tz: string): string[] {
  let first: string;
  let last: string;
  if (item.allDay && item.startDate) {
    first = item.startDate;
    last = item.endDate && item.endDate > first ? addDays(item.endDate, -1) : first;
  } else {
    first = zonedParts(new Date(item.start), tz).date;
    // An event ending at midnight does not reach the next day.
    last = zonedParts(new Date(Math.max(item.start, item.end - 1)), tz).date;
  }
  const out: string[] = [];
  for (let d = first; d <= last && out.length < 62; d = addDays(d, 1)) out.push(d);
  return out;
}

/** Items by local day. All-day items and tasks first, then by start. */
export function byDay(items: Item[], tz: string): Map<string, Item[]> {
  const map = new Map<string, Item[]>();
  for (const item of items) {
    for (const day of daysCovered(item, tz)) map.set(day, [...(map.get(day) ?? []), item]);
  }
  for (const list of map.values())
    list.sort(
      (a, b) => Number(b.allDay) - Number(a.allDay) || a.start - b.start || a.title.localeCompare(b.title),
    );
  return map;
}

/** A timed item placed in a day: minutes from midnight, and its column among overlapping ones. */
export interface Placed {
  item: Item;
  top: number;
  bottom: number;
  column: number;
  columns: number;
}

/** Minutes since local midnight of `day` in `tz`, clamped to the day. */
function minutesIn(ms: number, day: string, tz: string): number {
  const { date, time } = zonedParts(new Date(ms), tz);
  if (date < day) return 0;
  if (date > day) return 24 * 60;
  const [h, m] = time.split(":").map(Number);
  return h! * 60 + m!;
}

/**
 * Places a day's timed items: overlapping items share the width side by side, each group as
 * wide as its largest overlap. Short items keep a readable height.
 */
export function placeDay(items: Item[], day: string, tz: string, minLength = 20): Placed[] {
  const timed = items
    .filter((i) => !i.allDay && i.kind === "event")
    .map((item) => {
      const top = minutesIn(item.start, day, tz);
      const bottom = Math.max(minutesIn(item.end, day, tz), Math.min(top + minLength, 24 * 60));
      return { item, top, bottom, column: 0, columns: 1 };
    })
    .sort((a, b) => a.top - b.top || b.bottom - a.bottom);
  let group: Placed[] = [];
  let groupEnd = -1;
  const close = () => {
    const columns = Math.max(1, ...group.map((p) => p.column + 1));
    for (const p of group) p.columns = columns;
    group = [];
  };
  for (const p of timed) {
    if (p.top >= groupEnd && group.length) close();
    const used = new Set(group.filter((g) => g.bottom > p.top).map((g) => g.column));
    let column = 0;
    while (used.has(column)) column += 1;
    p.column = column;
    group.push(p);
    groupEnd = Math.max(groupEnd, p.bottom);
  }
  if (group.length) close();
  return timed;
}
