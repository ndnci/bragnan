import type { PresenceState } from "@/lib/store";

/** Visual targets per presence state; the renderer eases uniforms toward them. */
export interface SphereTarget {
  energy: number;
  pulse: number;
  dim: number;
  stateMix: number;
  state: "accent" | "teal" | "amber" | "red" | "green";
  spin: number;
}

export const sphereTargets: Record<PresenceState, SphereTarget> = {
  idle: { energy: 0.15, pulse: 0, dim: 0, stateMix: 0, state: "accent", spin: 0.12 },
  listening: { energy: 0.5, pulse: 1, dim: 0, stateMix: 0.5, state: "teal", spin: 0.18 },
  transcribing: { energy: 0.45, pulse: 0.5, dim: 0, stateMix: 0.4, state: "teal", spin: 0.2 },
  thinking: { energy: 0.8, pulse: 0, dim: 0, stateMix: 0.15, state: "accent", spin: 0.45 },
  working: { energy: 0.65, pulse: 0.2, dim: 0, stateMix: 0.25, state: "teal", spin: 0.32 },
  speaking: { energy: 0.55, pulse: 0.8, dim: 0, stateMix: 0.2, state: "accent", spin: 0.2 },
  waitingConfirmation: { energy: 0.35, pulse: 0.3, dim: 0, stateMix: 0.8, state: "amber", spin: 0.1 },
  humanControl: { energy: 0.2, pulse: 0, dim: 0, stateMix: 0.6, state: "amber", spin: 0.05 },
  offline: { energy: 0.05, pulse: 0, dim: 0.85, stateMix: 0, state: "accent", spin: 0.03 },
  error: { energy: 0.3, pulse: 0.2, dim: 0, stateMix: 0.8, state: "red", spin: 0.08 },
  success: { energy: 0.4, pulse: 0, dim: 0, stateMix: 0.7, state: "green", spin: 0.15 },
};

/** Colors follow the design reference; rgb in 0..1, `*A` are alphas. */
const hex = (h: string): [number, number, number] => [
  parseInt(h.slice(1, 3), 16) / 255,
  parseInt(h.slice(3, 5), 16) / 255,
  parseInt(h.slice(5, 7), 16) / 255,
];

export const palettes = {
  dark: {
    base: [hex("#615a9b"), hex("#36315b"), hex("#17172b"), hex("#22213c")],
    line: [...hex("#b8acf5"), 0.19],
    major: [...hex("#a6eef2"), 0.34],
    high: [...hex("#e0dbff"), 0.2],
    rim: [...hex("#a9a0ff"), 0.33],
    dotHsl: [0.78, 0.6, 0.29],
    accentState: hex("#b9b1ff"),
    teal: [0.45, 0.9, 0.85],
    amber: [0.95, 0.72, 0.42],
    red: [0.98, 0.45, 0.5],
    green: [0.53, 0.84, 0.66],
  },
  light: {
    base: [hex("#c5c1f3"), hex("#a7a0e3"), hex("#7b70bd"), hex("#8f82c8")],
    line: [...hex("#4b23c4"), 0.19],
    major: [...hex("#1cb6be"), 0.34],
    high: [...hex("#ffffff"), 0.4],
    rim: [...hex("#8174c9"), 0.33],
    dotHsl: [0.48, 0.36, 0.26],
    accentState: hex("#6655c5"),
    teal: [0.16, 0.6, 0.6],
    amber: [0.78, 0.48, 0.16],
    red: [0.78, 0.2, 0.26],
    green: [0.14, 0.52, 0.38],
  },
} as const;

export type SphereTheme = keyof typeof palettes;
