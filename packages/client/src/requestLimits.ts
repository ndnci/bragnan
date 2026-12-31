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
  /** What is done in its conversation is accepted beforehand: Bragnan stops asking (ADR-0283). */
  acceptAll: boolean;
  /** A quick answer: fewer searches, less checked, and an answer with what it has after a few minutes (ADR-0286). */
  fast: boolean;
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
  acceptAll: false,
  fast: false,
  goal: false,
  budgetMicros: null,
  minutes: null,
  private: null,
};

/** What takes time and a quick answer do not go together (ADR-0286): the last one chosen stays. */
export function withOption(options: RequestOptions, change: Partial<RequestOptions>): RequestOptions {
  const now = { ...options, ...change };
  if (change.fast)
    return {
      ...now,
      research: false,
      goal: false,
      check: false,
      thinking: now.thinking === "deep" ? null : now.thinking,
    };
  const slow = change.research || change.goal || change.check || change.thinking === "deep";
  return slow ? { ...now, fast: false } : now;
}

/** After how many minutes of work a request is offered a quick answer. */
export const FAST_OFFERED_MIN = 10;

/** Whether a quick answer is worth offering to a request at work: it has worked long, and is not ending already. */
export const offersFast = (run: {
  status: string;
  fast?: boolean;
  conclude?: boolean;
  worked_min?: number;
}): boolean =>
  run.status === "running" && !run.fast && !run.conclude && (run.worked_min ?? 0) >= FAST_OFFERED_MIN;

/** What a request was given, to be shown above its question. */
export type Mark = "urgent" | "goal" | "fast" | "research" | "researchByAgent" | "check" | "deep" | "quick";

/** The options a request works with, in the order they are shown: what the person chose, and the deep research the
 *  assistant turned on by itself. */
export function marksOf(run: {
  urgent?: boolean;
  goal?: boolean;
  fast?: boolean;
  research?: string | null;
  check?: boolean;
  thinking?: string | null;
}): Mark[] {
  const marks: (Mark | false | undefined)[] = [
    run.urgent && "urgent",
    run.goal && "goal",
    run.fast && "fast",
    run.research === "person" && "research",
    run.research === "agent" && "researchByAgent",
    // A quick answer leaves them out.
    !run.fast && run.check && "check",
    !run.fast && run.thinking === "deep" && "deep",
    !run.fast && run.thinking === "quick" && "quick",
  ];
  return marks.filter((m): m is Mark => Boolean(m));
}

/** Whether a request is given the same in both. */
export const sameOptions = (a: RequestOptions, b: RequestOptions): boolean =>
  (Object.keys(NO_OPTIONS) as (keyof RequestOptions)[]).every((k) => a[k] === b[k]);

/** What a request was given, to show it again in the composer when its message is changed (ADR-0199). */
export const optionsOf = (run: {
  research?: string | null;
  thinking?: string | null;
  check?: boolean;
  accept_all?: boolean | null;
  fast?: boolean;
  budget_micros?: number | null;
  time_limit_min?: number | null;
}): RequestOptions => ({
  ...NO_OPTIONS,
  research: run.research === "person",
  thinking: run.thinking === "quick" || run.thinking === "deep" ? run.thinking : null,
  check: run.check === true,
  acceptAll: run.accept_all === true,
  fast: run.fast === true,
  budgetMicros: run.budget_micros ?? null,
  minutes: run.time_limit_min ?? null,
});

/** What the person gives every new request unless they choose otherwise for it (ADR-0269), as their account keeps it. */
export interface Usual {
  usual_thinking?: string;
  usual_research?: boolean;
  usual_check?: boolean;
  usual_accept_all?: boolean;
  usual_fast?: boolean;
  usual_budget_micros?: number;
  usual_minutes?: number;
}

/** The options a message box starts with. What the instance or their role does not allow now is left out. */
export const usualOptions = (
  usual: Usual | undefined,
  may: { thinking: boolean; research: boolean; check: boolean; acceptAll: boolean; fast: boolean },
): RequestOptions => {
  const all: RequestOptions = {
    ...NO_OPTIONS,
    thinking:
      may.thinking && (usual?.usual_thinking === "quick" || usual?.usual_thinking === "deep")
        ? usual.usual_thinking
        : null,
    research: may.research && usual?.usual_research === true,
    check: may.check && usual?.usual_check === true,
    acceptAll: may.acceptAll && usual?.usual_accept_all === true,
    budgetMicros: usual?.usual_budget_micros || null,
    minutes: usual?.usual_minutes || null,
  };
  return may.fast && usual?.usual_fast === true ? withOption(all, { fast: true }) : all;
};

/** These options, to be kept for every request: whether it is urgent or private is said each time. */
export const asUsual = (options: RequestOptions): Required<Usual> => ({
  usual_thinking: options.thinking ?? "auto",
  usual_research: options.research,
  usual_check: options.check,
  usual_accept_all: options.acceptAll,
  usual_fast: options.fast,
  usual_budget_micros: options.budgetMicros ?? 0,
  usual_minutes: options.minutes ?? 0,
});

/** Whether every request would be given the same with both. */
export const sameUsual = (a: RequestOptions, b: RequestOptions): boolean =>
  JSON.stringify(asUsual(a)) === JSON.stringify(asUsual(b));
