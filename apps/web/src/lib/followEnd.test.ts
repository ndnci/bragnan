import { describe, expect, it } from "vitest";
import { endsOf, follows, restOf } from "./followEnd";

describe("what there is more of around what a box shows", () => {
  const box = { scrollHeight: 1000, clientHeight: 400 };
  it("is below at the start, above at the end, both in between", () => {
    expect(endsOf({ ...box, scrollTop: 0 })).toEqual({ above: false, below: true });
    expect(endsOf({ ...box, scrollTop: 300 })).toEqual({ above: true, below: true });
    expect(endsOf({ ...box, scrollTop: 600 })).toEqual({ above: true, below: false });
  });
  it("is nothing when all of it shows, or nearly", () => {
    expect(endsOf({ scrollHeight: 400, clientHeight: 400, scrollTop: 0 })).toEqual({
      above: false,
      below: false,
    });
    expect(endsOf({ scrollHeight: 410, clientHeight: 400, scrollTop: 0 }).below).toBe(false);
  });
  it("is nothing when only the room of the buttons to its ends makes it scroll", () => {
    const fits = { scrollHeight: 429, clientHeight: 400 };
    for (const scrollTop of [0, 18, 29]) {
      expect(endsOf({ ...fits, scrollTop }, 30)).toEqual({ above: false, below: false });
    }
    expect(endsOf({ scrollHeight: 460, clientHeight: 400, scrollTop: 0 }, 30).below).toBe(true);
  });
});

describe("whether the end of an answer being written is followed", () => {
  const box = { scrollHeight: 1000, clientHeight: 400 };
  it("stops at the first step back up, even close to the end", () => {
    expect(follows(true, 600, { ...box, scrollTop: 595 }, true)).toBe(false);
  });
  it("goes on when the box moved by itself: the text got shorter for a moment", () => {
    expect(follows(true, 700, { ...box, scrollTop: 500 }, false)).toBe(true);
  });
  it("starts again at the end, reached by going down", () => {
    expect(follows(false, 300, { ...box, scrollTop: 590 }, true)).toBe(true);
    expect(follows(false, 200, { ...box, scrollTop: 300 }, true)).toBe(false);
    // Asked to go to the start, still at the end: it has not moved yet.
    expect(follows(false, 600, { ...box, scrollTop: 600 }, false)).toBe(false);
    expect(follows(false, 600, { ...box, scrollTop: 598 }, false)).toBe(false);
  });
});

describe("where the end of an answer is shown from", () => {
  const box = { scrollHeight: 1000, clientHeight: 400 };
  it("is the end of the text", () => {
    expect(restOf(box, null)).toBe(600);
    expect(restOf({ scrollHeight: 300, clientHeight: 400 }, null)).toBe(0);
  });
  it("keeps the top of a card that waits for a decision in sight", () => {
    expect(restOf(box, 500)).toBe(492);
    expect(restOf(box, 4)).toBe(0);
    // All of it fits: the text above it shows too.
    expect(restOf(box, 800)).toBe(600);
  });
});

it("a page under the words does not take their place", () => {
  const box = { scrollHeight: 1500, clientHeight: 300 };
  // The words end at 700, where the page begins: its first lines show under them.
  expect(restOf(box, null, 700)).toBe(488);
  expect(restOf(box, null, 100)).toBe(0);
  // What waits for a decision comes first.
  expect(restOf(box, 900, 700)).toBe(892);
});
