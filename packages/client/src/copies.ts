/** What a connected service holds, copied once into a table (ADR-0243): where it is, for the web and the phone. */
import type { Schemas } from "@bragnan/sdk";

export type DataCopy = Schemas["DataCopy"];

/** Why one does not go on. What this version does not know is told as a failure of this server. */
const REASONS = [
  "rate_limited",
  "unreachable",
  "failed",
  "key_refused",
  "not_connected",
  "refused",
  "unexpected_answer",
  "another_address",
  "goes_round",
  "table_full",
  "table_gone",
] as const;
export type CopyReason = (typeof REASONS)[number];
export const reasonOf = (c: DataCopy): CopyReason => REASONS.find((r) => r === c.error_code) ?? "failed";

/** Why one waits before it goes on by itself, and until when; null when it does not wait. */
export function waitOf(
  c: DataCopy,
): { why: "rate_limited" | "unreachable" | "failed"; until: string } | null {
  if (c.status !== "running" || !c.resume_at) return null;
  const why = reasonOf(c);
  return { why: why === "rate_limited" || why === "unreachable" ? why : "failed", until: c.resume_at };
}

/** How the time it waits for is written: the day too, unless it is today. */
export const timeOf = (until: string, now = new Date()) => ({
  ...(new Date(until).toDateString() === now.toDateString() ? {} : { weekday: "long" as const }),
  hour: "2-digit" as const,
  minute: "2-digit" as const,
});

/** What only the person can repair, in the connection; the assistant can look at the rest. */
export const isOfTheKey = (c: DataCopy) => c.error_code === "key_refused" || c.error_code === "not_connected";
/** Nothing goes on with a table that is gone. */
export const canGoOn = (c: DataCopy) => (c.status === "stuck" || c.status === "stopped") && !!c.table_id;
/** The assistant can do something about it: not about a key, a full table or one that is gone. */
export const canBeLookedAt = (c: DataCopy) =>
  c.status === "stuck" && !!c.table_id && !isOfTheKey(c) && c.error_code !== "table_full";

/** How far it is, of a hundred; null when the service does not say how many there are. */
export function percentOf(c: DataCopy): number | null {
  if (c.status === "done") return 100;
  if (!c.total || c.total < 1) return null;
  // Some were added there meanwhile: it is not over before it is.
  return Math.min(99, Math.round(((c.copied + c.skipped) / c.total) * 100));
}

export type CopyStep = "key" | "table" | "rows" | "end";
export type StepState = "done" | "now" | "wrong" | "waits";

/** The steps of a copy, each with its state. */
export function stepsOf(c: DataCopy): { step: CopyStep; state: StepState }[] {
  const wrong = c.status === "stuck";
  const over = c.status === "done";
  const rows: StepState = over ? "done" : wrong ? "wrong" : c.status === "stopped" ? "waits" : "now";
  return [
    { step: "key", state: wrong && isOfTheKey(c) ? "wrong" : "done" },
    { step: "table", state: wrong && !c.table_id ? "wrong" : "done" },
    { step: "rows", state: wrong && (isOfTheKey(c) || !c.table_id) ? "waits" : rows },
    { step: "end", state: over ? "done" : "waits" },
  ];
}

/** The last copy into a table: the server gives the newest first. */
export const ofTable = (all: DataCopy[] | undefined, table: string) => all?.find((c) => c.table_id === table);
/** The copies a card of an import started, one for each table, the newest of each. */
export function ofCard(all: DataCopy[] | undefined, item: string, card: string): DataCopy[] {
  const mine = (all ?? []).filter((c) => c.import_id === item && c.card === card);
  return mine.filter((c, i) => mine.findIndex((x) => x.table_id === c.table_id) === i);
}

/** The card says it is done once its data is there too: until then, where its copies are. */
export function dataState(copies: DataCopy[]): "copying" | "held" | null {
  if (copies.some((c) => c.status === "stuck" || c.status === "stopped")) return "held";
  return copies.some((c) => c.status === "running") ? "copying" : null;
}
