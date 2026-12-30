/** Goals the assistant keeps at (ADR-0193): how the web and the phone say where one stands. */
import type { Schemas } from "@bragnan/sdk";

export type Goal = Schemas["Goal"];
export type GoalStands = Goal["state"] | "asking";

/** Turns one may have in all (`crates/agent/src/goals.rs`). */
export const MOST_TURNS = 50;

/** Why a goal is on hold or waits, for those that have words of their own (`crates/agent/src/goals.rs`). */
const WHY = ["day_limit", "budget", "you", "turns", "needs_person", "failed", "unchecked", "role"] as const;

/** Whether nothing more comes of it. */
export const isOver = (g: Pick<Goal, "state">) => g.state === "reached" || g.state === "stopped";

/** Whether it goes on by itself now: what is on screen follows it. */
export const goesOn = (g: Pick<Goal, "state">) => ["waiting", "working", "checking"].includes(g.state);

/** Where it stands: a turn under way may wait for an answer of the person. */
export const stateOf = (g: Pick<Goal, "state" | "run_status">): GoalStands =>
  g.state === "working" && g.run_status === "waiting_user" ? "asking" : g.state;

/** The request of its last turn that is still there. */
export const lastRun = (g: Pick<Goal, "done">): string | undefined =>
  g.done.findLast((d) => d.run_id)?.run_id ?? undefined;

export const whyOf = (g: Pick<Goal, "state" | "reason">) =>
  isOver(g) ? undefined : WHY.find((w) => w === g.reason);
