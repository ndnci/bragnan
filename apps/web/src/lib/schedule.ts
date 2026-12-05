/**
 * The simple schedule builder of the Automations panel (T-002). It writes RRULEs the server
 * understands and reads back the ones it wrote; anything else is edited as text ("advanced").
 */

export const WEEKDAYS = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"] as const;
export type Weekday = (typeof WEEKDAYS)[number];

export type Simple =
  | { freq: "hourly"; interval: number; minute: number }
  | { freq: "daily"; interval: number; time: string }
  | { freq: "weekly"; interval: number; time: string; days: Weekday[] }
  | { freq: "monthly"; interval: number; time: string; day: number };

export const DEFAULT_SIMPLE: Simple = { freq: "daily", interval: 1, time: "09:00" };

const hm = (time: string): [number, number] => {
  const m = /^(\d{1,2}):(\d{2})$/.exec(time);
  if (!m) return [9, 0];
  return [Math.min(23, Number(m[1])), Math.min(59, Number(m[2]))];
};

/** The RRULE for a simple schedule. */
export function toRrule(s: Simple): string {
  const parts = [`FREQ=${s.freq.toUpperCase()}`];
  if (s.interval > 1) parts.push(`INTERVAL=${Math.floor(s.interval)}`);
  if (s.freq === "hourly") {
    parts.push(`BYMINUTE=${s.minute}`);
    return parts.join(";");
  }
  if (s.freq === "weekly") {
    const days = WEEKDAYS.filter((d) => s.days.includes(d));
    parts.push(`BYDAY=${(days.length ? days : ["MO"]).join(",")}`);
  }
  if (s.freq === "monthly") parts.push(`BYMONTHDAY=${s.day}`);
  const [h, m] = hm(s.time);
  parts.push(`BYHOUR=${h}`, `BYMINUTE=${m}`);
  return parts.join(";");
}

const pad = (n: number) => String(n).padStart(2, "0");

/** Reads back an RRULE written by {@link toRrule}; `null` for anything else. */
export function fromRrule(rule: string): Simple | null {
  const map = new Map<string, string>();
  for (const part of rule.trim().toUpperCase().split(";")) {
    const [k, v] = part.split("=");
    if (!k || v === undefined || map.has(k)) return null;
    map.set(k, v);
  }
  const allowed = new Set(["FREQ", "INTERVAL", "BYDAY", "BYMONTHDAY", "BYHOUR", "BYMINUTE"]);
  if ([...map.keys()].some((k) => !allowed.has(k))) return null;
  const int = (key: string, min: number, max: number): number | null => {
    const v = map.get(key);
    if (v === undefined || !/^\d+$/.test(v)) return null;
    const n = Number(v);
    return n >= min && n <= max ? n : null;
  };
  const interval = map.has("INTERVAL") ? int("INTERVAL", 1, 1000) : 1;
  const minute = int("BYMINUTE", 0, 59);
  if (interval === null || minute === null) return null;
  const freq = map.get("FREQ");
  if (freq === "HOURLY") {
    if (map.has("BYHOUR") || map.has("BYDAY") || map.has("BYMONTHDAY")) return null;
    return { freq: "hourly", interval, minute };
  }
  const hour = int("BYHOUR", 0, 23);
  if (hour === null) return null;
  const time = `${pad(hour)}:${pad(minute)}`;
  if (freq === "DAILY" && !map.has("BYDAY") && !map.has("BYMONTHDAY"))
    return { freq: "daily", interval, time };
  if (freq === "WEEKLY" && map.has("BYDAY") && !map.has("BYMONTHDAY")) {
    const days = (map.get("BYDAY") ?? "").split(",");
    if (!days.every((d): d is Weekday => (WEEKDAYS as readonly string[]).includes(d))) return null;
    return { freq: "weekly", interval, time, days };
  }
  if (freq === "MONTHLY" && !map.has("BYDAY")) {
    const day = int("BYMONTHDAY", 1, 31);
    if (day === null) return null;
    return { freq: "monthly", interval, time, day };
  }
  return null;
}
