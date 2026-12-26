import { describe, expect, it } from "vitest";
import { openingView, READABLE, slide } from "./mapView";

const line = (n: number) =>
  Array.from({ length: n }, (_, i) => ({ x: i * 276, y: 0, width: 224, height: 76 }));
const room = { width: 850, height: 420 };

describe("where a map of steps opens", () => {
  it("shows everything in the middle when it can be read", () => {
    const boxes = line(3);
    const v = openingView(boxes, boxes[0], room);
    expect(v.zoom).toBe(1);
    expect(v.x).toBeCloseTo((850 - 776) / 2);
  });
  it("starts at the first step when there are too many to read", () => {
    const boxes = line(24);
    const v = openingView(boxes, boxes[0], room);
    expect(v.zoom).toBeGreaterThan(READABLE);
    expect(v.x).toBe(24);
  });
  it("shows the last step with those before it, and nothing past it", () => {
    const boxes = line(24);
    const last = boxes[23]!;
    const v = openingView(boxes, last, room);
    expect(v.x + (last.x + last.width) * v.zoom).toBeCloseTo(850 - 24);
  });
});

describe("the wheel along the thread", () => {
  const at = { x: 24, y: 0, zoom: 1 };
  it("goes forward, and stops at both ends", () => {
    expect(slide(at, 100, 3000, 850)).toBe(-76);
    expect(slide(at, -100, 3000, 850)).toBe(24);
    expect(slide(at, 9000, 3000, 850)).toBe(850 - 24 - 3000);
  });
  it("leaves the page its wheel when everything is seen", () => {
    expect(slide({ ...at, x: 200 }, 100, 400, 850)).toBe(200);
  });
});
