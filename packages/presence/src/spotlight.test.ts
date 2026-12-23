import { describe, expect, it } from "vitest";
import { cardPosition, holePath, spotlight } from "./spotlight";

const screen = { width: 1280, height: 800 };
const card = { width: 330, height: 160 };

describe("geometry", () => {
  const inside = (p: { left: number; top: number }) =>
    p.left >= 0 && p.top >= 0 && p.left + card.width <= screen.width && p.top + card.height <= screen.height;

  it("keeps the words on screen and off the place", () => {
    const places = [
      { left: 1200, top: 20, width: 40, height: 40 },
      { left: 300, top: 700, width: 680, height: 80 },
      { left: 20, top: 300, width: 180, height: 34 },
      { left: 500, top: 250, width: 300, height: 300 },
    ];
    for (const place of places) {
      const light = spotlight(place, screen);
      const at = cardPosition(light, card, screen);
      expect(inside(at)).toBe(true);
      const apart =
        at.left >= light.left + light.width ||
        at.left + card.width <= light.left ||
        at.top >= light.top + light.height ||
        at.top + card.height <= light.top;
      expect(apart).toBe(true);
    }
    expect(inside(cardPosition({ left: 4, top: 4, width: 1272, height: 792 }, card, screen))).toBe(true);
    expect(inside(cardPosition(null, card, screen))).toBe(true);
  });

  it("cuts a closed hole in the veil", () => {
    const path = holePath({ left: 10, top: 20, width: 100, height: 40 }, screen);
    expect(path.match(/Z/g)).toHaveLength(2);
    expect(path).not.toContain("NaN");
  });
});
