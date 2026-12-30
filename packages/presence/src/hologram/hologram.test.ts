import { describe, expect, it } from "vitest";
import { actsOf, Director, HOLD_MS, LINGER_MS, LAST_MS, type Act, type Step } from "./director";
import { DRAW, STILL } from "./draw";
import { HEIGHT, Pen, WIDTH, type Ink } from "./pen";
import { drawScenes, inksOf } from "./projection";
import { SCENES, sceneOf, type Scene } from "./scenes";

const step = (tool: string | null, status = "running", kind = "tool"): Step => ({
  id: `${tool}`,
  kind,
  tool,
  status,
});
const act = (scene: Scene): Act => ({ scene, step: step(scene) });

/** A canvas that only remembers what it was asked. */
function paper() {
  const asked: { name: string; args: unknown[] }[] = [];
  const c = new Proxy({ globalAlpha: 1 } as Record<string, unknown>, {
    get: (of, name: string) =>
      name in of
        ? of[name]
        : (...args: unknown[]) => {
            asked.push({ name, args });
            return { addColorStop: () => undefined, width: 10 };
          },
    set: (of, name: string, value) => {
      asked.push({ name, args: [value] });
      of[name] = value;
      return true;
    },
  });
  return { asked, pen: new Pen(c as unknown as Ink, inksOf("dark")) };
}

describe("the scene of an action", () => {
  it("is its own, none for what is only thinking, and one shared by the tools of apps", () => {
    expect(sceneOf(step("web_search"))).toBe("search");
    expect(sceneOf(step("update_plan"))).toBeNull();
    expect(sceneOf(step("weather__forecast"))).toBe("generic");
    expect(sceneOf(step(null, "running", "model"))).toBeNull();
  });

  it("draws something at any time, with numbers a canvas can use, and says nothing", () => {
    for (const scene of SCENES) {
      for (const t of [0, 0.4, 1.3, 2.9, 4.6, 7.2, 63.7, STILL[scene]]) {
        const { asked, pen } = paper();
        DRAW[scene](pen, t, { picture: null, ratio: 1.6 });
        const bad = asked.filter((a) => a.args.some((x) => typeof x === "number" && !Number.isFinite(x)));
        expect(bad, `${scene} at ${t}`).toEqual([]);
        // Words are lines of light: a scene never shows text, so it never shows what a tool returned.
        expect(
          asked.filter(
            (a) => /Text$/.test(a.name) && !/^[{}<>/$%#+=;:.!?*0-9▸>_ -]*$/.test(String(a.args[0])),
          ),
        ).toEqual([]);
      }
      const { asked, pen } = paper();
      DRAW[scene](pen, STILL[scene], { picture: null, ratio: 1.6 });
      expect(asked.length, scene).toBeGreaterThan(8);
    }
  });

  it("moves, and is never still for long", () => {
    const seen = { picture: null, ratio: 1.6 };
    const still: [Scene, number][] = [];
    for (const scene of SCENES) {
      let [before, since, longest] = ["", 0, 0];
      for (let i = 0; i <= 120; i++) {
        const { asked, pen } = paper();
        DRAW[scene](pen, i / 10, seen);
        const now = JSON.stringify(asked);
        if (now !== before) [before, since] = [now, i];
        longest = Math.max(longest, i - since);
      }
      still.push([scene, longest / 10]);
    }
    // Seconds without a movement.
    expect(still.filter(([, seconds]) => seconds > 1)).toEqual([]);
  });

  it("starts from an empty canvas, also with several at a time", () => {
    const { asked, pen } = paper();
    drawScenes(pen, ["mail", "memory", "code"], 1, { picture: null, ratio: 1.6 });
    expect(asked[0]).toEqual({ name: "clearRect", args: [0, 0, WIDTH, HEIGHT] });
  });
});

describe("what is projected", () => {
  it("is what is under way: the newest in front, a scene once, three at most", () => {
    const steps = [
      step("web_search", "succeeded"),
      step("recall"),
      step("web_read"),
      { ...step("web_read"), id: "again" },
      step("update_plan"),
      step("mail_search", "waiting_user"),
      step("run_code"),
    ];
    expect(actsOf(steps).map((a) => a.scene)).toEqual(["code", "mail", "read"]);
    expect(actsOf(steps)[2]!.step.id).toBe("again");
  });

  it("stays long enough to be seen, then goes to the newest", () => {
    const d = new Director();
    expect(d.next([act("search")], false, 0).on[0]!.scene).toBe("search");
    const soon = d.next([act("mail")], false, 500);
    expect(soon.on[0]!.scene).toBe("search");
    expect(soon.again).toBe(HOLD_MS - 500);
    expect(d.next([act("code")], false, HOLD_MS).on[0]!.scene).toBe("code");
  });

  it("waits for the next action before it leaves, less so at the end", () => {
    const d = new Director();
    d.next([act("search")], false, 0);
    expect(d.next([], false, 5_000)).toMatchObject({ on: [{ scene: "search" }], again: LINGER_MS });
    expect(d.next([act("search")], false, 6_000).again).toBeNull();
    expect(d.next([], true, 10_000).again).toBe(LAST_MS);
    expect(d.next([], true, 10_000 + LAST_MS).on).toEqual([]);
  });

  it("shows nothing for a request opened once it is over", () => {
    expect(new Director().next([], true, 0)).toEqual({ on: [], again: null });
  });
});
