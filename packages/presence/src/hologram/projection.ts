import { DRAW, STILL, type Seen } from "./draw";
import { HEIGHT, Pen, WIDTH, type Ink, type Inks } from "./pen";
import { tintedHex, tintedRgba, type Tint } from "../tint";
import type { Scene } from "./scenes";

/** What is asked of the projection: the scene in front first. */
export interface Shown {
  scenes: readonly Scene[];
  seen: Seen;
  /** It waits for an answer: paler, and still. */
  waits: boolean;
}

/** A place on the screen, in its own pixels. */
export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** Seconds for the light to gather into a scene, and to let it go. */
const GATHER = 0.75;
const SCATTER = 0.35;
const BEAM = 0.4;
/** Pictures per second of a scene, and on a computer that cannot follow. */
const RATE = 24;
const SLOW_RATE = 10;
/** Milliseconds a drawing may take before the rate goes down. */
const SLOW = 9;

const INKS: Record<"dark" | "light", Inks> = {
  dark: { ink: "#e6e9ff", accent: "#9d8cff", pane: "rgba(150,140,255,0.12)" },
  light: { ink: "#2f2a63", accent: "#6a4df0", pane: "rgba(106,77,240,0.12)" },
};

/** What a scene is drawn with, in the colour the person chose. */
export function inksOf(theme: "dark" | "light", tint: Tint | null = null): Inks {
  const { ink, accent, pane } = INKS[theme];
  return {
    ink: tintedHex(ink, tint),
    accent: tintedHex(accent, tint),
    pane: tintedRgba(pane, tint),
  };
}

/** Draws an instant of what is shown: the scene in front, the others smaller behind it. */
export function drawScenes(pen: Pen, shown: readonly Scene[], t: number, seen: Seen, still = false) {
  const { c } = pen;
  c.clearRect(0, 0, WIDTH, HEIGHT);
  const [front, ...behind] = shown;
  if (!front) return;
  const at = (scene: Scene) => (still ? STILL[scene] : t);
  if (behind.length === 0) {
    DRAW[front](pen, at(front), seen);
    return;
  }
  const nothing: Seen = { picture: null, ratio: 1.6 };
  // Above it, on both sides: they never cover one another.
  behind.forEach((scene, i) =>
    pen.with({ alpha: 0.5, at: [i === 0 ? WIDTH * 0.6 : 0, 0], scale: 0.4 }, () =>
      DRAW[scene](pen, at(scene), nothing),
    ),
  );
  pen.with({ at: [WIDTH * 0.14, HEIGHT * 0.28], scale: 0.72 }, () => DRAW[front](pen, at(front), seen));
}

/**
 * The light above the sphere (ADR-0126), shared by the page, which says what to show and where, and
 * the 3D scene, which draws it. Outside React: it changes at every frame.
 */
export class Projection {
  /** Its place on the screen: an element of the page, or what answers as one. */
  box: { getBoundingClientRect(): Box } | null = null;
  readonly place = (box: { getBoundingClientRect(): Box } | null) => {
    this.box = box;
  };
  /** From 0, scattered, to 1, gathered. */
  form = 0;
  /** From 0, off, to 1. */
  beam = 0;
  pale = 1;
  /** A new drawing is on the canvas. */
  fresh = false;
  private wanted: Shown | null = null;
  private drawn: Shown | null = null;
  private pen: Pen | null = null;
  private t = 0;
  private wait = 0;
  private rate = RATE;

  /** `paper`: what it draws on, WIDTH by HEIGHT; nothing is drawn without one. */
  constructor(readonly paper: Ink | null) {
    this.ink("dark");
  }

  /** `tint`: the colour the person chose, `null` for the violet. */
  ink(theme: "dark" | "light", tint: Tint | null = null) {
    if (this.paper) this.pen = new Pen(this.paper, inksOf(theme, tint));
  }

  show(what: Shown | null) {
    this.wanted = what && what.scenes.length > 0 ? what : null;
  }

  get on(): boolean {
    return this.beam > 0.002 || this.wanted !== null;
  }

  /** The light gathers or scatters: every frame counts. */
  get moving(): boolean {
    return this.on && (this.form < 1 || this.beam < 1 || !this.same());
  }

  private same(): boolean {
    return this.wanted?.scenes[0] === this.drawn?.scenes[0];
  }

  step(dt: number) {
    if (!this.on) return;
    if (this.drawn && !this.same()) {
      this.form = Math.max(0, this.form - dt / SCATTER);
      if (this.form === 0) this.drawn = null;
    } else if (this.wanted) {
      if (!this.drawn) {
        this.t = 0;
        this.wait = 0;
      }
      this.drawn = this.wanted;
      if (this.beam > 0.5) this.form = Math.min(1, this.form + dt / GATHER);
    }
    this.beam = this.wanted
      ? Math.min(1, this.beam + dt / BEAM)
      : this.drawn
        ? this.beam
        : Math.max(0, this.beam - dt / BEAM);
    const waits = this.drawn?.waits === true;
    this.pale += ((waits ? 0.45 : 1) - this.pale) * Math.min(1, dt * 5);
    if (!this.drawn || !this.pen) return;
    if (!waits) this.t += dt;
    this.wait -= dt;
    if (this.wait > 0) return;
    this.wait = 1 / this.rate;
    const began = performance.now();
    drawScenes(this.pen, this.drawn.scenes, this.t, this.drawn.seen);
    if (performance.now() - began > SLOW) this.rate = Math.max(SLOW_RATE, this.rate - 2);
    this.fresh = true;
  }
}
