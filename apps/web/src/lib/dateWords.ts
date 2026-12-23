import { addDays, utc, weekStartOf } from "@bragnan/client/calendar";

/** The words of a calendar in a language, from the browser: no catalog has the names of the months. */
export function dateNames(locale: string) {
  const by = (options: Intl.DateTimeFormatOptions) => {
    const format = new Intl.DateTimeFormat(locale, { ...options, timeZone: "UTC" });
    // The calendar gives `YYYY-MM-DD`, sometimes with a time after it.
    return (date: string) => format.format(utc(date.slice(0, 10)));
  };
  // The seven columns are narrow. Arabic shortens nothing: its days are then one letter, as on its calendars.
  const short = by({ weekday: "short" });
  const wide = Array.from({ length: 7 }, (_, d) => short(`2026-12-2${d}`)).some((name) => name.length > 5);
  return {
    day: by({ dateStyle: "full" }),
    weekday: wide ? by({ weekday: "narrow" }) : short,
    month: by({ month: "long", year: "numeric" }),
    shortMonth: by({ month: "short" }),
    year: by({ year: "numeric" }),
  };
}

/** Whether a language counts the hours to twelve, and how it says morning and afternoon. */
export function clockOf(locale: string) {
  const format = new Intl.DateTimeFormat(locale, { hour: "numeric", minute: "numeric", timeZone: "UTC" });
  const half = (hour: number) =>
    format.formatToParts(new Date(Date.UTC(2026, 0, 1, hour))).find((p) => p.type === "dayPeriod")?.value;
  const am = half(9);
  const pm = half(15);
  // Two different words, or the picker could not tell the morning from the afternoon.
  const twelve = am !== undefined && pm !== undefined && am !== pm;
  return twelve ? { twelve, am, pm } : { twelve, am: "AM", pm: "PM" };
}

/** "hour" and "minute" in a language. */
export function fieldNames(locale: string) {
  const names = new Intl.DisplayNames(locale, { type: "dateTimeField" });
  return { hour: names.of("hour") ?? "", minute: names.of("minute") ?? "" };
}

/** Today, tomorrow and the first day of next week, each with its name. */
export function nearDays(today: string, locale: string): { date: string; name: string }[] {
  const relative = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  const name = (n: number, unit: "day" | "week") => {
    const [first = "", ...rest] = relative.format(n, unit);
    return first.toLocaleUpperCase(locale) + rest.join("");
  };
  const ahead = 7 - ((utc(today).getUTCDay() - weekStartOf(locale) + 7) % 7);
  return [
    { date: today, name: name(0, "day") },
    { date: addDays(today, 1), name: name(1, "day") },
    { date: addDays(today, ahead), name: name(1, "week") },
  ];
}
