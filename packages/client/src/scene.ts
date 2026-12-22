/**
 * A scene of an answer (ADR-0112): bodies in space, where each one is at any moment, and how it looks
 * from somewhere. Metres, z up, quaternions written w, x, y, z. Nothing here draws: the web gives it
 * to the graphics card, or draws these same faces as SVG where there is none, like the phone.
 */
import { chartColors } from "./chart";
import { misfit, viewContract, type SceneBody } from "./views";

export type Vec = [number, number, number];
export type Quat = [number, number, number, number];

/** A body of a scene file: one of the shapes, or a mesh of its own. */
export interface Body extends Omit<SceneBody, "shape" | "size"> {
  shape: SceneBody["shape"] | "mesh";
  size?: number[];
  /** Of a mesh: its corners, and its triangles as places in that list. */
  points?: number[][];
  faces?: number[][];
}
export interface Scene {
  title?: string;
  fps?: number;
  bodies: Body[];
}

/** What a file of Files may hold: far more than an answer, and still something a phone can open. */
export const SCENE_FILE = {
  bytes: 40 * 1024 * 1024,
  bodies: 500,
  frames: 20_000,
  corners: 200_000,
  faces: 400_000,
};
/** More faces than this are for a graphics card. */
export const DRAWN_FACES = 6000;
const FPS = 30;

const isNumbers = (value: unknown, least: number, most: number): value is number[] =>
  Array.isArray(value) &&
  value.length >= least &&
  value.length <= most &&
  value.every((n) => typeof n === "number" && Number.isFinite(n));

const bodySchema = viewContract.scene.schema.properties!.bodies!.items!;

function readBody(value: unknown): Body | null {
  if (typeof value !== "object" || value === null) return null;
  const { path, ...rest } = value as Body;
  if (path !== undefined && path !== null) {
    if (!Array.isArray(path) || path.length === 0 || path.length > SCENE_FILE.frames) return null;
    if (!path.every((p) => isNumbers(p, 3, 7))) return null;
  }
  if (rest.shape === "mesh") {
    const { points, faces } = rest;
    if (!Array.isArray(points) || points.length > SCENE_FILE.corners) return null;
    if (!Array.isArray(faces) || faces.length > SCENE_FILE.faces) return null;
    if (!points.every((p) => isNumbers(p, 3, 3))) return null;
    const corner = (i: number) => Number.isInteger(i) && i >= 0 && i < points.length;
    if (!faces.every((f) => isNumbers(f, 3, 3) && f.every(corner))) return null;
    // Everything but its shape is written like any other body.
    if (misfit(bodySchema, { ...rest, shape: "box", size: [1] })) return null;
  } else if (misfit(bodySchema, rest)) return null;
  return { ...rest, ...(path ? { path } : {}) };
}

/** A `.scene.json` file, or null when it is not one. */
export function readScene(text: string): Scene | null {
  try {
    const { title, fps, bodies } = JSON.parse(text) as Partial<Scene>;
    if (!Array.isArray(bodies) || bodies.length === 0 || bodies.length > SCENE_FILE.bodies) return null;
    const read = bodies.map(readBody);
    if (read.some((b) => b === null)) return null;
    return {
      ...(typeof title === "string" ? { title: title.slice(0, 200) } : {}),
      ...(typeof fps === "number" && fps >= 1 && fps <= 120 ? { fps } : {}),
      bodies: read as Body[],
    };
  } catch {
    return null;
  }
}

/** What a file is, from its first bytes: its name can be anything. */
export function modelKind(head: Uint8Array): "glb" | "scene" | "stl" {
  const start = String.fromCharCode(...head.subarray(0, 64)).trimStart();
  if (start.startsWith("glTF")) return "glb";
  return start.startsWith("{") ? "scene" : "stl";
}

