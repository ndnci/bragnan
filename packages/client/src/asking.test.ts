import { expect, it } from "vitest";
import { isAsking } from "./asking";

const quiet = { isLoading: false, isFetching: false, isPlaceholderData: false };

it("waits while nothing was read, or while what is shown was found for other words", () => {
  expect(isAsking({ ...quiet, isLoading: true, isFetching: true })).toBe(true);
  expect(isAsking({ ...quiet, isFetching: true, isPlaceholderData: true })).toBe(true);
});

it("does not wait for what is read again by itself, nor for a list that asks nothing yet", () => {
  expect(isAsking({ ...quiet, isFetching: true })).toBe(false);
  expect(isAsking(quiet)).toBe(false);
  expect(isAsking({ ...quiet, isPlaceholderData: true })).toBe(false);
});
