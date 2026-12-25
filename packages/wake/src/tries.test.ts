import { describe, expect, it } from "vitest";
import { nextTry } from "./tries";

describe("listening for the phrase", () => {
  it("gives up after a few failures, later each time", () => {
    const waits = [1, 2, 3, 4, 5].map(nextTry);
    expect(waits.slice(3)).toEqual([null, null]);
    const [a, b, c] = waits as number[];
    expect(a! < b! && b! < c!).toBe(true);
  });
});
