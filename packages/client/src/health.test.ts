import { expect, it } from "vitest";
import {
  average,
  Days,
  figure,
  localDay,
  nightHours,
  nights,
  timeline,
  without,
  workoutNumbered,
  workoutOf,
} from "./health";

it("fills the days nothing is known of, the oldest first", () => {
  const days = [
    { day: "2026-03-01", steps: 4000 },
    { day: "2026-02-27", steps: 2000 },
  ];
  const line = timeline(days, "steps", 4, "2026-03-01");
  expect(line).toEqual([
    { day: "2026-02-26", value: null },
    { day: "2026-02-27", value: 2000 },
    { day: "2026-02-28", value: null },
    { day: "2026-03-01", value: 4000 },
  ]);
  expect(average(line)).toBe(3000);
  expect(average([{ value: null }])).toBeNull();
});

it("takes the heart at rest when the phone knows it", () => {
  expect(figure({ day: "2026-03-01", heart_average: 71, heart_resting: 54 }, "heart")).toBe(54);
  expect(figure({ day: "2026-03-01", heart_average: 71 }, "heart")).toBe(71);
  expect(figure({ day: "2026-03-01", steps: 0 }, "steps")).toBe(0);
});

it("knows a workout by its word, and calls the others other", () => {
  expect(workoutOf("running")).toBe("running");
  expect(workoutOf("underwater_hockey")).toBe("other");
});

it("writes the day of the person, not that of Greenwich", () => {
  expect(localDay(new Date(2026, 0, 5, 23, 59))).toBe("2026-01-05");
});

const at = (day: number, hour: number, minute = 0) => new Date(2026, 2, day, hour, minute).getTime();

it("counts a night once, on the day it ends", () => {
  const night = nights([
    { from: at(1, 23), to: at(1, 23, 50) },
    { from: at(2, 0, 10), to: at(2, 7) },
    // The same night, told by another app.
    { from: at(1, 23, 30), to: at(2, 6) },
    // A nap of the evening goes with the night that comes.
    { from: at(2, 18, 30), to: at(2, 19) },
  ]);
  expect(Object.fromEntries(night)).toEqual({ "2026-03-02": 480, "2026-03-03": 30 });
});

it("takes the moments awake out of a night", () => {
  const night = { from: at(1, 23), to: at(2, 7) };
  const awake = [
    { from: at(2, 3), to: at(2, 3, 20) },
    { from: at(2, 6, 45), to: at(2, 7) },
  ];
  expect(without(night, awake)).toEqual([
    { from: at(1, 23), to: at(2, 3) },
    { from: at(2, 3, 20), to: at(2, 6, 45) },
  ]);
  expect(without(night, [])).toEqual([night]);
});

it("names the workouts of both phones", () => {
  expect(workoutNumbered("apple", 37)).toBe("running");
  expect(workoutNumbered("android", 56)).toBe("running");
  expect(workoutNumbered("android", 37)).toBe("hiking");
  expect(workoutNumbered("apple", 3000)).toBe("other");
});

it("sends what is known of a day, and leaves a device's mistake out", () => {
  const days = new Days();
  days.set("2026-03-02", "steps", 8123.6);
  days.set("2026-03-02", "weight", 70.46);
  days.set("2026-03-02", "heart_low", 0);
  days.set("2026-03-03", "heart_high", 900);
  days.workout(new Date(2026, 2, 1, 9), "running", 31.4);
  days.workout(new Date(2026, 2, 1, 9), "running", 0.2);
  expect(days.between("2026-03-01", "2026-03-03")).toEqual([
    { day: "2026-03-01", workouts: [{ kind: "running", minutes: 31 }] },
    { day: "2026-03-02", steps: 8124, weight: 70.5, workouts: [] },
  ]);
});

it("draws the nights beside whole hours, up to the longest one", () => {
  expect(nightHours([{ value: 441 }, { value: null }])).toEqual([0, 180, 360, 540]);
  expect(nightHours([{ value: 540 }])).toEqual([0, 180, 360, 540]);
  expect(nightHours([{ value: null }])).toEqual([0, 180]);
});
