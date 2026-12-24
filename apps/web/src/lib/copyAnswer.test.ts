import { describe, expect, it } from "vitest";
import { asWritten, pictureScale } from "./copyAnswer";

describe("the picture of an answer", () => {
  it("is twice as large, unless a browser could not draw it", () => {
    expect(pictureScale(680, 900)).toBe(2);
    const long = pictureScale(680, 30_000);
    expect(30_056 * long).toBeLessThanOrEqual(16_000);
    expect(736 * 30_056 * long * long).toBeLessThanOrEqual(16_000_001);
  });
});

describe("an answer the instance cannot give", () => {
  it("is copied as it was written, and nothing of it becomes a tag", () => {
    expect(asWritten("Bread & <b>butter</b>\nmilk\n\nJam")).toEqual({
      markdown: "Bread & <b>butter</b>\nmilk\n\nJam",
      html: "<p>Bread &amp; &lt;b&gt;butter&lt;/b&gt;<br>milk</p><p>Jam</p>",
    });
  });
});
