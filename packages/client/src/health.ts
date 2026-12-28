/**
 * Health data (ADR-0217): the days that a phone sends, and the workouts Bragnan has a name for. Both phones know many more: those
 * are `other`.
 */
export const WORKOUTS = [
  "walking",
  "running",
  "cycling",
  "swimming",
  "hiking",
  "strength",
  "yoga",
  "pilates",
  "dancing",
  "rowing",
  "stairs",
  "interval",
  "football",
  "basketball",
  "tennis",
  "golf",
  "climbing",
  "skiing",
  "martial_arts",
  "other",
] as const;
export type Workout = (typeof WORKOUTS)[number];

export const workoutOf = (kind: string): Workout => WORKOUTS.find((w) => w === kind) ?? "other";

/** What is drawn day after day. */
export const MEASURES = ["steps", "sleep", "heart", "weight"] as const;
export type Measure = (typeof MEASURES)[number];

interface Known {
  day: string;
  steps?: number | null;
  sleep_minutes?: number | null;
  heart_resting?: number | null;
  heart_average?: number | null;
  weight?: number | null;
}

/** The figure of a day: steps, minutes of sleep, beats a minute (at rest when the phone knows it), kilograms. */
export function figure(day: Known, measure: Measure): number | null {
  if (measure === "steps") return day.steps ?? null;
  if (measure === "sleep") return day.sleep_minutes ?? null;
  if (measure === "heart") return day.heart_resting ?? day.heart_average ?? null;
  return day.weight ?? null;
}

/** The last `count` days until `today` (YYYY-MM-DD), the oldest first, with `null` where nothing is known. */
export function timeline(days: Known[], measure: Measure, count: number, today: string) {
  const known = new Map(days.map((d) => [d.day, figure(d, measure)]));
  const end = Date.parse(`${today}T12:00:00Z`);
  return Array.from({ length: count }, (_, i) => {
    const day = new Date(end - (count - 1 - i) * 86_400_000).toISOString().slice(0, 10);
    return { day, value: known.get(day) ?? null };
  });
}

/** The average of what is known, or null. */
export function average(line: { value: number | null }[]): number | null {
  const known = line.flatMap((d) => (d.value === null ? [] : [d.value]));
  return known.length > 0 ? known.reduce((a, b) => a + b, 0) / known.length : null;
}

/** The hours beside the nights drawn, in minutes: every three of them, up to the longest night. */
export function nightHours(line: { value: number | null }[]): number[] {
  const longest = Math.max(...line.map((d) => d.value ?? 0), 1);
  return Array.from({ length: Math.ceil(longest / 180) + 1 }, (_, i) => i * 180);
}

/** Today where the person is, as YYYY-MM-DD. */
export function localDay(at: Date): string {
  const two = (n: number) => String(n).padStart(2, "0");
  return `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())}`;
}

/** What a phone sends of a day. What it does not know is left out. */
export interface PhoneDay {
  day: string;
  steps?: number;
  sleep_minutes?: number;
  heart_low?: number;
  heart_high?: number;
  heart_average?: number;
  heart_resting?: number;
  weight?: number;
  workouts: { kind: Workout; minutes: number }[];
}

/** From one moment to another, in milliseconds. */
export interface Span {
  from: number;
  to: number;
}

const MINUTE = 60_000;
/** Sleep that ends after this hour belongs to the night that comes. */
const EVENING = 18;

/** The minutes asleep of each night, by the day it ends. A watch and an app often tell the same night twice: it counts once. */
export function nights(spans: Span[]): Map<string, number> {
  const minutes = new Map<string, number>();
  let end = -Infinity;
  for (const s of spans.filter((s) => s.to > s.from).sort((a, b) => a.from - b.from)) {
    const from = Math.max(s.from, end);
    if (s.to <= from) continue;
    end = s.to;
    const day = localDay(new Date(s.to + (24 - EVENING) * 60 * MINUTE));
    minutes.set(day, (minutes.get(day) ?? 0) + (s.to - from) / MINUTE);
  }
  return minutes;
}

