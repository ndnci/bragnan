/**
 * The canvas of the hologram where there is none (the phone): what the pen asks for (`Ink`) becomes
 * triangles, drawn together into a texture. Only what the scenes use is here: lines with round ends,
 * filled shapes, boxes to stay inside of, and a way to erase. Pictures are not drawn.
 */
import * as THREE from "three";
import { HEIGHT, WIDTH, type Ink } from "./pen";

/** Drawn larger than it is and read smaller: this is what smooths its edges. */
const FINER = 2;
/** Numbers per corner of a triangle: place, colour, and where it is in the boxes it must stay in. */
const PER = { position: 3, aColor: 4, aClipA: 4, aClipB: 4, aRound: 2 } as const;
/** Things drawn in one picture, at most: each has its own depth. */
const DEPTHS = 8192;
/** Under this turn, two pieces of a line are one bend; over it, a corner. */
const BEND = 0.45;
/** No box to stay inside of. */
const NOWHERE = [0, 0, 1e6, 1e6] as const;

type XY = [x: number, y: number];
/** x' = a x + c y + e, y' = b x + d y + f */
type Matrix = readonly [a: number, b: number, c: number, d: number, e: number, f: number];
interface Box {
  /** From the picture to the box, whose middle is its origin. */
  into: Matrix;
  half: XY;
  round: number;
}
interface Path {
  points: XY[];
  closed: boolean;
  /** It turns one way only: no need to look for its triangles. */
  convex: boolean;
  /** Set for boxes, which can be stayed inside of. */
  box?: Box;
}
interface State {
  matrix: Matrix;
  alpha: number;
  operation: string;
  boxes: readonly Box[];
}

const times = (m: Matrix, n: Matrix): Matrix => [
  m[0] * n[0] + m[2] * n[1],
  m[1] * n[0] + m[3] * n[1],
  m[0] * n[2] + m[2] * n[3],
  m[1] * n[2] + m[3] * n[3],
  m[0] * n[4] + m[2] * n[5] + m[4],
  m[1] * n[4] + m[3] * n[5] + m[5],
];
const apply = (m: Matrix, x: number, y: number): XY => [
  m[0] * x + m[2] * y + m[4],
  m[1] * x + m[3] * y + m[5],
];
function inverse([a, b, c, d, e, f]: Matrix): Matrix {
  const k = 1 / (a * d - b * c);
  return [d * k, -b * k, -c * k, a * k, (c * f - d * e) * k, (b * e - a * f) * k];
}

const colours = new Map<string, readonly [number, number, number, number]>();
/** `#rrggbb` or `rgba(r, g, b, a)`, as the inks are written. */
export function colourOf(css: string): readonly [number, number, number, number] {
  let c = colours.get(css);
  if (!c) {
    const n = css.startsWith("#")
      ? [1, 3, 5].map((i) => parseInt(css.slice(i, i + 2), 16))
      : (css.match(/[\d.]+/g) ?? []).map(Number);
    c = [(n[0] ?? 0) / 255, (n[1] ?? 0) / 255, (n[2] ?? 0) / 255, n[3] ?? 1];
    colours.set(css, c);
  }
  return c;
}

/** How many pieces a round of this radius needs to look round. */
const piecesOf = (radius: number, angle: number) =>
  Math.max(2, Math.ceil(Math.abs(angle) / (2 * Math.acos(1 - Math.min(0.5, 0.12 / Math.max(radius, 0.2))))));

export class GlInk implements Ink {
  globalAlpha = 1;
  globalCompositeOperation = "source-over";
  fillStyle: unknown = "#ffffff";
  strokeStyle: unknown = "#ffffff";
  lineWidth = 1;
  lineCap: Ink["lineCap"] = "round";
  lineJoin: Ink["lineJoin"] = "round";

  private matrix: Matrix = [1, 0, 0, 1, 0, 0];
  private boxes: readonly Box[] = [];
  private readonly saved: State[] = [];
  private paths: Path[] = [];

  private room = 6000;
  private count = 0;
  private things = 0;
  /** What is drawn, then what is erased, then what is drawn again: where each part ends. */
  private parts: { erase: boolean; from: number }[] = [];
  private data = this.arrays();
  private geometry = this.made();
  private readonly mesh: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial[]>;
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.Camera();
  private readonly target = new THREE.WebGLRenderTarget(WIDTH * FINER, HEIGHT * FINER, {
    generateMipmaps: true,
    minFilter: THREE.LinearMipmapLinearFilter,
    magFilter: THREE.LinearFilter,
  });

