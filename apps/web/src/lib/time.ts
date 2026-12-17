"use client";

import { useFormatter, useNow } from "next-intl";
import { useCallback } from "react";

/**
 * "5 minutes ago", kept up to date while it is on screen. The only place that calls
 * `format.relativeTime`: without a `now`, next-intl reports an error and the text never moves.
 */
export function useRelativeTime() {
  const format = useFormatter();
  const now = useNow({ updateInterval: 60_000 });
  return useCallback((date: Date | string) => format.relativeTime(new Date(date), now), [format, now]);
}
