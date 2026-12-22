import type { TableColumn, Training, TrainingReport } from "./api";

export const WORKING: readonly Training["status"][] = ["queued", "training"];
export const isWorking = (t: Pick<Training, "status">) => WORKING.includes(t.status);

/** Files that can be a table of text; the server reads one before anything else. */
export const isTable = (f: { name: string }) => /\.(csv|tsv|txt)$/i.test(f.name);

/** What is asked of a column by default: how much, or which one. */
export function goalOf(column: Pick<TableColumn, "number"> | undefined): "number" | "category" {
  return column?.number ? "number" : "category";
}

/** The measure to read first, and whether more of it is better. */
export function mainMeasure(goal: "number" | "category"): { name: string; more: boolean } {
  return goal === "category" ? { name: "balanced", more: true } : { name: "mean_error", more: false };
}

/** The measures in the order they are read, the ones this version does not know left out. */
export const MEASURES = {
  category: ["balanced", "accuracy", "f1"],
  number: ["mean_error", "large_errors", "explained"],
} as const;

/** A share is written as a percentage; an error is in the unit of the column. */
export const isShare = (measure: string) => !["mean_error", "large_errors"].includes(measure);

/** Where each pair (true value, what the model said) is drawn, from 0 to 1, on one scale for both. */
export function placed(pairs: NonNullable<TrainingReport["pairs"]>): {
  points: [number, number][];
  low: number;
  high: number;
} {
  const whole = pairs.filter(
    (p): p is [number, number] => typeof p[0] === "number" && typeof p[1] === "number",
  );
  const all = whole.flat();
  if (all.length === 0) return { points: [], low: 0, high: 0 };
  const low = Math.min(...all);
  const high = Math.max(...all);
  const at = (v: number) => (high > low ? (v - low) / (high - low) : 0.5);
  return { points: whole.map(([a, b]) => [at(a), at(b)]), low, high };
}
