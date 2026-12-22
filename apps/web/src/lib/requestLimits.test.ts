import { createFormatter } from "next-intl";
import { describe, expect, it } from "vitest";
import { DURATIONS, formatMinutes, ownLimit } from "./requestLimits";

const format = createFormatter({ locale: "en" });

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

describe("ownLimit", () => {
  const stopped = (reason: "request_budget" | "cost_unknown" | "time_limit" | "max_steps") => ({
    reason,
    choices: [],
    limit: true,
  });
  const limits = (minutes: number | null) => ({
    budgetMicros: null,
    minutes,
    research: null,
    reason: null,
    rounds: 0,
  });

  it("is the person's when it is the budget or the time they gave", () => {
    expect(ownLimit(stopped("request_budget"), null)).toBe(true);
    expect(ownLimit(stopped("cost_unknown"), null)).toBe(true);
    expect(ownLimit(stopped("time_limit"), limits(30))).toBe(true);
  });

  it("is the instance's otherwise: more of it lets the request go on", () => {
    expect(ownLimit(stopped("time_limit"), limits(null))).toBe(false);
    expect(ownLimit(stopped("max_steps"), limits(30))).toBe(false);
    expect(ownLimit(null, null)).toBe(false);
  });
});
