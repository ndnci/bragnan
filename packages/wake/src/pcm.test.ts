import { expect, it } from "vitest";
import { toSamples, toText } from "./pcm";

it("the sound of a phone arrives as it left, however long it is", () => {
  const sent = Int16Array.from({ length: 5000 }, (_, i) => ((i * 37) % 65536) - 32768);
  const got = toSamples(toText(sent.buffer));
  expect(got).toHaveLength(sent.length);
  expect([...got].map((x) => x * 0x8000)).toEqual([...sent]);
  expect(toSamples("")).toHaveLength(0);
});
