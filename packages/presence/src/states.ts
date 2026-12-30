import { tinted, tintedHex, turnOf, type Tint } from "./tint";

/** What Bragnan is doing, as the sphere shows it. */
export type PresenceState =
  | "idle"
  /** At rest, and this device listens for the phrase that wakes it (ADR-0146). */
  | "watching"
  | "listening"
  | "transcribing"
  | "thinking"
  | "working"
  | "speaking"
  | "waitingConfirmation"
  | "humanControl"
  | "offline"
  | "error"
  | "success"
  /** No model is connected: it cannot answer yet (shown at rest, never in the demo). */
  | "unconfigured";

/** A private request: it reads what is known, or starts from nothing (ADR-0118). */
export type Private = "with_memory" | "blank";

/** Visual targets per presence state; the renderer eases uniforms toward them. */
export interface SphereTarget {
  energy: number;
  pulse: number;
  dim: number;
  /** How much of the state's colour the sphere takes (0: its own, violet until the person chooses another). */
  stateMix: number;
  state: StateColor;
  spin: number;
  /** A slow swell of the state's colour (0: steady), for a state that waits on you without hurry. */
  breathe?: number;
  /** Its colour and the light around it beat, the sphere itself does not move: it waits for you now. */
  beats?: boolean;
}

export type StateColor = "violet" | "cyan" | "blue" | "green" | "pink" | "amber" | "orange" | "red" | "grey";

/**
 * One colour per kind of moment, so a glance is enough: violet at rest, cyan while it listens,
 * blue while it thinks, green while it acts (and when it is done), pink while it speaks, amber
 * when it waits for you, orange when you hold the browser, red when something failed, and a soft
 * red breath while no model is connected (it cannot answer yet).
 */
export const sphereTargets: Record<PresenceState, SphereTarget> = {
  idle: { energy: 0.15, pulse: 0, dim: 0, stateMix: 0, state: "violet", spin: 0.12 },
  watching: { energy: 0.18, pulse: 0, dim: 0, stateMix: 0.4, state: "cyan", spin: 0.12, breathe: 0.3 },
  listening: { energy: 0.5, pulse: 1, dim: 0, stateMix: 0.75, state: "cyan", spin: 0.18 },
  transcribing: { energy: 0.45, pulse: 0.5, dim: 0, stateMix: 0.6, state: "cyan", spin: 0.2 },
  thinking: { energy: 0.8, pulse: 0, dim: 0, stateMix: 0.75, state: "blue", spin: 0.45 },
  working: { energy: 0.65, pulse: 0.2, dim: 0, stateMix: 0.75, state: "green", spin: 0.32 },
  speaking: { energy: 0.55, pulse: 0.8, dim: 0, stateMix: 0.65, state: "pink", spin: 0.2 },
  waitingConfirmation: {
    energy: 0.35,
    pulse: 0,
    dim: 0,
    stateMix: 0.85,
    state: "amber",
    spin: 0.1,
    beats: true,
  },
  humanControl: { energy: 0.2, pulse: 0, dim: 0, stateMix: 0.8, state: "orange", spin: 0.05 },
  offline: { energy: 0.05, pulse: 0, dim: 0.85, stateMix: 0, state: "grey", spin: 0.03 },
  error: { energy: 0.3, pulse: 0.2, dim: 0, stateMix: 0.85, state: "red", spin: 0.08 },
  success: { energy: 0.4, pulse: 0, dim: 0, stateMix: 0.8, state: "green", spin: 0.15 },
  unconfigured: { energy: 0.12, pulse: 0, dim: 0, stateMix: 0.8, state: "red", spin: 0.08, breathe: 0.6 },
};

type Rgb = [number, number, number];

/** Colors follow the design reference; rgb in 0..1, `*A` are alphas. */
export const hex = (h: string): Rgb => [
  parseInt(h.slice(1, 3), 16) / 255,
  parseInt(h.slice(3, 5), 16) / 255,
  parseInt(h.slice(5, 7), 16) / 255,
];

/** The colour of each state, with the violet of a sphere that nobody gave a colour. */
const stateColors: Record<"dark" | "light", Record<StateColor, string>> = {
  dark: {
    violet: "#9d8cff",
    cyan: "#5fd9ec",
    blue: "#6ea3ff",
    green: "#66d9a6",
    pink: "#ee8fd6",
    amber: "#f0b95e",
    orange: "#f58f5b",
    red: "#f7707d",
    grey: "#9194a7",
  },
  light: {
    violet: "#7a66e8",
    cyan: "#1aa5bd",
    blue: "#3b74e6",
    green: "#1f9a70",
    pink: "#c94fac",
    amber: "#cf8a1c",
    orange: "#d9652b",
    red: "#d23b4a",
    grey: "#8a879b",
  },
};

