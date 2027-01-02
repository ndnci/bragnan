import { expect, test } from "vitest";
import { gaugeLook, gaugesReady } from "./gauge";
import type { Worth } from "./values";

const values = [
  { name: "spent", kind: "number", value: 30, shape: {} },
  { name: "budget", kind: "number", value: 120, shape: {} },
  { name: "empty", kind: "number", value: null, shape: {} },
] as unknown as Worth[];

test("a gauge fills up to what it should reach, a number or other data", () => {
  expect(gaugeLook({ value: "spent", most: 60 }, values)).toEqual({
    least: 0,
    most: 60,
    full: 0.5,
    reached: 0.5,
  });
  expect(gaugeLook({ value: "spent", most_value: "budget" }, values)?.full).toBe(0.25);
  // Beyond it, the ring is full and the share is still told.
  expect(gaugeLook({ value: "spent", most: 20 }, values)).toMatchObject({ full: 1, reached: 1.5 });
  expect(gaugeLook({ value: "spent", least: 40, most: 50 }, values)?.full).toBe(0);
});

test("it waits for what is worth nothing", () => {
  expect(gaugeLook({ value: "empty", most: 60 }, values)).toBeNull();
  expect(gaugeLook({ value: "spent", most_value: "empty" }, values)).toBeNull();
  expect(gaugeLook({ value: "spent", most_value: "gone" }, values)).toBeNull();
});

test("it is kept once what it should reach is known", () => {
  expect(gaugesReady(undefined)).toBe(true);
  expect(gaugesReady([{ value: "spent" }])).toBe(false);
  expect(gaugesReady([{ value: "spent", most: 0 }])).toBe(false);
  expect(gaugesReady([{ value: "spent", most_value: "" }])).toBe(false);
  expect(
    gaugesReady([
      { value: "spent", most_value: "budget" },
      { value: "budget", most: 5 },
    ]),
  ).toBe(true);
});
