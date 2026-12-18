import { describe, expect, it } from "vitest";
import { OrbSpin, type Quaternion } from "./orbSpin";

/** Where the point of the sphere facing us ends up. */
function front([x, y, z, w]: Quaternion) {
  return { x: 2 * (x * z + w * y), y: 2 * (y * z - w * x), z: 1 - 2 * (x * x + y * y) };
}

function flick(pixelsPerFrame: number) {
  const spin = new OrbSpin();
  let now = 0;
  spin.grab(now);
  for (let i = 0; i < 8; i++) spin.drag(pixelsPerFrame, 0, 150, (now += 16));
  spin.release(now + 5);
  return spin;
}

describe("the sphere under the hand", () => {
  it("follows the pointer: the surface under it moves with it", () => {
    const spin = new OrbSpin();
    spin.grab(0);
    spin.drag(30, 0, 150, 16);
    expect(front(spin.orientation).x).toBeGreaterThan(0.15);
    spin.grab(20);
    const before = front(spin.orientation).y;
    spin.drag(0, 30, 150, 36); // down the screen
    expect(front(spin.orientation).y).toBeLessThan(before);
  });

  it("keeps turning when let go, longer when thrown harder, then stops", () => {
    const travel = (spin: OrbSpin) => {
      let seconds = 0;
      while (spin.moving && seconds < 60) {
        spin.update(1 / 60);
        seconds += 1 / 60;
      }
      return seconds;
    };
    const soft = flick(2);
    const hard = flick(20);
    expect(hard.speed).toBeGreaterThan(soft.speed * 4);
    const [a, b] = [travel(soft), travel(hard)];
    expect(b).toBeGreaterThan(a);
    expect(b).toBeLessThan(8);
  });

  it("slows down steadily, the same at 30 and 120 frames per second", () => {
    const [a, b] = [flick(8), flick(8)];
    for (let i = 0; i < 30; i++) a.update(1 / 30);
    for (let i = 0; i < 120; i++) b.update(1 / 120);
    expect(a.speed).toBeCloseTo(b.speed, 6);
    a.orientation.forEach((c, i) => expect(c).toBeCloseTo(b.orientation[i]!, 6));
  });

  it("stays where it is put when held still before letting go", () => {
    const spin = new OrbSpin();
    spin.grab(0);
    spin.drag(40, 0, 150, 16);
    spin.release(300);
    expect(spin.moving).toBe(false);
  });

  it("is pushed by the arrow keys, and ignores impossible input", () => {
    const spin = new OrbSpin();
    spin.push(1, 0);
    expect(spin.speed).toBeGreaterThan(0);
    for (let i = 0; i < 20; i++) spin.push(1, 0);
    expect(spin.speed).toBeLessThanOrEqual(14);
    const calm = new OrbSpin();
    calm.push(1, 0, true);
    expect(calm.moving).toBe(false);
    expect(front(calm.orientation).x).toBeGreaterThan(0.2);
    const still = new OrbSpin();
    still.drag(10, 10, 150, 5); // not held
    still.grab(0);
    still.drag(Number.NaN, 1, 150, 16);
    still.drag(10, 1, 0, 16);
    expect(still.orientation).toEqual([0, 0, 0, 1]);
  });
});