/** An STL file as one mesh, for where there is no graphics card; null when it is not one or is too large. */
export function readStl(bytes: ArrayBuffer): Scene | null {
  const view = new DataView(bytes);
  const count = bytes.byteLength >= 84 ? view.getUint32(80, true) : 0;
  let points: number[][];
  if (count > 0 && bytes.byteLength === 84 + count * 50) {
    if (count > DRAWN_FACES) return null;
    points = Array.from({ length: count * 3 }, (_, i) => {
      // Each triangle: its normal, three corners, and two bytes nobody uses.
      const from = 84 + Math.floor(i / 3) * 50 + 12 + (i % 3) * 12;
      return [0, 4, 8].map((k) => view.getFloat32(from + k, true));
    });
  } else {
    const text = new TextDecoder().decode(bytes);
    if (!/^\s*solid/.test(text)) return null;
    points = [...text.matchAll(/vertex\s+(\S+)\s+(\S+)\s+(\S+)/g)].map((m) => m.slice(1, 4).map(Number));
  }
  if (points.length < 3 || points.length > DRAWN_FACES * 3) return null;
  if (!points.every((p) => isNumbers(p, 3, 3))) return null;
  const faces = Array.from({ length: Math.floor(points.length / 3) }, (_, i) => [
    i * 3,
    i * 3 + 1,
    i * 3 + 2,
  ]);
  return { bodies: [{ shape: "mesh", points, faces }] };
}

/** How long the movement lasts, in seconds; 0 when nothing moves. */
export function duration(scene: Scene): number {
  const frames = scene.bodies.reduce((most, b) => Math.max(most, b.path?.length ?? 0), 0);
  return Math.max(0, frames - 1) / (scene.fps ?? FPS);
}

const unit = (q: readonly number[]): Quat => {
  const long = Math.hypot(...q);
  return long > 0 ? (q.map((n) => n / long) as Quat) : [1, 0, 0, 0];
};

/** Where a body is at a moment, between the two frames around it. */
export function poseAt(body: Body, seconds: number, fps = FPS): { at: Vec; turn: Quat } {
  const path = body.path;
  const own = unit(body.turn ?? [1, 0, 0, 0]);
  if (!path?.length) return { at: [...(body.at ?? [0, 0, 0])] as Vec, turn: own };
  const frame = Math.min(path.length - 1, Math.max(0, seconds * fps));
  const [from, to] = [path[Math.floor(frame)]!, path[Math.ceil(frame)]!];
  const part = frame - Math.floor(frame);
  const between = (i: number) => from[i]! + (to[i]! - from[i]!) * part;
  const at: Vec = [between(0), between(1), between(2)];
  if (from.length < 7 || to.length < 7) return { at, turn: own };
  // The same turn is written two ways: the shorter way round is taken.
  const same = [3, 4, 5, 6].reduce((sum, i) => sum + from[i]! * to[i]!, 0) < 0 ? -1 : 1;
  const turn = [3, 4, 5, 6].map((i) => from[i]! + (to[i]! * same - from[i]!) * part);
  return { at, turn: unit(turn) };
}

/** A point turned by a quaternion. */
export function turned([w, x, y, z]: Quat, [a, b, c]: Vec): Vec {
  const [tx, ty, tz] = [2 * (y * c - z * b), 2 * (z * a - x * c), 2 * (x * b - y * a)];
  return [a + w * tx + y * tz - z * ty, b + w * ty + z * tx - x * tz, c + w * tz + x * ty - y * tx];
}

/** The sizes of a body, with what was left out. */
export function sizesOf(body: Body): Vec {
  const [a = 1, b, c] = body.size ?? [];
  if (body.shape === "sphere") return [a, a, a];
  return [a, b ?? a, c ?? a];
}

/** The colour of a body: its own, else one of those of charts; the ground stays quiet. */
export const colorOf = (body: Body, i: number, dark = false): string =>
  body.color ??
  (body.shape === "plane"
    ? dark
      ? "#4a4760"
      : "#d9d6e6"
    : chartColors[dark ? "dark" : "light"][i % chartColors.light.length]!);

/** From the centre of a body to its farthest point. */
function reach(body: Body): number {
  if (body.shape === "mesh") return (body.points ?? []).reduce((m, p) => Math.max(m, Math.hypot(...p)), 0);
  const [a, b, c] = sizesOf(body);
  switch (body.shape) {
    case "sphere":
      return a;
    case "box":
      return Math.hypot(a, b, c) / 2;
    case "plane":
      return Math.hypot(a, b) / 2;
    case "capsule":
      return a + b / 2;
    default:
      return Math.hypot(a, b / 2);
  }
}

export interface Bounds {
  center: Vec;
  radius: number;
}

