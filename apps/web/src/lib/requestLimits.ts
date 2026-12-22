import type { useFormatter } from "next-intl";
import type { RunLimits, RunStopped } from "./runStream";

/** The times a request can be given, in minutes: from a quarter of an hour to a week (ADR-0098). */
export const DURATIONS = [15, 30, 60, 120, 240, 480, 1440, 4320, 10080] as const;

/** A number of minutes in the person's language: "45 minutes", "2 hours", "3 days". */
export function formatMinutes(format: ReturnType<typeof useFormatter>, minutes: number): string {
  const [value, unit] =
    minutes >= 1440 && minutes % 1440 === 0
      ? [minutes / 1440, "day"]
      : minutes >= 60 && minutes % 60 === 0
        ? [minutes / 60, "hour"]
        : minutes >= 90
          ? [Math.round((minutes / 60) * 10) / 10, "hour"]
          : [minutes, "minute"];
  return format.number(value, { style: "unit", unit, unitDisplay: "long" });
}

/**
 * Whether the limit a request waits at is one the person gave it: only a new budget or more time
 * lets it go on, not the instance's limits once again.
 */
export function ownLimit(stopped: RunStopped | null, limits: RunLimits | null): boolean {
  if (stopped?.reason === "request_budget" || stopped?.reason === "cost_unknown") return true;
  return stopped?.reason === "time_limit" && limits?.minutes != null;
}

/** What a private request may use of the person: what Bragnan knows of them, or nothing (ADR-0118). */
export type Private = "with_memory" | "blank";

/** What a request may be given before it is sent, in the composer's "+" (ADR-0098) and send button. */
export interface RequestOptions {
  research: boolean;
  budgetMicros: number | null;
  minutes: number | null;
  private: Private | null;
}

export const NO_OPTIONS: RequestOptions = {
  research: false,
  budgetMicros: null,
  minutes: null,
  private: null,
};
