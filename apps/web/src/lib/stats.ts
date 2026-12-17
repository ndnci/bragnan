/**
 * Detailed calls are kept for a while, then summed up per day (BRAGNAN_USAGE_DETAIL_DAYS). That day
 * moves with the calendar, whatever period is shown, so it only concerns a period that starts before
 * it. Both are ISO days, which compare as text.
 */
export function rolledUpSince(from: string, detailFrom: string | null | undefined): detailFrom is string {
  return Boolean(detailFrom && from.slice(0, 10) < detailFrom.slice(0, 10));
}
