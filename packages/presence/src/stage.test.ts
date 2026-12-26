import type { BufferGeometry, Mesh, ShaderMaterial } from "three";
import { describe, expect, it } from "vitest";
import { OrbSpin } from "./orbSpin";
import { Projection } from "./hologram/projection";
import { BEAT_SECONDS, Stage } from "./stage";
import type { PresenceState } from "./states";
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

  it("beats with its colour while it waits for the person, and only then", () => {
    const seen = (state: PresenceState, still = false) => {
      const stage = new Stage(new OrbSpin(), new Projection(null), null, 2);
      stage.show({ state, still });
      stage.know(known.planets, known.threads, true);
      const ball = stage.root.children.find((o) => o.type === "Group")!.children[0] as Mesh<
        BufferGeometry,
        ShaderMaterial
      >;
      const { uStateMix, uPulse } = ball.material.uniforms;
      // Once it is settled, over two beats.
      for (let i = 0; i < 100; i++) stage.frame(0.05, place);
      const mixes = Array.from({ length: (2 * BEAT_SECONDS) / 0.05 }, () => {
        stage.frame(0.05, place);
        return uStateMix!.value as number;
      });
      stage.dispose();
      return { swing: Math.max(...mixes) - Math.min(...mixes), shape: uPulse!.value as number };
    };
    const waiting = seen("waitingConfirmation");
    expect(waiting.swing).toBeGreaterThan(0.35);
    // Its colour, not its shape.
    expect(waiting.shape).toBeLessThan(0.001);
    expect(seen("thinking").swing).toBeLessThan(0.01);
    expect(seen("waitingConfirmation", true).swing).toBeLessThan(0.01);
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
