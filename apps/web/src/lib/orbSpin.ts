/**
 * How the sphere turns under the hand: it follows the pointer while held, keeps the speed it was
 * given when let go, and slows down by friction. Angles are about the screen's own axes, so a
 * movement to the right always turns it to the right, whatever its orientation.
 */

export type Quaternion = [x: number, y: number, z: number, w: number];

/** Radians per second: a hard flick, not a blur. */
const MAX_SPEED = 14;
/** Share of the speed lost per second (the `k` of `e^(-k t)`). */
const FRICTION = 1.35;
/** Under this speed the sphere has stopped (radians per second). */
const STILL = 0.02;
/** Held still this long before letting go: it was placed, not thrown (milliseconds). */
const PLACED_MS = 90;
/** Speed given by one press of an arrow key. */
const KEY_SPEED = 2.6;
/** Angle of one press when nothing should move by itself. */
const KEY_STEP = 0.3;

export class OrbSpin {
  orientation: Quaternion = [0, 0, 0, 1];
  private vx = 0;
  private vy = 0;
  private held = false;
  private sampled: number | null = null;

  /** Turning by itself: the renderer draws at full rate meanwhile. */
  get moving(): boolean {
    return this.held || this.vx !== 0 || this.vy !== 0;
  }

  get speed(): number {
    return Math.hypot(this.vx, this.vy);
  }

  grab(now: number) {
    this.held = true;
    this.vx = this.vy = 0;
    this.sampled = now;
  }

  /** Follows the pointer: `dx`, `dy` in pixels, over a sphere of `radius` pixels. */
  drag(dx: number, dy: number, radius: number, now: number) {
    if (!this.held || ![dx, dy, radius, now].every(Number.isFinite) || radius <= 0) return;
    if (dx === 0 && dy === 0) return;
    // The point under the pointer at the centre stays under it.
    const ax = dy / radius;
    const ay = dx / radius;
    this.turn(ax, ay);
    const dt = Math.min(0.08, Math.max(0.001, (now - (this.sampled ?? now - 16)) / 1000));
    // Pointer events come at uneven intervals: smooth the speed over about 40 ms.
    const mix = 1 - Math.exp(-dt / 0.04);
    this.vx += (clamp(ax / dt) - this.vx) * mix;
    this.vy += (clamp(ay / dt) - this.vy) * mix;
    this.sampled = now;
  }

  /** Lets go: the sphere keeps its speed, unless it was held still first. */
  release(now: number, cancelled = false) {
    if (!this.held) return;
    this.held = false;
    if (cancelled || now - (this.sampled ?? now) > PLACED_MS) this.vx = this.vy = 0;
    this.sampled = null;
  }

  /** Arrow keys give a push in their direction, or turn it by a step where movement is unwanted. */
  push(x: -1 | 0 | 1, y: -1 | 0 | 1, still = false) {
    if (still) return this.turn(y * KEY_STEP, x * KEY_STEP);
    this.vy = clamp(this.vy + x * KEY_SPEED);
    this.vx = clamp(this.vx + y * KEY_SPEED);
  }

  /** Advances by `dt` seconds; the path is the same at any frame rate. */
  update(dt: number) {
    if (this.held || !Number.isFinite(dt) || dt <= 0 || (this.vx === 0 && this.vy === 0)) return;
    const decay = Math.exp(-FRICTION * dt);
    const travel = (1 - decay) / FRICTION;
    this.turn(this.vx * travel, this.vy * travel);
    this.vx *= decay;
    this.vy *= decay;
    if (this.speed < STILL) this.vx = this.vy = 0;
  }

  private turn(ax: number, ay: number) {
    const angle = Math.hypot(ax, ay);
    if (angle === 0) return;
    const s = Math.sin(angle / 2) / angle;
    // World-axis rotation: applied before the current orientation.
    const [x, y, z, w] = [ax * s, ay * s, 0, Math.cos(angle / 2)];
    const [qx, qy, qz, qw] = this.orientation;
    const next: Quaternion = [
      w * qx + x * qw + y * qz - z * qy,
      w * qy - x * qz + y * qw + z * qx,
      w * qz + x * qy - y * qx + z * qw,
      w * qw - x * qx - y * qy - z * qz,
    ];
    const n = Math.hypot(...next);
    this.orientation = next.map((c) => c / n) as Quaternion;
  }
}

function clamp(v: number) {
  return Math.max(-MAX_SPEED, Math.min(MAX_SPEED, v));
}