  constructor() {
    this.mesh = new THREE.Mesh(this.geometry, [ink(false), ink(true)]);
    this.mesh.frustumCulled = false;
    this.scene.add(this.mesh);
  }

  /** What was drawn, for the light that carries it. */
  get texture(): THREE.Texture {
    return this.target.texture;
  }

  /** The corners drawn so far, three per triangle (for the tests). */
  get corners(): number {
    return this.count;
  }

  /** Sends what was drawn since `clearRect` to the texture. */
  render(gl: THREE.WebGLRenderer) {
    this.geometry.clearGroups();
    this.parts.forEach((p, i) => {
      const end = this.parts[i + 1]?.from ?? this.count;
      if (end > p.from) this.geometry.addGroup(p.from, end - p.from, p.erase ? 1 : 0);
    });
    for (const name of Object.keys(PER) as (keyof typeof PER)[]) {
      const a = this.geometry.getAttribute(name) as THREE.BufferAttribute;
      a.clearUpdateRanges();
      a.addUpdateRange(0, this.count * PER[name]);
      a.needsUpdate = true;
    }
    const before = gl.getRenderTarget();
    gl.setRenderTarget(this.target);
    gl.clear();
    if (this.count > 0) gl.render(this.scene, this.camera);
    gl.setRenderTarget(before);
  }

  dispose() {
    this.geometry.dispose();
    this.mesh.material.forEach((m) => m.dispose());
    this.target.dispose();
  }

  clearRect() {
    this.count = this.things = 0;
    this.parts = [];
  }

  save() {
    const { matrix, globalAlpha: alpha, globalCompositeOperation: operation, boxes } = this;
    this.saved.push({ matrix, alpha, operation, boxes });
  }

  restore() {
    const s = this.saved.pop();
    if (!s) return;
    this.matrix = s.matrix;
    this.globalAlpha = s.alpha;
    this.globalCompositeOperation = s.operation;
    this.boxes = s.boxes;
  }

  translate(x: number, y: number) {
    this.matrix = times(this.matrix, [1, 0, 0, 1, x, y]);
  }

  rotate(angle: number) {
    const [c, s] = [Math.cos(angle), Math.sin(angle)];
    this.matrix = times(this.matrix, [c, s, -s, c, 0, 0]);
  }

  scale(x: number, y: number) {
    this.matrix = times(this.matrix, [x, 0, 0, y, 0, 0]);
  }

  beginPath() {
    this.paths = [];
  }

  closePath() {
    const p = this.paths.at(-1);
    if (p) p.closed = true;
  }

  moveTo(x: number, y: number) {
    this.paths.push({ points: [apply(this.matrix, x, y)], closed: false, convex: false });
  }

  lineTo(x: number, y: number) {
    const p = this.paths.at(-1);
    if (p) p.points.push(apply(this.matrix, x, y));
    else this.moveTo(x, y);
  }

  arc(x: number, y: number, radius: number, from: number, to: number) {
    const TAU = Math.PI * 2;
    const whole = to - from >= TAU;
    const turn = whole ? TAU : (((to - from) % TAU) + TAU) % TAU;
    const n = piecesOf(radius * this.zoom, turn);
    const points = Array.from({ length: whole ? n : n + 1 }, (_, i) => {
      const a = from + (turn * i) / n;
      return apply(this.matrix, x + radius * Math.cos(a), y + radius * Math.sin(a));
    });
    this.paths.push({ points, closed: whole, convex: true });
  }

  rect(x: number, y: number, w: number, h: number) {
    this.roundRect(x, y, w, h, 0);
  }

  roundRect(x: number, y: number, w: number, h: number, radius: number) {
    const r = Math.max(0, Math.min(radius, w / 2, h / 2));
    const points: XY[] = [];
    const n = r > 0 ? piecesOf(r * this.zoom, Math.PI / 2) : 0;
    const middles = [
      [x + w - r, y + r, -Math.PI / 2],
      [x + w - r, y + h - r, 0],
      [x + r, y + h - r, Math.PI / 2],
      [x + r, y + r, Math.PI],
    ] as const;
    for (const [cx, cy, from] of middles)
      for (let i = 0; i <= n; i++) {
        const a = from + (n === 0 ? 0 : ((Math.PI / 2) * i) / n);
        points.push(apply(this.matrix, cx + r * Math.cos(a), cy + r * Math.sin(a)));
      }
    const into = inverse(times(this.matrix, [1, 0, 0, 1, x + w / 2, y + h / 2]));
    this.paths.push({ points, closed: true, convex: true, box: { into, half: [w / 2, h / 2], round: r } });
  }

