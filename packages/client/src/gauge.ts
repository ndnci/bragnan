// A number drawn against what it should reach, for the web and the phone: half a ring that fills up.

import type { Worth } from "./values";

export interface Gauge {
  /** The name of the data, a number. */
  value: string;
  /** Where it begins: 0 when nothing is said. */
  least?: number;
  /** What it should reach, or the name of the data that says it. */
  most?: number;
  most_value?: string;
}

export interface GaugeLook {
  least: number;
  most: number;
  /** How much of the ring is full, from 0 to 1. */
  full: number;
  /** How far it is, in parts of what it should reach: 1.2 when it is a fifth beyond. */
  reached: number;
}

const numberOf = (v: unknown): number | null => (typeof v === "number" && Number.isFinite(v) ? v : null);

/** How a gauge is drawn now; `null` when its number, or what it should reach, is worth nothing. */
export function gaugeLook(gauge: Gauge, values: readonly Worth[]): GaugeLook | null {
  const worth = (name: string) => numberOf(values.find((v) => v.name === name)?.value);
  const now = worth(gauge.value);
  const least = gauge.least ?? 0;
  const most = gauge.most_value ? worth(gauge.most_value) : numberOf(gauge.most);
  if (now === null || most === null || most <= least) return null;
  const reached = (now - least) / (most - least);
  return { least, most, reached, full: Math.min(1, Math.max(0, reached)) };
}

/** Each of them knows what it should reach. */
export const gaugesReady = (gauges: readonly Gauge[] | undefined): boolean =>
  (gauges ?? []).every(({ least = 0, most, most_value }) =>
    most_value === undefined ? most !== undefined && most > least : most_value !== "",
  );

/** The half ring, in a drawing of `width` by `height`, and its length: a dash of `full` times this length fills it. */
export const GAUGE = { width: 120, height: 66, stroke: 10 } as const;
const RADIUS = (GAUGE.width - GAUGE.stroke) / 2;
const BASE = GAUGE.height - GAUGE.stroke / 2;
export const GAUGE_PATH = `M ${GAUGE.stroke / 2} ${BASE} A ${RADIUS} ${RADIUS} 0 0 1 ${GAUGE.width - GAUGE.stroke / 2} ${BASE}`;
export const GAUGE_LENGTH = Math.PI * RADIUS;
