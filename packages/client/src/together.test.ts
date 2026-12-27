// cspell:ignore aaab
import { describe, expect, it } from "vitest";
import { changeBetween, colourOf, heard, namesOf, SILENT_MS, type Writer } from "./together";

function apply(old: string, now: string, caret?: number) {
  const e = changeBetween(old, now, caret);
  return e ? old.slice(0, e.from) + e.insert + old.slice(e.from + e.remove) : old;
}

describe("the change between two texts", () => {
  it("is where the cursor says it is", () => {
    expect(changeBetween("aab", "aaab", 2)).toEqual({ from: 1, remove: 0, insert: "a" });
    expect(changeBetween("aab", "aaab", 1)).toEqual({ from: 0, remove: 0, insert: "a" });
    expect(changeBetween("abc", "ac", 1)).toEqual({ from: 1, remove: 1, insert: "" });
    expect(changeBetween("same", "same", 2)).toBeNull();
  });

  it("is as small as it can be when nobody knows where the cursor is", () => {
    expect(changeBetween("one two three", "one 2 three")).toEqual({ from: 4, remove: 3, insert: "2" });
  });

  it("never cuts an emoji in two", () => {
    // Both start with the same half.
    expect(changeBetween("a😀b", "a😁b", 3)).toEqual({ from: 1, remove: 2, insert: "😁" });
    // Both end with the same half.
    const [x, y] = ["\u{1F600}", "\u{1FA00}"];
    expect(x.charCodeAt(1)).toBe(y.charCodeAt(1));
    expect(changeBetween(x, y, 2)).toEqual({ from: 0, remove: 2, insert: y });
  });

  it("makes the new text whatever the cursor", () => {
    const texts = ["", "a", "aa", "aba", "abab", "b😀a", "😀😀", "ab\n\nab"];
    for (const old of texts)
      for (const now of texts)
        for (let caret = 0; caret <= now.length; caret++) expect(apply(old, now, caret)).toBe(now);
  });
});

describe("who is there", () => {
  const ada: Writer = { client: "a", name: "Ada", at: "1", heard: 0 };
  const bob: Writer = { client: "b", name: "Bob", at: null, heard: 0 };

  it("keeps each at their place, and forgets who leaves or is silent", () => {
    const moved = heard([ada, bob], { client: "a", name: "Ada", at: "2" }, 10);
    expect(moved).toEqual([{ ...ada, at: "2", heard: 10 }, bob]);
    expect(heard(moved, { client: "a", name: "Ada" }, 20)[0]!.at).toBe("2");
    expect(heard([ada, bob], { client: "a", name: "Ada", gone: true }, 10)).toEqual([bob]);
    const later = heard(moved, { client: "c", name: "Bob" }, SILENT_MS + 5);
    expect(later.map((w) => w.client)).toEqual(["a", "c"]);
  });

  it("names a person once", () => {
    expect(namesOf([ada, bob, { ...bob, client: "c" }])).toEqual(["Ada", "Bob"]);
    expect(colourOf("a", 6)).toBe(colourOf("a", 6));
    expect(colourOf("some-client", 6)).toBeLessThan(6);
  });
});
