import { describe, expect, it } from "vitest";
import { OrbSpin } from "./orbSpin";
import { Projection } from "./hologram/projection";
import { Stage } from "./stage";
import { universe } from "./universe";

const view = { left: 0, top: 0, width: 400, height: 800 };
const place = { view, orb: { left: 100, top: 100, width: 200, height: 200 }, composer: 100, pixelRatio: 2 };
const known = universe(
  [
    { id: "a", kind: "context", label: "A", weight: 3 },
    { id: "b", kind: "person", label: "B", weight: 1 },
  ],
  [{ from: "a", to: "b", kind: "about", weight: 1 }],
);

describe("the scene", () => {
  it("puts the sphere where the screen says, and moves only while there is a reason", () => {
    const stage = new Stage(new OrbSpin(), new Projection(null), null, 2);
    stage.show({ state: "thinking", theme: "light", mark: "blank" });
    stage.know(known.planets, known.threads, true);
    expect(stage.busy).toBe(false);
    stage.frame(0.016, place);
    const ball = stage.root.children.find((o) => o.type === "Group")!;
    expect(ball.position.toArray()).toEqual([0, 0.5, 0]);
    expect(ball.scale.x).toBeGreaterThan(0.2);
    expect(ball.scale.x).toBeLessThan(0.25);
    stage.signal({ type: "sent" });
    expect(stage.busy).toBe(true);
    for (let i = 0; i < 60; i++) stage.frame(0.1, place);
    expect(stage.busy).toBe(false);
    stage.dispose();
  });

  it("finds the planet under a finger", () => {
    const stage = new Stage(new OrbSpin(), new Projection(null), null, 2);
    stage.know(known.planets, known.threads, true);
    const p = known.planets[0]!;
    const [x, y] = [((p.u + 1) / 2) * view.width, ((1 - p.v) / 2) * view.height];
    expect(stage.at(x, y, view)?.planet.id).toBe(p.id);
    expect(stage.at(-500, -500, view)).toBeNull();
  });
});
