import { describe, expect, it } from "vitest";
import { crown, flames, moodOf, RAYS } from "./corona";

describe("the helpers around the sphere", () => {
  it("stay outside of the sphere, inside its square, and clear of the bubble", () => {
    for (const count of [1, 2, 3, 7, 12]) {
      const all = flames(count);
      expect(all).toHaveLength(count);
      for (const { x, y, angle, length } of all) {
        const from = Math.hypot(x - 50, y - 50);
        expect(from).toBeGreaterThan(30.5);
        expect(from + length).toBeLessThan(50);
        // Straight above and straight below are for the bubble and the words.
        expect(Math.abs(Math.cos((angle * Math.PI) / 180))).toBeGreaterThan(0.4);
      }
      for (const [i, a] of all.entries())
        for (const b of all.slice(i + 1)) expect(Math.hypot(a.x - b.x, a.y - b.y)).toBeGreaterThan(6);
    }
  });

  it("are as heavy to draw at 13 as at 10,000", () => {
    for (const count of [13, 128, 10_000]) expect(crown(count)).toHaveLength(RAYS);
    const dense = (count: number) => crown(count).filter((r) => r.strong).length;
    expect(dense(10_000)).toBeGreaterThan(dense(13));
  });

  it("have four moods, whatever the state of their run", () => {
    expect(["queued", "running", "paused", "waiting_user", "succeeded", "failed", "cancelled"].map(moodOf)).toEqual([
      "waits", "works", "waits", "waits", "done", "failed", "failed",
    ]);
  });
});
