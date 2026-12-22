import { describe, expect, it } from "vitest";
import {
  boundsOf,
  clock,
  duration,
  eyeOf,
  facesOf,
  FIRST_LOOK,
  framingOf,
  modelKind,
  moved,
  poseAt,
  readScene,
  readStl,
  saidOf,
  solidOf,
  turned,
  type Body,
  type Quat,
  type Scene,
  type Vec,
} from "./scene";
import { readView } from "./views";

const ball: Body = {
  shape: "sphere",
  size: [0.5],
  label: "Ball",
  path: [
    [0, 0, 2],
    [2, 0, 0],
  ],
};
const half = Math.SQRT1_2;
const about = (got: readonly number[], wanted: readonly number[]) =>
  got.forEach((n, i) => expect(n).toBeCloseTo(wanted[i]!, 6));

describe("a scene", () => {
  it("places a body between two frames, and keeps it at the last one", () => {
    about(poseAt(ball, 0.5, 1).at, [1, 0, 1]);
    about(poseAt(ball, 99, 1).at, [2, 0, 0]);
    expect(duration({ fps: 10, bodies: [ball] })).toBeCloseTo(0.1);
    expect(duration({ bodies: [{ shape: "box", size: [1, 1, 1] }] })).toBe(0);
  });

  it("turns the shorter way round", () => {
    const quarter: Quat = [half, 0, 0, half];
    about(turned(quarter, [1, 0, 0]), [0, 1, 0]);
    const body: Body = {
      shape: "box",
      size: [1, 1, 1],
      // The second is the same turn as the first, written with the other sign.
      path: [
        [0, 0, 0, ...quarter],
        [0, 0, 0, ...quarter.map((n) => -n)],
      ],
    };
    about(turned(poseAt(body, 0.5, 1).turn, [1, 0, 0]), [0, 1, 0]);
  });

  it("holds everything a body goes through, without the ground", () => {
    const { center, radius } = boundsOf({ bodies: [{ shape: "plane", size: [900, 900] }, ball] });
    about(center, [1, 0, 1]);
    expect(radius).toBeLessThan(3);
    // Seen from there, all of it is in front.
    expect(Math.hypot(...eyeOf(FIRST_LOOK, { center, radius }, 1.5))).toBeGreaterThan(radius);
  });

  it("comes as close as what goes round allows, not as far as a box around it would", () => {
    const orbit = Array.from({ length: 100 }, (_, i) => {
      const angle = (i / 99) * 2 * Math.PI;
      return [Math.cos(angle) * 4, Math.sin(angle) * 4, 0];
    }) as Body["path"];
    const { radius } = boundsOf({ bodies: [{ shape: "sphere", size: [0.5], path: orbit }] });
    expect(radius).toBeCloseTo(4.5, 1);
  });

  it("goes along with a robot that crosses its ground, over squares", () => {
    const part = (z: number, metres: number): Body => ({
      shape: "capsule",
      size: [0.05, 0.4],
      path: [
        [0, 0, z],
        [metres, 0, z],
      ],
    });
    const ground: Body = { shape: "plane", size: [80, 6] };
    const robot = (metres: number) => [part(1.2, metres), part(0.8, metres), part(0.3, metres)];
    const walks: Scene = { fps: 1, bodies: [ground, ...robot(30)] };
    const { at, tile } = framingOf(walks);
    expect(tile).toBe(1);
    expect(at(0).radius).toBeLessThan(1);
    expect(at(0.5).center[0]).toBeCloseTo(15);
    // Around it, two colours of squares and the robot, few enough for a drawing.
    const faces = facesOf(walks, 0.5, FIRST_LOOK, at(0.5), [300, 200])!;
    expect(new Set(faces.map((f) => f.fill)).size).toBeGreaterThan(3);

    // Everything in view: a short move, one ball thrown far, and what has no ground to cross.
    for (const bodies of [
      [ground, ...robot(1)],
      [ground, part(1, 30)],
      robot(30),
      [ground, ...robot(30), { shape: "box", size: [1, 1, 1] } as Body],
    ]) {
      const still = framingOf({ fps: 1, bodies });
      expect(still.tile).toBeNull();
      expect(still.at(0.5)).toEqual(boundsOf({ fps: 1, bodies }));
    }
  });

  it("closes its solids, each face turned outwards", () => {
    for (const shape of ["box", "sphere", "cylinder", "capsule", "cone"] as const) {
      const { points, faces } = solidOf({ shape, size: [1, 2, 3] });
      for (const face of faces) {
        const [p, q, r] = face.map((i) => points[i]!) as [Vec, Vec, Vec];
        const [a, b] = [q, r].map((v) => v.map((n, k) => n - p[k]!)) as [Vec, Vec];
        const out = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        const middle = [0, 1, 2].map((k) => face.reduce((s, i) => s + points[i]![k]!, 0) / face.length);
        expect(
          out.reduce((s, n, k) => s + n * middle[k]!, 0),
          shape,
        ).toBeGreaterThan(0);
      }
    }
  });

  it("draws the faces turned to the eye, inside the picture", () => {
    const scene: Scene = { bodies: [{ shape: "box", size: [1, 1, 1], color: "#ff0000" }] };
    const faces = facesOf(scene, 0, FIRST_LOOK, boundsOf(scene), [300, 200])!;
    expect(faces).toHaveLength(3);
    for (const { points, fill } of faces) {
      expect(fill).toMatch(/^rgb\(\d+,0,0\)$/);
      for (const point of points.split(" ")) {
        const [x, y] = point.split(",").map(Number);
        expect(x! >= 0 && x! <= 300 && y! >= 0 && y! <= 200).toBe(true);
      }
    }
  });

  it("leaves what is too much for a drawing to a graphics card", () => {
    const bodies = Array.from({ length: 200 }, (): Body => ({ shape: "sphere", size: [1] }));
    expect(facesOf({ bodies }, 0, FIRST_LOOK, boundsOf({ bodies }), [300, 200])).toBeNull();
  });

  it("keeps the look above the ground and at a distance", () => {
    expect(moved(FIRST_LOOK, 0, 99).above).toBe(1.5);
    expect(moved(FIRST_LOOK, 0, -99).above).toBe(-0.35);
    expect(moved(FIRST_LOOK, 0, 0, 1000).near).toBe(8);
  });

  it("says its bodies once, and moments as people read them", () => {
    expect(saidOf({ bodies: [ball, ball, { shape: "box", size: [1] }] })).toEqual(["Ball"]);
    expect([0, 7.9, 72].map(clock)).toEqual(["0:00", "0:07", "1:12"]);
  });
});

