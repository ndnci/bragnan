import { expect, test } from "vitest";
import { habitsOf, weekOf } from "./habits";

// A Thursday.
const TODAY = "2027-01-07";
const config = {
  items: [
    { id: "read", text: "Read" },
    { id: "run", text: "Run", times: 2 },
  ],
};
const look = (days: Record<string, string[]>) => habitsOf(config, days, TODAY, 1);

test("a habit of each day counts the days in a row, whether today is done or not yet", () => {
  const [read] = look({ read: ["2027-01-04", "2027-01-05", "2027-01-06"] });
  expect(read).toMatchObject({ today: false, streak: 3, count: 3, times: 7 });
  expect(look({ read: ["2027-01-06", TODAY] })[0]).toMatchObject({ today: true, streak: 2 });
  // A day without it, and it begins again.
  expect(look({ read: ["2027-01-03", "2027-01-05"] })[0]!.streak).toBe(0);
});

test("a habit of some days counts the weeks that reached their number", () => {
  const before = ["2026-12-22", "2026-12-26", "2026-12-28", "2027-01-02"];
  expect(look({ run: before })[1]).toMatchObject({ count: 0, streak: 2, times: 2 });
  expect(look({ run: [...before, "2027-01-04", TODAY] })[1]).toMatchObject({ count: 2, streak: 3 });
  expect(look({ run: ["2026-12-22", "2026-12-26"] })[1]!.streak).toBe(0);
});

test("the week is that of the person, and the days to come are told apart", () => {
  const [read] = look({ read: [TODAY] });
  expect(read!.week[0]!.day).toBe("2027-01-04");
  expect(read!.week.at(-1)!.day).toBe("2027-01-10");
  expect(read!.week.map((d) => d.ahead)).toEqual([false, false, false, false, true, true, true]);
  expect(weekOf(TODAY, 0)).toBe("2027-01-03");
  expect(weekOf("2027-01-03", 0)).toBe("2027-01-03");
});
