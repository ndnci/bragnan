import { describe, expect, it } from "vitest";
import { fromRrule, toRrule, type Simple } from "./schedule";

describe("simple schedules", () => {
  it("round-trip through RRULE", () => {
    const cases: Simple[] = [
      { freq: "hourly", interval: 2, minute: 15 },
      { freq: "daily", interval: 1, time: "07:30" },
      { freq: "weekly", interval: 1, time: "09:00", days: ["MO", "TH"] },
      { freq: "monthly", interval: 3, time: "18:05", day: 31 },
    ];
    for (const s of cases) expect(fromRrule(toRrule(s))).toEqual(s);
    expect(toRrule({ freq: "weekly", interval: 1, time: "09:00", days: ["MO", "TH"] })).toBe(
      "FREQ=WEEKLY;BYDAY=MO,TH;BYHOUR=9;BYMINUTE=0",
    );
  });

  it("orders weekdays and never writes an empty BYDAY", () => {
    expect(toRrule({ freq: "weekly", interval: 1, time: "08:00", days: ["FR", "MO"] })).toContain(
      "BYDAY=MO,FR",
    );
    expect(toRrule({ freq: "weekly", interval: 1, time: "08:00", days: [] })).toContain("BYDAY=MO");
  });

  it("leaves other rules to the advanced editor", () => {
    expect(fromRrule("FREQ=MONTHLY;BYDAY=1MO;BYHOUR=9;BYMINUTE=0")).toBeNull();
    expect(fromRrule("FREQ=DAILY;COUNT=3;BYHOUR=9;BYMINUTE=0")).toBeNull();
    expect(fromRrule("FREQ=YEARLY;BYHOUR=9;BYMINUTE=0")).toBeNull();
    expect(fromRrule("FREQ=DAILY;BYHOUR=24;BYMINUTE=0")).toBeNull();
    expect(fromRrule("nonsense")).toBeNull();
  });
});