/** What has to be seen: every body, everywhere it goes. The ground does not count beside others. */
export function boundsOf(scene: Scene): Bounds {
  const solid = scene.bodies.filter((b) => b.shape !== "plane");
  const low: Vec = [Infinity, Infinity, Infinity];
  const high: Vec = [-Infinity, -Infinity, -Infinity];
  const seen: { path: number[][]; every: number; far: number }[] = [];
  for (const body of solid.length ? solid : scene.bodies) {
    // A part is often far from its own origin: its corners say where it is.
    const still = body.shape === "mesh" && !body.path?.length;
    const { at, turn } = poseAt(body, 0);
    const corners = () =>
      (body.points as Vec[]).map((p) => {
        const [x, y, z] = turned(turn, p);
        return [x + at[0], y + at[1], z + at[2]];
      });
    const far = still ? 0 : reach(body);
    const path = still ? corners() : body.path?.length ? body.path : [at];
    const every = still ? 1 : Math.max(1, Math.floor(path.length / 500));
    seen.push({ path, every, far });
    for (let i = 0; i < path.length; i += every)
      for (const k of [0, 1, 2] as const) {
        low[k] = Math.min(low[k], path[i]![k]! - far);
        high[k] = Math.max(high[k], path[i]![k]! + far);
      }
  }
  const middle = (k: 0 | 1 | 2) => (low[k] + high[k]) / 2;
  const center: Vec = [middle(0), middle(1), middle(2)];
  // What goes round does not fill the corners of the box around it: the farthest point says more.
  let radius = 1e-6;
  for (const { path, every, far } of seen)
    for (let i = 0; i < path.length; i += every)
      radius = Math.max(radius, Math.hypot(...minus(path[i] as Vec, center)) + far);
  return { center, radius };
}

/** How a scene is looked at while it plays. */
export interface Framing {
  /** What has to be seen at a moment. */
  at: (seconds: number) => Bounds;
  /** The side of the ground's squares, when the view moves along with what crosses it. */
  tile: number | null;
}
const framings = new WeakMap<Scene, Framing>();
const MOMENTS = 200;

/**
 * The whole scene, all the time. Except for something made of several parts that crosses a ground much
 * larger than itself, such as a robot that walks thirty metres: it would be a speck, so the view goes
 * along with it, over squares that show how fast it goes. One ball that is thrown is not followed: the
 * way it goes is what there is to see.
 */
export function framingOf(scene: Scene): Framing {
  const known = framings.get(scene);
  if (known) return known;
  const made = framed(scene);
  framings.set(scene, made);
  return made;
}

function framed(scene: Scene): Framing {
  const whole = boundsOf(scene);
  const still: Framing = { at: () => whole, tile: null };
  const parts = scene.bodies.filter((b) => b.shape !== "plane");
  if (parts.length === scene.bodies.length || parts.length < 3) return still;
  if (parts.some((b) => (b.path?.length ?? 0) < 2)) return still;
  const middle = (seconds: number): Vec => {
    const sum: Vec = [0, 0, 0];
    for (const b of parts) poseAt(b, seconds, scene.fps).at.forEach((v, k) => (sum[k as 0] += v));
    return [sum[0] / parts.length, sum[1] / parts.length, sum[2] / parts.length];
  };
  const lasts = duration(scene);
  let radius = 0;
  let [low, high] = [Infinity, -Infinity];
  for (let i = 0; i <= MOMENTS; i++) {
    const seconds = (lasts * i) / MOMENTS;
    const center = middle(seconds);
    [low, high] = [Math.min(low, center[2]), Math.max(high, center[2])];
    for (const b of parts) {
      const { at } = poseAt(b, seconds, scene.fps);
      radius = Math.max(radius, Math.hypot(...minus(at, center)) + reach(b));
    }
  }
  if (whole.radius < radius * 3) return still;
  // A jump is seen as one: the view goes up only with what really leaves the ground.
  const flies = high - low > radius * 2;
  return {
    at: (seconds) => {
      const [x, y, z] = middle(seconds);
      return { center: [x, y, flies ? z : (low + high) / 2], radius };
    },
    tile: 10 ** Math.round(Math.log10(radius)),
  };
}

/** The other colour of the squares of a ground. */
export const tileColor = (color: string, dark = false): string => {
  const part = (i: number) => {
    const v = parseInt(color.slice(i, i + 2), 16) * (dark ? 1.35 : 0.9);
    return Math.min(255, Math.round(v)).toString(16).padStart(2, "0");
  };
  return `#${part(1)}${part(3)}${part(5)}`;
};

/** From where a scene is looked at: around it, above it, how near. Angles in radians. */
export interface Look {
  around: number;
  above: number;
  near: number;
}
export const FIRST_LOOK: Look = { around: -0.9, above: 0.42, near: 1 };
/** Of the whole height of the picture, in radians. */
export const FIELD = (40 * Math.PI) / 180;

