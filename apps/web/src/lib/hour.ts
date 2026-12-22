"use client";

import { useFormatter } from "next-intl";

/** An hour of the day as the language writes it: 03:00, 3:00 AM. */
export function useHour() {
  const format = useFormatter();
  return (hour: number) =>
    format.dateTime(new Date(Date.UTC(2000, 0, 1, hour)), { timeStyle: "short", timeZone: "UTC" });
}