describe("a scene file", () => {
  const triangle = {
    shape: "mesh",
    points: [
      [0, 0, 0],
      [1, 0, 0],
      [0, 1, 0],
    ],
    faces: [[0, 1, 2]],
  };
  const read = (bodies: unknown[], more = {}) => readScene(JSON.stringify({ bodies, ...more }));

  it("holds longer movements and meshes", () => {
    const path = Array.from({ length: 5000 }, (_, i) => [i, 0, 0]);
    const scene = read([{ ...ball, path }, triangle], { fps: 60, title: "Run" })!;
    expect(scene.bodies).toHaveLength(2);
    expect(duration(scene)).toBeCloseTo(4999 / 60);
  });

  it("is refused when something in it does not hold", () => {
    expect(readScene("solid part")).toBeNull();
    expect(read([])).toBeNull();
    expect(read([{ shape: "teapot", size: [1] }])).toBeNull();
    expect(read([{ ...triangle, faces: [[0, 1, 7]] }])).toBeNull();
    expect(read([{ ...ball, path: [[0, 0]] }])).toBeNull();
    expect(read([{ ...ball, color: "url(x)" }])).toBeNull();
    expect(read([{ ...triangle, color: "red" }])).toBeNull();
  });

  it("reads an STL part, written either way, where there is no graphics card", () => {
    const text = `solid part
      facet normal 0 0 1 outer loop vertex 0 0 0 vertex 1e0 0 0 vertex 0 1 0 endloop endfacet
      endsolid`;
    const bytes = new DataView(new ArrayBuffer(134));
    bytes.setUint32(80, 1, true);
    bytes.setFloat32(84 + 12 + 12, 1, true);
    bytes.setFloat32(84 + 12 + 24 + 4, 1, true);
    for (const file of [new TextEncoder().encode(text).slice().buffer, bytes.buffer])
      expect(readStl(file)?.bodies[0]).toEqual(triangle);
    expect(readStl(new TextEncoder().encode("a photo").slice().buffer)).toBeNull();
  });

  it("is known by its first bytes", () => {
    const kind = (text: string) => modelKind(new TextEncoder().encode(text));
    expect([kind("glTF\u0002"), kind(' {"bodies"'), kind("solid part")]).toEqual(["glb", "scene", "stl"]);
  });
});

it("a scene of an answer needs bodies or a file", () => {
  const block = (text: string) =>
    readView({ kind: "code", lang: "view:scene", text, closed: true } as Parameters<typeof readView>[0]);
  expect(block('{"fps": 30}')?.state).toBe("unknown");
  expect(block('{"bodies": [{"shape": "box", "size": [1, 1, 1]}]}')?.state).toBe("ready");
  expect(block('{"file": "0190b5a0-0000-7000-8000-000000000001"}')?.state).toBe("ready");
});