/** A look after a move of the finger or a key: never under the ground's edge nor over the top. */
export const moved = (look: Look, around: number, above: number, near = 1): Look => ({
  around: look.around + around,
  above: Math.min(1.5, Math.max(-0.35, look.above + above)),
  near: Math.min(8, Math.max(0.3, look.near * near)),
});

/** Where the eye is, for a picture this much wider than it is high. */
export function eyeOf(look: Look, { center, radius }: Bounds, ratio: number): Vec {
  // The narrower side of the picture has to hold everything.
  const half = Math.min(FIELD / 2, Math.atan(Math.tan(FIELD / 2) * ratio));
  const far = ((radius / Math.sin(half)) * 1.05) / look.near;
  const flat = Math.cos(look.above) * far;
  return [
    center[0] + flat * Math.cos(look.around),
    center[1] + flat * Math.sin(look.around),
    center[2] + Math.sin(look.above) * far,
  ];
}

const minus = (a: Vec, b: Vec): Vec => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a: Vec, b: Vec): Vec => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
const dot = (a: Vec, b: Vec) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const norm = (a: Vec): Vec => {
  const long = Math.hypot(...a) || 1;
  return [a[0] / long, a[1] / long, a[2] / long];
};

interface Solid {
  points: Vec[];
  faces: number[][];
}

/** Rings of points around z, closed at both ends. */
function lathe(rings: readonly [radius: number, z: number][], sides = 14): Solid {
  const points = rings.flatMap(([r, z]) =>
    Array.from({ length: sides }, (_, i): Vec => {
      const a = (i / sides) * 2 * Math.PI;
      return [r * Math.cos(a), r * Math.sin(a), z];
    }),
  );
  const ring = (n: number) => Array.from({ length: sides }, (_, i) => n * sides + i);
  const faces = rings.slice(1).flatMap((_, n) =>
    ring(n).map((from, i) => {
      const next = n * sides + ((i + 1) % sides);
      return [from, next, next + sides, from + sides];
    }),
  );
  return { points, faces: [ring(0).reverse(), ...faces, ring(rings.length - 1)] };
}

/** The faces of a body around its own centre, turning left seen from outside. */
export function solidOf(body: Body): Solid {
  const [a, b, c] = sizesOf(body);
  switch (body.shape) {
    case "mesh":
      return { points: (body.points ?? []) as Vec[], faces: body.faces ?? [] };
    case "plane": {
      const [x, y] = [a / 2, b / 2];
      return {
        points: [
          [-x, -y, 0],
          [x, -y, 0],
          [x, y, 0],
          [-x, y, 0],
        ],
        faces: [[0, 1, 2, 3]],
      };
    }
    case "box": {
      const points = [-1, 1].flatMap((z) =>
        [
          [-1, -1],
          [1, -1],
          [1, 1],
          [-1, 1],
        ].map(([x, y]): Vec => [(x! * a) / 2, (y! * b) / 2, (z * c) / 2]),
      );
      const around = [0, 1, 2, 3].map((i) => [i, (i + 1) % 4, ((i + 1) % 4) + 4, i + 4]);
      return { points, faces: [[3, 2, 1, 0], ...around, [4, 5, 6, 7]] };
    }
    case "cone":
      return lathe([
        [a, -b / 2],
        [a * 1e-3, b / 2],
      ]);
    case "cylinder":
      return lathe([
        [a, -b / 2],
        [a, b / 2],
      ]);
    default: {
      // A ball, or a capsule: a ball whose halves are apart.
      const apart = body.shape === "capsule" ? b / 2 : 0;
      const angles = [-85, -60, -30, 0, ...(apart ? [0] : []), 30, 60, 85];
      const middle = angles.indexOf(0);
      return lathe(
        angles.map((deg, i) => {
          const angle = (deg * Math.PI) / 180;
          return [a * Math.cos(angle), a * Math.sin(angle) + (i <= middle ? -apart : apart)];
        }),
      );
    }
  }
}

