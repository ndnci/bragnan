import type { RequestHelper } from "@/lib/api";

/** Drawn one by one up to here; past it, they are one crown with their number (ADR-0123). */
export const FLAMES = 12;
/** Rays of the crown, whatever the number of helpers. */
export const RAYS = 72;

export type HelperMood = "works" | "waits" | "done" | "failed";

export const moodOf = (status: string): HelperMood =>
  status === "running"
    ? "works"
    : status === "succeeded"
      ? "done"
      : status === "failed" || status === "cancelled"
        ? "failed"
        : "waits";

/** Between 0 and 1, always the same for the same place: no flame is quite like its neighbour. */
export const wobble = (n: number) => {
  const x = Math.sin(n * 127.1 + 11.7) * 43758.5453;
  return x - Math.floor(x);
};

export interface Flame {
  /** Its root on the sphere, its tip, and the way it points, in degrees. */
  x: number;
  y: number;
  angle: number;
  /** The thread that ties it to the sphere. */
  thread: string;
  /** Of the drop, from its root to its tip. */
  length: number;
}

/** The sphere is 61 of the 100 units of its square (Presence). */
const SPHERE = 30.5;

const at = (angle: number, radius: number) => {
  const a = (angle * Math.PI) / 180;
  return [50 + radius * Math.cos(a), 50 + radius * Math.sin(a)] as const;
};
const n = (x: number) => Math.round(x * 100) / 100;

/**
 * Where `count` flames stand: around the sphere, but not straight above nor below, where the bubble
 * and the words are. The first at the top right, then round like the hand of a clock.
 */
export function flames(count: number): Flame[] {
  const side = Math.ceil(count / 2);
  return Array.from({ length: count }, (_, i) => {
    const right = i < side;
    const [place, of] = right ? [i, side] : [i - side, count - side];
    // 116 degrees on each side.
    const along = of === 1 ? 0.5 : place / (of - 1);
    const angle = (right ? -58 + 116 * along : 122 + 116 * along) + (wobble(i) - 0.5) * 5;
    const reach = SPHERE + 6 + wobble(i + 40) * 2.4;
    const [x0, y0] = at(angle, SPHERE - 1);
    const [cx, cy] = at(angle + (wobble(i + 80) > 0.5 ? 7 : -7), SPHERE + 3);
    const [x, y] = at(angle, reach);
    return {
      x: n(x),
      y: n(y),
      angle: n(angle),
      thread: `M${n(x0)} ${n(y0)}Q${n(cx)} ${n(cy)} ${n(x)} ${n(y)}`,
      length: n(6.4 + wobble(i + 120) * 1.8),
    };
  });
}

/** The crown of many: a ray each 5 degrees, longer and denser as they are more. */
export function crown(count: number): { path: string; strong: boolean }[] {
  const fill = Math.min(1, Math.log10(Math.max(count, 10)) / 4);
  return Array.from({ length: RAYS }, (_, i) => {
    const angle = (360 / RAYS) * i;
    const long = 2.5 + (4 + 6 * fill) * wobble(i + 200) ** 1.6;
    const [ax, ay] = at(angle - 1.9, SPHERE + 0.8);
    const [bx, by] = at(angle + 1.9, SPHERE + 0.8);
    const [tx, ty] = at(angle + (wobble(i + 300) - 0.5) * 6, SPHERE + 0.8 + long);
    return {
      path: `M${n(ax)} ${n(ay)}Q${n((ax + tx) / 2)} ${n((ay + ty) / 2)} ${n(tx)} ${n(ty)}Q${n((bx + tx) / 2)} ${n((by + ty) / 2)} ${n(bx)} ${n(by)}Z`,
      strong: wobble(i + 400) < 0.25 + 0.6 * fill,
    };
  });
}

/** Those shown one by one: the ones at work, then the ones that wait, then the latest. */
export const inFront = (helpers: readonly RequestHelper[]) => helpers.slice(0, FLAMES);
