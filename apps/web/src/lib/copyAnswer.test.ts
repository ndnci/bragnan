import { describe, expect, it } from "vitest";
import { pictureScale } from "./copyAnswer";

describe("the picture of an answer", () => {
  it("is twice as large, unless a browser could not draw it", () => {
    expect(pictureScale(680, 900)).toBe(2);
    const long = pictureScale(680, 30_000);
    expect(30_056 * long).toBeLessThanOrEqual(16_000);
    expect(736 * 30_056 * long * long).toBeLessThanOrEqual(16_000_001);
  });
});
