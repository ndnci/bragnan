import { expect, test } from "vitest";
import { yearsOf } from "./memories";

const taken = (id: string, taken_on: string) =>
  ({ file: { id }, taken_on }) as Parameters<typeof yearsOf>[0][0];

test("pictures are put together by year, the last one first", () => {
  const all = [taken("a", "2025-07-14"), taken("b", "2023-07-14"), taken("c", "2023-07-14")];
  expect(yearsOf(all, "2026-07-14")).toEqual([
    { year: "2025", ago: 1, files: ["a"] },
    { year: "2023", ago: 3, files: ["b", "c"] },
  ]);
});

test("around a New Year, one of this January is not of no year ago", () => {
  expect(yearsOf([taken("a", "2026-01-01")], "2026-12-31")[0]!.ago).toBe(1);
});
