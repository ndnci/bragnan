import { describe, expect, it } from "vitest";
import { DURATIONS, formatMinutes } from "./requestLimits";

const format = {
  number: (value: number, options?: Intl.NumberFormatOptions) => value.toLocaleString("en", options),
};

describe("formatMinutes", () => {
  it("says each time a request can be given in the largest whole unit", () => {
    expect(DURATIONS.map((m) => formatMinutes(format, m))).toEqual([
      "15 minutes",
      "30 minutes",
      "1 hour",
      "2 hours",
      "4 hours",
      "8 hours",
      "1 day",
      "3 days",
      "7 days",
    ]);
  });

  it("says a time worked so far without rounding it to nothing", () => {
    expect(formatMinutes(format, 0)).toBe("0 minutes");
    expect(formatMinutes(format, 45)).toBe("45 minutes");
    expect(formatMinutes(format, 95)).toBe("1.6 hours");
  });
});
