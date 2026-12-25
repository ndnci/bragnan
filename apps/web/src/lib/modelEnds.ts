"use client";

import { useFormatter, useTranslations } from "next-intl";
import { useCallback } from "react";

/** From this many days before its end, a model is not picked by itself (`model_ends.rs`), and its card warns. */
const SOON_DAYS = 60;

/** The day a model ends, in words, and how near it is; nothing for a model that goes on. */
export function useModelEnds() {
  const t = useTranslations("modelChoice");
  const format = useFormatter();
  return useCallback(
    (
      ends: string | null | undefined,
    ): { date: string; text: string; when: "later" | "soon" | "over" } | undefined => {
      if (!ends) return undefined;
      const day = new Date(`${ends}T00:00:00Z`);
      const date = format.dateTime(day, { dateStyle: "long", timeZone: "UTC" });
      const days = (day.getTime() - Date.now()) / 86_400_000;
      const when = days <= 0 ? "over" : days <= SOON_DAYS ? "soon" : "later";
      return { date, text: t(when === "over" ? "ended" : "ends", { date }), when };
    },
    [t, format],
  );
}
