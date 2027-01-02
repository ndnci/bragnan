import { expect, test } from "vitest";
import { draftOfKept, FIRST_KEPT, keptOf, keptReady, standingOf, type KeptText } from "./kept";

const text = (more: Partial<KeptText> = {}): KeptText => ({
  automation_id: "a",
  name: "The town",
  own: true,
  asks: "What is on in town",
  days: [],
  hours: 3,
  timezone: "Europe/Paris",
  monthly_budget_micros: 1_500_000,
  spent_micros: 0,
  state: "on",
  writing: false,
  pages: [],
  ...more,
});

test("what is filled in is what is sent, and comes back as it was", () => {
  const draft = { ...FIRST_KEPT, asks: " What is on in town ", cap: "1,5" };
  expect(keptOf(draft, " ")).toEqual({
    name: null,
    asks: "What is on in town",
    time: "08:00",
    days: FIRST_KEPT.days,
    monthly_budget_micros: 1_500_000,
  });
  expect(keptOf({ ...draft, every: "6" }, "Town")).toEqual({
    name: "Town",
    asks: "What is on in town",
    hours: 6,
    monthly_budget_micros: 1_500_000,
  });
  const again = draftOfKept(text());
  expect(again.every).toBe("3");
  expect(again.cap).toBe("1.5");
});

test("one without a cap, a request or a day is not ready", () => {
  const ready = { ...FIRST_KEPT, asks: "News" };
  expect(keptReady(ready)).toBe(true);
  for (const lacks of [{ asks: " " }, { cap: "" }, { cap: "0" }, { cap: "much" }, { days: [] }, { time: "" }])
    expect(keptReady({ ...ready, ...lacks }), JSON.stringify(lacks)).toBe(false);
  expect(keptReady({ ...ready, every: "2", days: [], time: "" })).toBe(true);
});

test("a widget says first what counts most", () => {
  expect(standingOf(text())).toBe("on");
  expect(standingOf(text({ failed: "no_model" }))).toBe("failed");
  expect(standingOf(text({ state: "spent", failed: "no_model" }))).toBe("spent");
  expect(standingOf(text({ state: "paused", writing: true }))).toBe("writing");
});
