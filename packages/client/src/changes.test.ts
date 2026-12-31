import { describe, expect, it } from "vitest";
import { changesOf, EVERYTHING } from "./changes";

describe("what the server says that changed", () => {
  it("names the kinds, with the ids it gives", () => {
    expect(changesOf('{"inbox":[],"tables":["a","b"]}')).toEqual({ inbox: [], tables: ["a", "b"] });
  });

  it("is everything when some of it may have been missed", () => {
    expect(changesOf('{"all":[],"inbox":[]}')).toEqual(EVERYTHING);
    expect(Object.keys(EVERYTHING)).toEqual(
      expect.arrayContaining(["tables", "tasks", "calendar", "health"]),
    );
  });

  it("leaves out what it does not know", () => {
    expect(changesOf('{"weather":[],"people":[1]}')).toEqual({ people: [] });
    for (const other of ["", "3", "null", "[]"]) expect(changesOf(other)).toEqual({});
  });
});
