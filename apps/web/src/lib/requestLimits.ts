import type { Private } from "@bragnan/presence/states";
import type { RunLimits, RunStopped } from "./runStream";

/**
 * Whether the limit a request waits at is one the person gave it: only a new budget or more time
 * lets it go on, not the instance's limits once again.
 */
export function ownLimit(stopped: RunStopped | null, limits: RunLimits | null): boolean {
  if (stopped?.reason === "request_budget" || stopped?.reason === "cost_unknown") return true;
  return stopped?.reason === "time_limit" && limits?.minutes != null;
}

/** What a private request may use of the person: what Bragnan knows of them, or nothing (ADR-0118). */
export type { Private };
