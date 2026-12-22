import { describe, expect, it } from "vitest";
import { endsOf } from "./followEnd";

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
});
