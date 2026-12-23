"use client";

import { useFormatter } from "next-intl";
import { useCallback } from "react";
import { formatMinutes } from "@bragnan/client/requestLimits";

/** The time private conversations stay, in the person's language: "24 hours", "7 days". */
export function useFormatHours(): (hours: number) => string {
  const format = useFormatter();
  // A day is said in hours: "1 day after" reads as the day after.
  return useCallback(
    (hours) =>
      hours === 24
        ? format.number(24, { style: "unit", unit: "hour", unitDisplay: "long" })
        : formatMinutes(format, hours * 60),
    [format],
  );
}
