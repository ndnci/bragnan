import { describe, expect, it } from "vitest";
import { lettersOf, packed, radiusOf } from "./bubbles";
import { fittingRequests, foundPlaces, sameWords, topicsOf, type RequestTopic } from "./requests";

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

describe("what the assistant found anywhere", () => {
  it("reads the addresses of the app, once each, and none that it does not have", () => {
    const text = [
      "- [Notifications](/account/notifications): the hours when nothing is sent.",
      `- [Winter tyres](/requests/${id(1)}): you asked which ones to buy.`,
      "- [Notifications](/account/notifications): again",
      "- [Elsewhere](https://example.org/files): no",
      "- [Elsewhere too](//example.org): no",
      "- [Nowhere](/no-such-screen): no",
      "- [Half a ti",
    ].join("\n");
    const { found, rest } = foundPlaces(text);
    expect(found.map((f) => [f.to, f.title, f.why])).toEqual([
      ["/account/notifications", "Notifications", "the hours when nothing is sent."],
      [`/requests/${id(1)}`, "Winter tyres", "you asked which ones to buy."],
    ]);
    expect(rest).toBe("");
    expect(foundPlaces("Nothing fits.")).toEqual({ found: [], rest: "Nothing fits." });
  });
});

describe("a topic and its question", () => {
  it("are the same words, whatever the punctuation", () => {
    expect(sameWords("Book club: three novels", "Book club three novels")).toBe(true);
    expect(sameWords("Été à Oslo ?", "Été à Oslo")).toBe(true);
    expect(sameWords("Under 40 euros", "Birthday present")).toBe(false);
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

  it("never touch each other nor leave the canvas", () => {
    for (const width of [340, 900]) {
      const { places, height } = packed(sizes, width, 480);
      places.forEach((a, i) => {
        expect(a.x - a.r).toBeGreaterThanOrEqual(-0.01);
        expect(a.x + a.r).toBeLessThanOrEqual(width + 0.01);
        expect(a.y - a.r).toBeGreaterThanOrEqual(-0.01);
        expect(a.y + a.r).toBeLessThanOrEqual(height + 0.01);
        for (const b of places.slice(i + 1))
          expect(Math.hypot(a.x - b.x, a.y - b.y)).toBeGreaterThanOrEqual(a.r + b.r);
      });
    }
  });

  it("are around the middle, and grow when there are few", () => {
    const { places, height } = packed([40, 40, 40, 40, 40], 900, 480);
    expect(height).toBe(480);
    expect(places[0]!.r).toBeGreaterThan(40);
    const middle = (of: "x" | "y") =>
      (Math.min(...places.map((p) => p[of] - p.r)) + Math.max(...places.map((p) => p[of] + p.r))) / 2;
    expect(middle("x")).toBeCloseTo(450);
    expect(middle("y")).toBeCloseTo(240);
  });

  it("grow with what they hold, up to a limit, and fit a phone", () => {
    expect(radiusOf(4)).toBeGreaterThan(radiusOf(1));
    expect(radiusOf(10_000)).toBe(radiusOf(1_000));
    const { places } = packed([radiusOf(1_000)], 170, 400);
    expect(places[0]!.r * 2).toBeLessThanOrEqual(170);
    expect(packed([], 300, 400)).toEqual({ places: [], height: 0 });
  });

  it("have smaller letters for a long word", () => {
    expect(lettersOf("Telecommunications", 60)).toBeLessThan(lettersOf("Car", 60));
    expect(lettersOf("a".repeat(34), 40)).toBe(10);
  });
});
