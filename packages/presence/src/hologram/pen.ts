/** What the scenes are drawn with: a few shapes of light on a canvas of 640 by 400. */

export const WIDTH = 640;
export const HEIGHT = 400;

export interface Inks {
  /** Lines and words. */
  ink: string;
  /** What matters in the scene. */
  accent: string;
  /** The body of a window: what is behind shows through a little. */
  pane: string;
}

type XY = readonly [number, number];

export const clamp = (x: number, from = 0, to = 1) => Math.min(to, Math.max(from, x));
const smooth = (x: number) => x * x * (3 - 2 * x);
/** From 0 to 1 while `t` goes from `from` to `to`, gently. */
export const during = (t: number, from: number, to: number) => smooth(clamp((t - from) / (to - from)));
export const mix = (a: number, b: number, k: number) => a + (b - a) * k;
/** Always the same number for the same place. */
export const chance = (n: number) => {
  const x = Math.sin(n * 127.1 + 311.7) * 43758.5453;
  return x - Math.floor(x);
};

/** A picture each app knows how to put on its own canvas. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Picture = any;

/**
 * What the drawings ask of a canvas: that of a browser as it is, and that of the phone
 * (apps/mobile/src/presence/ink.ts), which has only this.
 */
export interface Ink {
  globalAlpha: number;
  globalCompositeOperation: string;
  // Only colours are given; a browser also has patterns to read back.
  fillStyle: unknown;
  strokeStyle: unknown;
  lineWidth: number;
  lineCap: "butt" | "round" | "square";
  lineJoin: "bevel" | "miter" | "round";
  save(): void;
  restore(): void;
  translate(x: number, y: number): void;
  rotate(angle: number): void;
  scale(x: number, y: number): void;
  beginPath(): void;
  closePath(): void;
  moveTo(x: number, y: number): void;
  lineTo(x: number, y: number): void;
  arc(x: number, y: number, radius: number, from: number, to: number): void;
  rect(x: number, y: number, w: number, h: number): void;
  roundRect(x: number, y: number, w: number, h: number, radius: number): void;
  fill(): void;
  stroke(): void;
  clip(): void;
  clearRect(x: number, y: number, w: number, h: number): void;
  drawImage(picture: Picture, x: number, y: number, w: number, h: number): void;
}

export class Pen {
  constructor(
    readonly c: Ink,
    readonly inks: Inks,
  ) {}

  /** Draws with another strength, place or size, then goes back. */
  with(of: { alpha?: number; at?: XY; scale?: number; turn?: number }, draw: () => void) {
    const { c } = this;
    c.save();
    if (of.alpha !== undefined) c.globalAlpha *= clamp(of.alpha);
    if (of.at) c.translate(of.at[0], of.at[1]);
    if (of.turn) c.rotate(of.turn);
    if (of.scale !== undefined) c.scale(of.scale, of.scale);
    if (c.globalAlpha > 0.003 && of.scale !== 0) draw();
    c.restore();
  }

  private paint(color: string | undefined, width: number | undefined, alpha: number) {
    const { c } = this;
    const before = c.globalAlpha;
    c.globalAlpha = before * alpha;
    if (width === undefined) {
      c.fillStyle = color ?? this.inks.ink;
      c.fill();
    } else {
      c.strokeStyle = color ?? this.inks.ink;
      c.lineWidth = width;
      c.lineCap = c.lineJoin = "round";
      c.stroke();
    }
    c.globalAlpha = before;
  }

  box(x: number, y: number, w: number, h: number, r = 8, of: Look = {}) {
    if (w <= 0 || h <= 0) return;
    this.c.beginPath();
    this.c.roundRect(x, y, w, h, Math.min(r, w / 2, h / 2));
    this.paint(of.color, of.line, of.alpha ?? 1);
  }

  dot(x: number, y: number, r: number, of: Look = {}) {
    if (r <= 0) return;
    this.c.beginPath();
    this.c.arc(x, y, r, 0, Math.PI * 2);
    this.paint(of.color, of.line, of.alpha ?? 1);
  }

  arc(x: number, y: number, r: number, from: number, to: number, line = 3, of: Look = {}) {
    this.c.beginPath();
    this.c.arc(x, y, r, from, to);
    this.paint(of.color, line, of.alpha ?? 1);
  }

  /** A line through the points, drawn up to `k` of its length. */
  line(points: readonly XY[], line = 2.5, of: Look & { upTo?: number } = {}) {
    const upTo = of.upTo ?? 1;
    if (upTo <= 0 || points.length < 2) return;
    const parts = points.slice(1).map((p, i) => Math.hypot(p[0] - points[i]![0], p[1] - points[i]![1]));
    let left = parts.reduce((a, b) => a + b, 0) * upTo;
    this.c.beginPath();
    this.c.moveTo(...(points[0] as [number, number]));
    for (const [i, length] of parts.entries()) {
      const [from, to] = [points[i]!, points[i + 1]!];
      const k = length === 0 ? 1 : Math.min(1, left / length);
      this.c.lineTo(mix(from[0], to[0], k), mix(from[1], to[1], k));
      left -= length;
      if (left <= 0) break;
    }
    this.paint(of.color, line, of.alpha ?? 1);
  }

