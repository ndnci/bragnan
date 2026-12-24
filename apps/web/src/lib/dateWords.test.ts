// cspell:ignore décembre
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { weekStartOf } from "@bragnan/client/calendar";
import { locales } from "@bragnan/i18n";
import { describe, expect, it } from "vitest";
import { clockOf, dateNames, fieldNames, nearDays } from "./dateWords";

describe("the words of a calendar", () => {
  it("come from the language", () => {
    expect(dateNames("fr").month("2026-12-25")).toBe("décembre 2026");
    expect(dateNames("en").day("2026-12-25 00:00:00")).toBe("Friday, December 25, 2026");
  });

  it("count the hours as the language does", () => {
    expect(clockOf("en")).toEqual({ twelve: true, am: "AM", pm: "PM" });
    expect(clockOf("fr").twelve).toBe(false);
  });

  it("exist in every language", () => {
    for (const locale of locales) {
      const { weekday } = dateNames(locale);
      const days = Array.from({ length: 7 }, (_, d) => weekday(`2026-12-2${d}`));
      expect(Math.max(...days.map((d) => d.length)), `${locale}: ${days}`).toBeLessThanOrEqual(5);
      const { hour, minute } = fieldNames(locale);
      expect(hour && minute, locale).toBeTruthy();
      const near = nearDays("2026-12-23", locale).map((d) => d.name);
      expect(new Set(near).size, locale).toBe(3);
    }
  });

  it("start the week where each language does", () => {
    type Week = { firstDay: number };
    for (const locale of locales) {
      // Not in the types of TypeScript yet, and a property in older engines.
      const known = new Intl.Locale(locale) as unknown as { getWeekInfo?: () => Week; weekInfo?: Week };
      // 7 is Sunday there.
      expect(weekStartOf(locale), locale).toBe((known.getWeekInfo?.() ?? known.weekInfo)!.firstDay % 7);
    }
  });

  it("start next week on the first day of the week of the language", () => {
    // A Wednesday.
    expect(nearDays("2026-12-23", "fr").map((d) => d.date)).toEqual([
      "2026-12-23",
      "2026-12-24",
      "2026-12-28",
    ]);
    expect(nearDays("2026-12-23", "en")[2]?.date).toBe("2026-12-27");
    // On that very day, it is the one of the week after.
    expect(nearDays("2026-12-28", "fr")[2]?.date).toBe("2027-01-04");
  });
});

/** Fields of the browser for a date or a time, as `file: type`: they look and work differently in each. */
function nativeDates(dir: string, root = dir): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return nativeDates(path, root);
    if (!entry.name.endsWith(".tsx")) return [];
    const found = readFileSync(path, "utf8").matchAll(/type="(date|time|datetime-local|month|week)"/g);
    return [...found].map((m) => `${relative(root, path)}: ${m[1]}`);
  });
}

it("dates and times are picked in our own fields (AGENTS.md, Dates)", () => {
  expect(nativeDates(join(__dirname, ".."))).toEqual([]);
});
