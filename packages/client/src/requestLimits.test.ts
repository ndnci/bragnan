import { describe, expect, it } from "vitest";
import { DURATIONS, formatMinutes, NO_OPTIONS, optionsOf, sameOptions } from "./requestLimits";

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

describe("what a request was given", () => {
  it("is back in the composer when its message is changed", () => {
    expect(optionsOf({})).toEqual(NO_OPTIONS);
    // Deep research that the assistant turned on by itself is not what the person asked.
    expect(optionsOf({ research: "agent", thinking: null })).toEqual(NO_OPTIONS);
    const given = optionsOf({ research: "person", thinking: "deep", budget_micros: 5, time_limit_min: 30 });
    expect(given).toEqual({ ...NO_OPTIONS, research: true, thinking: "deep", budgetMicros: 5, minutes: 30 });
    expect(sameOptions(given, { ...given })).toBe(true);
    expect(sameOptions(given, { ...given, research: false })).toBe(false);
  });
});
