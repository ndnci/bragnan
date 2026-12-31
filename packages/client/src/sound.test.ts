import { describe, expect, it } from "vitest";
import { quietCuts, wavOf } from "./sound";

const RATE = 1000;
/** Somebody who speaks, but in the given moments, in seconds. */
const speech = (seconds: number, pauses: [number, number][]) =>
  Float32Array.from({ length: seconds * RATE }, (_, i) =>
    pauses.some(([from, to]) => i >= from * RATE && i < to * RATE) ? 0 : i % 2 ? 0.5 : -0.5,
  );

describe("a sound is cut", () => {
  it("not at all when it is short", () => {
    expect(quietCuts(speech(9, []), RATE, 10)).toEqual([]);
  });
  it("in the silences that are near", () => {
    const cuts = quietCuts(
      speech(28, [
        [8, 8.4],
        [20, 20.4],
      ]),
      RATE,
      10,
    ).map((c) => c / RATE);
    expect(cuts).toHaveLength(2);
    expect(cuts[0]).toBeGreaterThan(8);
    expect(cuts[0]).toBeLessThan(8.4);
    expect(cuts[1]).toBeGreaterThan(20);
    expect(cuts[1]).toBeLessThan(20.4);
  });
  it("into parts that are never much longer, even without a silence", () => {
    const sound = speech(28, []);
    const at = [0, ...quietCuts(sound, RATE, 10), sound.length];
    for (let i = 1; i < at.length; i++) {
      expect(at[i]! - at[i - 1]!).toBeGreaterThan(0);
      expect(at[i]! - at[i - 1]!).toBeLessThan(16 * RATE);
    }
  });
});

it("a WAV file says what it holds", () => {
  const v = new DataView(wavOf(Float32Array.from([0, 1, -2]), 16_000));
  expect(v.byteLength).toBe(50);
  expect(String.fromCharCode(...new Uint8Array(v.buffer, 0, 4))).toBe("RIFF");
  expect([v.getUint32(24, true), v.getUint32(40, true)]).toEqual([16_000, 6]);
  expect([v.getInt16(44, true), v.getInt16(46, true), v.getInt16(48, true)]).toEqual([0, 32767, -32767]);
});
