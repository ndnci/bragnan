import { describe, expect, it } from "vitest";
import { menuItems, orbitalPosition } from "./menu";

describe("orbital menu geometry", () => {
  it("places the first item at 6 o'clock", () => {
    const p = orbitalPosition(0, menuItems.length, 100);
    expect(p.x).toBeCloseTo(0);
    expect(p.y).toBeCloseTo(100);
  });

  it("spreads items regularly over 360°", () => {
    const n = menuItems.length;
    const pts = menuItems.map((_, i) => orbitalPosition(i, n, 1));
    for (const p of pts) expect(Math.hypot(p.x, p.y)).toBeCloseTo(1);
    const angles = pts.map((p) => Math.atan2(p.y, p.x));
    for (let i = 1; i < n; i++) {
      let d = (angles[i] ?? 0) - (angles[i - 1] ?? 0);
      if (d < 0) d += 2 * Math.PI;
      expect(d).toBeCloseTo((2 * Math.PI) / n);
    }
  });

  it("starts with Activity (eye) and ends with Settings", () => {
    expect(menuItems[0]?.id).toBe("activity");
    expect(menuItems.at(-1)?.id).toBe("settings");
    expect(menuItems).toHaveLength(10);
  });
});
