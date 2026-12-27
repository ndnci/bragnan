// cspell:ignore RIFFWAV
import { expect, it } from "vitest";
import { RATE, wav } from "./sound";

it("writes a file of sound that says what it holds", () => {
  const file = wav([new Int16Array([1, -1]), new Int16Array([32767])]);
  const text = (from: number, to: number) => String.fromCharCode(...file.slice(from, to));
  const read = new DataView(file.buffer);
  expect(file.length).toBe(44 + 6);
  expect(text(0, 4) + text(8, 16) + text(36, 40)).toBe("RIFFWAVEfmt data");
  expect(read.getUint32(4, true)).toBe(file.length - 8);
  expect(read.getUint32(24, true)).toBe(RATE);
  expect(read.getUint32(40, true)).toBe(6);
  expect([44, 46, 48].map((at) => read.getInt16(at, true))).toEqual([1, -1, 32767]);
});
