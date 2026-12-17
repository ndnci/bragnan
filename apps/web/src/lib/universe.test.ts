import { describe, expect, it } from "vitest";
import { onUniverseSignal, planet, randoms, signalUniverse, TEXTURES, universe } from "./universe";

const node = (i: number, kind = "topic", weight = 1) => ({
  id: `0195a${i.toString(16).padStart(3, "0")}-7c1e-7000-8000-${(i * 7919).toString(16).padStart(12, "0")}`,
  kind,
  label: `Node ${i}`,
  weight,
});

describe("the universe", () => {
  it("keeps every planet at its place when others come, go or change order", () => {
    const some = Array.from({ length: 40 }, (_, i) => node(i));
    const more = [...Array.from({ length: 90 }, (_, i) => node(i + 100)), ...some.slice().reverse()];
    const before = new Map(universe(some, []).planets.map((p) => [p.id, p]));
    for (const p of universe(more, []).planets) {
      const was = before.get(p.id);
      if (was) expect({ ...p, size: 0 }).toEqual({ ...was, size: 0 });
    }
    // The exact place, so that a change of the formula is a decision and not an accident.
    const p = planet(node(1));
    expect([p.u, p.v, p.depth].map((n) => n.toFixed(4))).toMatchInlineSnapshot(`
      [
        "0.5839",
        "-0.5602",
        "0.9120",
      ]
    `);
  });

  it("does not move a planet when it grows or is renamed", () => {
    const [a, b] = [planet(node(5)), planet({ ...node(5), weight: 300, label: "Renamed" })];
    expect([b.u, b.v, b.depth, b.hue, b.texture]).toEqual([a.u, a.v, a.depth, a.hue, a.texture]);
    expect(b.size).toBeGreaterThan(a.size);
    expect(b.size).toBeLessThan(0.25);
  });

  it("leaves the middle to the sphere and spreads the rest all around", () => {
    const planets = universe(
      Array.from({ length: 400 }, (_, i) => node(i)),
      [],
    ).planets;
    const quadrants = [0, 0, 0, 0];
    for (const p of planets) {
      expect(Math.hypot(p.u, p.v)).toBeGreaterThan(0.33);
      // On screen: a newcomer is seen arriving.
      expect(Math.abs(p.u)).toBeLessThan(1.03);
      expect(Math.abs(p.v)).toBeLessThan(1.03);
      expect(p.depth).toBeGreaterThanOrEqual(0);
      expect(p.depth).toBeLessThanOrEqual(1);
      expect(p.texture).toBeLessThan(TEXTURES);
      quadrants[(p.u > 0 ? 1 : 0) + (p.v > 0 ? 2 : 0)]!++;
    }
    for (const q of quadrants) expect(q).toBeGreaterThan(60);
    // Far planets first: near ones are drawn over them.
    expect(planets.map((p) => p.depth)).toEqual(planets.map((p) => p.depth).sort((a, b) => b - a));
  });

  it("ties every planet to the sphere, and related planets together once", () => {
    const nodes = [node(1), node(2), node(3)];
    const edge = (a: number, b: number) => ({
      from: node(a).id,
      to: node(b).id,
      kind: "mentioned_with",
      weight: 1,
    });
    const { threads } = universe(nodes, [edge(1, 2), edge(2, 1), edge(2, 2), edge(3, 9)]);
    expect(threads.filter((t) => t.from === null)).toHaveLength(3);
    expect(threads.filter((t) => t.from !== null)).toHaveLength(1);
  });

  it("keeps every place in a crowd, with smaller planets", () => {
    const nodes = Array.from({ length: 400 }, (_, i) => node(i));
    const alone = universe(nodes.slice(0, 1), []).planets[0]!;
    const among = universe(nodes, []).planets.find((p) => p.id === alone.id)!;
    expect(among).toEqual({ ...alone, size: among.size });
    expect(among.size).toBeCloseTo(alone.size * 0.6);
    expect(universe(nodes.slice(0, 90), []).planets.find((p) => p.id === alone.id)).toEqual(alone);
  });

  it("gives well spread numbers", () => {
    const values = Array.from({ length: 500 }, (_, i) => randoms(node(i).id)).flat();
    const mean = values.reduce((a, b) => a + b, 0) / values.length;
    expect(mean).toBeGreaterThan(0.45);
    expect(mean).toBeLessThan(0.55);
  });

  it("passes signals to those who listen", () => {
    const got: string[] = [];
    const stop = onUniverseSignal((s) => got.push(s.type));
    signalUniverse({ type: "sent" });
    stop();
    signalUniverse({ type: "learnt" });
    expect(got).toEqual(["sent"]);
  });
});