  /** Inside the box that was just drawn; the two smallest ones count. */
  clip() {
    const box = this.paths.at(-1)?.box;
    if (box) this.boxes = [...this.boxes, box].slice(-2);
  }

  fill() {
    const put = this.thing(this.fillStyle);
    if (!put) return;
    for (const { points, convex } of this.paths) {
      if (points.length < 3) continue;
      if (convex) {
        for (let i = 2; i < points.length; i++) put(points[0]!, points[i - 1]!, points[i]!);
      } else {
        const corners = points.map(([x, y]) => new THREE.Vector2(x, y));
        for (const [a, b, c] of THREE.ShapeUtils.triangulateShape(corners, []))
          put(points[a!]!, points[b!]!, points[c!]!);
      }
    }
  }

  stroke() {
    const put = this.thing(this.strokeStyle);
    if (!put) return;
    const r = (this.lineWidth * this.zoom) / 2;
    for (const p of this.paths) line(p, r, put);
  }

  /** The phone has the scenes without the pictures they can hold. */
  drawImage() {}

  /** How much larger than asked everything is drawn now. */
  private get zoom(): number {
    return Math.sqrt(Math.abs(this.matrix[0] * this.matrix[3] - this.matrix[1] * this.matrix[2]));
  }

  /**
   * Starts one more thing to draw. All its triangles share a depth that nothing else has, nearer than
   * what came before: where they cover one another, its light is counted once.
   */
  private thing(style: unknown): ((a: XY, b: XY, c: XY) => void) | null {
    const [r, g, b, a] = colourOf(String(style));
    const alpha = a * this.globalAlpha;
    if (alpha <= 0 || this.things >= DEPTHS) return null;
    const erase = this.globalCompositeOperation === "destination-out";
    if (this.parts.at(-1)?.erase !== erase) this.parts.push({ erase, from: this.count });
    const z = 1 - (2 * ++this.things) / (DEPTHS + 1);
    const color = [r * alpha, g * alpha, b * alpha, alpha];
    const [A, B] = this.boxes;
    const corner = ([x, y]: XY) => {
      const { position, aColor, aClipA, aClipB, aRound } = this.data;
      const i = this.count++;
      position.set([(x / WIDTH) * 2 - 1, 1 - (y / HEIGHT) * 2, z], i * 3);
      aColor.set(color, i * 4);
      aClipA.set(A ? [...apply(A.into, x, y), ...A.half] : NOWHERE, i * 4);
      aClipB.set(B ? [...apply(B.into, x, y), ...B.half] : NOWHERE, i * 4);
      aRound[i * 2] = A?.round ?? 0;
      aRound[i * 2 + 1] = B?.round ?? 0;
    };
    return (p, q, s) => {
      if (this.count + 3 > this.room) this.grow();
      corner(p);
      corner(q);
      corner(s);
    };
  }

  private arrays() {
    const of = (n: number) => new Float32Array(this.room * n);
    return {
      position: of(PER.position),
      aColor: of(PER.aColor),
      aClipA: of(PER.aClipA),
      aClipB: of(PER.aClipB),
      aRound: of(PER.aRound),
    };
  }

  private made() {
    const g = new THREE.BufferGeometry();
    for (const name of Object.keys(PER) as (keyof typeof PER)[])
      g.setAttribute(
        name,
        new THREE.BufferAttribute(this.data[name], PER[name]).setUsage(THREE.DynamicDrawUsage),
      );
    return g;
  }

  private grow() {
    this.room *= 2;
    const before = this.data;
    this.data = this.arrays();
    for (const name of Object.keys(PER) as (keyof typeof PER)[]) this.data[name].set(before[name]);
    this.geometry.dispose();
    this.geometry = this.mesh.geometry = this.made();
  }
}

