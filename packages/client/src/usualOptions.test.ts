import { expect, test } from "vitest";
import { asUsual, NO_OPTIONS, sameUsual, usualOptions } from "./requestLimits";

const ALL = { thinking: true, research: true, check: true, acceptAll: true };
const usual = {
  usual_thinking: "deep",
  usual_research: true,
  usual_check: true,
  usual_accept_all: true,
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
  const none = { thinking: false, research: false, check: false, acceptAll: false };
  expect(usualOptions(usual, none)).toEqual({ ...NO_OPTIONS, budgetMicros: 500_000, minutes: 30 });
});

test("urgent and private are never kept", () => {
  expect(sameUsual({ ...NO_OPTIONS, urgent: true, private: "blank" }, NO_OPTIONS)).toBe(true);
  expect(sameUsual({ ...NO_OPTIONS, check: true }, NO_OPTIONS)).toBe(false);
});
