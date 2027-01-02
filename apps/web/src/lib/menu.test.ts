import { describe, expect, it } from "vitest";
import { isNear, menuFor, menuItems, orbitalAngle, orbitalPosition, ringFits } from "./menu";

describe("the menu around the sphere", () => {
  it("starts at 6 o'clock and turns clockwise", () => {
    const at = (angle: number) => orbitalPosition(angle, 100);
    expect(at(0).x).toBeCloseTo(0);
    expect(at(0).y).toBeCloseTo(100); // 6 o'clock
    expect(at(90).x).toBeCloseTo(-100); // 9 o'clock
    expect(at(180).y).toBeCloseTo(-100); // noon
    expect(at(270).x).toBeCloseTo(100); // 3 o'clock
  });

  it("spreads items regularly over 360°", () => {
    const n = menuItems.length;
    const angles = menuItems.map((_, i) => orbitalAngle(i, n));
    expect(angles[0]).toBe(0);
    angles.slice(1).forEach((a, i) => expect(a - angles[i]!).toBeCloseTo(360 / n));
    expect(360 - angles.at(-1)!).toBeCloseTo(360 / n);
  });

  it("is one list, with Administration for the roles that open some of it", () => {
    const admin = menuFor({ role: { capabilities: ["audit"] }, features: ["tables", "home"] }).map(
      (m) => m.id,
    );
    expect(admin).toEqual(menuItems.map((m) => m.id));
    expect(admin[0]).toBe("activity");
    expect(admin.slice(-2)).toEqual(["account", "admin"]);
    expect(
      menuFor({ role: { capabilities: ["ask", "write"] }, features: ["tables", "home"] }).map((m) => m.id),
    ).toEqual(admin.slice(0, -1));
    expect(menuFor(null).map((m) => m.id)).not.toContain("admin");
    // A place of something this instance does not offer is not there at all.
    expect(menuFor({ role: { capabilities: ["ask"] }, features: [] }).map((m) => m.id)).not.toContain(
      "tables",
    );
  });

  it("forgives a click just beside a button, not one far from all", () => {
    const boxes = [{ left: 100, top: 100, right: 140, bottom: 140 }];
    expect(isNear(120, 120, boxes)).toBe(true);
    expect(isNear(170, 120, boxes)).toBe(true);
    expect(isNear(160, 160, boxes)).toBe(true);
    expect(isNear(175, 175, boxes)).toBe(false); // 49 px away, diagonally
    expect(isNear(400, 120, boxes)).toBe(false);
    expect(isNear(0, 0, [])).toBe(false);
  });

  it("keeps its items apart, or says the circle is too small for them", () => {
    // Twelve items of 80 px: a chord of 2 r sin(15°) needs a radius of about 155 px.
    expect(ringFits(178, 12, 80)).toBe(true);
    // Every place of the menu, in a window 720 px high: 391 px are left there for its area (RadialMenu.tsx).
    expect(ringFits(391 * 0.445, menuItems.length, 72)).toBe(true);
    expect(ringFits(98, 12, 80)).toBe(false);
    expect(ringFits(115, 12, 58)).toBe(true);
    expect(ringFits(10, 1, 80)).toBe(true);
  });
});
