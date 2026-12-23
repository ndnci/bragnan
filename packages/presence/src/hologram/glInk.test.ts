import { describe, expect, it } from "vitest";
import { colourOf, GlInk } from "./glInk";
import { HEIGHT, WIDTH } from "./pen";

/** The triangles drawn, as places on the sheet, with the depth of each. */
function triangles(ink: GlInk) {
  const { position } = (ink as unknown as { data: { position: Float32Array } }).data;
  return Array.from({ length: ink.corners / 3 }, (_, t) => {
    const corner = (c: number) => {
      const i = (t * 3 + c) * 3;
      return [((position[i]! + 1) / 2) * WIDTH, ((1 - position[i + 1]!) / 2) * HEIGHT] as const;
    };
    return { at: [corner(0), corner(1), corner(2)] as const, depth: position[t * 9 + 2]! };
  });
}
const area = (ink: GlInk) =>
  triangles(ink).reduce((sum, { at: [a, b, c] }) => {
    return sum + Math.abs((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2;
  }, 0);

describe("the ink of the phone", () => {
  it("reads both ways a colour is written", () => {
    expect(colourOf("#ff0080")).toEqual([1, 0, 128 / 255, 1]);
    expect(colourOf("rgba(255, 51, 0, 0.25)")).toEqual([1, 0.2, 0, 0.25]);
  });

  it("fills a box, and a round one", () => {
    const ink = new GlInk();
    ink.beginPath();
    ink.rect(10, 20, 30, 40);
    ink.fill();
    expect(area(ink)).toBeCloseTo(1200, 0);
    ink.clearRect();
    expect(ink.corners).toBe(0);
    ink.beginPath();
    ink.arc(100, 100, 50, 0, Math.PI * 2);
    ink.fill();
    expect(area(ink) / (Math.PI * 2500)).toBeGreaterThan(0.98);
    expect(area(ink) / (Math.PI * 2500)).toBeLessThanOrEqual(1);
  });

  it("fills a shape that turns both ways without going outside of it", () => {
    const ink = new GlInk();
    ink.beginPath();
    // An L: a fan from its first corner would cover more.
    for (const [x, y] of [
      [60, 0],
      [60, 60],
      [0, 60],
      [0, 40],
      [40, 40],
      [40, 0],
    ] as const)
      ink.lineTo(x, y);
    ink.closePath();
    ink.fill();
    expect(area(ink)).toBeCloseTo(2000, 0);
  });

  it("moves, turns and grows what is drawn, until it is restored", () => {
    const ink = new GlInk();
    ink.save();
    ink.translate(100, 100);
    ink.rotate(Math.PI / 2);
    ink.scale(2, 2);
    ink.beginPath();
    ink.rect(0, 0, 10, 20);
    ink.fill();
    const xs = triangles(ink).flatMap((t) => t.at.map((c) => c[0]));
    const ys = triangles(ink).flatMap((t) => t.at.map((c) => c[1]));
    expect([Math.min(...xs), Math.max(...xs)].map(Math.round)).toEqual([60, 100]);
    expect([Math.min(...ys), Math.max(...ys)].map(Math.round)).toEqual([100, 120]);
    ink.restore();
    ink.clearRect();
    ink.beginPath();
    ink.rect(0, 0, 10, 20);
    ink.fill();
    expect(area(ink)).toBeCloseTo(200, 0);
  });

  it("draws a line as wide as asked, round at its ends", () => {
    const ink = new GlInk();
    ink.lineWidth = 6;
    ink.beginPath();
    ink.moveTo(50, 50);
    ink.lineTo(150, 50);
    ink.stroke();
    const at = triangles(ink).flatMap((t) => t.at);
    const [xs, ys] = [at.map((c) => c[0]), at.map((c) => c[1])];
    expect(Math.max(...ys) - Math.min(...ys)).toBeCloseTo(6, 1);
    expect(Math.min(...xs)).toBeCloseTo(47, 0);
    expect(Math.max(...xs)).toBeCloseTo(153, 0);
  });

  it("gives each thing one depth, nearer than what came before", () => {
    const ink = new GlInk();
    for (const x of [0, 5]) {
      ink.beginPath();
      ink.moveTo(x, 0);
      ink.lineTo(x + 40, 40);
      ink.lineTo(x, 80);
      ink.stroke();
    }
    const depths = [...new Set(triangles(ink).map((t) => t.depth))];
    expect(depths).toHaveLength(2);
    expect(depths[1]).toBeLessThan(depths[0]!);
  });

  it("draws nothing for what cannot be seen", () => {
    const ink = new GlInk();
    ink.globalAlpha = 0;
    ink.beginPath();
    ink.rect(0, 0, 10, 10);
    ink.fill();
    expect(ink.corners).toBe(0);
  });

  it("keeps everything when it needs more room", () => {
    const ink = new GlInk();
    for (let i = 0; i < 3000; i++) {
      ink.beginPath();
      ink.rect(0, 0, 10, 10);
      ink.fill();
    }
    expect(area(ink)).toBeCloseTo(300_000, -2);
  });
});
