import { expect, it } from "vitest";
import { rolledUpSince } from "./stats";

it("mentions daily totals only when the period shown holds some", () => {
  const detail = "2026-09-18"; // 90 days before 17 December 2026
  expect(rolledUpSince("2026-12-11", detail)).toBe(false); // 7 days
  expect(rolledUpSince("2026-11-18", detail)).toBe(false); // 30 days
  expect(rolledUpSince("2026-09-19", detail)).toBe(false); // 90 days
  expect(rolledUpSince("2025-12-18", detail)).toBe(true); // a year
  expect(rolledUpSince("2025-12-18", null)).toBe(false); // nothing was summed up yet
});
