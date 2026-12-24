"use client";

import { useFormatter, useNow } from "next-intl";
import { useCallback } from "react";

/**
 * The moment a relative time is measured from: `useNow` only moves once a minute, so something
 * created since its last tick would read "in 30 seconds"; the clock at render time wins then.
 */
export function referenceTime(tick: Date, clock: number = Date.now()): Date {
  return clock > tick.getTime() ? new Date(clock) : tick;
}

/**
 * "5 minutes ago", kept up to date while it is on screen. The only place that calls
 * `format.relativeTime`: without a `now`, next-intl reports an error and the text never moves.
 */
export function useRelativeTime() {
  const format = useFormatter();
  const now = useNow({ updateInterval: 60_000 });
  return useCallback(
    (date: Date | string) => format.relativeTime(new Date(date), referenceTime(now)),
    [format, now],
  );
}

/** 23 December 2026, 21:40. */
export function useMoment() {
  const format = useFormatter();
  return (at: string) => format.dateTime(new Date(at), { dateStyle: "long", timeStyle: "short" });
}
