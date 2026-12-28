/**
 * What a request that checks its answer before it gives it says of that check (`run.check`, ADR-0237): the points
 * drawn from what was asked, and whether each one holds.
 */

const STATES = ["listing", "writing", "checking", "correcting", "done", "unavailable"] as const;
export type CheckState = (typeof STATES)[number];

export interface CheckPoint {
  text: string;
  /** Null until it was looked at. */
  holds: boolean | null;
  /** Why it does not. */
  why: string | null;
  /** The words of the draft that break it. */
  quote: string | null;
}

export interface Check {
  state: CheckState;
  points: CheckPoint[];
  /** How many times the answer was corrected. */
  corrections: number;
}

const words = (v: unknown) => (typeof v === "string" && v.trim() ? v : null);

export function readCheck(payload: Record<string, unknown>): Check | null {
  const state = STATES.find((s) => s === payload.state);
  if (!state) return null;
  const points = Array.isArray(payload.points) ? (payload.points as (Record<string, unknown> | null)[]) : [];
  return {
    state,
    corrections: typeof payload.corrections === "number" ? payload.corrections : 0,
    points: points.flatMap((p) => {
      const text = words(p?.text);
      return text
        ? [
            {
              text,
              holds: typeof p?.holds === "boolean" ? p.holds : null,
              why: words(p?.why),
              quote: words(p?.quote),
            },
          ]
        : [];
    }),
  };
}

/** The points that do not hold. */
export const broken = (check: Check): CheckPoint[] => check.points.filter((p) => p.holds === false);

/** It works on a draft that nobody sees yet. */
export const isChecking = (check: Check | null | undefined): boolean =>
  check?.state === "writing" || check?.state === "checking" || check?.state === "correcting";

/** Whether there are points to show. */
export const hasPoints = (check: Check | null | undefined): check is Check =>
  !!check && check.state !== "unavailable" && check.points.length > 0;
