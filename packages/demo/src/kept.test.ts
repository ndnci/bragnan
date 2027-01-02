import { expect, it } from "vitest";
import type { Item } from "./contract";
import { DemoKept } from "./kept";

const V1 = "/api/v1";

it("a text of the demo is written again when it is asked for, and a new one says what it would hold", () => {
  let now = Date.UTC(2027, 0, 4, 9);
  let n = 0;
  const kept = new DemoKept(
    () => now,
    () => `id-${++n}`,
  );
  const id = kept.first();
  const read = (one = id) => (kept.answer("GET", `${V1}/kept-texts/${one}`, {}) as { text: Item }).text;
  expect(read()).toMatchObject({ writing: false, hours: 6, state: "on" });
  expect(JSON.stringify(read().last)).toContain("This week in town");

  const before = kept.signature();
  expect(kept.has("POST", `${V1}/automations/${id}/run`)).toBe(true);
  expect(kept.has("POST", `${V1}/automations/other/run`)).toBe(false);
  kept.answer("POST", `${V1}/automations/${id}/run`, {});
  expect(read().writing).toBe(true);
  expect(kept.signature()).toBe(before);
  now += 10_000;
  expect(kept.signature()).not.toBe(before);
  expect(read().writing).toBe(false);

  const asked = {
    asks: "The films of the week",
    time: "08:00",
    days: ["MO"],
    monthly_budget_micros: 500_000,
  };
  const made = (kept.answer("POST", `${V1}/kept-texts`, asked) as { text: Item }).text;
  expect(made).toMatchObject({ writing: true, last: null, name: "The films of the week", days: ["MO"] });
  now += 10_000;
  const film = String(made.automation_id);
  expect(JSON.stringify(read(film).last)).toContain("no model works here");
  // Another rhythm: nothing is written again.
  kept.answer("PUT", `${V1}/kept-texts/${film}`, { ...asked, hours: 2 });
  expect(read(film)).toMatchObject({ writing: false, hours: 2, days: [] });
  kept.answer("PUT", `${V1}/automations/${film}/paused`, { paused: true });
  expect(read(film)).toMatchObject({ state: "paused", next_at: null });
  expect(kept.answer("GET", `${V1}/kept-texts/none`, {})).toBeUndefined();
});
