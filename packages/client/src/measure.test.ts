import { expect, test } from "vitest";
import { inUnit } from "./measure";

test("a small file is not 0 KB", () => {
  expect(inUnit(0)).toEqual({ value: 0, unit: "byte" });
  expect(inUnit(120)).toEqual({ value: 120, unit: "byte" });
  expect(inUnit(1536)).toEqual({ value: 1.5, unit: "kilobyte" });
  expect(inUnit(5 * 1024 ** 2)).toEqual({ value: 5, unit: "megabyte" });
  expect(inUnit(3 * 1024 ** 3)).toEqual({ value: 3, unit: "gigabyte" });
});
