import { describe, expect, it } from "vitest";
import { swiped } from "./swipe";

const from = { x: 200, y: 300 };

describe("a finger from one answer to the other", () => {
  it("goes on towards the start of the line, and back the other way", () => {
    expect(swiped(from, { x: 100, y: 310 }, false)).toBe("next");
    expect(swiped(from, { x: 300, y: 310 }, false)).toBe("previous");
    expect(swiped(from, { x: 100, y: 310 }, true)).toBe("previous");
  });

  it("is neither a tap nor a scroll", () => {
    expect(swiped(from, { x: 170, y: 300 }, false)).toBeNull();
    expect(swiped(from, { x: 100, y: 380 }, false)).toBeNull();
  });
});
