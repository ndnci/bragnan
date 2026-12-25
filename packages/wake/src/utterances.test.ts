import { describe, expect, it } from "vitest";
import { Utterances } from "./utterances";

const RATE = 16000;
const sound = (seconds: number, loud: number) =>
  Float32Array.from({ length: Math.round(seconds * RATE) }, (_, i) => loud * Math.sin(i * 0.2));
/** As the microphone gives it: in blocks that have nothing to do with what is said. */
function feed(u: Utterances, ...parts: Float32Array[]) {
  const out: Float32Array[] = [];
  for (const part of parts)
    for (let at = 0; at < part.length; at += 2048) out.push(...u.feed(part.subarray(at, at + 2048)));
  return out;
}

describe("what was said", () => {
  it("is cut on its silences, with what came just before", () => {
    const u = new Utterances(RATE);
    const all = feed(u, sound(1, 0.001), sound(1, 0.2), sound(1, 0.001), sound(0.6, 0.2), sound(1, 0.001));
    expect(all).toHaveLength(2);
    expect(all[0]!.length / RATE).toBeGreaterThan(1.9);
    expect(all[0]!.length / RATE).toBeLessThan(2.3);
    expect(u.talking).toBe(false);
  });

  it("is not a click, nor the noise of the room", () => {
    const u = new Utterances(RATE);
    expect(feed(u, sound(1, 0.001), sound(0.06, 0.3), sound(1, 0.001))).toEqual([]);
    expect(feed(u, sound(20, 0.01))).toEqual([]);
  });

  it("ends even when nobody stops", () => {
    const u = new Utterances(RATE);
    expect(feed(u, sound(0.5, 0.001), sound(20, 0.2)).length).toBeGreaterThanOrEqual(2);
  });
});
