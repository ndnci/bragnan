import { describe, expect, it } from "vitest";
import { heard } from "./speech";

describe("what was dictated", () => {
  it("keeps sentences apart, whether the recognition gives the space or not", () => {
    expect(heard(["we are two adults", "And for lunch", "The rules"])).toBe(
      "we are two adults And for lunch The rules",
    );
    expect(heard(["hello", " world", "  again "])).toBe("hello world again");
  });

  it("adds nothing for what is empty, nor before a sign that closes", () => {
    expect(heard(["", "one", " ", "."])).toBe("one.");
    expect(heard([])).toBe("");
  });

  it("puts no space where the writing has none", () => {
    expect(heard(["你好", "世界"])).toBe("你好世界");
    expect(heard(["你好", "world"])).toBe("你好 world");
  });
});