  shape(points: readonly XY[], of: Look = {}) {
    this.c.beginPath();
    points.forEach(([x, y], i) => (i === 0 ? this.c.moveTo(x, y) : this.c.lineTo(x, y)));
    this.c.closePath();
    this.paint(of.color, of.line, of.alpha ?? 1);
  }

  /** Words nobody can read: bars, as long as words are. `k`: how much of them is written. */
  words(
    x: number,
    y: number,
    w: number,
    lines: number,
    of: Look & { k?: number; gap?: number; seed?: number } = {},
  ) {
    const { k = 1, gap = 18, seed = 1 } = of;
    let left = k * lines;
    for (let l = 0; l < lines && left > 0; l++, left--) {
      const end = (l === lines - 1 ? 0.55 : 0.98) * w * Math.min(1, left);
      let at = 0;
      for (let i = 0; at < end; i++) {
        const word = 16 + chance(seed * 31 + l * 7 + i) * 44;
        this.box(x + at, y + l * gap, Math.min(word, end - at), 5, 2.5, { alpha: 0.55, ...of });
        at += word + 8;
      }
    }
  }

  /** A window: its three dots, its name in the middle, and what is inside drawn from its corner. */
  window(x: number, y: number, w: number, h: number, inside: (w: number, h: number) => void) {
    this.erase(x, y, w, h, 14);
    this.box(x, y, w, h, 14, { color: this.inks.pane });
    this.box(x, y, w, h, 14, { line: 1.6, alpha: 0.75 });
    for (const i of [0, 1, 2]) this.dot(x + 20 + i * 15, y + 17, 4, { alpha: 0.4 + 0.2 * i });
    this.line(
      [
        [x, y + 34],
        [x + w, y + 34],
      ],
      1,
      { alpha: 0.35 },
    );
    this.with({ at: [x, y + 34] }, () => {
      this.c.beginPath();
      this.c.rect(0, 0, w, h - 34);
      this.c.clip();
      inside(w, h - 34);
    });
  }

  /** What was behind does not show through. */
  erase(x: number, y: number, w: number, h: number, r = 0) {
    this.c.save();
    this.c.globalCompositeOperation = "destination-out";
    this.c.globalAlpha = 0.92;
    this.c.beginPath();
    this.c.roundRect(x, y, w, h, r);
    this.c.fill();
    this.c.restore();
  }

  lens(x: number, y: number, r: number, of: Look = {}) {
    this.dot(x, y, r, { line: r / 4, ...of });
    this.line(
      [
        [x + r * 0.75, y + r * 0.75],
        [x + r * 1.6, y + r * 1.6],
      ],
      r / 3.2,
      of,
    );
  }

  tick(x: number, y: number, s: number, k = 1, of: Look = {}) {
    this.line(
      [
        [x - s * 0.5, y],
        [x - s * 0.1, y + s * 0.4],
        [x + s * 0.6, y - s * 0.45],
      ],
      s / 4.5,
      {
        color: this.inks.accent,
        ...of,
        upTo: k,
      },
    );
  }

  /** The pointer of a mouse, and the rings of its click (`click` from 0 to 1). */
  pointer(x: number, y: number, click = 0) {
    if (click > 0 && click < 1)
      for (const d of [0, 0.25])
        this.dot(x, y, 34 * clamp(click - d), { line: 2, alpha: 1 - click, color: this.inks.accent });
    const p: XY[] = [
      [0, 0],
      [0, 24],
      [6, 18.5],
      [10, 27],
      [14.5, 25],
      [10.5, 17],
      [18, 16.5],
    ];
    const pressed = 1 - 0.12 * Math.sin(Math.PI * clamp(click * 2));
    this.with({ at: [x, y], scale: pressed * 1.15 }, () => {
      this.c.save();
      this.c.globalCompositeOperation = "destination-out";
      this.shape(p, { line: 7 });
      this.c.restore();
      this.shape(p);
    });
  }

  document(x: number, y: number, w: number, h: number, of: { k?: number; seed?: number } = {}) {
    this.erase(x, y, w, h, 8);
    const f = w * 0.24;
    const edge: XY[] = [
      [x, y],
      [x + w - f, y],
      [x + w, y + f],
      [x + w, y + h],
      [x, y + h],
    ];
    this.shape(edge, { color: this.inks.pane });
    this.shape(edge, { line: 1.8, alpha: 0.8 });
    this.line(
      [
        [x + w - f, y],
        [x + w - f, y + f],
        [x + w, y + f],
      ],
      1.4,
      { alpha: 0.7 },
    );
    const lines = Math.floor((h - f - 14) / 13);
    this.words(x + w * 0.14, y + f + 8, w * 0.72, lines, { gap: 13, ...of });
  }

  /** Goes round while something is under way. */
  busy(x: number, y: number, r: number, t: number) {
    this.dot(x, y, r, { line: 3, alpha: 0.18 });
    this.arc(x, y, r, t * 4, t * 4 + 1.6, 3.5, { color: this.inks.accent });
  }
}

interface Look {
  color?: string;
  /** Only the outline, that wide. */
  line?: number;
  alpha?: number;
}
