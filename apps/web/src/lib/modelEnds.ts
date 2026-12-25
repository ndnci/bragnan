"use client";

import { useFormatter, useTranslations } from "next-intl";
import { useCallback } from "react";

/** The day a model ends, in words, and whether it is over; nothing for a model that goes on. */
export function useModelEnds() {
  const t = useTranslations("modelChoice");
  const format = useFormatter();
  return useCallback(
    (ends: string | null | undefined): { date: string; text: string } | undefined => {
      if (!ends) return undefined;
      const day = new Date(`${ends}T00:00:00Z`);
      const date = format.dateTime(day, { dateStyle: "long", timeZone: "UTC" });
      return { date, text: t(day.getTime() > Date.now() ? "ends" : "ended", { date }) };
    },
    [t, format],
  );
}
