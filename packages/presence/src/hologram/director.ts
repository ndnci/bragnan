import { sceneOf, type Scene } from "./scenes";

/** What is read of a step of a request; each app has more in its own. */
export interface Step {
  id: string;
  /** `tool`, unless it says otherwise. */
  kind?: string;
  tool: string | null;
  status: string;
}

/** An action under way that has a scene. */
export interface Act<S extends Step = Step> {
  step: S;
  scene: Scene;
}

/** A scene stays at least this long, so that short actions are seen and none flickers. */
export const HOLD_MS = 2_600;
/** Between two actions the assistant thinks: the last scene waits for the next one. */
export const LINGER_MS = 4_000;
/** The same once the request ended. */
export const LAST_MS = 1_400;
/** One in front, two behind. */
export const MOST = 3;

const UNDER_WAY = ["pending", "running", "waiting_user"];

/** What it is doing, one act per scene, the newest first. */
export function actsOf<S extends Step>(steps: readonly S[]): Act<S>[] {
  const acts: Act<S>[] = [];
  for (const step of [...steps].reverse()) {
    if (acts.length === MOST) break;
    if (!UNDER_WAY.includes(step.status)) continue;
    const scene = sceneOf(step);
    if (scene && !acts.some((a) => a.scene === scene)) acts.push({ step, scene });
  }
  return acts;
}

/** Decides what is projected from what happens, which goes faster than one can look. */
export class Director<S extends Step = Step> {
  private on: readonly Act<S>[] = [];
  private since = 0;
  private ended: number | null = null;

  /** What to show at `now` (milliseconds), and when to ask again if nothing happens before. */
  next(acts: readonly Act<S>[], over: boolean, now: number): { on: readonly Act<S>[]; again: number | null } {
    const held = this.since + HOLD_MS - now;
    if (acts.length > 0) {
      this.ended = null;
      if (this.on[0]?.scene !== acts[0]!.scene) {
        if (this.on.length > 0 && held > 0) return { on: this.on, again: held };
        this.since = now;
      }
      this.on = acts;
      return { on: this.on, again: null };
    }
    if (this.on.length === 0) return { on: this.on, again: null };
    this.ended ??= now;
    const left = Math.max(held, this.ended + (over ? LAST_MS : LINGER_MS) - now);
    if (left > 0) return { on: this.on, again: left };
    this.on = [];
    return { on: this.on, again: null };
  }
}