/** The squares of a ground around what is followed: those farther would be too many to draw. */
function squaresOf(
  ground: Body,
  tile: number,
  seconds: number,
  scene: Scene,
  { center, radius }: Bounds,
): Solid & { dark: boolean[] } {
  const [wide, long] = sizesOf(ground);
  const { at } = poseAt(ground, seconds, scene.fps);
  const points: Vec[] = [];
  const faces: number[][] = [];
  const dark: boolean[] = [];
  const range = (half: number, middle: number) => {
    const from = Math.floor(Math.max(-half, middle - radius * 7) / tile);
    const to = Math.ceil(Math.min(half, middle + radius * 7) / tile);
    return Array.from({ length: Math.max(0, to - from) }, (_, i) => from + i);
  };
  const within = (v: number, half: number) => Math.min(half, Math.max(-half, v * tile));
  for (const i of range(wide / 2, center[0] - at[0]))
    for (const j of range(long / 2, center[1] - at[1])) {
      const [x0, x1] = [within(i, wide / 2), within(i + 1, wide / 2)];
      const [y0, y1] = [within(j, long / 2), within(j + 1, long / 2)];
      const n = points.length;
      points.push([x0, y0, 0], [x1, y0, 0], [x1, y1, 0], [x0, y1, 0]);
      faces.push([n, n + 1, n + 2, n + 3]);
      dark.push((i + j) % 2 !== 0);
    }
  return { points, faces, dark };
}

const LIGHT = norm([0.45, -0.6, 1]);

function shaded(color: string, light: number): string {
  const part = (i: number) => Math.round(parseInt(color.slice(i, i + 2), 16) * light);
  return `rgb(${part(1)},${part(3)},${part(5)})`;
}

/** A face to draw, the farthest first. */
export interface Face {
  points: string;
  fill: string;
}
/** The faces of a scene at a moment, as seen in a picture of this size; null when there are too many. */
export function facesOf(
  scene: Scene,
  seconds: number,
  look: Look,
  bounds: Bounds,
  [width, height]: readonly [number, number],
  dark = false,
): Face[] | null {
  const eye = eyeOf(look, bounds, width / height);
  const ahead = norm(minus(bounds.center, eye));
  const right = norm(cross(ahead, [0, 0, 1]));
  const up = cross(right, ahead);
  const scale = height / 2 / Math.tan(FIELD / 2);
  const near = bounds.radius * 1e-3;
  const drawn: (Face & { far: number })[] = [];
  let count = 0;
  const { tile } = framingOf(scene);
  for (const [i, body] of scene.bodies.entries()) {
    const squares = tile && body.shape === "plane" ? squaresOf(body, tile, seconds, scene, bounds) : null;
    const { points, faces } = squares ?? solidOf(body);
    count += faces.length;
    if (count > DRAWN_FACES) return null;
    const pose = poseAt(body, seconds, scene.fps);
    const placed = points.map((p) => {
      const [x, y, z] = turned(pose.turn, p);
      return [x + pose.at[0], y + pose.at[1], z + pose.at[2]] as Vec;
    });
    const seen = placed.map((p) => {
      const from = minus(p, eye);
      const deep = dot(from, ahead);
      const at = scale / Math.max(deep, near);
      return { x: width / 2 + dot(from, right) * at, y: height / 2 - dot(from, up) * at, deep };
    });
    const color = colorOf(body, i, dark);
    // A sheet has two sides; so may a mesh, whose triangles turn as they like.
    const sheet = body.shape === "plane" || body.shape === "mesh";
    for (const [n, face] of faces.entries()) {
      const [p, q, r] = [placed[face[0]!]!, placed[face[1]!]!, placed[face[2]!]!];
      const out = norm(cross(minus(q, p), minus(r, p)));
      const facing = dot(out, minus(eye, p));
      if (!sheet && facing <= 0) continue;
      const corners = face.map((n) => seen[n]!);
      if (corners.some((c) => c.deep <= near)) continue;
      const lit = dot(facing < 0 ? minus([0, 0, 0], out) : out, LIGHT);
      drawn.push({
        points: corners.map((c) => `${c.x.toFixed(1)},${c.y.toFixed(1)}`).join(" "),
        fill: shaded(squares?.dark[n] ? tileColor(color, dark) : color, 0.62 + 0.38 * Math.max(0, lit)),
        // The ground is under everything that stands on it.
        far:
          corners.reduce((sum, c) => sum + c.deep, 0) / corners.length + (body.shape === "plane" ? 1e9 : 0),
      });
    }
  }
  return drawn.sort((a, b) => b.far - a.far).map(({ points, fill }) => ({ points, fill }));
}

/** What is said of a scene to who cannot see it: the names of its bodies, once each. */
export const saidOf = (scene: Scene): string[] => [
  ...new Set(scene.bodies.flatMap((b) => (b.label ? [b.label] : []))),
];

/** Moments as people read them: 0:07, 1:12. */
export const clock = (seconds: number): string => {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
};