/** A night less the moments awake in it. */
export function without(night: Span, awake: Span[]): Span[] {
  let from = night.from;
  const asleep: Span[] = [];
  for (const a of [...awake].sort((x, y) => x.from - y.from)) {
    if (a.from > from) asleep.push({ from, to: Math.min(a.from, night.to) });
    from = Math.max(from, a.to);
  }
  if (from < night.to) asleep.push({ from, to: night.to });
  return asleep;
}

/** The numbers Health (HKWorkoutActivityType) and Health Connect (EXERCISE_TYPE) give to a workout. */
const APPLE: Partial<Record<Workout, number[]>> = {
  walking: [52, 70],
  running: [37, 71],
  cycling: [13, 74],
  swimming: [46],
  hiking: [24],
  strength: [20, 50, 59],
  yoga: [57],
  pilates: [66],
  dancing: [14, 15, 77, 78],
  rowing: [35],
  stairs: [44, 68, 69],
  interval: [63],
  football: [41],
  basketball: [6],
  tennis: [48],
  golf: [21],
  climbing: [9],
  skiing: [40, 60, 61, 67],
  martial_arts: [8, 28, 56, 65, 72],
};
const ANDROID: Partial<Record<Workout, number[]>> = {
  walking: [79],
  running: [56, 57],
  cycling: [8, 9],
  swimming: [73, 74],
  hiking: [37],
  strength: [70, 81],
  yoga: [83],
  pilates: [48],
  dancing: [16],
  rowing: [53, 54],
  stairs: [68, 69],
  interval: [36],
  football: [64],
  basketball: [5],
  tennis: [76],
  golf: [32],
  climbing: [51],
  skiing: [61, 62],
  martial_arts: [11, 44],
};

export function workoutNumbered(phone: "apple" | "android", number: number): Workout {
  const names = phone === "apple" ? APPLE : ANDROID;
  return WORKOUTS.find((w) => names[w]?.includes(number)) ?? "other";
}

/** What the server takes (`crates/agent/src/health_data.rs`): a figure outside of it is a mistake of a device, and is left out. */
const TAKEN = {
  steps: [0, 200_000],
  sleep_minutes: [0, 1440],
  heart_low: [20, 300],
  heart_high: [20, 300],
  heart_average: [20, 300],
  heart_resting: [20, 300],
  weight: [1, 700],
} as const;
const WORKOUTS_A_DAY = 50;

/** Puts together what a phone says of each day. */
export class Days {
  private days = new Map<string, PhoneDay>();

  private of(day: string): PhoneDay {
    const known = this.days.get(day) ?? { day, workouts: [] };
    this.days.set(day, known);
    return known;
  }

  set(day: string, what: keyof typeof TAKEN, value: number | null | undefined) {
    if (value === null || value === undefined || !Number.isFinite(value)) return;
    const rounded = what === "weight" ? Math.round(value * 10) / 10 : Math.round(value);
    const [low, high] = TAKEN[what];
    if (rounded >= low && rounded <= high) this.of(day)[what] = rounded;
  }

  workout(at: Date, kind: Workout, minutes: number) {
    const { workouts } = this.of(localDay(at));
    const whole = Math.round(minutes);
    if (whole >= 1 && whole <= 1440 && workouts.length < WORKOUTS_A_DAY)
      workouts.push({ kind, minutes: whole });
  }

  sleep(spans: Span[]) {
    for (const [day, minutes] of nights(spans)) this.set(day, "sleep_minutes", minutes);
  }

  /** The days something is known of, between two days, the oldest first. */
  between(from: string, to: string): PhoneDay[] {
    return [...this.days.values()]
      .filter((d) => d.day >= from && d.day <= to)
      .filter((d) => d.workouts.length > 0 || Object.keys(d).length > 2)
      .sort((a, b) => a.day.localeCompare(b.day));
  }
}