/** A line `r` wide on each side, round at its ends and its corners. */
function line({ points: all, closed }: Path, r: number, put: (a: XY, b: XY, c: XY) => void) {
  const points = all.filter(
    (p, i) => i === 0 || Math.hypot(p[0] - all[i - 1]![0], p[1] - all[i - 1]![1]) > 1e-3,
  );
  if (closed && points.length > 2) {
    const [first, last] = [points[0]!, points.at(-1)!];
    if (Math.hypot(first[0] - last[0], first[1] - last[1]) <= 1e-3) points.pop();
  }
  const round = ([x, y]: XY) => {
    const n = piecesOf(r, Math.PI * 2);
    const at = (i: number): XY => {
      const a = (Math.PI * 2 * i) / n;
      return [x + r * Math.cos(a), y + r * Math.sin(a)];
    };
    for (let i = 0; i < n; i++) put([x, y], at(i), at(i + 1));
  };
  const n = points.length;
  if (n === 1) return round(points[0]!);
  const pieces = closed ? n : n - 1;
  const ways = Array.from({ length: pieces }, (_, i): XY => {
    const [a, b] = [points[i]!, points[(i + 1) % n]!];
    const d = Math.hypot(b[0] - a[0], b[1] - a[1]);
    return [(b[0] - a[0]) / d, (b[1] - a[1]) / d];
  });
  /** How far to the side the line goes at a point, for the piece `i` that starts or ends there. */
  const side = (i: number, other: number | null): { by: XY; corner: boolean } => {
    const [x, y] = ways[i]!;
    const straight: XY = [-y * r, x * r];
    if (other === null) return { by: straight, corner: true };
    const [u, v] = ways[other]!;
    const turn = Math.acos(Math.max(-1, Math.min(1, x * u + y * v)));
    if (turn > BEND) return { by: straight, corner: true };
    // In a bend both pieces meet on the line that cuts the angle in two.
    const [mx, my] = [-y - v, x + u];
    const k = r / (Math.hypot(mx, my) * Math.cos(turn / 2));
    return { by: [mx * k, my * k], corner: false };
  };
  for (let i = 0; i < pieces; i++) {
    const [a, b] = [points[i]!, points[(i + 1) % n]!];
    const before = side(i, i > 0 ? i - 1 : closed ? pieces - 1 : null);
    const after = side(i, i < pieces - 1 ? i + 1 : closed ? 0 : null);
    const [a1, a2]: XY[] = [
      [a[0] + before.by[0], a[1] + before.by[1]],
      [a[0] - before.by[0], a[1] - before.by[1]],
    ];
    const [b1, b2]: XY[] = [
      [b[0] + after.by[0], b[1] + after.by[1]],
      [b[0] - after.by[0], b[1] - after.by[1]],
    ];
    put(a1!, a2!, b1!);
    put(b1!, a2!, b2!);
    if (before.corner) round(a);
    if (after.corner && i === pieces - 1 && !closed) round(b);
  }
}

function ink(erase: boolean) {
  return new THREE.ShaderMaterial({
    vertexShader: /* glsl */ `
      attribute vec4 aColor;
      attribute vec4 aClipA;
      attribute vec4 aClipB;
      attribute vec2 aRound;
      varying vec4 vColor;
      varying vec4 vClipA;
      varying vec4 vClipB;
      varying vec2 vRound;
      void main() {
        vColor = aColor;
        vClipA = aClipA;
        vClipB = aClipB;
        vRound = aRound;
        gl_Position = vec4(position, 1.0);
      }
    `,
    fragmentShader: /* glsl */ `
      varying vec4 vColor;
      varying vec4 vClipA;
      varying vec4 vClipB;
      varying vec2 vRound;
      float outside(vec4 at, float r) {
        vec2 d = abs(at.xy) - at.zw + r;
        return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - r;
      }
      void main() {
        if (max(outside(vClipA, vRound.x), outside(vClipB, vRound.y)) > 0.0) discard;
        gl_FragColor = vColor;
      }
    `,
    transparent: true,
    side: THREE.DoubleSide,
    // One thing never covers itself twice, and covers everything before it.
    depthTest: true,
    depthWrite: true,
    depthFunc: THREE.LessDepth,
    blending: THREE.CustomBlending,
    blendEquation: THREE.AddEquation,
    blendSrc: erase ? THREE.ZeroFactor : THREE.OneFactor,
    blendDst: THREE.OneMinusSrcAlphaFactor,
  });
}
