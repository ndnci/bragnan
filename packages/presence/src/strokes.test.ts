import { describe, expect, it } from "vitest";
import { markGeometry } from "./mark";
import { lengthOf, pointsOf, spaced } from "./strokes";

describe("the strokes of an icon", () => {
  it("follows lines and arcs, relative or not", () => {
    expect(pointsOf("M3 11h18")).toEqual([
      [3, 11],
      [21, 11],
    ]);
    const hat = pointsOf("M5 11v-4a3 3 0 0 1 3 -3h8a3 3 0 0 1 3 3v4");
    expect(hat.at(-1)).toEqual([19, 11]);
    // The corner is outside: nothing goes further than the box of the hat.
    for (const [x, y] of hat) {
      expect(x).toBeGreaterThan(4.99);
      expect(x).toBeLessThan(19.01);
      expect(y).toBeGreaterThan(3.99);
    }
    expect(lengthOf(hat)).toBeCloseTo(8 + 8 + 3 * Math.PI, 1);
  });

  it("closes a circle made of two halves, on both sides", () => {
    const eye = pointsOf("M4 17a3 3 0 1 0 6 0a3 3 0 1 0 -6 0");
    expect(eye.at(-1)).toEqual([4, 17]);
    for (const [x, y] of eye) expect(Math.hypot(x - 7, y - 17)).toBeCloseTo(3);
    expect(Math.min(...eye.map(([, y]) => y))).toBeCloseTo(14);
    expect(Math.max(...eye.map(([, y]) => y))).toBeCloseTo(20);
  });

  it("cuts a line in equal parts, a dot too", () => {
    expect(spaced(pointsOf("M0 0h1h3"), 4).map(([x]) => x)).toEqual([0, 1, 2, 3, 4]);
    expect(spaced(pointsOf("M10 9h.01"), 1)).toHaveLength(2);
  });

  it("refuses what it cannot draw", () => {
    expect(() => pointsOf("M0 0c1 1 2 2 3 3")).toThrow();
  });
});

describe("the icon of a private request", () => {
  it("is whole, for both", () => {
    for (const how of ["with_memory", "blank"] as const) {
      const at = markGeometry(how).getAttribute("position");
      expect(at.count).toBeGreaterThan(1000);
      expect([...at.array].every(Number.isFinite)).toBe(true);
    }
  });
});
