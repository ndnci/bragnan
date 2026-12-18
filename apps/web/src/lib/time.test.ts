import { describe, expect, it } from "vitest";
import { referenceTime } from "./time";

describe("referenceTime", () => {
  it("measures from the clock when the minute tick is behind", () => {
    const tick = new Date("2026-12-17T10:00:00Z");
    const clock = Date.parse("2026-12-17T10:00:40Z");
    // Something created at 10:00:30 is 10 seconds old, not 30 seconds ahead.
    expect(referenceTime(tick, clock).toISOString()).toBe("2026-12-17T10:00:40.000Z");
  });

  it("keeps the tick when the clock has nothing newer", () => {
    const tick = new Date("2026-12-17T10:00:00Z");
    expect(referenceTime(tick, tick.getTime())).toBe(tick);
    expect(referenceTime(tick, tick.getTime() - 5_000)).toBe(tick);
  });
});
