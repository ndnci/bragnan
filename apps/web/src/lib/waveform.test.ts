import { describe, expect, it } from "vitest";
import { SILENCE_LEVEL, barHeight, clock, glide, loudness, voiceBands } from "./waveform";

describe("the voice pill's bars", () => {
  it("are flat in silence, exactly", () => {
    expect(loudness(0)).toBe(0);
    expect(loudness(SILENCE_LEVEL)).toBe(0);
    expect(barHeight(3, 9, loudness(0.01), [1, 1, 1])).toBe(0);
  });

  it("grow with the voice, up to the top", () => {
    expect(loudness(0.04)).toBeGreaterThan(0.1);
    expect(loudness(0.1)).toBeGreaterThan(loudness(0.04));
    expect(loudness(0.9)).toBe(1);
    for (let i = 0; i < 9; i++) expect(barHeight(i, 9, 1, [1, 1, 1])).toBeLessThanOrEqual(1);
  });

  it("show low sounds in the middle and are symmetric", () => {
    const low = [1, 0, 0];
    expect(barHeight(4, 9, 1, low)).toBeGreaterThan(barHeight(0, 9, 1, low));
    expect(barHeight(1, 9, 1, low)).toBe(barHeight(7, 9, 1, low));
    expect(barHeight(0, 1, 1, low)).toBe(1);
  });

  it("read the voice's part of the spectrum", () => {
    // 1024 bins of 23 Hz: a 200 Hz tone, and a hiss above the voice.
    const spectrum = new Uint8Array(1024);
    spectrum[9] = 255;
    spectrum[900] = 255;
    const bands = new Float32Array(6);
    voiceBands(spectrum, 23.4, bands);
    expect(bands[1]).toBe(1);
    expect([...bands].filter((b) => b > 0)).toHaveLength(1);
  });

  it("glide up quickly, down gently, and settle", () => {
    const up = glide(0, 1, 16);
    const down = 1 - glide(1, 0, 16);
    expect(up).toBeGreaterThan(down);
    expect(down).toBeGreaterThan(0);
    // The same time in one step or in many gives the same place, whatever the screen's rate.
    expect(glide(glide(0, 1, 8), 1, 8)).toBeCloseTo(up, 6);
    let h = 1;
    for (let i = 0; i < 120; i++) h = glide(h, 0, 16);
    expect(h).toBe(0);
  });

  it("count the time", () => {
    expect([0, 7.9, 60, 83, -1].map(clock)).toEqual(["0:00", "0:07", "1:00", "1:23", "0:00"]);
  });
});
