// The recording keeps its dates; the demo moves them by the whole days since it was recorded, so a
// task due "in two days" still is, whenever the demo is opened. Times of day stay as they were.

const DAY = 86_400_000;
const INSTANT = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:?\d{2})$/;
const DATE = /^\d{4}-\d{2}-\d{2}$/;

/** Whole days between the recording and now (never negative). */
export function daysSince(recordedAt: string, now: number): number {
  const at = Date.parse(recordedAt);
  if (Number.isNaN(at)) return 0;
  return Math.max(0, Math.round((now - at) / DAY));
}

function shiftString(s: string, days: number): string {
  if (DATE.test(s)) {
    const t = Date.parse(`${s}T00:00:00Z`);
    return Number.isNaN(t) ? s : new Date(t + days * DAY).toISOString().slice(0, 10);
  }
  if (INSTANT.test(s)) {
    const t = Date.parse(s);
    return Number.isNaN(t) ? s : new Date(t + days * DAY).toISOString();
  }
  return s;
}

/** A copy of `value` with every date and instant moved by `days`. */
export function shiftDates(value: unknown, days: number): unknown {
  if (days === 0) return value;
  if (typeof value === "string") return shiftString(value, days);
  if (Array.isArray(value)) return value.map((v) => shiftDates(v, days));
  if (value && typeof value === "object") {
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, shiftDates(v, days)]));
  }
  return value;
}