/**
 * `planet`: the light everywhere, that of the sphere, and the air in front of near and of far ones;
 * `vivid`: how plain their colours are; `gloss` and `glass`: the reflections on the planets and on the
 * sphere; `shadow`: its colour and strength; `halo`: the strength of the light around the sphere.
 */
const palettes = {
  dark: {
    base: [hex("#615a9b"), hex("#36315b"), hex("#17172b"), hex("#22213c")],
    line: [...hex("#b8acf5"), 0.19],
    major: [...hex("#a6eef2"), 0.34],
    high: [...hex("#e0dbff"), 0.2],
    rim: [...hex("#a9a0ff"), 0.33],
    dotHsl: [0.78, 0.6, 0.29],
    background: hex("#0b0d13"),
    thread: hex("#a99cf4"),
    threadAlpha: 0.2,
    dust: [...hex("#a99cf4"), 1],
    planet: [0.34, 0.95, 0.2, 0.55],
    vivid: 1,
    gloss: 0,
    glass: 0,
    shadow: [...hex("#000000"), 0],
    halo: 1,
  },
  // By day nothing glows: the sphere keeps its night, on a morning sky, and what is around it is matter,
  // with a reflection and a shadow.
  light: {
    base: [hex("#6f63c4"), hex("#3d3382"), hex("#1a1638"), hex("#2a2358")],
    line: [...hex("#c3b8ff"), 0.26],
    major: [...hex("#8ff0ee"), 0.55],
    high: [...hex("#e0dbff"), 0.18],
    rim: [...hex("#7d6cf0"), 0.6],
    dotHsl: [0.8, 0.62, 0.3],
    background: hex("#eae4fa"),
    thread: hex("#4a3da8"),
    threadAlpha: 0.26,
    dust: [...hex("#3b2f96"), 1.3],
    planet: [0.36, 0.72, 0.04, 0.42],
    vivid: 1.35,
    gloss: 0.6,
    glass: 0.75,
    shadow: [...hex("#2c2160"), 0.4],
    halo: 0.6,
  },
} as const;

export type SphereTheme = keyof typeof palettes;

export interface Palette {
  base: Rgb[];
  line: number[];
  major: number[];
  high: number[];
  rim: number[];
  dotHsl: number[];
  /** The hue of the points of the sphere, in degrees. */
  dotHue: number;
  background: Rgb;
  thread: Rgb;
  threadAlpha: number;
  dust: number[];
  planet: readonly number[];
  vivid: number;
  gloss: number;
  glass: number;
  shadow: readonly number[];
  halo: number;
}

const POINTS = 250;

/** The colours of the sphere and of what is around it, in the colour the person chose (`null`: the violet). */
export function paletteOf(theme: SphereTheme, tint: Tint | null = null): Palette {
  const own = palettes[theme];
  const pale = tint ? Math.min(1, tint.chroma) : 1;
  /** A colour and its strength. */
  const turned = ([r, g, b, ...rest]: readonly number[]) => [...tinted([r!, g!, b!], tint), ...rest];
  return {
    ...own,
    base: own.base.map((c) => tinted(c, tint)),
    line: turned(own.line),
    // The brightest lines of the violet sphere are of another colour, which would not go with the others.
    major: tint ? turned([...tintedMajor[theme], own.major[3]!]) : [...own.major],
    high: turned(own.high),
    rim: turned(own.rim),
    dotHsl: [own.dotHsl[0] * pale, own.dotHsl[1], own.dotHsl[2]],
    dotHue: (POINTS + turnOf(tint)) % 360,
    thread: tinted(own.thread, tint),
    dust: turned(own.dust),
    // Without a colour, the planets have little of theirs.
    vivid: own.vivid * (0.3 + 0.7 * pale),
  };
}
/** As bright as the cyan of the violet sphere, and of its own colour. */
const tintedMajor = { dark: hex("#d9d3ff"), light: hex("#cfc6ff") } as const;

/** The colour of a state, also used without WebGL and by the status dot: at rest, the one the person chose. */
export const stateColor = (theme: SphereTheme, state: StateColor, tint: Tint | null = null) =>
  state === "violet" ? tintedHex(stateColors[theme].violet, tint) : stateColors[theme][state];
