import { describe, expect, it } from "vitest";
import { keyFor, notGiven, piecesOf } from "./liveBrowser";

const key = (
  key: string,
  mods: Partial<{ ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean }> = {},
) => keyFor({ key, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...mods });

describe("live view keys", () => {
  it("types characters and names the other keys", () => {
    expect(key("a")).toEqual({ text: "a" });
    expect(key("é")).toEqual({ text: "é" });
    expect(key("A", { shiftKey: true })).toEqual({ text: "A" });
    expect(key(" ")).toEqual({ key: "Space" });
    expect(key("Enter")).toEqual({ key: "Enter" });
    expect(key("Tab", { shiftKey: true })).toEqual({ key: "Shift+Tab" });
    expect(key("a", { ctrlKey: true })).toEqual({ key: "Control+a" });
    expect(key("F5")).toEqual({ key: "F5" });
    expect(key("Shift", { shiftKey: true })).toBeNull();
    expect(key("Dead")).toBeNull();
  });
  it("leaves pasting to this device", () => {
    expect(key("v", { ctrlKey: true })).toBeNull();
    expect(key("V", { metaKey: true, shiftKey: true })).toBeNull();
    expect(key("v")).toEqual({ text: "v" });
  });
});

describe("what is pasted or given (ADR-0242)", () => {
  it("cuts a long text between characters", () => {
    expect(piecesOf("")).toEqual([]);
    expect(piecesOf("abcde", 2)).toEqual(["ab", "cd", "e"]);
    expect(piecesOf("a🙂b", 2)).toEqual(["a", "🙂", "b"]);
  });
  it("says why files cannot answer the page", () => {
    const file = (size: number) => ({ size });
    expect(notGiven([file(1)], false)).toBeNull();
    expect(notGiven([file(1), file(1)], false)).toBe("one");
    expect(
      notGiven(
        Array.from({ length: 21 }, () => file(1)),
        true,
      ),
    ).toBe("tooMany");
    expect(notGiven([file(0)], true)).toBe("empty");
    expect(notGiven([file(1024 ** 3), file(1)], true)).toBe("limits");
  });
});
