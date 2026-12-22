import { describe, expect, it } from "vitest";
import { packed, radiusOf } from "./bubbles";
import { fittingRequests, topicsOf, type RequestTopic } from "./requests";

const id = (n: number) => `01a29e7e-e901-7432-8cfb-b9963${String(n).padStart(7, "0")}`;

describe("what the assistant found", () => {
  it("reads its lines, once each, and leaves out what is still being written", () => {
    const text = [
      `- [Winter tyres](/requests/${id(1)}): you asked which ones to buy.`,
      `2. [Trip [2025]](/requests/${id(2)}) - the hotel`,
      `- [Winter tyres](/requests/${id(1)}): again`,
      "- [Half a ti",
    ].join("\n");
    const { found, rest } = fittingRequests(text);
    expect(found.map((f) => [f.id, f.title, f.why])).toEqual([
      [id(1), "Winter tyres", "you asked which ones to buy."],
      [id(2), "Trip [2025]", "the hotel"],
    ]);
    expect(rest).toBe("");
  });

  it("keeps words that are no result, and never a link to somewhere else", () => {
    expect(fittingRequests("Nothing fits.")).toEqual({ found: [], rest: "Nothing fits." });
    expect(fittingRequests("- [x](https://example.org/requests/1): no").found).toEqual([]);
  });
});

describe("the pages of topics", () => {
  it("show a topic once when it moved to another page meanwhile", () => {
    const t = (n: number) => ({ id: id(n) }) as RequestTopic;
    const all = topicsOf([
      { total: 3, topics: [t(1), t(2)] },
      { total: 3, topics: [t(2), t(3)] },
    ]);
    expect(all.map((x) => x.id)).toEqual([id(1), id(2), id(3)]);
  });
});

describe("the bubbles", () => {
  const sizes = Array.from({ length: 120 }, (_, i) => radiusOf(1 + ((i * 7) % 40)));

  it("never touch each other nor leave the width", () => {
    const { places, height } = packed(sizes, 900);
    places.forEach((a, i) => {
      expect(a.x - a.r).toBeGreaterThanOrEqual(0);
      expect(a.x + a.r).toBeLessThanOrEqual(900);
      expect(a.y - a.r).toBeGreaterThanOrEqual(0);
      expect(a.y + a.r).toBeLessThanOrEqual(height);
      for (const b of places.slice(i + 1))
        expect(Math.hypot(a.x - b.x, a.y - b.y)).toBeGreaterThanOrEqual(a.r + b.r);
    });
  });

  it("grow with what they hold, up to a limit, and fit a phone", () => {
    expect(radiusOf(4)).toBeGreaterThan(radiusOf(1));
    expect(radiusOf(10_000)).toBe(radiusOf(1_000));
    const { places } = packed([radiusOf(1_000)], 200);
    expect(places[0]!.r * 2).toBeLessThanOrEqual(200);
    expect(packed([], 300)).toEqual({ places: [], height: 0 });
  });
});
