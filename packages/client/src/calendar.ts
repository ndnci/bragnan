/** Calendar arithmetic on `YYYY-MM-DD` dates, independent of any time zone. */

/** `YYYY-MM-DD` as a UTC date (calendar arithmetic only, never shown as an instant). */
export function utc(date: string) {
  const [y, m, d] = date.split("-").map(Number);
  return new Date(Date.UTC(y!, m! - 1, d!));
}

function iso(d: Date) {
  return d.toISOString().slice(0, 10);
}

export function addDays(date: string, n: number) {
  const d = utc(date);
  d.setUTCDate(d.getUTCDate() + n);
  return iso(d);
}

export function addMonths(month: string, n: number) {
  const d = utc(`${month}-01`);
  d.setUTCMonth(d.getUTCMonth() + n);
  return iso(d).slice(0, 7);
}

/** Where the week does not start on Monday (CLDR, for the main country of each language). */
const WEEK_STARTS: Record<string, 0 | 6> = { ar: 6, en: 0, hi: 0, ja: 0, ko: 0, pt: 0 };

/**
 * The first day of the week in a language: 0 Sunday, 1 Monday, 6 Saturday. Written here because not
 * every browser, nor the phone, tells it (`Intl.Locale.getWeekInfo`); a test compares both.
 */
export const weekStartOf = (locale: string): 0 | 1 | 6 => WEEK_STARTS[locale] ?? 1;

/** Whole weeks covering `month` (`YYYY-MM`), starting on `weekStart` (0 Sunday, 1 Monday, 6 Saturday). */
export function weeksOf(month: string, weekStart: number): string[][] {
  const first = `${month}-01`;
  const lead = (utc(first).getUTCDay() - weekStart + 7) % 7;
  let day = addDays(first, -lead);
  const weeks: string[][] = [];
  while (weeks.length === 0 || day.slice(0, 7) === month) {
    const week = Array.from({ length: 7 }, (_, i) => addDays(day, i));
    weeks.push(week);
    day = addDays(day, 7);
  }
  return weeks;
}
