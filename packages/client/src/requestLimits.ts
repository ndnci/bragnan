/** What a request can be given beyond the limits of the instance (ADR-0098). */
import type { Numbers } from "./money";
import type { Thinking } from "./thinking";

/** The times a request can be given, in minutes: from a quarter of an hour to a week (ADR-0098). */
export const DURATIONS = [15, 30, 60, 120, 240, 480, 1440, 4320, 10080] as const;

/** A number of minutes in the person's language: "45 minutes", "2 hours", "3 days". */
export function formatMinutes(format: Numbers, minutes: number): string {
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

/** What a request may be given before it is sent, in the composer's "+" (ADR-0098) and send button. */
export interface RequestOptions {
  research: boolean;
  /** How much it thinks before it answers; null: as its model usually does (ADR-0170). */
  thinking: Thinking | null;
  /** It cannot wait: the person's other requests let it go first (ADR-0172). */
  urgent: boolean;
  /** It checks its answer against what was asked before it gives it (ADR-0237). */
  check: boolean;
  /** The message is a goal: Bragnan goes on by itself until it is reached (ADR-0193). */
  goal: boolean;
  budgetMicros: number | null;
  minutes: number | null;
  /** What it may use of the person: what Bragnan knows of them, or nothing (ADR-0118). */
  private: "with_memory" | "blank" | null;
}

export const NO_OPTIONS: RequestOptions = {
  research: false,
  thinking: null,
  urgent: false,
  check: false,
  goal: false,
  budgetMicros: null,
  minutes: null,
  private: null,
};

/** Whether a request is given the same in both. */
export const sameOptions = (a: RequestOptions, b: RequestOptions): boolean =>
  (Object.keys(NO_OPTIONS) as (keyof RequestOptions)[]).every((k) => a[k] === b[k]);

/** What a request was given, to show it again in the composer when its message is changed (ADR-0199). */
export const optionsOf = (run: {
  research?: string | null;
  thinking?: string | null;
  check?: boolean;
  budget_micros?: number | null;
  time_limit_min?: number | null;
}): RequestOptions => ({
  ...NO_OPTIONS,
  research: run.research === "person",
  thinking: run.thinking === "quick" || run.thinking === "deep" ? run.thinking : null,
  check: run.check === true,
  budgetMicros: run.budget_micros ?? null,
  minutes: run.time_limit_min ?? null,
});
