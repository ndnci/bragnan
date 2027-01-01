import { describe, expect, it } from "vitest";
import { TILE_KINDS } from "./pages";
import { shapeOf, shapeOfPage, WAITINGS } from "./pageShape";

describe("a page while it is read", () => {
  it("gives every kind of widget an outline", () => {
    for (const kind of TILE_KINDS) expect(WAITINGS).toContain(shapeOf(kind));
    expect(shapeOf("clock")).toBe("figure");
    expect(shapeOf("tasks")).toBe("rows");
    expect(shapeOf("of-a-later-version")).toBe("rows");
    expect(shapeOf("")).toBe("block");
  });

  it("draws a chart as it will be: bars, or a ring", () => {
    expect(shapeOf("chart")).toBe("bars");
    const tiles = [
      { id: "a", kind: "chart", config: { chart: "donut", table_id: "t" }, x: 0, y: 0, w: 6, h: 7 },
      { id: "b", kind: "chart", config: { chart: "bars" }, x: 6, y: 0, w: 6, h: 7 },
      { id: "c", kind: "note", config: { chart: "donut" }, x: 0, y: 7, w: 4, h: 4 },
    ];
    const shape = shapeOfPage(tiles);
    expect(shape.map((t) => shapeOf(t.kind, t.round))).toEqual(["ring", "bars", "text"]);
    // Kept on the device, and read again: it is still round, and nothing else of its settings was kept.
    const kept = JSON.parse(JSON.stringify(shape)) as unknown[];
    expect(shapeOfPage(kept)).toEqual(shape);
    expect(JSON.stringify(shape)).not.toContain("table_id");
  });

  it("keeps the kinds and the places of the widgets, and none of their words", () => {
    const tiles = [
      { id: "a", kind: "note", title: "Doctor", config: { text: "Call back" }, x: 0, y: 0, w: 4, h: 4 },
      { id: "b", kind: "clock", x: 4, y: 0, w: 3, h: 3 },
    ];
    const shape = shapeOfPage(tiles);
    expect(shape).toEqual([
      { id: "a", kind: "note", x: 0, y: 0, w: 4, h: 4 },
      { id: "b", kind: "clock", x: 4, y: 0, w: 3, h: 3 },
    ]);
    expect(JSON.stringify(shape)).not.toMatch(/Doctor|Call back/);
  });

  it("leaves out what is not a widget in its place", () => {
    const kept = [null, "x", { kind: "note", x: 12, y: 0, w: 4, h: 4 }, { kind: 3, x: 0, y: 0, w: 1, h: 1 }];
    expect(shapeOfPage(kept)).toEqual([]);
    expect(shapeOfPage([{ kind: "note", x: 0, y: 0, w: 4, h: 0 }])).toEqual([]);
    expect(shapeOfPage([{ kind: "note", x: 0, y: 2, w: 4, h: 4 }])).toEqual([
      { id: "0", kind: "note", x: 0, y: 2, w: 4, h: 4 },
    ]);
  });
});
