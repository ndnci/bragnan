import { describe, expect, it } from "vitest";
import { addDays, addMonths, weeksOf } from "./calendar";

describe("calendar", () => {
  it("covers a month with whole weeks from the chosen first day", () => {
    // May 2027 starts on a Saturday and ends on a Monday.
    const monday = weeksOf("2027-05", 1);
    expect(monday[0]![0]).toBe("2027-04-26");
    expect(monday.at(-1)![6]).toBe("2027-06-06");
    expect(monday).toHaveLength(6);
    const sunday = weeksOf("2027-05", 0);
    expect(sunday[0]![0]).toBe("2027-04-25");
    expect(sunday.at(-1)![6]).toBe("2027-06-05");
    // February 2027 starts on a Monday and fits four weeks exactly.
    expect(weeksOf("2027-02", 1)).toHaveLength(4);
  });

  it("moves across months, years and leap days", () => {
    expect(addMonths("2027-12", 1)).toBe("2028-01");
    expect(addMonths("2027-01", -1)).toBe("2026-12");
    expect(addDays("2028-02-28", 1)).toBe("2028-02-29");
    expect(addDays("2027-03-01", -1)).toBe("2027-02-28");
  });
});
