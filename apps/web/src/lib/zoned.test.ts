import { describe, expect, it } from "vitest";
import { zonedParts, zonedToIso } from "./zoned";

describe("time zones", () => {
  it("reads an instant in a zone", () => {
    expect(zonedParts("2031-03-10T08:00:00Z", "Europe/Paris")).toEqual({ date: "2031-03-10", time: "09:00" });
    expect(zonedParts("2031-07-10T08:00:00Z", "Europe/Paris")).toEqual({ date: "2031-07-10", time: "10:00" });
    expect(zonedParts("2031-03-10T02:00:00Z", "America/New_York")).toEqual({
      date: "2031-03-09",
      time: "22:00",
    });
  });

  it("turns a wall-clock time into the right instant, DST included", () => {
    expect(zonedToIso("2031-03-10", "09:00", "Europe/Paris")).toBe("2031-03-10T08:00:00.000Z");
    expect(zonedToIso("2031-07-10", "09:00", "Europe/Paris")).toBe("2031-07-10T07:00:00.000Z");
    expect(zonedToIso("2031-01-01", "00:00", "UTC")).toBe("2031-01-01T00:00:00.000Z");
    // 2031-03-30 02:30 does not exist in Paris (clocks jump from 02:00 to 03:00).
    expect(zonedToIso("2031-03-30", "02:30", "Europe/Paris")).toBe("2031-03-30T01:30:00.000Z");
  });

  it("round-trips", () => {
    const iso = zonedToIso("2031-11-02", "18:45", "Asia/Tokyo");
    expect(zonedParts(iso, "Asia/Tokyo")).toEqual({ date: "2031-11-02", time: "18:45" });
  });
});
