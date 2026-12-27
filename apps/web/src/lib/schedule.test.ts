import { describe, expect, it } from "vitest";
import { fromCron, fromRrule, toRrule, type Simple } from "./schedule";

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

describe("cron rules in words", () => {
  it("reads the ordinary ones", () => {
    const cases: [string, Simple][] = [
      ["0 * * * *", { freq: "hourly", interval: 1, minute: 0 }],
      ["15 */6 * * *", { freq: "hourly", interval: 6, minute: 15 }],
      ["0 8 * * *", { freq: "daily", interval: 1, time: "08:00" }],
      ["0 8 * * 0-6", { freq: "daily", interval: 1, time: "08:00" }],
      ["30 8 * * 1-5", { freq: "weekly", interval: 1, time: "08:30", days: ["MO", "TU", "WE", "TH", "FR"] }],
      ["0 9 * * sun,wed", { freq: "weekly", interval: 1, time: "09:00", days: ["WE", "SU"] }],
      ["0 9 * * 7", { freq: "weekly", interval: 1, time: "09:00", days: ["SU"] }],
      ["5 18 31 * *", { freq: "monthly", interval: 1, time: "18:05", day: 31 }],
    ];
    for (const [rule, simple] of cases) expect(fromCron(rule), rule).toEqual(simple);
  });

  it("leaves the others as they are written", () => {
    for (const rule of [
      "*/30 * * * *",
      "0 */5 * * *",
      "0 8,20 * * *",
      "0 8 * 6 *",
      "0 8 1 * 1",
      "0 8 * * 5-1",
      "0 8 * * 1-",
      "0 8 * * 1#2",
      "0 24 * * *",
      "0 8 * *",
      "@daily",
      "",
    ])
      expect(fromCron(rule), rule).toBeNull();
  });
});
