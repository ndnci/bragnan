import { describe, expect, it } from "vitest";
import { ownLimit } from "./requestLimits";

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
    wentOn: 0,
    wentOnMost: 0,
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
