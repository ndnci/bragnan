import { expect, test } from "vitest";
import {
  asUsual,
  marksOf,
  NO_OPTIONS,
  offersFast,
  sameUsual,
  usualOptions,
  withOption,
} from "./requestLimits";

const ALL = { thinking: true, research: true, check: true, acceptAll: true, fast: true };
const usual = {
  usual_thinking: "deep",
  usual_research: true,
  usual_check: true,
  usual_accept_all: true,
  usual_fast: false,
  usual_budget_micros: 500_000,
  usual_minutes: 30,
};

test("a message box starts with what the person usually gives", () => {
  expect(usualOptions(usual, ALL)).toEqual({
    ...NO_OPTIONS,
    thinking: "deep",
    research: true,
    check: true,
    acceptAll: true,
    budgetMicros: 500_000,
    minutes: 30,
  });
  expect(asUsual(usualOptions(usual, ALL))).toEqual(usual);
});

test("nothing chosen, or an instance that does not know of it: nothing is given", () => {
  expect(usualOptions(undefined, ALL)).toEqual(NO_OPTIONS);
  expect(usualOptions({ usual_thinking: "auto", usual_budget_micros: 0, usual_minutes: 0 }, ALL)).toEqual(
    NO_OPTIONS,
  );
});

test("what is not allowed any more is left out", () => {
  const none = { thinking: false, research: false, check: false, acceptAll: false, fast: false };
  expect(usualOptions(usual, none)).toEqual({ ...NO_OPTIONS, budgetMicros: 500_000, minutes: 30 });
});

test("urgent and private are never kept", () => {
  expect(sameUsual({ ...NO_OPTIONS, urgent: true, private: "blank" }, NO_OPTIONS)).toBe(true);
  expect(sameUsual({ ...NO_OPTIONS, check: true }, NO_OPTIONS)).toBe(false);
});

test("a fast answer and what takes time replace each other: the last one chosen stays", () => {
  const long = {
    ...NO_OPTIONS,
    research: true,
    goal: true,
    check: true,
    thinking: "deep" as const,
    urgent: true,
  };
  expect(withOption(long, { fast: true })).toEqual({ ...NO_OPTIONS, urgent: true, fast: true });
  const fast = { ...NO_OPTIONS, fast: true };
  for (const slow of [{ research: true }, { goal: true }, { check: true }, { thinking: "deep" as const }])
    expect(withOption(fast, slow)).toEqual({ ...NO_OPTIONS, ...slow });
  // Taking one away, or thinking little, changes nothing of the other.
  expect(withOption(fast, { research: false })).toEqual(fast);
  expect(withOption(fast, { thinking: "quick" })).toEqual({ ...fast, thinking: "quick" });
});

test("a fast answer for every request leaves out what takes time", () => {
  expect(usualOptions({ ...usual, usual_fast: true }, ALL)).toEqual({
    ...NO_OPTIONS,
    acceptAll: true,
    fast: true,
    budgetMicros: 500_000,
    minutes: 30,
  });
});

test("a fast answer is offered after ten minutes of work, once", () => {
  const run = { status: "running", worked_min: 10 };
  expect(offersFast(run)).toBe(true);
  expect(offersFast({ ...run, worked_min: 9 })).toBe(false);
  expect(offersFast({ ...run, fast: true })).toBe(false);
  expect(offersFast({ ...run, conclude: true })).toBe(false);
  expect(offersFast({ ...run, status: "waiting_user" })).toBe(false);
});

test("what a request works with is said, and who turned a deep research on", () => {
  expect(marksOf({})).toEqual([]);
  expect(marksOf({ research: "never", thinking: "auto" })).toEqual([]);
  expect(marksOf({ urgent: true, goal: true, research: "person", check: true, thinking: "deep" })).toEqual([
    "urgent",
    "goal",
    "research",
    "check",
    "deep",
  ]);
  expect(marksOf({ research: "agent" })).toEqual(["researchByAgent"]);
  // What a fast answer leaves out is not said.
  expect(marksOf({ fast: true, check: true, thinking: "deep" })).toEqual(["fast"]);
});
