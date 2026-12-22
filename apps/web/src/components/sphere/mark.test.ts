import { describe, expect, it } from "vitest";
import { inside } from "./mark";

describe("the icon inside the sphere", () => {
  it("lies on a ball smaller than the sphere, facing the person", () => {
    for (const [x, y] of [
      [12, 12],
      [3, 11],
      [21, 21],
      [4, 17],
    ] as const) {
      const [u, v, w] = inside(x, y);
      expect(Math.hypot(u, v, w)).toBeCloseTo(0.9);
      expect(w).toBeGreaterThan(0.3);
    }
  });

  it("keeps the icon upright and the right way round", () => {
    expect(inside(12, 4)[1]).toBeGreaterThan(0);
    expect(inside(20, 12)[0]).toBeGreaterThan(0);
  });
});
