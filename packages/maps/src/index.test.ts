import { describe, expect, it } from "vitest";
import { named, newsOf } from "./index";

describe("the names on the map", () => {
  it("are in the language of the person first, then as the style says", () => {
    const style = ["coalesce", ["get", "name_en"], ["get", "name"]];
    expect(named(style, "fr")).toEqual(["coalesce", ["get", "name:fr"], style]);
  });
  it("leave the number of a road alone", () => {
    const number = ["to-string", ["get", "ref"]];
    expect(named(number, "fr")).toBe(number);
    expect(named(undefined, "fr")).toBeUndefined();
  });
});

it("only what the page says is heard", () => {
  expect(newsOf({ news: "ready" })).toEqual({ news: "ready" });
  expect(newsOf({ news: "chosen", point: 2, more: "words" })).toEqual({ news: "chosen", point: 2 });
  for (const other of [
    null,
    "ready",
    {},
    { news: "steal" },
    { news: "chosen" },
    { news: "chosen", point: "2" },
  ])
    expect(newsOf(other)).toBeNull();
});
