import { describe, expect, it } from "vitest";
import { byDay, daysCovered, daysOf, placeDay, step, type Item } from "./layout";

const event = (over: Partial<Item>): Item => ({
  key: over.title ?? "e",
  kind: "event",
  id: "e",
  title: "e",
  allDay: false,
  start: 0,
  end: 0,
  color: "#000000",
  writable: true,
  recurring: false,
  tentative: false,
  ...over,
});

const at = (iso: string) => Date.parse(iso);

describe("days of a view", () => {
  it("covers a day, a week from its first day and whole weeks of a month", () => {
    expect(daysOf("day", "2026-10-07", 1)).toEqual(["2026-10-07"]);
    const week = daysOf("week", "2026-10-07", 1);
    expect(week[0]).toBe("2026-10-05");
    expect(week).toHaveLength(7);
    expect(daysOf("week", "2026-10-07", 0)[0]).toBe("2026-10-04");
    const month = daysOf("month", "2026-10-07", 1);
    expect(month[0]).toBe("2026-09-28");
    expect(month.at(-1)).toBe("2026-11-01");
    expect(month.length % 7).toBe(0);
  });

  it("steps by a day, a week or a month", () => {
    expect(step("day", "2026-12-31", 1)).toBe("2027-01-01");
    expect(step("week", "2026-10-07", -1)).toBe("2026-09-30");
    expect(step("month", "2026-01-31", 1)).toBe("2026-02-01");
  });
});

describe("days an item covers", () => {
  it("keeps all-day events on their days and places times in the zone", () => {
    const holiday = event({ allDay: true, startDate: "2026-10-05", endDate: "2026-10-07" });
    expect(daysCovered(holiday, "Pacific/Auckland")).toEqual(["2026-10-05", "2026-10-06"]);
    // 23:30 UTC is the next morning in Paris.
    const late = event({ start: at("2026-10-05T23:30:00Z"), end: at("2026-10-06T00:30:00Z") });
    expect(daysCovered(late, "Europe/Paris")).toEqual(["2026-10-06"]);
    expect(daysCovered(late, "UTC")).toEqual(["2026-10-05", "2026-10-06"]);
    // Ending at midnight stays in its day.
    const evening = event({ start: at("2026-10-05T20:00:00Z"), end: at("2026-10-06T00:00:00Z") });
    expect(daysCovered(evening, "UTC")).toEqual(["2026-10-05"]);
  });

  it("lists all-day items first", () => {
    const map = byDay(
      [
        event({ title: "Meeting", start: at("2026-10-05T09:00:00Z"), end: at("2026-10-05T10:00:00Z") }),
        event({ title: "Holiday", allDay: true, startDate: "2026-10-05", endDate: "2026-10-06" }),
      ],
      "UTC",
    );
    expect(map.get("2026-10-05")!.map((i) => i.title)).toEqual(["Holiday", "Meeting"]);
  });
});

describe("a day's time grid", () => {
  it("puts overlapping events side by side and keeps short ones readable", () => {
    const placed = placeDay(
      [
        event({ title: "A", start: at("2026-10-05T09:00:00Z"), end: at("2026-10-05T10:00:00Z") }),
        event({ title: "B", start: at("2026-10-05T09:30:00Z"), end: at("2026-10-05T11:00:00Z") }),
        event({ title: "C", start: at("2026-10-05T10:15:00Z"), end: at("2026-10-05T10:20:00Z") }),
        event({ title: "D", start: at("2026-10-05T14:00:00Z"), end: at("2026-10-05T15:00:00Z") }),
      ],
      "2026-10-05",
      "UTC",
    );
    const of = (t: string) => placed.find((p) => p.item.title === t)!;
    expect([of("A").column, of("B").column, of("C").column]).toEqual([0, 1, 0]);
    expect(of("A").columns).toBe(2);
    expect(of("C").bottom - of("C").top).toBe(20);
    expect([of("D").column, of("D").columns, of("D").top]).toEqual([0, 1, 14 * 60]);
  });

  it("cuts an event that crosses midnight at the day's edges", () => {
    const night = event({ start: at("2026-10-05T22:00:00Z"), end: at("2026-10-06T02:00:00Z") });
    expect(placeDay([night], "2026-10-05", "UTC")[0]).toMatchObject({ top: 22 * 60, bottom: 24 * 60 });
    expect(placeDay([night], "2026-10-06", "UTC")[0]).toMatchObject({ top: 0, bottom: 2 * 60 });
  });
});
