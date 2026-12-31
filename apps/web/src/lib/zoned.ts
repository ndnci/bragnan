"use client";

import { useQuery } from "@tanstack/react-query";
import { useContext } from "react";
import { Outside } from "@/components/answer/outside";
import { meQuery } from "./api";

/** The user's time zone from their profile (falls back to the browser's). */
export function useTimeZone(): string {
  // A visitor without an account has the zone of their device.
  const me = useQuery({ ...meQuery, enabled: !useContext(Outside) });
  return me.data?.user.timezone || Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
}

/** Calendar date (`YYYY-MM-DD`) and time (`HH:MM`) of an instant in `tz`. */
export function zonedParts(at: Date | string, tz: string): { date: string; time: string } {
  const d = typeof at === "string" ? new Date(at) : at;
  const parts = Object.fromEntries(
    new Intl.DateTimeFormat("en-CA", {
      timeZone: tz,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      hourCycle: "h23",
    })
      .formatToParts(d)
      .map((p) => [p.type, p.value]),
  );
  return { date: `${parts.year}-${parts.month}-${parts.day}`, time: `${parts.hour}:${parts.minute}` };
}

/** Offset of `tz` from UTC at instant `ms`, in milliseconds. */
function offsetAt(ms: number, tz: string): number {
  const { date, time } = zonedParts(new Date(ms), tz);
  const asUtc = Date.parse(`${date}T${time}:00Z`);
  return asUtc - Math.floor(ms / 60_000) * 60_000;
}

/**
 * The instant (ISO, UTC) of wall-clock `date` + `time` in `tz`. A time skipped by a DST change
 * resolves to the instant after the gap.
 */
export function zonedToIso(date: string, time: string, tz: string): string {
  const wall = Date.parse(`${date}T${time}:00Z`);
  let ms = wall - offsetAt(wall, tz);
  // Second pass: the offset may differ on the other side of a DST change.
  ms = wall - offsetAt(ms, tz);
  return new Date(ms).toISOString();
}
