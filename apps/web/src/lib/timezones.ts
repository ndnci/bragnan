import type { Option } from "./options";

/** Every zone the browser knows, with `current` even when the browser names it otherwise. */
export function timeZones(current: string): string[] {
  const known = typeof Intl.supportedValuesOf === "function" ? Intl.supportedValuesOf("timeZone") : [];
  return [...new Set([...known, "UTC", current])].filter(Boolean);
}

/** The zone's name in one of the forms of `Intl`, or nothing for a zone the browser does not know. */
function named(tz: string, locale: string, timeZoneName: "longOffset" | "longGeneric", at: Date): string {
  try {
    const parts = new Intl.DateTimeFormat(locale, { timeZone: tz, timeZoneName }).formatToParts(at);
    return parts.find((p) => p.type === "timeZoneName")?.value ?? "";
  } catch {
    return "";
  }
}

/** `UTC+05:30`: what the clocks of the zone show at `at`, daylight saving time included. */
export function offsetOf(tz: string, at = new Date()): string {
  const gmt = named(tz, "en-US", "longOffset", at);
  return gmt === "GMT" ? "UTC+00:00" : gmt.replace("GMT", "UTC");
}

/** `America/Indiana/Knox` reads "Knox, Indiana": the city first, then what tells two of them apart. */
export function cityOf(tz: string): string {
  const [, ...places] = tz.split("/");
  return (places.length ? places.reverse().join(", ") : tz).replaceAll("_", " ");
}

/**
 * The zones as the options of a list, by name: "Paris (UTC+01:00)", with what the zone is called in
 * the language being read. Found by city, region, name or offset.
 */
export function timeZoneOptions(current: string, locale: string, at = new Date()): Option[] {
  return timeZones(current)
    .map((tz) => {
      const offset = offsetOf(tz, at);
      return {
        value: tz,
        label: offset && tz !== "UTC" ? `${cityOf(tz)} (${offset})` : cityOf(tz),
        hint: named(tz, locale, "longGeneric", at) || tz,
        keywords: tz.replaceAll(/[/_]/g, " "),
      };
    })
    .sort((a, b) => a.label.localeCompare(b.label, locale));
}
