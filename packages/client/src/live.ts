/**
 * Views that read an API the person connected, and buttons that send to one (ADR-0138). The server does
 * both: an app names the view as the answer holds it, never an address, and gets what to show. What the
 * web and the phone decide the same way is here.
 */
import type { FormField, FormValue } from "./views";

/** What the server says of a live view. */
export interface LiveReading {
  state: "ready" | "empty" | "ask" | "reading" | "failed";
  /** What the view shows, as if the answer held it. */
  data?: unknown;
  read_at?: string | null;
  /** Seconds during which opening the answer again asks the API nothing. */
  keep: number;
  /** Seconds between two readings while it is on screen; 0: never by itself. */
  every: number;
  api?: { id: string; name: string } | null;
  asks: string;
  problem?: string | null;
}

export interface Followed extends LiveReading {
  /** Readings that failed one after the other. */
  failures: number;
  /** Times it was asked while somebody else was reading it. */
  waits: number;
}

/** A reading, with how the ones before it went. */
export const followed = (now: LiveReading, before?: Followed): Followed => ({
  ...now,
  failures: now.problem ? (before?.failures ?? 0) + 1 : 0,
  waits: now.state === "reading" ? (before?.waits ?? 0) + 1 : 0,
});

/** Readings that may fail before the page stops by itself: the person asks again. */
const TRIES = 3;
/** Somebody else is reading it: looked at again every two seconds, ten times at most. */
const WAITS = 10;

/** In how many milliseconds a view on screen is read again; false: not by itself. */
export function nextReading(view: Followed | undefined): number | false {
  if (!view) return false;
  if (view.state === "reading") return view.waits < WAITS && 2_000;
  if (view.state === "ask" || view.failures >= TRIES) return false;
  return view.every > 0 && Math.max(30, view.every) * 1000;
}

export const KEEP_CHOICES = [0, 60, 300, 900, 3600, 21_600, 86_400, 604_800];
export const EVERY_CHOICES = [0, 30, 60, 300, 900, 3600];

/** The choices of a list, with the one in use when the assistant wrote another. */
export const withOwn = (choices: readonly number[], own: number) =>
  [...new Set([...choices, own])].sort((a, b) => a - b);

/** Seconds as people say them: the largest unit that is whole. */
export function inUnits(seconds: number): { unit: "seconds" | "minutes" | "hours" | "days"; n: number } {
  if (seconds % 86_400 === 0) return { unit: "days", n: seconds / 86_400 };
  if (seconds % 3600 === 0) return { unit: "hours", n: seconds / 3600 };
  if (seconds % 60 === 0) return { unit: "minutes", n: seconds / 60 };
  return { unit: "seconds", n: seconds };
}

export const LIVE_PROBLEMS = [
  "invalid",
  "waiting",
  "off",
  "no_key",
  "read_only",
  "home_only",
  "no_connection",
  "not_allowed",
  "unauthorized",
  "not_found",
  "rate_limited",
  "unreachable",
  "timeout",
  "refused",
  "too_large",
  "not_json",
  "way_out",
  "address_refused",
  "misfit",
] as const;
export type LiveProblem = (typeof LIVE_PROBLEMS)[number];

/** A code of the server; one of a later version is the most general. */
export const liveProblem = (code: string | null | undefined): LiveProblem | null =>
  code ? (LIVE_PROBLEMS.find((p) => p === code) ?? "refused") : null;

const REPAIRED: Partial<Record<LiveProblem, "apis" | "permissions" | "waysOut" | "assistant">> = {
  no_connection: "apis",
  waiting: "apis",
  off: "apis",
  no_key: "apis",
  read_only: "apis",
  unauthorized: "apis",
  not_allowed: "permissions",
  way_out: "waysOut",
  address_refused: "waysOut",
  invalid: "assistant",
  not_found: "assistant",
  too_large: "assistant",
  not_json: "assistant",
  misfit: "assistant",
};
/** Where a problem is repaired: a screen, or the assistant that wrote the view; null: by waiting. */
export const repairedBy = (problem: LiveProblem) => REPAIRED[problem] ?? null;

/** The values of a form by the names of its fields, each as its type is sent. */
export function namedValues(
  fields: readonly FormField[],
  values: Readonly<Record<number, FormValue>>,
): Record<string, FormValue> {
  return Object.fromEntries(
    fields.flatMap((field, i) => {
      const value = values[i] ?? (field.type === "switch" ? false : undefined);
      if (!field.name || value === undefined || value === "") return [];
      const number = field.type === "number" || field.type === "rating";
      return [[field.name, number ? Number(value) : value]];
    }),
  );
}
