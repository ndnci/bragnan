import { describe, expect, it } from "vitest";
import { layoutDiagram } from "./diagram";
import { diffLines } from "./diff";
import { project, WORLD } from "./map";
import world from "./world.json";

describe("a diagram", () => {
  const overlaps = (d: ReturnType<typeof layoutDiagram>) =>
    d.boxes.some((a, i) =>
      d.boxes
        .slice(i + 1)
        .some(
          (b) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height,
        ),
    );
  const node = (id: string) => ({ id, label: `Do the ${id} thing` });

  it("draws a way back on the side where nothing stands in its way", () => {
    const d = layoutDiagram({
      direction: "right",
      nodes: ["ask", "sam", "files"].map((id) => ({ id, label: id })),
      links: [
        { from: "ask", to: "sam" },
        { from: "ask", to: "files" },
        { from: "sam", to: "ask" },
      ],
    });
    const [sam, files] = [d.boxes.find((b) => b.id === "sam")!, d.boxes.find((b) => b.id === "files")!];
    expect(sam.y).toBeLessThan(files.y);
    const back = d.arrows
      .find((a) => a.from === "sam")!
      .path.match(/[\d.-]+/g)!
      .map(Number);
    const ys = back.filter((_, i) => i % 2 === 1);
    expect(Math.max(...ys)).toBeLessThan(files.y);
    expect(Math.min(...ys)).toBeGreaterThanOrEqual(0);
  });

  it("goes the way it is told, each box after those that lead to it", () => {
    const view = {
      nodes: ["a", "b", "c", "d"].map(node),
      links: [
        { from: "a", to: "b", label: "Yes" },
        { from: "a", to: "c", label: "No" },
        { from: "b", to: "d" },
        { from: "c", to: "d" },
      ],
    };
    const down = layoutDiagram(view);
    const y = Object.fromEntries(down.boxes.map((b) => [b.id, b.y]));
    expect(y.a).toBeLessThan(y.b!);
    expect(y.b).toBe(y.c);
    expect(y.d).toBeGreaterThan(y.c!);
    expect(overlaps(down)).toBe(false);
    const right = layoutDiagram({ ...view, direction: "right" });
    const x = Object.fromEntries(right.boxes.map((b) => [b.id, b.x]));
    expect(x.a).toBeLessThan(x.b!);
    expect(overlaps(right)).toBe(false);
  });

  it("survives loops, arrows to nowhere and boxes alone", () => {
    const d = layoutDiagram({
      nodes: [...["a", "b", "alone"].map(node), node("a")],
      links: [
        { from: "a", to: "b" },
        { from: "b", to: "a" },
        { from: "a", to: "a" },
        { from: "a", to: "nowhere" },
      ],
    });
    expect(d.boxes.map((b) => b.id)).toEqual(["a", "b", "alone"]);
    expect(d.arrows).toHaveLength(2);
    expect(overlaps(d)).toBe(false);
    for (const b of d.boxes) expect(b.x + b.width).toBeLessThanOrEqual(d.width);
  });

  it("keeps many boxes apart", () => {
    const nodes = Array.from({ length: 80 }, (_, i) => node(`n${i}`));
    const links = nodes.slice(1).map((n, i) => ({ from: `n${Math.floor(i / 3)}`, to: n.id }));
    expect(overlaps(layoutDiagram({ nodes, links }))).toBe(false);
  });
});

describe("what changed", () => {
  const short = (a: string, b: string) =>
    diffLines(a, b).map((l) => ({ same: " ", added: "+", removed: "-" })[l.kind] + l.text);
  it("keeps the lines in common", () => {
    expect(short("a\nb\nc\nd", "a\nx\nc\nd\ne")).toEqual([" a", "-b", "+x", " c", " d", "+e"]);
    expect(short("a", "a")).toEqual([" a"]);
    expect(short("", "a")).toEqual(["-", "+a"]);
  });
  it("gives up matching very long texts, not showing them", () => {
    const many = (prefix: string) => Array.from({ length: 3000 }, (_, i) => `${prefix}${i}`).join("\n");
    expect(diffLines(many("a"), many("b"))).toHaveLength(6000);
  });
});

describe("the map", () => {
  it("puts places where their country is", () => {
    const box = (code: "PT" | "NZ" | "US") => {
      const numbers = world.shapes[code].match(/-?[\d.]+/g)!.map(Number);
      const [xs, ys] = [numbers.filter((_, i) => i % 2 === 0), numbers.filter((_, i) => i % 2 === 1)];
      return [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)] as const;
    };
    for (const [code, lat, lng] of [
      ["PT", 39.5, -8.2],
      ["NZ", -41.3, 174.8],
      ["US", 39, -98],
    ] as const) {
      const [x, y] = project(lat, lng);
      const [left, right, top, bottom] = box(code);
      expect(x).toBeGreaterThan(left - 1);
      expect(x).toBeLessThan(right + 1);
      expect(y).toBeGreaterThan(top - 1);
      expect(y).toBeLessThan(bottom + 1);
    }
    expect(project(0, -180)[0]).toBeCloseTo(0);
    expect(project(0, 180)[0]).toBeCloseTo(WORLD.width);
    expect(world.dots.SG).toBeDefined();
  });
});
