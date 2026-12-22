import type { Robot } from "./api";

/** What a robot can learn, the easiest first. */
export const ROBOT_TASKS = [
  "balance",
  "swim",
  "run",
  "hop",
  "walk",
] as const satisfies readonly Robot["task"][];

/** How long it learns, in minutes: a first look, the usual, a long one. */
export const ROBOT_MINUTES = [5, 15, 45] as const;
export const USUAL_MINUTES = 15;

/** Where each point of the curve is drawn, from 0 to 1, the best at the top. */
export function drawnCurve(curve: number[][]): {
  points: [number, number][];
  low: number;
  high: number;
  seconds: number;
} {
  const whole = curve.filter((p) => p.length === 2 && p.every(Number.isFinite)) as [number, number][];
  if (whole.length === 0) return { points: [], low: 0, high: 0, seconds: 0 };
  const values = whole.map((p) => p[1]);
  const low = Math.min(0, ...values);
  const high = Math.max(...values);
  const seconds = Math.max(...whole.map((p) => p[0]));
  return {
    points: whole.map(([at, v]) => [
      seconds > 0 ? at / seconds : 0,
      high > low ? 1 - (v - low) / (high - low) : 1,
    ]),
    low,
    high,
    seconds,
  };
}
