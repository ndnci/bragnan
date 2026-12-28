import { expect, it } from "vitest";
import { describeRhythm } from "./describe";

const t = (key: string, values?: Record<string, string | number>) => `${key} ${JSON.stringify(values ?? {})}`;

it("says the rhythm of another assistant in words, or leaves it as it was written", () => {
  expect(describeRhythm("*/30 * * * *", t)).toBe('when.minutes {"count":30}');
  expect(describeRhythm("0 19 * * *", t)).toBe('when.daily {"interval":1,"time":"19:00"}');
  expect(describeRhythm("0 10 * * 1-5", t)).toContain("when.weekly");
  expect(describeRhythm("RRULE:FREQ=DAILY;BYHOUR=7;BYMINUTE=30", t)).toContain("07:30");
  for (const other of ["every 90m", "0 9 1-7 * 1", ""]) expect(describeRhythm(other, t)).toBe(other);
});
